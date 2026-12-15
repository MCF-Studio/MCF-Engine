//! Imposteurs de la végétation lointaine (N3-3, `mcf/docs/streaming-bati.md`, « Imposteurs ») : un atlas de
//! [`TUILES`] angles autour de l'axe vertical, couleur et normale, rendu par le moteur au premier besoin d'une espèce,
//! puis affiché par les lots instanciés ([`super::instances`], shader `IMPOSTEUR` : carré tourné vers la caméra,
//! fondu des deux angles voisins, même éclairage que les autres lots).
//!
//! Cuisson ([`cuire`]) : les primitives du modèle sont posées deux fois loin sous la carte, sur deux calques à part
//! ([`COUCHE_COULEUR`], [`COUCHE_NORMALES`]) : une fois avec le matériau sans éclairage (couleur de base, découpe
//! alpha), une fois avec [`MateriauNormales`] (normale du modèle codée 0..1). 2 × [`TUILES`] caméras orthographiques
//! rendent chacune une tuile ([`COTE_TUILE`] px) de l'atlas (`Viewport`). La tuile `k` regarde le modèle depuis
//! `(sin θk, 0, cos θk)`, `θk = k × 2π / TUILES` (même convention que le shader).
//!
//! Étalement (pire image de 309 ms avec les 16 vues dans la même image, essai du 2026-12-15) : une seule paire de
//! caméras (couleur + normales d'une tuile) est active par image. La tuile 0 reste active (et efface l'atlas) tant
//! que les textures du modèle ne sont pas chargées ou qu'un pipeline compile, puis [`IMAGES_STABLES`] images de
//! plus ; ensuite chaque image rend la tuile suivante, sans effacer l'atlas (sortie en `Load`). Après la dernière
//! tuile, la racine de la cuisson disparaît (caméras et primitives) : l'atlas reste au GPU, plus aucun coût par
//! image.
//!
//! Écarts à la spec (assumés, à revoir par la mesure) : tuiles de 64 px (pas 256 : vu à plus de 1 000 m, un arbre
//! couvre 5 à 20 px ; l'atlas n'a pas de mipmaps, le shader lit 2 × 2 texels) ; vue latérale sans tangage (pas 10°) ;
//! pas de cache disque (une cuisson coûte quelques images par espèce, au premier besoin).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::{
    asset::{RenderAssetUsages, embedded_asset, embedded_path},
    camera::{
        CameraOutputMode, ClearColorConfig, RenderTarget, ScalingMode, Viewport, primitives::MeshAabb,
        visibility::RenderLayers,
    },
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    image::ImageSampler,
    light::{NotShadowCaster, NotShadowReceiver},
    material::OpaqueRendererMethod,
    math::Affine3A,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        gpu_readback::{ReadbackComplete, ReadbackOnce},
        render_resource::{AsBindGroup, PipelineCache, TextureFormat, TextureUsages},
    },
    shader::ShaderRef,
};

/// Angles autour de l'axe vertical (tuiles de l'atlas, de gauche à droite).
pub const TUILES: u32 = 8;
/// Côté d'une tuile (px).
pub const COTE_TUILE: u32 = 64;
/// Calque des primitives et des caméras de la cuisson des couleurs (hors des calques de l'éditeur et du jeu).
pub const COUCHE_COULEUR: usize = 29;
/// Calque de la cuisson des normales.
pub const COUCHE_NORMALES: usize = 30;
/// Images de suite, textures chargées et pipelines au repos, avant la fin d'une cuisson.
pub const IMAGES_STABLES: u32 = 3;
/// Images au plus pour une cuisson (textures jamais chargées : fin quand même, avec un avertissement).
pub const IMAGES_MAX: u32 = 900;
/// Profondeur sous la carte où les cuissons sont posées (m).
const PROFONDEUR_M: f32 = -50_000.0;
/// Écart entre deux cuissons simultanées (m) : un modèle tient dans un carré bien plus petit.
const ECART_M: f32 = 400.0;

