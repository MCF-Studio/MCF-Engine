//! Démo jouable : le voilier pirate et la goélette sur l'océan de `mcf_meteo`.
//!
//! `cargo run -p mcf_navire --example demo_navire --release`
//!
//! Touches (physiques, AZERTY entre parenthèses) :
//! - A / D (Q / D) : barre à bâbord / tribord (relâcher : la barre revient au centre) ;
//! - W / S (Z / S) : établir / réduire la toile ;
//! - 1 à 5 : Clair, Nuageux, Pluie, Tempête, Neige (transition de 8 s) ;
//! - Tab : passer d'un navire à l'autre (barre, toile, caméra et tableau suivent) ;
//! - clic droit + souris : tourner autour du navire ; molette : distance ;
//! - V : vue basse au ras de l'eau (caméra posée sur la mer, par le travers du navire), V de nouveau : vue de suivi.
//!
//! `MCF_PRESET=tempete|clair|pluie|neige` au départ (`MCF_FORCE_TEMPETE=0..1` : force de la tempête) ; `MCF_CAPTURE=fichier.png` (+ `MCF_IMAGES=n`) : capture puis
//! quitte ; `MCF_BARRE=-1..1` : barre tenue (essais sans clavier) ; `MCF_NAVIRE=goelette` : piloter la goélette
//! au départ ; `MCF_VUE=haut|pont|basse` : vue plongeante, de près sur le bord (eau embarquée), ou au ras de l'eau ;
//! `MCF_SERIE=n,pas` (avec `MCF_CAPTURE`) : n captures espacées de `pas` secondes (`fichier_00.png`…), avec la
//! hauteur de l'eau sous le navire et sous la caméra écrite à chaque capture ;
//! `MCF_GOUTTES=1` : goutte de contrôle toutes les deux secondes, pour vérifier la réfraction de l'objectif ;
//! `MCF_SUIVI=lacet,tangage,distance` : vue libre ; `MCF_NUAGES=0` : sans les nuages volumétriques ;
//! `MCF_EAU_PONT=0.15` : 15 cm d'eau sur le pont au départ (essai de la vidange) ; `MCF_MESURE=secondes` : écrit les paramètres construits de chaque navire puis, chaque
//! demi-seconde, gîte, dérive, vitesse, vent, hauteur et vitesse verticale, et quitte (réglage de la navigation sur les vrais modèles).

use bevy::camera::Exposure;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::light_consts::lux;
use bevy::light::{Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfigBuilder};
use bevy::pbr::AtmosphereSettings;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use mcf_meteo::rivage::{hauteur_eau, params_bord};
use mcf_meteo::{
    CameraMeteo, CarteRivage, ChangerMeteo, EtatMeteo, McfMateriauMeteoPlugin, McfMeteoPlugin,
    McfNuagesPlugin, McfOceanPlugin, McfPrecipitationsPlugin, MerDuVent, NuagesVolumetriques, Ocean,
    ParametresRivage, PresetMeteo,
};
use mcf_navire::{Barre, EtatNavigation, McfNavirePlugin, McfNavireRenduPlugin, Navire, NavireAuto};

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "MCF Engine — navire".into(),
                    resolution: (1600, 900).into(),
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

/// Vue basse : caméra posée sur la mer à [`DISTANCE_VUE_BASSE`] par le travers du navire, à [`HAUTEUR_OEIL`]
/// au-dessus de l'eau (elle monte et descend avec la mer, comme filmée d'une bouée), regard à l'horizontale :
/// les crêtes plus hautes que l'œil cachent le navire et l'horizon.
#[derive(Component, Default)]
struct VueBasse {
    actif: bool,
    /// Position (plan XZ) de la caméra ; replacée quand le navire s'éloigne de plus de [`DISTANCE_MAX_VUE_BASSE`].
    ancre: Option<Vec2>,
    /// Hauteur lissée de l'eau sous la caméra (m).
    eau: Option<f32>,
}

const DISTANCE_VUE_BASSE: f32 = 70.0;
const DISTANCE_MAX_VUE_BASSE: f32 = 200.0;
const HAUTEUR_OEIL: f32 = 2.0;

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
        VueBasse {
            actif: std::env::var("MCF_VUE").as_deref() == Ok("basse"),
            ..default()
        },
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
    let force = std::env::var("MCF_FORCE_TEMPETE")
        .ok()
        .and_then(|f| f.parse::<f32>().ok());
    let cible = match (preset, force) {
        (PresetMeteo::Tempete, Some(f)) => mcf_meteo::EtatMeteo::tempete(f),
        _ => preset.etat(),
    };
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

/// Hauteur de l'eau (houle, mer du vent et rivage) comme la voit la flottaison, `None` sans océan.
#[derive(bevy::ecs::system::SystemParam)]
struct Eau<'w> {
    ocean: Option<Res<'w, Ocean>>,
    meteo: Option<Res<'w, EtatMeteo>>,
    mer: Option<Res<'w, MerDuVent>>,
    rivage: Option<Res<'w, CarteRivage>>,
    parametres_rivage: Option<Res<'w, ParametresRivage>>,
}

