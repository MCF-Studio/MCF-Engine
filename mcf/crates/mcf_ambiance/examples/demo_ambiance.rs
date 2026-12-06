//! Démo d'ambiance (chantier E-9, étape A1, `mcf/docs/ambiance.md`) : scènes de référence en blocs simples, caméra
//! et heure fixes, pour les captures de départ et le coût GPU par passe.
//!
//! ```text
//! cargo run -p mcf_ambiance --example demo_ambiance --release -- --scene s1
//! cargo run -p mcf_ambiance --example demo_ambiance --release -- --scene s2 --tonemap agx
//! cargo run -p mcf_ambiance --example demo_ambiance --release -- --scene s1 --mesure --duree 30
//! ```
//!
//! - `s1` : feu de camp, campagne, nuit claire (lune). Flamme en bloc émissif, lumière du feu qui vacille avec une
//!   ombre, personnages et arbres en blocs.
//! - `s2` : rue de ville, nuit, pluie (`mcf_meteo`). Lampadaires (ombres sur les 4 plus proches seulement),
//!   fenêtres éclairées (choix stable par bâtiment), enseigne, voiture phares allumés, chaussée lisse.
//!
//! Options : `--tonemap tony|agx|aces` (comparaison, brique 1), `--ev <ev100>` (exposition fixe), `--mesure`
//! (parcours caméra lent puis `passes.csv` dans `mcf/bench/results/<date>_ambiance_<scène>_<tonemap>/`), `--duree`,
//! `--largeur`, `--hauteur`, `--lampes point|spot` (lampadaires de S2), `--clustering cpu|gpu` (tri des lumières). Capture : `MCF_CAPTURE=<chemin.png>` (après `MCF_IMAGES` images, 600 par défaut), puis
//! la démo se ferme.
//!
//! Ce qui manque encore (étapes suivantes) : particules, vraies flammes, fumée, braises (A2-A3) ; sol mouillé avec
//! reflets, halos dans la pluie (A4) ; étoiles, exposition automatique (A5). Ne mesurer que sur un vrai GPU.

use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::math::ops;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::{PresentMode, WindowResolution};
use mcf_ambiance::{LumiereVacillante, McfAmbiancePlugin};
use mcf_bench::{BenchCamera, BenchPlugin, BenchSettings, CameraKey, CameraPath};
use mcf_meteo::{
    ChangerMeteo, EclaboussuresPluie, McfMeteoPlugin, McfPrecipitationsPlugin, PresetMeteo, SourceFond,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scene {
    S1,
    S2,
}

#[derive(Resource, Debug, Clone)]
struct Args {
    scene: Scene,
    tonemap: Tonemapping,
    nom_tonemap: String,
    ev100: Option<f32>,
    /// Lampadaires de S2 en lumières ponctuelles au lieu de spots (diagnostic, comparaison de coût).
    lampes_ponctuelles: bool,
    /// Tri des lumières sur le CPU au lieu du GPU (diagnostic des spots, Bevy 0.20).
    clustering_cpu: bool,
    mesure: bool,
    duree: f32,
    largeur: u32,
    hauteur: u32,
}

impl Args {
    fn parse() -> Result<Self, String> {
        let mut a = Self {
            scene: Scene::S1,
            tonemap: Tonemapping::TonyMcMapface,
            nom_tonemap: "tony".to_owned(),
            ev100: None,
            lampes_ponctuelles: false,
            clustering_cpu: false,
            mesure: false,
            duree: 30.0,
            largeur: 1920,
            hauteur: 1080,
        };
        let mut it = std::env::args().skip(1);
        while let Some(option) = it.next() {
            let mut valeur = |nom: &str| it.next().ok_or_else(|| format!("valeur manquante après {nom}"));
            match option.as_str() {
                "--scene" => {
                    a.scene = match valeur("--scene")?.as_str() {
                        "s1" => Scene::S1,
                        "s2" => Scene::S2,
                        v => return Err(format!("scène inconnue : {v} (s1, s2)")),
                    }
                }
                "--tonemap" => {
                    let v = valeur("--tonemap")?;
                    a.tonemap = match v.as_str() {
                        "tony" => Tonemapping::TonyMcMapface,
                        "agx" => Tonemapping::AgX,
                        "aces" => Tonemapping::AcesFitted,
                        _ => return Err(format!("tonemap inconnu : {v} (tony, agx, aces)")),
                    };
                    a.nom_tonemap = v;
                }
                "--ev" => a.ev100 = Some(nombre::<f32>(&valeur("--ev")?)?.clamp(-6.0, 20.0)),
                "--lampes" => {
                    a.lampes_ponctuelles = match valeur("--lampes")?.as_str() {
                        "point" => true,
                        "spot" => false,
                        autre => return Err(format!("--lampes : point ou spot, pas {autre}")),
                    }
                }
                "--clustering" => {
                    a.clustering_cpu = match valeur("--clustering")?.as_str() {
                        "cpu" => true,
                        "gpu" => false,
                        autre => return Err(format!("--clustering : cpu ou gpu, pas {autre}")),
                    }
                }
                "--mesure" => a.mesure = true,
                "--duree" => a.duree = nombre::<f32>(&valeur("--duree")?)?.clamp(10.0, 3600.0),
                "--largeur" => a.largeur = nombre::<u32>(&valeur("--largeur")?)?.clamp(320, 7680),
                "--hauteur" => a.hauteur = nombre::<u32>(&valeur("--hauteur")?)?.clamp(240, 4320),
                autre => return Err(format!("option inconnue : {autre}")),
            }
        }
        Ok(a)
    }

    fn nom_scene(&self) -> &'static str {
        match self.scene {
            Scene::S1 => "s1",
            Scene::S2 => "s2",
        }
    }

    /// Exposition fixe : celle donnée, sinon une valeur de nuit par scène (feu de camp plus sombre que la rue).
    fn ev100(&self) -> f32 {
        self.ev100.unwrap_or(match self.scene {
            Scene::S1 => 4.5,
            // Rue éclairée de nuit : EV 4 (avec 5,5, la chaussée sous un lampadaire de 20 lux restait noire).
            Scene::S2 => 4.0,
        })
    }
}

