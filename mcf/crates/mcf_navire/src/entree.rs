//! Commandes de manette partagées par l'éditeur et les jeux de navigation.
//! Stick gauche : barre ; RT/LT : établir/réduire la toile ; LB/RB : border/choquer.
//! Stick droit : caméra ; A : navire suivant, Y : mode expert, B : quitter.

use bevy::{
    input::gamepad::{Gamepad, GamepadButton},
    prelude::*,
};

/// Lecture bornée d'une manette, indépendante de la sélection du navire par le jeu.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CommandesManette {
    /// Barre de −1 à 1.
    pub barre: f32,
    /// Vitesse de changement de toile de −1 à 1.
    pub toile: f32,
    /// Border (−1) ou choquer (+1), en mode expert.
    pub reglage: f32,
    /// Stick de caméra, zone morte retirée.
    pub camera: Vec2,
    /// Appui sur A.
    pub suivant: bool,
    /// Appui sur Y.
    pub expert: bool,
    /// Appui sur B.
    pub quitter: bool,
}

fn axe(v: f32, zone: f32, courbe: f32) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    let a = ((v.abs().min(1.0) - zone) / (1.0 - zone)).clamp(0.0, 1.0);
    ops::powf(a, courbe) * v.signum()
}

impl CommandesManette {
    /// Lit les axes analogiques et les appuis de cette image.
    pub fn lire(m: &Gamepad) -> Self {
        let gachette = |b| axe(m.get(b).unwrap_or(0.0), 0.04, 1.0);
        Self {
            barre: axe(m.left_stick().x, 0.08, 1.6),
            toile: gachette(GamepadButton::RightTrigger2) - gachette(GamepadButton::LeftTrigger2),
            reglage: f32::from(m.pressed(GamepadButton::RightTrigger))
                - f32::from(m.pressed(GamepadButton::LeftTrigger)),
            camera: Vec2::new(axe(m.right_stick().x, 0.1, 1.4), axe(m.right_stick().y, 0.1, 1.4)),
            suivant: m.just_pressed(GamepadButton::South),
            expert: m.just_pressed(GamepadButton::North),
            quitter: m.just_pressed(GamepadButton::East),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::gamepad::GamepadAxis;
    #[test]
    fn manette_bornee_et_commandes_analogiques() {
        let mut m = Gamepad::default();
        m.analog_mut().set(GamepadAxis::LeftStickX, 1.0);
        m.analog_mut().set(GamepadButton::RightTrigger2, 0.52);
        m.digital_mut().press(GamepadButton::South);
        let c = CommandesManette::lire(&m);
        assert_eq!(c.barre, 1.0);
        assert!((c.toile - 0.5).abs() < 0.001 && c.suivant);
        assert_eq!(axe(0.02, 0.08, 1.6), 0.0);
        assert_eq!(axe(f32::NAN, 0.08, 1.6), 0.0);
    }

    #[test]
    fn gachettes_opposees_et_boutons_experts() {
        let mut m = Gamepad::default();
        m.analog_mut().set(GamepadButton::RightTrigger2, 1.0);
        m.analog_mut().set(GamepadButton::LeftTrigger2, 1.0);
        m.digital_mut().press(GamepadButton::LeftTrigger);
        m.digital_mut().press(GamepadButton::North);
        m.digital_mut().press(GamepadButton::East);
        let c = CommandesManette::lire(&m);
        assert_eq!(c.toile, 0.0);
        assert_eq!(c.reglage, -1.0);
        assert!(c.expert && c.quitter);
        m.digital_mut().clear();
        let c = CommandesManette::lire(&m);
        assert!(!c.expert && !c.quitter);
    }
}
