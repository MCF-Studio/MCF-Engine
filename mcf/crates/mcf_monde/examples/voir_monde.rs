//! Affiche un monde (`mcf_monde`) comme le jeu le voit : terrain, revêtement (routes, peinture du sol, B-04), bâti
//! et décor (B-05).
//!
//! ```text
//! cargo run -p mcf_monde --features rendu --example voir_monde -- <dossier de carte> \
//!     [--cible x,z] [--recul m] [--hauteur m] [--cap degrés] [--capture fichier.png] [--images n] \
//!     [--assets dossier] [--bati tout|aucun|fiche:<texte>] [--sans-vsync] [--hors-ecran] [--sans-gpu] \
//!     [--budget-triangles n] [--cache-lod dossier] [--sans-lod] [--forcer-lod 0|1|2] [--pixels-fin p] \
//!     [--diag-lod fichier.tsv] [--regard m] [--taille LxH] \
//!     [--ambiance soleil|coucher|matin-brume|nuit-pluie [--soleil h,az] [--aerosols k] [--ev ev100] [--brume m] \
//!     [--lampe lm]]
//! ```
//!
//! - `--regard` : la caméra vise `m` mètres au-dessus du sol de la cible (défaut 0). `--taille` : image du rendu
//!   `--hors-ecran` (défaut 1280 × 720).
//! - `--ambiance` (vitrine, C-2026-12-11-VITRINE-ALAVAK) : ciel et lumières de `mcf_ambiance` (atmosphère, soleil,
//!   brume lointaine ; nuit : pluie, sol mouillé, lampadaires du décor, sonde de reflet). Module `vitrine`.
//!
//! - La carte est ouverte en lecture seule (`Monde::ouvrir`, validation de `mcf_carte`) : rien n'est écrit.
//! - Caméra fixe : elle regarde le point `--cible` (m, défaut : centre de la carte) depuis `--recul` m en arrière et
//!   `--hauteur` m au-dessus du sol, cap `--cap` (0 = vers le nord, −Z).
//! - `--capture` : enregistre l'image après `--images` images (défaut 600), quand le revêtement est posé et les
//!   modèles prêts (au plus tard après 3 × `--images` images), puis quitte. Toutes les 120 images, et à la capture :
//!   temps moyen d'image (120 dernières images), triangles (diagnostics de rendu, Vulkan et DX12 seulement),
//!   maillages visibles et maillages distincts visibles. Bevy ne compte pas les draw calls : les maillages visibles
//!   en donnent une borne haute (rendu indirect regroupé : souvent bien moins d'appels réels).
//! - `--assets` : dossier des assets (défaut : `mcf_editor/assets` de ce dépôt) : textures (Poly Haven, CC0), modèles
//!   des bâtiments (`batiments/`, catalogue et `.glb`) et du décor (`bibliotheque.json`, `bibliotheque/`). Les `.glb`
//!   ne sont pas dans git : donner le dossier qui les porte.
//! - `--bati` : `tout` (défaut), `aucun` (ni blocs ni modèles : le monde est ouvert sans les modèles), ou
//!   `fiche:<texte>` (seulement les bâtiments modélisés dont la fiche contient le texte, sans décor : mesure d'une
//!   famille de modèles seule).
//! - `--sans-vsync` : présentation sans synchronisation verticale (`PresentMode::AutoNoVsync`). Sans elle, le temps
//!   d'image ne descend pas sous la période de l'écran (6,94 ms à 144 Hz) : mesure fausse dès que le rendu est plus
//!   rapide (E-41).
//! - `--hors-ecran` : sans fenêtre ni winit, rendu dans une image 1280 × 720 (capture de cette image). Pour un serveur
//!   sans écran (serveur de build : lavapipe, Vulkan sur le CPU). Triangles et maillages visibles sont exacts ; le
//!   temps d'image est celui du rendu logiciel, pas celui d'un GPU.
//! - `--sans-gpu` (E-41, T1) : sans GPU ni lavapipe (`RenderPlugin` sans backend : pas d'application de rendu),
//!   sans fenêtre. Bevy calcule quand même la visibilité (cône de vue, `VisibilityRange`) : le relevé donne les
//!   triangles comptés sur le CPU, puis l'outil quitte après `--images` images quand le monde est prêt. Pas de
//!   capture ni de temps d'image utiles dans ce mode.
//! - `--budget-triangles n` : à la mesure finale (capture, ou fin de `--sans-gpu`), code de sortie en erreur si les
//!   triangles comptés sur le CPU dépassent `n`.
//! - LOD automatiques (E-41 b, `mcf_monde::rendu::lod_auto`) : `--cache-lod` donne le dossier du cache (sans
//!   lui : calcul à chaque lancement) ; `--sans-lod` les coupe (mesure « avant ») ; `--forcer-lod n` montre seulement
//!   le niveau `n` de chaque maillage, à toute distance (planche de contrôle). La mesure attend que les LOD soient
//!   posés et donne leur relevé (sources, cache, temps depuis le lancement).
//! - `--diag-lod fichier.tsv` : quand les LOD sont prêts, écrit une ligne par maillage source (`lod_auto::diagnostiquer` :
//!   refus, topologie soudée, raison d'arrêt de meshopt, variantes sans plafond d'erreur et sans `LockBorder`), avec le
//!   nombre de copies posées et le chemin de l'asset. Aucun effet sur le rendu ni sur la mesure.
//! - `--pixels-fin p` : fin du décor quand son diamètre fait moins de `p` pixels à l'écran de référence (défaut 8 ;
//!   0 : fin à 600 m pour tout le décor, comme avant E-41 b).
//! - Le relevé donne aussi les objets du décor prêts par catégorie d'affichage (`mcf_monde::distances`, E-41), et
//!   les triangles de la passe principale comptés sur le CPU (`mcf_monde::rendu::budget`, sans les ombres : ne pas
//!   les comparer aux triangles du GPU, qui comptent toutes les passes).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::AssetPlugin;
use bevy::camera::Exposure;
use bevy::camera::RenderTarget;
use bevy::camera::visibility::VisibleEntities;
use bevy::diagnostic::DiagnosticsStore;
use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor,
};
use bevy::light::light_consts::lux;
use bevy::math::Affine2;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::render_resource::TextureFormat;
use bevy::render::render_resource::TextureUsages;
use bevy::render::settings::WgpuSettings;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{ExitCondition, PresentMode};
use bevy::winit::WinitPlugin;
use mcf_monde::distances::PIXELS_FIN_DEFAUT;
use mcf_monde::rendu::budget::{BilanVue, bilan_camera};
use mcf_monde::rendu::{
    BatiJeu, FiltreBati, LodAuto, McfBatiPlugin, McfRevetementPlugin, McfTerrainPlugin, MondeCharge, Oeil,
    ReglagesBati, ReglagesLod, RevetementJeu, TerrainRendu, TerrainSet, lod_auto, mipmaps,
};
use mcf_monde::{Monde, Options};