fn nombre<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("nombre invalide : {s}"))
}

/// Tirage stable dans [0, 1) pour un indice (disposition des arbres, des fenêtres…) : même scène à chaque lancement.
fn tirage(i: u32, sel: u32) -> f32 {
    let mut x = (u64::from(i) << 32 | u64::from(sel)).wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 40) as f32 / (1u64 << 24) as f32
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
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: format!("MCF — ambiance {} ({})", args.nom_scene(), args.nom_tonemap),
            present_mode: if args.mesure {
                PresentMode::AutoNoVsync
            } else {
                PresentMode::AutoVsync
            },
            resolution: WindowResolution::new(args.largeur, args.hauteur).with_scale_factor_override(1.0),
            ..default()
        }),
        ..default()
    }))
    .add_plugins(McfAmbiancePlugin);
    if args.scene == Scene::S2 {
        app.add_plugins((McfMeteoPlugin, McfPrecipitationsPlugin))
            .insert_resource(SourceFond::new(|_, _| 0.0));
    }
    if args.mesure {
        let mut reglages = BenchSettings::new(&format!("ambiance_{}_{}", args.nom_scene(), args.nom_tonemap))
            .note("scene", args.nom_scene())
            .note("tonemap", &args.nom_tonemap)
            .note("ev100", args.ev100())
            .note("resolution", format!("{}x{}", args.largeur, args.hauteur));
        reglages.warmup_secs = 5.0;
        reglages.duration_secs = args.duree;
        app.add_plugins(BenchPlugin(reglages));
    }
    let scene = args.scene;
    let cpu = args.clustering_cpu;
    app.insert_resource(args)
        .add_systems(Startup, camera)
        .add_systems(Update, capture);
    match scene {
        Scene::S1 => app.add_systems(Startup, scene_feu_de_camp),
        Scene::S2 => app.add_systems(Startup, scene_rue_de_nuit),
    };
    if cpu {
        app.add_systems(Startup, clustering_cpu);
    }
    app.run()
}

