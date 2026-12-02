//! Démo jouable : la berline de référence sur un terrain d'essai (ligne droite, coussins, butte, virages).
//!
//! `cargo run -p mcf_vehicule --example demo_vehicule --release`
//!
//! Touches (physiques, AZERTY entre parenthèses) :
//! - W / S (Z / S) ou flèches : accélérer / freiner (en boîte auto, rester sur le frein à l'arrêt recule) ;
//! - A / D (Q / D) ou flèches : tourner ; Espace : frein à main ;
//! - B : boîte auto / manuelle ; en manuelle, E : monter un rapport, Q (A) : descendre ;
//! - F1 traction, F2 propulsion, F3 quatre roues motrices (en roulant) ;
//! - H : aides (ABS, antipatinage) oui / non ; R : remettre la voiture sur ses roues ;
//! - 1 / 3 : clignotant gauche / droit (annulé après le virage), 2 : détresse, L : phares (codes, route), N : nuit ;
//! - molette : distance de la caméra.
//!
//! Modèle : `MCF_MODELE=chemin/vers/modele.glb` (convention `mcf/docs/convention-vehicules.md`), par défaut la
//! berline A de Remember This Life si elle est présente, sinon une voiture en blocs.
//!
//! `MCF_CAPTURE=fichier.png` (+ `MCF_IMAGES=n`) : capture puis quitte ; `MCF_AUTO=1` : conduite automatique
//! (accélère et tourne doucement), pour les essais sans clavier.

use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::asset::io::{AssetSourceBuilder, file::FileAssetReader};
use bevy::camera::Exposure;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::light_consts::lux;
use bevy::light::{Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfigBuilder};
use bevy::math::ops;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::AtmosphereSettings;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use mcf_vehicule::fiche::BERLINE;
use mcf_vehicule::{
    Clignotant, Commandes, Feux, Fiche, McfVehiculePlugin, McfVehiculeRenduPlugin, ModeBoite, Phares,
    Preferences, RoueVisuelle, SolHauteur, SolVehicules, VehiculeAuto, VehiculeSimule,
};

/// Demi-côté du terrain (m).
const DEMI_COTE: f32 = 200.0;

/// Relief du terrain d'essai : plat, trois coussins sur la ligne droite, une butte, un dévers.
fn relief(x: f32, z: f32) -> f32 {
    let mut h = 0.0;
    // Coussins (dos d'âne longs de 4 m, 8 cm) à z = −60, −75, −90.
    for centre in [-60.0_f32, -75.0, -90.0] {
        let d = (z - centre).abs();
        if d < 2.0 && x.abs() < 3.0 {
            h += 0.04 * (1.0 + ops::cos(d / 2.0 * std::f32::consts::PI));
        }
    }
    // Butte de 2,5 m sur 40 m, plus loin sur la ligne droite.
    let d = (z + 150.0).abs();
    if d < 20.0 {
        h += 1.25 * (1.0 + ops::cos(d / 20.0 * std::f32::consts::PI));
    }
    // Dévers à l'est (x > 40) : 8 % vers l'extérieur.
    if x > 40.0 {
        h += (x - 40.0).min(40.0) * 0.08;
    }
    h
}

/// Modèle par défaut (hors du dépôt moteur : chargé par son chemin, jamais copié).
const MODELE_DEFAUT: &str = "G:/MCF-Remember-this-life/assets/vehicules/berline_a/export.glb";

/// Fichier du modèle chargé (source d'assets `modele://`), s'il existe.
#[derive(Resource)]
struct Modele(Option<String>);

