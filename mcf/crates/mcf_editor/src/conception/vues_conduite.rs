//! Vues de caméra en conduite et en vol, par le module partagé `mcf_core::vues` (spec `mcf/docs/camera-vues.md`).
//!
//! C : vue suivante (1re personne, 3e personne proche / moyenne / éloignée, libre). Clic droit maintenu dans la vue
//! 3D : tourner le regard ; molette : distance fine. Vue libre : la caméra reste où elle est quand le véhicule part ;
//! clic droit maintenu + Z Q S D pour la déplacer, A / E pour monter / descendre, Maj = vite. Pendant ce déplacement,
//! ces touches vont à la caméra : les commandes du véhicule sont mises au neutre. Sans clic droit, le curseur reste
//! libre pour les curseurs du tableau.

use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    prelude::*,
    window::PrimaryWindow,
};
use mcf_core::vues::{Contexte, EntreesVue, EtatVues, Gabarit, Obstacle, PoseCible, Vue};
use mcf_monde::Monde;
use mcf_vehicule::{Commandes, EntreesConduite, VehiculeSimule};
use mcf_vol::{AppareilVol, CommandesVol, entree::EntreesVol};

use super::camera::{Orbite, Vue as VueEditeur, molette, vue_sous};
use super::conduite::{Conduite, VoitureEssai};
use super::pilotage::{HelicoEssai, Pilotage};
use super::{Edition, Projet, ZoneVues};

/// Radians par pixel de souris.
const SENSIBILITE: f32 = 0.004;
/// Gabarit d'un hélicoptère : largeur et hauteur du fuselage (m) ; longueur = diamètre du rotor.
const FUSELAGE_HELICO: (f32, f32) = (2.0, 3.0);

/// Vues de la conduite et du vol.
#[derive(Resource)]
pub struct VuesConduite {
    etat: EtatVues,
    /// Pose imposée à la caméra 3D (conduite ou vol en cours), lue par `camera::appliquer`.
    pub pose: Option<Transform>,
    /// Véhicule ou appareil suivi.
    suivi: Option<Entity>,
}

impl Default for VuesConduite {
    fn default() -> Self {
        let mut etat = EtatVues::nouveau(Contexte::Vehicule);
        // Éditeur : la vue libre sert aux vidéos d'Aroun (spec, « Modèle de permissions »).
        etat.libre_autorisee = true;
        Self {
            etat,
            pose: None,
            suivi: None,
        }
    }
}

/// Sol de la carte (pas encore de collisions avec le bâti dans la conduite de l'éditeur).
struct SolCarte<'a>(&'a Monde);

impl Obstacle for SolCarte<'_> {
    fn lancer(&self, _de: Vec3, _vers: Vec3) -> Option<f32> {
        None
    }
    fn hauteur_sol(&self, x: f32, z: f32) -> Option<f32> {
        Some(self.0.hauteur([f64::from(x), f64::from(z)]) as f32)
    }
}

/// Cible suivie : véhicule terrestre ou hélicoptère.
fn cible(
    conduite: &Conduite,
    pilotage: &Pilotage,
    voitures: &Query<&VehiculeSimule, With<VoitureEssai>>,
    helicos: &Query<&AppareilVol, With<HelicoEssai>>,
) -> Option<(Entity, Contexte, PoseCible)> {
    if let Some((e, Ok(v))) = conduite.voiture().map(|e| (e, voitures.get(e))) {
        let d = v.0.fiche.dimensions_m;
        let pose = PoseCible {
            position: v.0.origine(),
            rotation: v.0.rotation,
            gabarit: Gabarit::Vehicule {
                dimensions: Vec3::new(d[0], d[1], d[2]),
                // Les positions des sockets ne sont pas encore gardées par la fiche : siège déduit des dimensions.
                siege: None,
            },
        };
        return Some((e, Contexte::Vehicule, pose));
    }
    if let Some((e, Ok(a))) = pilotage.appareil().map(|e| (e, helicos.get(e))) {
        let pose = PoseCible {
            position: a.0.origine(),
            rotation: a.0.corps.rotation,
            gabarit: Gabarit::Vehicule {
                dimensions: Vec3::new(
                    FUSELAGE_HELICO.0,
                    FUSELAGE_HELICO.1,
                    2.0 * a.0.fiche.rotor.rayon_m,
                ),
                siege: None,
            },
        };
        return Some((e, Contexte::Vol, pose));
    }
    None
}

