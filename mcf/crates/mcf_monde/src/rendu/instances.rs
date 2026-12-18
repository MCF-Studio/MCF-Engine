//! Lots instanciés (végétation lointaine, N3-2 ; cœur de V4). Décision de Boss (15/12) : une scène glTF par plante
//! ne tient pas (extraction de Bevy ~70 ms pour 10 800 entités maillées). Les niveaux lointains d'un chunk sont
//! dessinés par UNE entité par (maillage, matériau, bande), avec un tampon d'instances dessiné en un appel.
//! Modèle : exemple Bevy `custom_shader_instancing`.
//!
//! - [`LotInstances`] (monde principal) : maillage, [`MateriauLointain`], instances déjà sérialisées
//!   ([`InstanceLointaine`] : pose monde + bande de distance). L'entité porte une classe de visibilité à elle :
//!   `check_visibility` de Bevy la traite (calque de rendu, boîte `Aabb` du lot, `VisibilityRange` du lot
//!   ([`portee_lot`]) pour sauter un chunk entier hors de la bande). Pas de `Mesh3d` : Bevy ne la dessine pas.
//! - Monde de rendu : un tampon de sommets par lot (créé une fois, gardé tant que le lot vit), un groupe de liaison
//!   par matériau (refait à chaque image : la texture peut changer quand ses mipmaps arrivent), un pipeline
//!   spécialisé de celui des maillages de Bevy (mêmes groupes de vue, groupe 2 vide, matériau en groupe 3).
//! - Dessin : passe à part, juste AVANT la passe opaque principale (`main_opaque_pass_3d`), avec la même cible et
//!   la même profondeur. La passe du ciel (`render_sky`, après l'opaque) pose donc aussi la perspective aérienne sur
//!   les lots, comme sur le terrain. Pas d'ombre portée (Boss : ombres au niveau 0 seulement), pas de prépasse.
//! - Chaque instance porte sa bande : le shader rejette les sommets d'une instance hors bande et trame le fondu
//!   comme Bevy le fait pour une `VisibilityRange` (croisement sans trou avec le niveau voisin).
//! - Limites : maillages à attributs compressés non pris en charge (pas le cas des `.glb` chargés par Bevy) ; pas de
//!   carte de normales ni d'effets météo (mouillé, neige) sur les lots.

use std::num::NonZeroU64;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bevy::{
    asset::{embedded_asset, load_embedded_asset},
    camera::{
        primitives::Aabb,
        visibility::{self, VisibilityClass, VisibilityRange},
    },
    core_pipeline::{
        core_3d::main_opaque_pass_3d,
        schedule::{Core3d, Core3dSystems},
    },
    math::Affine3A,
    mesh::{MeshVertexBufferLayoutRef, VertexBufferLayout},
    pbr::{MeshPipeline, MeshPipelineKey, MeshPipelineSystems, MeshViewBindGroup, ViewKeyCache},
    platform::collections::{HashMap, HashSet},
    prelude::*,
    render::{
        Render, RenderApp, RenderStartup, RenderSystems,
        camera::ExtractedCamera,
        extract_component::{ExtractComponent, ExtractComponentPlugin},
        mesh::{RenderMesh, RenderMeshBufferInfo, allocator::MeshAllocator},
        render_asset::RenderAssets,
        render_resource::{
            binding_types::{sampler, texture_2d, uniform_buffer_sized},
            *,
        },
        renderer::{RenderContext, RenderDevice, ViewQuery},
        texture::{FallbackImage, GpuImage},
        view::{ExtractedView, RenderVisibleEntities, ViewDepthStencilTexture, ViewTarget},
    },
    shader::ShaderDefVal,
};

/// Octets d'une instance : 3 lignes de la matrice affine + bande (4 × vec4 f32).
pub const OCTETS_INSTANCE: usize = 64;
/// Octets du bloc uniforme d'un matériau (4 × vec4 f32).
const OCTETS_MATERIAU: usize = 64;
/// Premier emplacement de sommet des instances (0 à 7 : attributs des maillages de Bevy).
const EMPLACEMENT_INSTANCE: u32 = 8;