/// Matériau de la cuisson des normales : le `StandardMaterial` du modèle (découpe alpha, double face) dont le
/// fragment écrit la normale (repère du modèle, codée 0..1) au lieu de la couleur.
pub type MateriauNormales = ExtendedMaterial<StandardMaterial, ExtensionNormales>;

/// Extension de [`MateriauNormales`] (aucune donnée).
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct ExtensionNormales {}

impl MaterialExtension for ExtensionNormales {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            bevy::asset::AssetPath::from_path_buf(embedded_path!("imposteurs_normales.wesl"))
                .with_source("embedded"),
        )
    }
}

/// Atlas d'un imposteur et cadrage du carré (repère du modèle, échelle 1).
#[derive(Clone, Debug, PartialEq)]
pub struct Imposteur {
    /// Atlas des couleurs (sRGB, alpha = couverture).
    pub couleur: Handle<Image>,
    /// Atlas des normales (repère du modèle, codées 0..1).
    pub normales: Handle<Image>,
    /// Centre du carré (m).
    pub centre: Vec3,
    /// Côté du carré (m).
    pub taille: f32,
}

impl Imposteur {
    /// Rayon autour de l'origine du modèle (m, échelle 1) : boîte des lots.
    pub fn rayon(&self) -> f32 {
        self.centre.length() + self.taille * core::f32::consts::FRAC_1_SQRT_2
    }
}

/// Une primitive à cuire : maillage, matériau du modèle, pose dans le modèle.
pub struct PieceCuisson {
    /// Maillage.
    pub maillage: Handle<Mesh>,
    /// Matériau du modèle (celui des entités proches, sans la météo).
    pub materiau: StandardMaterial,
    /// Pose dans le repère du modèle.
    pub local: Affine3A,
}

/// Racine d'une cuisson en cours : ses enfants sont les primitives et les caméras.
#[derive(Component)]
pub struct CuissonImposteur {
    /// Textures du modèle à attendre.
    textures: Vec<Handle<Image>>,
    /// Images de suite où tout est prêt.
    stables: u32,
    /// Images depuis la pose.
    images: u32,
    /// Numéro de la cuisson et atlas (couleur, normales) : relus en fin de cuisson si `MCF_IMPOSTEUR_PNG`.
    rang: u32,
    atlas: [Handle<Image>; 2],
    /// Caméras de chaque tuile (couleur, normales), activées une paire par image.
    cameras: Vec<[Entity; 2]>,
    /// Tuile active (paire de caméras de `cameras`).
    tuile: u32,
}

/// Étape de la cuisson à l'image suivante (calcul pur de [`suivre_cuissons`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Etape {
    /// Tuile 0 active : attendre textures et pipelines.
    Attendre,
    /// Passer à cette tuile (la précédente est rendue).
    Tuile(u32),
    /// Toutes les tuiles sont rendues : fin.
    Fin,
    /// Textures ou pipelines jamais prêts : fin avec un avertissement.
    Abandon,
}

/// Étape suivante d'une cuisson : `tuile` active, `stables` images prêtes de suite, `images` depuis la pose.
fn etape(tuile: u32, stables: u32, images: u32) -> Etape {
    if tuile > 0 {
        if tuile + 1 < TUILES {
            Etape::Tuile(tuile + 1)
        } else {
            Etape::Fin
        }
    } else if stables >= IMAGES_STABLES {
        if TUILES > 1 { Etape::Tuile(1) } else { Etape::Fin }
    } else if images >= IMAGES_MAX {
        Etape::Abandon
    } else {
        Etape::Attendre
    }
}

/// Pipelines au repos (aucun en compilation) à l'image précédente : écrit par le monde de rendu.
#[derive(Resource, Clone, Default)]
struct PipelinesAuRepos(Arc<AtomicBool>);

/// Cuisson des imposteurs : matériau des normales, suivi des cuissons.
pub struct McfImposteursPlugin;

