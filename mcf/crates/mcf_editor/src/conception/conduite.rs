//! Conduite dans la Carte (`mcf_vehicule`) : essayer la carte au volant, avant son intégration au jeu.
//!
//! V (ou le bouton « 🚗 Conduire ») pose le véhicule de test au point sous la souris (sinon là où regarde la caméra
//! 3D), tourné vers ce que regarde la caméra, et en donne le volant ; clic droit → « Conduire d'ici » choisit le
//! point exact, marqué au sol (module `depart`) ; la caméra le suit, vues au choix avec C (module `vues_conduite`). V ou Échap pour revenir à
//! l'édition (le véhicule est retiré).
//!
//! Commandes : celles de `mcf_vehicule::entree`, clavier ou manette (Z / S gaz et frein, Q / D direction, Espace frein
//! à main, B boîte auto / manuelle, A / E rapports, 1 2 3 clignotants et détresse, L phares) ; propres à l'éditeur :
//! R remet le véhicule sur ses roues, H aides (ABS, antipatinage) oui / non, J air chaud au-dessus du capot oui / non. Pendant la conduite, les raccourcis de
//! l'éditeur sont coupés (1 à 9 changeraient d'étape, R tournerait les bâtiments sélectionnés).
//!
//! Modèle : `MCF_MODELE=chemin/vers/modele.glb`, sinon l'Aurex S9-R de Remember This Life (véhicule de test, décision
//! D-021 du jeu) ; lu par la source d'assets `vehicule://` (lecture seule, dossier du modèle), déclarée avant
//! `AssetPlugin` par [`declarer_source`]. Fiche : `MCF_FICHE`, sinon `<modèle>.vehicule.json` voisine, sinon la
//! berline de référence ; une fiche invalide refuse la conduite avec l'erreur.
//!
//! Sol : un `mcf_monde::Monde` construit à l'entrée en conduite (terrain final partagé avec la carte, sans copie),
//! hauteur du maillage affiché, adhérence selon la route et la peinture du sol. Les portes animées bloquent la
//! caisse dans leur pose à la prise du volant. Les autres murs et le décor restent traversables dans cet aperçu.
//!
//! Effets (`mcf_vehicule::effets`, particules de `mcf_ambiance`) : fumée de burn, moteur chaud (fumée sous le capot,
//! air qui tremble au-dessus), poussière couleur du sol derrière les roues selon la nature du sol de la carte
//! ([`surface_effets`]) et la vitesse ; vent de la météo.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bevy::{
    asset::io::{AssetSourceBuilder, file::FileAssetReader},
    math::ops,
    pbr::ScreenSpaceTransmission,
    prelude::*,
};
use bevy_egui::{EguiContexts, egui};
use mcf_ambiance::particules::{ReserveParticules, VentParticules};
use mcf_vehicule::{
    EffetsVehicule, Fiche, McfVehiculeEffetsPlugin, McfVehiculeEntreesPlugin, McfVehiculePlugin,
    McfVehiculeRenduPlugin, ModeBoite, PiloteLocal, Preferences, ReglagesEffetsVehicule, SimulationVehicules,
    SolEffets, SolVehicules, SurfaceEffets, Vehicule, VehiculeAuto, VehiculeSimule,
    fiche::{BERLINE, fiche_du_modele},
};

use mcf_monde::{Monde, NatureSol, SolMonde};

use super::{Disposition, Edition, Projet, ZoneVues, camera::Orbite};

/// Source d'assets du modèle conduit.
const SOURCE: &str = "vehicule";
/// Modèle par défaut (hors du dépôt moteur : lu par son chemin, jamais copié).
const MODELE_DEFAUT: &str = "G:/MCF-Remember-this-life/assets/vehicules/aurex_s9r/aurex_s9r.glb";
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
            McfVehiculeEffetsPlugin,
        ))
        .configure_sets(FixedUpdate, SimulationVehicules.in_set(crate::moteur::CARTE))
        .init_resource::<Conduite>();
        super::vues_conduite::configurer(app);
        app.add_systems(
            Update,
            (
                basculer,
                reglages,
                vent,
                transmission,
                couches_phares,
                adapter_phares,
            )
                .chain()
                .in_set(crate::moteur::CARTE),
        );
    }
}