/// Matériau simplifié d'un lot, tiré d'un `StandardMaterial` (couleur, texture de couleur, découpe alpha, PBR).
#[derive(Clone, Debug, PartialEq)]
pub struct MateriauLointain {
    /// Texture de couleur (sRGB) ; `None` : blanc.
    pub texture: Option<Handle<Image>>,
    /// Couleur de base (linéaire), multipliée par la texture et la couleur de sommet.
    pub couleur: LinearRgba,
    /// Seuil de découpe alpha (`AlphaMode::Mask`) ; 0 = opaque.
    pub decoupe: f32,
    /// Rugosité perçue.
    pub rugosite: f32,
    /// Métal.
    pub metal: f32,
    /// Transmission diffuse (feuillage).
    pub transmission: f32,
    /// Réflectance.
    pub reflectance: f32,
    /// Double face (pas d'élimination des faces arrière).
    pub double_face: bool,
    /// Normale retournée sur la face arrière (`StandardMaterial::double_sided`). Faux pour le feuillage à normales
    /// sphériques (`super::feuillage`) : les deux faces d'une carte gardent la normale de la couronne.
    pub retourner_normale: bool,
    /// Imposteur (`super::imposteurs`) : le maillage est un carré tourné vers la caméra, `texture` = atlas des
    /// couleurs. `None` : maillage ordinaire.
    pub imposteur: Option<ImposteurLot>,
    /// Vent (herbe dense, V5) : déplacement horizontal (m) d'un sommet à 1 m de hauteur dans le repère du modèle ;
    /// il croît comme le carré de la hauteur (pied fixe). 0 = pas de vent. Ignoré par les imposteurs.
    pub vent: f32,
}

/// Données d'un imposteur pour le shader des lots.
#[derive(Clone, Debug, PartialEq)]
pub struct ImposteurLot {
    /// Atlas des normales (repère du modèle, codées 0..1).
    pub normales: Handle<Image>,
    /// Côté du carré (m, échelle 1).
    pub taille: f32,
    /// Centre du carré dans le repère du modèle (m, échelle 1).
    pub centre: Vec3,
}

impl MateriauLointain {
    /// Matériau d'un `StandardMaterial` ; `transmission` remplace la sienne (réglage du feuillage de l'hôte).
    pub fn depuis(m: &StandardMaterial, transmission: f32) -> Self {
        Self {
            texture: m.base_color_texture.clone(),
            couleur: m.base_color.to_linear(),
            decoupe: match m.alpha_mode {
                AlphaMode::Mask(seuil) => seuil.clamp(0.0, 1.0),
                _ => 0.0,
            },
            rugosite: m.perceptual_roughness.clamp(0.089, 1.0),
            metal: m.metallic.clamp(0.0, 1.0),
            transmission: transmission.clamp(0.0, 1.0),
            reflectance: m.reflectance.clamp(0.0, 1.0),
            double_face: m.double_sided || m.cull_mode.is_none(),
            retourner_normale: m.double_sided,
            imposteur: None,
            vent: 0.0,
        }
    }

    /// Matériau d'un imposteur (`super::imposteurs::Imposteur`) : atlas des couleurs et des normales, carré à deux
    /// faces sans retournement de la normale, `rugosite` et `transmission` du feuillage du modèle.
    pub fn imposteur(i: &super::imposteurs::Imposteur, rugosite: f32, transmission: f32) -> Self {
        Self {
            texture: Some(i.couleur.clone()),
            couleur: LinearRgba::WHITE,
            // La découpe est faite par le shader de l'imposteur (alpha mélangé des deux angles).
            decoupe: 0.0,
            rugosite: rugosite.clamp(0.089, 1.0),
            metal: 0.0,
            transmission: transmission.clamp(0.0, 1.0),
            reflectance: 0.5,
            double_face: true,
            retourner_normale: false,
            imposteur: Some(ImposteurLot {
                normales: i.normales.clone(),
                taille: i.taille,
                centre: i.centre,
            }),
            vent: 0.0,
        }
    }

    /// Bloc uniforme (même ordre que `Materiau` du shader).
    fn octets(&self) -> [u8; OCTETS_MATERIAU] {
        let imp = self.imposteur.as_ref();
        let v = [
            self.couleur.red,
            self.couleur.green,
            self.couleur.blue,
            self.couleur.alpha,
            self.decoupe,
            self.rugosite,
            self.metal,
            self.transmission,
            if self.double_face { 1.0 } else { 0.0 },
            self.reflectance,
            if self.retourner_normale { 1.0 } else { 0.0 },
            if self.vent.is_finite() {
                self.vent.clamp(0.0, 1.0)
            } else {
                0.0
            },
            imp.map_or(0.0, |i| i.taille),
            imp.map_or(0.0, |i| i.centre.x),
            imp.map_or(0.0, |i| i.centre.y),
            imp.map_or(0.0, |i| i.centre.z),
        ];
        let mut o = [0u8; OCTETS_MATERIAU];
        for (i, x) in v.iter().enumerate() {
            o[i * 4..i * 4 + 4].copy_from_slice(&x.to_le_bytes());
        }
        o
    }