impl Eau<'_> {
    fn hauteur(&self, xz: Vec2) -> Option<f32> {
        let ocean = self.ocean.as_deref()?;
        Some(match (&self.meteo, &self.rivage, &self.parametres_rivage) {
            (Some(m), Some(c), Some(p)) => {
                hauteur_eau(ocean, self.mer.as_deref(), c, &params_bord(m, p), xz.x, xz.y)
            }
            _ => ocean.hauteur(xz.x, xz.y),
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn camera(
    souris: Res<ButtonInput<MouseButton>>,
    clavier: Res<ButtonInput<KeyCode>>,
    mouvement: Res<AccumulatedMouseMotion>,
    molette: Res<AccumulatedMouseScroll>,
    temps: Res<Time>,
    eau: Eau,
    navires: Query<&GlobalTransform, With<Pilote>>,
    mut cameras: Query<(&mut Transform, &mut Suivi, &mut VueBasse)>,
) {
    let Ok(navire) = navires.single() else {
        return;
    };
    let Ok((mut t, mut s, mut basse)) = cameras.single_mut() else {
        return;
    };
    if clavier.just_pressed(KeyCode::KeyV) {
        basse.actif = !basse.actif;
        basse.ancre = None;
        basse.eau = None;
    }
    let dt = temps.delta_secs();
    if basse.actif {
        let p = navire.translation();
        let xz = Vec2::new(p.x, p.z);
        let ancre = match basse.ancre {
            Some(a) if a.distance(xz) <= DISTANCE_MAX_VUE_BASSE => a,
            _ => {
                // Par le travers, un peu sur l'avant : le navire vient vers la caméra puis passe devant elle.
                let droite = navire.right();
                let avant = navire.forward();
                let cote =
                    Vec2::new(droite.x + 0.6 * avant.x, droite.z + 0.6 * avant.z).normalize_or(Vec2::X);
                xz + cote * DISTANCE_VUE_BASSE
            }
        };
        basse.ancre = Some(ancre);
        let eau_ici = eau.hauteur(ancre).unwrap_or(0.0);
        // Lissage court (≈ 0,15 s) : la caméra suit la mer sans trembler sur les rides, sans retard qui la
        // mettrait sous l'eau quand la vague monte (≈ 3 m/s par grosse tempête).
        let lisse = match basse.eau {
            Some(e) => e + (eau_ici - e) * (dt * 6.0).min(1.0),
            None => eau_ici,
        };
        basse.eau = Some(lisse);
        let oeil = Vec3::new(ancre.x, lisse + HAUTEUR_OEIL, ancre.y);
        t.translation = oeil;
        // Regard à l'horizontale vers le navire (légèrement relevé pour garder la mâture dans l'image).
        let vise = Vec3::new(p.x, oeil.y + 3.0, p.z);
        if vise.distance_squared(oeil) > 1.0 {
            t.look_at(vise, Vec3::Y);
        }
        return;
    }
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
    let k = (dt * 4.0).min(1.0);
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
        "{} - {:.1} noeuds - {}\nVent {:.0} nd ({:.0} m/s) a {:.0} deg du cap - gite {:+.0} deg\nToile {:.0} % - voiles pleines a {:.0} % - barre {:+.0} deg\nHoule : vent {:.0} m/s, fetch {:.0} km\n{:.0} images/s ({:.1} ms)\nEau sur le pont : {:.2} m3 (max {:.2})\n\nQ/D barre - Z/S toile - 1-5 meteo - Tab : navire - clic droit : camera - V : vue basse",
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

/// `MCF_CAPTURE=fichier.png` : capture à l'image `MCF_IMAGES` (600 par défaut) puis quitte ; avec
/// `MCF_SERIE=n,pas`, n captures espacées de `pas` secondes (`fichier_00.png`…), chacune avec une ligne
/// `SERIE` (hauteur de l'eau sous le navire et sous la caméra, hauteur de la caméra).
fn capture(
    mut commandes: Commands,
    mut images: Local<u32>,
    mut serie: Local<(u32, f32)>,
    temps: Res<Time>,
    eau: Eau,
    navires: Query<&GlobalTransform, With<Pilote>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut sortie: MessageWriter<AppExit>,
) {
    let Ok(chemin) = std::env::var("MCF_CAPTURE") else {
        return;
    };
    let n: u32 = std::env::var("MCF_IMAGES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(600);
    let reglage_serie: Option<(u32, f32)> = std::env::var("MCF_SERIE").ok().and_then(|v| {
        let (a, b) = v.split_once(',')?;
        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
    });
    *images += 1;
    let Some((nombre, pas)) = reglage_serie else {
        if *images == n {
            commandes
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(chemin));
        }
        if *images == n + 20 {
            sortie.write(AppExit::Success);
        }
        return;
    };
    if *images < n {
        return;
    }
    let (fait, attente) = &mut *serie;
    if *fait >= nombre {
        *attente += temps.delta_secs();
        if *attente > 3.0 {
            sortie.write(AppExit::Success);
        }
        return;
    }
    *attente -= temps.delta_secs();
    if *attente > 0.0 {
        return;
    }
    *attente += pas.max(0.05);
    let base = chemin.strip_suffix(".png").unwrap_or(&chemin);
    let fichier = format!("{base}_{:02}.png", *fait);
    let lire = |p: Vec3| eau.hauteur(Vec2::new(p.x, p.z)).unwrap_or(f32::NAN);
    if let (Ok(navire), Ok(cam)) = (navires.single(), cameras.single()) {
        let (pn, pc) = (navire.translation(), cam.translation());
        println!(
            "SERIE {fichier} t {:.1} s : eau sous le navire {:+.2} m, sous la caméra {:+.2} m, caméra à {:+.2} m, navire à {:.0} m",
            temps.elapsed_secs(),
            lire(pn),
            lire(pc),
            pc.y,
            pn.distance(pc)
        );
    }
    commandes
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(fichier));
    *fait += 1;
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