/// Pose et visée fixes de chaque scène (yeux d'un piéton).
fn pose(scene: Scene) -> (Vec3, Vec3) {
    match scene {
        Scene::S1 => (Vec3::new(4.2, 1.6, 5.0), Vec3::new(0.0, 0.6, 0.0)),
        Scene::S2 => (Vec3::new(2.0, 1.7, 8.0), Vec3::new(-1.0, 2.5, -60.0)),
    }
}

/// Parcours lent de la mesure : autour du feu (S1), le long de la rue (S2).
fn parcours(scene: Scene, duree: f32) -> Option<CameraPath> {
    let cle = |t: f32, position: Vec3, look_at: Vec3| CameraKey {
        time: duree * t,
        position,
        look_at,
    };
    let (depart, vise) = pose(scene);
    let cles = match scene {
        Scene::S1 => vec![
            cle(0.0, depart, vise),
            cle(0.33, Vec3::new(-5.5, 1.7, 3.0), vise),
            cle(0.66, Vec3::new(-2.0, 1.5, -6.0), vise),
            cle(1.0, depart, vise),
        ],
        Scene::S2 => vec![
            cle(0.0, depart, vise),
            cle(0.5, Vec3::new(1.0, 1.7, -30.0), Vec3::new(-1.0, 2.5, -100.0)),
            cle(1.0, Vec3::new(-3.0, 1.7, -70.0), Vec3::new(4.0, 3.0, -140.0)),
        ],
    };
    CameraPath::new(cles)
}

fn camera(mut commandes: Commands, args: Res<Args>) {
    let (position, vise) = pose(args.scene);
    let mut camera = commandes.spawn((
        Camera3d::default(),
        Transform::from_translation(position).looking_at(vise, Vec3::Y),
        Hdr,
        args.tonemap,
        Bloom::NATURAL,
        Exposure { ev100: args.ev100() },
        Msaa::Sample4,
    ));
    match args.scene {
        Scene::S1 => {
            camera.insert(DistanceFog {
                color: Color::srgb(0.010, 0.013, 0.025),
                falloff: FogFalloff::Exponential { density: 0.012 },
                ..default()
            });
        }
        Scene::S2 => {
            camera.insert((
                // Piège Bevy : la couleur du brouillard se mélange APRÈS l'exposition (valeur d'affichage, pas physique).
                // À 0,03, le brouillard était plus clair que la chaussée sous un lampadaire et noyait les flaques.
                DistanceFog {
                    color: Color::srgb(0.005, 0.0055, 0.007),
                    falloff: FogFalloff::Exponential { density: 0.018 },
                    ..default()
                },
                EclaboussuresPluie,
            ));
        }
    }
    if args.mesure {
        match parcours(args.scene, args.duree) {
            Some(chemin) => {
                camera.insert(BenchCamera(chemin));
            }
            None => error!("parcours caméra invalide"),
        }
    }
}