    /// Clé du matériau dans le monde de rendu (texture + octets du bloc uniforme).
    fn cle(&self) -> CleMateriau {
        (
            self.texture.as_ref().map(Handle::id),
            self.imposteur.as_ref().map(|i| i.normales.id()),
            self.octets(),
        )
    }
}

/// Clé d'un matériau : texture de couleur, atlas des normales (imposteur), bloc uniforme.
type CleMateriau = (
    Option<AssetId<Image>>,
    Option<AssetId<Image>>,
    [u8; OCTETS_MATERIAU],
);

/// Bande qui contient celles de toutes les instances (entrée la plus tôt, sortie la plus tard) : portée d'un lot
/// dont les instances ont des bandes différentes (herbe dense : fin tirée par touffe). `None` sans instance.
pub fn bande_englobante(instances: &[InstanceLointaine]) -> Option<[f32; 4]> {
    let premier = instances.first()?.bande;
    Some(instances.iter().fold(premier, |a, i| {
        [
            a[0].min(i.bande[0]),
            a[1].min(i.bande[1]),
            a[2].max(i.bande[2]),
            a[3].max(i.bande[3]),
        ]
    }))
}

/// Une instance : pose monde ← local (3 lignes d'une matrice affine : 3 × 3 puis translation) et bande de distance
/// (`[début du fondu d'entrée, fin du fondu d'entrée, début du fondu de sortie, fin du fondu de sortie]`, m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InstanceLointaine {
    /// Lignes de la matrice.
    pub lignes: [[f32; 4]; 3],
    /// Bande de distance.
    pub bande: [f32; 4],
}

impl InstanceLointaine {
    /// Instance d'une pose et d'une bande (bande prise d'une `VisibilityRange`).
    pub fn new(pose: &Affine3A, bande: &VisibilityRange) -> Self {
        let m = pose.matrix3;
        let t = pose.translation;
        Self {
            lignes: [
                [m.x_axis.x, m.y_axis.x, m.z_axis.x, t.x],
                [m.x_axis.y, m.y_axis.y, m.z_axis.y, t.y],
                [m.x_axis.z, m.y_axis.z, m.z_axis.z, t.z],
            ],
            bande: bande_de(bande),
        }
    }

    /// Origine de l'instance (m).
    pub fn origine(&self) -> Vec3 {
        Vec3::new(self.lignes[0][3], self.lignes[1][3], self.lignes[2][3])
    }

    fn ecrire(&self, o: &mut Vec<u8>) {
        for x in self.lignes.iter().flatten().chain(self.bande.iter()) {
            o.extend_from_slice(&x.to_le_bytes());
        }
    }
}

/// Bande `[x, y, z, w]` d'une `VisibilityRange`.
pub fn bande_de(r: &VisibilityRange) -> [f32; 4] {
    [
        r.start_margin.start,
        r.start_margin.end,
        r.end_margin.start,
        r.end_margin.end,
    ]
}

/// Identifiant des lots (clé du tampon dans le monde de rendu).
static PROCHAIN_LOT: AtomicU64 = AtomicU64::new(1);

/// Lot d'instances d'un maillage et d'un matériau. Poser aussi `Transform` (centre du lot), `Aabb` (autour du
/// centre, voir [`pose_et_boite`]) et la `VisibilityRange` du lot ([`portee_lot`]).
#[derive(Component, Clone, ExtractComponent)]
#[require(VisibilityClass, Transform, Visibility)]
#[component(on_add = visibility::add_visibility_class::<LotInstances>)]
#[extract_app(RenderApp)]
pub struct LotInstances {
    id: u64,
    maillage: Handle<Mesh>,
    materiau: MateriauLointain,
    donnees: Arc<[u8]>,
    nombre: u32,
}