impl Plugin for McfImposteursPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "imposteurs_normales.wesl");
        let repos = PipelinesAuRepos::default();
        app.add_plugins(MaterialPlugin::<MateriauNormales>::default())
            .insert_resource(repos.clone())
            .add_systems(Update, suivre_cuissons);
        if let Some(rendu) = app.get_sub_app_mut(RenderApp) {
            rendu
                .insert_resource(repos)
                .add_systems(Render, noter_repos.in_set(RenderSystems::Cleanup));
        }
    }
}

fn noter_repos(cache: Res<PipelineCache>, repos: Res<PipelinesAuRepos>) {
    repos
        .0
        .store(cache.waiting_pipelines().next().is_none(), Ordering::Relaxed);
}

/// Cadrage d'un modèle de boîte `min..max` (repère du modèle) : centre et côté du carré. Le côté couvre la
/// diagonale horizontale (le modèle tourne) et la hauteur, plus 4 %. `None` : boîte vide ou non finie.
pub fn cadrage(min: Vec3, max: Vec3) -> Option<(Vec3, f32)> {
    if !min.is_finite() || !max.is_finite() || max.cmplt(min).any() {
        return None;
    }
    let e = max - min;
    let cote = Vec2::new(e.x, e.z).length().max(e.y) * 1.04;
    (cote > 1e-3).then_some(((min + max) * 0.5, cote))
}

/// Boîte des primitives dans le repère du modèle. `None` : aucune boîte lisible.
pub fn boite_modele(pieces: &[PieceCuisson], maillages: &Assets<Mesh>) -> Option<(Vec3, Vec3)> {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for p in pieces {
        let Some(b) = maillages.get(&p.maillage).and_then(MeshAabb::get_aabb) else {
            continue;
        };
        let (c, h) = (Vec3::from(b.center), Vec3::from(b.half_extents));
        for coin in 0..8u8 {
            let s = Vec3::new(
                if coin & 1 == 0 { -1.0 } else { 1.0 },
                if coin & 2 == 0 { -1.0 } else { 1.0 },
                if coin & 4 == 0 { -1.0 } else { 1.0 },
            );
            let q = p.local.transform_point3(c + h * s);
            min = min.min(q);
            max = max.max(q);
        }
    }
    min.is_finite().then_some((min, max))
}

/// Direction de vue de la tuile `k` dans le repère du modèle : `(sin θk, 0, cos θk)`.
pub fn direction_tuile(k: u32) -> Vec3 {
    let theta = k as f32 * core::f32::consts::TAU / TUILES as f32;
    let (s, c) = bevy::math::ops::sin_cos(theta);
    Vec3::new(s, 0.0, c)
}

/// Atlas vide (rendu par les caméras de la cuisson, lu par le shader des lots).
fn atlas(srgb: bool) -> Image {
    let mut image = Image::new_target_texture(
        TUILES * COTE_TUILE,
        COTE_TUILE,
        TextureFormat::Rgba8Unorm,
        srgb.then_some(TextureFormat::Rgba8UnormSrgb),
    );
    image.asset_usage = RenderAssetUsages::RENDER_WORLD;
    // Relecture possible (essai `MCF_IMPOSTEUR_PNG`).
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    image.sampler = ImageSampler::linear();
    image
}

