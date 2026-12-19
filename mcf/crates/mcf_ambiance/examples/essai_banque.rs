//! Essai de la banque de Tolosa (consigne C-2026-12-18-E4) : exposition adaptative et ombres des lampes proches,
//! avant / après, sur le GLB de la banque (hors git, dépôt du jeu).
//!
//! ```text
//! cargo run -p mcf_ambiance --example essai_banque -- --vue hall --mode avant
//! cargo run -p mcf_ambiance --example essai_banque -- --vue coffres --mode apres
//! cargo run -p mcf_ambiance --example essai_banque --release -- --vue hall --mode apres --mesure --duree 20
//! ```
//!
//! - `--mode avant` : comme le jeu au moment de l'essai G2 : exposition fixe EV100 13,8, lampes du glTF sans ombre.
//! - `--mode apres` : [`ExpositionAdaptative`] (dehors 13,8, bornes 8 à 14, transition 1,5 s) avec deux
//!   [`ZoneExposition`] (rez-de-chaussée EV100 11, sous-sols EV100 9,5) et [`AdopterLumieres`] sur la banque : ombre
//!   pour les `--ombres` lampes les plus proches de la caméra (2 par défaut), et une [`ZoneLumieres`] par niveau
//!   (les lampes d'un autre niveau que la caméra sont éteintes : plus de lumière à travers les dalles).
//! - `--vue dehors|hall|coffres` : pose de la caméra ; `--pose px,py,pz,vx,vy,vz` : pose libre.
//! - `--entree` : la caméra entre de la rue dans le hall en 8 s (transition de l'exposition visible).
//! - `--ev <ev100>` : exposition fixe (les deux modes), pour comparer.
//! - `--assets <dossier>` : dossier `assets` du jeu (défaut `G:/MCF-Remember-this-life/assets`) ; GLB lu :
//!   `batiments/banque_centrale/jeu/banque_centrale_tolosa.glb` (LOD0, textures KTX2).
//! - Fenêtre : `--largeur`, `--hauteur` (1600 × 900), `--position x,y` (`-4000,0` : hors écran).
//! - Capture : `MCF_CAPTURE=<chemin.png>` après `MCF_IMAGES` images (600 par défaut), puis fermeture.
//! - `--sans-zones` : mode après sans les zones de lumière par niveau (comparaison).
//! - `--carte-ombre <taille>` : taille d'une face de la carte d'ombre des points lumineux (1024 par défaut, Bevy).
//! - `--ambiante <cd/m²>` : luminosité de la `GlobalAmbientLight` (80 par défaut, Bevy).
//! - `--ambiante-sous-sols <facteur>` : facteur ambiant des zones de lumière des sous-sols (1 par défaut).
//! - `--lampes` : à 5 s, liste chaque point lumineux (position monde, intensité, zone de lumière).
//! - `--mesure` (`--duree`, 20 s) : caméra fixe, temps par image et temps GPU par passe (`passes.csv`) dans
//!   `mcf/bench/results/<date>_banque_<vue>_<mode>/`.
//!
//! Banque posée à l'origine, sans rotation (entrée vers −Z). Niveaux : rez 0,02 m, étage 7,02 m, sous-sols −5,98 et
//! −11,98 m. Sol plan à y = 0 autour de la banque seulement (les sous-sols ne sont pas couverts par le sol).

use bevy::asset::{AssetPlugin, LoadState};
use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::{CascadeShadowConfigBuilder, PointLightShadowMap, light_consts};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{PresentMode, WindowResolution};
use mcf_ambiance::McfAmbiancePlugin;
use mcf_ambiance::exposition::{EtatExposition, ExpositionAdaptative, ZoneExposition};
use mcf_ambiance::lumieres::{AdopterLumieres, BudgetOmbres, EtatZoneLumiere, OMBRES_MAX, ZoneLumieres};
use mcf_bench::{BenchCamera, BenchPlugin, BenchSettings, CameraKey, CameraPath};

const GLB: &str = "batiments/banque_centrale/jeu/banque_centrale_tolosa.glb";
const ASSETS_DEFAUT: &str = "G:/MCF-Remember-this-life/assets";
/// Exposition fixe du jeu au moment de l'essai G2 (réglée pour le soleil).
const EV100_JEU: f32 = 13.8;
/// Emprise de la banque (m, mesurée sur le GLB) : x ±32,44, y −12,36 à 16, z −22,44 à 25,55.
const EMPRISE_MIN: Vec3 = Vec3::new(-32.44, -12.36, -22.44);
const EMPRISE_MAX: Vec3 = Vec3::new(32.44, 16.0, 25.55);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Vue {
    Dehors,
    Hall,
    Coffres,
}