use bevy::light::atmosphere::ScatteringMedium;

mod vitrine;

/// Arguments de la ligne de commande.
#[derive(Resource, Debug, Clone)]
struct Args {
    carte: PathBuf,
    cible: Option<[f64; 2]>,
    recul: f32,
    hauteur: f32,
    cap_deg: f32,
    capture: Option<PathBuf>,
    images: u32,
    assets: PathBuf,
    bati: FiltreBati,
    sans_vsync: bool,
    hors_ecran: bool,
    sans_gpu: bool,
    budget_triangles: Option<u64>,
    cache_lod: Option<PathBuf>,
    sans_lod: bool,
    forcer_lod: Option<u8>,
    pixels_fin: f32,
    diag_lod: Option<PathBuf>,
    /// Hauteur du point visé au-dessus du sol de la cible (m).
    regard: f32,
    /// Largeur et hauteur de l'image du rendu `--hors-ecran`.
    taille: (u32, u32),
    /// `--ambiance` (vitrine) : ciel et lumières de `mcf_ambiance` au lieu de l'éclairage de base.
    ambiance: Option<vitrine::Reglages>,
}

/// Lancement du programme (temps de chargement des LOD, E-41 b).
static LANCEMENT: OnceLock<Instant> = OnceLock::new();

/// Largeur et hauteur par défaut de l'image du rendu `--hors-ecran` (celles de la fenêtre par défaut).
const TAILLE_HORS_ECRAN: (u32, u32) = (1280, 720);

/// Image du rendu `--hors-ecran` (cible de la caméra et de la capture). `None` : rendu dans la fenêtre.
#[derive(Resource, Default)]
struct CibleRendu(Option<Handle<Image>>);

