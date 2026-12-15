//! Entrées de conduite (feature `rendu`, côté client) : clavier et manette → [`Commandes`] et [`Feux`] du véhicule
//! piloté localement ([`PiloteLocal`]), vibrations de la manette. Le volant viendra ici aussi (spec
//! `mcf/docs/vehicule.md`, « Entrées »). Le serveur ne reçoit que des `Commandes` bornées : rien ici ne change le
//! modèle de confiance.
//!
//! Touches (positions physiques, AZERTY entre parenthèses) :
//! - clavier : W / S (Z / S) ou flèches gaz / frein, A / D (Q / D) direction, Espace frein à main, B boîte auto /
//!   manuelle, E / Q (E / A) rapport + / − (en auto, passe en manuelle), 1 / 3 clignotants, 2 détresse, L phares ;
//! - manette (disposition Xbox) : gâchette droite gaz, gauche frein, stick gauche direction, RB frein à main,
//!   B / X rapport + / − (en auto, passe en manuelle), Select (Vue) boîte auto / manuelle, croix gauche / droite
//!   clignotants, bas détresse, haut phares.

use std::time::Duration;

use bevy::input::gamepad::{Gamepad, GamepadButton, GamepadRumbleIntensity, GamepadRumbleRequest};
use bevy::prelude::*;

use crate::feux::{Clignotant, Feux};
use crate::{Commandes, ModeBoite, Preferences, SimulationVehicules, VehiculeSimule};

/// Véhicule conduit par le joueur de cette machine.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct PiloteLocal;

/// Réglages des entrées (préférences du joueur ; un fichier de profil devra être validé et borné).
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct ReglagesEntree {
    /// Zone morte du stick de direction (part de la course, [0, 0,5]).
    pub zone_morte: f32,
    /// Exposant de la courbe du stick (1 linéaire ; plus grand = plus doux au centre), [1, 3].
    pub courbe: f32,
    /// Zone morte des gâchettes ([0, 0,3]).
    pub zone_morte_gachettes: f32,
    /// Clavier : temps pour braquer à fond (s).
    pub clavier_braquage_s: f32,
    /// Clavier : temps pour revenir au centre (s).
    pub clavier_retour_s: f32,
    /// Clavier et manette : braquage réduit avec la vitesse (un volant n'en a pas besoin).
    pub braquage_selon_vitesse: bool,
    /// Vibrations de la manette.
    pub vibrations: bool,
    /// Intensité des vibrations, [0, 1] (0,4 par défaut : remarque d'Aroun, « elle vibre énormément » à 1).
    pub intensite_vibrations: f32,
}

impl Default for ReglagesEntree {
    fn default() -> Self {
        Self {
            zone_morte: 0.08,
            courbe: 1.6,
            zone_morte_gachettes: 0.04,
            clavier_braquage_s: 0.35,
            clavier_retour_s: 0.2,
            braquage_selon_vitesse: true,
            vibrations: true,
            intensite_vibrations: 0.4,
        }
    }
}

impl ReglagesEntree {
    /// Réglages ramenés dans leurs bornes (une valeur non finie reprend la valeur par défaut).
    pub fn bornes(self) -> Self {
        let d = Self::default();
        let b = |x: f32, defaut: f32, min: f32, max: f32| {
            if x.is_finite() { x.clamp(min, max) } else { defaut }
        };
        Self {
            zone_morte: b(self.zone_morte, d.zone_morte, 0.0, 0.5),
            courbe: b(self.courbe, d.courbe, 1.0, 3.0),
            zone_morte_gachettes: b(self.zone_morte_gachettes, d.zone_morte_gachettes, 0.0, 0.3),
            clavier_braquage_s: b(self.clavier_braquage_s, d.clavier_braquage_s, 0.05, 2.0),
            clavier_retour_s: b(self.clavier_retour_s, d.clavier_retour_s, 0.05, 2.0),
            intensite_vibrations: b(self.intensite_vibrations, d.intensite_vibrations, 0.0, 1.0),
            ..self
        }
    }
}

