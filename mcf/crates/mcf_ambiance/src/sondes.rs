//! Sondes de reflet posables (rue mouillée, #188, étape A) : une boîte de la scène capturée dans un cube, puis
//! filtrée une fois, pour les reflets des surfaces lisses (chaussée mouillée, vitrines, carrosseries).
//!
//! Poser une [`SondeReflet`] avec une [`Transform`] : la translation est le point de capture (centre de la boîte),
//! l'échelle est la taille de la boîte en mètres (convention de [`LightProbe`] de Bevy : cube unité mis à l'échelle).
//! La boîte est aussi la zone d'effet de la sonde et la boîte de la correction de parallaxe
//! ([`bevy::light::ParallaxCorrection::Auto`]) : la poser contre les façades d'une rue, sol compris.
//!
//! Déroulé (quelques images, puis plus aucun coût par image) :
//! 1. six caméras (une par face) rendent la scène dans six images HDR ;
//! 2. le monde de rendu copie les six images dans un cube, seulement quand aucun pipeline n'est en compilation
//!    (sinon une face peut manquer des objets) ;
//! 3. après [`COPIES_MIN`] copies valides de suite, les caméras disparaissent et Bevy filtre le cube
//!    ([`GeneratedEnvironmentMapLight`] : irradiance et mips de rugosité) ;
//! 4. après [`FILTRAGES_MIN`] filtrages, le filtre s'arrête : il reste une [`EnvironmentMapLight`] fixe.
//!
//! Piège de Bevy 0.20 : le cube est lu dans l'espace de la sonde, échelle comprise (`light_from_world`). Une
//! capture ordinaire depuis le centre n'est juste que pour une boîte cubique. Ici, chaque face a une projection
//! anisotrope (angle et rapport tirés de l'échelle, [`parametres_face`]) : le texel de direction `d` (espace de
//! la sonde) montre la scène dans la direction `rotation × échelle × d`, ce que le shader attend. Une boîte très
//! allongée (rapport > 3) étire les texels : poser plusieurs sondes le long d'une longue rue.
//!
//! Spéculaire seulement par défaut ([`SondeReflet::diffus`] = faux) : l'éclairage diffus d'un cube est celui reçu
//! AU POINT DE CAPTURE. Près d'une lanterne ou d'une enseigne, il éclaire toute la boîte comme en plein jour (vu
//! dans `ny` : façades blanchies, taches projetées par la parallaxe). Le diffus vient alors de la lumière ambiante,
//! comme sans sonde ; un vrai éclairage indirect demande des volumes d'irradiance (autre chantier).
//!
//! Les sources déjà représentées par une lumière analytique (globe d'un lampadaire, feu tricolore) restent hors du
//! cube : à quelques mètres du point de capture, un globe de ~10⁵ cd/m² domine la moyenne du cube, donc les mips
//! rugueux, et grise toutes les façades (vu dans `ny`). Leur reflet sur une chaussée lisse vient déjà de leur
//! lumière. Les poser sur [`couches_hors_sondes`] ; les caméras du jeu prennent [`couches_camera`].
//!
//! Limites acceptées (décision de Boss) : pas de reflet de ce qui bouge (capture figée), recapture seulement si la
//! sonde change ([`SondeReflet`] ou sa position).
//!
//! Journal de mémoire (enquête 0,45 → 0,85 Gio, 2026-12-11) : au lancement d'une capture, quand une sonde est
//! prête, puis [`DELAI_JOURNAL_S`] après la dernière, une ligne `info` donne la mémoire du processus (si
//! `SystemInformationDiagnosticsPlugin` tourne, sinon « non mesurée ») et le nombre de pipelines du cache de rendu.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::{Layer, RenderLayers};
use bevy::camera::{CameraProjection, Exposure, Hdr, RenderTarget, SubCameraView};
use bevy::core_pipeline::prepass::{DeferredPrepass, DepthPrepass};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::diagnostic::{DiagnosticPath, DiagnosticsStore};
use bevy::ecs::query::QueryItem;
use bevy::light::{GeneratedEnvironmentMapLight, LightProbe};
use bevy::material::OpaqueRendererMethod;
use bevy::math::{Vec3A, ops};
use bevy::pbr::DefaultOpaqueRendererMethod;
use bevy::pbr::generate::{
    GeneratorBindGroups, GeneratorPipelines, RenderEnvironmentMap, downsampling_system, filtering_system,
};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::reflect::ReflectRef;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    Extent3d, PipelineCache, TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor,
    TextureViewDimension,
};
use bevy::render::renderer::RenderContext;
use bevy::render::sync_component::SyncComponent;
use bevy::render::sync_world::MainEntity;
use bevy::render::texture::GpuImage;
use bevy::render::{Render, RenderApp, RenderSystems};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Copies valides de suite (aucun pipeline en compilation) avant de filtrer le cube.
pub const COPIES_MIN: u32 = 3;
/// Filtrages vus par le monde de rendu avant d'arrêter le filtre (marge : un filtrage peut tomber sur une image
/// où le cube vient d'être recopié).
pub const FILTRAGES_MIN: u32 = 2;
/// Au-delà de ce nombre d'images en capture, la sonde prend le cube tel quel et le signale (pipeline en erreur,
/// compilation sans fin).
pub const IMAGES_MAX_CAPTURE: u32 = 600;
/// Côté d'une face : bornes (puissance de deux, exigence du filtre de Bevy).
pub const RESOLUTION_MIN: u32 = 32;
/// Voir [`RESOLUTION_MIN`].
pub const RESOLUTION_MAX: u32 = 1024;