fn lire_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let mut a = Args {
        carte: PathBuf::new(),
        cible: None,
        recul: 120.0,
        hauteur: 60.0,
        cap_deg: 0.0,
        capture: None,
        images: 600,
        assets: PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../mcf_editor/assets")),
        bati: FiltreBati::Tout,
        sans_vsync: false,
        hors_ecran: false,
        sans_gpu: false,
        budget_triangles: None,
        cache_lod: None,
        sans_lod: false,
        forcer_lod: None,
        pixels_fin: PIXELS_FIN_DEFAUT,
        diag_lod: None,
        regard: 0.0,
        taille: TAILLE_HORS_ECRAN,
        ambiance: None,
    };
    // Réglages de l'ambiance : lus dans n'importe quel ordre, appliqués après la boucle.
    let mut ambiance: Option<vitrine::Ambiance> = None;
    let (mut soleil, mut aerosols, mut ev100, mut brume_m, mut lampe_lm) = (None, None, None, None, None);
    let nombre = |v: Option<String>, nom: &str| -> Result<f32, String> {
        v.ok_or(format!("{nom} : valeur attendue"))?
            .parse::<f32>()
            .ok()
            .filter(|x| x.is_finite())
            .ok_or(format!("{nom} : nombre attendu"))
    };
    while let Some(x) = it.next() {
        match x.as_str() {
            "--cible" => {
                let v = it.next().ok_or("--cible : x,z attendu")?;
                let p: Vec<f64> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if p.len() != 2 || !p.iter().all(|c| c.is_finite()) {
                    return Err("--cible : x,z attendu".into());
                }
                a.cible = Some([p[0], p[1]]);
            }
            "--recul" => a.recul = nombre(it.next(), "--recul")?,
            "--hauteur" => a.hauteur = nombre(it.next(), "--hauteur")?,
            "--cap" => a.cap_deg = nombre(it.next(), "--cap")?,
            "--capture" => a.capture = Some(it.next().ok_or("--capture : fichier attendu")?.into()),
            "--images" => a.images = nombre(it.next(), "--images")?.max(1.0) as u32,
            "--assets" => a.assets = it.next().ok_or("--assets : dossier attendu")?.into(),
            "--bati" => {
                let v = it.next().ok_or("--bati : tout, aucun ou fiche:<texte> attendu")?;
                a.bati = match v.as_str() {
                    "tout" => FiltreBati::Tout,
                    "aucun" => FiltreBati::Aucun,
                    autre => match autre.strip_prefix("fiche:") {
                        Some(t) if !t.is_empty() => FiltreBati::Fiches(vec![t.to_owned()]),
                        _ => return Err("--bati : tout, aucun ou fiche:<texte> attendu".into()),
                    },
                };
            }
            "--sans-vsync" => a.sans_vsync = true,
            "--hors-ecran" => a.hors_ecran = true,
            "--sans-gpu" => a.sans_gpu = true,
            "--budget-triangles" => {
                let v = it.next().ok_or("--budget-triangles : nombre attendu")?;
                a.budget_triangles = Some(v.parse().map_err(|_| "--budget-triangles : entier attendu")?);
            }
            "--cache-lod" => a.cache_lod = Some(it.next().ok_or("--cache-lod : dossier attendu")?.into()),
            "--sans-lod" => a.sans_lod = true,
            "--forcer-lod" => {
                let v = it.next().ok_or("--forcer-lod : 0, 1 ou 2 attendu")?;
                a.forcer_lod = Some(
                    v.parse::<u8>()
                        .ok()
                        .filter(|n| *n <= 2)
                        .ok_or("--forcer-lod : 0, 1 ou 2 attendu")?,
                );
            }
            "--diag-lod" => a.diag_lod = Some(it.next().ok_or("--diag-lod : fichier attendu")?.into()),
            "--pixels-fin" => a.pixels_fin = nombre(it.next(), "--pixels-fin")?.max(0.0),
            "--regard" => a.regard = nombre(it.next(), "--regard")?.clamp(-50.0, 500.0),
            "--taille" => {
                let v = it.next().ok_or("--taille : LxH attendu")?;
                let t: Vec<u32> = v.split('x').filter_map(|s| s.trim().parse().ok()).collect();
                if t.len() != 2 {
                    return Err("--taille : LxH attendu (ex. 2560x1440)".into());
                }
                a.taille = (t[0].clamp(320, 7680), t[1].clamp(240, 4320));
            }
            "--ambiance" => {
                ambiance = Some(vitrine::Ambiance::lire(
                    &it.next().ok_or("--ambiance : nom attendu")?,
                )?);
            }
            "--soleil" => {
                let v = it.next().ok_or("--soleil : hauteur,azimut attendu")?;
                let s: Vec<f32> = v
                    .split(',')
                    .filter_map(|s| s.trim().parse().ok())
                    .filter(|x: &f32| x.is_finite())
                    .collect();
                if s.len() != 2 {
                    return Err("--soleil : hauteur,azimut attendu (degrés)".into());
                }
                soleil = Some([s[0].clamp(-90.0, 90.0), s[1]]);
            }
            "--aerosols" => aerosols = Some(nombre(it.next(), "--aerosols")?.clamp(0.1, 200.0)),
            "--ev" => ev100 = Some(nombre(it.next(), "--ev")?.clamp(-6.0, 20.0)),
            "--brume" => brume_m = Some(nombre(it.next(), "--brume")?.clamp(0.0, 100_000.0)),
            "--lampe" => lampe_lm = Some(nombre(it.next(), "--lampe")?.clamp(0.0, 200_000.0)),
            autre if autre.starts_with("--") => return Err(format!("option inconnue : {autre}")),
            dossier => a.carte = dossier.into(),
        }
    }
    if a.carte.as_os_str().is_empty() {
        return Err("dossier de carte attendu".into());
    }
    match ambiance {
        Some(nom) => {
            let mut r = vitrine::Reglages::new(nom);
            r.soleil = soleil;
            r.aerosols = aerosols;
            r.ev100 = ev100;
            r.brume_m = brume_m;
            r.lampe_lm = lampe_lm;
            a.ambiance = Some(r);
        }
        None if soleil.is_some()
            || aerosols.is_some()
            || ev100.is_some()
            || brume_m.is_some()
            || lampe_lm.is_some() =>
        {
            return Err("--soleil, --aerosols, --ev, --brume, --lampe : avec --ambiance seulement".into());
        }
        None => {}
    }
    if a.sans_gpu && a.capture.is_some() {
        return Err("--sans-gpu : pas de capture sans rendu".into());
    }
    Ok(a)
}