/// Valeur d'un axe après zone morte (rééchelonnée pour repartir de 0) et courbe ; garde le signe.
pub fn axe(x: f32, zone_morte: f32, courbe: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let a = x.abs().min(1.0);
    if a <= zone_morte {
        return 0.0;
    }
    let u = (a - zone_morte) / (1.0 - zone_morte).max(1e-3);
    bevy::math::ops::powf(u, courbe).copysign(x)
}

/// Rapproche `actuel` de `cible` : `monte_s` pour parcourir 0 → 1 en s'éloignant du centre, `retour_s` en y
/// revenant (et en changeant de côté).
pub fn rampe(actuel: f32, cible: f32, dt: f32, monte_s: f32, retour_s: f32) -> f32 {
    let vers_centre = cible.abs() < actuel.abs() || cible * actuel < 0.0;
    let pas = dt / if vers_centre { retour_s } else { monte_s };
    actuel + (cible - actuel).clamp(-pas, pas)
}

/// Braquage maximal permis au clavier et à la manette à `vitesse` (m/s) : tout à l'arrêt, 40 % à 140 km/h et
/// au-delà (à fond, la voiture partirait en tête-à-queue au moindre appui).
pub fn limite_braquage(vitesse: f32) -> f32 {
    1.0 - 0.6 * (vitesse.abs() / 39.0).min(1.0)
}

/// État des entrées du pilote local (direction clavier lissée, vibrations).
#[derive(Component, Debug, Clone, Default)]
pub struct EtatEntree {
    direction_clavier: f32,
    compressions: Vec<f32>,
    choc: f32,
    prochaine_vibration: f32,
}

/// Lecture des entrées de conduite (`Update`) : un jeu qui remplace des commandes (pilote automatique, cinématique)
/// se place après.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct EntreesConduite;

/// Entrées de conduite.
pub struct McfVehiculeEntreesPlugin;

impl Plugin for McfVehiculeEntreesPlugin {
    fn build(&self, app: &mut App) {
        crate::manette::installer(app);
        app.init_resource::<ReglagesEntree>()
            .add_systems(Update, lire_entrees.in_set(EntreesConduite))
            .add_systems(FixedUpdate, vibrer.after(SimulationVehicules));
    }
}