impl LotInstances {
    /// Lot des `instances` (copiées une fois, en octets).
    pub fn new(maillage: Handle<Mesh>, materiau: MateriauLointain, instances: &[InstanceLointaine]) -> Self {
        let mut o = Vec::with_capacity(instances.len() * OCTETS_INSTANCE);
        for i in instances {
            i.ecrire(&mut o);
        }
        Self {
            id: PROCHAIN_LOT.fetch_add(1, Ordering::Relaxed),
            maillage,
            materiau,
            donnees: o.into(),
            nombre: u32::try_from(instances.len()).unwrap_or(u32::MAX),
        }
    }

    /// Instances du lot.
    pub fn nombre(&self) -> usize {
        self.nombre as usize
    }

    /// Le lot sans les instances dont l'origine vérifie `retirer` (nouvel identifiant : le monde de rendu refait son
    /// tampon). `None` : aucune instance retirée. Les octets sont recopiés, sans nouveau calcul des poses.
    pub fn sans(&self, retirer: impl Fn(Vec3) -> bool) -> Option<Self> {
        let f = |i: &[u8], o: usize| f32::from_le_bytes([i[o], i[o + 1], i[o + 2], i[o + 3]]);
        let mut gardees = Vec::with_capacity(self.donnees.len());
        for i in self.donnees.as_chunks::<OCTETS_INSTANCE>().0 {
            // Origine = 4e colonne des 3 lignes de la matrice (voir `InstanceLointaine::ecrire`).
            if !retirer(Vec3::new(f(&i[..], 12), f(&i[..], 28), f(&i[..], 44))) {
                gardees.extend_from_slice(i);
            }
        }
        if gardees.len() == self.donnees.len() {
            return None;
        }
        Some(Self {
            id: PROCHAIN_LOT.fetch_add(1, Ordering::Relaxed),
            maillage: self.maillage.clone(),
            materiau: self.materiau.clone(),
            nombre: u32::try_from(gardees.len() / OCTETS_INSTANCE).unwrap_or(u32::MAX),
            donnees: gardees.into(),
        })
    }
}

/// Centre (moyenne des origines), boîte autour du centre (origines élargies de `rayon`, rayon du modèle à
/// l'échelle la plus grande) et écart le plus grand d'une origine au centre. `None` : aucune instance.
pub fn pose_et_boite(instances: &[InstanceLointaine], rayon: f32) -> Option<(Vec3, Aabb, f32)> {
    let premier = instances.first()?.origine();
    let (mut min, mut max, mut somme) = (premier, premier, Vec3::ZERO);
    for i in instances {
        let o = i.origine();
        min = min.min(o);
        max = max.max(o);
        somme += o;
    }
    let centre = somme / instances.len() as f32;
    let ecart = instances
        .iter()
        .map(|i| i.origine().distance(centre))
        .fold(0.0f32, f32::max);
    let r = Vec3::splat(rayon.max(0.0));
    Some((
        centre,
        Aabb::from_min_max(min - centre - r, max - centre + r),
        ecart,
    ))
}

/// Portée de visibilité du lot entier : visible tant qu'une de ses instances peut être dans sa bande (`bande` :
/// bande des instances, `ecart` : écart le plus grand d'une origine au centre du lot). Pas de fondu (le tramage
/// est fait par instance dans le shader).
pub fn portee_lot(bande: [f32; 4], ecart: f32) -> VisibilityRange {
    let debut = (bande[0] - ecart).max(0.0);
    let fin = (bande[3] + ecart).max(debut);
    VisibilityRange {
        start_margin: debut..debut,
        end_margin: fin..fin,
        use_aabb: false,
    }
}

/// Lots instanciés : extraction, tampons, pipeline et passe de dessin.
pub struct McfInstancesPlugin;

impl Plugin for McfInstancesPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "instances.wesl");
        app.add_plugins(ExtractComponentPlugin::<LotInstances>::default());
        let Some(rendu) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        rendu
            .init_resource::<TamponsLots>()
            .init_resource::<MateriauxLots>()
            .init_resource::<SpecializedMeshPipelines<PipelineLots>>()
            .add_systems(RenderStartup, creer_pipeline.after(MeshPipelineSystems))
            .add_systems(
                Render,
                (
                    mettre_en_file.in_set(RenderSystems::QueueMeshes),
                    preparer_tampons.in_set(RenderSystems::PrepareResources),
                    preparer_groupes.in_set(RenderSystems::PrepareBindGroups),
                ),
            )
            .add_systems(
                Core3d,
                dessiner_lots
                    .in_set(Core3dSystems::MainPass)
                    .before(main_opaque_pass_3d),
            );
    }
}

