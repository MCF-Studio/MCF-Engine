//! Démo des effets des véhicules (fumée de burn, capot chaud, poussière, gerbes) et mesure de leur coût.
//!
//! `cargo run -p mcf_vehicule --example demo_effets --release -- --scenario burn`
//!
//! Terrain plat : asphalte à l'ouest (x < 0), terre à l'est (x ≥ 0). Conduite automatique, caméra fixée au véhicule.
//! Scénarios (`--scenario`) :
//! - `burn` : burn sur l'asphalte, pied au plancher en 1re, aides coupées ; la caisse est tenue sur place (comme
//!   sur un banc : la démo annule son déplacement après chaque pas), les roues motrices patinent ;
//! - `capot` : moteur à 125 °C au ralenti, vue sur le capot devant un mur à damier (`--sans-chaleur` : sans l'air
//!   chaud, pour comparer) ;
//! - `terre30`, `terre70` : ligne droite sur la terre à 30 ou 70 km/h ;
//! - `asphalte70` : ligne droite sur l'asphalte à 70 km/h (aucune poussière attendue) ;
//! - `vitrine` : voiture à l'arrêt, vue de trois quarts sur le flanc et le bas de caisse (états de surface) ;
//! - `mesure` : `--particules N` particules entretenues en permanence (coût CPU affiché toutes les 2 s ; avec
//!   `--mesure`, coût GPU par passe écrit par `mcf_bench` dans `MCF_BENCH_OUT`).
//!
//! `--salete x`, `--usure x` (0 à 1) : état de surface du véhicule (E-15, `mcf/docs/etats-surface.md`).
//! `--capture fichier.png --a 6` : capture à 6 s puis quitte. `--duree s` : durée de la mesure GPU.
//! `MCF_HORS_ECRAN=1` : fenêtre hors de l'écran, sans prendre le focus.
//! Modèle : `MCF_MODELE` (sinon l'Aurex S9-R de Remember This Life si présente, sinon une voiture en blocs).

use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::asset::io::{AssetSourceBuilder, file::FileAssetReader};
use bevy::camera::Exposure;
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::light_consts::lux;
use bevy::light::{Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfigBuilder};
use bevy::pbr::{AtmosphereSettings, ScreenSpaceTransmission};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::WindowResolution;
use mcf_ambiance::particules::chaleur::ReglagesChaleur;
use mcf_ambiance::particules::{MesuresParticules, Prereglage, ReserveParticules, VentParticules};
use mcf_bench::{BenchPlugin, BenchSettings};
use mcf_vehicule::fiche::BERLINE;
use mcf_vehicule::{
    Commandes, EffetsVehicule, Fiche, McfVehiculeEffetsPlugin, McfVehiculePlugin, McfVehiculeRenduPlugin,
    ModeBoite, Preferences, RoueVisuelle, SimulationVehicules, SolEffets, SolPlan, SolVehicules,
    EtatSurface, SurfaceEffets, VehiculeAuto, VehiculeSimule,
};

/// Modèle par défaut (hors du dépôt moteur : chargé par son chemin, jamais copié).
const MODELE_DEFAUT: &str = "G:/MCF-Remember-this-life/assets/vehicules/aurex_s9r/aurex_s9r.glb";
/// Couleur de la poussière de terre (albédo linéaire), la même que l'éditeur.
const TERRE: [f32; 3] = [0.30, 0.23, 0.16];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scenario {
    Burn,
    Capot,
    Terre30,
    Terre70,
    Asphalte70,
    Vitrine,
    Mesure,
}

#[derive(Resource, Clone, Debug)]
struct Args {
    scenario: Scenario,
    sans_chaleur: bool,
    capture: Option<String>,
    a: f32,
    particules: usize,
    mesure: bool,
    duree: f32,
    surface: EtatSurface,
}