#[allow(clippy::type_complexity)]
fn lire_entrees(
    mut commandes_ecs: Commands,
    clavier: Res<ButtonInput<KeyCode>>,
    manettes: Query<&Gamepad, With<crate::manette::ManetteActive>>,
    temps: Res<Time>,
    reglages: Res<ReglagesEntree>,
    mut pilotes: Query<
        (
            Entity,
            &VehiculeSimule,
            &mut Commandes,
            &mut Preferences,
            &mut Feux,
            Option<&mut EtatEntree>,
        ),
        With<PiloteLocal>,
    >,
) {
    let r = reglages.bornes();
    let dt = temps.delta_secs();
    let touche = |t: &[KeyCode]| t.iter().any(|k| clavier.pressed(*k));
    let appui = |t: KeyCode| clavier.just_pressed(t);
    let manette = manettes.iter().next();
    let bouton = |b: GamepadButton| manette.is_some_and(|m| m.just_pressed(b));
    for (entite, v, mut c, mut prefs, mut feux, etat) in &mut pilotes {
        let Some(mut etat) = etat else {
            commandes_ecs.entity(entite).insert(EtatEntree::default());
            continue;
        };
        // Pédales : le plus enfoncé du clavier et de la manette.
        let gachette = |b: GamepadButton| {
            manette
                .and_then(|m| m.get(b))
                .map_or(0.0, |x| axe(x, r.zone_morte_gachettes, 1.0))
        };
        let gaz_clavier = if touche(&[KeyCode::KeyW, KeyCode::ArrowUp]) {
            1.0
        } else {
            0.0
        };
        let frein_clavier = if touche(&[KeyCode::KeyS, KeyCode::ArrowDown]) {
            1.0
        } else {
            0.0
        };
        c.accelerateur = f32::max(gaz_clavier, gachette(GamepadButton::RightTrigger2));
        c.frein = f32::max(frein_clavier, gachette(GamepadButton::LeftTrigger2));
        c.frein_a_main =
            if touche(&[KeyCode::Space]) || manette.is_some_and(|m| m.pressed(GamepadButton::RightTrigger)) {
                1.0
            } else {
                0.0
            };

        // Direction : le stick s'il est sorti de sa zone morte, sinon le clavier (lissé).
        let gauche = touche(&[KeyCode::KeyA, KeyCode::ArrowLeft]);
        let droite = touche(&[KeyCode::KeyD, KeyCode::ArrowRight]);
        let cible = match (gauche, droite) {
            (true, false) => -1.0,
            (false, true) => 1.0,
            _ => 0.0,
        };
        etat.direction_clavier = rampe(
            etat.direction_clavier,
            cible,
            dt,
            r.clavier_braquage_s,
            r.clavier_retour_s,
        );
        let stick = manette.map_or(0.0, |m| axe(m.left_stick().x, r.zone_morte, r.courbe));
        let mut direction = if stick != 0.0 {
            stick
        } else {
            etat.direction_clavier
        };
        if r.braquage_selon_vitesse {
            direction *= limite_braquage(v.0.vitesse_avant());
        }
        c.direction = direction;

        // Boîte et rapports (manuelle : rapport voulu = rapport visé ± 1, absolu dans les commandes). Comme une
        // boîte auto à commande séquentielle : demander un rapport en auto passe en manuelle.
        if appui(KeyCode::KeyB) || bouton(GamepadButton::Select) {
            prefs.boite = match prefs.boite {
                ModeBoite::Auto => ModeBoite::Manuelle,
                ModeBoite::Manuelle => ModeBoite::Auto,
            };
        }
        let monter = appui(KeyCode::KeyE) || bouton(GamepadButton::East);
        let descendre = appui(KeyCode::KeyQ) || bouton(GamepadButton::West);
        if (monter || descendre) && prefs.boite == ModeBoite::Auto {
            prefs.boite = ModeBoite::Manuelle;
        }
        // La demande reste posée jusqu'à ce que la boîte l'ait prise : une image sans pas fixe ne la perd pas.
        let vise = c.rapport.unwrap_or(v.0.transmission.rapport_vise);
        if c.rapport == Some(v.0.transmission.rapport_vise) || prefs.boite == ModeBoite::Auto {
            c.rapport = None;
        }
        if prefs.boite == ModeBoite::Manuelle {
            let haut = v.0.fiche.boite.rapports.len() as i32;
            if monter {
                c.rapport = Some((vise + 1).min(haut));
            } else if descendre {
                c.rapport = Some((vise - 1).max(-1));
            }
        }

        // Feux.
        for (t, b, voulu) in [
            (KeyCode::Digit1, GamepadButton::DPadLeft, Clignotant::Gauche),
            (KeyCode::Digit2, GamepadButton::DPadDown, Clignotant::Detresse),
            (KeyCode::Digit3, GamepadButton::DPadRight, Clignotant::Droite),
        ] {
            if appui(t) || bouton(b) {
                feux.basculer_clignotant(voulu);
            }
        }
        if appui(KeyCode::KeyL) || bouton(GamepadButton::DPadUp) {
            feux.phares = feux.phares.suivant();
        }
    }
}

