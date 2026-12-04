//! Conduite dans la Carte (`mcf_vehicule`) : essayer la carte au volant, avant son intégration au jeu.
//!
//! V (ou le bouton « 🚗 Conduire ») pose le véhicule de test au point sous la souris (sinon là où regarde la caméra
//! 3D), tourné vers ce que regarde la caméra, et en donne le volant ; clic droit → « Conduire d'ici » choisit le
//! point exact, marqué au sol (module `depart`) ; la caméra le suit (clic droit : tourner autour, molette : distance). V ou Échap pour revenir à
//! l'édition (le véhicule est retiré).
//!
//! Commandes : celles de `mcf_vehicule::entree`, clavier ou manette (Z / S gaz et frein, Q / D direction, Espace frein
//! à main, B boîte auto / manuelle, A / E rapports, 1 2 3 clignotants et détresse, L phares) ; propres à l'éditeur :
//! R remet le véhicule sur ses roues, H aides (ABS, antipatinage) oui / non. Pendant la conduite, les raccourcis de
//! l'éditeur sont coupés (1 à 6 changeraient d'étape, R tournerait les bâtiments sélectionnés).
//!
//! Modèle : `MCF_MODELE=chemin/vers/modele.glb`, sinon l'Aurex S9-R de Remember This Life (véhicule de test, décision
//! D-021 du jeu) ; lu par la source d'assets `vehicule://` (lecture seule, dossier du modèle), déclarée avant
//! `AssetPlugin` par [`declarer_source`]. Fiche : `MCF_FICHE`, sinon `<modèle>.vehicule.json` voisine, sinon la
//! berline de référence ; une fiche invalide refuse la conduite avec l'erreur.
//!
//! Sol : le terrain final de la carte (routes nivelées comprises), copié par fenêtres de 2 km autour du véhicule et
//! interpolé comme le maillage affiché. **Pas de collisions** avec le bâti, le décor ni l'eau dans cette version :
//! on traverse les bâtiments et on roule sous la mer. Rien ici n'écrit dans la carte.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bevy::{
    asset::io::{AssetSourceBuilder, file::FileAssetReader},
    math::ops,
    prelude::*,
};
use bevy_egui::{EguiContexts, egui};
use mcf_vehicule::{
    Fiche, McfVehiculeEntreesPlugin, McfVehiculePlugin, McfVehiculeRenduPlugin, ModeBoite, PiloteLocal,
    Preferences, SimulationVehicules, SolHauteur, SolVehicules, Vehicule, VehiculeAuto, VehiculeSimule,
    fiche::{BERLINE, fiche_du_modele},
};

use super::{Disposition, Edition, Projet, ZoneVues, camera::Orbite, meteo::FenetreFond};

/// Source d'assets du modèle conduit.
const SOURCE: &str = "vehicule";
/// Modèle par défaut (hors du dépôt moteur : lu par son chemin, jamais copié).
const MODELE_DEFAUT: &str = "G:/MCF-Remember-this-life/assets/vehicules/aurex_s9r/aurex_s9r.glb";
/// Demi-côté de la fenêtre de terrain donnée à la physique (m).
const DEMI_FENETRE_M: f32 = 1000.0;
/// La fenêtre est recopiée quand le véhicule arrive à moins de cette distance de son bord (m).
const MARGE_M: f32 = 400.0;
/// Pas de la simulation pendant la conduite (celui de la démo, où le véhicule a été réglé).
const FREQUENCE_HZ: f64 = 120.0;
/// Hauteur au-dessus du sol où le véhicule est posé (m) : il se pose sur ses suspensions.
const POSE_M: f32 = 0.3;

/// Modèle conduit : `MCF_MODELE`, sinon [`MODELE_DEFAUT`].
fn chemin_modele() -> PathBuf {
    std::env::var_os("MCF_MODELE").map_or_else(|| PathBuf::from(MODELE_DEFAUT), PathBuf::from)
}