/// Pipeline des lots : celui des maillages de Bevy, shader `instances.wesl`, tampon d'instances en plus.
#[derive(Resource)]
struct PipelineLots {
    maillages: MeshPipeline,
    shader: Handle<Shader>,
    materiau: BindGroupLayoutDescriptor,
}

fn creer_pipeline(mut commandes: Commands, serveur: Res<AssetServer>, maillages: Res<MeshPipeline>) {
    commandes.insert_resource(PipelineLots {
        maillages: maillages.clone(),
        shader: load_embedded_asset!(serveur.as_ref(), "instances.wesl"),
        materiau: BindGroupLayoutDescriptor::new(
            "mcf_lots_materiau",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::VERTEX_FRAGMENT,
                (
                    uniform_buffer_sized(false, NonZeroU64::new(OCTETS_MATERIAU as u64)),
                    texture_2d(TextureSampleType::Float { filterable: true }),
                    sampler(SamplerBindingType::Filtering),
                    // Atlas des normales d'un imposteur (image de secours sinon).
                    texture_2d(TextureSampleType::Float { filterable: true }),
                ),
            ),
        ),
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct CleLots {
    maillage: MeshPipelineKey,
    double_face: bool,
    imposteur: bool,
}

impl SpecializedMeshPipeline for PipelineLots {
    type Key = CleLots;

    fn specialize(
        &self,
        cle: Self::Key,
        disposition: &MeshVertexBufferLayoutRef,
    ) -> Result<RenderPipelineDescriptor, SpecializedMeshPipelineError> {
        let mut d = self.maillages.specialize(cle.maillage, disposition)?;
        // Groupes : 0 et 1 = vue (inchangés), 2 = vide (pas de données de maillage par entité), 3 = matériau.
        let vues = self.maillages.get_view_layout(cle.maillage.into());
        d.layout.truncate(2);
        d.layout.push(vues.empty_layout.clone());
        d.layout.push(self.materiau.clone());
        d.vertex.shader = self.shader.clone();
        d.vertex.buffers.push(VertexBufferLayout {
            array_stride: OCTETS_INSTANCE as u64,
            step_mode: VertexStepMode::Instance,
            attributes: (0..4u32)
                .map(|i| VertexAttribute {
                    format: VertexFormat::Float32x4,
                    offset: u64::from(i) * 16,
                    shader_location: EMPLACEMENT_INSTANCE + i,
                })
                .collect(),
        });
        let transmission: ShaderDefVal = "STANDARD_MATERIAL_DIFFUSE_TRANSMISSION".into();
        d.vertex.shader_defs.push(transmission.clone());
        if cle.imposteur {
            d.vertex.shader_defs.push("IMPOSTEUR".into());
        }
        if let Some(f) = d.fragment.as_mut() {
            f.shader = self.shader.clone();
            f.shader_defs.push(transmission);
            if cle.imposteur {
                f.shader_defs.push("IMPOSTEUR".into());
            }
        }
        if cle.double_face {
            d.primitive.cull_mode = None;
        }
        d.label = Some("mcf_lots_instances".into());
        Ok(d)
    }
}

/// Tampons d'instances des lots vivants (clé : identifiant du lot).
#[derive(Resource, Default)]
struct TamponsLots(HashMap<u64, Buffer>);

/// Blocs uniformes (gardés) et groupes de liaison (refaits à chaque image) des matériaux.
#[derive(Resource, Default)]
struct MateriauxLots {
    uniformes: HashMap<CleMateriau, Buffer>,
    groupes: HashMap<CleMateriau, BindGroup>,
}

/// Un appel de dessin.
struct Dessin {
    pipeline: CachedRenderPipelineId,
    lot: u64,
    maillage: AssetId<Mesh>,
    materiau: CleMateriau,
    nombre: u32,
}

/// Dessins d'une vue, préparés pour la passe.
#[derive(Component, Default)]
struct DessinsLots(Vec<Dessin>);

#[allow(clippy::too_many_arguments)]
fn mettre_en_file(
    mut commandes: Commands,
    pipeline: Option<Res<PipelineLots>>,
    mut pipelines: ResMut<SpecializedMeshPipelines<PipelineLots>>,
    cache: Res<PipelineCache>,
    maillages: Res<RenderAssets<RenderMesh>>,
    cles_vues: Res<ViewKeyCache>,
    lots: Query<&LotInstances>,
    vues: Query<(Entity, &ExtractedView, &RenderVisibleEntities)>,
) {
    let Some(pipeline) = pipeline else {
        return;
    };
    for (entite, vue, visibles) in &vues {
        let mut dessins = Vec::new();
        if let (Some(&cle_vue), Some(classe)) = (
            cles_vues.get(&vue.retained_view_entity),
            visibles.get::<LotInstances>(),
        ) {
            let entites = classe
                .entities_cpu_culling
                .iter()
                .map(|(e, _)| *e)
                .chain(classe.entities_gpu_culling.values().copied());
            for e in entites {
                let Ok(lot) = lots.get(e) else {
                    continue;
                };
                let Some(maillage) = maillages.get(lot.maillage.id()) else {
                    continue;
                };
                let cle = CleLots {
                    maillage: cle_vue
                        | MeshPipelineKey::from_primitive_topology_and_strip_index(
                            maillage.primitive_topology(),
                            maillage.index_format(),
                        ),
                    double_face: lot.materiau.double_face,
                    imposteur: lot.materiau.imposteur.is_some(),
                };
                match pipelines.specialize(&cache, &pipeline, cle, &maillage.layout) {
                    Ok(id) => dessins.push(Dessin {
                        pipeline: id,
                        lot: lot.id,
                        maillage: lot.maillage.id(),
                        materiau: lot.materiau.cle(),
                        nombre: lot.nombre,
                    }),
                    Err(e) => bevy::log::warn_once!("lots instanciés : pipeline refusé ({e})"),
                }
            }
        }
        commandes.entity(entite).insert(DessinsLots(dessins));
    }
}

fn preparer_tampons(
    peripherique: Res<RenderDevice>,
    mut tampons: ResMut<TamponsLots>,
    mut materiaux: ResMut<MateriauxLots>,
    lots: Query<&LotInstances>,
) {
    let mut vivants = HashSet::new();
    let mut cles = HashSet::new();
    for lot in &lots {
        vivants.insert(lot.id);
        if !tampons.0.contains_key(&lot.id) && !lot.donnees.is_empty() {
            let tampon = peripherique.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("mcf_lots_instances"),
                contents: &lot.donnees,
                usage: BufferUsages::VERTEX,
            });
            tampons.0.insert(lot.id, tampon);
        }
        let cle = lot.materiau.cle();
        if !materiaux.uniformes.contains_key(&cle) {
            let tampon = peripherique.create_buffer_with_data(&BufferInitDescriptor {
                label: Some("mcf_lots_materiau"),
                contents: &cle.2,
                usage: BufferUsages::UNIFORM,
            });
            materiaux.uniformes.insert(cle, tampon);
        }
        cles.insert(cle);
    }
    tampons.0.retain(|id, _| vivants.contains(id));
    materiaux.uniformes.retain(|cle, _| cles.contains(cle));
}