fn main() {
    let chemin = std::env::var("MCF_MODELE").unwrap_or_else(|_| MODELE_DEFAUT.to_owned());
    let chemin = std::path::PathBuf::from(chemin);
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
        _ => {
            warn!("Modèle {} introuvable : voiture en blocs.", chemin.display());
            None
        }
    };
    app.insert_resource(Modele(modele))
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "MCF Engine — véhicule".into(),
                    resolution: (1600, 900).into(),
                    ..default()
                }),
                ..default()
            }),
            McfVehiculePlugin,
            McfVehiculeRenduPlugin,
            bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(),
        ))
        .insert_resource(Time::<Fixed>::from_hz(120.0))
        .insert_resource(SolVehicules(Box::new(SolHauteur {
            hauteur: relief,
            adherence: 1.0,
        })))
        .add_systems(Startup, scene)
        .add_systems(
            Update,
            (
                (conduire, reglages).chain(),
                feux_et_nuit,
                camera,
                tableau,
                capture,
            ),
        )
        .run();
}

/// La voiture pilotée.
#[derive(Component)]
struct Pilote;

#[derive(Component)]
struct Tableau;

/// Caméra qui suit la voiture.
#[derive(Component)]
struct Suivi {
    distance: f32,
}

/// Transmission choisie (F1 / F2 / F3).
#[derive(Resource, Clone, Copy, PartialEq)]
enum Entrainement {
    Traction,
    Propulsion,
    QuatreRoues,
}

impl Entrainement {
    fn nom(self) -> &'static str {
        match self {
            Self::Traction => "F1 traction",
            Self::Propulsion => "F2 propulsion",
            Self::QuatreRoues => "F3 4 roues motrices (40/60)",
        }
    }

    fn parts(self) -> [f32; 2] {
        match self {
            Self::Traction => [1.0, 0.0],
            Self::Propulsion => [0.0, 1.0],
            Self::QuatreRoues => [0.4, 0.6],
        }
    }
}

