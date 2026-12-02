//! Rendu des navires : voiles en tissu (gonflement selon la charge, faseyement, ondulation, ris), vergues qui
//! tournent avec le réglage, sillage d'écume (sillage central + bras de Kelvin à l'étrave) posé sur la vraie houle.

use std::collections::VecDeque;

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path};
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::math::Affine3A;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use mcf_meteo::{MateriauMeteo, Ocean};

use crate::physique::{Mouvement, Navire};
use crate::voile::TypeVoile;

/// Matériau des voiles : `StandardMaterial` + déformation du tissu dans le vertex shader.
pub type MateriauVoile = ExtendedMaterial<StandardMaterial, ExtensionVoile>;

/// Uniformes d'une voile (même ordre que `ExtensionVoile` dans `voile.wesl`).
#[derive(ShaderType, Reflect, Debug, Clone, Copy, PartialEq, Default)]
pub struct UniformesVoile {
    /// Coin bas du maillage (repère du maillage).
    pub min: Vec4,
    /// Coin haut.
    pub max: Vec4,
    /// Gonflement (0 à 1).
    pub gonflement: f32,
    /// Faseyement (0 à 1).
    pub faseyement: f32,
    /// Côté gonflé (±1, le long de l'axe de la normale).
    pub cote: f32,
    /// Voilure établie (0 à 1) : au-dessous, la toile est serrée vers la vergue.
    pub voilure: f32,
    /// Axe de la normale de la voile dans le repère du maillage : 0 = x, 2 = z.
    pub axe: f32,
    /// Creux maximal (m) quand la voile est pleine.
    pub creux: f32,
    /// Déphasage propre (s), pour que deux voiles ne battent pas ensemble.
    pub phase: f32,
    /// Remplissage.
    pub _r: f32,
}

/// Extension « voile ».
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct ExtensionVoile {
    /// Uniformes.
    #[uniform(100)]
    pub uniformes: UniformesVoile,
}

impl MaterialExtension for ExtensionVoile {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Path(AssetPath::from_path_buf(embedded_path!("voile.wesl")).with_source("embedded"))
    }

    // La déformation n'existe que dans la passe principale : ni prépasse ni ombres (elles montreraient la toile au
    // repos).
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// Posé sur chaque maillage de voile par la construction automatique.
#[derive(Component, Debug, Clone)]
pub struct VoileRendu {
    /// Navire.
    pub navire: Entity,
    /// Indice dans `Navire::voiles`.
    pub index: usize,
    /// Boîte du maillage (repère du maillage).
    pub min: Vec3,
    /// Boîte du maillage.
    pub max: Vec3,
    /// Type.
    pub type_voile: TypeVoile,
    /// Nœuds qui tournent avec le réglage (voile, vergue) : transformation locale d'origine, repère du parent
    /// dans celui du navire.
    pub tournants: Vec<(Entity, Transform, Affine3A)>,
    /// Axe de rotation (repère du navire, sur l'axe vertical) : mât.
    pub pivot: Vec3,
    /// Voile aurique : direction horizontale (x, z) du mât vers le centre de la voile, telle que modélisée. `None`
    /// pour un foc (il ne pivote pas).
    pub corde0: Option<Vec2>,
    /// Le matériau de voile est posé.
    pub pret: bool,
}

/// Une trace du sillage.
#[derive(Debug, Clone, Copy)]
struct Trace {
    poupe: Vec2,
    etrave: Vec2,
    direction: Vec2,
    vitesse: f32,
    age: f32,
}

/// Sillage d'un navire (posé par la construction automatique).
#[derive(Component, Debug, Default)]
pub struct Sillage {
    traces: VecDeque<Trace>,
    maillage: Option<(Entity, Handle<Mesh>)>,
}

/// Hauteur du sillage au-dessus de la houle (m) : la mer du vent (FFT) ajoute des vagues de quelques dizaines de cm
/// que la houle seule (seule assez rapide pour chaque sommet) ne connaît pas ; plus bas, elles le recouvrent.
const HAUTEUR_SILLAGE_M: f32 = 0.25;
/// Vitesse (m/s) à partir de laquelle le sillage est franc : 1,5 m/s ≈ 3 nœuds.
const VITESSE_SILLAGE_FRANC: f32 = 1.5;

