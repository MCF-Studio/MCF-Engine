//! Préréglages : mélanges d'espèces avec leurs règles (espacement, pente, altitudes, lisière, bosquets).

use serde::{Deserialize, Serialize};

use crate::{ErreurVegetation, MAX_ESPECES, MAX_INSTANCES_CELLULE, SURFACE_CELLULE_HA};

/// Sorte de plante : fixe les marges d'exclusion et la règle d'inclinaison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sorte {
    /// Arbre : tronc bloquant, marge de 3 m aux routes, inclinaison seulement en pente forte.
    Arbre,
    /// Arbuste ou buisson : marge de 2 m aux routes.
    Arbuste,
    /// Herbe haute, fleurs : marge de 1,5 m aux routes, inclinaison selon la pente.
    Herbe,
}

impl Sorte {
    /// Marge ajoutée à la demi-largeur d'une route ou d'un chemin, en mètres.
    pub fn marge_route_m(self) -> f32 {
        match self {
            Sorte::Arbre => 3.0,
            Sorte::Arbuste => 2.0,
            Sorte::Herbe => 1.5,
        }
    }
}

/// Une espèce dans un préréglage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Espece {
    /// Identifiant de l'espèce dans le catalogue (jamais un chemin de fichier).
    pub catalogue: u32,
    /// Sorte de plante.
    pub sorte: Sorte,
    /// Espacement minimum avec ses voisines, en mètres (0,2 à 30). Entre deux espèces : la moyenne des deux.
    pub espacement_m: f32,
    /// Poids du tirage au cœur de la zone.
    pub poids_coeur: f32,
    /// Poids du tirage au bord de la zone (bande de lisière).
    pub poids_lisiere: f32,
    /// Pente maximale, en tangente (1,0 = 45°).
    pub pente_max: f32,
    /// Altitude minimale, en mètres.
    pub altitude_min_m: f32,
    /// Altitude maximale, en mètres.
    pub altitude_max_m: f32,
    /// Variation d'échelle (0,2 = ± 20 %).
    pub variation_echelle: f32,
    /// Inclinaison maximale, en milliradians (300 au plus).
    pub inclinaison_max_mrad: u16,
}

/// Bosquets et clairières : la densité suit un bruit à grande échelle (forêt naturelle, pas uniforme).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bosquets {
    /// Taille des massifs, en mètres (8 à 500).
    pub echelle_m: f32,
    /// Part de la surface en clairière (0 = aucune, 0,9 au plus).
    pub clairieres: f32,
    /// Densité relative qui reste dans une clairière (0 à 1).
    pub densite_clairiere: f32,
}

/// Couche de végétation : les zones d'une même couche partagent un usage (forêt, maquis, herbe).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Couche {
    /// Arbres, sous-bois et litière.
    Foret,
    /// Arbustes, ronces, genêts.
    Maquis,
    /// Touffes d'herbe, fleurs, herbes sèches.
    Herbe,
}

/// Mélange d'espèces avec une densité cible et une règle de bosquets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prereglage {
    /// Nom affiché (« Pinède »).
    pub nom: String,
    /// Couche.
    pub couche: Couche,
    /// Densité cible des tirages, en instances par hectare, avant clairières, lisière, exclusions et espacement.
    pub densite_ha: f32,
    /// Espèces (1 à [`MAX_ESPECES`]).
    pub especes: Vec<Espece>,
    /// Bosquets et clairières.
    pub bosquets: Bosquets,
}

fn borne(champ: &'static str, v: f32, min: f32, max: f32) -> Result<(), ErreurVegetation> {
    if v.is_finite() && v >= min && v <= max {
        Ok(())
    } else {
        Err(ErreurVegetation::Parametre { champ, valeur: v })
    }
}

impl Prereglage {
    /// Densité maximale admise : la plus faible des deux bornes suivantes.
    /// - Empilement compact de l'espèce la plus serrée (10 000 / (0,866 × e²) par hectare).
    /// - [`MAX_INSTANCES_CELLULE`] tirages par cellule.
    pub fn densite_max_ha(&self) -> f32 {
        let e_min = self
            .especes
            .iter()
            .map(|e| e.espacement_m)
            .fold(f32::MAX, f32::min);
        let compact = 10_000.0 / (0.866 * e_min * e_min);
        compact.min(MAX_INSTANCES_CELLULE as f32 / SURFACE_CELLULE_HA)
    }

    /// Plus grand espacement du préréglage, en mètres.
    pub fn espacement_max_m(&self) -> f32 {
        self.especes.iter().map(|e| e.espacement_m).fold(0.0, f32::max)
    }

    /// Vérifie toutes les bornes. Un préréglage vient d'un fichier de données : non fiable.
    pub fn valider(&self) -> Result<(), ErreurVegetation> {
        if self.especes.is_empty() || self.especes.len() > MAX_ESPECES {
            return Err(ErreurVegetation::NombreEspeces {
                especes: self.especes.len(),
            });
        }
        if self.nom.chars().any(char::is_control) {
            return Err(ErreurVegetation::Parametre {
                champ: "nom (caractère de contrôle)",
                valeur: 0.0,
            });
        }
        if self.nom.len() > 128 {
            return Err(ErreurVegetation::Parametre {
                champ: "nom (octets)",
                valeur: self.nom.len() as f32,
            });
        }
        let mut somme_coeur = 0.0;
        for e in &self.especes {
            borne("espacement_m", e.espacement_m, 0.2, 30.0)?;
            borne("poids_coeur", e.poids_coeur, 0.0, 1000.0)?;
            borne("poids_lisiere", e.poids_lisiere, 0.0, 1000.0)?;
            borne("pente_max", e.pente_max, 0.0, 10.0)?;
            borne("altitude_min_m", e.altitude_min_m, -10_000.0, 10_000.0)?;
            borne("altitude_max_m", e.altitude_max_m, e.altitude_min_m, 10_000.0)?;
            borne("variation_echelle", e.variation_echelle, 0.0, 0.5)?;
            borne(
                "inclinaison_max_mrad",
                f32::from(e.inclinaison_max_mrad),
                0.0,
                300.0,
            )?;
            somme_coeur += e.poids_coeur;
        }
        if somme_coeur <= 0.0 {
            return Err(ErreurVegetation::Parametre {
                champ: "somme des poids_coeur",
                valeur: somme_coeur,
            });
        }
        borne("bosquets.echelle_m", self.bosquets.echelle_m, 8.0, 500.0)?;
        borne("bosquets.clairieres", self.bosquets.clairieres, 0.0, 0.9)?;
        borne(
            "bosquets.densite_clairiere",
            self.bosquets.densite_clairiere,
            0.0,
            1.0,
        )?;
        let max = self.densite_max_ha();
        if !(self.densite_ha.is_finite() && self.densite_ha > 0.0 && self.densite_ha <= max) {
            return Err(ErreurVegetation::DensiteTropForte {
                densite_ha: self.densite_ha,
                maximum_ha: max,
            });
        }
        Ok(())
    }
}
