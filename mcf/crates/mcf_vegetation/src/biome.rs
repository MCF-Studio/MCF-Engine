//! Biomes : palettes de plantes peintes au pinceau (onglet « Nature » de l'éditeur, consigne N1).
//!
//! Un biome (campagne, prairie, désert…) est une liste de **strates** (arbres, buissons, herbe…). Chaque strate a
//! sa densité, ses bosquets et ses plantes. Une plante désigne un **modèle du catalogue** par son identifiant
//! (`[a-z0-9_]`), jamais par un chemin de fichier. Elle a son poids, son échelle, sa pente et ses altitudes, son
//! espacement, sa collision et sa distance d'affichage.
//!
//! Le générateur reste celui des zones ([`crate::Generateur`]) : une strate devient un [`Prereglage`], l'image de
//! densité peinte remplace le polygone ([`crate::Generateur::peint`]).
//!
//! Donnée **non fiable** (fichier de palettes de l'éditeur, copie dans la carte) : champs connus seulement, bornes
//! vérifiées par [`Biome::valider`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::fichier::id_prereglage_valide;
use crate::prereglage::{Bosquets, Couche, Espece, Prereglage, Sorte};
use crate::{ErreurVegetation, MAX_ESPECES};

/// Valeur du champ `format` d'un fichier de palettes.
pub const FORMAT_PALETTES: &str = "mcfbiomes";
/// Version du fichier de palettes.
pub const VERSION_PALETTES: u32 = 1;
/// Nombre maximal de biomes dans une palette ou une carte.
pub const MAX_BIOMES: usize = 64;
/// Nombre maximal de strates d'un biome.
pub const MAX_STRATES: usize = 8;
/// Distance d'affichage maximale d'une plante, en mètres.
pub const DISTANCE_MAX_M: f32 = 5_000.0;
/// Premier identifiant de zone réservé aux strates de biome (les zones polygonales restent en dessous).
pub const ID_BIOMES: u32 = 0x8000_0000;

/// Identifiant de zone des instances d'une strate de biome : [`ID_BIOMES`] + rang du biome × 16 + rang de strate.
/// Stable tant que le biome garde son rang dans la carte (rangés par nom).
pub fn id_strate(rang_biome: usize, rang_strate: usize) -> u32 {
    ID_BIOMES | ((rang_biome as u32) << 4) | (rang_strate as u32 & 0xF)
}

/// Collision d'une plante (serveur et promenade).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Collision {
    /// Traversable (herbe, fleurs).
    Aucune,
    /// Ralentit sans bloquer (buissons).
    Ralentit,
    /// Bloque : cylindre du tronc, rayon en mètres (0,05 à 3).
    Tronc {
        /// Rayon du cylindre, en mètres.
        rayon_m: f32,
    },
}

/// Une plante d'une strate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plante {
    /// Identifiant du modèle dans le catalogue de l'éditeur (`[a-z0-9_]`, 64 octets au plus).
    pub modele: String,
    /// Sorte (marges aux routes, inclinaison).
    pub sorte: Sorte,
    /// Poids du tirage (0 à 1 000).
    pub poids: f32,
    /// Échelle minimale et maximale (0,1 à 10, min ≤ max).
    pub echelle: [f32; 2],
    /// Pente maximale, en tangente (1,0 = 45°).
    pub pente_max: f32,
    /// Altitudes minimale et maximale, en mètres.
    pub altitude_m: [f32; 2],
    /// Espacement minimum avec les voisines, en mètres (0,2 à 30).
    pub espacement_m: f32,
    /// Collision.
    pub collision: Collision,
    /// Distance d'affichage, en mètres (10 à [`DISTANCE_MAX_M`]).
    pub distance_m: f32,
}

impl Plante {
    /// Échelle moyenne : l'échelle de l'instance (1 ± variation) la multiplie.
    pub fn echelle_base(&self) -> f32 {
        0.5 * (self.echelle[0] + self.echelle[1])
    }

    fn variation(&self) -> f32 {
        let base = self.echelle_base();
        if base > 0.0 {
            ((self.echelle[1] - self.echelle[0]) / (2.0 * base)).min(0.5)
        } else {
            0.0
        }
    }

    fn valider(&self) -> Result<(), ErreurVegetation> {
        if !id_prereglage_valide(&self.modele) {
            return Err(ErreurVegetation::IdentifiantInvalide);
        }
        let borne = |champ: &'static str, v: f32, min: f32, max: f32| {
            if v.is_finite() && v >= min && v <= max {
                Ok(())
            } else {
                Err(ErreurVegetation::Parametre { champ, valeur: v })
            }
        };
        borne("poids", self.poids, 0.0, 1_000.0)?;
        borne("echelle[0]", self.echelle[0], 0.1, 10.0)?;
        borne("echelle[1]", self.echelle[1], self.echelle[0], 10.0)?;
        borne("distance_m", self.distance_m, 10.0, DISTANCE_MAX_M)?;
        if let Collision::Tronc { rayon_m } = self.collision {
            borne("collision.rayon_m", rayon_m, 0.05, 3.0)?;
        }
        // Les autres bornes (pente, altitudes, espacement) sont celles de l'espèce : vérifiées par le préréglage.
        Ok(())
    }
}