/// S1 : feu de camp, campagne, nuit claire.
fn scene_feu_de_camp(
    mut commandes: Commands,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
) {
    commandes.insert_resource(ClearColor(Color::srgb(0.004, 0.006, 0.016)));
    // Ciel de nuit seulement : la valeur par défaut de Bevy (80 cd/m², plein jour) éclairait toute la scène.
    commandes.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.55, 0.65, 1.0),
        brightness: 0.4,
        ..default()
    });
    // Pleine lune « de jeu » : 3 lux (la vraie fait ≈ 0,25 lux, illisible à l'écran), froide, ombres longues.
    commandes.spawn((
        Name::new("Lune"),
        DirectionalLight {
            illuminance: 3.0,
            color: Color::srgb(0.72, 0.80, 1.0),
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-0.5, 0.8, -0.4).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commandes.spawn((
        Name::new("Prairie"),
        Mesh3d(maillages.add(Plane3d::default().mesh().size(240.0, 240.0))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::srgb(0.09, 0.12, 0.06),
            perceptual_roughness: 0.95,
            ..default()
        })),
    ));
    // Foyer : cercle de pierres, bûches croisées.
    let pierre = maillages.add(Sphere::new(0.13));
    let mat_pierre = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.31, 0.29),
        perceptual_roughness: 0.9,
        ..default()
    });
    for i in 0..11 {
        let angle = i as f32 / 11.0 * core::f32::consts::TAU;
        commandes.spawn((
            Mesh3d(pierre.clone()),
            MeshMaterial3d(mat_pierre.clone()),
            Transform::from_xyz(0.62 * ops::cos(angle), 0.06, 0.62 * ops::sin(angle)).with_scale(Vec3::new(
                1.0 + 0.4 * tirage(i, 1),
                0.6,
                1.0 + 0.3 * tirage(i, 2),
            )),
        ));
    }
    let buche = maillages.add(Cylinder::new(0.06, 0.95));
    let mat_buche = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.18, 0.11, 0.06),
        perceptual_roughness: 0.85,
        ..default()
    });
    for i in 0..4 {
        let lacet = i as f32 * core::f32::consts::FRAC_PI_4;
        commandes.spawn((
            Mesh3d(buche.clone()),
            MeshMaterial3d(mat_buche.clone()),
            Transform::from_xyz(0.0, 0.12, 0.0)
                .with_rotation(Quat::from_rotation_y(lacet) * Quat::from_rotation_z(1.25)),
        ));
    }
    // Flamme provisoire : bloc émissif (les vraies flammes viennent à l'étape A3). Aucune ombre portée par elle.
    commandes.spawn((
        Name::new("Flamme (bloc)"),
        Mesh3d(maillages.add(Cone {
            radius: 0.24,
            height: 0.7,
        })),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(1.0, 0.45, 0.12) * 2500.0,
            ..default()
        })),
        Transform::from_xyz(0.0, 0.45, 0.0),
        bevy::light::NotShadowCaster,
    ));
    commandes.spawn((
        Name::new("Lumière du feu"),
        PointLight {
            intensity: 8_000.0,
            range: 35.0,
            radius: 0.25,
            shadow_maps_enabled: true,
            ..default()
        },
        LumiereVacillante {
            graine: 1,
            ..default()
        },
        Transform::from_xyz(0.0, 0.55, 0.0),
    ));
    // Personnages en blocs autour du feu (deux debout, un assis sur une bûche).
    let corps = maillages.add(Capsule3d::new(0.24, 1.2));
    let tenues = [
        Color::srgb(0.20, 0.22, 0.30),
        Color::srgb(0.35, 0.18, 0.12),
        Color::srgb(0.25, 0.28, 0.18),
    ];
    for (i, (angle, hauteur, echelle)) in [(0.6_f32, 0.84, 1.0), (2.4, 0.84, 1.0), (4.1, 0.55, 0.75)]
        .into_iter()
        .enumerate()
    {
        commandes.spawn((
            Name::new(format!("Personnage {i}")),
            Mesh3d(corps.clone()),
            MeshMaterial3d(materiaux.add(StandardMaterial {
                base_color: tenues[i],
                perceptual_roughness: 0.8,
                ..default()
            })),
            Transform::from_xyz(2.1 * ops::cos(angle), hauteur, 2.1 * ops::sin(angle))
                .with_scale(Vec3::new(1.0, echelle, 1.0)),
        ));
    }
    // Arbres en blocs (tronc + houppier), disposition stable.
    let tronc = maillages.add(Cylinder::new(0.16, 3.0));
    let houppier = maillages.add(Cone {
        radius: 1.4,
        height: 3.8,
    });
    let mat_tronc = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.16, 0.11, 0.07),
        perceptual_roughness: 0.9,
        ..default()
    });
    let mat_feuilles = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.06, 0.12, 0.05),
        perceptual_roughness: 0.85,
        ..default()
    });
    for i in 0..18 {
        let angle = tirage(i, 3) * core::f32::consts::TAU;
        let distance = 7.0 + 12.0 * tirage(i, 4);
        let (x, z) = (distance * ops::cos(angle), distance * ops::sin(angle));
        let taille = 0.8 + 0.5 * tirage(i, 5);
        commandes
            .spawn((
                Name::new(format!("Arbre {i}")),
                Transform::from_xyz(x, 0.0, z).with_scale(Vec3::splat(taille)),
                Visibility::default(),
            ))
            .with_children(|arbre| {
                arbre.spawn((
                    Mesh3d(tronc.clone()),
                    MeshMaterial3d(mat_tronc.clone()),
                    Transform::from_xyz(0.0, 1.5, 0.0),
                ));
                arbre.spawn((
                    Mesh3d(houppier.clone()),
                    MeshMaterial3d(mat_feuilles.clone()),
                    Transform::from_xyz(0.0, 4.3, 0.0),
                ));
            });
    }
}