/// Durée de vie d'une trace de sillage (s).
const VIE_SILLAGE_S: f32 = 14.0;

/// Matériau d'écume partagé.
#[derive(Resource)]
struct MateriauEcume(Handle<StandardMaterial>);

/// Rendu des navires. Nécessite [`crate::McfNavirePlugin`], [`mcf_meteo::McfMeteoPlugin`] et, pour le sillage sur la
/// houle, [`mcf_meteo::McfOceanPlugin`].
pub struct McfNavireRenduPlugin;

impl Plugin for McfNavireRenduPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "voile.wesl");
        app.add_plugins(MaterialPlugin::<MateriauVoile>::default())
            .add_systems(Startup, creer_ecume)
            .init_resource::<crate::pavillon::ReglagesPavillon>()
            .register_type::<crate::pavillon::ReglagesPavillon>()
            .add_systems(
                Update,
                (
                    crate::auto::construire,
                    voiles,
                    sillage,
                    crate::pavillon::animer,
                    crate::pavillon::orienter_girouettes,
                    dessiner_eau_pont,
                )
                    .chain(),
            );
    }
}

/// Texture d'écume : bruit de valeur fractal seuillé en filaments, répétable.
fn creer_ecume(
    mut commandes: Commands,
    mut images: ResMut<Assets<Image>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
) {
    const N: usize = 128;
    let hache = |x: i32, y: i32, o: u32| {
        let mut h = (x.rem_euclid(N as i32) as u32).wrapping_mul(0x9E37_79B9)
            ^ (y.rem_euclid(N as i32) as u32).wrapping_mul(0x85EB_CA6B)
            ^ o;
        h ^= h >> 16;
        h = h.wrapping_mul(0x7feb_352d);
        h ^= h >> 15;
        (h & 0xFFFF) as f32 / 65535.0
    };
    let bruit = |x: f32, y: f32, pas: i32, o: u32| {
        let (fx, fy) = (x / pas as f32, y / pas as f32);
        let (ix, iy) = (fx.floor() as i32, fy.floor() as i32);
        let (tx, ty) = (fx - ix as f32, fy - iy as f32);
        let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
        let n = (N as i32) / pas;
        let v = |a: i32, b: i32| hache(a.rem_euclid(n), b.rem_euclid(n), o);
        let a = v(ix, iy) + (v(ix + 1, iy) - v(ix, iy)) * sx;
        let b = v(ix, iy + 1) + (v(ix + 1, iy + 1) - v(ix, iy + 1)) * sx;
        a + (b - a) * sy
    };
    let mut donnees = Vec::with_capacity(N * N * 4);
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32, y as f32);
            let f = 0.5 * bruit(fx, fy, 32, 1) + 0.3 * bruit(fx, fy, 16, 2) + 0.2 * bruit(fx, fy, 8, 3);
            // Filaments : bandes autour de la valeur moyenne, plus des taches.
            let filament = 1.0 - ((f - 0.5).abs() * 6.0).min(1.0);
            let a = (0.35 + 0.65 * filament.max(((f - 0.62) * 4.0).clamp(0.0, 1.0))).clamp(0.0, 1.0);
            donnees.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: N as u32,
            height: N as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        donnees,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    let texture = images.add(image);
    commandes.insert_resource(MateriauEcume(materiaux.add(StandardMaterial {
        base_color: Color::srgba(0.95, 0.97, 1.0, 1.0),
        base_color_texture: Some(texture),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.75,
        reflectance: 0.3,
        double_sided: true,
        cull_mode: None,
        ..default()
    })));
}