fn preparer_groupes(
    peripherique: Res<RenderDevice>,
    cache: Res<PipelineCache>,
    pipeline: Option<Res<PipelineLots>>,
    images: Res<RenderAssets<GpuImage>>,
    secours: Res<FallbackImage>,
    mut materiaux: ResMut<MateriauxLots>,
) {
    let Some(pipeline) = pipeline else {
        return;
    };
    let materiaux = &mut *materiaux;
    materiaux.groupes.clear();
    let disposition = cache.get_bind_group_layout(&pipeline.materiau);
    for (cle, tampon) in &materiaux.uniformes {
        let image = match cle.0 {
            Some(id) => match images.get(id) {
                Some(image) => image,
                // Texture pas encore au GPU : le lot attend (pas de lot blanc).
                None => continue,
            },
            None => &secours.d2,
        };
        let normales = match cle.1 {
            Some(id) => match images.get(id) {
                Some(image) => image,
                None => continue,
            },
            None => &secours.d2,
        };
        let groupe = peripherique.create_bind_group(
            "mcf_lots_materiau",
            &disposition,
            &BindGroupEntries::sequential((
                tampon.as_entire_binding(),
                &image.texture_view,
                &image.sampler,
                &normales.texture_view,
            )),
        );
        materiaux.groupes.insert(*cle, groupe);
    }
}