#[derive(Resource, Debug, Clone)]
struct Args {
    apres: bool,
    vue: Vue,
    pose: Option<(Vec3, Vec3)>,
    entree: bool,
    ev100: Option<f32>,
    ombres: usize,
    assets: String,
    largeur: u32,
    hauteur: u32,
    position: Option<IVec2>,
    mesure: bool,
    lampes: bool,
    sans_zones: bool,
    carte_ombre: usize,
    ambiante: Option<f32>,
    ambiante_sous_sols: f32,
    duree: f32,
}

impl Args {
    fn parse() -> Result<Self, String> {
        let mut a = Self {
            apres: true,
            vue: Vue::Hall,
            pose: None,
            entree: false,
            ev100: None,
            ombres: 2,
            assets: ASSETS_DEFAUT.to_owned(),
            largeur: 1600,
            hauteur: 900,
            position: None,
            mesure: false,
            lampes: false,
            sans_zones: false,
            carte_ombre: 1024,
            ambiante: None,
            ambiante_sous_sols: 1.0,
            duree: 20.0,
        };
        let mut it = std::env::args().skip(1);
        let nombres = |v: &str, n: usize| -> Result<Vec<f32>, String> {
            let x: Vec<f32> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
            if x.len() == n && x.iter().all(|f| f.is_finite() && f.abs() < 100_000.0) {
                Ok(x)
            } else {
                Err(format!("« {v} » : {n} nombres attendus"))
            }
        };
        while let Some(option) = it.next() {
            let mut valeur = || it.next().ok_or(format!("{option} : valeur manquante"));
            match option.as_str() {
                "--mode" => {
                    a.apres = match valeur()?.as_str() {
                        "avant" => false,
                        "apres" => true,
                        v => return Err(format!("--mode « {v} » : avant ou apres")),
                    }
                }
                "--vue" => {
                    a.vue = match valeur()?.as_str() {
                        "dehors" => Vue::Dehors,
                        "hall" => Vue::Hall,
                        "coffres" => Vue::Coffres,
                        v => return Err(format!("--vue « {v} » : dehors, hall ou coffres")),
                    }
                }
                "--pose" => {
                    let p = nombres(&valeur()?, 6)?;
                    a.pose = Some((Vec3::new(p[0], p[1], p[2]), Vec3::new(p[3], p[4], p[5])));
                }
                "--entree" => a.entree = true,
                "--ev" => {
                    let v = nombres(&valeur()?, 1)?[0];
                    a.ev100 = Some(v.clamp(-6.0, 20.0));
                }
                "--ombres" => {
                    a.ombres = valeur()?
                        .parse::<usize>()
                        .map_err(|e| format!("--ombres : {e}"))?
                        .min(OMBRES_MAX);
                }
                "--assets" => a.assets = valeur()?,
                "--largeur" => a.largeur = nombres(&valeur()?, 1)?[0].clamp(320.0, 7680.0) as u32,
                "--hauteur" => a.hauteur = nombres(&valeur()?, 1)?[0].clamp(240.0, 4320.0) as u32,
                "--position" => {
                    let p = nombres(&valeur()?, 2)?;
                    a.position = Some(IVec2::new(p[0] as i32, p[1] as i32));
                }
                "--mesure" => a.mesure = true,
                "--lampes" => a.lampes = true,
                "--sans-zones" => a.sans_zones = true,
                "--ambiante-sous-sols" => a.ambiante_sous_sols = nombres(&valeur()?, 1)?[0].clamp(0.0, 1.0),
                "--ambiante" => a.ambiante = Some(nombres(&valeur()?, 1)?[0].clamp(0.0, 10_000.0)),
                "--carte-ombre" => {
                    a.carte_ombre = nombres(&valeur()?, 1)?[0].clamp(64.0, 4096.0) as usize;
                }
                "--duree" => a.duree = nombres(&valeur()?, 1)?[0].clamp(2.0, 600.0),
                autre => {
                    return Err(format!(
                        "option inconnue « {autre} » (voir l'en-tête de l'exemple)"
                    ));
                }
            }
        }
        Ok(a)
    }