fn main() -> AppExit {
    let args = match lire_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("voir_monde : {e}");
            return AppExit::error();
        }
    };
    let debut = Instant::now();
    let _ = LANCEMENT.set(debut);
    let mut options = Options::default();
    if args.bati != FiltreBati::Aucun {
        options.racine_modeles = Some(args.assets.join("batiments"));
        options.racine_decor = Some(args.assets.clone());
    }
    let monde = match Monde::ouvrir(&args.carte, &options) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("voir_monde : {e}");
            return AppExit::error();
        }
    };
    println!(
        "monde ouvert en {:.2} s : {} triangles de routes (dessin complet {}), {} blocs de peinture, {} bâtiments \
         ({} modélisés), {} objets de décor ({} modèles introuvables : {:?})",
        debut.elapsed().as_secs_f64(),
        monde.nb_triangles_routes(),
        monde.dessin_routes().triangles.len(),
        monde.peinture().blocs().count(),
        monde.batiments().len(),
        monde.batiments().values().filter(|b| b.modele.is_some()).count(),
        monde.decor().len(),
        monde.modeles_decor_absents().len(),
        monde.modeles_decor_absents()
    );
    let reglages_bati = ReglagesBati {
        filtre: args.bati.clone(),
        pixels_fin: args.pixels_fin,
        ..default()
    };
    let reglages_lod = ReglagesLod {
        actif: !args.sans_lod,
        cache: args.cache_lod.clone(),
        forcer: args.forcer_lod,
    };
    let mut plugins = DefaultPlugins.set(AssetPlugin {
        file_path: args.assets.to_string_lossy().into_owned(),
        ..default()
    });
    if args.sans_gpu {
        // Pas d'application de rendu (exemple no_renderer de Bevy) : la visibilité reste calculée.
        plugins = plugins.set(RenderPlugin {
            render_creation: WgpuSettings {
                backends: None,
                ..default()
            }
            .into(),
            ..default()
        });
    }
    let mut app = App::new();
    if args.hors_ecran || args.sans_gpu {
        // Sans serveur d'affichage : pas de fenêtre, pas de winit, boucle sans attente (headless_renderer de Bevy).
        app.add_plugins(
            plugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    close_when_requested: false,
                    ..default()
                })
                .disable::<WinitPlugin>(),
        )
        .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO));
    } else {
        app.add_plugins(plugins.set(WindowPlugin {
            primary_window: Some(Window {
                present_mode: if args.sans_vsync {
                    PresentMode::AutoNoVsync
                } else {
                    PresentMode::default()
                },
                ..default()
            }),
            ..default()
        }));
    }
    if !args.sans_gpu {
        app.add_plugins(RenderDiagnosticsPlugin);
    }
    if let Some(r) = &args.ambiance {
        println!("{}", r.resume());
        // Sondes de reflet, brume dérivante, lumières locales.
        app.add_plugins(mcf_ambiance::McfAmbiancePlugin);
        if r.ambiance == vitrine::Ambiance::NuitPluie {
            app.add_plugins(mcf_meteo::McfPrecipitationsPlugin)
                .add_systems(Startup, vitrine::pluie)
                .add_systems(Update, vitrine::sol_mouille);
        }
    }
    app.add_plugins((
        mcf_meteo::McfMeteoPlugin,
        mcf_meteo::McfMateriauMeteoPlugin,
        McfTerrainPlugin::<MondeCharge>::default(),
        McfRevetementPlugin,
        McfBatiPlugin,
    ))
    .insert_resource(reglages_bati)
    .insert_resource(reglages_lod)
    .insert_resource(MondeCharge(Arc::new(monde)))
    .insert_resource(args)
    .init_resource::<Herbe>()
    .init_resource::<CibleRendu>()
    .add_systems(Startup, (scene, herbe))
    .add_systems(
        Update,
        (
            oeil.before(TerrainSet),
            completer_mipmaps,
            diag_lod.before(mesure),
            mesure,
        ),
    )
    .run()
}