/// S2 : rue de ville, nuit, pluie.
fn scene_rue_de_nuit(
    mut commandes: Commands,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    mut meteo: MessageWriter<ChangerMeteo>,
    args: Res<Args>,
) {
    commandes.insert_resource(ClearColor(Color::srgb(0.012, 0.013, 0.020)));
    // Halo de la ville sous les nuages (pas la valeur de jour de Bevy) : faible, un peu orangé.
    commandes.insert_resource(GlobalAmbientLight {
        color: Color::srgb(1.0, 0.85, 0.7),
        brightness: 1.0,
        ..default()
    });
    meteo.write(ChangerMeteo {
        cible: PresetMeteo::Pluie.etat(),
        duree_s: 0.0,
    });
    // Ciel couvert de nuit : presque rien, le reste vient de la ville.
    commandes.spawn((
        DirectionalLight {
            illuminance: 0.05,
            color: Color::srgb(0.7, 0.75, 0.9),
            ..default()
        },
        Transform::from_xyz(0.3, 1.0, 0.2).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    const LONGUEUR: f32 = 220.0;
    const DEMI_CHAUSSEE: f32 = 6.0;
    const TROTTOIR: f32 = 3.0;
    // Chaussée lisse (mouillée à l'œil, sans vrais reflets : étape A4) et trottoirs.
    commandes.spawn((
        Name::new("Chaussée"),
        Mesh3d(maillages.add(Plane3d::default().mesh().size(2.0 * DEMI_CHAUSSEE, LONGUEUR))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            // Asphalte mouillé : ≈ 5 % de réflexion diffuse (sRGB 0,22). L'ancien 0,045 sRGB (0,35 % en linéaire)
            // rendait la chaussée noire sous les lampadaires.
            base_color: Color::srgb(0.22, 0.22, 0.23),
            perceptual_roughness: 0.18,
            ..default()
        })),
        Transform::from_xyz(0.0, 0.0, -LONGUEUR * 0.5 + 20.0),
    ));
    let trottoir = maillages.add(Cuboid::new(TROTTOIR, 0.15, LONGUEUR));
    let mat_trottoir = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.20, 0.20, 0.21),
        perceptual_roughness: 0.35,
        ..default()
    });
    for cote in [-1.0_f32, 1.0] {
        commandes.spawn((
            Mesh3d(trottoir.clone()),
            MeshMaterial3d(mat_trottoir.clone()),
            Transform::from_xyz(
                cote * (DEMI_CHAUSSEE + TROTTOIR * 0.5),
                0.075,
                -LONGUEUR * 0.5 + 20.0,
            ),
        ));
    }
    // Bâtiments et fenêtres : 3 matériaux de fenêtre partagés (chaude, froide, éteinte).
    let fenetre = maillages.add(Rectangle::new(1.3, 1.7));
    let fen_chaude = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(1.0, 0.72, 0.42) * 60.0,
        ..default()
    });
    let fen_froide = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(0.75, 0.85, 1.0) * 45.0,
        ..default()
    });
    let fen_eteinte = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.025, 0.03),
        perceptual_roughness: 0.05,
        ..default()
    });
    let facade_x = DEMI_CHAUSSEE + TROTTOIR;
    let mut fenetres = 0u32;
    for (n, cote) in [-1.0_f32, 1.0].into_iter().enumerate() {
        let mut z = 15.0;
        let mut i = n as u32 * 100;
        while z > -LONGUEUR + 20.0 {
            let largeur = 12.0 + 8.0 * tirage(i, 10);
            let hauteur = 10.0 + 22.0 * tirage(i, 11);
            let gris = 0.18 + 0.15 * tirage(i, 12);
            let centre_z = z - largeur * 0.5;
            commandes.spawn((
                Name::new(format!("Bâtiment {i}")),
                Mesh3d(maillages.add(Cuboid::new(12.0, hauteur, largeur - 0.4))),
                MeshMaterial3d(materiaux.add(StandardMaterial {
                    base_color: Color::srgb(gris, gris * 0.97, gris * 0.93),
                    perceptual_roughness: 0.8,
                    ..default()
                })),
                Transform::from_xyz(cote * (facade_x + 6.0), hauteur * 0.5, centre_z),
            ));
            // Fenêtres sur la façade côté rue ; une sur deux à peu près est allumée, choix stable par bâtiment.
            let etages = ((hauteur - 3.0) / 3.2) as u32;
            let colonnes = ((largeur - 2.0) / 2.6) as u32;
            let part_allumee = 0.25 + 0.45 * tirage(i, 13);
            for e in 0..etages {
                for c in 0..colonnes {
                    let k = e * 64 + c;
                    let t = tirage(i * 4096 + k, 14);
                    let mat = if t < part_allumee * 0.75 {
                        fen_chaude.clone()
                    } else if t < part_allumee {
                        fen_froide.clone()
                    } else {
                        fen_eteinte.clone()
                    };
                    let fz = z - 1.0 - 1.3 - c as f32 * 2.6;
                    let fy = 3.6 + e as f32 * 3.2;
                    commandes.spawn((
                        Mesh3d(fenetre.clone()),
                        MeshMaterial3d(mat),
                        Transform::from_xyz(cote * (facade_x - 0.02), fy, fz)
                            .with_rotation(Quat::from_rotation_y(-cote * core::f32::consts::FRAC_PI_2)),
                        bevy::light::NotShadowCaster,
                    ));
                    fenetres += 1;
                }
            }
            z -= largeur;
            i += 1;
        }
    }
    // Lampadaires : tous les 25 m, en quinconce. Ombres sur les 4 plus proches de la caméra seulement (budget).
    let mat_poteau = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.12, 0.12, 0.13),
        metallic: 0.6,
        perceptual_roughness: 0.4,
        ..default()
    });
    let mat_lanterne = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(1.0, 0.86, 0.66) * 4000.0,
        ..default()
    });
    let poteau = maillages.add(Cylinder::new(0.08, 7.0));
    let lanterne = maillages.add(Cuboid::new(0.6, 0.12, 0.3));
    let camera_z = pose(Scene::S2).0.z;
    let mut lampadaires: Vec<(f32, f32)> = Vec::new();
    for k in 0..9 {
        for (j, cote) in [-1.0_f32, 1.0].into_iter().enumerate() {
            let z = 10.0 - k as f32 * 25.0 - j as f32 * 12.5;
            lampadaires.push((cote * (DEMI_CHAUSSEE + 0.6), z));
        }
    }
    let mut par_distance: Vec<usize> = (0..lampadaires.len()).collect();
    par_distance.sort_by(|a, b| {
        (lampadaires[*a].1 - camera_z)
            .abs()
            .total_cmp(&(lampadaires[*b].1 - camera_z).abs())
    });
    for (rang, &idx) in par_distance.iter().enumerate() {
        let (x, z) = lampadaires[idx];
        let vers_route = -x.signum();
        commandes.spawn((
            Mesh3d(poteau.clone()),
            MeshMaterial3d(mat_poteau.clone()),
            Transform::from_xyz(x, 3.5, z),
        ));
        commandes.spawn((
            Mesh3d(lanterne.clone()),
            MeshMaterial3d(mat_lanterne.clone()),
            Transform::from_xyz(x + vers_route * 0.9, 6.95, z),
            bevy::light::NotShadowCaster,
        ));
        let position = Vec3::new(x + vers_route * 0.9, 6.85, z);
        if args.lampes_ponctuelles {
            commandes.spawn((
                Name::new(format!("Lampadaire {idx}")),
                PointLight {
                    intensity: 12_000.0,
                    range: 32.0,
                    radius: 0.2,
                    color: Color::srgb(1.0, 0.85, 0.66),
                    shadow_maps_enabled: rang < 4,
                    ..default()
                },
                Transform::from_translation(position),
            ));
            continue;
        }
        commandes.spawn((
            Name::new(format!("Lampadaire {idx}")),
            SpotLight {
                intensity: lumens_spot(12_000.0, 1.0),
                range: 32.0,
                radius: 0.2,
                color: Color::srgb(1.0, 0.85, 0.66),
                outer_angle: 1.0,
                inner_angle: 0.35,
                shadow_maps_enabled: rang < 4,
                ..default()
            },
            Transform::from_translation(position)
                .looking_at(Vec3::new(x + vers_route * 3.0, 0.0, z), Vec3::X),
        ));
    }
    // Enseigne au néon sur une façade, avec sa lumière colorée.
    commandes.spawn((
        Name::new("Enseigne"),
        Mesh3d(maillages.add(Cuboid::new(0.15, 0.8, 4.0))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(1.0, 0.15, 0.6) * 900.0,
            ..default()
        })),
        Transform::from_xyz(-(facade_x - 0.1), 4.2, -18.0),
        bevy::light::NotShadowCaster,
    ));
    commandes.spawn((
        PointLight {
            intensity: 1_500.0,
            range: 14.0,
            color: Color::srgb(1.0, 0.25, 0.65),
            ..default()
        },
        Transform::from_xyz(-(facade_x - 0.8), 4.2, -18.0),
    ));
    // Voiture garée, phares allumés vers la caméra.
    let voiture = Vec3::new(3.6, 0.0, -24.0);
    commandes.spawn((
        Name::new("Voiture (bloc)"),
        Mesh3d(maillages.add(Cuboid::new(1.8, 1.4, 4.5))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::srgb(0.30, 0.04, 0.05),
            metallic: 0.8,
            perceptual_roughness: 0.25,
            ..default()
        })),
        Transform::from_translation(voiture + Vec3::Y * 0.75),
    ));
    let phare = maillages.add(Cuboid::new(0.35, 0.15, 0.05));
    let mat_phare = materiaux.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(1.0, 0.97, 0.92) * 6000.0,
        ..default()
    });
    for cote in [-1.0_f32, 1.0] {
        let p = voiture + Vec3::new(cote * 0.6, 0.75, 2.27);
        commandes.spawn((
            Mesh3d(phare.clone()),
            MeshMaterial3d(mat_phare.clone()),
            Transform::from_translation(p),
            bevy::light::NotShadowCaster,
        ));
        commandes.spawn((
            SpotLight {
                intensity: lumens_spot(1_500.0, 0.45),
                range: 45.0,
                color: Color::srgb(1.0, 0.97, 0.92),
                outer_angle: 0.45,
                inner_angle: 0.2,
                ..default()
            },
            Transform::from_translation(p + Vec3::Z * 0.05)
                .looking_at(p + Vec3::new(0.0, -0.6, 20.0), Vec3::Y),
        ));
    }
    info!(
        "S2 : {} lampadaires (4 avec ombre), {fenetres} fenêtres",
        lampadaires.len()
    );
}

