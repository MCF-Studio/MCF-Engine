//! Pilotage dans la Carte (`mcf_vol`) : essayer la carte en hélicoptère, avant son intégration au jeu.
//!
//! Maj + V (ou le bouton « 🚁 Piloter ») pose l'hélicoptère de test au point sous la souris (sinon là où regarde la
//! caméra 3D), tourné vers ce que regarde la caméra, rotor lancé, et en donne les commandes ; la caméra le suit
//! (clic droit : tourner autour, molette : distance). V ou Échap pour revenir à l'édition (l'appareil est retiré).
//! Le mode partage l'état `Edition::conduite` de la conduite (les raccourcis de l'éditeur sont coupés de la même
//! façon) ; `Edition::vol` dit que l'appareil est un hélicoptère.
//!
//! Commandes : celles de `mcf_vol::entree`, clavier ou manette (Maj / Ctrl collectif, Z / S tangage, Q / D roulis,
//! A / E palonnier, Tab niveau d'aide, T turbine, L phare, K feux) ; propre à l'éditeur : R repose l'appareil au
//! sol sous lui, rotor lancé.
//!
//! Modèle : `MCF_MODELE_VOL=chemin/vers/modele.glb`, sinon l'Aurex H-5 Sparrow de Remember This Life ; lu par la
//! source d'assets `aeronef://` (lecture seule, dossier du modèle), déclarée avant `AssetPlugin` par
//! [`declarer_source`]. Fiche : `<modèle>.vol.json` voisine, sinon celle du H-5 (`mcf_vol`) ; une fiche invalide
//! refuse le pilotage avec l'erreur.
//!
//! Sol : le `mcf_monde::Monde` de la carte (patins sur le terrain final). **Pas de collisions** avec le bâti, le
//! décor ni l'eau dans cette version (E-2 étape 2, E-5) ; pas de son. Rien ici n'écrit dans la carte.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bevy::{
    asset::io::{AssetSourceBuilder, file::FileAssetReader},
    math::ops,
    prelude::*,
};
use bevy_egui::{EguiContexts, egui};
use mcf_monde::{Monde, SolMonde};
use mcf_vehicule::SolVehicules;
use mcf_vol::{
    AppareilVol, CommandesVol, FeuxVol, FicheVol, McfVolPlugin, NiveauAide, SimulationVol,
    entree::{McfVolEntreesPlugin, PiloteLocalVol},
    rendu::{AppareilAuto, McfVolRenduPlugin},
};

use super::{Disposition, Edition, Projet, ZoneVues, camera::Orbite};

/// Source d'assets du modèle piloté.
const SOURCE: &str = "aeronef";
/// Modèle par défaut (hors du dépôt moteur : lu par son chemin, jamais copié).
const MODELE_DEFAUT: &str =
    "G:/MCF-Remember-this-life/assets/vehicules/aurex_h5_sparrow/aurex_h5_sparrow.glb";
/// Pas de la simulation pendant le pilotage (celui de la démo et des tests de ressenti).
const FREQUENCE_HZ: f64 = 120.0;
/// Hauteur des patins au-dessus du sol à la pose (m).
const POSE_M: f32 = 0.05;

/// Modèle piloté : `MCF_MODELE_VOL`, sinon [`MODELE_DEFAUT`].
fn chemin_modele() -> PathBuf {
    std::env::var_os("MCF_MODELE_VOL").map_or_else(|| PathBuf::from(MODELE_DEFAUT), PathBuf::from)
}

/// Déclare la source `aeronef://` (dossier du modèle). À appeler **avant** `DefaultPlugins` (`AssetPlugin`).
pub fn declarer_source(app: &mut App) {
    let modele = chemin_modele();
    let dossier = modele.parent().map_or_else(|| PathBuf::from("."), PathBuf::from);
    let dossier = std::path::absolute(&dossier).unwrap_or(dossier);
    app.register_asset_source(
        SOURCE,
        AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(dossier.clone()))),
    );
}

pub struct PilotagePlugin;