#[allow(clippy::too_many_arguments)]
fn dessiner_lots(
    vue: ViewQuery<(
        &ExtractedCamera,
        &ViewTarget,
        &ViewDepthStencilTexture,
        &MeshViewBindGroup,
        &DessinsLots,
    )>,
    cache: Res<PipelineCache>,
    maillages: Res<RenderAssets<RenderMesh>>,
    allocateur: Res<MeshAllocator>,
    tampons: Res<TamponsLots>,
    materiaux: Res<MateriauxLots>,
    mut ctx: RenderContext,
) {
    let (camera, cible, profondeur, groupes_vue, dessins) = vue.into_inner();
    if dessins.0.is_empty() {
        return;
    }
    let couleurs = [Some(cible.get_color_attachment())];
    let mut passe = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("mcf_lots_instances"),
        color_attachments: &couleurs,
        depth_stencil_attachment: Some(profondeur.get_attachment(StoreOp::Store)),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some(cadre) = camera.viewport.as_ref() {
        passe.set_camera_viewport(cadre);
    }
    passe.set_bind_group(0, &groupes_vue.main, &groupes_vue.main_offsets);
    passe.set_bind_group(1, &groupes_vue.binding_array, &[]);
    passe.set_bind_group(2, &groupes_vue.empty, &[]);
    for d in &dessins.0 {
        let (Some(rendu), Some(maillage), Some(groupe), Some(tampon)) = (
            cache.get_render_pipeline(d.pipeline),
            maillages.get(d.maillage),
            materiaux.groupes.get(&d.materiau),
            tampons.0.get(&d.lot),
        ) else {
            continue;
        };
        let Some(sommets) = allocateur.mesh_vertex_slice(&d.maillage) else {
            continue;
        };
        passe.set_render_pipeline(rendu);
        passe.set_bind_group(3, groupe, &[]);
        passe.set_vertex_buffer(0, sommets.buffer.slice(..));
        passe.set_vertex_buffer(1, tampon.slice(..));
        match &maillage.buffer_info {
            RenderMeshBufferInfo::Indexed { index_format, count } => {
                let Some(indices) = allocateur.mesh_index_slice(&d.maillage) else {
                    continue;
                };
                passe.set_index_buffer(indices.buffer.slice(..), *index_format);
                passe.draw_indexed(
                    indices.range.start..(indices.range.start + count),
                    sommets.range.start as i32,
                    0..d.nombre,
                );
            }
            RenderMeshBufferInfo::NonIndexed => {
                passe.draw(sommets.range.clone(), 0..d.nombre);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn portee(a: f32, b: f32, c: f32, d: f32) -> VisibilityRange {
        VisibilityRange {
            start_margin: a..b,
            end_margin: c..d,
            use_aabb: false,
        }
    }

    #[test]
    fn instance_en_lignes_et_octets() {
        let pose = Affine3A::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(10.0, 5.0, -3.0),
        );
        let i = InstanceLointaine::new(&pose, &portee(1.0, 2.0, 3.0, 4.0));
        assert_eq!(i.origine(), Vec3::new(10.0, 5.0, -3.0));
        assert_eq!(i.bande, [1.0, 2.0, 3.0, 4.0]);
        // Le shader fait dot(ligne, (p, 1)) : même résultat que la pose.
        let p = Vec3::new(1.0, 2.0, 3.0);
        let attendu = pose.transform_point3(p);
        let calcule = Vec3::from_array(i.lignes.map(|l| l[0] * p.x + l[1] * p.y + l[2] * p.z + l[3]));
        assert!(calcule.distance(attendu) < 1e-4, "{calcule} ≠ {attendu}");
        let lot = LotInstances::new(Handle::default(), materiau_test(), &[i, i]);
        assert_eq!(lot.donnees.len(), 2 * OCTETS_INSTANCE);
        assert_eq!(lot.nombre(), 2);
        let premier = f32::from_le_bytes(lot.donnees[12..16].try_into().expect("4 octets"));
        assert_eq!(premier, 10.0, "translation x en fin de première ligne");
    }

    /// Gomme : les instances dont l'origine est dans la zone partent, les autres gardent leurs octets.
    #[test]
    fn lot_sans_les_instances_d_une_zone() {
        let bande = portee(0.0, 0.0, 100.0, 110.0);
        let pose = |x: f32| Affine3A::from_translation(Vec3::new(x, 1.0, -x));
        let instances: Vec<_> = [0.0, 5.0, 20.0]
            .map(|x| InstanceLointaine::new(&pose(x), &bande))
            .into();
        let lot = LotInstances::new(Handle::default(), materiau_test(), &instances);
        assert!(lot.sans(|o| o.x > 100.0).is_none(), "rien retiré");
        let reste = lot.sans(|o| o.x < 10.0).expect("deux retirées");
        assert_eq!(reste.nombre(), 1);
        assert_ne!(reste.id, lot.id, "nouveau tampon");
        assert_eq!(&reste.donnees[..], &lot.donnees[2 * OCTETS_INSTANCE..]);
        assert_eq!(lot.sans(|_| true).expect("toutes").nombre(), 0);
    }

    fn materiau_test() -> MateriauLointain {
        MateriauLointain::depuis(
            &StandardMaterial {
                alpha_mode: AlphaMode::Mask(0.4),
                double_sided: true,
                ..default()
            },
            0.4,
        )
    }

    #[test]
    fn materiau_du_feuillage() {
        let m = materiau_test();
        assert_eq!(m.decoupe, 0.4);
        assert!(m.double_face);
        let o = m.octets();
        let lire = |i: usize| f32::from_le_bytes(o[i * 4..i * 4 + 4].try_into().expect("4 octets"));
        assert_eq!(lire(4), 0.4, "découpe");
        assert_eq!(lire(7), 0.4, "transmission");
        assert_eq!(lire(8), 1.0, "double face");
        assert_eq!(lire(10), 1.0, "normale retournée (double_sided)");
        // Feuillage à normales sphériques : deux faces, sans retournement de la normale.
        let spherique = MateriauLointain::depuis(
            &StandardMaterial {
                alpha_mode: AlphaMode::Mask(0.4),
                double_sided: false,
                cull_mode: None,
                ..default()
            },
            0.4,
        );
        assert!(spherique.double_face && !spherique.retourner_normale);
        assert!(spherique.cle() != m.cle());
        // Même matériau = même clé ; autre transmission = autre clé.
        assert!(m.cle() == materiau_test().cle());
        let mut autre = materiau_test();
        autre.transmission = 0.0;
        assert!(m.cle() != autre.cle());
        // Vent (herbe dense) : 12e valeur du bloc, bornée ; autre vent = autre clé.
        let mut venteux = materiau_test();
        venteux.vent = 0.08;
        assert!(venteux.cle() != m.cle());
        let o = venteux.octets();
        assert_eq!(f32::from_le_bytes(o[44..48].try_into().expect("4 octets")), 0.08);
        venteux.vent = f32::NAN;
        assert_eq!(
            f32::from_le_bytes(venteux.octets()[44..48].try_into().expect("4 octets")),
            0.0
        );
    }

    #[test]
    fn bande_englobante_des_instances() {
        let p = Affine3A::IDENTITY;
        let a = InstanceLointaine::new(&p, &portee(0.0, 0.0, 20.0, 40.0));
        let b = InstanceLointaine::new(&p, &portee(0.0, 0.0, 50.0, 70.0));
        assert_eq!(bande_englobante(&[a, b]), Some([0.0, 0.0, 50.0, 70.0]));
        assert_eq!(bande_englobante(&[a]), Some(a.bande));
        assert_eq!(bande_englobante(&[]), None);
    }

    #[test]
    fn boite_et_portee_du_lot() {
        assert!(pose_et_boite(&[], 1.0).is_none());
        let b = portee(0.0, 0.0, 900.0, 1000.0);
        let a = InstanceLointaine::new(&Affine3A::from_translation(Vec3::new(-10.0, 0.0, 0.0)), &b);
        let c = InstanceLointaine::new(&Affine3A::from_translation(Vec3::new(10.0, 2.0, 0.0)), &b);
        let (centre, boite, ecart) = pose_et_boite(&[a, c], 3.0).expect("deux instances");
        assert_eq!(centre, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(Vec3::from(boite.half_extents), Vec3::new(13.0, 4.0, 3.0));
        assert!((ecart - 101.0f32.sqrt()).abs() < 1e-4);
        let r = portee_lot(bande_de(&portee(150.0, 160.0, 900.0, 1000.0)), 50.0);
        assert_eq!(r.start_margin, 100.0..100.0);
        assert_eq!(r.end_margin, 1050.0..1050.0);
        // Début négatif borné à 0.
        assert_eq!(portee_lot([10.0, 20.0, 30.0, 40.0], 50.0).start_margin, 0.0..0.0);
    }
}