/// Délai (s) entre la dernière sonde prête et la dernière ligne du journal de mémoire (mémoire rendue ou non).
pub const DELAI_JOURNAL_S: f64 = 10.0;

/// Mémoire du processus (Gio) publiée par `SystemInformationDiagnosticsPlugin` de Bevy. Chemin recopié : la
/// constante de Bevy n'existe qu'avec la fonctionnalité `sysinfo_plugin`.
const MEMOIRE_PROCESSUS: DiagnosticPath = DiagnosticPath::const_new("process/mem_usage");

/// Couche de rendu vue par les caméras du jeu mais pas par les caméras de capture des sondes.
pub const COUCHE_HORS_SONDES: Layer = 30;

/// Couches d'un objet que les sondes ne capturent pas (source déjà rendue par une lumière analytique).
pub fn couches_hors_sondes() -> RenderLayers {
    RenderLayers::layer(COUCHE_HORS_SONDES)
}

/// Couches d'une caméra du jeu : la couche par défaut et [`COUCHE_HORS_SONDES`].
pub fn couches_camera() -> RenderLayers {
    RenderLayers::from_layers(&[0, COUCHE_HORS_SONDES])
}

/// Sonde de reflet posable. Voir la doc du module.
#[derive(Component, Debug, Clone, PartialEq)]
#[require(LightProbe, Transform, Visibility)]
pub struct SondeReflet {
    /// Côté d'une face en pixels, ramené à une puissance de deux dans [[`RESOLUTION_MIN`], [`RESOLUTION_MAX`]].
    pub resolution: u32,
    /// Exposition des caméras de capture (EV100). Le cube garde la luminance réelle (l'intensité de la sonde
    /// compense) : ce réglage sert seulement à rester dans la plage du f16. 4 la nuit, 12 à 15 en plein jour.
    pub ev100: f32,
    /// Distance de vue des caméras de capture (m).
    pub portee: f32,
    /// Garder aussi l'éclairage diffus du cube (faux par défaut : voir la doc du module).
    pub diffus: bool,
}

impl Default for SondeReflet {
    fn default() -> Self {
        Self {
            resolution: 256,
            ev100: 4.0,
            portee: 1000.0,
            diffus: false,
        }
    }
}

impl SondeReflet {
    /// Résolution utilisée : puissance de deux bornée (non puissance de deux → la puissance de deux supérieure).
    pub fn resolution_bornee(&self) -> u32 {
        self.resolution
            .clamp(RESOLUTION_MIN, RESOLUTION_MAX)
            .next_power_of_two()
            .min(RESOLUTION_MAX)
    }