    fn nom_vue(&self) -> &'static str {
        match self.vue {
            Vue::Dehors => "dehors",
            Vue::Hall => "hall",
            Vue::Coffres => "coffres",
        }
    }

    fn nom_mode(&self) -> &'static str {
        if self.apres { "apres" } else { "avant" }
    }

    /// Position de la caméra et point visé.
    fn pose(&self) -> (Vec3, Vec3) {
        self.pose.unwrap_or(match self.vue {
            // Rue, façade à ≈ 38 m (entrée vers −Z).
            Vue::Dehors => (Vec3::new(0.0, 1.7, -60.0), Vec3::new(0.0, 6.0, 0.0)),
            // Juste après la porte d'entrée, vers le fond du hall.
            Vue::Hall => (Vec3::new(0.0, 1.72, -16.0), Vec3::new(0.0, 2.5, 10.0)),
            // Dans la salle des coffres (sous-sol 2), vers la porte ronde.
            Vue::Coffres => (Vec3::new(-16.0, -10.26, 10.0), Vec3::new(-18.6, -10.0, -0.7)),
        })
    }
}

fn main() -> AppExit {
    let args = match Args::parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return AppExit::error();
        }
    };
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: args.assets.clone(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: format!("MCF — banque ({}, {})", args.nom_vue(), args.nom_mode()),
                    present_mode: if args.mesure {
                        PresentMode::AutoNoVsync
                    } else {
                        PresentMode::AutoVsync
                    },
                    resolution: WindowResolution::new(args.largeur, args.hauteur)
                        .with_scale_factor_override(1.0),
                    position: args
                        .position
                        .map_or(WindowPosition::Automatic, WindowPosition::At),
                    ..default()
                }),
                ..default()
            }),
    )
    .add_plugins(McfAmbiancePlugin)
    .insert_resource(PointLightShadowMap {
        size: args.carte_ombre,
    })
    .insert_resource(BudgetOmbres {
        max: args.ombres,
        ..default()
    })
    .insert_resource(ClearColor(Color::srgb(0.45, 0.62, 0.85)));
    if let Some(brightness) = args.ambiante {
        app.insert_resource(GlobalAmbientLight {
            brightness,
            ..default()
        });
    }
    if args.mesure {
        let mut reglages = BenchSettings::new(&format!("banque_{}_{}", args.nom_vue(), args.nom_mode()))
            .note("vue", args.nom_vue())
            .note("mode", args.nom_mode())
            .note("ombres", args.ombres)
            .note("carte_ombre", args.carte_ombre)
            .note("zones_lumieres", !args.sans_zones)
            .note("ambiante_sous_sols", args.ambiante_sous_sols)
            .note("resolution", format!("{}x{}", args.largeur, args.hauteur));
        if let Some(ev) = args.ev100 {
            reglages = reglages.note("ev100_fixe", ev);
        }
        reglages.warmup_secs = 8.0;
        reglages.duration_secs = args.duree;
        app.add_plugins(BenchPlugin(reglages));
    }
    app.insert_resource(args)
        .add_systems(Startup, (scene, camera))
        .add_systems(Update, (capture, journal, journal_textures, lister_lampes));
    app.run()
}