impl Args {
    fn lire() -> Result<Self, String> {
        let mut a = Self {
            scenario: Scenario::Burn,
            sans_chaleur: false,
            capture: None,
            a: 6.0,
            particules: 1000,
            mesure: false,
            duree: 15.0,
            surface: EtatSurface::default(),
        };
        let mut it = std::env::args().skip(1);
        while let Some(x) = it.next() {
            let mut valeur = || it.next().ok_or(format!("valeur manquante après {x}"));
            match x.as_str() {
                "--scenario" => {
                    a.scenario = match valeur()?.as_str() {
                        "burn" => Scenario::Burn,
                        "capot" => Scenario::Capot,
                        "terre30" => Scenario::Terre30,
                        "terre70" => Scenario::Terre70,
                        "asphalte70" => Scenario::Asphalte70,
                        "vitrine" => Scenario::Vitrine,
                        "mesure" => Scenario::Mesure,
                        s => return Err(format!("scénario inconnu : {s}")),
                    }
                }
                "--sans-chaleur" => a.sans_chaleur = true,
                "--capture" => a.capture = Some(valeur()?),
                "--a" => a.a = valeur()?.parse().map_err(|e| format!("--a : {e}"))?,
                "--particules" => {
                    a.particules = valeur()?.parse().map_err(|e| format!("--particules : {e}"))?;
                }
                "--mesure" => a.mesure = true,
                "--duree" => a.duree = valeur()?.parse().map_err(|e| format!("--duree : {e}"))?,
                "--salete" => {
                    a.surface.salete = valeur()?.parse().map_err(|e| format!("--salete : {e}"))?;
                }
                "--usure" => a.surface.usure = valeur()?.parse().map_err(|e| format!("--usure : {e}"))?,
                autre => return Err(format!("argument inconnu : {autre}")),
            }
        }
        a.surface = a.surface.bornee();
        Ok(a)
    }

    fn nom(&self) -> &'static str {
        match self.scenario {
            Scenario::Burn => "burn",
            Scenario::Capot => "capot",
            Scenario::Terre30 => "terre30",
            Scenario::Terre70 => "terre70",
            Scenario::Asphalte70 => "asphalte70",
            Scenario::Vitrine => "vitrine",
            Scenario::Mesure => "mesure",
        }
    }

    /// Départ (x, z) et vitesse visée (m/s) : le véhicule regarde vers −Z.
    fn depart(&self) -> (Vec3, f32) {
        match self.scenario {
            Scenario::Burn | Scenario::Capot | Scenario::Vitrine => (Vec3::new(-12.0, 0.0, 0.0), 0.0),
            Scenario::Terre30 => (Vec3::new(12.0, 0.0, 150.0), 30.0 / 3.6),
            Scenario::Terre70 => (Vec3::new(12.0, 0.0, 150.0), 70.0 / 3.6),
            Scenario::Asphalte70 => (Vec3::new(-12.0, 0.0, 150.0), 70.0 / 3.6),
            Scenario::Mesure => (Vec3::new(-12.0, 0.0, 0.0), 0.0),
        }
    }
}

#[derive(Resource)]
struct Modele(Option<String>);

#[derive(Resource)]
struct FicheDemo(Arc<Fiche>);

#[derive(Component)]
struct Pilote;

#[derive(Component)]
struct Texte;