/// Voiles : matériau de tissu à la première image, puis uniformes (gonflement, faseyement, ris) et rotation des
/// vergues d'après la simulation.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn voiles(
    mut commandes: Commands,
    mut voiles: Query<(
        Entity,
        &mut VoileRendu,
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&MeshMaterial3d<MateriauMeteo>>,
        Option<&MeshMaterial3d<MateriauVoile>>,
    )>,
    navires: Query<(&Navire, &crate::Barre)>,
    standards: Res<Assets<StandardMaterial>>,
    meteo: Option<Res<Assets<MateriauMeteo>>>,
    mut materiaux: ResMut<Assets<MateriauVoile>>,
    mut transforms: Query<&mut Transform>,
) {
    for (e, mut r, std_mat, meteo_mat, voile_mat) in &mut voiles {
        let Ok((navire, barre)) = navires.get(r.navire) else {
            continue;
        };
        let Some(v) = navire.voiles.get(r.index) else {
            continue;
        };
        let etendue = r.max - r.min;
        let axe = if r.type_voile == TypeVoile::Carree {
            0.0
        } else {
            2.0
        };
        let largeur = if r.type_voile == TypeVoile::Carree {
            etendue.z
        } else {
            etendue.x
        };
        let u = UniformesVoile {
            min: r.min.extend(0.0),
            max: r.max.extend(0.0),
            gonflement: v.gonflement,
            faseyement: v.faseyement,
            cote: v.cote,
            voilure: barre.voilure.clamp(0.0, 1.0),
            axe,
            creux: 0.13 * largeur.min(etendue.y),
            phase: r.index as f32 * 1.7,
            _r: 0.0,
        };
        if !r.pret {
            // Base : le matériau d'origine (ou météo) ; toile double face, laisse passer un peu le jour.
            let base = std_mat
                .and_then(|m| standards.get(&m.0).cloned())
                .or_else(|| meteo_mat.and_then(|m| meteo.as_ref()?.get(&m.0).map(|x| x.base.clone())));
            let Some(mut base) = base else { continue };
            base.double_sided = true;
            base.cull_mode = None;
            base.diffuse_transmission = 0.35;
            base.perceptual_roughness = base.perceptual_roughness.max(0.8);
            let h = materiaux.add(MateriauVoile {
                base,
                extension: ExtensionVoile { uniformes: u },
            });
            commandes
                .entity(e)
                .remove::<(MeshMaterial3d<StandardMaterial>, MeshMaterial3d<MateriauMeteo>)>()
                .insert((MeshMaterial3d(h), NotShadowCaster));
            r.pret = true;
            continue;
        }
        if let Some(m) = voile_mat
            && materiaux.get(&m.0).is_some_and(|x| x.extension.uniformes != u)
            && let Some(mut x) = materiaux.get_mut(&m.0)
        {
            x.extension.uniformes = u;
        }
        // Vergue et voile carrée tournent autour du mât du réglage ; voile aurique, bôme et corne tournent autour
        // de leur mât de l'angle qui amène la corde modélisée sur la corde réglée.
        let angle = match (r.type_voile, r.corde0) {
            (TypeVoile::Carree, _) => Some(v.reglage_deg.to_radians()),
            (TypeVoile::Longitudinale, Some(c0)) => {
                let d = v.reglage_deg.to_radians();
                // Corde au réglage d : vers l'arrière, écartée de d (même convention que `Voile::normale`).
                let cd = Vec2::new(-bevy::math::ops::cos(d), bevy::math::ops::sin(d));
                let phi = bevy::math::ops::atan2(c0.x * cd.y - c0.y * cd.x, c0.dot(cd));
                // `from_rotation_y(a)` tourne (x, z) de −a dans le plan (x, z).
                Some(-phi)
            }
            _ => None,
        };
        if let Some(angle) = angle {
            let p = r.pivot;
            let rot = Affine3A::from_translation(p)
                * Affine3A::from_rotation_y(angle)
                * Affine3A::from_translation(-p);
            for (t, local, parent) in &r.tournants {
                if let Ok(mut tr) = transforms.get_mut(*t) {
                    let a = parent.inverse() * rot * *parent * local.compute_affine();
                    let voulu = Transform::from_matrix(Mat4::from(a));
                    if *tr != voulu {
                        *tr = voulu;
                    }
                }
            }
        }
    }
}

