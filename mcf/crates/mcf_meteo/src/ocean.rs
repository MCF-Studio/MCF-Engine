//! Rendu de l'océan (étapes 5a et 5b) : un maillage radial qui suit la caméra, déplacé dans le shader par la houle
//! de [`crate::houle`] et par les cascades FFT de [`crate::ocean_fft`], éclairé par le PBR de Bevy (reflets de
//! l'environnement, soleil, brouillard).
//!
//! Utilisation : ajouter [`McfOceanPlugin`] ; l'océan apparaît au niveau [`Ocean::niveau`]. Le gameplay lit la
//! hauteur de l'eau avec [`Ocean::hauteur`], ou [`crate::rivage::hauteur_eau`] près des côtes.
//!
//! Vagues de bord (étape 6) : si le jeu fournit une [`SourceFond`], la grille du rivage suit la caméra et est
//! envoyée au shader (fond, distance signée au rivage, normale) ; la houle s'atténue en eau peu profonde, les
//! vagues de bord déferlent, l'eau laisse voir le fond près du bord et l'écume borde le rivage.

use std::sync::Arc;

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bevy::tasks::futures::check_ready;
use bevy::tasks::{AsyncComputeTaskPool, Task};

use crate::MiseAJourMeteo;
use crate::coques::{CoqueEtanche, MAX_COQUES, NX, NY};
use crate::etat::EtatMeteo;
use crate::houle::Ocean;
use crate::ocean_fft::{McfOceanFftPlugin, ReglagesFft, TexturesOcean};
use crate::rivage::{
    CarteRivage, DemandeGrille, GrilleRivage, ParametresRivage, SourceFond, amplitude_houle,
    amplitude_mer_du_vent, params_bord,
};

/// Matériau de l'océan : `StandardMaterial` (couleur de l'eau profonde, réflectance) + extension.
pub type MateriauOcean = ExtendedMaterial<StandardMaterial, ExtensionOcean>;

/// Luminance minimale de l'écume (cd/m²) : un blanc d'albédo 0,9 éclairé par le ciel seul, de 5 000 lux sous
/// couverture totale à 25 000 lux par ciel dégagé (mêmes valeurs que les embruns), × `part_ciel`, la part de la
/// lumière d'un ciel de plein jour ([`crate::lumiere_ciel::part_ciel_de_jour`], 1 si `None`). C-2026-12-18-E5 :
/// sans ce facteur, la nuit, l'écume gardait sa luminance de jour (≈ 10 700 cd/m²) multipliée par l'exposition de
/// nuit : un champ de points blancs sur toute la mer.
pub fn lueur_ecume(etat: &EtatMeteo, part_ciel: Option<f32>) -> f32 {
    let part = part_ciel.filter(|p| p.is_finite()).unwrap_or(1.0).clamp(0.0, 1.0);
    let couverture = etat.couverture_nuageuse;
    let degage = if couverture.is_finite() {
        1.0 - couverture.clamp(0.0, 1.0)
    } else {
        0.0
    };
    // × 1,5, réglé à l'œil : à 1,0 l'écume restait gris-lilas sous la pluie (l'horizon clair éclaire aussi).
    1.5 * 0.9 * (5_000.0 + 20_000.0 * degage) / std::f32::consts::PI * part
}

/// Part de la lumière ambiante que l'eau reflète, dans [[`REFLET_AMBIANT_NUIT`], 1] : 1 le jour, la nuit
/// [`REFLET_AMBIANT_NUIT`]. C-2026-12-18-E5 : la lumière ambiante « nuit lisible » (2,5 cd/m², bleutée) éclaire
/// toutes les directions ; en incidence rasante, l'eau la reflète presque entière, alors que le ciel dessiné est
/// noir : au large, une bande bleu-gris, avec une ligne dure contre le ciel. La nuit, l'eau reflète la lune
/// (lumière directe) et presque rien d'autre.
pub fn reflet_ambiant(part_ciel: Option<f32>) -> f32 {
    let part = part_ciel.filter(|p| p.is_finite()).unwrap_or(1.0).clamp(0.0, 1.0);
    // Pleine valeur dès que le soleil passe ≈ 1° (part 0,03), éteinte au coucher (part 0,02 à 0°).
    let t = ((part - 0.002) / (0.03 - 0.002)).clamp(0.0, 1.0);
    REFLET_AMBIANT_NUIT + (1.0 - REFLET_AMBIANT_NUIT) * t * t * (3.0 - 2.0 * t)
}