/// Déclare la source `vehicule://` (dossier du modèle). À appeler **avant** `DefaultPlugins` (`AssetPlugin`).
pub fn declarer_source(app: &mut App) {
    let modele = chemin_modele();
    let dossier = modele.parent().map_or_else(|| PathBuf::from("."), PathBuf::from);
    let dossier = std::path::absolute(&dossier).unwrap_or(dossier);
    app.register_asset_source(
        SOURCE,
        AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(dossier.clone()))),
    );
}

pub struct ConduitePlugin;

impl Plugin for ConduitePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            McfVehiculePlugin,
            McfVehiculeRenduPlugin,
            McfVehiculeEntreesPlugin,
        ))
        .configure_sets(FixedUpdate, SimulationVehicules.in_set(crate::moteur::CARTE))
        .init_resource::<Conduite>()
        .add_systems(
            Update,
            (basculer, sol, reglages, suivre)
                .chain()
                .in_set(crate::moteur::CARTE),
        );
    }
}

/// Véhicule posé par l'éditeur.
#[derive(Component)]
pub struct VoitureEssai;

/// État de la conduite.
#[derive(Resource, Default)]
pub struct Conduite {
    /// Véhicule posé.
    voiture: Option<Entity>,
    /// Était active à l'image précédente.
    active: bool,
    /// Caméra avant la conduite (distance, tangage, élévation), rendue à la sortie.
    camera_avant: Option<(f32, f32, f32)>,
    /// Pas fixe avant la conduite, rendu à la sortie.
    pas_avant: Option<Duration>,
    /// Fenêtre de terrain donnée à la physique.
    fenetre: Option<Arc<FenetreFond>>,
}

/// Fiche du modèle, ou l'erreur à afficher.
fn fiche(modele: &std::path::Path) -> Result<Fiche, String> {
    let force = std::env::var_os("MCF_FICHE").map(PathBuf::from);
    match fiche_du_modele(modele, force.as_deref())? {
        Some((_, f)) => Ok(f),
        None => Fiche::lire(BERLINE.as_bytes()).map_err(|e| e.to_string()),
    }
}

/// Recopie le terrain autour de `centre` et le donne à la physique.
fn donner_sol(conduite: &mut Conduite, projet: &mut Projet, centre: Vec2, sol: &mut SolVehicules) {
    // Lire les dérivés ne modifie pas le projet.
    let terrain = &projet.carte.derive().terrain;
    let fenetre = Arc::new(FenetreFond::copier_maillage(terrain, centre, DEMI_FENETRE_M));
    let f = Arc::clone(&fenetre);
    sol.0 = Box::new(SolHauteur {
        hauteur: move |x, z| f.hauteur(x, z),
        adherence: 1.0,
    });
    conduite.fenetre = Some(fenetre);
}