/// Sillage : une trace à chaque demi-mètre parcouru, maillage refait chaque image sur la houle.
#[allow(clippy::too_many_arguments)]
fn sillage(
    mut commandes: Commands,
    temps: Res<Time>,
    ocean: Option<Res<Ocean>>,
    ecume: Option<Res<MateriauEcume>>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut navires: Query<(&Navire, &GlobalTransform, &Mouvement, &mut Sillage)>,
) {
    let Some(ecume) = ecume else { return };
    let dt = temps.delta_secs();
    let eau = |x: f32, z: f32| ocean.as_ref().map_or(0.0, |o| o.hauteur(x, z));
    for (navire, gt, m, mut s) in &mut navires {
        let c = &navire.carene;
        let largeur = c.max.z - c.min.z;
        let poupe = gt.transform_point(Vec3::new(c.min.x, 0.0, 0.0));
        let etrave = gt.transform_point(Vec3::new(c.max.x * 0.85, 0.0, 0.0));
        let vitesse = Vec2::new(m.vitesse.x, m.vitesse.z).length();
        let avant = gt.affine().transform_vector3(Vec3::X);
        let direction = Vec2::new(avant.x, avant.z).normalize_or(Vec2::X);
        for t in &mut s.traces {
            t.age += dt;
        }
        while s.traces.front().is_some_and(|t| t.age > VIE_SILLAGE_S) {
            s.traces.pop_front();
        }
        let p = Vec2::new(poupe.x, poupe.z);
        if s.traces.back().is_none_or(|t| t.poupe.distance(p) > 0.5) && vitesse > 0.3 {
            s.traces.push_back(Trace {
                poupe: p,
                etrave: Vec2::new(etrave.x, etrave.z),
                direction,
                vitesse,
                age: 0.0,
            });
        }
        // Maillage : sillage central derrière la poupe, deux bras de Kelvin depuis l'étrave (~19,5°).
        let (mut pos, mut uv, mut col, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::<u32>::new());
        let mut bande = |points: &[(Vec2, f32, f32)], pos: &mut Vec<[f32; 3]>| {
            // (centre, demi-largeur, opacité) ; la bande suit la direction entre les points.
            if points.len() < 2 {
                return;
            }
            let base = pos.len() as u32;
            for (i, (q, w, a)) in points.iter().enumerate() {
                let suivant = points[(i + 1).min(points.len() - 1)].0;
                let precedent = points[i.saturating_sub(1)].0;
                let d = (suivant - precedent).normalize_or(Vec2::X);
                let l = Vec2::new(-d.y, d.x) * *w;
                for (k, cote) in [(0.0, -1.0), (1.0, 1.0)] {
                    let x = *q + l * cote;
                    pos.push([x.x, eau(x.x, x.y) + HAUTEUR_SILLAGE_M, x.y]);
                    uv.push([x.x / 6.0, x.y / 6.0]);
                    col.push([1.0, 1.0, 1.0, *a * (0.6 + 0.4 * k)]);
                }
            }
            for i in 0..points.len() as u32 - 1 {
                let a = base + i * 2;
                idx.extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
            }
        };
        let opacite = |t: &Trace| {
            let vie = 1.0 - t.age / VIE_SILLAGE_S;
            (t.vitesse / VITESSE_SILLAGE_FRANC).clamp(0.0, 1.0) * vie * vie
        };
        let mut centre: Vec<(Vec2, f32, f32)> = s
            .traces
            .iter()
            .map(|t| (t.poupe, largeur * (0.3 + 0.12 * t.age), opacite(t)))
            .collect();
        centre.push((
            p,
            largeur * 0.3,
            (vitesse / VITESSE_SILLAGE_FRANC).clamp(0.0, 1.0),
        ));
        bande(&centre, &mut pos);
        for cote in [-1.0, 1.0] {
            let bras: Vec<(Vec2, f32, f32)> = s
                .traces
                .iter()
                .map(|t| {
                    let lateral = Vec2::new(-t.direction.y, t.direction.x) * cote;
                    let ecart = largeur * 0.5 + t.age * t.vitesse * 0.35;
                    (t.etrave + lateral * ecart, 0.5 + 0.12 * t.age, opacite(t) * 0.8)
                })
                .collect();
            bande(&bras, &mut pos);
        }
        // Rien à dessiner (navire arrêté depuis longtemps) : sillage masqué, pas de maillage vide.
        if idx.is_empty() {
            if let Some((e, _)) = &s.maillage {
                commandes.entity(*e).insert(Visibility::Hidden);
            }
            continue;
        }
        if let Some((e, _)) = &s.maillage {
            commandes.entity(*e).insert(Visibility::Inherited);
        }
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        let n = pos.len();
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; n]);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
        mesh.insert_indices(Indices::U32(idx));
        match &s.maillage {
            Some((_, h)) => {
                if let Some(mut m) = maillages.get_mut(h) {
                    *m = mesh;
                }
            }
            None => {
                let h = maillages.add(mesh);
                let e = commandes
                    .spawn((
                        Name::new("Sillage"),
                        Mesh3d(h.clone()),
                        MeshMaterial3d(ecume.0.clone()),
                        Transform::IDENTITY,
                        NotShadowCaster,
                        bevy::camera::visibility::NoFrustumCulling,
                    ))
                    .id();
                s.maillage = Some((e, h));
            }
        }
    }
}

