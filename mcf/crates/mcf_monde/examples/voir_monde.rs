//! Affiche un monde (`mcf_monde`) comme le jeu le voit : terrain, revêtement (routes, peinture du sol, B-04), bâti
//! et décor (B-05).
//!
//! ```text
//! cargo run -p mcf_monde --features rendu --example voir_monde -- <dossier de carte> \
//!     [--cible x,z] [--recul m] [--hauteur m] [--cap degrés] [--capture fichier.png] [--images n] \
//!     [--assets dossier] [--bati tout|aucun|fiche:<texte>] [--sans-vsync] [--hors-ecran]
//! ```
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
//! - Le relevé donne aussi les objets du décor prêts par catégorie d'affichage (`mcf_monde::distances`, E-41).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::AssetPlugin;
use bevy::camera::Exposure;
use bevy::camera::RenderTarget;
use bevy::diagnostic::DiagnosticsStore;
use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor,
};
use bevy::light::light_consts::lux;
use bevy::math::Affine2;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::render_resource::TextureFormat;
use bevy::render::render_resource::TextureUsages;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{ExitCondition, PresentMode};
use bevy::winit::WinitPlugin;
use mcf_monde::rendu::{
    BatiJeu, FiltreBati, McfBatiPlugin, McfRevetementPlugin, McfTerrainPlugin, MondeCharge, Oeil,
    ReglagesBati, RevetementJeu, TerrainRendu, TerrainSet, mipmaps,
};
use mcf_monde::{Monde, Options};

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
}

/// Largeur et hauteur de l'image du rendu `--hors-ecran` (celles de la fenêtre par défaut).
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
    };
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
            autre if autre.starts_with("--") => return Err(format!("option inconnue : {autre}")),
            dossier => a.carte = dossier.into(),
        }
    }
    if a.carte.as_os_str().is_empty() {
        return Err("dossier de carte attendu".into());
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
        ..default()
    };
    let plugins = DefaultPlugins.set(AssetPlugin {
        file_path: args.assets.to_string_lossy().into_owned(),
        ..default()
    });
    let mut app = App::new();
    if args.hors_ecran {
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
    app.add_plugins((
        RenderDiagnosticsPlugin,
        mcf_meteo::McfMeteoPlugin,
        mcf_meteo::McfMateriauMeteoPlugin,
        McfTerrainPlugin::<MondeCharge>::default(),
        McfRevetementPlugin,
        McfBatiPlugin,
    ))
    .insert_resource(reglages_bati)
    .insert_resource(MondeCharge(Arc::new(monde)))
    .insert_resource(args)
    .init_resource::<Herbe>()
    .init_resource::<CibleRendu>()
    .add_systems(Startup, (scene, herbe))
    .add_systems(Update, (oeil.before(TerrainSet), completer_mipmaps, mesure))
    .run()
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
    if fait && let Some(m) = &herbe.materiau {
        let _ = materiaux.get_mut(m);
    }
}

/// Caméra fixe et soleil.
fn scene(
    mut commands: Commands,
    args: Res<Args>,
    monde: Res<MondeCharge>,
    mut images: ResMut<Assets<Image>>,
    mut cible_rendu: ResMut<CibleRendu>,
) {
    let [a, b] = monde.0.bornes();
    let cible = args.cible.unwrap_or([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
    let sol = monde.0.hauteur(cible) as f32;
    let cible = Vec3::new(cible[0] as f32, sol, cible[1] as f32);
    // Cap 0 = regarder vers le nord (−Z) : la caméra est au sud de la cible.
    let cap = args.cap_deg.to_radians();
    let (sin, cos) = bevy::math::ops::sin_cos(cap);
    let arriere = Vec3::new(-sin, 0.0, cos);
    let mut oeil = cible + arriere * args.recul;
    let sol_oeil = monde.0.hauteur([f64::from(oeil.x), f64::from(oeil.z)]) as f32;
    oeil.y = sol_oeil.max(sol) + args.hauteur;
    let camera = commands
        .spawn((
            Camera3d::default(),
            Exposure::SUNLIGHT,
            Transform::from_translation(oeil).looking_at(cible, Vec3::Y),
            DistanceFog {
                color: Color::srgb(0.70, 0.78, 0.88),
                falloff: FogFalloff::from_visibility(12_000.0),
                ..default()
            },
        ))
        .id();
    if args.hors_ecran {
        let (l, h) = TAILLE_HORS_ECRAN;
        let mut image = Image::new_target_texture(l, h, TextureFormat::Rgba8UnormSrgb, None);
        image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let image = images.add(image);
        commands
            .entity(camera)
            .insert(RenderTarget::Image(image.clone().into()));
        cible_rendu.0 = Some(image);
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
    println!("caméra : œil {oeil:?}, cible {cible:?}");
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

/// Triangles (somme des passes, diagnostics de rendu), maillages visibles et maillages distincts visibles.
fn compter(diagnostics: Option<&DiagnosticsStore>, maillages: &Query<(&ViewVisibility, &Mesh3d)>) -> String {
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
        "{} triangles, {visibles} maillages visibles ({} distincts)",
        triangles.map_or_else(|| "n/d".to_owned(), |t| format!("{t:.0}")),
        distincts.len()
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
    bati: Res<BatiJeu>,
    diagnostics: Option<Res<DiagnosticsStore>>,
    maillages: Query<(&ViewVisibility, &Mesh3d)>,
    mut images: Local<u32>,
    mut fenetre: Local<Vec<f32>>,
    mut capture_faite: Local<Option<u32>>,
    mut sortie: MessageWriter<AppExit>,
    cible_rendu: Res<CibleRendu>,
) {
    *images += 1;
    fenetre.push(temps.delta_secs() * 1000.0);
    if fenetre.len() > 120 {
        fenetre.remove(0);
    }
    if let Some(n) = *capture_faite {
        // La capture est écrite pendant les images suivantes : sortie un peu plus tard.
        if *images >= n + 30 {
            sortie.write(AppExit::Success);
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
            compter(diagnostics.as_deref(), &maillages)
        );
    }
    let Some(chemin) = &args.capture else {
        return;
    };
    // Modèles qui ne se chargent pas (fichier refusé par Bevy) : capture quand même, au plus tard à 3 × `--images`.
    let bati_pret = bati.pret() || *images >= args.images.saturating_mul(3);
    if *images >= args.images && revetement.pret() && bati_pret {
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
            compter(diagnostics.as_deref(), &maillages)
        );
        let capture = match &cible_rendu.0 {
            Some(image) => Screenshot::image(image.clone()),
            None => Screenshot::primary_window(),
        };
        commands.spawn(capture).observe(save_to_disk(chemin.clone()));
        *capture_faite = Some(*images);
    }
}