/// Capture : `MCF_CAPTURE=<chemin.png>` après `MCF_IMAGES` images (600 par défaut), puis fermeture.
fn capture(mut commandes: Commands, mut images: Local<u32>, mut sortie: MessageWriter<AppExit>) {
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

/// Coupe le tri des lumières sur le GPU (`GlobalClusterSettings::gpu_clustering = None`, prévu par Bevy).
fn clustering_cpu(reglages: Option<ResMut<bevy::light::cluster::GlobalClusterSettings>>) {
    match reglages {
        Some(mut r) => {
            r.gpu_clustering = None;
            info!("tri des lumières : CPU (--clustering cpu)");
        }
        None => warn!("GlobalClusterSettings absent : --clustering cpu sans effet"),
    }
}

/// Intensité Bevy d'un spot qui envoie `flux` lumens DANS son cône de demi-angle `angle_ext` (rad).
///
/// Piège Bevy (`SpotLight::intensity`) : la valeur est le flux d'une source qui éclairerait dans toutes les
/// directions ; le cône n'en reçoit que la part 2π(1 − cos θ) / 4π. Sans cette conversion, un lampadaire de
/// 12 000 lm rend 4 à 7 fois moins de lumière au sol (constat A1, rue S2 noire sous les lampadaires).
fn lumens_spot(flux: f32, angle_ext: f32) -> f32 {
    let part_du_cone = (1.0 - ops::cos(angle_ext.clamp(0.01, std::f32::consts::FRAC_PI_2))) * 0.5;
    flux / part_du_cone
}