fn scene(
    mut commandes: Commands,
    args: Res<Args>,
    serveur: Res<AssetServer>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
) {
    let mut banque = commandes.spawn((
        Name::new("banque"),
        WorldAssetRoot(serveur.load(GltfAssetLabel::Scene(0).from_asset(GLB))),
        Transform::IDENTITY,
    ));
    if args.apres {
        banque.insert(AdopterLumieres::default());
        // Rez-de-chaussée (hall) : lumière du jour par l'entrée et les vitres, plus sombre que la rue.
        let rez = (
            Vec3::new(EMPRISE_MIN.x, -0.5, EMPRISE_MIN.z),
            Vec3::new(EMPRISE_MAX.x, 6.9, EMPRISE_MAX.z),
        );
        // Sous-sols 1 et 2 (salle des coffres) : éclairés par les seules lampes.
        let sous_sols = (EMPRISE_MIN, Vec3::new(EMPRISE_MAX.x, -0.5, EMPRISE_MAX.z));
        for (nom, (min, max), ev100) in [("zone rez", rez, 11.0), ("zone sous-sols", sous_sols, 9.5)] {
            commandes.spawn((
                Name::new(nom),
                ZoneExposition {
                    fondu_m: 1.5,
                    ..ZoneExposition::new((max - min) * 0.5, ev100)
                },
                Transform::from_translation((min + max) * 0.5),
            ));
        }
        // Une zone de lumières par niveau (C-2026-12-19-E5, a) : les lampes d'un niveau n'éclairent plus à travers
        // les dalles. Limites 0,3 m sous chaque sol ; lampes du GLB à −8,6 / −7,7 (sous-sol 2), −2,6 / −1,7
        // (sous-sol 1), 3,4 / 4,9 (rez), 10,4 / 11,9 m (étage).
        let niveaux = if args.sans_zones {
            &[][..]
        } else {
            &[
                ("lumières sous-sol 2", EMPRISE_MIN.y, -6.3, false),
                ("lumières sous-sol 1", -6.3, -0.3, false),
                ("lumières rez", -0.3, 6.7, true),
                ("lumières étage", 6.7, EMPRISE_MAX.y, true),
            ][..]
        };
        for &(nom, bas, haut, visible_dehors) in niveaux {
            let min = Vec3::new(EMPRISE_MIN.x, bas, EMPRISE_MIN.z);
            let max = Vec3::new(EMPRISE_MAX.x, haut, EMPRISE_MAX.z);
            commandes.spawn((
                Name::new(nom),
                ZoneLumieres {
                    visible_dehors,
                    // Sous-sols (non visibles du dehors) : facteur ambiant de --ambiante-sous-sols.
                    ambiante: if visible_dehors {
                        1.0
                    } else {
                        args.ambiante_sous_sols
                    },
                    ..ZoneLumieres::new((max - min) * 0.5)
                },
                Transform::from_translation((min + max) * 0.5),
            ));
        }
    }
    // Soleil de l'après-midi, ombres en cascades jusqu'à 150 m.
    commandes.spawn((
        DirectionalLight {
            illuminance: light_consts::lux::RAW_SUNLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-30.0, 60.0, -40.0).looking_at(Vec3::ZERO, Vec3::Y),
        CascadeShadowConfigBuilder {
            maximum_distance: 150.0,
            ..default()
        }
        .build(),
    ));
    // Sol plan autour de la banque, sans couvrir son emprise (les sous-sols restent ouverts au-dessus).
    let sol = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.32, 0.30),
        perceptual_roughness: 0.9,
        ..default()
    });
    let bandes = [
        (Vec2::new(-400.0, -400.0), Vec2::new(400.0, EMPRISE_MIN.z)),
        (Vec2::new(-400.0, EMPRISE_MAX.z), Vec2::new(400.0, 400.0)),
        (
            Vec2::new(-400.0, EMPRISE_MIN.z),
            Vec2::new(EMPRISE_MIN.x, EMPRISE_MAX.z),
        ),
        (
            Vec2::new(EMPRISE_MAX.x, EMPRISE_MIN.z),
            Vec2::new(400.0, EMPRISE_MAX.z),
        ),
    ];
    for (min, max) in bandes {
        let taille = max - min;
        let centre = (min + max) * 0.5;
        commandes.spawn((
            Mesh3d(maillages.add(Plane3d::default().mesh().size(taille.x, taille.y))),
            MeshMaterial3d(sol.clone()),
            Transform::from_xyz(centre.x, 0.0, centre.y),
        ));
    }
}

fn camera(mut commandes: Commands, args: Res<Args>) {
    let (position, vise) = args.pose();
    let mut camera = commandes.spawn((
        Camera3d::default(),
        Transform::from_translation(position).looking_at(vise, Vec3::Y),
        Hdr,
        Tonemapping::TonyMcMapface,
        Bloom::NATURAL,
        Msaa::Sample4,
    ));
    match (args.apres, args.ev100) {
        (_, Some(ev100)) => {
            camera.insert(Exposure { ev100 });
        }
        (true, None) => {
            camera.insert(ExpositionAdaptative {
                ev100_exterieur: EV100_JEU,
                ..default()
            });
        }
        (false, None) => {
            camera.insert(Exposure { ev100: EV100_JEU });
        }
    }
    let cle = |time: f32, position: Vec3, look_at: Vec3| CameraKey {
        time,
        position,
        look_at,
    };
    let parcours = if args.entree {
        // De la rue au hall en 8 s, puis 4 s immobile (fin de la transition).
        CameraPath::new(vec![
            cle(0.0, Vec3::new(0.0, 1.72, -40.0), Vec3::new(0.0, 2.5, 0.0)),
            cle(8.0, position, vise),
            cle(12.0, position + Vec3::new(0.0, 0.0, 0.01), vise),
        ])
    } else if args.mesure {
        // Caméra fixe (le parcours exige deux points distincts dans le temps).
        CameraPath::new(vec![cle(0.0, position, vise), cle(args.duree, position, vise)])
    } else {
        None
    };
    if let Some(p) = parcours {
        camera.insert(BenchCamera(p));
    }
}