fn main() {
    let args = match Args::lire() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let chemin =
        std::path::PathBuf::from(std::env::var("MCF_MODELE").unwrap_or_else(|_| MODELE_DEFAUT.to_owned()));
    let force = std::env::var_os("MCF_FICHE").map(std::path::PathBuf::from);
    let fiche = match mcf_vehicule::fiche::fiche_du_modele(&chemin, force.as_deref()) {
        Ok(Some((_, f))) => f,
        Ok(None) => Fiche::lire(BERLINE.as_bytes()).expect("la berline de référence est valide"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let hors_ecran = std::env::var_os("MCF_HORS_ECRAN").is_some();
    let mut app = App::new();
    let modele = match (chemin.is_file(), chemin.parent(), chemin.file_name()) {
        (true, Some(dossier), Some(fichier)) => {
            let dossier = dossier.to_path_buf();
            app.register_asset_source(
                "modele",
                AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(dossier.clone()))),
            );
            Some(fichier.to_string_lossy().into_owned())
        }
        _ => None,
    };
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: format!("MCF Engine — effets des véhicules ({})", args.nom()),
                resolution: WindowResolution::new(1600, 900).with_scale_factor_override(1.0),
                // `MCF_HORS_ECRAN=1` : fenêtre hors de l'écran et sans le focus (essais sans gêner l'utilisateur).
                position: if hors_ecran {
                    WindowPosition::At(IVec2::new(-4000, 0))
                } else {
                    WindowPosition::Automatic
                },
                focused: !hors_ecran,
                present_mode: if args.mesure {
                    bevy::window::PresentMode::AutoNoVsync
                } else {
                    bevy::window::PresentMode::AutoVsync
                },
                ..default()
            }),
            ..default()
        }),
        McfVehiculePlugin,
        McfVehiculeRenduPlugin,
        McfVehiculeEffetsPlugin,
    ));
    if args.mesure {
        let mut reglages = BenchSettings::new(&format!("effets_{}_{}", args.nom(), args.particules))
            .note("scenario", args.nom())
            .note("particules", args.particules)
            .note("chaleur", !args.sans_chaleur);
        reglages.duration_secs = args.duree;
        app.add_plugins(BenchPlugin(reglages));
    }
    app.insert_resource(Modele(modele))
        .insert_resource(FicheDemo(Arc::new(fiche)))
        .insert_resource(Time::<Fixed>::from_hz(120.0))
        .insert_resource(SolVehicules(Box::new(SolPlan::default())))
        .insert_resource(SolEffets(Box::new(|x, _| {
            if x >= 0.0 {
                SurfaceEffets::Poussiere {
                    couleur: TERRE,
                    quantite: 1.0,
                }
            } else {
                SurfaceEffets::Dure
            }
        })))
        .insert_resource(VentParticules(Vec3::new(1.5, 0.0, 0.8)))
        .insert_resource(ReglagesChaleur {
            active: !args.sans_chaleur,
        })
        .insert_resource(args)
        .add_systems(Startup, scene)
        .add_systems(Update, (conduire, camera, entretenir, texte, capture))
        .add_systems(FixedUpdate, tenir_sur_place.after(SimulationVehicules))
        .run();
}