/// Compenser localement l’exposition plein jour sans surexposer le paysage à la sortie.
fn adapter_phares(
    conduite: Res<Conduite>,
    cameras: Query<(&super::camera::Vue, &bevy::camera::Exposure)>,
    mut voitures: Query<(&VehiculeSimule, &mut mcf_vehicule::rendu::GainPhares)>,
) {
    let Some(monde) = conduite.monde() else { return };
    let Some((_, exposition)) = cameras
        .iter()
        .find(|(vue, _)| **vue == super::camera::Vue::Perspective)
    else {
        return;
    };
    for (v, mut gain) in &mut voitures {
        let o = v.0.origine().as_dvec3();
        let profondeur = monde.hauteur([o.x, o.z]) - o.y;
        let facteur = if profondeur > 0.
            && monde
                .sol_sous([o.x, o.y + 1., o.z], 3.)
                .is_some_and(|sol| matches!(sol.source, mcf_monde::SourceSol::Grotte(_)))
        {
            (profondeur as f32 / 6.).clamp(0., 1.)
        } else {
            0.
        };
        gain.0 = bevy::math::ops::exp2((exposition.ev100 - 7.).clamp(0., 8.) * facteur);
    }
}

fn couches_phares(mut commandes: Commands, phares: Query<Entity, Added<mcf_vehicule::rendu::PhareLumiere>>) {
    for e in &phares {
        commandes
            .entity(e)
            .insert(bevy::camera::visibility::RenderLayers::from_layers(&[
                0,
                super::COUCHE_3D,
            ]));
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
    /// Monde donné à la physique (sol).
    monde: Option<Arc<Monde>>,
}

impl Conduite {
    /// Monde de la conduite en cours (sol, nature du sol), pour le son et les effets.
    pub fn monde(&self) -> Option<&Monde> {
        self.monde.as_deref()
    }

    /// Véhicule posé, s'il y en a un.
    pub fn voiture(&self) -> Option<Entity> {
        self.voiture
    }
}

/// Fiche du modèle, ou l'erreur à afficher.
fn fiche(modele: &std::path::Path) -> Result<Fiche, String> {
    let force = std::env::var_os("MCF_FICHE").map(PathBuf::from);
    match fiche_du_modele(modele, force.as_deref())? {
        Some((_, f)) => Ok(f),
        None => Fiche::lire(BERLINE.as_bytes()).map_err(|e| e.to_string()),
    }
}

/// Construit le monde de la carte et le donne à la physique et aux effets.
fn donner_sol(
    promenade: &super::promenade::Promenade,
    conduite: &mut Conduite,
    projet: &mut Projet,
    sol: &mut SolVehicules,
    effets: &mut SolEffets,
) -> Result<(), String> {
    let mut options = mcf_monde::Options::default();
    options.racine_modeles = Some(super::modeles::dossier());
    let monde = Arc::new(Monde::depuis_carte(&mut projet.carte, &options).map_err(|e| e.to_string())?);
    let sol_monde = SolMonde::new(Arc::clone(&monde));
    let mouillage = sol_monde.mouillage;
    let revision = projet.carte.revisions.batiments;
    sol.0 = Box::new(sol_monde.avec_portes(|p| promenade.ouverture_porte(revision, &p.id)));
    let pour_effets = Arc::clone(&monde);
    effets.0 =
        Box::new(move |x, z| surface_effets(pour_effets.nature_sol([f64::from(x), f64::from(z)]), mouillage));
    conduite.monde = Some(monde);
    Ok(())
}

/// Sol vu par les effets des roues, selon la nature du sol de la carte et le mouillage (0 sec, 1 détrempé).
/// Couleurs : albédo linéaire de la poussière (plus clair que le sol, les grains fins diffusent). Boue : ni
/// poussière ni fumée (projections de boue : pas encore faites). À déplacer dans `mcf_monde` quand le jeu en aura
/// besoin (même correspondance pour tous).
pub fn surface_effets(nature: NatureSol, mouillage: f32) -> SurfaceEffets {
    let mouillage = if mouillage.is_finite() {
        mouillage.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let poussiere = |couleur: [f32; 3], quantite: f32| {
        if mouillage > 0.2 {
            // Terre mouillée : ni poussière ni gerbe (projections de boue : pas encore faites).
            SurfaceEffets::Poussiere {
                couleur,
                quantite: 0.0,
            }
        } else {
            SurfaceEffets::Poussiere { couleur, quantite }
        }
    };
    match nature {
        NatureSol::Terre => poussiere([0.30, 0.23, 0.16], 1.0),
        NatureSol::Sable => poussiere([0.50, 0.42, 0.30], 1.0),
        NatureSol::Gravier => poussiere([0.38, 0.36, 0.33], 0.8),
        // Herbe sèche : peu de poussière, terre claire et paille.
        NatureSol::Herbe => poussiere([0.33, 0.30, 0.20], 0.35),
        NatureSol::Boue => SurfaceEffets::Poussiere {
            couleur: [0.2, 0.15, 0.1],
            quantite: 0.0,
        },
        NatureSol::EauPeuProfonde => SurfaceEffets::Eau { quantite: 1.0 },
        _ if mouillage > 0.2 => SurfaceEffets::Eau { quantite: mouillage },
        _ => SurfaceEffets::Dure,
    }
}

/// La vue 3D reçoit la texture de transmission d'écran (l'air chaud au-dessus du capot la relit). Coût nul tant
/// qu'aucun matériau transmissif n'est visible (Bevy ne copie l'image que s'il y en a un).
fn transmission(
    mut commands: Commands,
    cameras: Query<(Entity, &super::camera::Vue), (With<Camera3d>, Without<ScreenSpaceTransmission>)>,
) {
    for (e, vue) in &cameras {
        if *vue == super::camera::Vue::Perspective {
            commands.entity(e).insert(ScreenSpaceTransmission::default());
        }
    }
}

/// Vent de la météo pour les particules.
fn vent(meteo: Option<Res<mcf_meteo::EtatMeteo>>, mut vent: ResMut<VentParticules>) {
    let v = meteo.map_or(Vec3::ZERO, |m| m.vent());
    if vent.0 != v {
        vent.0 = v;
    }
}

/// Hauteur du sol affiché en (x, z).
fn hauteur(monde: &Monde, x: f32, z: f32) -> f32 {
    monde.hauteur([f64::from(x), f64::from(z)]) as f32
}

#[allow(clippy::too_many_arguments)]
pub(super) fn basculer(
    promenade: Res<super::promenade::Promenade>,
    mut commands: Commands,
    touches: Res<ButtonInput<KeyCode>>,
    zone: Res<ZoneVues>,
    assets: Res<AssetServer>,
    mut fixe: ResMut<Time<Fixed>>,
    mut sol: ResMut<SolVehicules>,
    mut sol_effets: ResMut<SolEffets>,
    mut particules: ResMut<ReserveParticules>,
    mut conduite: ResMut<Conduite>,
    mut edition: ResMut<Edition>,
    mut projet: ResMut<Projet>,
    mut orbite: ResMut<Orbite>,
) {
    let ctrl = touches.pressed(KeyCode::ControlLeft) || touches.pressed(KeyCode::ControlRight);
    let maj = touches.pressed(KeyCode::ShiftLeft) || touches.pressed(KeyCode::ShiftRight);
    if !zone.clavier_ui
        && !ctrl
        && (touches.just_pressed(KeyCode::KeyV)
            || (edition.conduite && touches.just_pressed(KeyCode::Escape)))
    {
        // Maj + V : hélicoptère (module `pilotage`, même état `conduite`).
        if !edition.conduite {
            edition.vol = maj;
        }
        edition.conduite = !edition.conduite;
    }
    // Entrée (le pilotage d'un hélicoptère est géré par `pilotage`).
    if edition.conduite && !edition.vol && !conduite.active {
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
        if let Err(e) = donner_sol(&promenade, &mut conduite, &mut projet, &mut sol, &mut sol_effets) {
            edition.conduite = false;
            projet.echec(format!("Conduite : {e}"));
            return;
        }
        let Some(monde) = conduite.monde.clone() else {
            return;
        };
        let origine = centre.extend(hauteur(&monde, centre.x, centre.y) + POSE_M).xzy();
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
                mcf_vehicule::rendu::GainPhares(1.),
                VehiculeSimule::nouveau(fiche, origine, rotation),
                PiloteLocal,
                VehiculeAuto,
                mcf_vehicule::EtatSurface::default(),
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
             C vues, V ou Échap pour sortir. Pas de collisions avec les bâtiments."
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
        conduite.monde = None;
        *sol = SolVehicules::default();
        *sol_effets = SolEffets::default();
        particules.vider();
        projet.info("Conduite terminée.");
    }
}

/// R : remettre sur les roues ; H : aides oui / non ; J : air chaud oui / non.
fn reglages(
    touches: Res<ButtonInput<KeyCode>>,
    zone: Res<ZoneVues>,
    conduite: Res<Conduite>,
    mut effets: ResMut<ReglagesEffetsVehicule>,
    mut voitures: Query<(&mut VehiculeSimule, &mut Preferences), With<VoitureEssai>>,
) {
    if zone.clavier_ui {
        return;
    }
    let (Some(e), Some(monde)) = (conduite.voiture, &conduite.monde) else {
        return;
    };
    let Ok((mut v, mut prefs)) = voitures.get_mut(e) else {
        return;
    };
    if touches.just_pressed(KeyCode::KeyJ) {
        effets.chaleur = !effets.chaleur;
    }
    if touches.just_pressed(KeyCode::KeyH) {
        let actives = !prefs.aides.abs;
        prefs.aides.abs = actives;
        prefs.aides.antipatinage = actives;
    }
    if touches.just_pressed(KeyCode::KeyR) {
        let o = v.0.origine();
        let sol = monde
            .sol_sous([o.x as f64, o.y as f64 + 1., o.z as f64], 5.)
            .filter(|s| matches!(s.source, mcf_monde::SourceSol::Grotte(_)))
            .map_or_else(|| hauteur(monde, o.x, o.z), |s| s.y as f32);
        let cap = v.0.avant();
        let lacet = ops::atan2(-cap.x, -cap.z);
        let fiche = Arc::clone(&v.0.fiche);
        let ancien = v.0.transmission.clone();
        v.0 = Vehicule::nouveau(
            fiche,
            Vec3::new(o.x, sol + POSE_M, o.z),
            Quat::from_rotation_y(lacet),
        );
        v.0.transmission.rapport = ancien.rapport.max(1);
        v.0.transmission.rapport_vise = v.0.transmission.rapport;
    }
}

/// Roues motrices d'un véhicule à deux essieux (essieu 0 = avant).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Entrainement {
    Traction,
    Propulsion,
    /// Part du couple sur l'essieu avant, ]0, 1[.
    QuatreRoues(f32),
}

/// Part avant proposée au passage en 4 roues motrices (celle de la démo : 40 / 60).
const PART_AVANT_4RM: f32 = 0.4;

impl Entrainement {
    /// Entraînement de la fiche, `None` si elle n'a pas exactement deux essieux.
    fn de(fiche: &Fiche) -> Option<Self> {
        let [avant, arriere] = fiche.essieux.as_slice() else {
            return None;
        };
        Some(match (avant.moteur, arriere.moteur) {
            (true, false) => Self::Traction,
            (false, true) => Self::Propulsion,
            _ => Self::QuatreRoues(fiche.part_couple(0)),
        })
    }

    fn parts(self) -> [f32; 2] {
        match self {
            Self::Traction => [1.0, 0.0],
            Self::Propulsion => [0.0, 1.0],
            Self::QuatreRoues(avant) => [avant, 1.0 - avant],
        }
    }
}

/// Choix des roues motrices (traction, propulsion, 4 roues motrices et répartition). Renvoie les parts du couple
/// par essieu quand l'utilisateur change le choix.
fn choisir_entrainement(ui: &mut egui::Ui, fiche: &Fiche) -> Option<[f32; 2]> {
    let Some(actuel) = Entrainement::de(fiche) else {
        ui.weak(format!(
            "Roues motrices : réglées par la fiche ({} essieux)",
            fiche.essieux.len()
        ));
        return None;
    };
    let mut voulu = actuel;
    ui.horizontal(|ui| {
        ui.label("Roues motrices :");
        if ui
            .selectable_label(actuel == Entrainement::Traction, "Traction")
            .clicked()
        {
            voulu = Entrainement::Traction;
        }
        if ui
            .selectable_label(actuel == Entrainement::Propulsion, "Propulsion")
            .clicked()
        {
            voulu = Entrainement::Propulsion;
        }
        let quatre = matches!(actuel, Entrainement::QuatreRoues(_));
        if ui.selectable_label(quatre, "4 roues motrices").clicked() && !quatre {
            voulu = Entrainement::QuatreRoues(PART_AVANT_4RM);
        }
    });
    if let Entrainement::QuatreRoues(avant) = actuel {
        let mut pourcent = (avant * 100.0).round();
        let curseur = crate::theme::curseur_options(
            ui,
            "Répartition",
            &mut pourcent,
            10.0..=90.0,
            "% avant",
            crate::theme::OptionsCurseur {
                pas: Some(5.0),
                decimales: Some(0),
                ..Default::default()
            },
        )
        .on_hover_text("Part du couple envoyée à l'avant.");
        if curseur.changed() {
            // La saisie au clavier n'a pas le pas de la glissière : arrondi à 5 %.
            voulu = Entrainement::QuatreRoues((pourcent / 5.0).round() * 5.0 / 100.0);
        }
    }
    (voulu != actuel).then(|| voulu.parts())
}

/// Tableau de bord du véhicule conduit.
pub fn tableau(
    mut contexts: EguiContexts,
    mut volume: ResMut<mcf_core::son_mobilite::VolumeMobilite>,
    conduite: Res<Conduite>,
    zone: Res<ZoneVues>,
    mut effets: ResMut<ReglagesEffetsVehicule>,
    particules: Res<ReserveParticules>,
    mut voitures: Query<
        (
            &mut VehiculeSimule,
            &Preferences,
            Option<&EffetsVehicule>,
            &mut mcf_vehicule::EtatSurface,
        ),
        With<VoitureEssai>,
    >,
    mut erreur: Local<Option<String>>,
) -> Result {
    let Some(Ok((mut v, prefs, etat_effets, mut surface))) = conduite.voiture.map(|e| voitures.get_mut(e))
    else {
        *erreur = None;
        return Ok(());
    };
    let t = v.0.transmission.clone();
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
            crate::theme::curseur(ui, "Volume", &mut volume.0, 0.0..=1.0, "", false)
                .on_hover_text("Volume du véhicule.");
            // État de surface (E-15) : essai local, jamais envoyé à un serveur. N'écrit que si la valeur change
            // (sinon `Changed<EtatSurface>` serait vrai à chaque image).
            let (mut salete, mut usure) = (surface.salete, surface.usure);
            crate::theme::curseur(ui, "Saleté", &mut salete, 0.0..=1.0, "", false);
            crate::theme::curseur(ui, "Usure", &mut usure, 0.0..=1.0, "", false);
            if salete != surface.salete || usure != surface.usure {
                *surface = mcf_vehicule::EtatSurface { salete, usure }.bornee();
            }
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
            // Le choix vaut pour cette conduite : la suivante repart de la fiche du modèle.
            if let Some(parts) = choisir_entrainement(ui, &v.0.fiche) {
                *erreur = v.0.regler_transmission(&parts).err().map(|e| e.to_string());
            }
            if let Some(e) = erreur.as_deref() {
                ui.colored_label(egui::Color32::from_rgb(230, 90, 80), format!("Refusé : {e}"));
            }
            ui.horizontal(|ui| {
                ui.label("Effets :");
                ui.checkbox(&mut effets.fumee, "fumée");
                ui.checkbox(&mut effets.poussiere, "poussière");
                ui.checkbox(&mut effets.chaleur, "air chaud (J)");
            });
            ui.monospace(format!(
                "moteur {:.0} °C · particules {} / {}",
                etat_effets.map_or(0.0, |e| e.temperature_c),
                particules.len(),
                particules.plafond(),
            ));
            ui.label(
                egui::RichText::new(
                    "Z / S gaz, frein · Q / D direction · Espace frein à main · B boîte · A / E rapports · L phares · \
                     R remettre sur les roues · H aides · J air chaud · V ou Échap : sortir",
                )
                .small()
                .weak(),
            );
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn berline() -> Vehicule {
        let fiche = Fiche::lire(BERLINE.as_bytes()).expect("la berline de référence est valide");
        Vehicule::nouveau(Arc::new(fiche), Vec3::ZERO, Quat::IDENTITY)
    }

    #[test]
    fn poussiere_selon_le_sol() {
        assert_eq!(surface_effets(NatureSol::Asphalte, 0.0), SurfaceEffets::Dure);
        assert!(matches!(
            surface_effets(NatureSol::Terre, 0.0),
            SurfaceEffets::Poussiere { quantite, .. } if quantite == 1.0
        ));
        assert!(matches!(
            surface_effets(NatureSol::Terre, 1.0),
            SurfaceEffets::Poussiere { quantite, .. } if quantite == 0.0
        ));
        assert!(matches!(
            surface_effets(NatureSol::Asphalte, 0.8),
            SurfaceEffets::Eau { .. }
        ));
        assert!(matches!(
            surface_effets(NatureSol::EauPeuProfonde, 0.0),
            SurfaceEffets::Eau { .. }
        ));
        assert_eq!(surface_effets(NatureSol::Beton, f32::NAN), SurfaceEffets::Dure);
    }

    #[test]
    fn traction_propulsion_et_quatre_roues_a_chaud() {
        let mut v = berline();
        assert_eq!(Entrainement::de(&v.fiche), Some(Entrainement::Traction));
        for voulu in [
            Entrainement::Propulsion,
            Entrainement::QuatreRoues(0.4),
            Entrainement::QuatreRoues(0.25),
            Entrainement::Traction,
        ] {
            v.regler_transmission(&voulu.parts()).expect("fiche valide");
            assert_eq!(Entrainement::de(&v.fiche), Some(voulu));
        }
    }
}
