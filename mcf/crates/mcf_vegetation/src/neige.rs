//! Neige d'altitude : réglage par carte (altitude de début, largeur du fondu, pente maximale).
//!
//! Le même réglage sert à deux endroits :
//! - le rendu du terrain (shader du matériau météo) blanchit le sol au-dessus de l'altitude de début ;
//! - le générateur arrête les biomes réglés « s'arrête sous la neige » (même formule, sans le bruit du shader).

use serde::{Deserialize, Serialize};

use crate::ErreurVegetation;

/// Neige d'altitude d'une carte.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NeigeAltitude {
    /// Altitude où la neige commence à paraître, en mètres (−1 000 à 10 000).
    pub altitude_debut_m: f32,
    /// Largeur du fondu : la neige est pleine à `altitude_debut_m + fondu_m` (1 à 2 000 m).
    pub fondu_m: f32,
    /// Pente au-delà de laquelle la neige ne tient pas, en tangente (1,0 = 45° ; 0,1 à 10).
    pub pente_max: f32,
}

impl Default for NeigeAltitude {
    fn default() -> Self {
        Self {
            altitude_debut_m: 900.0,
            fondu_m: 150.0,
            pente_max: 1.2,
        }
    }
}

fn lisser(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl NeigeAltitude {
    /// Vérifie les bornes (donnée de carte non fiable).
    pub fn valider(&self) -> Result<(), ErreurVegetation> {
        let borne = |champ: &'static str, v: f32, min: f32, max: f32| {
            if v.is_finite() && (min..=max).contains(&v) {
                Ok(())
            } else {
                Err(ErreurVegetation::Parametre { champ, valeur: v })
            }
        };
        borne(
            "neige.altitude_debut_m",
            self.altitude_debut_m,
            -1_000.0,
            10_000.0,
        )?;
        borne("neige.fondu_m", self.fondu_m, 1.0, 2_000.0)?;
        borne("neige.pente_max", self.pente_max, 0.1, 10.0)
    }

    /// Couverture de neige (0 à 1) à cette altitude et cette pente (tangente). Même formule que le shader, sans
    /// son bruit de plaques : 0 sous `altitude_debut_m`, 1 au-dessus du fondu sur un sol pas trop raide.
    pub fn couverture(&self, altitude_m: f32, pente: f32) -> f32 {
        let a = lisser(
            self.altitude_debut_m,
            self.altitude_debut_m + self.fondu_m,
            altitude_m,
        );
        let p = 1.0 - lisser(self.pente_max * 0.75, self.pente_max, pente);
        a * p
    }
}