#[allow(clippy::too_many_arguments)]
fn scene(
    mut commandes: Commands,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut milieux: ResMut<Assets<ScatteringMedium>>,
    modele: Res<Modele>,
    fiche: Res<FicheDemo>,
    args: Res<Args>,
    assets: Res<AssetServer>,
) {
    commandes.spawn(Atmosphere::earth(milieux.add(ScatteringMedium::earth(256, 256))));
    commandes.spawn((
        DirectionalLight {
            illuminance: lux::RAW_SUNLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            maximum_distance: 120.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(0.5, 0.75, 0.35).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commandes.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 3.0, 8.0).looking_at(Vec3::ZERO, Vec3::Y),
        AtmosphereSettings::default(),
        Exposure::SUNLIGHT,
        Tonemapping::AcesFitted,
        AtmosphereEnvironmentMapLight::default(),
        // Profondeur disponible : particules douces.
        DepthPrepass,
        // Texture de transmission d'écran : l'air chaud la relit.
        ScreenSpaceTransmission::default(),
    ));
    // Sol : asphalte (x < 0) et terre (x ≥ 0), 400 m de long.
    let plan = maillages.add(Plane3d::default().mesh().size(200.0, 400.0));
    for (x, couleur, rugosite) in [
        (-100.0, Color::srgb(0.16, 0.16, 0.17), 0.8),
        (100.0, Color::srgb(0.42, 0.33, 0.24), 0.95),
    ] {
        commandes.spawn((
            Mesh3d(plan.clone()),
            MeshMaterial3d(materiaux.add(StandardMaterial {
                base_color: couleur,
                perceptual_roughness: rugosite,
                ..default()
            })),
            Transform::from_xyz(x, 0.0, 0.0),
        ));
    }
    // Mur à damier derrière le véhicule du scénario « capot » : on voit l'air trembler devant.
    let damier = images.add(damier());
    commandes.spawn((
        Mesh3d(maillages.add(Cuboid::new(16.0, 6.0, 0.2))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color_texture: Some(damier),
            perceptual_roughness: 0.9,
            ..default()
        })),
        Transform::from_xyz(-12.0, 3.0, 9.0),
    ));
    // Plots le long des lignes droites (repères de vitesse).
    let plot = maillages.add(Cylinder::new(0.12, 0.9));
    let orange = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.35, 0.05),
        ..default()
    });
    for i in 0..40 {
        for x in [-17.0, -7.0, 7.0, 17.0] {
            commandes.spawn((
                Mesh3d(plot.clone()),
                MeshMaterial3d(orange.clone()),
                Transform::from_xyz(x, 0.45, 160.0 - 10.0 * i as f32),
            ));
        }
    }
    // Véhicule.
    let (depart, vitesse) = args.depart();
    let mut v = VehiculeSimule::nouveau(Arc::clone(&fiche.0), depart, Quat::IDENTITY);
    if vitesse > 0.0 {
        // Lancé à la vitesse visée : la traînée de poussière s'installe sans longue accélération.
        v.0.vitesse = Vec3::NEG_Z * vitesse;
        for r in &mut v.0.roues {
            r.omega = vitesse / fiche.0.essieux[r.essieu].rayon_roue_m;
        }
    }
    let preferences = Preferences {
        boite: if args.scenario == Scenario::Burn {
            ModeBoite::Manuelle
        } else {
            ModeBoite::Auto
        },
        aides: mcf_vehicule::Aides {
            abs: args.scenario != Scenario::Burn,
            antipatinage: args.scenario != Scenario::Burn,
            ..default()
        },
        ..default()
    };
    let mut e = commandes.spawn((v, Pilote, preferences, args.surface, Visibility::default()));
    if args.scenario == Scenario::Capot {
        e.insert(EffetsVehicule::a_temperature(125.0));
    }
    if let Some(fichier) = &modele.0 {
        e.insert((
            VehiculeAuto,
            WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(format!("modele://{fichier}")))),
        ));
    } else {
        voiture_en_blocs(&mut e, &mut maillages, &mut materiaux, &fiche.0);
    }
    commandes.spawn((
        Texte,
        Text::new(""),
        TextFont {
            font_size: bevy::text::FontSize::Px(18.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: px(16.0),
            top: px(14.0),
            ..default()
        },
        TextShadow::default(),
    ));
}