/// Part de la lumière ambiante reflétée par l'eau la nuit (voir [`reflet_ambiant`]).
pub const REFLET_AMBIANT_NUIT: f32 = 0.08;

/// Réglages du maillage et de l'aspect.
#[derive(Resource, Reflect, Debug, Clone, PartialEq)]
#[reflect(Resource, Default)]
pub struct ReglagesOcean {
    /// Quads par côté du maillage (fixé à la création).
    pub quads: u32,
    /// Rayon couvert autour de la caméra (m).
    pub rayon: f32,
    /// Part linéaire de la répartition des sommets (le reste est en puissance 5 : dense au centre).
    pub part_lineaire: f32,
    /// Intensité de l'écume.
    pub ecume: f32,
    /// Distance (m) au-delà de laquelle la plus petite cascade (rides) ne déplace plus les sommets.
    pub lod_proche: f32,
    /// Distance (m) au-delà de laquelle les cascades FFT s'effacent (il ne reste que la houle).
    pub lod_loin: f32,
    /// Couleur du fond vu à travers l'eau peu profonde (sable clair par défaut).
    pub couleur_fond: Color,
}

impl Default for ReglagesOcean {
    fn default() -> Self {
        Self {
            quads: 512,
            rayon: 6000.0,
            part_lineaire: 0.03,
            ecume: 1.0,
            lod_proche: 50.0,
            lod_loin: 1500.0,
            couleur_fond: Color::linear_rgb(0.70, 0.62, 0.45),
        }
    }
}

/// Uniformes de l'extension (même ordre que dans `ocean.wesl`).
#[derive(ShaderType, Debug, Clone, Copy, PartialEq, Default)]
pub struct UniformesOcean {
    vague_a: [Vec4; 4],
    vague_b: [Vec4; 4],
    niveau: f32,
    temps: f32,
    rayon: f32,
    part_lineaire: f32,
    quads: f32,
    ecume: f32,
    vent: f32,
    /// Amplitude crête de la houle de Gerstner (m), pour la limiter en eau peu profonde.
    amplitude_houle: f32,
    /// Taille du motif de chaque cascade (m), w = 0 si la FFT est désactivée.
    tailles: Vec4,
    lod_proche: f32,
    lod_loin: f32,
    /// Intensité de la pluie, `[0, 1]` : ronds d'impact près de la caméra, mer plus mate.
    pluie: f32,
    /// Luminance minimale de l'écume (cd/m²), voir [`lueur_ecume`].
    lueur_ecume: f32,
    /// Grille du rivage : origine x, origine z, côté (m), 1 si active.
    rivage: Vec4,
    /// Vagues de bord : amplitude (m), longueur d'onde (m), jet de rive (m), pulsation (rad/s).
    bord: Vec4,
    /// Couleur linéaire du fond (rgb).
    couleur_fond: Vec4,
    /// Amplitude crête de la mer du vent (cascades FFT, m), pour la limiter en eau peu profonde.
    amplitude_mer_du_vent: f32,
    /// Part de la lumière ambiante reflétée par l'eau, voir [`reflet_ambiant`].
    reflet_ambiant: f32,
}

/// Extension océan du `StandardMaterial`.
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub struct ExtensionOcean {
    /// Uniformes mis à jour chaque image.
    #[uniform(100)]
    pub uniformes: UniformesOcean,
    /// Déplacement FFT (xyz) et écume (w), une couche par cascade.
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    pub deplacement: Handle<Image>,
    /// Pentes et termes du jacobien FFT.
    #[texture(103, dimension = "2d_array")]
    pub derivees: Handle<Image>,
    /// Grille du rivage : (fond, distance signée, normale x, normale z), lue sans filtrage.
    #[texture(104, sample_type = "float", filterable = false)]
    pub rivage: Handle<Image>,
    /// Coques étanches (voir [`crate::coques`]) : `[nombre, -, -, -]`, puis par coque 3 lignes de la transformation
    /// monde → coque et `[x min, y min, x max, y max]`.
    #[storage(105, read_only)]
    pub coques: Handle<ShaderBuffer>,
    /// Demi-largeurs des profils des coques, `NX × NY` par coque, par paquets de 4.
    #[storage(106, read_only)]
    pub largeurs: Handle<ShaderBuffer>,
    /// Densité d'écume des navires, directement lue par la mer.
    #[texture(107)]
    #[sampler(108)]
    pub sillages: Handle<Image>,
    /// Origine XZ, inverse de la taille et activation de la carte des sillages.
    #[uniform(109)]
    pub zone_sillages: Vec4,
}