/// `--diag-lod` : relevé des maillages sources des LOD automatiques, une fois, quand bâti et LOD sont prêts.
fn diag_lod(
    args: Res<Args>,
    (bati, lods): (Res<BatiJeu>, Res<LodAuto>),
    maillages: Res<Assets<Mesh>>,
    serveur: Res<AssetServer>,
    entites: Query<&Mesh3d>,
    mut fait: Local<bool>,
) {
    let Some(chemin) = &args.diag_lod else {
        return;
    };
    if *fait || !bati.pret() || !lods.pret() || lods.sources().next().is_none() {
        return;
    }
    *fait = true;
    let mut copies: HashMap<AssetId<Mesh>, usize> = HashMap::new();
    for m in &entites {
        *copies.entry(m.0.id()).or_default() += 1;
    }
    let mut lignes: Vec<(String, String)> = lods
        .sources()
        .map(|id| {
            let nom = serveur
                .get_path(id)
                .map_or_else(|| format!("{id:?}"), |p| p.to_string());
            let diag = maillages.get(id).map_or_else(
                || "maillage absent".to_owned(),
                |m| lod_auto::diagnostiquer(m).ligne(),
            );
            (nom, format!("{}\t{diag}", copies.get(&id).copied().unwrap_or(0)))
        })
        .collect();
    lignes.sort();
    let mut texte = format!("chemin\tcopies\t{}\n", lod_auto::ENTETE_DIAG);
    for (nom, l) in &lignes {
        texte.push_str(&format!("{}\t{l}\n", nom.replace('\t', " ")));
    }
    match std::fs::write(chemin, texte) {
        Ok(()) => println!(
            "diagnostic des LOD : {} maillages → {}",
            lignes.len(),
            chemin.display()
        ),
        Err(e) => eprintln!(
            "diagnostic des LOD : écriture refusée ({}) : {e}",
            chemin.display()
        ),
    }
}

/// Matériau du terrain nu : l'herbe de l'éditeur (`textures/herbe`, répétition 3 m), mipmaps calculées au
/// chargement comme dans l'éditeur.
#[derive(Resource, Default)]
struct Herbe {
    images: Vec<Handle<Image>>,
    materiau: Option<Handle<StandardMaterial>>,
}

fn herbe(
    assets: Res<AssetServer>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    mut herbe: ResMut<Herbe>,
    mut terrain: ResMut<TerrainRendu>,
) {
    let image = |carte: &str, srgb: bool| -> Handle<Image> {
        assets
            .load_builder()
            .with_settings(move |s: &mut ImageLoaderSettings| {
                s.is_srgb = srgb;
                s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    mag_filter: ImageFilterMode::Linear,
                    min_filter: ImageFilterMode::Linear,
                    mipmap_filter: ImageFilterMode::Linear,
                    anisotropy_clamp: 8,
                    ..default()
                });
            })
            .load(format!("textures/herbe/{carte}.png"))
    };
    let (diff, nor, arm) = (image("diff", true), image("nor_gl", false), image("arm", false));
    let m = materiaux.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(diff.clone()),
        normal_map_texture: Some(nor.clone()),
        metallic_roughness_texture: Some(arm.clone()),
        occlusion_texture: Some(arm.clone()),
        perceptual_roughness: 1.0,
        metallic: 0.0,
        uv_transform: Affine2::from_scale(Vec2::splat(1.0 / 3.0)),
        ..default()
    });
    herbe.images = vec![diff, nor, arm];
    herbe.materiau = Some(m.clone());
    terrain.materiau = Some(m);
}