/// Voiture en blocs (sans modèle) : caisse et roues.
fn voiture_en_blocs(
    e: &mut EntityCommands,
    maillages: &mut Assets<Mesh>,
    materiaux: &mut Assets<StandardMaterial>,
    fiche: &Arc<Fiche>,
) {
    let [largeur, hauteur, longueur] = fiche.dimensions_m;
    let peinture = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.55, 0.05, 0.06),
        perceptual_roughness: 0.3,
        ..default()
    });
    let pneu = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.03, 0.03, 0.03),
        perceptual_roughness: 0.9,
        ..default()
    });
    let caisse = maillages.add(Cuboid::new(largeur * 0.8, hauteur * 0.36, longueur));
    let habitacle = maillages.add(Cuboid::new(largeur * 0.72, hauteur * 0.36, longueur * 0.5));
    let roues = mcf_vehicule::Vehicule::nouveau(Arc::clone(fiche), Vec3::ZERO, Quat::IDENTITY).roues;
    let pneus: Vec<_> = roues
        .iter()
        .map(|r| maillages.add(Cylinder::new(fiche.essieux[r.essieu].rayon_roue_m, 0.22)))
        .collect();
    e.with_children(|v| {
        v.spawn((
            Mesh3d(caisse),
            MeshMaterial3d(peinture.clone()),
            Transform::from_xyz(0.0, hauteur * 0.48, 0.0),
        ));
        v.spawn((
            Mesh3d(habitacle),
            MeshMaterial3d(peinture.clone()),
            Transform::from_xyz(0.0, hauteur * 0.82, 0.25),
        ));
        for (i, (r, m)) in roues.iter().zip(pneus).enumerate() {
            v.spawn((
                RoueVisuelle(i),
                Transform::from_translation(r.attache),
                Visibility::default(),
            ))
            .with_child((
                Mesh3d(m),
                MeshMaterial3d(pneu.clone()),
                Transform::from_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
            ));
        }
    });
}

/// Conduite automatique du scénario.
fn conduire(args: Res<Args>, mut voitures: Query<(&VehiculeSimule, &mut Commandes), With<Pilote>>) {
    let (_, cible) = args.depart();
    for (v, mut c) in &mut voitures {
        match args.scenario {
            Scenario::Burn => {
                c.accelerateur = 1.0;
                c.frein_a_main = 0.0;
                c.frein = 0.0;
                c.rapport = Some(1);
            }
            Scenario::Capot | Scenario::Vitrine | Scenario::Mesure => {
                // Frein à main, pas la pédale : en boîte auto, rester sur le frein à l'arrêt passe la marche arrière.
                c.accelerateur = 0.0;
                c.frein = 0.0;
                c.frein_a_main = 1.0;
            }
            _ => {
                // Régulateur de vitesse proportionnel.
                let ecart = cible - v.0.vitesse_avant();
                c.accelerateur = (0.25 + 0.4 * ecart).clamp(0.0, 1.0);
                c.frein = (-0.3 * ecart).clamp(0.0, 1.0);
                c.direction = 0.0;
            }
        }
    }
}

/// Burn : la caisse reste sur place (déplacement horizontal annulé après chaque pas), les roues tournent.
fn tenir_sur_place(args: Res<Args>, mut voitures: Query<&mut VehiculeSimule, With<Pilote>>) {
    if args.scenario != Scenario::Burn {
        return;
    }
    let (depart, _) = args.depart();
    for mut v in &mut voitures {
        let o = v.0.origine();
        let ecart = Vec3::new(depart.x - o.x, 0.0, depart.z - o.z);
        v.0.centre += ecart;
        v.0.vitesse.x = 0.0;
        v.0.vitesse.z = 0.0;
        v.0.vitesse_angulaire.y = 0.0;
    }
}

/// Caméra fixée au véhicule, cadrage selon le scénario.
fn camera(
    args: Res<Args>,
    voitures: Query<&VehiculeSimule, With<Pilote>>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
) {
    let (Ok(v), Ok(mut t)) = (voitures.single(), cameras.single_mut()) else {
        return;
    };
    let o = v.0.origine();
    let [_, h, l] = v.0.fiche.dimensions_m;
    let (oeil, vise) = match args.scenario {
        // Trois quarts avant, au vent (le vent souffle vers +X +Z) : la fumée part derrière la voiture.
        Scenario::Burn | Scenario::Mesure => (Vec3::new(-7.0, 2.0, -5.5), Vec3::new(0.0, 0.9, 0.8)),
        // Devant, de trois quarts, au ras du capot : l'air chaud se voit contre le mur à damier.
        Scenario::Capot => (
            Vec3::new(-1.6, h * 0.95, -0.5 * l - 2.6),
            Vec3::new(0.0, h * 0.75, -0.5 * l + 0.2 * l + 0.6),
        ),
        // Flanc gauche de trois quarts arrière, œil bas : bas de caisse, passages de roue, toit.
        Scenario::Vitrine => (Vec3::new(-4.6, 1.3, 3.2), Vec3::new(0.0, 0.6, 0.0)),
        // Poursuite de côté et en arrière : la traînée se voit sur sa longueur.
        _ => (Vec3::new(-6.0, 2.6, 9.0), Vec3::new(0.0, 0.8, 0.0)),
    };
    *t = Transform::from_translation(o + oeil).looking_at(o + vise, Vec3::Y);
}