#[allow(clippy::too_many_arguments)]
fn basculer(
    mut commands: Commands,
    touches: Res<ButtonInput<KeyCode>>,
    zone: Res<ZoneVues>,
    assets: Res<AssetServer>,
    mut fixe: ResMut<Time<Fixed>>,
    mut sol: ResMut<SolVehicules>,
    mut conduite: ResMut<Conduite>,
    mut edition: ResMut<Edition>,
    mut projet: ResMut<Projet>,
    mut orbite: ResMut<Orbite>,
) {
    let ctrl = touches.pressed(KeyCode::ControlLeft) || touches.pressed(KeyCode::ControlRight);
    if !zone.clavier_ui
        && !ctrl
        && (touches.just_pressed(KeyCode::KeyV)
            || (edition.conduite && touches.just_pressed(KeyCode::Escape)))
    {
        edition.conduite = !edition.conduite;
    }
    // Entrée.
    if edition.conduite && !conduite.active {
        if edition.promenade || edition.navigation {
            edition.conduite = false;
            projet.echec("Conduite : quittez d'abord la promenade (P) ou la navigation (N).");
            return;
        }
        let modele = chemin_modele();
        if !modele.is_file() {
            edition.conduite = false;
            projet.echec(format!(
                "Conduite : modèle introuvable ({}). Donnez-le avec MCF_MODELE=chemin/vers/modele.glb.",
                modele.display()
            ));
            return;
        }
        let fiche = match fiche(&modele) {
            Ok(f) => Arc::new(f),
            Err(e) => {
                edition.conduite = false;
                projet.echec(format!("Conduite : {e}"));
                return;
            }
        };
        let depart = super::depart::prendre(&mut edition, &orbite);
        let centre = depart.xz();
        if !projet.carte.manifeste.contient(depart.position) {
            edition.conduite = false;
            projet
                .echec("Conduite : visez un point de la carte (souris, ou clic droit → « Conduire d'ici »).");
            return;
        }
        donner_sol(&mut conduite, &mut projet, centre, &mut sol);
        let Some(fenetre) = conduite.fenetre.clone() else {
            return;
        };
        let origine = centre.extend(fenetre.hauteur(centre.x, centre.y) + POSE_M).xzy();
        // L'avant du véhicule (−Z) tourné vers le cap du départ ; la caméra se place derrière lui.
        let rotation = Quat::from_rotation_y(depart.cap);
        orbite.lacet = depart.cap;
        let fichier = modele
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let nom = fiche.nom.clone();
        let e = commands
            .spawn((
                Name::new(nom.clone()),
                VoitureEssai,
                VehiculeSimule::nouveau(fiche, origine, rotation),
                PiloteLocal,
                VehiculeAuto,
                WorldAssetRoot(
                    assets.load(GltfAssetLabel::Scene(0).from_asset(format!("{SOURCE}://{fichier}"))),
                ),
                Transform::from_translation(origine).with_rotation(rotation),
                Visibility::default(),
            ))
            .id();
        conduite.voiture = Some(e);
        conduite.active = true;
        conduite.pas_avant = Some(fixe.timestep());
        fixe.set_timestep_hz(FREQUENCE_HZ);
        conduite.camera_avant = Some((orbite.distance, orbite.tangage, orbite.elevation));
        orbite.cible = origine;
        orbite.distance = 9.0;
        orbite.tangage = 0.22;
        orbite.elevation = 1.0;
        edition.disposition = Disposition::Perspective;
        projet.info(format!(
            "Conduite ({nom}) : Z / S gaz et frein, Q / D direction, Espace frein à main, R remettre sur les roues, \
             V ou Échap pour sortir. Pas de collisions avec les bâtiments."
        ));
    }
    // Sortie.
    if !edition.conduite && conduite.active {
        conduite.active = false;
        if let Some(e) = conduite.voiture.take() {
            commands.entity(e).try_despawn();
        }
        if let Some(pas) = conduite.pas_avant.take() {
            fixe.set_timestep(pas);
        }
        if let Some((d, t, e)) = conduite.camera_avant.take() {
            orbite.distance = d;
            orbite.tangage = t;
            orbite.elevation = e;
        }
        conduite.fenetre = None;
        *sol = SolVehicules::default();
        projet.info("Conduite terminée.");
    }
}

/// Recopie le terrain quand le véhicule approche du bord de sa fenêtre.
fn sol(
    mut conduite: ResMut<Conduite>,
    mut projet: ResMut<Projet>,
    mut sol: ResMut<SolVehicules>,
    voitures: Query<&VehiculeSimule, With<VoitureEssai>>,
) {
    let Some(Ok(v)) = conduite.voiture.map(|e| voitures.get(e)) else {
        return;
    };
    let p = v.0.origine().xz();
    if conduite.fenetre.as_ref().is_some_and(|f| f.couvre(p, MARGE_M)) {
        return;
    }
    // Lire les dérivés ne modifie pas le projet (pas de recalcul de la scène).
    donner_sol(&mut conduite, projet.bypass_change_detection(), p, &mut sol);
}