impl Plugin for PilotagePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((McfVolPlugin, McfVolRenduPlugin, McfVolEntreesPlugin))
            .configure_sets(FixedUpdate, SimulationVol.in_set(crate::moteur::CARTE))
            .init_resource::<Pilotage>()
            .add_systems(
                Update,
                (basculer, reglages, suivre)
                    .chain()
                    .after(super::conduite::basculer)
                    .in_set(crate::moteur::CARTE),
            );
    }
}

/// Appareil posé par l'éditeur.
#[derive(Component)]
pub struct HelicoEssai;

/// État du pilotage.
#[derive(Resource, Default)]
pub struct Pilotage {
    /// Appareil posé.
    appareil: Option<Entity>,
    /// Était actif à l'image précédente.
    active: bool,
    /// Caméra avant le pilotage (distance, tangage, élévation), rendue à la sortie.
    camera_avant: Option<(f32, f32, f32)>,
    /// Pas fixe avant le pilotage, rendu à la sortie.
    pas_avant: Option<Duration>,
    /// Monde donné à la physique (sol).
    monde: Option<Arc<Monde>>,
}

/// Fiche du modèle, ou l'erreur à afficher.
fn fiche(modele: &std::path::Path) -> Result<FicheVol, String> {
    match mcf_vol::fiche::fiche_du_modele(modele) {
        Ok(Some(f)) => Ok(f),
        Ok(None) => Ok(FicheVol::h5_sparrow()),
        Err(e) => Err(format!(
            "fiche {} : {e}",
            mcf_vol::fiche::chemin_fiche(modele).display()
        )),
    }
}

fn hauteur(monde: &Monde, x: f32, z: f32) -> f32 {
    monde.hauteur([f64::from(x), f64::from(z)]) as f32
}

/// Entrée et sortie du pilotage.
#[allow(clippy::too_many_arguments)]
fn basculer(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut fixe: ResMut<Time<Fixed>>,
    mut sol: ResMut<SolVehicules>,
    mut pilotage: ResMut<Pilotage>,
    mut edition: ResMut<Edition>,
    mut projet: ResMut<Projet>,
    mut orbite: ResMut<Orbite>,
) {
    // Entrée.
    if edition.conduite && edition.vol && !pilotage.active {
        let mut refuser = |edition: &mut Edition, projet: &mut Projet, message: String| {
            edition.conduite = false;
            edition.vol = false;
            projet.echec(message);
        };
        if edition.promenade || edition.navigation {
            refuser(
                &mut edition,
                &mut projet,
                "Pilotage : quittez d'abord la promenade (P) ou la navigation (N).".into(),
            );
            return;
        }
        let modele = chemin_modele();
        if !modele.is_file() {
            refuser(
                &mut edition,
                &mut projet,
                format!(
                    "Pilotage : modèle introuvable ({}). Donnez-le avec MCF_MODELE_VOL=chemin/vers/modele.glb.",
                    modele.display()
                ),
            );
            return;
        }
        let fiche = match fiche(&modele) {
            Ok(f) => Arc::new(f),
            Err(e) => {
                refuser(&mut edition, &mut projet, format!("Pilotage : {e}"));
                return;
            }
        };
        let depart = super::depart::prendre(&mut edition, &orbite);
        if !projet.carte.manifeste.contient(depart.position) {
            refuser(
                &mut edition,
                &mut projet,
                "Pilotage : visez un point de la carte (souris, ou clic droit → « Jouer d'ici »).".into(),
            );
            return;
        }
        let monde = match Monde::depuis_carte(&mut projet.carte, &mcf_monde::Options::default()) {
            Ok(m) => Arc::new(m),
            Err(e) => {
                refuser(&mut edition, &mut projet, format!("Pilotage : {e}"));
                return;
            }
        };
        sol.0 = Box::new(SolMonde::new(Arc::clone(&monde)));
        let centre = depart.xz();
        let origine = centre.extend(hauteur(&monde, centre.x, centre.y) + POSE_M).xzy();
        // L'avant de l'appareil (−Z) tourné vers le cap du départ ; la caméra se place derrière lui.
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
                HelicoEssai,
                AppareilVol::nouveau(fiche, origine, rotation, true),
                AppareilAuto,
                PiloteLocalVol,
                WorldAssetRoot(
                    assets.load(GltfAssetLabel::Scene(0).from_asset(format!("{SOURCE}://{fichier}"))),
                ),
                Transform::from_translation(origine).with_rotation(rotation),
                Visibility::default(),
            ))
            .id();
        pilotage.appareil = Some(e);
        pilotage.monde = Some(monde);
        pilotage.active = true;
        pilotage.pas_avant = Some(fixe.timestep());
        fixe.set_timestep_hz(FREQUENCE_HZ);
        pilotage.camera_avant = Some((orbite.distance, orbite.tangage, orbite.elevation));
        orbite.cible = origine;
        orbite.distance = 16.0;
        orbite.tangage = 0.25;
        orbite.elevation = 1.5;
        edition.disposition = Disposition::Perspective;
        projet.info(format!(
            "Pilotage ({nom}) : Maj / Ctrl collectif, Z / S tangage, Q / D roulis, A / E palonnier, Tab aide, \
             R reposer, V ou Échap pour sortir. Pas de collisions avec les bâtiments."
        ));
    }
    // Sortie.
    if !edition.conduite && pilotage.active {
        pilotage.active = false;
        edition.vol = false;
        if let Some(e) = pilotage.appareil.take() {
            commands.entity(e).try_despawn();
        }
        if let Some(pas) = pilotage.pas_avant.take() {
            fixe.set_timestep(pas);
        }
        if let Some((d, t, e)) = pilotage.camera_avant.take() {
            orbite.distance = d;
            orbite.tangage = t;
            orbite.elevation = e;
        }
        pilotage.monde = None;
        *sol = SolVehicules::default();
        projet.info("Pilotage terminé.");
    }
}

