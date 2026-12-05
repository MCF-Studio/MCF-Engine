//! Démo jouable : le voilier pirate et la goélette sur l'océan de `mcf_meteo`.
//!
//! `cargo run -p mcf_navire --example demo_navire --release`
//!
//! Touches (physiques, AZERTY entre parenthèses) :
//! - A / D (Q / D) : barre à bâbord / tribord (relâcher : la barre revient au centre) ;
//! - W / S (Z / S) : établir / réduire la toile (voiles ferlées : W les largue d'un coup, la toile tombe) ;
//! - 1 à 5 : Clair, Nuageux, Pluie, Tempête, Neige (transition de 8 s) ;
//! - Tab : passer d'un navire à l'autre (barre, toile, caméra et tableau suivent) ;
//! - clic droit + souris : tourner autour du navire ; molette : distance.
//!
//! `MCF_PRESET=tempete|clair|pluie|neige` au départ (`MCF_FORCE_TEMPETE=0..1` : force de la tempête) ; `MCF_CAPTURE=fichier.png` (+ `MCF_IMAGES=n`) : capture puis
//! quitte ; `MCF_BARRE=-1..1` : barre tenue (essais sans clavier) ; `MCF_NAVIRE=goelette` : piloter la goélette
//! au départ ; `MCF_VUE=haut|pont` : vue plongeante, ou de près sur le bord (eau embarquée) ;
//! `MCF_GOUTTES=1` : goutte de contrôle toutes les deux secondes, pour vérifier la réfraction de l'objectif ;
//! `MCF_SUIVI=lacet,tangage,distance` : vue libre ; `MCF_NUAGES=0` : sans les nuages volumétriques ;
//! `MCF_EAU_PONT=0.15` : 15 cm d'eau sur le pont au départ (essai de la vidange) ; `MCF_MESURE=secondes` : écrit les paramètres construits de chaque navire puis, chaque
//! demi-seconde, gîte, dérive, vitesse, vent, hauteur et vitesse verticale, et quitte (réglage de la navigation sur les vrais modèles).
//!
//! Voiles (essais sans clavier, temps comptés depuis la construction du navire piloté) : `MCF_VOILURE=0` : voiles
//! ferlées au départ ; `MCF_LARGUER=s` / `MCF_FERLER=s` : larguer / ferler toutes les voiles à cet instant ;
//! `MCF_CAP_VENT=deg` : cap des navires à cet angle du vent (0 = vent debout, 90 = vent de travers) ;
//! `MCF_SUITE=prefixe` + `MCF_SUITE_T=debut,pas,nombre` : suite de captures `prefixe_00.png`… puis quitte ;
//! `MCF_SUIVI_REL=1` : lacet de `MCF_SUIVI` compté depuis l'avant du navire ; `MCF_TABLEAU=0` : sans le tableau ; `MCF_HORS_ECRAN=1` : fenêtre hors de l'écran, sans le focus ;
//! `MCF_SANS=voiles` : toile figée (mesure de son coût) ; `MCF_SANS=cordages` : sans écoutes ni bras générés.
//!
//! Vitrine : `MCF_TAILLE=1920x1080` : taille de la fenêtre ; `MCF_SOLEIL=hauteur,azimut` : soleil (degrés ; azimut
//! compté depuis +X vers +Z) ; `MCF_VENT=m/s` : vitesse du vent du préréglage (mer formée par beau temps).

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
use mcf_navire::ecoutes::{Cordage, CoutCordages};
use mcf_navire::toile::{CoutToiles, ToileVoile};
use mcf_navire::{Barre, EtatNavigation, McfNavirePlugin, McfNavireRenduPlugin, Navire, NavireAuto};

