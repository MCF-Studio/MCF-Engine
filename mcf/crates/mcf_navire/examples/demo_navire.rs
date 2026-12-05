//! Démo jouable : le voilier pirate et la goélette sur l'océan de `mcf_meteo`.
//!
//! `cargo run -p mcf_navire --example demo_navire --release`
//!
//! Touches (physiques, AZERTY entre parenthèses) :
//! - A / D (Q / D) : barre à bâbord / tribord (relâcher : la barre revient au centre) ;
//! - W / S (Z / S) : établir / réduire la toile ;
//! - 1 à 5 : Clair, Nuageux, Pluie, Tempête, Neige (transition de 8 s) ;
//! - Tab : passer d'un navire à l'autre (barre, toile, caméra et tableau suivent) ;
//! - E : un éclair devant la caméra (flash, trait de foudre, tonnerre si le son est branché) ;
//! - clic droit + souris : tourner autour du navire ; molette : distance.
//!
//! `MCF_PRESET=tempete|clair|pluie|neige` au départ ; `MCF_CAPTURE=fichier.png` (+ `MCF_IMAGES=n`) : capture puis
//! quitte ; `MCF_BARRE=-1..1` : barre tenue (essais sans clavier) ; `MCF_NAVIRE=goelette` : piloter la goélette
//! au départ ; `MCF_VUE=haut|pont` : vue plongeante, ou de près sur le bord (eau embarquée) ;
//! `MCF_GOUTTES=1` : goutte de contrôle toutes les deux secondes, pour vérifier la réfraction de l'objectif ;
//! `MCF_SUIVI=lacet,tangage,distance` : vue libre ; `MCF_NUAGES=0` : sans les nuages volumétriques ;
//! `MCF_PLUIE=0.2` : intensité des précipitations imposée ; `MCF_ECLAIR=1` : éclair juste avant la capture ;
//! `MCF_ECLAIRS=0` : sans éclairs naturels ; `MCF_GOUTTES=0` : sans gouttes de pluie sur l'objectif ;
//! `MCF_GPU=1` : temps GPU moyen de chaque passe de rendu (diagnostics de Bevy), écrit à la capture ou toutes les
//! 10 s (coût des nuages, des gouttes, des éclairs) ;
//! `MCF_EAU_PONT=0.15` : 15 cm d'eau sur le pont au départ (essai de la vidange) ; `MCF_MESURE=secondes` : écrit les paramètres construits de chaque navire puis, chaque
//! seconde, gîte, dérive, vitesse et vent, et quitte (réglage de la navigation sur les vrais modèles).

use bevy::camera::Exposure;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::light_consts::lux;
use bevy::light::{Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfigBuilder};
use bevy::pbr::AtmosphereSettings;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use mcf_meteo::{
    CameraMeteo, ChangerMeteo, McfMateriauMeteoPlugin, McfMeteoPlugin, McfNuagesPlugin, McfOceanPlugin,
    McfPrecipitationsPlugin, NuagesVolumetriques, PresetMeteo,
};
use mcf_navire::{Barre, EtatNavigation, McfNavirePlugin, McfNavireRenduPlugin, Navire, NavireAuto};

fn main() {
    let hors_ecran = std::env::var("MCF_HORS_ECRAN").as_deref() == Ok("1");
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "MCF Engine — navire".into(),
                resolution: (1600, 900).into(),
                // `MCF_HORS_ECRAN=1` : fenêtre hors de l'écran et sans le focus (essais pendant qu'Aroun travaille).
                position: if hors_ecran {
                    bevy::window::WindowPosition::At(IVec2::new(-12_000, -12_000))
                } else {
                    bevy::window::WindowPosition::Automatic
                },
                focused: !hors_ecran,
                ..default()
            }),
            ..default()
        }),
        McfMeteoPlugin,
        McfPrecipitationsPlugin,
        McfMateriauMeteoPlugin,
        McfOceanPlugin,
        McfNuagesPlugin,
        McfNavirePlugin,
        McfNavireRenduPlugin,
        bevy::diagnostic::FrameTimeDiagnosticsPlugin::default(),
    ))
    .add_systems(Startup, scene)
    .add_systems(
        Update,
        (
            changer_navire,
            commandes_navire,
            meteo,
            camera,
            tableau,
            capture,
            couper_pour_mesure,
            remplir_le_pont,
            mesurer,
            verifier_gouttes,
            mesurer_gpu,
            eclairs_et_gouttes,
        ),
    );
    // Après le rendu (le plugin des diagnostics s'accroche au monde du rendu).
    if std::env::var("MCF_GPU").as_deref() == Ok("1") {
        app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
    }
    app.run();
}