fn scene(
    mut commandes: Commands,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut milieux: ResMut<Assets<ScatteringMedium>>,
    modele: Res<Modele>,
    assets: Res<AssetServer>,
) {
    commandes.insert_resource(Entrainement::Traction);
    commandes.spawn(Atmosphere::earth(milieux.add(ScatteringMedium::earth(256, 256))));
    commandes.spawn((
        Soleil,
        DirectionalLight {
            illuminance: lux::RAW_SUNLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            maximum_distance: 150.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(0.6, 0.8, 0.3).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commandes.spawn((
        Camera3d::default(),
        Suivi { distance: 7.5 },
        Transform::from_xyz(0.0, 3.0, 8.0).looking_at(Vec3::ZERO, Vec3::Y),
        AtmosphereSettings::default(),
        Exposure::SUNLIGHT,
        Tonemapping::AcesFitted,
        bevy::post_process::bloom::Bloom::NATURAL,
        AtmosphereEnvironmentMapLight::default(),
    ));

    // Terrain : maillage tiré du même relief que la physique, damier de 5 m pour sentir la vitesse.
    let damier = images.add(damier());
    commandes.spawn((
        Mesh3d(maillages.add(terrain())),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color_texture: Some(damier),
            perceptual_roughness: 0.85,
            ..default()
        })),
    ));
    // Plots tous les 10 m le long de la ligne droite et autour du rond (repères de vitesse et de trajectoire).
    let plot = maillages.add(Cylinder::new(0.12, 0.9));
    let orange = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.35, 0.05),
        ..default()
    });
    for i in 0..30 {
        for x in [-5.0, 5.0] {
            let z = -10.0 * i as f32;
            commandes.spawn((
                Mesh3d(plot.clone()),
                MeshMaterial3d(orange.clone()),
                Transform::from_xyz(x, relief(x, z) + 0.45, z),
            ));
        }
    }
    for i in 0..24 {
        let a = i as f32 / 24.0 * std::f32::consts::TAU;
        let (x, z) = (-60.0 + 18.0 * ops::cos(a), 30.0 + 18.0 * ops::sin(a));
        commandes.spawn((
            Mesh3d(plot.clone()),
            MeshMaterial3d(orange.clone()),
            Transform::from_xyz(x, relief(x, z) + 0.45, z),
        ));
    }

    // Berline : modèle glTF (roues reconnues à leur nom) ou voiture en blocs.
    let fiche = Arc::new(Fiche::lire(BERLINE.as_bytes()).expect("fiche de la berline"));
    let vehicule = VehiculeSimule::nouveau(Arc::clone(&fiche), Vec3::new(0.0, 0.0, 10.0), Quat::IDENTITY);
    if let Some(fichier) = &modele.0 {
        let scene = assets.load(GltfAssetLabel::Scene(0).from_asset(format!("modele://{fichier}")));
        commandes.spawn((
            vehicule,
            Pilote,
            VehiculeAuto,
            WorldAssetRoot(scene),
            Visibility::default(),
        ));
    } else {
        voiture_en_blocs(&mut commandes, &mut maillages, &mut materiaux, &fiche, vehicule);
    }
    commandes.spawn((
        Tableau,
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

/// Voiture en blocs (sans modèle) : caisse, habitacle, quatre roues qui suivent la simulation.
fn voiture_en_blocs(
    commandes: &mut Commands,
    maillages: &mut Assets<Mesh>,
    materiaux: &mut Assets<StandardMaterial>,
    fiche: &Arc<Fiche>,
    vehicule: VehiculeSimule,
) {
    let [largeur, hauteur, longueur] = fiche.dimensions_m;
    let peinture = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.55, 0.05, 0.06),
        perceptual_roughness: 0.25,
        metallic: 0.4,
        ..default()
    });
    let vitres = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.07, 0.09),
        perceptual_roughness: 0.05,
        ..default()
    });
    let pneu = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.03, 0.03, 0.03),
        perceptual_roughness: 0.9,
        ..default()
    });
    let jante = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.7, 0.7, 0.72),
        metallic: 0.9,
        perceptual_roughness: 0.3,
        ..default()
    });
    let caisse_bas = 0.3;
    let caisse_haut = hauteur * 0.62;
    let mut voiture = commandes.spawn((vehicule, Pilote, Visibility::default()));
    voiture.with_children(|v| {
        v.spawn((
            // Caisse plus étroite que la voie : les roues dépassent et se voient tourner.
            Mesh3d(maillages.add(Cuboid::new(largeur * 0.8, caisse_haut - caisse_bas, longueur))),
            MeshMaterial3d(peinture.clone()),
            Transform::from_xyz(0.0, 0.5 * (caisse_bas + caisse_haut), 0.0),
        ));
        v.spawn((
            Mesh3d(maillages.add(Cuboid::new(largeur * 0.72, hauteur - caisse_haut, longueur * 0.5))),
            MeshMaterial3d(vitres.clone()),
            Transform::from_xyz(0.0, 0.5 * (caisse_haut + hauteur), 0.25),
        ));
        let roues = mcf_vehicule::Vehicule::nouveau(Arc::clone(fiche), Vec3::ZERO, Quat::IDENTITY).roues;
        for (i, r) in roues.iter().enumerate() {
            let e = &fiche.essieux[r.essieu];
            let pneu_m = maillages.add(Cylinder::new(e.rayon_roue_m, 0.22));
            let jante_m = maillages.add(Cuboid::new(0.23, e.rayon_roue_m * 1.2, 0.12));
            v.spawn((
                RoueVisuelle(i),
                Transform::from_translation(r.attache),
                Visibility::default(),
            ))
            .with_children(|roue| {
                roue.spawn((
                    Mesh3d(pneu_m),
                    MeshMaterial3d(pneu.clone()),
                    Transform::from_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
                ));
                // Rayon visible : on voit la roue tourner.
                roue.spawn((
                    Mesh3d(jante_m),
                    MeshMaterial3d(jante.clone()),
                    Transform::default(),
                ));
            });
        }
    });
}

