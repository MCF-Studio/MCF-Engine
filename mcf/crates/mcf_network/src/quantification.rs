//! **Quantification** des données répliquées : moins d'octets par mise à jour.
//!
//! [`PositionReseau`] : position au centimètre, écrite en trois entiers. Avec l'encodage de replicon
//! (postcard : entiers à longueur variable), une coordonnée de moins de ±1,3 km tient en 3 octets, une
//! coordonnée nulle en 1 octet, au lieu de 4 octets par `f32`.
//!
//! Précision : 1 cm (écart ≤ 0,5 cm). Portée : ±21 474 km ; au-delà, la valeur est bornée. Une valeur non finie
//! devient 0 à l'envoi (elle n'arrive jamais telle quelle chez le client).
//!
//! Deltas (envoyer seulement l'écart avec le dernier état reçu) : pas faits. Replicon n'en fournit pas par
//! défaut, et les mises à jour non fiables rendent le « dernier état reçu » incertain.

use bevy::prelude::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Pas de quantification d'une position (m).
pub const PAS_POSITION: f32 = 0.01;

/// Position (m, repère du moteur : Y en haut) envoyée au centimètre près.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct PositionReseau(pub Vec3);

fn quantifier(v: f32) -> i32 {
    // `as` sature (et NaN → 0) : aucune panique, aucune valeur hors de i32.
    (v / PAS_POSITION).round() as i32
}

fn restituer(q: i32) -> f32 {
    q as f32 * PAS_POSITION
}

impl Serialize for PositionReseau {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        (quantifier(self.0.x), quantifier(self.0.y), quantifier(self.0.z)).serialize(s)
    }
}

impl<'de> Deserialize<'de> for PositionReseau {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let (x, y, z) = <(i32, i32, i32)>::deserialize(d)?;
        Ok(Self(Vec3::new(restituer(x), restituer(y), restituer(z))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aller_retour(p: Vec3) -> (Vec3, usize) {
        let octets = postcard::to_allocvec(&PositionReseau(p)).expect("encodage");
        let r: PositionReseau = postcard::from_bytes(&octets).expect("décodage");
        (r.0, octets.len())
    }

    #[test]
    fn precision_au_centimetre() {
        for p in [
            Vec3::new(12.345, 0.0, -40.004),
            Vec3::new(-999.995, 3.12, 999.994),
            Vec3::new(15_999.0, -12.0, -15_999.0),
        ] {
            let (r, _) = aller_retour(p);
            assert!((r - p).abs().max_element() <= 0.0051, "{p} → {r}");
        }
    }

    #[test]
    fn moins_d_octets_que_trois_flottants() {
        let flottants = postcard::to_allocvec(&[12.5f32, 0.0, -40.0])
            .expect("encodage")
            .len();
        assert_eq!(flottants, 12);
        // Place de 2 km : 3 octets par coordonnée horizontale, 1 pour une hauteur nulle.
        assert_eq!(aller_retour(Vec3::new(999.0, 0.0, -999.0)).1, 7);
        assert!(aller_retour(Vec3::new(12.5, 1.8, -40.0)).1 <= 7);
        // Carte de 32 km : 4 octets par coordonnée au plus.
        assert!(aller_retour(Vec3::new(16_000.0, 300.0, -16_000.0)).1 <= 11);
    }

    #[test]
    fn valeurs_absurdes_bornees() {
        let (r, _) = aller_retour(Vec3::new(f32::NAN, f32::INFINITY, -1.0e30));
        assert_eq!(r.x, 0.0);
        assert!(r.y.is_finite() && r.y > 2.0e7);
        assert!(r.z.is_finite() && r.z < -2.0e7);
    }

    #[test]
    fn octets_hostiles_refuses_ou_bornes() {
        // Entrée tronquée : erreur, pas de panique.
        assert!(postcard::from_bytes::<PositionReseau>(&[0xff]).is_err());
        assert!(postcard::from_bytes::<PositionReseau>(&[]).is_err());
        // Varint maximal : valeur finie.
        let max = postcard::to_allocvec(&(i32::MAX, i32::MIN, 0i32)).expect("encodage");
        let r: PositionReseau = postcard::from_bytes(&max).expect("décodage");
        assert!(r.0.is_finite());
    }
}