/// R : reposer l'appareil au sol sous lui, à plat, rotor lancé.
fn reglages(
    touches: Res<ButtonInput<KeyCode>>,
    zone: Res<ZoneVues>,
    pilotage: Res<Pilotage>,
    mut appareils: Query<(&mut AppareilVol, &mut CommandesVol), With<HelicoEssai>>,
) {
    if zone.clavier_ui || !touches.just_pressed(KeyCode::KeyR) {
        return;
    }
    let (Some(e), Some(monde)) = (pilotage.appareil, &pilotage.monde) else {
        return;
    };
    let Ok((mut a, mut c)) = appareils.get_mut(e) else {
        return;
    };
    let o = a.0.origine();
    let (avant, _) = mcf_vol::aides::repere_cap(a.0.corps.rotation);
    let lacet = ops::atan2(-avant.x, -avant.z);
    let fiche = Arc::clone(&a.0.fiche);
    a.0 = mcf_vol::Appareil::nouveau(
        fiche,
        Vec3::new(o.x, hauteur(monde, o.x, o.z) + POSE_M, o.z),
        Quat::from_rotation_y(lacet),
        true,
    );
    *c = CommandesVol {
        turbine: true,
        ..default()
    };
}

/// La caméra suit l'appareil et revient derrière lui (sauf pendant que l'on tourne autour au clic droit).
fn suivre(
    temps: Res<Time>,
    boutons: Res<ButtonInput<MouseButton>>,
    pilotage: Res<Pilotage>,
    mut orbite: ResMut<Orbite>,
    appareils: Query<&AppareilVol, With<HelicoEssai>>,
) {
    let Some(Ok(a)) = pilotage.appareil.map(|e| appareils.get(e)) else {
        return;
    };
    orbite.cible = a.0.origine();
    if boutons.pressed(MouseButton::Right) {
        return;
    }
    let (avant, _) = mcf_vol::aides::repere_cap(a.0.corps.rotation);
    // Lacet de la caméra placée derrière l'appareil (même convention que `Quat::from_rotation_y`).
    let voulu = ops::atan2(-avant.x, -avant.z);
    let ecart = (voulu - orbite.lacet + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    orbite.lacet += ecart * (temps.delta_secs() * 2.0).min(1.0);
}

/// Couple transmis au rotor en fraction du couple maximal (puissance maximale au régime nominal).
pub fn couple_relatif(puissance_w: f32, omega: f32, puissance_max_w: f32, omega_nominal: f32) -> f32 {
    if omega <= 1.0 || puissance_max_w <= 0.0 {
        return 0.0;
    }
    (puissance_w / omega) / (puissance_max_w / omega_nominal)
}

/// Tableau de bord : hauteur, altitude, vitesse air, vario, régime rotor, couple, aides, feux.
pub fn tableau(
    mut contexts: EguiContexts,
    pilotage: Res<Pilotage>,
    zone: Res<ZoneVues>,
    mut appareils: Query<(&AppareilVol, &mut CommandesVol, &mut NiveauAide, &mut FeuxVol), With<HelicoEssai>>,
) -> Result {
    let Some(Ok((a, mut c, mut niveau, mut feux))) = pilotage.appareil.map(|e| appareils.get_mut(e)) else {
        return Ok(());
    };
    let a = &a.0;
    let o = a.origine();
    let sol = pilotage.monde.as_deref().map_or(0.0, |m| hauteur(m, o.x, o.z));
    let m = &a.mesures;
    let couple = couple_relatif(
        m.puissance_turbine_w,
        a.omega_rotor,
        a.fiche.turbine.puissance_max_kw * 1000.0,
        a.fiche.omega_nominal(),
    );
    let ctx = contexts.ctx_mut()?;
    egui::Window::new("🚁 Pilotage")
        .default_pos(egui::pos2(zone.rect.min.x + 12.0, zone.rect.min.y + 12.0))
        .resizable(false)
        .collapsible(true)
        .show(ctx, |ui| {
            ui.strong(&a.fiche.nom);
            egui::Grid::new("tableau_vol").num_columns(2).show(ui, |ui| {
                let grand =
                    |ui: &mut egui::Ui, t: String| ui.label(egui::RichText::new(t).size(20.0).strong());
                ui.label("Vitesse air");
                grand(ui, format!("{:.0} km/h", m.vitesse_air_m_s * 3.6));
                ui.end_row();
                ui.label("Hauteur");
                grand(ui, format!("{:.1} m", o.y - sol));
                ui.end_row();
                ui.label("Altitude");
                ui.monospace(format!("{:.0} m", o.y));
                ui.end_row();
                ui.label("Vario");
                ui.monospace(format!("{:+.1} m/s", a.corps.vitesse.y));
                ui.end_row();
                ui.label("Régime rotor");
                ui.monospace(format!("{:.0} %", a.regime_relatif() * 100.0));
                ui.end_row();
                ui.label("Couple");
                let texte = format!("{:.0} %", couple * 100.0);
                if couple > 1.0 {
                    ui.colored_label(egui::Color32::from_rgb(230, 90, 80), texte);
                } else {
                    ui.monospace(texte);
                }
                ui.end_row();
                ui.label("Collectif");
                ui.monospace(format!("{:.2}", m.pilotage.collectif));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.label("Aide :");
                for n in [
                    NiveauAide::Assiste,
                    NiveauAide::Intermediaire,
                    NiveauAide::Realiste,
                ] {
                    if ui.selectable_label(*niveau == n, n.nom()).clicked() {
                        *niveau = n;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut c.turbine, "turbine (T)");
                ui.checkbox(&mut feux.phare, "phare (L)");
                if ui.checkbox(&mut feux.navigation, "feux (K)").changed() {
                    feux.anticollision = feux.navigation;
                }
            });
            if m.contacts > 0 {
                ui.label(format!("au sol ({} contacts)", m.contacts));
            }
            ui.label(
                egui::RichText::new(
                    "Maj / Ctrl collectif · Z / S tangage · Q / D roulis · A / E palonnier · Tab aide · \
                     R reposer · V ou Échap : sortir",
                )
                .small()
                .weak(),
            );
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::couple_relatif;

    #[test]
    fn couple_au_regime_nominal() {
        // Pleine puissance au régime nominal = 100 % ; même puissance à 80 % du régime = 125 %.
        assert!((couple_relatif(340_000.0, 40.0, 340_000.0, 40.0) - 1.0).abs() < 1e-6);
        assert!((couple_relatif(340_000.0, 32.0, 340_000.0, 40.0) - 1.25).abs() < 1e-6);
        assert_eq!(couple_relatif(1000.0, 0.0, 340_000.0, 40.0), 0.0);
    }
}