impl MaterialExtension for ExtensionOcean {
    fn vertex_shader() -> ShaderRef {
        chemin_shader()
    }

    fn fragment_shader() -> ShaderRef {
        chemin_shader()
    }

    // Le maillage n'a de sens qu'une fois déplacé par le vertex shader : pas de prépasse ni d'ombres portées
    // (elles utiliseraient le maillage plat).
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

fn chemin_shader() -> ShaderRef {
    ShaderRef::Path(AssetPath::from_path_buf(embedded_path!("ocean.wesl")).with_source("embedded"))
}

/// Grille `quads × quads` dans `[-1, 1]²` (plan XZ), avec normales et UV.
pub fn maillage_grille(quads: u32) -> Mesh {
    let q = quads.max(1);
    let n = q + 1;
    let mut positions = Vec::with_capacity((n * n) as usize);
    let mut uvs = Vec::with_capacity((n * n) as usize);
    for z in 0..n {
        for x in 0..n {
            let u = Vec2::new(x as f32, z as f32) / q as f32;
            positions.push([u.x * 2.0 - 1.0, 0.0, u.y * 2.0 - 1.0]);
            uvs.push([u.x, u.y]);
        }
    }
    let mut indices = Vec::with_capacity((q * q * 6) as usize);
    for z in 0..q {
        for x in 0..q {
            let i = z * n + x;
            // Sens trigonométrique vu du dessus (+Y).
            indices.extend_from_slice(&[i, i + n, i + 1, i + 1, i + n, i + n + 1]);
        }
    }
    let normales = vec![[0.0, 1.0, 0.0]; positions.len()];
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normales)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices))
}

/// Plugin de rendu de l'océan. Nécessite [`crate::McfMeteoPlugin`] (qui fait avancer [`Ocean`]).
pub struct McfOceanPlugin;

impl Plugin for McfOceanPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "ocean.wesl");
        crate::charger_bruit_wesl(app);
        crate::embruns::construire(app);
        crate::sillages::construire(app);
        app.add_plugins(crate::gouttes::McfGouttesPlugin);
        app.add_plugins((MaterialPlugin::<MateriauOcean>::default(), McfOceanFftPlugin))
            .register_type::<ReglagesOcean>()
            .init_resource::<ReglagesOcean>()
            .init_resource::<ConstructionRivage>()
            .add_systems(Startup, creer_ocean)
            .add_systems(
                Update,
                (mettre_a_jour_rivage, mettre_a_jour_ocean)
                    .chain()
                    .after(crate::sillages::SystemeSillages::Emettre)
                    .after(MiseAJourMeteo),
            )
            // Après la propagation des transformations : la coque est à sa place de cette image.
            .add_systems(
                PostUpdate,
                envoyer_coques.after(bevy::transform::TransformSystems::Propagate),
            );
    }
}

/// Marque l'entité de la surface de l'océan.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct SurfaceOcean;

/// Tampons des coques étanches, partagés par toutes les surfaces d'océan.
#[derive(Resource, Debug, Clone)]
pub struct TamponsCoques {
    coques: Handle<ShaderBuffer>,
    largeurs: Handle<ShaderBuffer>,
}

/// Taille du tampon des coques (vec4).
const TAILLE_COQUES: usize = 1 + MAX_COQUES * 4;
/// Taille du tampon des demi-largeurs (vec4).
const TAILLE_LARGEURS: usize = MAX_COQUES * NX * NY / 4;