/// Nappe d'eau embarquée d'un navire (enfant du navire, repère du navire).
#[derive(Component)]
pub struct NappePont {
    maillage: Handle<Mesh>,
}

/// Matériau commun des nappes d'eau du pont.
#[derive(Resource)]
struct MateriauNappe(Handle<StandardMaterial>);

/// Hauteur d'eau (m) sous laquelle la case est sèche.
const SEC_M: f32 = 0.003;

/// Dessine l'eau embarquée : une nappe translucide au-dessus du pont, plus claire et blanche (écume) là où l'eau
/// entre par-dessus le pavois ou court vite ; transparente au bord des flaques.
#[allow(clippy::type_complexity)]
fn dessiner_eau_pont(
    mut commandes: Commands,
    navires: Query<(Entity, &crate::eau_pont::EauPont, Option<&NappePont>)>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    materiau: Option<Res<MateriauNappe>>,
) {
    let materiau = match materiau {
        Some(m) => m.0.clone(),
        None => {
            let m = materiaux.add(StandardMaterial {
                base_color: Color::WHITE,
                perceptual_roughness: 0.06,
                reflectance: 0.4,
                alpha_mode: AlphaMode::Blend,
                ..default()
            });
            commandes.insert_resource(MateriauNappe(m.clone()));
            m
        }
    };
    for (e, eau, nappe) in &navires {
        let g = &eau.grille;
        let (nx, nz) = (g.nx, g.nz);
        let mut positions = Vec::with_capacity(nx * nz);
        let mut couleurs = Vec::with_capacity(nx * nz);
        for k in 0..nz {
            for i in 0..nx {
                let c = i + k * nx;
                let p = g.centre(i, k);
                let h = eau.h[c];
                let y = match g.pont[c] {
                    Some(y) if h > SEC_M => y + h + 0.01,
                    Some(y) => y - 0.05,
                    None => -1000.0,
                };
                positions.push([p.x, y, p.y]);
                let ecume = (eau.entree[c] * 6.0 + eau.vitesse(c) * 0.12).clamp(0.0, 1.0);
                let eau_c = Vec3::new(0.10, 0.19, 0.21);
                let rgb = eau_c.lerp(Vec3::splat(0.92), ecume);
                let alpha = (h / 0.04).clamp(0.0, 1.0) * (0.78 + 0.2 * ecume);
                couleurs.push([rgb.x, rgb.y, rgb.z, alpha]);
            }
        }
        let mut indices: Vec<u32> = Vec::new();
        for k in 0..nz.saturating_sub(1) {
            for i in 0..nx.saturating_sub(1) {
                let q = [i + k * nx, i + 1 + k * nx, i + (k + 1) * nx, i + 1 + (k + 1) * nx];
                if q.iter().any(|c| g.pont[*c].is_none()) || q.iter().all(|c| eau.h[*c] <= SEC_M) {
                    continue;
                }
                let [a, b, c, d] = q.map(|v| v as u32);
                indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        let n = positions.len();
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; n]);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, couleurs);
        let vide = indices.is_empty();
        mesh.insert_indices(Indices::U32(if vide { vec![0, 0, 0] } else { indices }));
        if !vide {
            mesh.compute_smooth_normals();
        }
        match nappe {
            Some(n) => {
                if let Some(mut m) = maillages.get_mut(&n.maillage) {
                    *m = mesh;
                }
            }
            None => {
                let h = maillages.add(mesh);
                commandes.spawn((
                    Name::new("Eau sur le pont"),
                    Mesh3d(h.clone()),
                    MeshMaterial3d(materiau.clone()),
                    Transform::IDENTITY,
                    NotShadowCaster,
                    bevy::camera::visibility::NoFrustumCulling,
                    ChildOf(e),
                ));
                commandes.entity(e).insert(NappePont { maillage: h });
            }
        }
    }
}