/// Vibrations : roues qui glissent (moteur léger), rupteur (léger, pulsé), chocs de suspension (moteur lourd).
fn vibrer(
    temps: Res<Time>,
    reglages: Res<ReglagesEntree>,
    manettes: Query<Entity, (With<Gamepad>, With<crate::manette::ManetteActive>)>,
    mut pilotes: Query<(&VehiculeSimule, &mut EtatEntree), With<PiloteLocal>>,
    mut requetes: MessageWriter<GamepadRumbleRequest>,
) {
    let Some(manette) = manettes.iter().next() else {
        return;
    };
    let dt = temps.delta_secs();
    for (v, mut etat) in &mut pilotes {
        // Choc : vitesse de compression d'une suspension (m/s), mémorisée puis amortie.
        let n = v.0.roues.len();
        if etat.compressions.len() != n {
            etat.compressions = v.0.roues.iter().map(|r| r.compression).collect();
        }
        let mut choc: f32 = 0.0;
        for (i, r) in v.0.roues.iter().enumerate() {
            let vitesse = (r.compression - etat.compressions[i]) / dt.max(1e-4);
            etat.compressions[i] = r.compression;
            choc = choc.max(((vitesse.abs() - 1.0) / 2.5).clamp(0.0, 1.0));
        }
        etat.choc = f32::max(choc, etat.choc - dt * 6.0);
        if !reglages.vibrations {
            continue;
        }
        etat.prochaine_vibration -= dt;
        if etat.prochaine_vibration > 0.0 {
            continue;
        }
        etat.prochaine_vibration = 0.05;
        let glisse =
            v.0.roues
                .iter()
                .filter(|r| r.contact)
                .map(|r| r.glissement)
                .fold(0.0, f32::max);
        // Glissement normalisé (1 = pic d'adhérence) : un pneu qui travaille normalement en virage ou en
        // accélération est près de 1 et ne vibre pas ; seule la vraie glissade (au-delà du pic) vibre.
        let glisse = ((glisse - 1.2) / 1.3).clamp(0.0, 1.0);
        let t = &v.0.transmission;
        let rupteur = if t.tr_min() > v.0.fiche.moteur.rupteur_tr_min * 0.97 {
            0.5
        } else {
            0.0
        };
        let k = reglages.bornes().intensite_vibrations;
        let fort = etat.choc * k;
        let faible = f32::max(glisse * 0.7, rupteur) * k;
        if fort < 0.02 && faible < 0.02 {
            continue;
        }
        // Durée égale à la période d'envoi : les demandes ne se chevauchent pas (elles s'additionnaient).
        requetes.write(GamepadRumbleRequest::Add {
            gamepad: manette,
            duration: Duration::from_millis(50),
            intensity: GamepadRumbleIntensity {
                strong_motor: fort,
                weak_motor: faible,
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_morte_et_courbe() {
        assert_eq!(axe(0.05, 0.08, 1.6), 0.0);
        assert_eq!(axe(1.0, 0.08, 1.6), 1.0);
        assert_eq!(axe(-1.0, 0.08, 1.6), -1.0);
        assert!((axe(0.54, 0.08, 1.0) - 0.5).abs() < 1e-3);
        // Plus doux au centre avec la courbe.
        assert!(axe(0.5, 0.08, 1.6) < axe(0.5, 0.08, 1.0));
        assert_eq!(axe(f32::NAN, 0.08, 1.6), 0.0);
        assert_eq!(axe(3.0, 0.08, 1.6), 1.0);
    }

    #[test]
    fn rampe_du_clavier() {
        // Braquer à fond prend 0,35 s, revenir 0,2 s.
        let mut d = 0.0;
        for _ in 0..35 {
            d = rampe(d, 1.0, 0.01, 0.35, 0.2);
        }
        assert!((d - 1.0).abs() < 1e-4);
        for _ in 0..10 {
            d = rampe(d, 0.0, 0.01, 0.35, 0.2);
        }
        assert!((d - 0.5).abs() < 1e-4);
        for _ in 0..10 {
            d = rampe(d, 0.0, 0.01, 0.35, 0.2);
        }
        assert!(d.abs() < 1e-4);
    }

    #[test]
    fn braquage_selon_vitesse() {
        assert_eq!(limite_braquage(0.0), 1.0);
        assert!((limite_braquage(39.0) - 0.4).abs() < 1e-6);
        assert!((limite_braquage(-80.0) - 0.4).abs() < 1e-6);
    }

    #[test]
    fn reglages_bornes() {
        let r = ReglagesEntree {
            zone_morte: 2.0,
            courbe: f32::NAN,
            ..default()
        }
        .bornes();
        assert_eq!(r.zone_morte, 0.5);
        assert_eq!(r.courbe, ReglagesEntree::default().courbe);
    }
}
