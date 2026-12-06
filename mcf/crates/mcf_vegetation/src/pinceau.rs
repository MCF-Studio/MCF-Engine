//! Pinceaux de densité : cercles qui baissent la densité d'une couche (clairière, gomme, densité retouchée à la
//! main). Un pinceau ne fait jamais monter la densité au-dessus de celle de la zone : pour une forêt plus dense, on
//! règle la densité de la zone ou du préréglage (le nombre de tirages par cellule reste borné).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::ErreurVegetation;
use crate::geometrie::{Boite, verifier_point};
use crate::prereglage::Couche;
use crate::zone::{Cellule, cellules_de};

/// Nombre maximal de pinceaux dans une carte.
pub const MAX_PINCEAUX: usize = 16_384;
/// Nombre maximal de pinceaux qui touchent une même cellule (borne le temps de calcul d'une cellule).
pub const MAX_PINCEAUX_CELLULE: usize = 64;
/// Rayon minimal d'un pinceau, en mètres.
pub const RAYON_MIN_M: f32 = 1.0;
/// Rayon maximal d'un pinceau, en mètres.
pub const RAYON_MAX_M: f32 = 200.0;
/// Part extérieure du rayon où l'effet s'estompe (0,25 = le quart extérieur).
const FONDU: f32 = 0.25;

/// Un coup de pinceau de densité.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinceauDensite {
    /// Couche touchée (les autres couches ne changent pas).
    pub couche: Couche,
    /// Centre (X, Z), en mètres.
    pub centre: [f32; 2],
    /// Rayon, en mètres ([`RAYON_MIN_M`] à [`RAYON_MAX_M`]).
    pub rayon_m: f32,
    /// Facteur de densité au cœur du cercle : 0 = rien ne pousse, 1 = sans effet.
    pub facteur: f32,
}

impl PinceauDensite {
    /// Valide et construit un pinceau.
    pub fn nouveau(
        couche: Couche,
        centre: [f32; 2],
        rayon_m: f32,
        facteur: f32,
    ) -> Result<Self, ErreurVegetation> {
        let p = Self {
            couche,
            centre,
            rayon_m,
            facteur,
        };
        p.verifier()?;
        Ok(p)
    }

    fn verifier(&self) -> Result<(), ErreurVegetation> {
        verifier_point(self.centre)?;
        if !(self.rayon_m.is_finite() && (RAYON_MIN_M..=RAYON_MAX_M).contains(&self.rayon_m)) {
            return Err(ErreurVegetation::Parametre {
                champ: "rayon_m",
                valeur: self.rayon_m,
            });
        }
        if !(self.facteur.is_finite() && (0.0..=1.0).contains(&self.facteur)) {
            return Err(ErreurVegetation::Parametre {
                champ: "facteur",
                valeur: self.facteur,
            });
        }
        Ok(())
    }

    /// Boîte englobante du cercle.
    pub fn boite(&self) -> Boite {
        let r = self.rayon_m;
        Boite {
            min: [self.centre[0] - r, self.centre[1] - r],
            max: [self.centre[0] + r, self.centre[1] + r],
        }
    }

    /// Facteur de densité au point `p` : [`Self::facteur`] au cœur, fondu vers 1 sur le quart extérieur du rayon,
    /// exactement 1 hors du cercle.
    pub fn facteur_en(&self, p: [f32; 2]) -> f32 {
        let dx = p[0] - self.centre[0];
        let dz = p[1] - self.centre[1];
        let d2 = dx * dx + dz * dz;
        let r = self.rayon_m;
        if d2 >= r * r {
            return 1.0;
        }
        let interieur = r * (1.0 - FONDU);
        if d2 <= interieur * interieur {
            return self.facteur;
        }
        let s = ((d2.sqrt() - interieur) / (r * FONDU)).clamp(0.0, 1.0);
        let s = s * s * (3.0 - 2.0 * s);
        self.facteur + (1.0 - self.facteur) * s
    }
}

/// Ensemble validé des pinceaux d'une carte : nombre borné, chaque pinceau dans ses bornes, au plus
/// [`MAX_PINCEAUX_CELLULE`] pinceaux par cellule. L'ordre est gardé : il fixe l'ordre des produits de facteurs,
/// donc le résultat exact sur toute machine.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<PinceauDensite>", into = "Vec<PinceauDensite>")]
pub struct Pinceaux(Vec<PinceauDensite>);

impl Pinceaux {
    /// Valide et construit l'ensemble.
    pub fn nouveaux(pinceaux: Vec<PinceauDensite>) -> Result<Self, ErreurVegetation> {
        if pinceaux.len() > MAX_PINCEAUX {
            return Err(ErreurVegetation::TropDePinceaux {
                pinceaux: pinceaux.len(),
            });
        }
        let mut par_cellule: HashMap<Cellule, usize> = HashMap::new();
        for p in &pinceaux {
            p.verifier()?;
            for c in cellules_de(p.boite()) {
                let n = par_cellule.entry(c).or_insert(0);
                *n += 1;
                if *n > MAX_PINCEAUX_CELLULE {
                    return Err(ErreurVegetation::PinceauxTropSerres { x: c.x, z: c.z });
                }
            }
        }
        Ok(Self(pinceaux))
    }

    /// Pinceaux, dans l'ordre de la carte.
    pub fn tous(&self) -> &[PinceauDensite] {
        &self.0
    }

    /// Nombre de pinceaux.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Aucun pinceau ?
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl TryFrom<Vec<PinceauDensite>> for Pinceaux {
    type Error = ErreurVegetation;

    fn try_from(v: Vec<PinceauDensite>) -> Result<Self, Self::Error> {
        Self::nouveaux(v)
    }
}

impl From<Pinceaux> for Vec<PinceauDensite> {
    fn from(p: Pinceaux) -> Self {
        p.0
    }
}
