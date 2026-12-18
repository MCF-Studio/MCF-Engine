//! Entrées du pilote (feature `rendu`) : clavier et manette → [`CommandesVol`] de l'appareil piloté localement
//! ([`PiloteLocalVol`]). Spec `mcf/docs/vol.md` § 4.
//!
//! Clavier (positions physiques ; lettres d'un clavier AZERTY) : Maj / Ctrl collectif, Z / S tangage (nez en bas /
//! en haut), Q / D roulis, A / E palonnier, Tab niveau d'aide, T turbine, L phare, K feux de navigation et
//! anticollision.
//!
//! Manette : gâchettes droite / gauche monter / descendre, stick gauche tangage et roulis, gâchettes hautes
//! palonnier, Select niveau d'aide, Start turbine, croix haut phare.

use bevy::input::gamepad::{Gamepad, GamepadAxis, GamepadButton};
use bevy::prelude::*;

use crate::{CommandesVol, FeuxVol, NiveauAide};

/// Zone morte des sticks et des gâchettes de la manette.
const ZONE_MORTE: f32 = 0.12;
/// Vitesse du collectif hors assistance (fraction de course par seconde, touche ou gâchette à fond).
const COLLECTIF_PAR_S: f32 = 0.4;
/// Rampe du manche et du palonnier au clavier (s pour aller de 0 à 1) : pas de saut au clavier.
const RAMPE_CLAVIER_S: f32 = 0.25;

/// Appareil piloté par les entrées de ce poste.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct PiloteLocalVol;

/// Lecture des entrées de vol (`Update`) : un pilote automatique se place après.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct EntreesVol;

/// Entrées de vol.
pub struct McfVolEntreesPlugin;

impl Plugin for McfVolEntreesPlugin {
    fn build(&self, app: &mut App) {
        mcf_vehicule::manette::installer(app);
        app.add_systems(Update, lire_entrees.in_set(EntreesVol));
    }
}

/// Valeur d'un axe de manette après zone morte (rééchelonnée pour repartir de 0) ; garde le signe.
pub fn axe(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let a = x.abs().min(1.0);
    if a <= ZONE_MORTE {
        return 0.0;
    }
    ((a - ZONE_MORTE) / (1.0 - ZONE_MORTE)).copysign(x)
}

/// Collectif après une image : assisté = position des commandes (0,5 = maintien de l'altitude), sinon le collectif
/// garde sa position et `monte` (−1 à 1) le déplace.
pub fn collectif(actuel: f32, monte: f32, niveau: NiveauAide, dt: f32) -> f32 {
    let monte = monte.clamp(-1.0, 1.0);
    if niveau == NiveauAide::Assiste {
        0.5 + 0.5 * monte
    } else {
        (actuel + COLLECTIF_PAR_S * monte * dt).clamp(0.0, 1.0)
    }
}

#[allow(clippy::type_complexity)]
fn lire_entrees(
    clavier: Res<ButtonInput<KeyCode>>,
    manettes: Query<&Gamepad, With<mcf_vehicule::ManetteActive>>,
    temps: Res<Time>,
    mut pilotes: Query<(&mut CommandesVol, &mut NiveauAide, &mut FeuxVol), With<PiloteLocalVol>>,
) {
    let dt = temps.delta_secs();
    let manette = manettes.iter().next();
    let bouton = |b: GamepadButton| manette.is_some_and(|m| m.just_pressed(b));
    let tenu = |b: GamepadButton| manette.is_some_and(|m| m.pressed(b));
    let valeur = |a: GamepadAxis| manette.and_then(|m| m.get(a)).map_or(0.0, axe);
    let gachette = |b: GamepadButton| manette.and_then(|m| m.get(b)).map_or(0.0, axe);
    let touches =
        |plus: KeyCode, moins: KeyCode| (clavier.pressed(plus) as i32 - clavier.pressed(moins) as i32) as f32;
    for (mut c, mut niveau, mut feux) in &mut pilotes {
        if clavier.just_pressed(KeyCode::Tab) || bouton(GamepadButton::Select) {
            *niveau = niveau.suivant();
        }
        if clavier.just_pressed(KeyCode::KeyT) || bouton(GamepadButton::Start) {
            c.turbine = !c.turbine;
        }
        if clavier.just_pressed(KeyCode::KeyL) || bouton(GamepadButton::DPadUp) {
            feux.phare = !feux.phare;
        }
        if clavier.just_pressed(KeyCode::KeyK) {
            feux.navigation = !feux.navigation;
            feux.anticollision = feux.navigation;
        }
        // Collectif : touches ou gâchettes (la plus enfoncée l'emporte).
        let manette_monte = gachette(GamepadButton::RightTrigger2) - gachette(GamepadButton::LeftTrigger2);
        let clavier_monte = touches(KeyCode::ShiftLeft, KeyCode::ControlLeft);
        let monte = if clavier_monte != 0.0 {
            clavier_monte
        } else {
            manette_monte
        };
        c.collectif = collectif(c.collectif, monte, *niveau, dt);
        // Manche et palonnier : la manette directement si elle est hors zone morte, sinon le clavier en rampe.
        let stick = Vec2::new(valeur(GamepadAxis::LeftStickX), valeur(GamepadAxis::LeftStickY));
        let pal_manette =
            tenu(GamepadButton::RightTrigger) as i32 as f32 - tenu(GamepadButton::LeftTrigger) as i32 as f32;
        let rampe = (dt / RAMPE_CLAVIER_S).min(1.0);
        let cible = Vec2::new(
            touches(KeyCode::KeyD, KeyCode::KeyA),
            touches(KeyCode::KeyW, KeyCode::KeyS),
        );
        c.cyclique = if stick != Vec2::ZERO {
            stick.clamp_length_max(1.0)
        } else {
            c.cyclique + (cible - c.cyclique) * rampe
        };
        let pal_clavier = touches(KeyCode::KeyE, KeyCode::KeyQ);
        let pal = if pal_clavier != 0.0 {
            pal_clavier
        } else {
            pal_manette
        };
        c.palonnier += (pal - c.palonnier) * rampe;
        *c = c.bornees();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_morte_et_signe() {
        assert_eq!(axe(0.1), 0.0);
        assert_eq!(axe(-1.0), -1.0);
        assert!((axe(0.56) - 0.5).abs() < 1e-5);
        assert_eq!(axe(f32::NAN), 0.0);
    }

    #[test]
    fn collectif_selon_l_aide() {
        // Assisté : relâché = maintien (0,5), à fond = 1.
        assert_eq!(collectif(0.9, 0.0, NiveauAide::Assiste, 0.1), 0.5);
        assert_eq!(collectif(0.2, 1.0, NiveauAide::Assiste, 0.1), 1.0);
        // Réaliste : garde sa position, monte de 0,4 par seconde, borné.
        assert_eq!(collectif(0.3, 0.0, NiveauAide::Realiste, 0.1), 0.3);
        assert!((collectif(0.3, 1.0, NiveauAide::Realiste, 0.5) - 0.5).abs() < 1e-6);
        assert_eq!(collectif(0.99, 1.0, NiveauAide::Intermediaire, 1.0), 1.0);
    }
}