/// Scénario « mesure » : entretient `--particules` particules (une source fixe, fumée longue).
fn entretenir(
    args: Res<Args>,
    mut reserve: ResMut<ReserveParticules>,
    mut id: Local<Option<mcf_ambiance::particules::IdPrereglage>>,
) {
    if args.scenario != Scenario::Mesure {
        return;
    }
    let id = *id.get_or_insert_with(|| {
        reserve
            .enregistrer(Prereglage {
                vie_s: [4.0, 6.0],
                taille_m: [0.5, 3.0],
                opacite: [0.4, 0.0],
                dispersion_m_s: 2.0,
                ..default()
            })
            .expect("place pour le préréglage de mesure")
    });
    let voulu = args.particules.min(reserve.plafond());
    let mut manque = voulu.saturating_sub(reserve.len());
    while manque > 0 {
        let n = manque.min(256) as u32;
        let emises = reserve.emettre(id, Vec3::new(-12.0, 2.0, -8.0), Vec3::Y * 0.5, 4.0, None, n);
        if emises == 0 {
            break;
        }
        manque -= emises as usize;
    }
}

fn texte(
    temps: Res<Time>,
    reserve: Res<ReserveParticules>,
    mesures: Res<MesuresParticules>,
    voitures: Query<(&VehiculeSimule, Option<&EffetsVehicule>), With<Pilote>>,
    mut textes: Query<&mut Text, With<Texte>>,
    mut journal: Local<f32>,
) {
    let Ok((v, effets)) = voitures.single() else {
        return;
    };
    let t = effets.map_or(0.0, |e| e.temperature_c);
    let ligne = format!(
        "{:.0} km/h | {:.0} tr/min | moteur {:.0} C | particules {} / {} | simulation {:.3} ms | maillage {:.3} ms",
        v.0.vitesse_avant() * 3.6,
        v.0.transmission.tr_min(),
        t,
        reserve.len(),
        reserve.plafond(),
        mesures.simulation_ms,
        mesures.maillage_ms,
    );
    if let Ok(mut texte) = textes.single_mut() {
        texte.0.clone_from(&ligne);
    }
    *journal += temps.delta_secs();
    if *journal >= 2.0 {
        *journal = 0.0;
        info!("MESURE {ligne}");
    }
}

fn capture(
    mut commandes: Commands,
    temps: Res<Time>,
    args: Res<Args>,
    mut fait: Local<bool>,
    mut fin: Local<Option<f32>>,
    mut sortie: MessageWriter<AppExit>,
) {
    let t = temps.elapsed_secs();
    if let Some(f) = *fin {
        if t >= f {
            sortie.write(AppExit::Success);
        }
        return;
    }
    let Some(chemin) = &args.capture else {
        return;
    };
    if !*fait && t >= args.a {
        *fait = true;
        commandes
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(chemin.clone()));
        *fin = Some(t + 1.5);
    }
}

/// Damier noir et blanc de 8 × 8 cases.
fn damier() -> Image {
    let n = 256;
    let mut octets = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let v = if ((x * 8 / n) + (y * 8 / n)) % 2 == 0 {
                230
            } else {
                25
            };
            octets.extend_from_slice(&[v, v, v, 255]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        octets,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}