fn creer_ocean(
    mut commandes: Commands,
    reglages: Res<ReglagesOcean>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<MateriauOcean>>,
    textures: Res<TexturesOcean>,
    mut images: ResMut<Assets<Image>>,
    mut tampons: ResMut<Assets<ShaderBuffer>>,
    mut sillages: ResMut<crate::sillages::SillagesEau>,
) {
    crate::sillages::creer_image(&mut sillages, &mut images);
    let coques = TamponsCoques {
        coques: tampons.add(ShaderBuffer::from(vec![[0.0_f32; 4]; TAILLE_COQUES])),
        largeurs: tampons.add(ShaderBuffer::from(vec![[0.0_f32; 4]; TAILLE_LARGEURS])),
    };
    commandes.insert_resource(coques.clone());
    let rivage = images.add(image_rivage(
        1,
        vec![[0.0, -LOIN, 0.0, 0.0], [0.0; 4]],
        Vec4::ZERO,
    ));
    commandes.insert_resource(TextureRivage(rivage.clone()));
    let eau = StandardMaterial {
        // Eau profonde : bleu océan sombre (lumière diffusée sous la surface, le rouge absorbé) ; le reflet du ciel et
        // la diffusion turquoise des crêtes (`ocean.wesl`) font le reste.
        base_color: Color::linear_rgb(0.004, 0.030, 0.080),
        perceptual_roughness: 0.05,
        // F0 de l'eau ≈ 0,02 (réflectance 0,5 = F0 0,04).
        reflectance: 0.35,
        double_sided: true,
        cull_mode: None,
        ..default()
    };
    commandes.spawn((
        Name::new("Océan"),
        SurfaceOcean,
        Mesh3d(maillages.add(maillage_grille(reglages.quads))),
        MeshMaterial3d(materiaux.add(MateriauOcean {
            base: eau,
            extension: ExtensionOcean {
                uniformes: UniformesOcean::default(),
                deplacement: textures.deplacement.clone(),
                derivees: textures.derivees.clone(),
                rivage,
                coques: coques.coques,
                largeurs: coques.largeurs,
                sillages: sillages.image.clone(),
                zone_sillages: Vec4::ZERO,
            },
        })),
        Transform::IDENTITY,
        NoFrustumCulling,
        NotShadowCaster,
    ));
}

const LOIN: f32 = crate::rivage::LOIN_DU_RIVAGE;

/// Texture de la grille du rivage (une case pour « pas de rivage »).
#[derive(Resource, Debug, Clone)]
pub struct TextureRivage(pub Handle<Image>);

