//! Végétation d'une carte telle qu'elle est enregistrée (`vegetation.json` du dossier de carte, E-23 V2).
//!
//! La carte garde des **règles** : préréglages nommés, zones (polygone, préréglage, graine, lisière, densité),
//! pinceaux de densité et la version de l'algorithme. Jamais la liste des plantes.
//!
//! Donnée **non fiable** : champs connus seulement (`deny_unknown_fields`), polygones et pinceaux validés à la
//! lecture, le reste par [`VegetationCarte::valider`]. Un préréglage est désigné par un nom court `[a-z0-9_]`, jamais
//! par un chemin ; une espèce par son identifiant de catalogue.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::geometrie::Polygone;
use crate::pinceau::Pinceaux;
use crate::prereglage::Prereglage;
use crate::zone::Zone;
use crate::{ErreurVegetation, MAX_ZONES, VERSION_ALGORITHME};

/// Valeur du champ `format`.
pub const FORMAT: &str = "mcfvegetation";
/// Version du fichier écrite et lue.
pub const VERSION: u32 = 1;
/// Versions de l'algorithme que ce code reproduit. Une carte écrite par un algorithme plus récent est refusée :
/// sinon ses plantes changeraient sans que personne ne le voie.
pub const VERSIONS_ALGORITHME_LUES: [u32; 1] = [VERSION_ALGORITHME];
/// Nombre maximal de préréglages dans une carte.
pub const MAX_PREREGLAGES: usize = 256;
/// Longueur maximale du nom d'un préréglage, en octets.
pub const MAX_ID_PREREGLAGE: usize = 64;

/// Une zone telle qu'elle est enregistrée : la [`Zone`] du générateur plus le nom de son préréglage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneCarte {
    /// Identifiant stable (partie de l'identifiant des instances : ne jamais le réutiliser pour une autre zone).
    pub id: u32,
    /// Nom du préréglage (clé de [`VegetationCarte::prereglages`]).
    pub prereglage: String,
    /// Contour, validé à la lecture.
    pub polygone: Polygone,
    /// Graine.
    pub graine: u64,
    /// Largeur de la bande de lisière, en mètres (0 à 50).
    pub lisiere_m: f32,
    /// Facteur de densité de la zone (0 à 1).
    pub densite: f32,
}

impl ZoneCarte {
    /// Zone du générateur (bornes vérifiées).
    pub fn zone(&self) -> Result<Zone, ErreurVegetation> {
        Zone::nouvelle(
            self.id,
            self.polygone.clone(),
            self.graine,
            self.lisiere_m,
            self.densite,
        )
    }
}

/// Toute la végétation d'une carte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VegetationCarte {
    /// Toujours [`FORMAT`].
    pub format: String,
    /// Toujours [`VERSION`].
    pub version: u32,
    /// Version de l'algorithme de placement qui a servi à régler cette carte.
    pub version_algorithme: u32,
    /// Préréglages, par nom.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prereglages: BTreeMap<String, Prereglage>,
    /// Zones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<ZoneCarte>,
    /// Pinceaux de densité, dans l'ordre de pose.
    #[serde(default, skip_serializing_if = "Pinceaux::is_empty")]
    pub pinceaux: Pinceaux,
}

impl Default for VegetationCarte {
    fn default() -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            version_algorithme: VERSION_ALGORITHME,
            prereglages: BTreeMap::new(),
            zones: Vec::new(),
            pinceaux: Pinceaux::default(),
        }
    }
}

/// Nom de préréglage valide : 1 à [`MAX_ID_PREREGLAGE`] octets parmi `a-z`, `0-9`, `_`.
pub fn id_prereglage_valide(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_PREREGLAGE
        && id
            .bytes()
            .all(|o| o.is_ascii_lowercase() || o.is_ascii_digit() || o == b'_')
}

fn dans(ou: String, e: ErreurVegetation) -> ErreurVegetation {
    ErreurVegetation::Dans {
        ou,
        erreur: Box::new(e),
    }
}

impl VegetationCarte {
    /// Rien à enregistrer (ni préréglage, ni zone, ni pinceau) ?
    pub fn est_vide(&self) -> bool {
        self.prereglages.is_empty() && self.zones.is_empty() && self.pinceaux.is_empty()
    }

    /// Vérifie tout : format, version de l'algorithme, préréglages, zones (bornes, identifiants uniques,
    /// préréglage connu). Les polygones et les pinceaux sont déjà validés par leur construction.
    pub fn valider(&self) -> Result<(), ErreurVegetation> {
        if self.format != FORMAT || self.version != VERSION {
            return Err(ErreurVegetation::Format);
        }
        if !VERSIONS_ALGORITHME_LUES.contains(&self.version_algorithme) {
            return Err(ErreurVegetation::VersionAlgorithme {
                version: self.version_algorithme,
            });
        }
        if self.prereglages.len() > MAX_PREREGLAGES {
            return Err(ErreurVegetation::TropDePrereglages {
                prereglages: self.prereglages.len(),
            });
        }
        for (id, p) in &self.prereglages {
            if !id_prereglage_valide(id) {
                return Err(ErreurVegetation::IdentifiantInvalide);
            }
            p.valider().map_err(|e| dans(format!("préréglage {id}"), e))?;
        }
        if self.zones.len() > MAX_ZONES {
            return Err(ErreurVegetation::TropDeZones {
                zones: self.zones.len(),
            });
        }
        let mut vus = HashSet::with_capacity(self.zones.len());
        for z in &self.zones {
            if !vus.insert(z.id) {
                return Err(ErreurVegetation::ZoneEnDouble { id: z.id });
            }
            if !self.prereglages.contains_key(&z.prereglage) {
                return Err(ErreurVegetation::PrereglageInconnu { zone: z.id });
            }
            z.zone().map_err(|e| dans(format!("zone {}", z.id), e))?;
        }
        Ok(())
    }

    /// Zones prêtes pour le générateur, chacune avec son préréglage. Valide d'abord.
    pub fn zones_pretes(&self) -> Result<Vec<(Zone, &Prereglage)>, ErreurVegetation> {
        self.valider()?;
        self.zones
            .iter()
            .map(|z| {
                let p = self
                    .prereglages
                    .get(&z.prereglage)
                    .ok_or(ErreurVegetation::PrereglageInconnu { zone: z.id })?;
                Ok((z.zone()?, p))
            })
            .collect()
    }
}