/// Entrées, vue suivante, pose de la caméra ; commandes au neutre pendant le déplacement de la vue libre.
#[allow(clippy::too_many_arguments)]
pub(super) fn piloter(
    temps: Res<Time>,
    window: Single<&Window, With<PrimaryWindow>>,
    touches: Res<ButtonInput<KeyCode>>,
    boutons: Res<ButtonInput<MouseButton>>,
    mouvement: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    zone: Res<ZoneVues>,
    edition: Res<Edition>,
    conduite: Res<Conduite>,
    pilotage: Res<Pilotage>,
    mut projet: ResMut<Projet>,
    mut orbite: ResMut<Orbite>,
    mut vues: ResMut<VuesConduite>,
    voitures: Query<&VehiculeSimule, With<VoitureEssai>>,
    helicos: Query<&AppareilVol, With<HelicoEssai>>,
    mut commandes: Query<&mut Commandes, With<VoitureEssai>>,
    mut commandes_vol: Query<&mut CommandesVol, With<HelicoEssai>>,
) {
    let Some((entite, contexte, pose)) = cible(&conduite, &pilotage, &voitures, &helicos) else {
        vues.pose = None;
        vues.suivi = None;
        return;
    };
    let vues = &mut *vues;
    vues.etat.changer_contexte(contexte);
    if vues.suivi != Some(entite) {
        vues.suivi = Some(entite);
        vues.etat.recadrer();
    }
    let ctrl = touches.pressed(KeyCode::ControlLeft) || touches.pressed(KeyCode::ControlRight);
    if !zone.clavier_ui && !ctrl && touches.just_pressed(KeyCode::KeyC) {
        vues.etat.vue_suivante();
        projet.info(format!("Vue : {} (C pour changer).", vues.etat.vue().nom()));
    }
    let survole = window
        .cursor_position()
        .is_some_and(|c| vue_sous(c, &zone, edition.disposition) == Some(VueEditeur::Perspective));
    let tourne = survole && boutons.pressed(MouseButton::Right);
    let mut entrees = EntreesVue::default();
    if tourne {
        entrees.regard = -mouvement.delta * SENSIBILITE;
    }
    if survole {
        entrees.molette = molette(&scroll);
    }
    let libre = vues.etat.vue() == Vue::Libre;
    if libre && tourne && !zone.clavier_ui {
        let axe = |plus: KeyCode, moins: KeyCode| touches.pressed(plus) as i32 as f32 - touches.pressed(moins) as i32 as f32;
        entrees.deplacement = Vec3::new(
            axe(KeyCode::KeyD, KeyCode::KeyA),
            // AZERTY : A (touche physique Q) monte, E descend, comme la caméra libre de l'édition.
            axe(KeyCode::KeyQ, KeyCode::KeyE),
            axe(KeyCode::KeyS, KeyCode::KeyW),
        );
        entrees.vite = touches.pressed(KeyCode::ShiftLeft) || touches.pressed(KeyCode::ShiftRight);
        for mut c in &mut commandes {
            c.accelerateur = 0.0;
            c.frein = 0.0;
            c.direction = 0.0;
        }
        for mut c in &mut commandes_vol {
            c.cyclique = Vec2::ZERO;
            c.palonnier = 0.0;
        }
    }
    let monde = conduite.monde().or(pilotage.monde());
    let dt = temps.delta_secs();
    let t = match monde {
        Some(m) => vues.etat.avancer(&pose, &entrees, dt, &SolCarte(m)),
        None => vues.etat.avancer(&pose, &entrees, dt, &mcf_core::vues::SansObstacle),
    };
    vues.pose = Some(t);
    // Les autres outils (départ, mini-carte) lisent encore le point visé de l'orbite.
    orbite.cible = pose.position;
}

/// Ordre : après la lecture des commandes (pour les mettre au neutre), avant `camera::appliquer` (PostUpdate).
pub(super) fn configurer(app: &mut App) {
    app.init_resource::<VuesConduite>().add_systems(
        Update,
        piloter
            .after(EntreesConduite)
            .after(EntreesVol)
            .after(super::conduite::basculer)
            .after(super::pilotage::basculer)
            .in_set(crate::moteur::CARTE),
    );
}