/// `--entree` sans mesure : la caméra suit le parcours (le banc de mesure le fait lui-même avec `--mesure`).
/// Capture : `MCF_CAPTURE=<chemin.png>` après `MCF_IMAGES` images (600 par défaut), puis fermeture.
fn capture(
    mut commandes: Commands,
    args: Res<Args>,
    temps: Res<Time>,
    mut cameras: Query<(&mut Transform, &BenchCamera)>,
    mut images: Local<u32>,
    mut sortie: MessageWriter<AppExit>,
) {
    if args.entree && !args.mesure {
        for (mut t, parcours) in &mut cameras {
            *t = parcours.0.transform_at(temps.elapsed_secs());
        }
    }
    let Ok(chemin) = std::env::var("MCF_CAPTURE") else {
        return;
    };
    let n: u32 = std::env::var("MCF_IMAGES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(600);
    *images += 1;
    if *images == n {
        commandes
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(chemin));
    }
    if *images == n + 20 {
        sortie.write(AppExit::Success);
    }
}

/// Une ligne par seconde : exposition, lampes et ombres (preuve brute pour le compte rendu).
fn journal(
    temps: Res<Time>,
    mut derniere: Local<u32>,
    cameras: Query<(&Transform, &Exposure, Option<&EtatExposition>), With<Camera3d>>,
    points: Query<&PointLight>,
    spots: Query<&SpotLight>,
) {
    let s = temps.elapsed_secs() as u32;
    if s == *derniere {
        return;
    }
    *derniere = s;
    let allumees = points.iter().filter(|p| p.intensity > 0.0).count()
        + spots.iter().filter(|p| p.intensity > 0.0).count();
    let ombres = points.iter().filter(|p| p.shadow_maps_enabled).count()
        + spots.iter().filter(|p| p.shadow_maps_enabled).count();
    for (t, e, etat) in &cameras {
        info!(
            "t={s} s caméra=({:.1}, {:.1}, {:.1}) ev100={:.2} cible={} lampes={} (point {}, spot {}) allumées={allumees} avec ombre={ombres}",
            t.translation.x,
            t.translation.y,
            t.translation.z,
            e.ev100,
            etat.map_or("-".to_owned(), |e| format!("{:.2}", e.cible)),
            points.iter().count() + spots.iter().count(),
            points.iter().count(),
            spots.iter().count(),
        );
    }
}

/// Une ligne par seconde : textures de couleur des matériaux (chargées, en attente, en échec), pour C-2026-12-19-E8.
/// La première erreur de chargement est écrite en entier.
fn journal_textures(
    temps: Res<Time>,
    mut derniere: Local<u32>,
    mut erreur_ecrite: Local<bool>,
    serveur: Res<AssetServer>,
    images: Res<Assets<Image>>,
    materiaux: Res<Assets<StandardMaterial>>,
) {
    let s = temps.elapsed_secs() as u32;
    if s == *derniere {
        return;
    }
    *derniere = s;
    let (mut avec, mut chargees, mut attente, mut echec) = (0, 0, 0, 0);
    for (_, m) in materiaux.iter() {
        let Some(h) = &m.base_color_texture else {
            continue;
        };
        avec += 1;
        if images.get(h).is_some() {
            chargees += 1;
            continue;
        }
        match serveur.get_load_state(h.id()) {
            Some(LoadState::Failed(e)) => {
                echec += 1;
                if !*erreur_ecrite {
                    *erreur_ecrite = true;
                    error!("texture en échec : {:?} : {e}", serveur.get_path(h.id()));
                }
            }
            etat => {
                attente += 1;
                if s == 3 {
                    info!("texture en attente : {:?} : {etat:?}", serveur.get_path(h.id()));
                }
            }
        }
    }
    info!(
        "t={s} s textures de couleur : matériaux={avec} chargées={chargees} en attente={attente} en échec={echec} images={}",
        images.len()
    );
}

/// `--lampes` : à 5 s, une ligne par point lumineux (position monde, intensité, zone de lumière), triée par hauteur.
fn lister_lampes(
    temps: Res<Time>,
    args: Res<Args>,
    mut fait: Local<bool>,
    points: Query<(&PointLight, &GlobalTransform, Option<&EtatZoneLumiere>)>,
    noms: Query<&Name>,
) {
    if !args.lampes || *fait || temps.elapsed_secs() < 5.0 {
        return;
    }
    *fait = true;
    let mut lignes: Vec<_> = points.iter().collect();
    lignes.sort_by(|a, b| a.1.translation().y.total_cmp(&b.1.translation().y));
    for (p, g, z) in lignes {
        let t = g.translation();
        let zone = z.and_then(|z| z.zone).map_or("aucune".to_owned(), |e| {
            noms.get(e).map_or(format!("{e}"), |n| n.to_string())
        });
        info!(
            "lampe ({:.2}, {:.2}, {:.2}) intensité={:.0} zone={zone}",
            t.x, t.y, t.z, p.intensity
        );
    }
}