/// Damier gris de 2 × 2 cases (texture répétée).
fn damier() -> Image {
    let n = 64;
    let mut octets = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let case = ((x * 2 / n) + (y * 2 / n)) % 2 == 0;
            let bord = x % (n / 2) < 1 || y % (n / 2) < 1;
            let v = if bord {
                200
            } else if case {
                92
            } else {
                78
            };
            octets.extend_from_slice(&[v, v, (v as f32 * 0.97) as u8, 255]);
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

/// Maillage du terrain, pas de 1 m (0,5 m sur la ligne droite pour les coussins).
fn terrain() -> Mesh {
    let mut xs = Vec::new();
    let mut x = -DEMI_COTE;
    while x <= DEMI_COTE {
        xs.push(x);
        x += if x.abs() < 6.0 { 0.5 } else { 1.0 };
    }
    let zs: Vec<f32> = (0..=(DEMI_COTE * 4.0) as usize)
        .map(|i| -DEMI_COTE + i as f32 * 0.5)
        .collect();
    let mut positions = Vec::with_capacity(xs.len() * zs.len());
    let mut uvs = Vec::with_capacity(xs.len() * zs.len());
    for &z in &zs {
        for &x in &xs {
            positions.push([x, relief(x, z), z]);
            uvs.push([x / 10.0, z / 10.0]);
        }
    }
    let nx = xs.len() as u32;
    let mut indices = Vec::new();
    for k in 0..zs.len() as u32 - 1 {
        for i in 0..nx - 1 {
            let a = k * nx + i;
            let (b, c, d) = (a + 1, a + nx, a + nx + 1);
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh.compute_smooth_normals();
    mesh
}

/// Clavier → commandes de la voiture pilotée.
fn conduire(
    clavier: Res<ButtonInput<KeyCode>>,
    temps: Res<Time>,
    mut voitures: Query<(&mut Commandes, &Preferences), With<Pilote>>,
) {
    let Ok((mut c, prefs)) = voitures.single_mut() else {
        return;
    };
    let appuye = |touches: &[KeyCode]| touches.iter().any(|t| clavier.pressed(*t));
    if std::env::var("MCF_AUTO").is_ok() {
        let t = temps.elapsed_secs();
        *c = Commandes {
            accelerateur: if t < 6.0 { 1.0 } else { 0.4 },
            direction: if t > 6.0 { 0.35 } else { 0.0 },
            ..default()
        };
        return;
    }
    c.accelerateur = if appuye(&[KeyCode::KeyW, KeyCode::ArrowUp]) {
        1.0
    } else {
        0.0
    };
    c.frein = if appuye(&[KeyCode::KeyS, KeyCode::ArrowDown]) {
        1.0
    } else {
        0.0
    };
    let gauche = appuye(&[KeyCode::KeyA, KeyCode::ArrowLeft]);
    let droite = appuye(&[KeyCode::KeyD, KeyCode::ArrowRight]);
    c.direction = match (gauche, droite) {
        (true, false) => -1.0,
        (false, true) => 1.0,
        _ => 0.0,
    };
    c.frein_a_main = if clavier.pressed(KeyCode::Space) { 1.0 } else { 0.0 };
    c.rapport = None;
    if prefs.boite == ModeBoite::Manuelle {
        // Le rapport voulu part du rapport visé courant (lu dans `reglages`, appliqué au pas suivant).
        if clavier.just_pressed(KeyCode::KeyE) {
            c.rapport = Some(i32::MAX);
        } else if clavier.just_pressed(KeyCode::KeyQ) {
            c.rapport = Some(i32::MIN);
        }
    }
}

/// Soleil (la nuit : lune).
#[derive(Component)]
struct Soleil;

/// Feux (1 clignotant gauche, 2 détresse, 3 clignotant droit, L phares) et nuit (N). Pour les essais sans clavier :
/// `MCF_NUIT=1`, `MCF_PHARES=codes|route`, `MCF_CLIGNOTANT=g|d|detresse`.
#[allow(clippy::type_complexity)]
fn feux_et_nuit(
    clavier: Res<ButtonInput<KeyCode>>,
    mut nuit: Local<Option<bool>>,
    mut voitures: Query<&mut Feux, With<Pilote>>,
    mut soleils: Query<&mut DirectionalLight, With<Soleil>>,
    mut cameras: Query<&mut Exposure>,
    mut ambiante: ResMut<GlobalAmbientLight>,
    mut ambiante_jour: Local<f32>,
) {
    let Ok(mut feux) = voitures.single_mut() else {
        return;
    };
    let mut basculer_nuit = clavier.just_pressed(KeyCode::KeyN);
    if nuit.is_none() {
        // Première image : réglages de l'environnement.
        *nuit = Some(false);
        basculer_nuit = std::env::var("MCF_NUIT").is_ok();
        match std::env::var("MCF_PHARES").as_deref() {
            Ok("codes") => feux.phares = Phares::Codes,
            Ok("route") => feux.phares = Phares::Route,
            _ => {}
        }
        match std::env::var("MCF_CLIGNOTANT").as_deref() {
            Ok("g") => feux.basculer_clignotant(Clignotant::Gauche),
            Ok("d") => feux.basculer_clignotant(Clignotant::Droite),
            Ok("detresse") => feux.basculer_clignotant(Clignotant::Detresse),
            _ => {}
        }
    }
    for (touche, voulu) in [
        (KeyCode::Digit1, Clignotant::Gauche),
        (KeyCode::Digit2, Clignotant::Detresse),
        (KeyCode::Digit3, Clignotant::Droite),
    ] {
        if clavier.just_pressed(touche) {
            feux.basculer_clignotant(voulu);
        }
    }
    if clavier.just_pressed(KeyCode::KeyL) {
        feux.phares = feux.phares.suivant();
    }
    if basculer_nuit {
        let n = !nuit.unwrap_or(false);
        *nuit = Some(n);
        // Nuit : clair de lune (≈ 0,3 lx), exposition d'une rue la nuit, lumière ambiante par défaut coupée
        // (80 cd/m², invisible de jour, elle blanchirait tout la nuit).
        if n {
            *ambiante_jour = ambiante.brightness;
            ambiante.brightness = 0.0;
        } else {
            ambiante.brightness = *ambiante_jour;
        }
        for mut soleil in &mut soleils {
            soleil.illuminance = if n { 0.3 } else { lux::RAW_SUNLIGHT };
        }
        for mut e in &mut cameras {
            *e = if n {
                Exposure { ev100: 0.0 }
            } else {
                Exposure::SUNLIGHT
            };
        }
    }
}

/// Touches de réglage : boîte, transmission, aides, remise sur les roues ; rapport manuel relatif.
fn reglages(
    clavier: Res<ButtonInput<KeyCode>>,
    mut entrainement: ResMut<Entrainement>,
    mut voitures: Query<(&mut VehiculeSimule, &mut Commandes, &mut Preferences), With<Pilote>>,
) {
    let Ok((mut v, mut c, mut prefs)) = voitures.single_mut() else {
        return;
    };
    // Rapport manuel : +1 / −1 autour du rapport visé (les commandes sont des rapports absolus).
    let vise = v.0.transmission.rapport_vise;
    c.rapport = match c.rapport {
        Some(i32::MAX) => Some((vise + 1).min(v.0.fiche.boite.rapports.len() as i32)),
        Some(i32::MIN) => Some((vise - 1).max(-1)),
        autre => autre,
    };
    if clavier.just_pressed(KeyCode::KeyB) {
        prefs.boite = match prefs.boite {
            ModeBoite::Auto => ModeBoite::Manuelle,
            ModeBoite::Manuelle => ModeBoite::Auto,
        };
    }
    if clavier.just_pressed(KeyCode::KeyH) {
        let actives = !prefs.aides.abs;
        prefs.aides.abs = actives;
        prefs.aides.antipatinage = actives;
    }
    for (touche, mode) in [
        (KeyCode::F1, Entrainement::Traction),
        (KeyCode::F2, Entrainement::Propulsion),
        (KeyCode::F3, Entrainement::QuatreRoues),
    ] {
        if clavier.just_pressed(touche) && v.0.regler_transmission(&mode.parts()).is_ok() {
            *entrainement = mode;
        }
    }
    if clavier.just_pressed(KeyCode::KeyR) {
        let o = v.0.origine();
        let cap = v.0.avant();
        let lacet = ops::atan2(-cap.x, -cap.z);
        let fiche = Arc::clone(&v.0.fiche);
        let ancien = v.0.transmission.clone();
        v.0 = mcf_vehicule::Vehicule::nouveau(
            fiche,
            Vec3::new(o.x, relief(o.x, o.z) + 0.3, o.z),
            Quat::from_rotation_y(lacet),
        );
        v.0.transmission.rapport = ancien.rapport.max(1);
        v.0.transmission.rapport_vise = v.0.transmission.rapport;
    }
}

/// Caméra de poursuite : derrière et au-dessus, lissée, qui regarde devant la voiture.
fn camera(
    temps: Res<Time>,
    molette: Res<AccumulatedMouseScroll>,
    voitures: Query<&VehiculeSimule, With<Pilote>>,
    mut cameras: Query<(&mut Transform, &mut Suivi)>,
) {
    let Ok(v) = voitures.single() else { return };
    let Ok((mut t, mut suivi)) = cameras.single_mut() else {
        return;
    };
    suivi.distance = (suivi.distance - molette.delta.y * 0.6).clamp(3.5, 25.0);
    let o = v.0.origine();
    let avant = v.0.avant();
    let plat = Vec3::new(avant.x, 0.0, avant.z).normalize_or(Vec3::NEG_Z);
    let voulu = o - plat * suivi.distance + Vec3::Y * (1.2 + suivi.distance * 0.22);
    let k = 1.0 - ops::exp(-temps.delta_secs() * 6.0);
    t.translation = t.translation.lerp(voulu, k);
    let vise = o + plat * 4.0 + Vec3::Y * 0.9;
    t.look_at(vise, Vec3::Y);
}

fn tableau(
    voitures: Query<(&VehiculeSimule, &Preferences, &Feux), With<Pilote>>,
    entrainement: Res<Entrainement>,
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
    mut textes: Query<&mut Text, With<Tableau>>,
) {
    let Ok(mut texte) = textes.single_mut() else {
        return;
    };
    let Ok((v, prefs, feux)) = voitures.single() else {
        return;
    };
    let ips = diagnostics
        .get(&bevy::diagnostic::FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let t = &v.0.transmission;
    let rapport = match t.rapport_vise {
        -1 => "R".to_owned(),
        0 => "N".to_owned(),
        r => format!("{r}"),
    };
    let glisse = v.0.roues.iter().map(|r| r.glissement).fold(0.0, f32::max);
    texte.0 = format!(
        // La police par défaut n'a pas les accents : texte sans caractères spéciaux.
        "{} - {:.0} km/h - rapport {} ({}) - {:.0} tr/min\nTransmission : {} - aides {} - glissement {:.2}\n{:.0} images/s\n\nW/S (Z/S) gaz / frein - A/D (Q/D) direction - Espace frein a main\nB boite auto / manuelle (E / A rapports) - F1 F2 F3 transmission - H aides - R remettre sur les roues\n1 / 3 clignotant gauche / droit - 2 detresse - L phares ({}) - N nuit",
        v.0.fiche.nom.replace('é', "e"),
        v.0.vitesse_avant() * 3.6,
        rapport,
        if prefs.boite == ModeBoite::Auto {
            "auto"
        } else {
            "manuelle"
        },
        t.tr_min(),
        entrainement.nom(),
        if prefs.aides.abs { "oui" } else { "non" },
        glisse,
        ips,
        match feux.phares {
            Phares::Eteints => "eteints",
            Phares::Codes => "codes",
            Phares::Route => "route",
        },
    );
}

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
    if *images == n + 60 {
        sortie.write(AppExit::Success);
    }
}