/// R : remettre sur les roues ; H : aides oui / non.
fn reglages(
    touches: Res<ButtonInput<KeyCode>>,
    zone: Res<ZoneVues>,
    conduite: Res<Conduite>,
    mut voitures: Query<(&mut VehiculeSimule, &mut Preferences), With<VoitureEssai>>,
) {
    if zone.clavier_ui {
        return;
    }
    let (Some(e), Some(fenetre)) = (conduite.voiture, &conduite.fenetre) else {
        return;
    };
    let Ok((mut v, mut prefs)) = voitures.get_mut(e) else {
        return;
    };
    if touches.just_pressed(KeyCode::KeyH) {
        let actives = !prefs.aides.abs;
        prefs.aides.abs = actives;
        prefs.aides.antipatinage = actives;
    }
    if touches.just_pressed(KeyCode::KeyR) {
        let o = v.0.origine();
        let cap = v.0.avant();
        let lacet = ops::atan2(-cap.x, -cap.z);
        let fiche = Arc::clone(&v.0.fiche);
        let ancien = v.0.transmission.clone();
        v.0 = Vehicule::nouveau(
            fiche,
            Vec3::new(o.x, fenetre.hauteur(o.x, o.z) + POSE_M, o.z),
            Quat::from_rotation_y(lacet),
        );
        v.0.transmission.rapport = ancien.rapport.max(1);
        v.0.transmission.rapport_vise = v.0.transmission.rapport;
    }
}

/// La caméra suit le véhicule et revient derrière lui (sauf pendant que l'on tourne autour au clic droit).
fn suivre(
    temps: Res<Time>,
    boutons: Res<ButtonInput<MouseButton>>,
    conduite: Res<Conduite>,
    mut orbite: ResMut<Orbite>,
    voitures: Query<&VehiculeSimule, With<VoitureEssai>>,
) {
    let Some(Ok(v)) = conduite.voiture.map(|e| voitures.get(e)) else {
        return;
    };
    orbite.cible = v.0.origine();
    if boutons.pressed(MouseButton::Right) {
        return;
    }
    let avant = v.0.avant();
    if avant.xz().length_squared() < 1e-4 {
        return;
    }
    // Lacet de la caméra placée derrière le véhicule (même convention que `Quat::from_rotation_y`).
    let voulu = ops::atan2(-avant.x, -avant.z);
    let ecart = (voulu - orbite.lacet + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    orbite.lacet += ecart * (temps.delta_secs() * 3.0).min(1.0);
}

/// Tableau de bord du véhicule conduit.
pub fn tableau(
    mut contexts: EguiContexts,
    mut volume: ResMut<mcf_core::son_mobilite::VolumeMobilite>,
    conduite: Res<Conduite>,
    zone: Res<ZoneVues>,
    voitures: Query<(&VehiculeSimule, &Preferences), With<VoitureEssai>>,
) -> Result {
    let Some(Ok((v, prefs))) = conduite.voiture.map(|e| voitures.get(e)) else {
        return Ok(());
    };
    let t = &v.0.transmission;
    let rapport = match t.rapport_vise {
        -1 => "R".to_owned(),
        0 => "N".to_owned(),
        r => format!("{r}"),
    };
    let ctx = contexts.ctx_mut()?;
    egui::Window::new("🚗 Conduite")
        .default_pos(egui::pos2(zone.rect.min.x + 12.0, zone.rect.min.y + 12.0))
        .resizable(false)
        .collapsible(true)
        .show(ctx, |ui| {
            ui.strong(&v.0.fiche.nom);
            ui.add(egui::Slider::new(&mut volume.0, 0.0..=1.0).text("Volume du véhicule"));
            ui.label(
                egui::RichText::new(format!("{:.0} km/h", v.0.vitesse_avant() * 3.6))
                    .size(22.0)
                    .strong(),
            );
            ui.monospace(format!(
                "rapport {rapport} ({}) · {:.0} tr/min · aides {}",
                if prefs.boite == ModeBoite::Auto {
                    "auto"
                } else {
                    "manuelle"
                },
                t.tr_min(),
                if prefs.aides.abs { "oui" } else { "non" },
            ));
            ui.label(
                egui::RichText::new(
                    "Z / S gaz, frein · Q / D direction · Espace frein à main · B boîte · A / E rapports · L phares · \
                     R remettre sur les roues · H aides · V ou Échap : sortir",
                )
                .small()
                .weak(),
            );
        });
    Ok(())
}