/// `MCF_GPU=1` : moyenne du temps GPU de chaque passe de premier niveau (`render/<passe>/elapsed_gpu`), après
/// 120 images de chauffe ; écrite à l'image de capture (`MCF_IMAGES`) ou toutes les 600 images.
fn mesurer_gpu(
    store: Res<bevy::diagnostic::DiagnosticsStore>,
    mut images: Local<u32>,
    mut sommes: Local<Vec<(String, f64, u32)>>,
) {
    if std::env::var("MCF_GPU").as_deref() != Ok("1") {
        return;
    }
    *images += 1;
    if *images < 120 {
        return;
    }
    for d in store.iter() {
        let chemin = d.path().as_str();
        let Some(passe) = chemin
            .strip_prefix("render/")
            .and_then(|r| r.strip_suffix("/elapsed_gpu"))
            .filter(|p| !p.is_empty() && !p.contains('/'))
        else {
            continue;
        };
        let Some(v) = d.value().filter(|v| v.is_finite()) else {
            continue;
        };
        match sommes.iter_mut().find(|(n, ..)| n == passe) {
            Some(e) => {
                e.1 += v;
                e.2 += 1;
            }
            None => sommes.push((passe.to_owned(), v, 1)),
        }
    }
    let capture: Option<u32> = std::env::var("MCF_IMAGES").ok().and_then(|v| v.parse().ok());
    if capture.map_or((*images).is_multiple_of(600), |n| *images == n) {
        let mut total = 0.0;
        for (n, s, c) in sommes.iter() {
            let m = s / f64::from((*c).max(1));
            total += m;
            println!("GPU {n:32} {m:7.3} ms ({c} images)");
        }
        println!("GPU total des passes {total:.3} ms");
    }
}

fn verifier_gouttes(
    temps: Res<Time>,
    mut prochain: Local<f32>,
    mut cameras: Query<&mut mcf_meteo::gouttes::GouttesObjectif>,
) {
    if std::env::var("MCF_GOUTTES").as_deref() != Ok("1") || temps.elapsed_secs() < *prochain {
        return;
    }
    *prochain = temps.elapsed_secs() + 2.0;
    for mut g in &mut cameras {
        g.ajouter(temps.elapsed_secs(), 0.8);
    }
}

/// `MCF_MESURE=secondes` : relevé chiffré des navires (paramètres une fois, puis l'état chaque seconde), puis quitte.
fn mesurer(
    temps: Res<Time>,
    navires: Query<(
        &Bateau,
        &Navire,
        &EtatNavigation,
        &Transform,
        &mcf_navire::Mouvement,
        &Barre,
    )>,
    mut decrits: Local<bool>,
    mut prochain: Local<f32>,
    mut sortie: MessageWriter<AppExit>,
) {
    let Some(duree) = std::env::var("MCF_MESURE")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
    else {
        return;
    };
    if navires.is_empty() {
        return;
    }
    let t = temps.elapsed_secs();
    if !*decrits {
        *decrits = true;
        *prochain = t + 1.0;
        for (b, n, ..) in &navires {
            let voiles: f32 = n.voiles.iter().map(|v| v.surface_m2).sum();
            let haut = n.voiles.iter().map(|v| v.centre.y * v.surface_m2).sum::<f32>() / voiles.max(1e-3);
            println!(
                "MESURE {} : masse {:.1} t, carène {:.1} m³ ({:.1} × {:.1} × {:.1} m), centre de masse {:?},                  inertie {:?}, {} voile(s) {:.0} m² (centre de poussée moyen à {:.1} m), gouvernail {:.2} m²",
                b.0,
                n.masse_kg / 1000.0,
                n.carene.volume(),
                n.carene.max.x - n.carene.min.x,
                n.carene.max.z - n.carene.min.z,
                n.carene.max.y - n.carene.min.y,
                n.centre_masse,
                n.inertie,
                n.voiles.len(),
                voiles,
                haut,
                n.gouvernail.surface_m2,
            );
        }
    }
    if t < *prochain {
        return;
    }
    *prochain += 1.0;
    for (b, _, e, tr, m, barre) in &navires {
        let l = tr.rotation.inverse() * m.vitesse;
        let derive = bevy::math::ops::atan2(l.z, l.x.abs().max(0.1)).to_degrees();
        let tangage = bevy::math::ops::asin((tr.rotation * Vec3::X).y.clamp(-1.0, 1.0)).to_degrees();
        println!(
            "MESURE t={t:5.1} {} : gîte {:+6.1}°, tangage {:+5.1}°, dérive {:+6.1}°, {:5.1} nd, vent réel {:4.1} m/s à {:3.0}°              ({}), immersion {:.2}, toile {:.2}",
            b.0,
            e.gite_deg,
            tangage,
            derive,
            e.vitesse_noeuds,
            e.vent_reel.length(),
            e.angle_vent_deg,
            e.allure.nom(),
            e.immersion,
            barre.voilure,
        );
    }
    if t > duree {
        sortie.write(AppExit::Success);
    }
}