    /// Intensité de la sonde qui rend au cube sa luminance réelle : inverse du facteur d'exposition de Bevy
    /// (`2^-ev100 / 1,2`). EV100 non fini → 4.
    pub fn intensite(&self) -> f32 {
        let ev = if self.ev100.is_finite() {
            self.ev100.clamp(-6.0, 20.0)
        } else {
            4.0
        };
        1.2 * ops::exp2(ev)
    }
}

/// Étape de la capture d'une sonde (lecture seule pour l'éditeur et les tests).
#[derive(Component, Debug)]
pub struct EtatSonde {
    phase: Phase,
    /// Images passées dans la phase en cours.
    images: u32,
}

#[derive(Debug)]
enum Phase {
    Capture {
        cameras: [Entity; 6],
        cube: Handle<Image>,
    },
    Filtrage {
        /// Garde le cube en vie pendant le filtrage.
        _cube: Handle<Image>,
    },
    Prete,
}

impl EtatSonde {
    /// Vrai quand le cube est filtré et que la sonde ne coûte plus rien par image.
    pub fn est_prete(&self) -> bool {
        matches!(self.phase, Phase::Prete)
    }
}

/// Caméra de capture d'une face (entité de la sonde).
#[derive(Component, Debug, Clone, Copy)]
pub struct CameraSonde(pub Entity);

/// Faces du cube dans l'ordre des couches de wgpu (+X, −X, +Y, −Y, +Z, −Z), en direction de visée MONDE et
/// vecteur haut. Bevy lit le cube avec `z` inversé (cube « main gauche ») : la couche +Z regarde vers −Z.
pub const FACES: [(Vec3, Vec3); 6] = [
    (Vec3::X, Vec3::Y),
    (Vec3::NEG_X, Vec3::Y),
    (Vec3::Y, Vec3::Z),
    (Vec3::NEG_Y, Vec3::NEG_Z),
    (Vec3::NEG_Z, Vec3::Y),
    (Vec3::Z, Vec3::Y),
];

/// Rotation (espace de la sonde) de la caméra de la face `i`.
pub fn rotation_face(i: usize) -> Quat {
    let (direction, haut) = FACES[i % 6];
    Transform::IDENTITY.looking_to(direction, haut).rotation
}

/// Angle vertical (rad) et rapport largeur / hauteur de la projection de la face `i` pour une boîte d'échelle
/// `echelle` (voir la doc du module). Échelle cubique → 90° et 1. Échelle non finie ou nulle → `None`.
pub fn parametres_face(echelle: Vec3, i: usize) -> Option<(f32, f32)> {
    let echelle = echelle.abs();
    if !echelle.is_finite() || echelle.min_element() <= 1e-4 {
        return None;
    }
    let rotation = rotation_face(i);
    // Axes de la caméra, alignés sur ceux de la sonde : l'échelle « vue » par chaque axe.
    let le_long = |axe: Vec3| (rotation * axe).abs().dot(echelle);
    let (sx, sy, sz) = (le_long(Vec3::X), le_long(Vec3::Y), le_long(Vec3::Z));
    Some((2.0 * ops::atan(sy / sz), sx / sy))
}

/// Projection d'une face : perspective fixe, que Bevy ne recalcule pas d'après la taille de l'image (le rapport
/// largeur / hauteur n'est pas celui de l'image carrée, c'est voulu).
#[derive(Debug, Clone)]
struct ProjectionFace(PerspectiveProjection);

impl CameraProjection for ProjectionFace {
    fn get_clip_from_view(&self) -> Mat4 {
        self.0.get_clip_from_view()
    }
    fn get_clip_from_view_for_sub(&self, sub_view: &SubCameraView) -> Mat4 {
        self.0.get_clip_from_view_for_sub(sub_view)
    }
    fn update(&mut self, _largeur: f32, _hauteur: f32) {}
    fn far(&self) -> f32 {
        self.0.far
    }
    fn get_frustum_corners(&self, z_near: f32, z_far: f32) -> [Vec3A; 8] {
        self.0.get_frustum_corners(z_near, z_far)
    }
}

/// Images d'une capture, extraites dans le monde de rendu pendant la phase de capture.
#[derive(Component, Clone, Debug)]
struct CopieSonde {
    faces: [Handle<Image>; 6],
    cube: Handle<Image>,
}

impl SyncComponent<RenderApp> for CopieSonde {
    type Target = CopieSonde;
}

