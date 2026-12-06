//! Zones de végétation et cellules de calcul.

use std::collections::HashSet;

use crate::geometrie::{Boite, Polygone};
use crate::{CM_PAR_CELLULE, ErreurVegetation, MAX_ZONES, TAILLE_CELLULE_M};

/// Cellule de calcul de [`TAILLE_CELLULE_M`] mètres de côté. La cellule (0, 0) couvre X et Z dans [0, 64[.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cellule {
    /// Indice sur X.
    pub x: i32,
    /// Indice sur Z.
    pub z: i32,
}

impl Cellule {
    /// Cellule qui contient le point (en centimètres).
    pub fn du_point_cm(x_cm: i32, z_cm: i32) -> Self {
        Self {
            x: x_cm.div_euclid(CM_PAR_CELLULE),
            z: z_cm.div_euclid(CM_PAR_CELLULE),
        }
    }

    /// Cellule qui contient le point (en mètres).
    pub fn du_point_m(x: f32, z: f32) -> Self {
        Self {
            x: (x / TAILLE_CELLULE_M).floor() as i32,
            z: (z / TAILLE_CELLULE_M).floor() as i32,
        }
    }

    /// Coin bas de la cellule, en centimètres.
    pub fn origine_cm(self) -> [i32; 2] {
        [self.x * CM_PAR_CELLULE, self.z * CM_PAR_CELLULE]
    }

    /// Boîte de la cellule, en mètres.
    pub fn boite(self) -> Boite {
        let x = self.x as f32 * TAILLE_CELLULE_M;
        let z = self.z as f32 * TAILLE_CELLULE_M;
        Boite {
            min: [x, z],
            max: [x + TAILLE_CELLULE_M, z + TAILLE_CELLULE_M],
        }
    }

    /// Cellule décalée.
    pub fn decalee(self, dx: i32, dz: i32) -> Self {
        Self {
            x: self.x + dx,
            z: self.z + dz,
        }
    }
}

/// Cellules qui touchent la boîte (parcours ligne par ligne).
pub fn cellules_de(boite: Boite) -> impl Iterator<Item = Cellule> {
    let a = Cellule::du_point_m(boite.min[0], boite.min[1]);
    let b = Cellule::du_point_m(boite.max[0], boite.max[1]);
    (a.z..=b.z).flat_map(move |z| (a.x..=b.x).map(move |x| Cellule { x, z }))
}

/// Zone de végétation : un polygone, une graine et ses réglages. Le préréglage est donné à part au générateur.
#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    /// Identifiant stable de la zone (partie de l'identifiant des instances).
    pub id: u32,
    /// Contour.
    pub polygone: Polygone,
    /// Graine (« Autre tirage » dans l'éditeur la change).
    pub graine: u64,
    /// Largeur de la bande de lisière, en mètres (0 à 50).
    pub lisiere_m: f32,
    /// Facteur de densité de la zone (0 à 1), appliqué à la densité du préréglage.
    pub densite: f32,
}

impl Zone {
    /// Valide et construit une zone.
    pub fn nouvelle(
        id: u32,
        polygone: Polygone,
        graine: u64,
        lisiere_m: f32,
        densite: f32,
    ) -> Result<Self, ErreurVegetation> {
        if !(lisiere_m.is_finite() && (0.0..=50.0).contains(&lisiere_m)) {
            return Err(ErreurVegetation::Parametre {
                champ: "lisiere_m",
                valeur: lisiere_m,
            });
        }
        if !(densite.is_finite() && (0.0..=1.0).contains(&densite)) {
            return Err(ErreurVegetation::Parametre {
                champ: "densite",
                valeur: densite,
            });
        }
        Ok(Self {
            id,
            polygone,
            graine,
            lisiere_m,
            densite,
        })
    }

    /// Cellules qui touchent la zone (boîte englobante).
    pub fn cellules(&self) -> impl Iterator<Item = Cellule> {
        cellules_de(self.polygone.boite())
    }
}

/// Vérifie un ensemble de zones lu dans une carte : nombre borné, identifiants uniques.
pub fn verifier_zones(zones: &[Zone]) -> Result<(), ErreurVegetation> {
    if zones.len() > MAX_ZONES {
        return Err(ErreurVegetation::TropDeZones { zones: zones.len() });
    }
    let mut vus = HashSet::with_capacity(zones.len());
    for z in zones {
        if !vus.insert(z.id) {
            return Err(ErreurVegetation::ZoneEnDouble { id: z.id });
        }
    }
    Ok(())
}