/// Image du rivage : `n` lignes de `2n` texels (deux moitiés côte à côte, voir `GrilleRivage::donnees_gpu`), puis
/// une ligne dont le 1er texel porte `grille` (origine x, origine z, côté, 1 si active). Le matériau météo lit la
/// grille là, pas dans ses uniformes (C-2026-12-15-E3). Même taille d'une grille à l'autre : Bevy récrit la même
/// texture GPU.
pub(crate) fn image_rivage(n: u32, donnees: Vec<[f32; 4]>, grille: Vec4) -> Image {
    let mut ligne = vec![[0.0_f32; 4]; 2 * n as usize];
    ligne[0] = grille.to_array();
    let octets: Vec<u8> = donnees
        .iter()
        .chain(&ligne)
        .flat_map(|c| c.iter().flat_map(|v| v.to_le_bytes()))
        .collect();
    Image::new(
        Extent3d {
            width: 2 * n,
            height: n + 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        octets,
        TextureFormat::Rgba32Float,
        RenderAssetUsages::default(),
    )
}

/// Grille du rivage en cours de construction en tâche de fond.
#[derive(Resource, Default)]
struct ConstructionRivage(Option<(DemandeGrille, Task<GrilleRivage>)>);

/// Suit la caméra météo (`CameraMeteo`, sinon la première `Camera3d`) et renvoie la grille au GPU quand elle est reconstruite.
///
/// Une reconstruction coûte ~15 ms (256 × 256 appels au fond + transformée de distance) : faite dans l'image,
/// elle faisait un à-coup tous les 128 m de caméra (mesuré au banc, RTX 3070). Elle tourne maintenant en tâche
/// de fond ; l'ancienne grille, qui couvre encore la caméra (décalage d'un quart de grille), reste en place
/// jusqu'à la fin. Première grille et changement de source ou de réglages : construites tout de suite.
fn mettre_a_jour_rivage(
    source: Option<Res<SourceFond>>,
    parametres: Res<ParametresRivage>,
    ocean: Res<Ocean>,
    cameras: Query<(&GlobalTransform, Has<crate::CameraMeteo>), With<Camera3d>>,
    texture: Option<Res<TextureRivage>>,
    mut carte: ResMut<CarteRivage>,
    mut construction: ResMut<ConstructionRivage>,
    mut images: ResMut<Assets<Image>>,
) {
    // Caméra météo désignée (l'éditeur a aussi une vue Plan), voir `CameraMeteo`.
    let centre = crate::centre_meteo(&cameras).xz();
    let forcer = source.as_ref().is_some_and(|s| s.is_changed()) || parametres.is_changed();
    let mut change = false;
    match source.as_deref() {
        None => {
            construction.0 = None;
            change = carte.installer(None);
        }
        Some(source) => {
            if let Some((_, tache)) = construction.0.as_mut()
                && let Some(g) = check_ready(tache)
            {
                construction.0 = None;
                change |= carte.installer(Some(g));
            }
            if let Some(d) = carte.demande(centre, ocean.niveau, &parametres, forcer) {
                if forcer || carte.grille().is_none() {
                    construction.0 = None;
                    change |= carte.installer(Some(d.construire(source.0.as_ref())));
                } else if !construction.0.as_ref().is_some_and(|(e, _)| e.meme_grille(&d)) {
                    // Nouvelle demande (la précédente, périmée, est abandonnée).
                    let fond = source.0.clone();
                    let tache = AsyncComputeTaskPool::get().spawn(async move { d.construire(fond.as_ref()) });
                    construction.0 = Some((d, tache));
                }
            }
        }
    }
    if !change {
        return;
    }
    let Some(texture) = texture else {
        return;
    };
    let image = match carte.grille() {
        Some(g) => image_rivage(
            g.n(),
            g.donnees_gpu(),
            Vec4::new(g.origine().x, g.origine().y, g.taille_m(), 1.0),
        ),
        None => image_rivage(1, vec![[0.0, -LOIN, 0.0, 0.0], [0.0; 4]], Vec4::ZERO),
    };
    if let Some(mut i) = images.get_mut(&texture.0) {
        *i = image;
    }
}

/// Uniformes de l'image (fonction pure).
pub fn calculer_uniformes(
    ocean: &Ocean,
    etat: &EtatMeteo,
    reglages: &ReglagesOcean,
    fft: &ReglagesFft,
    carte: &CarteRivage,
    rivage: &ParametresRivage,
    part_ciel: Option<f32>,
) -> UniformesOcean {
    let grille = carte
        .grille()
        .map(|g| Vec4::new(g.origine().x, g.origine().y, g.taille_m(), 1.0))
        .unwrap_or(Vec4::ZERO);
    let b = params_bord(etat, rivage);
    let fond = reglages.couleur_fond.to_linear();
    let (vague_a, vague_b) = ocean.uniformes_vagues();
    UniformesOcean {
        vague_a,
        vague_b,
        niveau: ocean.niveau,
        temps: ocean.temps(),
        rayon: reglages.rayon,
        part_lineaire: reglages.part_lineaire.clamp(0.001, 1.0),
        quads: reglages.quads.max(1) as f32,
        ecume: reglages.ecume,
        vent: etat.vent_vitesse,
        amplitude_houle: amplitude_houle(ocean),
        tailles: Vec4::new(fft.tailles[0], fft.tailles[1], fft.tailles[2], 1.0),
        lod_proche: reglages.lod_proche,
        lod_loin: reglages.lod_loin,
        pluie: etat.pluie().clamp(0.0, 1.0),
        lueur_ecume: lueur_ecume(etat, part_ciel),
        rivage: grille,
        bord: Vec4::new(b.amplitude, b.longueur, b.jet, b.omega),
        couleur_fond: Vec4::new(fond.red, fond.green, fond.blue, 1.0),
        amplitude_mer_du_vent: amplitude_mer_du_vent(ocean),
        reflet_ambiant: reflet_ambiant(part_ciel),
    }
}

fn mettre_a_jour_ocean(
    ocean: Res<Ocean>,
    etat: Res<EtatMeteo>,
    reglages: Res<ReglagesOcean>,
    fft: Res<ReglagesFft>,
    carte: Res<CarteRivage>,
    rivage: Res<ParametresRivage>,
    surfaces: Query<&MeshMaterial3d<MateriauOcean>, With<SurfaceOcean>>,
    mut materiaux: ResMut<Assets<MateriauOcean>>,
    sillages: Res<crate::sillages::SillagesEau>,
    lumieres: Query<(&DirectionalLight, &GlobalTransform)>,
) {
    let part_ciel = crate::lumiere_ciel::part_ciel_de_jour(lumieres.iter());
    let u = calculer_uniformes(&ocean, &etat, &reglages, &fft, &carte, &rivage, part_ciel);
    for m in &surfaces {
        if let Some(mut mat) = materiaux.get_mut(&m.0) {
            mat.extension.uniformes = u;
            mat.extension.zone_sillages = sillages.zone;
        }
    }
}

/// Envoie au GPU les coques étanches visibles les plus proches de la caméra météo : transformations à chaque
/// image, profils seulement quand la liste des coques change.
#[allow(clippy::type_complexity)]
fn envoyer_coques(
    coques: Query<(&CoqueEtanche, &GlobalTransform, Option<&InheritedVisibility>)>,
    cameras: Query<(&GlobalTransform, Has<crate::CameraMeteo>), With<Camera3d>>,
    tampons: Option<Res<TamponsCoques>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut envoyees: Local<Vec<usize>>,
    mut vide: Local<bool>,
) {
    let Some(tampons) = tampons else { return };
    let centre = crate::centre_meteo(&cameras);
    let mut proches: Vec<(f32, &CoqueEtanche, &GlobalTransform)> = coques
        .iter()
        .filter(|(_, _, v)| v.is_none_or(|v| v.get()))
        .map(|(c, t, _)| (t.translation().distance_squared(centre), c, t))
        .collect();
    if proches.is_empty() && *vide {
        return;
    }
    *vide = proches.is_empty();
    proches.sort_by(|a, b| a.0.total_cmp(&b.0));
    proches.truncate(MAX_COQUES);
    let mut donnees = vec![[0.0_f32; 4]; TAILLE_COQUES];
    donnees[0][0] = proches.len() as f32;
    for (k, (_, c, t)) in proches.iter().enumerate() {
        // Monde → coque : lignes de la matrice affine inverse.
        let m = Mat4::from(t.affine().inverse());
        let base = 1 + k * 4;
        for r in 0..3 {
            donnees[base + r] = m.row(r).to_array();
        }
        donnees[base + 3] = [c.0.min.x, c.0.min.y, c.0.max.x, c.0.max.y];
    }
    if let Some(mut b) = buffers.get_mut(&tampons.coques)
        && let Some(d) = b.cast_slice_mut::<[f32; 4]>()
    {
        d.copy_from_slice(&donnees);
    }
    let liste: Vec<usize> = proches
        .iter()
        .map(|(_, c, _)| Arc::as_ptr(&c.0) as usize)
        .collect();
    if *envoyees != liste {
        let mut largeurs = vec![0.0_f32; TAILLE_LARGEURS * 4];
        for (k, (_, c, _)) in proches.iter().enumerate() {
            largeurs[k * NX * NY..(k + 1) * NX * NY].copy_from_slice(&c.0.largeurs);
        }
        if let Some(mut b) = buffers.get_mut(&tampons.largeurs)
            && let Some(d) = b.cast_slice_mut::<f32>()
        {
            d.copy_from_slice(&largeurs);
        }
        *envoyees = liste;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C-2026-12-18-E5 : la nuit (soleil à −44,6°, capture d'Aroun), l'écume n'a plus sa luminance de jour et
    /// l'eau ne reflète presque plus la lumière ambiante ; le jour et sans lumière, rien ne change.
    #[test]
    fn la_nuit_ecume_sombre_et_reflet_ambiant_faible() {
        let clair = crate::etat::PresetMeteo::Clair.etat();
        let jour = lueur_ecume(&clair, None);
        assert!(jour > 5_000.0, "{jour}");
        assert_eq!(lueur_ecume(&clair, Some(1.0)), jour);
        assert_eq!(lueur_ecume(&clair, Some(f32::NAN)), jour);
        // Nuit : la lune seule (5,6 lux, part du ciel < 1e-4) ; sous une exposition de nuit (EV 3), l'écume ne
        // dépasse pas 0,1 en valeur linéaire avant le tonemapping (avant : ≈ 1 100).
        let nuit = lueur_ecume(&clair, Some(5e-5));
        let exposition_ev3 = 1.0 / (1.2 * 8.0);
        assert!(nuit * exposition_ev3 < 0.1, "{nuit}");
        assert_eq!(reflet_ambiant(Some(0.0)), REFLET_AMBIANT_NUIT);
        assert_eq!(reflet_ambiant(Some(5e-5)), REFLET_AMBIANT_NUIT);
        assert_eq!(reflet_ambiant(Some(0.5)), 1.0);
        assert_eq!(reflet_ambiant(None), 1.0);
        let mut avant = 0.0;
        for k in 0..=100 {
            let r = reflet_ambiant(Some(k as f32 * 0.001));
            assert!(
                r >= avant && (REFLET_AMBIANT_NUIT..=1.0).contains(&r),
                "{k} : {r}"
            );
            avant = r;
        }
    }

    /// La grille est dans la dernière ligne de l'image, pas dans les uniformes du matériau météo (E3).
    #[test]
    fn image_rivage_porte_la_grille() {
        let n = 4;
        let donnees = vec![[1.0_f32, 2.0, 3.0, 4.0]; 2 * n * n];
        let grille = Vec4::new(-512.0, 256.0, 512.0, 1.0);
        let img = image_rivage(n as u32, donnees, grille);
        assert_eq!((img.width(), img.height()), (2 * n as u32, n as u32 + 1));
        let data = img.data.as_ref().expect("données");
        assert_eq!(data.len(), 2 * n * (n + 1) * 16);
        let f = |i: usize| f32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().expect("4 octets"));
        let debut = 2 * n * n * 4;
        assert_eq!(
            [f(debut), f(debut + 1), f(debut + 2), f(debut + 3)],
            grille.to_array()
        );
        assert_eq!(f(debut - 1), 4.0, "dernier texel de la grille intact");
    }

    /// La première grille est construite tout de suite ; quand la caméra s'éloigne, l'ancienne reste en place
    /// pendant que la nouvelle se construit en tâche de fond, puis elle est remplacée.
    #[test]
    fn rivage_reconstruit_en_tache_de_fond() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .insert_resource(SourceFond::new(|x, _| x * 0.05))
            .insert_resource(ParametresRivage {
                taille: 64,
                ..default()
            })
            .init_resource::<Ocean>()
            .init_resource::<CarteRivage>()
            .init_resource::<ConstructionRivage>()
            .add_systems(Update, mettre_a_jour_rivage);
        let camera = app
            .world_mut()
            .spawn((Camera3d::default(), GlobalTransform::IDENTITY))
            .id();
        app.update();
        let carte = app.world().resource::<CarteRivage>();
        let o0 = carte.grille().expect("première grille tout de suite").origine();
        let g0 = carte.generation();

        app.world_mut()
            .entity_mut(camera)
            .insert(GlobalTransform::from_translation(Vec3::new(300.0, 0.0, 0.0)));
        app.update();
        let mut images = 1;
        loop {
            let carte = app.world().resource::<CarteRivage>();
            if carte.generation() != g0 {
                break;
            }
            // Ancienne grille gardée en attendant.
            assert_eq!(carte.grille().expect("grille gardée").origine(), o0);
            assert!(images < 500, "grille jamais reconstruite");
            std::thread::sleep(std::time::Duration::from_millis(2));
            app.update();
            images += 1;
        }
        let carte = app.world().resource::<CarteRivage>();
        assert_eq!(carte.generation(), g0 + 1);
        assert!(carte.echantillonner(Vec2::new(300.0, 0.0)).is_some());
        assert!(app.world().resource::<ConstructionRivage>().0.is_none());
    }
}