/// Lance la cuisson d'un imposteur. `rang` : numéro de la cuisson (place sous la carte, ordre des caméras ;
/// distinct pour deux cuissons simultanées). Rend la racine de la cuisson et l'imposteur (atlas encore vides).
/// `None` : aucune primitive ou boîte illisible.
#[allow(clippy::too_many_arguments)]
pub fn cuire(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    standards: &mut Assets<StandardMaterial>,
    normales: &mut Assets<MateriauNormales>,
    maillages: &Assets<Mesh>,
    pieces: &[PieceCuisson],
    rang: u32,
) -> Option<(Entity, Imposteur)> {
    let (min, max) = boite_modele(pieces, maillages)?;
    let (centre, taille) = cadrage(min, max)?;
    let couleur = images.add(atlas(true));
    let atlas_normales = images.add(atlas(false));
    let place = Vec3::new(
        (rang % 64) as f32 * ECART_M,
        PROFONDEUR_M,
        (rang / 64 % 64) as f32 * ECART_M,
    );
    let textures = pieces
        .iter()
        .filter_map(|p| p.materiau.base_color_texture.clone())
        .collect();
    let racine = commands
        .spawn((
            Name::new("Cuisson d'imposteur"),
            Transform::from_translation(place),
            Visibility::default(),
        ))
        .id();
    for p in pieces {
        let pose = Transform::from_matrix(Mat4::from(p.local));
        let mut sans_eclairage = p.materiau.clone();
        sans_eclairage.unlit = true;
        sans_eclairage.opaque_render_method = OpaqueRendererMethod::Forward;
        let mut base_normales = p.materiau.clone();
        base_normales.opaque_render_method = OpaqueRendererMethod::Forward;
        commands.spawn((
            Mesh3d(p.maillage.clone()),
            MeshMaterial3d(standards.add(sans_eclairage)),
            pose,
            RenderLayers::layer(COUCHE_COULEUR),
            NotShadowCaster,
            NotShadowReceiver,
            ChildOf(racine),
        ));
        commands.spawn((
            Mesh3d(p.maillage.clone()),
            MeshMaterial3d(normales.add(MateriauNormales {
                base: base_normales,
                extension: ExtensionNormales {},
            })),
            pose,
            RenderLayers::layer(COUCHE_NORMALES),
            NotShadowCaster,
            NotShadowReceiver,
            ChildOf(racine),
        ));
    }
    // Ordre : chaque atlas est rendu par ses 8 caméras, une tuile par image (étalement, voir l'en-tête).
    let base_ordre = -1_000_000 + rang as isize * 2 * TUILES as isize;
    let mut cameras = vec![[Entity::PLACEHOLDER; 2]; TUILES as usize];
    for (n, (cible, couche)) in [
        (couleur.clone(), COUCHE_COULEUR),
        (atlas_normales.clone(), COUCHE_NORMALES),
    ]
    .into_iter()
    .enumerate()
    {
        for k in 0..TUILES {
            let oeil = centre + direction_tuile(k) * (2.0 * taille);
            cameras[k as usize][n] = commands
                .spawn((
                    Camera3d::default(),
                    Camera {
                        order: base_ordre + (n as isize) * TUILES as isize + k as isize,
                        is_active: k == 0,
                        // Texture de travail de la vue : effacée à chaque image (une seule tuile par image, seule la
                        // zone du `Viewport` est recopiée dans l'atlas).
                        clear_color: ClearColorConfig::Custom(Color::NONE),
                        viewport: Some(Viewport {
                            physical_position: UVec2::new(k * COTE_TUILE, 0),
                            physical_size: UVec2::splat(COTE_TUILE),
                            ..default()
                        }),
                        // La sortie (atlas) est effacée au premier passage de l'image avec cette couleur : par la tuile
                        // 0 seulement, les suivantes gardent les tuiles déjà rendues. Par défaut, c'est la
                        // `ClearColor` de l'app, opaque : fond des tuiles plein et sombre (imposteurs noirs du 15/12).
                        output_mode: CameraOutputMode::Write {
                            blend_state: None,
                            clear_color: if k == 0 {
                                ClearColorConfig::Custom(Color::NONE)
                            } else {
                                ClearColorConfig::None
                            },
                        },
                        ..default()
                    },
                    RenderTarget::Image(cible.clone().into()),
                    Projection::Orthographic(OrthographicProjection {
                        scaling_mode: ScalingMode::Fixed {
                            width: taille,
                            height: taille,
                        },
                        near: 0.0,
                        far: 4.0 * taille,
                        ..OrthographicProjection::default_3d()
                    }),
                    Transform::from_translation(oeil).looking_at(centre, Vec3::Y),
                    Tonemapping::None,
                    DebandDither::Disabled,
                    Msaa::Off,
                    RenderLayers::layer(couche),
                    ChildOf(racine),
                ))
                .id();
        }
    }
    // Suivi posé après les caméras (même file de commandes que la racine : présent dès l'image suivante).
    commands.entity(racine).insert(CuissonImposteur {
        textures,
        stables: 0,
        images: 0,
        rang,
        atlas: [couleur.clone(), atlas_normales.clone()],
        cameras,
        tuile: 0,
    });
    Some((
        racine,
        Imposteur {
            couleur,
            normales: atlas_normales,
            centre,
            taille,
        },
    ))
}