impl ExtractComponent<RenderApp> for CopieSonde {
    type QueryData = &'static Self;
    type QueryFilter = ();
    type Out = Self;

    fn extract_component(item: QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        Some(item.clone())
    }
}

/// Retour du monde de rendu vers le monde principal, par sonde (entité du monde principal).
#[derive(Debug, Default, Clone, Copy)]
struct Retour {
    copies_valides: u32,
    filtrages: u32,
}

/// Partagé entre les deux mondes (même `Arc`).
#[derive(Resource, Clone, Default)]
struct RetourSondes(Arc<Mutex<HashMap<Entity, Retour>>>);

impl RetourSondes {
    fn avec<R>(&self, f: impl FnOnce(&mut HashMap<Entity, Retour>) -> R) -> R {
        // Un verrou empoisonné (panique dans l'autre monde) ne doit pas bloquer les sondes : on reprend les données.
        let mut carte = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&mut carte)
    }
}

/// Nombre de pipelines du cache de rendu, écrit par le monde de rendu à chaque image (même `Arc`).
#[derive(Resource, Clone, Default)]
struct PipelinesVus(Arc<AtomicUsize>);

impl PipelinesVus {
    fn nombre(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

/// Ligne du journal de mémoire (voir la doc du module).
fn ligne_memoire(evenement: &str, memoire_gio: Option<f64>, pipelines: usize) -> String {
    let memoire = match memoire_gio {
        Some(m) if m.is_finite() => format!("{m:.3} Gio"),
        _ => "non mesurée".to_string(),
    };
    format!("{evenement} : mémoire du processus {memoire}, {pipelines} pipelines dans le cache")
}

/// Mémoire du processus (Gio), dernière valeur connue, si le greffon de Bevy tourne.
fn memoire_processus(store: Option<&DiagnosticsStore>) -> Option<f64> {
    store?.get(&MEMOIRE_PROCESSUS)?.value()
}

pub(crate) fn construire(app: &mut App) {
    let retour = RetourSondes::default();
    let pipelines = PipelinesVus::default();
    app.insert_resource(retour.clone())
        .insert_resource(pipelines.clone())
        .add_plugins(ExtractComponentPlugin::<CopieSonde>::default())
        .add_systems(
            PostUpdate,
            (lancer_captures, avancer_captures, nettoyer_cameras)
                .chain()
                .after(TransformSystems::Propagate),
        );
    let Some(rendu) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    rendu
        .insert_resource(retour)
        .insert_resource(pipelines)
        .add_systems(
            Render,
            (
                compter_pipelines,
                copier_faces
                    .after(RenderSystems::PrepareAssets)
                    .before(downsampling_system)
                    .before(RenderSystems::Render),
                suivre_filtrage
                    .after(filtering_system)
                    .before(RenderSystems::Render),
            ),
        );
}

/// Image HDR d'une face (cible de caméra, source de copie). Sans données côté processeur : la caméra efface la
/// cible avant de la dessiner. `new_target_texture` remplit `data` de zéros (côté² × 8 octets, 0,5 Mio à 256 px),
/// copiés puis envoyés au GPU pour rien.
fn image_face(cote: u32) -> Image {
    let mut image = Image::new_target_texture(cote, cote, TextureFormat::Rgba16Float, None);
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    image.data = None;
    image.asset_usage = RenderAssetUsages::RENDER_WORLD;
    image
}

/// Cube vide (six couches) : destination des copies, source du filtre de Bevy. Gardé aussi dans le monde
/// principal : le filtre y lit sa taille.
fn image_cube(cote: u32) -> Image {
    let mut cube = Image::new_uninit(
        Extent3d {
            width: cote,
            height: cote,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::all(),
    );
    cube.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    cube.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    cube
}

/// Vrai si les matériaux opaques passent par défaut en rendu différé (champ privé chez Bevy : lu par réflexion).
fn rendu_differe(methode: &DefaultOpaqueRendererMethod) -> bool {
    match methode.reflect_ref() {
        ReflectRef::TupleStruct(t) => t
            .field(0)
            .and_then(|f| f.try_downcast_ref::<OpaqueRendererMethod>())
            .is_some_and(|m| *m == OpaqueRendererMethod::Deferred),
        _ => false,
    }
}

/// Démarre (ou relance) la capture des sondes nouvelles, modifiées ou déplacées.
fn lancer_captures(
    mut commandes: Commands,
    mut images: ResMut<Assets<Image>>,
    methode: Option<Res<DefaultOpaqueRendererMethod>>,
    retour: Res<RetourSondes>,
    diagnostics: Option<Res<DiagnosticsStore>>,
    pipelines: Res<PipelinesVus>,
    mut sondes: Query<
        (Entity, &SondeReflet, &GlobalTransform, Option<&mut EtatSonde>),
        Or<(Changed<SondeReflet>, Changed<GlobalTransform>)>,
    >,
) {
    let differe = methode.is_some_and(|m| rendu_differe(&m));
    for (sonde, reglage, global, etat) in &mut sondes {
        let (echelle, rotation, centre) = global.to_scale_rotation_translation();
        let Some(parametres) = (0..6)
            .map(|i| parametres_face(echelle, i))
            .collect::<Option<Vec<_>>>()
        else {
            warn!("sonde de reflet {sonde} : échelle invalide ({echelle}), pas de capture");
            continue;
        };
        // Relance : les anciennes caméras partent (nettoyer_cameras ne garde que celles de la phase en cours).
        let cote = reglage.resolution_bornee();
        let cube = images.add(image_cube(cote));
        let faces: [Handle<Image>; 6] = core::array::from_fn(|_| images.add(image_face(cote)));
        let cameras: [Entity; 6] = core::array::from_fn(|i| {
            let (fov, rapport) = parametres[i];
            let transform = Transform {
                translation: centre,
                rotation: rotation * rotation_face(i),
                scale: Vec3::ONE,
            };
            let mut camera = commandes.spawn((
                Name::new(format!("Capture sonde {sonde} face {i}")),
                CameraSonde(sonde),
                Camera3d::default(),
                Camera {
                    order: -1,
                    ..default()
                },
                RenderTarget::Image(faces[i].clone().into()),
                Projection::custom(ProjectionFace(PerspectiveProjection {
                    fov,
                    aspect_ratio: rapport,
                    near: 0.05,
                    far: reglage.portee.max(1.0),
                    ..default()
                })),
                transform,
                GlobalTransform::from(transform),
                Hdr,
                Tonemapping::None,
                DebandDither::Disabled,
                Msaa::Off,
                Exposure { ev100: reglage.ev100 },
                RenderLayers::layer(0),
            ));
            if differe {
                // Sans passe différée, une vue ne dessine pas les matériaux opaques en rendu différé.
                camera.insert((DepthPrepass, DeferredPrepass));
            }
            camera.id()
        });
        let nouvel_etat = EtatSonde {
            phase: Phase::Capture {
                cameras,
                cube: cube.clone(),
            },
            images: 0,
        };
        match etat {
            Some(mut etat) => *etat = nouvel_etat,
            None => {
                commandes.entity(sonde).insert(nouvel_etat);
            }
        }
        commandes
            .entity(sonde)
            .insert(CopieSonde { faces, cube })
            .remove::<GeneratedEnvironmentMapLight>();
        retour.avec(|carte| carte.insert(sonde, Retour::default()));
        info!(
            "{}",
            ligne_memoire(
                &format!("sonde de reflet {sonde}, capture lancée ({cote} px)"),
                memoire_processus(diagnostics.as_deref()),
                pipelines.nombre(),
            )
        );
    }
}

/// Fait passer les sondes d'une phase à l'autre d'après le retour du monde de rendu.
fn avancer_captures(
    mut commandes: Commands,
    retour: Res<RetourSondes>,
    mut images: ResMut<Assets<Image>>,
    mut cube_noir: Local<Option<Handle<Image>>>,
    temps: Res<Time<Real>>,
    diagnostics: Option<Res<DiagnosticsStore>>,
    pipelines: Res<PipelinesVus>,
    mut journal_differe: Local<Option<f64>>,
    mut sondes: Query<(
        Entity,
        &SondeReflet,
        &mut EtatSonde,
        Option<&mut EnvironmentMapLight>,
    )>,
) {
    for (sonde, reglage, mut etat, carte_env) in &mut sondes {
        etat.images = etat.images.saturating_add(1);
        let vu = retour
            .avec(|carte| carte.get(&sonde).copied())
            .unwrap_or_default();
        match &etat.phase {
            Phase::Capture { cameras, cube } => {
                let force = etat.images >= IMAGES_MAX_CAPTURE;
                if vu.copies_valides < COPIES_MIN && !force {
                    continue;
                }
                if force {
                    warn!(
                        "sonde de reflet {sonde} : {} copies valides après {} images, cube pris tel quel",
                        vu.copies_valides, etat.images
                    );
                }
                for camera in cameras {
                    commandes.entity(*camera).despawn();
                }
                commandes
                    .entity(sonde)
                    .remove::<(CopieSonde, EnvironmentMapLight)>()
                    .insert(GeneratedEnvironmentMapLight {
                        environment_map: cube.clone(),
                        intensity: reglage.intensite(),
                        rotation: Quat::IDENTITY,
                        affects_lightmapped_mesh_diffuse: true,
                    });
                retour.avec(|carte| carte.insert(sonde, Retour::default()));
                let images = etat.images;
                etat.phase = Phase::Filtrage { _cube: cube.clone() };
                etat.images = 0;
                debug!("sonde de reflet {sonde} : capture en {images} images");
            }
            Phase::Filtrage { .. } => {
                if vu.filtrages < FILTRAGES_MIN {
                    if etat.images == IMAGES_MAX_CAPTURE {
                        warn!(
                            "sonde de reflet {sonde} : cube toujours pas filtré après {IMAGES_MAX_CAPTURE} images"
                        );
                    }
                    continue;
                }
                // Le filtre s'arrête ; l'EnvironmentMapLight qu'il a posée reste (images déjà filtrées).
                commandes.entity(sonde).remove::<GeneratedEnvironmentMapLight>();
                if !reglage.diffus
                    && let Some(mut carte_env) = carte_env
                {
                    // Cube noir 1 × 1 partagé : plus de diffus venant de la sonde (l'irradiance filtrée est libérée).
                    let noir = cube_noir.get_or_insert_with(|| {
                        EnvironmentMapLight::solid_color(&mut images, Color::BLACK).diffuse_map
                    });
                    carte_env.diffuse_map = noir.clone();
                }
                retour.avec(|carte| carte.remove(&sonde));
                etat.phase = Phase::Prete;
                info!(
                    "{}",
                    ligne_memoire(
                        &format!(
                            "sonde de reflet {sonde} prête ({} images de filtrage)",
                            etat.images
                        ),
                        memoire_processus(diagnostics.as_deref()),
                        pipelines.nombre(),
                    )
                );
                *journal_differe = Some(temps.elapsed_secs_f64() + DELAI_JOURNAL_S);
            }
            Phase::Prete => {}
        }
    }
    if journal_differe.is_some_and(|t| temps.elapsed_secs_f64() >= t) {
        *journal_differe = None;
        info!(
            "{}",
            ligne_memoire(
                &format!("sondes de reflet, {DELAI_JOURNAL_S} s après la dernière prête"),
                memoire_processus(diagnostics.as_deref()),
                pipelines.nombre(),
            )
        );
    }
}

/// Retire les caméras d'une capture terminée, relancée ou dont la sonde a disparu, et l'état d'une sonde retirée.
fn nettoyer_cameras(
    mut commandes: Commands,
    retour: Res<RetourSondes>,
    cameras: Query<(Entity, &CameraSonde)>,
    sondes: Query<&EtatSonde, With<SondeReflet>>,
    mut retirees: RemovedComponents<SondeReflet>,
) {
    for (camera, CameraSonde(sonde)) in &cameras {
        let gardee = sondes.get(*sonde).is_ok_and(|etat| match &etat.phase {
            Phase::Capture { cameras, .. } => cameras.contains(&camera),
            _ => false,
        });
        if !gardee {
            commandes.entity(camera).despawn();
        }
    }
    for sonde in retirees.read() {
        retour.avec(|carte| carte.remove(&sonde));
        if let Ok(mut entite) = commandes.get_entity(sonde) {
            entite.remove::<(EtatSonde, CopieSonde, GeneratedEnvironmentMapLight)>();
        }
    }
}

/// Monde de rendu : publie le nombre de pipelines du cache (journal de mémoire). Coût : une lecture de longueur.
fn compter_pipelines(cache: Res<PipelineCache>, vus: Res<PipelinesVus>) {
    vus.0.store(cache.pipelines().count(), Ordering::Relaxed);
}

/// Monde de rendu : copie les six faces (rendues à l'image précédente) dans le cube, seulement si aucun pipeline
/// n'attend : alors toutes les vues de l'image précédente ont été dessinées en entier.
fn copier_faces(
    sondes: Query<(&MainEntity, &CopieSonde)>,
    images: Res<RenderAssets<GpuImage>>,
    pipelines: Res<PipelineCache>,
    retour: Res<RetourSondes>,
    mut ctx: RenderContext,
) {
    if sondes.is_empty() {
        return;
    }
    let au_repos = pipelines.waiting_pipelines().next().is_none();
    for (principale, copie) in &sondes {
        let principale = principale.id();
        if !au_repos {
            retour.avec(|carte| {
                if let Some(r) = carte.get_mut(&principale) {
                    r.copies_valides = 0;
                }
            });
            continue;
        }
        let Some(cube) = images.get(&copie.cube) else {
            continue;
        };
        let faces: Option<Vec<&GpuImage>> = copie.faces.iter().map(|f| images.get(f)).collect();
        let Some(faces) = faces else {
            continue;
        };
        let taille = cube.texture_descriptor.size;
        if faces.iter().any(|f| {
            f.texture_descriptor.size.width != taille.width
                || f.texture_descriptor.size.height != taille.height
        }) {
            continue;
        }
        let encodeur = ctx.command_encoder();
        for (couche, face) in faces.iter().enumerate() {
            let mut destination = cube.texture.as_image_copy();
            destination.origin.z = couche as u32;
            encodeur.copy_texture_to_texture(
                face.texture.as_image_copy(),
                destination,
                Extent3d {
                    width: taille.width,
                    height: taille.height,
                    depth_or_array_layers: 1,
                },
            );
        }
        retour.avec(|carte| {
            if let Some(r) = carte.get_mut(&principale) {
                r.copies_valides = r.copies_valides.saturating_add(1);
            }
        });
    }
}

/// Monde de rendu : compte les images où le filtre de Bevy a tourné sur une sonde (mêmes conditions que
/// `filtering_system` : pipelines prêts, groupes de liaison préparés).
fn suivre_filtrage(
    sondes: Query<&MainEntity, (With<RenderEnvironmentMap>, With<GeneratorBindGroups>)>,
    generateur: Option<Res<GeneratorPipelines>>,
    pipelines: Res<PipelineCache>,
    retour: Res<RetourSondes>,
) {
    let Some(generateur) = generateur else {
        return;
    };
    let prets = [
        generateur.copy,
        generateur.downsample_first,
        generateur.downsample_second,
        generateur.radiance,
        generateur.irradiance,
    ]
    .into_iter()
    .all(|id| pipelines.get_compute_pipeline(id).is_some());
    if !prets {
        return;
    }
    retour.avec(|carte| {
        for principale in &sondes {
            if let Some(r) = carte.get_mut(&principale.id()) {
                r.filtrages = r.filtrages.saturating_add(1);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Direction MONDE vue par le texel (u, v) ∈ [−1, 1]² (v vers le bas) de la couche `i`, d'après la convention
    /// des cubes de wgpu / D3D, puis `z` inversé comme dans le shader de Bevy.
    fn direction_cube(i: usize, u: f32, v: f32) -> Vec3 {
        let d = match i {
            0 => Vec3::new(1.0, -v, -u),
            1 => Vec3::new(-1.0, -v, u),
            2 => Vec3::new(u, 1.0, v),
            3 => Vec3::new(u, -1.0, -v),
            4 => Vec3::new(u, -v, 1.0),
            _ => Vec3::new(-u, -v, -1.0),
        };
        Vec3::new(d.x, d.y, -d.z)
    }

    #[test]
    fn faces_dans_la_convention_du_cube() {
        for i in 0..6 {
            let r = rotation_face(i);
            for (u, v) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (-0.5, 0.7)] {
                // Pixel (u, v) d'une caméra : avant + u × droite − v × haut (v vers le bas de l'image).
                let camera = r * Vec3::NEG_Z + u * (r * Vec3::X) - v * (r * Vec3::Y);
                let attendu = direction_cube(i, u, v);
                assert!(
                    camera.abs_diff_eq(attendu, 1e-5),
                    "face {i} ({u}, {v}) : {camera} au lieu de {attendu}"
                );
            }
        }
    }

    #[test]
    fn boite_cubique_donne_90_degres() {
        for i in 0..6 {
            let (fov, rapport) = parametres_face(Vec3::splat(20.0), i).expect("boîte valide");
            assert!((fov - core::f32::consts::FRAC_PI_2).abs() < 1e-5);
            assert!((rapport - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn boite_allongee_suit_l_espace_de_la_sonde() {
        let echelle = Vec3::new(12.0, 8.0, 60.0);
        for i in 0..6 {
            let (fov, rapport) = parametres_face(echelle, i).expect("boîte valide");
            let r = rotation_face(i);
            let tan_y = ops::tan(0.5 * fov);
            let tan_x = tan_y * rapport;
            for (u, v) in [(1.0, 0.0), (0.0, 1.0), (0.6, -0.3)] {
                // Texel (u, v) : direction d dans l'espace de la sonde ; la caméra doit viser échelle × d.
                let d = direction_cube(i, u, v);
                let attendu = (echelle * d).normalize();
                let camera =
                    (r * Vec3::NEG_Z + u * tan_x * (r * Vec3::X) - v * tan_y * (r * Vec3::Y)).normalize();
                assert!(
                    camera.abs_diff_eq(attendu, 1e-5),
                    "face {i} ({u}, {v}) : {camera} au lieu de {attendu}"
                );
            }
        }
    }

    #[test]
    fn face_sans_donnees_cote_processeur() {
        let face = image_face(256);
        assert!(face.data.is_none(), "aucun tampon de zéros côté processeur");
        assert_eq!(face.asset_usage, RenderAssetUsages::RENDER_WORLD);
        let usage = face.texture_descriptor.usage;
        assert!(usage.contains(TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC));
        assert_eq!(face.texture_descriptor.size.width, 256);
        assert_eq!(face.texture_descriptor.size.height, 256);
        assert_eq!(face.texture_descriptor.format, TextureFormat::Rgba16Float);
    }

    #[test]
    fn ligne_du_journal_de_memoire() {
        assert_eq!(
            ligne_memoire("sonde prête", Some(0.8456), 412),
            "sonde prête : mémoire du processus 0.846 Gio, 412 pipelines dans le cache"
        );
        assert_eq!(
            ligne_memoire("sonde prête", None, 3),
            "sonde prête : mémoire du processus non mesurée, 3 pipelines dans le cache"
        );
        assert!(ligne_memoire("x", Some(f64::NAN), 0).contains("non mesurée"));
        assert!(memoire_processus(None).is_none());
    }

    #[test]
    fn methode_de_rendu_lue() {
        assert!(rendu_differe(&DefaultOpaqueRendererMethod::deferred()));
        assert!(!rendu_differe(&DefaultOpaqueRendererMethod::forward()));
    }

    #[test]
    fn echelle_invalide_refusee() {
        assert!(parametres_face(Vec3::new(1.0, 0.0, 1.0), 0).is_none());
        assert!(parametres_face(Vec3::new(f32::NAN, 1.0, 1.0), 0).is_none());
    }

    #[test]
    fn resolution_et_intensite_bornees() {
        let mut s = SondeReflet::default();
        assert_eq!(s.resolution_bornee(), 256);
        s.resolution = 300;
        assert_eq!(s.resolution_bornee(), 512);
        s.resolution = 5000;
        assert_eq!(s.resolution_bornee(), RESOLUTION_MAX);
        s.resolution = 0;
        assert_eq!(s.resolution_bornee(), RESOLUTION_MIN);
        s.ev100 = 0.0;
        assert!((s.intensite() - 1.2).abs() < 1e-6);
        s.ev100 = f32::NAN;
        assert!((s.intensite() - 1.2 * 16.0).abs() < 1e-4);
    }
}
