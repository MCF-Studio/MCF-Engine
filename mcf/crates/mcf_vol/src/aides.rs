//! Aides au pilotage : niveaux, état des régulateurs, lecture de l'assiette.

use bevy::math::{Quat, Vec2, Vec3, ops};
use bevy::prelude::Component;

/// Niveau d'aide choisi par le joueur (spec `vol.md` § 4).
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NiveauAide {
    /// Manche = assiette (relâché : l'appareil tient sa position) ; collectif = vitesse verticale (relâché :
    /// altitude tenue) ; palonnier = vitesse de lacet, couple compensé. Posé : collectif coupé tant qu'on ne monte pas.
    #[default]
    Assiste,
    /// Manche = vitesse angulaire amortie ; collectif direct ; palonnier = vitesse de lacet.
    Intermediaire,
    /// Commandes directes, tous les effets.
    Realiste,
}

impl NiveauAide {
    /// Niveau suivant (bascule au clavier).
    pub fn suivant(self) -> Self {
        match self {
            Self::Assiste => Self::Intermediaire,
            Self::Intermediaire => Self::Realiste,
            Self::Realiste => Self::Assiste,
        }
    }

    /// Nom affiché.
    pub fn nom(self) -> &'static str {
        match self {
            Self::Assiste => "assisté",
            Self::Intermediaire => "intermédiaire",
            Self::Realiste => "réaliste",
        }
    }
}

/// État des régulateurs des aides (fait partie de l'état simulé : rejeu identique).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EtatAides {
    /// Position tenue (monde), manche relâché.
    pub ancre: Option<Vec3>,
    /// Altitude tenue (m), collectif relâché.
    pub altitude_tenue: Option<f32>,
    /// Intégrale de l'écart de position (droite, avant), m·s.
    pub integrale_h: Vec2,
    /// Intégrale de l'écart de vitesse verticale (m).
    pub integrale_vz: f32,
    /// Intégrale de l'écart de vitesse de lacet (rad).
    pub integrale_lacet: f32,
    /// Intégrale de l'écart de vitesse angulaire (roulis, tangage), niveau intermédiaire (rad).
    pub integrale_taux: Vec2,
}

/// Assiette lue dans l'orientation : (tangage, roulis) en radians ; tangage > 0 = nez en haut, roulis > 0 =
/// penché à droite.
pub fn assiette(rotation: Quat) -> (f32, f32) {
    let avant = rotation * Vec3::NEG_Z;
    let droite = rotation * Vec3::X;
    (
        ops::asin(avant.y.clamp(-1.0, 1.0)),
        ops::asin((-droite.y).clamp(-1.0, 1.0)),
    )
}

/// Repère horizontal du cap : (avant, droite), unitaires et horizontaux.
pub fn repere_cap(rotation: Quat) -> (Vec3, Vec3) {
    let avant = rotation * Vec3::NEG_Z;
    let avant = Vec3::new(avant.x, 0.0, avant.z)
        .try_normalize()
        .unwrap_or(Vec3::NEG_Z);
    (avant, avant.cross(Vec3::Y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signes_de_l_assiette() {
        // Nez en bas : rotation négative autour de +X.
        let (t, r) = assiette(Quat::from_rotation_x(-0.2));
        assert!((t + 0.2).abs() < 1e-5 && r.abs() < 1e-5);
        // Penché à droite : rotation négative autour de +Z (l'avant est −Z).
        let (t, r) = assiette(Quat::from_rotation_z(-0.3));
        assert!(t.abs() < 1e-5 && (r - 0.3).abs() < 1e-5);
        let (avant, droite) = repere_cap(Quat::IDENTITY);
        assert_eq!((avant, droite), (Vec3::NEG_Z, Vec3::X));
    }
}