/// Suit les cuissons (voir [`etape`]) : tuile 0 jusqu'à textures chargées et pipelines au repos pendant
/// [`IMAGES_STABLES`] images, puis une tuile par image, ou [`IMAGES_MAX`] atteint. À la fin, la racine disparaît
/// avec ses enfants.
fn suivre_cuissons(
    mut commands: Commands,
    images: Res<Assets<Image>>,
    repos: Res<PipelinesAuRepos>,
    mut cuissons: Query<(Entity, &mut CuissonImposteur)>,
    mut cameras: Query<&mut Camera>,
) {
    let au_repos = repos.0.load(Ordering::Relaxed);
    for (e, mut c) in &mut cuissons {
        c.images += 1;
        let pret = c.images > 1 && au_repos && c.textures.iter().all(|t| images.contains(t.id()));
        c.stables = if pret { c.stables + 1 } else { 0 };
        match etape(c.tuile, c.stables, c.images) {
            Etape::Attendre => {}
            Etape::Tuile(k) => {
                for (t, paire) in c.cameras.iter().enumerate() {
                    for cam in paire {
                        if let Ok(mut cam) = cameras.get_mut(*cam) {
                            cam.is_active = t == k as usize;
                        }
                    }
                }
                c.tuile = k;
            }
            Etape::Fin => {
                if let Ok(dossier) = std::env::var("MCF_IMPOSTEUR_PNG") {
                    relire_atlas(&mut commands, &dossier, &c);
                }
                commands.entity(e).despawn();
            }
            Etape::Abandon => {
                warn!(
                    "imposteur : cuisson arrêtée après {IMAGES_MAX} images (textures ou pipelines pas prêts)"
                );
                commands.entity(e).despawn();
            }
        }
    }
}

/// Essai (`MCF_IMPOSTEUR_PNG=<dossier>`) : relit les deux atlas cuits et les écrit dans le dossier, en
/// `imposteur_<rang>_<couleur|normales>.ppm` (RVB) et `.pgm` (alpha). Diagnostic des imposteurs noirs (essai du
/// 2026-12-15) : voir ce que la cuisson a vraiment rendu, avant toute correction.
fn relire_atlas(commands: &mut Commands, dossier: &str, c: &CuissonImposteur) {
    let (l, h) = ((TUILES * COTE_TUILE) as usize, COTE_TUILE as usize);
    for (atlas, nom) in c.atlas.iter().zip(["couleur", "normales"]) {
        let base = std::path::Path::new(dossier).join(format!("imposteur_{}_{nom}", c.rang));
        commands
            .spawn(ReadbackOnce::texture(atlas.clone()))
            .observe(move |lecture: On<ReadbackComplete>| {
                // Rgba8 : 4 octets par pixel ; une ligne de 512 px = 2 048 octets, déjà alignée sur 256.
                let px = lecture.data.as_chunks::<4>().0.iter().take(l * h);
                let mut rvb = format!("P6 {l} {h} 255\n").into_bytes();
                let mut alpha = format!("P5 {l} {h} 255\n").into_bytes();
                for p in px {
                    rvb.extend_from_slice(&p[..3]);
                    alpha.push(p[3]);
                }
                let ecrire = |ext: &str, octets: &[u8]| {
                    if let Err(e) = std::fs::write(base.with_extension(ext), octets) {
                        warn!("imposteur : atlas non écrit ({e})");
                    }
                };
                ecrire("ppm", &rvb);
                ecrire("pgm", &alpha);
            });
    }
}