/// Une strate d'un biome : une couche, une densité, des bosquets, des plantes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Strate {
    /// Couche (forêt, maquis, herbe).
    pub couche: Couche,
    /// Densité des tirages là où la peinture est pleine, en instances par hectare.
    pub densite_ha: f32,
    /// Bosquets et clairières.
    pub bosquets: Bosquets,
    /// Plantes (1 à 64).
    pub plantes: Vec<Plante>,
}

impl Strate {
    /// Préréglage équivalent pour le générateur. L'identifiant de catalogue d'une espèce = rang de la plante.
    pub fn prereglage(&self, nom: &str) -> Prereglage {
        Prereglage {
            nom: nom.into(),
            couche: self.couche,
            densite_ha: self.densite_ha,
            especes: self
                .plantes
                .iter()
                .enumerate()
                .map(|(i, p)| Espece {
                    catalogue: i as u32,
                    sorte: p.sorte,
                    espacement_m: p.espacement_m,
                    poids_coeur: p.poids,
                    poids_lisiere: p.poids,
                    pente_max: p.pente_max,
                    altitude_min_m: p.altitude_m[0],
                    altitude_max_m: p.altitude_m[1],
                    variation_echelle: p.variation(),
                    inclinaison_max_mrad: match p.sorte {
                        Sorte::Arbre => 60,
                        Sorte::Arbuste => 150,
                        Sorte::Herbe => 250,
                    },
                })
                .collect(),
            bosquets: self.bosquets,
        }
    }
}

/// Un biome : nom affiché, vignette, strates, arrêt sous la neige.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Biome {
    /// Nom affiché (« Campagne / forêt »), 128 octets au plus.
    pub nom: String,
    /// Modèle du catalogue dont la vignette représente le biome.
    pub vignette: String,
    /// Le biome s'arrête sous la neige d'altitude.
    #[serde(default)]
    pub arret_neige: bool,
    /// Strates (1 à [`MAX_STRATES`]).
    pub strates: Vec<Strate>,
}

impl Biome {
    /// Vérifie toutes les bornes.
    pub fn valider(&self) -> Result<(), ErreurVegetation> {
        if self.nom.len() > 128 || self.nom.chars().any(char::is_control) {
            return Err(ErreurVegetation::Parametre {
                champ: "nom",
                valeur: self.nom.len() as f32,
            });
        }
        if !id_prereglage_valide(&self.vignette) {
            return Err(ErreurVegetation::IdentifiantInvalide);
        }
        if self.strates.is_empty() || self.strates.len() > MAX_STRATES {
            return Err(ErreurVegetation::Parametre {
                champ: "nombre de strates",
                valeur: self.strates.len() as f32,
            });
        }
        for (i, s) in self.strates.iter().enumerate() {
            if s.plantes.len() > MAX_ESPECES {
                return Err(ErreurVegetation::NombreEspeces {
                    especes: s.plantes.len(),
                });
            }
            for p in &s.plantes {
                p.valider()?;
            }
            s.prereglage(&self.nom)
                .valider()
                .map_err(|e| ErreurVegetation::Dans {
                    ou: format!("strate {i}"),
                    erreur: Box::new(e),
                })?;
        }
        Ok(())
    }

    /// Modèles utilisés, sans doublon, dans l'ordre.
    pub fn modeles(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self
            .strates
            .iter()
            .flat_map(|s| s.plantes.iter().map(|p| p.modele.as_str()))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

/// Fichier de palettes de biomes (livré avec l'éditeur ; les biomes peints sont copiés dans la carte).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palettes {
    /// Toujours [`FORMAT_PALETTES`].
    pub format: String,
    /// Toujours [`VERSION_PALETTES`].
    pub version: u32,
    /// Biomes, par identifiant (`[a-z0-9_]`).
    pub biomes: BTreeMap<String, Biome>,
}

/// Valide un ensemble de biomes nommés (palettes ou carte).
pub fn valider_biomes(biomes: &BTreeMap<String, Biome>) -> Result<(), ErreurVegetation> {
    if biomes.len() > MAX_BIOMES {
        return Err(ErreurVegetation::Parametre {
            champ: "nombre de biomes",
            valeur: biomes.len() as f32,
        });
    }
    for (id, b) in biomes {
        if !id_prereglage_valide(id) {
            return Err(ErreurVegetation::IdentifiantInvalide);
        }
        b.valider().map_err(|e| ErreurVegetation::Dans {
            ou: format!("biome {id}"),
            erreur: Box::new(e),
        })?;
    }
    Ok(())
}

impl Palettes {
    /// Vérifie le format et tous les biomes. La lecture du JSON (taille bornée, clés en double refusées) est faite
    /// par l'appelant (`mcf_carte`).
    pub fn valider(&self) -> Result<(), ErreurVegetation> {
        if self.format != FORMAT_PALETTES || self.version != VERSION_PALETTES {
            return Err(ErreurVegetation::Format);
        }
        valider_biomes(&self.biomes)
    }
}