fn completer_mipmaps(
    mut herbe: ResMut<Herbe>,
    mut images: ResMut<Assets<Image>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
) {
    if herbe.images.is_empty() {
        return;
    }
    let mut fait = false;
    herbe.images.retain(|h| {
        let Some(mut image) = images.get_mut(h) else {
            return true;
        };
        let srgb = image.texture_descriptor.format == TextureFormat::Rgba8UnormSrgb;
        let (l, hp) = (image.width(), image.height());
        if image.texture_descriptor.mip_level_count == 1
            && let Some(data) = image.data.as_ref()
            && let Some((chaine, niveaux)) = mipmaps(data, l, hp, srgb)
        {
            image.data = Some(chaine);
            image.texture_descriptor.mip_level_count = niveaux;
            fait = true;
        }
        false
    });
    if fait
        && let Some(m) = &herbe.materiau
        && let Some(m) = materiaux.get_mut(m)
    {
        // `AssetMut` n'émet `Modified` qu'à l'accès mutable.
        m.into_inner();
    }
}

/// Caméra fixe et soleil.
fn scene(
    mut commands: Commands,
    args: Res<Args>,
    monde: Res<MondeCharge>,
    mut images: ResMut<Assets<Image>>,
    mut cible_rendu: ResMut<CibleRendu>,
    milieux: Option<ResMut<Assets<ScatteringMedium>>>,
) {
    let [a, b] = monde.0.bornes();
    let cible_sol = args.cible.unwrap_or([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
    let sol = monde.0.hauteur(cible_sol) as f32;
    let cible = Vec3::new(cible_sol[0] as f32, sol + args.regard, cible_sol[1] as f32);
    // Cap 0 = regarder vers le nord (−Z) : la caméra est au sud de la cible.
    let cap = args.cap_deg.to_radians();
    let (sin, cos) = bevy::math::ops::sin_cos(cap);
    let arriere = Vec3::new(-sin, 0.0, cos);
    let mut oeil = cible + arriere * args.recul;
    let sol_oeil = monde.0.hauteur([f64::from(oeil.x), f64::from(oeil.z)]) as f32;
    oeil.y = sol_oeil.max(sol) + args.hauteur;
    let mut camera = commands.spawn((
        Camera3d::default(),
        Transform::from_translation(oeil).looking_at(cible, Vec3::Y),
    ));
    match &args.ambiance {
        Some(r) => vitrine::camera(&mut camera, r),
        None => {
            camera.insert((
                Exposure::SUNLIGHT,
                DistanceFog {
                    color: Color::srgb(0.70, 0.78, 0.88),
                    falloff: FogFalloff::from_visibility(12_000.0),
                    ..default()
                },
            ));
        }
    }
    let camera = camera.id();
    if args.hors_ecran || args.sans_gpu {
        // Sans GPU aussi : la taille de l'image donne le rapport largeur / hauteur de la projection.
        let (l, h) = args.taille;
        let mut image = Image::new_target_texture(l, h, TextureFormat::Rgba8UnormSrgb, None);
        image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let image = images.add(image);
        commands
            .entity(camera)
            .insert(RenderTarget::Image(image.clone().into()));
        cible_rendu.0 = Some(image);
    }
    println!("caméra : œil {oeil:?}, cible {cible:?}");
    if let Some(r) = &args.ambiance {
        let Some(mut milieux) = milieux else {
            error!("--ambiance : pas d'atmosphère sans rendu");
            return;
        };
        // Ombres du soleil jusqu'à 4 fois la distance œil-cible (au moins 400 m).
        let portee = (oeil.distance(cible) * 4.0).clamp(400.0, 3000.0);
        vitrine::ciel(&mut commands, &mut milieux, r, portee);
        let (posees, sans_reglage) = vitrine::lampadaires(&mut commands, &monde.0, r, cible_sol, 600.0);
        if r.ambiance == vitrine::Ambiance::NuitPluie {
            println!(
                "lampadaires : {posees} lumières posées, {sans_reglage} modèles sans réglage (sans lumière)"
            );
        }
        vitrine::sonde(
            &mut commands,
            r,
            Vec3::new(cible.x, sol, cible.z),
            Vec3::new(90.0, 24.0, 90.0),
        );
        return;
    }
    commands.spawn((
        DirectionalLight {
            illuminance: lux::RAW_SUNLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(0.3, 1.0, 0.45).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.75, 0.82, 1.0),
        brightness: 4000.0,
        ..default()
    });
}

/// L'œil du terrain fin suit la caméra.
fn oeil(
    cameras: Query<&Transform, With<Camera3d>>,
    monde: Res<MondeCharge>,
    mut terrain: ResMut<TerrainRendu>,
) {
    let Ok(t) = cameras.single() else {
        return;
    };
    let p = t.translation;
    let sol = monde.0.hauteur([f64::from(p.x), f64::from(p.z)]) as f32;
    let voulu = Some(Oeil {
        sol: Vec3::new(p.x, sol, p.z),
        hauteur: (p.y - sol).max(0.0),
    });
    if terrain.oeil != voulu {
        terrain.oeil = voulu;
    }
}

/// Triangles comptés sur le CPU (passe principale de la caméra, [`BilanVue`]).
fn bilan_cpu(
    cameras: &Query<&VisibleEntities, With<Camera3d>>,
    entites: &Query<&Mesh3d>,
    assets: &Assets<Mesh>,
) -> BilanVue {
    cameras
        .single()
        .map(|v| bilan_camera(v, entites, assets))
        .unwrap_or_default()
}

/// Triangles (somme des passes, diagnostics de rendu), maillages visibles et maillages distincts visibles, puis le
/// compte du CPU (passe principale).
fn compter(
    diagnostics: Option<&DiagnosticsStore>,
    maillages: &Query<(&ViewVisibility, &Mesh3d)>,
    cpu: BilanVue,
) -> String {
    let triangles = diagnostics
        .map(|store| {
            mcf_bench::aggregate_render(store.iter().filter_map(|d| Some((d.path().as_str(), d.value()?))))
        })
        .and_then(|t| t.triangles);
    let mut visibles = 0usize;
    let mut distincts = HashSet::new();
    for (vu, mesh) in maillages {
        if vu.get() {
            visibles += 1;
            distincts.insert(mesh.0.id());
        }
    }
    format!(
        "{} triangles GPU, {visibles} maillages visibles ({} distincts) ; CPU passe principale : {} triangles, {} \
         maillages ({} distincts, {} sans données)",
        triangles.map_or_else(|| "n/d".to_owned(), |t| format!("{t:.0}")),
        distincts.len(),
        cpu.triangles,
        cpu.maillages,
        cpu.distincts,
        cpu.sans_donnees
    )
}

/// Temps d'image (120 dernières images), état du revêtement et du bâti, compteurs de rendu et capture.
#[allow(clippy::too_many_arguments)]
fn mesure(
    mut commands: Commands,
    temps: Res<Time>,
    args: Res<Args>,
    revetement: Res<RevetementJeu>,
    terrain: Res<TerrainRendu>,
    // Un seul paramètre pour deux ressources : un système Bevy a 16 paramètres au plus.
    (bati, lods): (Res<BatiJeu>, Res<LodAuto>),
    diagnostics: Option<Res<DiagnosticsStore>>,
    maillages: Query<(&ViewVisibility, &Mesh3d)>,
    cameras: Query<&VisibleEntities, With<Camera3d>>,
    entites: Query<&Mesh3d>,
    assets_maillages: Res<Assets<Mesh>>,
    mut images: Local<u32>,
    mut fenetre: Local<Vec<f32>>,
    // Image de la capture (ou de la fin de la mesure) et budget dépassé : la sortie suit 30 images plus tard.
    mut capture_faite: Local<Option<(u32, bool)>>,
    mut sortie: MessageWriter<AppExit>,
    cible_rendu: Res<CibleRendu>,
) {
    *images += 1;
    fenetre.push(temps.delta_secs() * 1000.0);
    if fenetre.len() > 120 {
        fenetre.remove(0);
    }
    if let Some((n, budget_depasse)) = *capture_faite {
        // La capture est écrite pendant les images suivantes : sortie un peu plus tard.
        if *images >= n.saturating_add(30) {
            sortie.write(if budget_depasse {
                AppExit::error()
            } else {
                AppExit::Success
            });
        }
        return;
    }
    if images.is_multiple_of(120) {
        let moyenne = fenetre.iter().sum::<f32>() / fenetre.len() as f32;
        println!(
            "image {} : {moyenne:.2} ms en moyenne, revêtement {} ({} tuiles, {} Kio), {} tuiles fines ; bâti {} \
             ({} blocs en {} cases, {} modèles de bâtiments, {} modèles de décor {:?}) ; {}",
            *images,
            if revetement.pret() { "prêt" } else { "en attente" },
            revetement.nb_tuiles(),
            revetement.octets() / 1024,
            terrain.nb_tuiles_fines(),
            if bati.pret() { "prêt" } else { "en attente" },
            bati.nb_blocs(),
            bati.nb_cases(),
            bati.nb_modeles_bati(),
            bati.nb_modeles_decor(),
            bati.decor_par_categorie(),
            compter(
                diagnostics.as_deref(),
                &maillages,
                bilan_cpu(&cameras, &entites, &assets_maillages)
            )
        );
    }
    if args.capture.is_none() && !args.sans_gpu {
        return;
    }
    // Modèles qui ne se chargent pas (fichier refusé par Bevy) : mesure quand même, au plus tard à 3 × `--images`.
    // Les LOD automatiques comptent : la mesure attend qu'ils soient posés.
    let bati_pret = (bati.pret() && lods.pret()) || *images >= args.images.saturating_mul(3);
    if *images >= args.images && revetement.pret() && bati_pret {
        let depuis_lancement = |t: Option<Instant>| match (t, LANCEMENT.get()) {
            (Some(t), Some(l)) => format!("{:.2} s", t.saturating_duration_since(*l).as_secs_f64()),
            _ => "n/d".to_owned(),
        };
        println!(
            "{} ; depuis le lancement : 1re demande de LOD à {}, dernier résultat à {}, mesure à {}",
            lods.bilan(),
            depuis_lancement(lods.debut()),
            depuis_lancement(lods.fin()),
            depuis_lancement(Some(Instant::now()))
        );
        let cpu = bilan_cpu(&cameras, &entites, &assets_maillages);
        let budget_ok = args.budget_triangles.is_none_or(|b| cpu.triangles <= b);
        if let Some(b) = args.budget_triangles {
            println!(
                "budget de triangles (CPU, passe principale) : {} / {b} : {}",
                cpu.triangles,
                if budget_ok { "OK" } else { "DÉPASSÉ" }
            );
        }
        let Some(chemin) = &args.capture else {
            // --sans-gpu : relevé final, puis sortie.
            println!(
                "mesure sans GPU : image {} ; bâti {} ({} blocs, {} modèles de bâtiments, {} modèles de décor {:?}) ; {}",
                *images,
                if bati.pret() {
                    "prêt"
                } else {
                    "PAS PRÊT (délai dépassé)"
                },
                bati.nb_blocs(),
                bati.nb_modeles_bati(),
                bati.nb_modeles_decor(),
                bati.decor_par_categorie(),
                compter(diagnostics.as_deref(), &maillages, cpu)
            );
            sortie.write(if budget_ok {
                AppExit::Success
            } else {
                AppExit::error()
            });
            // Plus de mesure : la sortie est demandée (le test ci-dessus ne réécrit pas AppExit).
            *capture_faite = Some((u32::MAX - 30, !budget_ok));
            return;
        };
        let moyenne = fenetre.iter().sum::<f32>() / fenetre.len() as f32;
        println!(
            "capture {} : image {}, {moyenne:.2} ms en moyenne sur {} images ; bâti {} ({} blocs, {} modèles de \
             bâtiments, {} modèles de décor {:?}) ; {}",
            chemin.display(),
            *images,
            fenetre.len(),
            if bati.pret() {
                "prêt"
            } else {
                "PAS PRÊT (délai dépassé)"
            },
            bati.nb_blocs(),
            bati.nb_modeles_bati(),
            bati.nb_modeles_decor(),
            bati.decor_par_categorie(),
            compter(diagnostics.as_deref(), &maillages, cpu)
        );
        let capture = match &cible_rendu.0 {
            Some(image) => Screenshot::image(image.clone()),
            None => Screenshot::primary_window(),
        };
        commands.spawn(capture).observe(save_to_disk(chemin.clone()));
        *capture_faite = Some((*images, !budget_ok));
    }
}