/// Carré unité de l'imposteur (x, y dans ±0,5, normale +Z) : le shader le tourne et le met à l'échelle.
pub fn carre() -> Mesh {
    Mesh::from(Rectangle::new(1.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cadrage_couvre_la_diagonale_et_la_hauteur() {
        let (c, cote) = cadrage(Vec3::new(-3.0, 0.0, -4.0), Vec3::new(3.0, 8.0, 4.0)).expect("boîte");
        assert_eq!(c, Vec3::new(0.0, 4.0, 0.0));
        // Diagonale horizontale 10 m > hauteur 8 m.
        assert!((cote - 10.4).abs() < 1e-4, "{cote}");
        let (_, haut) = cadrage(Vec3::new(-1.0, 0.0, -1.0), Vec3::new(1.0, 20.0, 1.0)).expect("boîte");
        assert!((haut - 20.8).abs() < 1e-4, "{haut}");
        assert!(cadrage(Vec3::ONE, Vec3::ZERO).is_none());
        assert!(cadrage(Vec3::ZERO, Vec3::ZERO).is_none());
        assert!(cadrage(Vec3::NAN, Vec3::ONE).is_none());
    }

    #[test]
    fn directions_des_tuiles() {
        assert!(direction_tuile(0).abs_diff_eq(Vec3::Z, 1e-6));
        assert!(direction_tuile(2).abs_diff_eq(Vec3::X, 1e-6));
        assert!(direction_tuile(4).abs_diff_eq(-Vec3::Z, 1e-6));
        // Même convention que le shader : atan2(d.x, d.z) / (2π / 8) = k.
        for k in 0..TUILES {
            let d = direction_tuile(k);
            let mut f = bevy::math::ops::atan2(d.x, d.z) / (core::f32::consts::TAU / TUILES as f32);
            if f < -1e-4 {
                f += TUILES as f32;
            }
            assert!((f - k as f32).abs() < 1e-4, "tuile {k} : {f}");
        }
    }

    #[test]
    fn droite_de_la_camera_comme_le_shader() {
        // Caméra de la tuile k : regarde le centre depuis d ; sa droite (+X local) doit valoir (d.z, 0, -d.x),
        // la droite du carré dans le shader.
        for k in 0..TUILES {
            let d = direction_tuile(k);
            let t = Transform::from_translation(d * 10.0).looking_at(Vec3::ZERO, Vec3::Y);
            let droite = t.rotation * Vec3::X;
            assert!(
                droite.abs_diff_eq(Vec3::new(d.z, 0.0, -d.x), 1e-5),
                "tuile {k} : {droite}"
            );
        }
    }

    #[test]
    fn une_tuile_par_image_apres_l_attente() {
        // Attente sur la tuile 0 tant que rien n'est stable.
        assert_eq!(etape(0, 0, 5), Etape::Attendre);
        assert_eq!(etape(0, IMAGES_STABLES - 1, 50), Etape::Attendre);
        assert_eq!(etape(0, 0, IMAGES_MAX), Etape::Abandon);
        // Puis une tuile par image, jusqu'à la dernière.
        let mut tuile = 0;
        let mut images = 0;
        let mut etapes = Vec::new();
        loop {
            images += 1;
            match etape(tuile, IMAGES_STABLES, images) {
                Etape::Tuile(k) => {
                    etapes.push(k);
                    tuile = k;
                }
                fin => {
                    assert_eq!(fin, Etape::Fin);
                    break;
                }
            }
        }
        assert_eq!(etapes, (1..TUILES).collect::<Vec<_>>());
        // Une fois les tuiles commencées, plus d'abandon (la tuile 0 était prête).
        assert_eq!(etape(3, 0, IMAGES_MAX + 10), Etape::Tuile(4));
    }

    #[test]
    fn rayon_de_l_imposteur() {
        let i = Imposteur {
            couleur: Handle::default(),
            normales: Handle::default(),
            centre: Vec3::new(0.0, 5.0, 0.0),
            taille: 10.0,
        };
        assert!((i.rayon() - (5.0 + 10.0 * core::f32::consts::FRAC_1_SQRT_2)).abs() < 1e-5);
    }
}