fn main() {
    // `MCF_HORS_ECRAN=1` : fenêtre hors de l'écran et sans le focus (captures pendant qu'Aroun travaille).
    let hors_ecran = std::env::var("MCF_HORS_ECRAN").as_deref() == Ok("1");
    // `MCF_TAILLE=1920x1080` : taille de la fenêtre (captures vitrine).
    let taille = std::env::var("MCF_TAILLE")
        .ok()
        .and_then(|t| {
            let (l, h) = t.split_once('x')?;
            Some((l.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?))
        })
        .filter(|(l, h)| (320..=7680).contains(l) && (240..=4320).contains(h))
        .unwrap_or((1600, 900));
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "MCF Engine — navire".into(),
                    resolution: taille.into(),
                    position: if hors_ecran {
                        WindowPosition::At(IVec2::new(-6000, 40))
                    } else {
                        WindowPosition::Automatic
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
                manoeuvres_voiles,
                suite_captures,
            ),
        )
        .run();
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
    cout: Res<CoutToiles>,
    cout_cordages: Res<CoutCordages>,
    toiles: Query<(&mcf_navire::rendu::VoileRendu, &mcf_navire::toile::EtatToile)>,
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
    *prochain += 0.5;
    println!(
        "MESURE t={t:5.1} voiles : {:.1} us par maillage, {:.1} us en tout ({} maillages animes)",
        cout.par_voile_us, cout.total_us, cout.voiles
    );
    println!(
        "MESURE t={t:5.1} cordages : {:.1} us en tout ({} ecoutes et bras, {} reecrits)",
        cout_cordages.total_us, cout_cordages.cordages, cout_cordages.reecrits
    );
    // Toile de chaque voile : simulation (faseyement, côté, réglage) et état animé (plein, faseyement lissé).
    for (r, etat) in &toiles {
        if let Ok((b, n, ..)) = navires.get(r.navire)
            && let Some(v) = n.voiles.get(r.index)
        {
            println!(
                "MESURE t={t:5.1} {} {} : sim fasey {:.2} cote {:+.0} reglage {:+.0} deg ; toile deploiement {:.2} plein {:.2} fasey {:.2} claque {:.2}",
                b.0,
                v.nom,
                v.faseyement,
                v.cote,
                v.reglage_deg,
                etat.deploiement,
                etat.plein,
                etat.faseyement,
                etat.claque
            );
        }
    }
    for (b, _, e, tr, m, barre) in &navires {
        let l = tr.rotation.inverse() * m.vitesse;
        let derive = bevy::math::ops::atan2(l.z, l.x.abs().max(0.1)).to_degrees();
        let tangage = bevy::math::ops::asin((tr.rotation * Vec3::X).y.clamp(-1.0, 1.0)).to_degrees();
        println!(
            "MESURE t={t:5.1} {} : gîte {:+6.1}°, tangage {:+5.1}°, dérive {:+6.1}°, {:5.1} nd, vent réel {:4.1} m/s à {:3.0}°              ({}), immersion {:.2}, toile {:.2}, y {:+6.2} m, vy {:+5.2} m/s",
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
            tr.translation.y,
            m.vitesse.y,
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

/// Direction du soleil : `MCF_SOLEIL=hauteur,azimut` (degrés), sinon la direction habituelle.
fn soleil() -> Transform {
    let direction = std::env::var("MCF_SOLEIL")
        .ok()
        .and_then(|v| {
            let (h, a) = v.split_once(',')?;
            Some((h.trim().parse::<f32>().ok()?, a.trim().parse::<f32>().ok()?))
        })
        .filter(|(h, a)| h.is_finite() && a.is_finite())
        .map_or(Vec3::new(1.0, 0.45, -0.6), |(h, a)| {
            let (h, a) = (h.clamp(1.0, 89.0).to_radians(), a.to_radians());
            let (sh, ch) = bevy::math::ops::sin_cos(h);
            let (sa, ca) = bevy::math::ops::sin_cos(a);
            Vec3::new(ch * ca, sh, ch * sa)
        });
    Transform::from_translation(direction).looking_at(Vec3::ZERO, Vec3::Y)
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
        soleil(),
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
    let preset = match std::env::var("MCF_PRESET").as_deref() {
        Ok("tempete") => PresetMeteo::Tempete,
        Ok("clair") => PresetMeteo::Clair,
        Ok("pluie") => PresetMeteo::Pluie,
        Ok("neige") => PresetMeteo::Neige,
        _ => PresetMeteo::Nuageux,
    };
    // `MCF_CAP_VENT=deg` : cap à cet angle d'où vient le vent (0 = vent debout) ; sinon cap à l'est (+X).
    let cap = std::env::var("MCF_CAP_VENT")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .map_or(Quat::IDENTITY, |angle| {
            let a = preset.etat().vent_angle_deg.to_radians();
            // Le vent souffle vers (sin a, 0, −cos a) : il vient de l'opposé. Lacet ψ : avant = (cos ψ, 0, −sin ψ).
            let d_ou = Vec2::new(-bevy::math::ops::sin(a), bevy::math::ops::cos(a));
            Quat::from_rotation_y(bevy::math::ops::atan2(-d_ou.y, d_ou.x) + angle.to_radians())
        });
    let voilure = std::env::var("MCF_VOILURE")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .map_or(1.0, |v| v.clamp(0.0, 1.0));
    // Deux navires côte à côte. Chacun se construit depuis son modèle (`NavireAuto`).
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
            Barre { voilure, ..default() },
            Transform::from_translation(position).with_rotation(cap),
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
    if std::env::var("MCF_TABLEAU").as_deref() == Ok("0") {
        commandes.queue(|monde: &mut World| {
            let mut q = monde.query_filtered::<&mut Visibility, With<Tableau>>();
            for mut v in q.iter_mut(monde) {
                *v = Visibility::Hidden;
            }
        });
    }
    let force = std::env::var("MCF_FORCE_TEMPETE")
        .ok()
        .and_then(|f| f.parse::<f32>().ok());
    let mut cible = match (preset, force) {
        (PresetMeteo::Tempete, Some(f)) => mcf_meteo::EtatMeteo::tempete(f),
        _ => preset.etat(),
    };
    // `MCF_VENT=m/s` : vent du préréglage (mer formée sous un ciel clair).
    if let Some(v) = std::env::var("MCF_VENT")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite())
    {
        cible.vent_vitesse = v.clamp(0.0, 40.0);
    }
    demandes.write(ChangerMeteo { cible, duree_s: 0.0 });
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
        if clavier.just_pressed(KeyCode::KeyW) && b.voilure < 0.02 {
            // Voiles ferlées : on les largue, toute la toile tombe d'un coup.
            b.voilure = 1.0;
        } else if clavier.pressed(KeyCode::KeyW) {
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
    // `MCF_SUIVI_REL=1` : lacet compté depuis l'avant du navire (0 = devant, π/2 = tribord), pour des vues
    // d'essai identiques quel que soit le cap.
    let lacet = if std::env::var("MCF_SUIVI_REL").as_deref() == Ok("1") {
        let avant = navire.rotation() * Vec3::X;
        s.lacet + bevy::math::ops::atan2(avant.z, avant.x)
    } else {
        s.lacet
    };
    let (sl, cl) = bevy::math::ops::sin_cos(lacet);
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
    toiles: Query<Entity, Added<ToileVoile>>,
    cordages: Query<Entity, Added<Cordage>>,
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
    if sans.contains("cordages") {
        for e in &cordages {
            commandes.entity(e).despawn();
        }
    }
    if sans.contains("voiles") {
        for e in &toiles {
            commandes.entity(e).remove::<ToileVoile>();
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
    cout: Res<CoutToiles>,
    cout_cordages: Res<CoutCordages>,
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
        "{} - {:.1} noeuds - {}\nVent {:.0} nd ({:.0} m/s) a {:.0} deg du cap - gite {:+.0} deg\nToile {:.0} % - voiles pleines a {:.0} % - barre {:+.0} deg\nHoule : vent {:.0} m/s, fetch {:.0} km\n{:.0} images/s ({:.1} ms) - toile {:.0} us ({} voiles) - cordages {:.0} us ({})\nEau sur le pont : {:.2} m3 (max {:.2})\n\nQ/D barre - Z/S toile - 1-5 meteo - Tab : navire - clic droit : camera",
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
        cout.total_us,
        cout.voiles,
        cout_cordages.total_us,
        cout_cordages.cordages,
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

/// Temps (s) depuis la construction du navire piloté, `None` avant.
fn depuis_construction(temps: &Time, construit: &mut Option<f32>, pret: bool) -> Option<f32> {
    if construit.is_none() && pret {
        *construit = Some(temps.elapsed_secs());
    }
    construit.map(|t0| temps.elapsed_secs() - t0)
}

/// `MCF_LARGUER=s` / `MCF_FERLER=s` : larguer / ferler toutes les voiles à cet instant (essais sans clavier).
fn manoeuvres_voiles(
    temps: Res<Time>,
    pilote: Query<(), (With<Pilote>, With<Navire>)>,
    mut barres: Query<&mut Barre>,
    mut construit: Local<Option<f32>>,
    mut faits: Local<(bool, bool)>,
) {
    let Some(t) = depuis_construction(&temps, &mut construit, !pilote.is_empty()) else {
        return;
    };
    let lire = |nom: &str| std::env::var(nom).ok().and_then(|v| v.parse::<f32>().ok());
    let (larguee, ferlee) = &mut *faits;
    for (instant, fait, voilure) in [
        (lire("MCF_LARGUER"), larguee, 1.0),
        (lire("MCF_FERLER"), ferlee, 0.0),
    ] {
        if let Some(instant) = instant
            && !*fait
            && t >= instant
        {
            *fait = true;
            for mut b in &mut barres {
                b.voilure = voilure;
            }
        }
    }
}

/// `MCF_SUITE=prefixe` + `MCF_SUITE_T=debut,pas,nombre` : captures `prefixe_00.png`… à ces instants (depuis la
/// construction du navire piloté), puis quitte.
fn suite_captures(
    mut commandes: Commands,
    temps: Res<Time>,
    pilote: Query<(), (With<Pilote>, With<Navire>)>,
    mut construit: Local<Option<f32>>,
    mut faites: Local<u32>,
    mut sortie: MessageWriter<AppExit>,
) {
    let Ok(prefixe) = std::env::var("MCF_SUITE") else {
        return;
    };
    let Some([debut, pas, nombre]) = std::env::var("MCF_SUITE_T").ok().and_then(|v| {
        let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        <[f32; 3]>::try_from(n).ok()
    }) else {
        return;
    };
    let Some(t) = depuis_construction(&temps, &mut construit, !pilote.is_empty()) else {
        return;
    };
    let nombre = nombre.max(1.0) as u32;
    if *faites < nombre && t >= debut + pas * *faites as f32 {
        commandes
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(format!("{prefixe}_{:02}.png", *faites)));
        *faites += 1;
    }
    if *faites >= nombre && t >= debut + pas * nombre as f32 + 1.5 {
        sortie.write(AppExit::Success);
    }
}