/// Navire de la démo (nom affiché).
#[derive(Component)]
struct Bateau(&'static str);

/// Le navire piloté (un seul) : barre, toile, caméra et tableau.
#[derive(Component)]
struct Pilote;

#[derive(Component)]
struct Tableau;

/// Caméra qui suit le navire.
#[derive(Component)]
struct Suivi {
    lacet: f32,
    tangage: f32,
    distance: f32,
}

fn scene(
    mut commandes: Commands,
    assets: Res<AssetServer>,
    mut milieux: ResMut<Assets<ScatteringMedium>>,
    mut demandes: MessageWriter<ChangerMeteo>,
) {
    commandes.spawn(Atmosphere::earth(milieux.add(ScatteringMedium::earth(256, 256))));
    commandes.spawn((
        DirectionalLight {
            illuminance: lux::RAW_SUNLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            maximum_distance: 200.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(1.0, 0.45, -0.6).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let mut camera = commandes.spawn((
        Camera3d::default(),
        CameraMeteo,
        mcf_meteo::gouttes::GouttesObjectif::default(),
        // Embruns des vagues de bord et des navires (gerbe au pavois, pied des filets).
        mcf_meteo::EmbrunsVagues,
        Transform::from_xyz(-30.0, 10.0, 25.0).looking_at(Vec3::ZERO, Vec3::Y),
        AtmosphereSettings::default(),
        Exposure::SUNLIGHT,
        Tonemapping::AcesFitted,
        AtmosphereEnvironmentMapLight::default(),
        // `MCF_VUE=haut` : vue plongeante (sillage) ; `MCF_VUE=pont` : de près, sur le bord (eau embarquée) ;
        // `MCF_SUIVI=lacet,tangage,distance` : vue libre (radians, mètres).
        match std::env::var("MCF_VUE").as_deref() {
            _ if let Some([lacet, tangage, distance]) = std::env::var("MCF_SUIVI").ok().and_then(|v| {
                let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                <[f32; 3]>::try_from(n).ok()
            }) =>
            {
                Suivi {
                    lacet,
                    tangage,
                    distance,
                }
            }
            Ok("haut") => Suivi {
                lacet: 2.6,
                tangage: 0.9,
                distance: 70.0,
            },
            Ok("pont") => Suivi {
                lacet: 1.9,
                tangage: 0.55,
                distance: 18.0,
            },
            _ => Suivi {
                lacet: 2.4,
                tangage: 0.28,
                distance: 34.0,
            },
        },
    ));
    // Nuages volumétriques, comme dans l'éditeur (halo autour des mâts à juger ici) ; `MCF_NUAGES=0` : sans.
    if std::env::var("MCF_NUAGES").as_deref() != Ok("0") {
        camera.insert(NuagesVolumetriques::default());
    }
    // Deux navires côte à côte, cap à l'est (+X). Chacun se construit depuis son modèle (`NavireAuto`).
    let goelette_d_abord = std::env::var("MCF_NAVIRE").as_deref() == Ok("goelette");
    for (nom, fichier, position, pilote) in [
        (
            "Voilier pirate",
            "bateaux/voilier_pirate.glb",
            Vec3::new(0.0, 0.5, 0.0),
            !goelette_d_abord,
        ),
        (
            "Goelette",
            "bateaux/goelette.glb",
            Vec3::new(0.0, 0.5, -60.0),
            goelette_d_abord,
        ),
    ] {
        let mut e = commandes.spawn((
            Bateau(nom),
            WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(fichier))),
            NavireAuto::default(),
            Barre::default(),
            Transform::from_translation(position),
        ));
        if pilote {
            e.insert(Pilote);
        }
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
    let preset = match std::env::var("MCF_PRESET").as_deref() {
        Ok("tempete") => PresetMeteo::Tempete,
        Ok("clair") => PresetMeteo::Clair,
        Ok("pluie") => PresetMeteo::Pluie,
        Ok("neige") => PresetMeteo::Neige,
        _ => PresetMeteo::Nuageux,
    };
    let mut cible = preset.etat();
    // `MCF_PLUIE=0.2` : intensité des précipitations imposée (pluie faible…).
    if let Some(p) = std::env::var("MCF_PLUIE")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|p| p.is_finite())
    {
        cible.precipitations = p.clamp(0.0, 1.0);
    }
    demandes.write(ChangerMeteo { cible, duree_s: 0.0 });
}

/// Éclairs et gouttes de la démo : `E` fait tomber la foudre devant la caméra ; `MCF_ECLAIR=1` la fait tomber
/// juste avant la capture (`MCF_IMAGES`), à la proximité `MCF_ECLAIR_PROX` (0 à 1, défaut 0,35) ;
/// `MCF_ECLAIRS=0` coupe les éclairs naturels ; `MCF_GOUTTES=0` coupe les gouttes de pluie sur l'objectif
/// (captures du ciel sans gouttes).
#[allow(clippy::too_many_arguments)]
fn eclairs_et_gouttes(
    clavier: Res<ButtonInput<KeyCode>>,
    flash: Res<mcf_meteo::FlashEclair>,
    traits: Query<(&Transform, &Mesh3d), With<mcf_meteo::eclairs::TraitFoudre>>,
    maillages: Res<Assets<Mesh>>,
    mut images: Local<u32>,
    mut orage: ResMut<mcf_meteo::Orage>,
    mut gouttes: ResMut<mcf_meteo::ReglagesGouttes>,
    cameras: Query<&GlobalTransform, With<CameraMeteo>>,
    mut eclairs: MessageWriter<mcf_meteo::Eclair>,
) {
    *images += 1;
    if *images == 1 {
        if std::env::var("MCF_ECLAIRS").as_deref() == Ok("0") {
            orage.eclairs = false;
        }
        if std::env::var("MCF_GOUTTES").as_deref() == Ok("0") {
            gouttes.pluie = false;
        }
    }
    let capture: Option<u32> = std::env::var("MCF_IMAGES").ok().and_then(|v| v.parse().ok());
    // Relevé de l'éclair d'essai, image par image jusqu'à la capture.
    if std::env::var("MCF_ECLAIR").as_deref() == Ok("1")
        && capture.is_some_and(|n| *images + 3 >= n && *images <= n + 1)
    {
        let trait_foudre = traits.iter().next().map(|(t, m)| {
            let sommets = maillages.get(&m.0).map_or(0, Mesh::count_vertices);
            (t.translation, t.scale.x, sommets)
        });
        println!(
            "ECLAIR image {} : eclat {:.3}, flash {:.0} lx en {:?}, trait {:?}",
            *images,
            orage.eclat(),
            flash.eclairement_lux,
            flash.position,
            trait_foudre
        );
    }
    let avant_capture =
        std::env::var("MCF_ECLAIR").as_deref() == Ok("1") && capture.is_some_and(|n| *images + 2 == n);
    if !(clavier.just_pressed(KeyCode::KeyE) || avant_capture) {
        return;
    }
    let Ok(c) = cameras.single() else {
        return;
    };
    let f = c.forward();
    // Un peu à droite de l'axe de visée : le navire suivi occupe le centre de l'image.
    let azimut = bevy::math::ops::atan2(f.x, -f.z).to_degrees() + 15.0;
    // `MCF_ECLAIR_PROX` : proximité de l'éclair d'essai (0 : 3,5 km, 1 : 250 m).
    let proximite = std::env::var("MCF_ECLAIR_PROX")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(0.35);
    eclairs.write(orage.provoquer(proximite, azimut, true));
}

/// Tab : le navire suivant devient le navire piloté.
fn changer_navire(
    mut commandes: Commands,
    clavier: Res<ButtonInput<KeyCode>>,
    bateaux: Query<(Entity, Has<Pilote>), With<Bateau>>,
    mut barres: Query<&mut Barre>,
) {
    if !clavier.just_pressed(KeyCode::Tab) {
        return;
    }
    let liste: Vec<(Entity, bool)> = bateaux.iter().collect();
    let Some(i) = liste.iter().position(|(_, p)| *p) else {
        return;
    };
    let (ancien, suivant) = (liste[i].0, liste[(i + 1) % liste.len()].0);
    // L'ancien navire garde sa toile, barre au centre.
    if let Ok(mut b) = barres.get_mut(ancien) {
        b.barre = 0.0;
    }
    commandes.entity(ancien).remove::<Pilote>();
    commandes.entity(suivant).insert(Pilote);
}

fn commandes_navire(
    clavier: Res<ButtonInput<KeyCode>>,
    temps: Res<Time>,
    mut navires: Query<&mut Barre, With<Pilote>>,
) {
    let dt = temps.delta_secs();
    let tenue: Option<f32> = std::env::var("MCF_BARRE").ok().and_then(|v| v.parse().ok());
    for mut b in &mut navires {
        let mut voulu = 0.0;
        if clavier.pressed(KeyCode::KeyA) {
            voulu -= 1.0;
        }
        if clavier.pressed(KeyCode::KeyD) {
            voulu += 1.0;
        }
        let voulu = tenue.unwrap_or(voulu);
        // La barre se manœuvre (≈ 1,5 s de butée à butée), elle ne saute pas.
        b.barre += (voulu - b.barre).clamp(-1.4 * dt, 1.4 * dt);
        if clavier.pressed(KeyCode::KeyW) {
            b.voilure = (b.voilure + 0.35 * dt).min(1.0);
        }
        if clavier.pressed(KeyCode::KeyS) {
            b.voilure = (b.voilure - 0.35 * dt).max(0.0);
        }
    }
}

fn meteo(clavier: Res<ButtonInput<KeyCode>>, mut demandes: MessageWriter<ChangerMeteo>) {
    let choix = [
        (KeyCode::Digit1, PresetMeteo::Clair),
        (KeyCode::Digit2, PresetMeteo::Nuageux),
        (KeyCode::Digit3, PresetMeteo::Pluie),
        (KeyCode::Digit4, PresetMeteo::Tempete),
        (KeyCode::Digit5, PresetMeteo::Neige),
    ];
    for (touche, preset) in choix {
        if clavier.just_pressed(touche) {
            demandes.write(ChangerMeteo {
                cible: preset.etat(),
                duree_s: 8.0,
            });
        }
    }
}

fn camera(
    souris: Res<ButtonInput<MouseButton>>,
    mouvement: Res<AccumulatedMouseMotion>,
    molette: Res<AccumulatedMouseScroll>,
    temps: Res<Time>,
    navires: Query<&GlobalTransform, With<Pilote>>,
    mut cameras: Query<(&mut Transform, &mut Suivi)>,
) {
    let Ok(navire) = navires.single() else {
        return;
    };
    let Ok((mut t, mut s)) = cameras.single_mut() else {
        return;
    };
    if souris.pressed(MouseButton::Right) {
        s.lacet -= mouvement.delta.x * 0.005;
        s.tangage = (s.tangage + mouvement.delta.y * 0.004).clamp(0.03, 1.3);
    }
    s.distance = (s.distance * (1.0 - molette.delta.y * 0.1)).clamp(8.0, 250.0);
    let cible = navire.translation() + Vec3::Y * 5.0;
    let (sl, cl) = bevy::math::ops::sin_cos(s.lacet);
    let (st, ct) = bevy::math::ops::sin_cos(s.tangage);
    let voulu = cible + Vec3::new(cl * ct, st, sl * ct) * s.distance;
    // Suivi souple : la caméra ne tremble pas avec la houle.
    let k = (temps.delta_secs() * 4.0).min(1.0);
    t.translation = t.translation.lerp(voulu, k);
    t.look_at(cible, Vec3::Y);
}

/// Mesure : `MCF_SANS=eau,coques,pavillons` coupe ces fonctions (pour comparer les images par seconde).
fn couper_pour_mesure(
    mut commandes: Commands,
    eaux: Query<Entity, Added<mcf_navire::eau_pont::EauPont>>,
    coques: Query<Entity, Added<mcf_meteo::CoqueEtanche>>,
    pavillons: Query<Entity, Added<mcf_navire::pavillon::Pavillon>>,
) {
    let sans = std::env::var("MCF_SANS").unwrap_or_default();
    if sans.contains("eau") {
        for e in &eaux {
            commandes.entity(e).remove::<mcf_navire::eau_pont::EauPont>();
        }
    }
    if sans.contains("coques") {
        for e in &coques {
            commandes.entity(e).remove::<mcf_meteo::CoqueEtanche>();
        }
    }
    if sans.contains("pavillons") {
        for e in &pavillons {
            commandes.entity(e).remove::<mcf_navire::pavillon::Pavillon>();
        }
    }
}

fn tableau(
    navires: Query<
        (
            &EtatNavigation,
            &Barre,
            &Navire,
            &Bateau,
            Option<&mcf_navire::eau_pont::EauPont>,
        ),
        With<Pilote>,
    >,
    meteo: Res<mcf_meteo::EtatMeteo>,
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
    mut textes: Query<&mut Text, With<Tableau>>,
    mut eau_max: Local<f32>,
) {
    let ips = diagnostics
        .get(&bevy::diagnostic::FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let ms = diagnostics
        .get(&bevy::diagnostic::FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(|d| d.smoothed())
        .unwrap_or(0.0);
    let Ok(mut texte) = textes.single_mut() else {
        return;
    };
    let Ok((e, b, n, bateau, eau)) = navires.single() else {
        texte.0 = "Chargement du navire…".into();
        return;
    };
    let volume = eau.map_or(0.0, mcf_navire::eau_pont::EauPont::volume);
    *eau_max = eau_max.max(volume);
    let vent = e.vent_reel.length();
    let gonflees = n.voiles.iter().map(|v| v.gonflement).sum::<f32>() / n.voiles.len().max(1) as f32;
    texte.0 = format!(
        // La police par défaut n'a pas les accents : texte sans caractères spéciaux.
        "{} - {:.1} noeuds - {}\nVent {:.0} nd ({:.0} m/s) a {:.0} deg du cap - gite {:+.0} deg\nToile {:.0} % - voiles pleines a {:.0} % - barre {:+.0} deg\nHoule : vent {:.0} m/s, fetch {:.0} km\n{:.0} images/s ({:.1} ms)\nEau sur le pont : {:.2} m3 (max {:.2})\n\nQ/D barre - Z/S toile - 1-5 meteo - Tab : navire - E : eclair - clic droit : camera",
        bateau.0,
        e.vitesse_noeuds,
        e.allure.nom(),
        vent * mcf_navire::physique::NOEUDS_PAR_MS,
        vent,
        e.angle_vent_deg,
        e.gite_deg,
        b.voilure * 100.0,
        gonflees * 100.0,
        b.barre * mcf_navire::physique::BARRE_MAX_DEG,
        meteo.vent_vitesse,
        meteo.fetch_km,
        ips,
        ms,
        volume,
        *eau_max,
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
    if *images == n + 20 {
        sortie.write(AppExit::Success);
    }
}

/// Essai de la vidange : `MCF_EAU_PONT=0.15` met 15 cm d'eau sur tout le pont à la construction du navire.
fn remplir_le_pont(
    mut eaux: Query<&mut mcf_navire::eau_pont::EauPont, Added<mcf_navire::eau_pont::EauPont>>,
) {
    let Some(h) = std::env::var("MCF_EAU_PONT")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|h| h.is_finite() && *h > 0.0)
    else {
        return;
    };
    for mut e in &mut eaux {
        let pont: Vec<bool> = e.grille.pont.iter().map(Option::is_some).collect();
        for (hauteur, sur_le_pont) in e.h.iter_mut().zip(pont) {
            if sur_le_pont {
                *hauteur = h.min(1.0);
            }
        }
    }
}
