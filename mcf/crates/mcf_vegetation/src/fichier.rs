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

use crate::biome::{Biome, ID_BIOMES, MAX_BIOMES, id_strate, valider_biomes};
use crate::densite::CoucheDensite;
use crate::geometrie::Polygone;
use crate::neige::NeigeAltitude;
use crate::pinceau::Pinceaux;
use crate::prereglage::Prereglage;
use crate::retouche::Retouches;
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

/// Un biome peint dans la carte : sa palette (copiée à la pose : la carte ne dépend pas des palettes de l'éditeur),
/// sa graine et son image de densité (fichier binaire à part, voir [`CoucheDensite`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BiomeCarte {
    /// Palette du biome.
    pub biome: Biome,
    /// Graine (« Autre tirage » la change).
    pub graine: u64,
    /// Image de densité peinte (enregistrée à part).
    #[serde(skip)]
    pub densite: CoucheDensite,
}

fn un() -> f32 {
    1.0
}

fn est_un(v: &f32) -> bool {
    *v == 1.0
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
    /// Biomes peints, par identifiant (`[a-z0-9_]`). Leur rang dans cet ordre entre dans l'identifiant des
    /// instances (voir [`id_strate`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub biomes: BTreeMap<String, BiomeCarte>,
    /// Densité globale des biomes (0 à 1), réglée dans l'onglet Nature.
    #[serde(default = "un", skip_serializing_if = "est_un")]
    pub densite_globale: f32,
    /// Neige d'altitude (rendu du terrain et arrêt des biomes). Absente : pas de neige d'altitude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub neige: Option<NeigeAltitude>,
    /// Plantes retirées ou posées à la main (sélection et gizmo de l'éditeur). Absent : aucune retouche.
    #[serde(default, skip_serializing_if = "Retouches::est_vide")]
    pub retouches: Retouches,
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
            biomes: BTreeMap::new(),
            densite_globale: 1.0,
            neige: None,
            retouches: Retouches::default(),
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
        self.prereglages.is_empty()
            && self.zones.is_empty()
            && self.pinceaux.is_empty()
            && self.biomes.is_empty()
            && self.neige.is_none()
            && self.retouches.est_vide()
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
            if z.id >= ID_BIOMES {
                return Err(ErreurVegetation::IdentifiantReserve { id: z.id });
            }
            if !vus.insert(z.id) {
                return Err(ErreurVegetation::ZoneEnDouble { id: z.id });
            }
            if !self.prereglages.contains_key(&z.prereglage) {
                return Err(ErreurVegetation::PrereglageInconnu { zone: z.id });
            }
            z.zone().map_err(|e| dans(format!("zone {}", z.id), e))?;
        }
        if self.biomes.len() > MAX_BIOMES {
            return Err(ErreurVegetation::Parametre {
                champ: "nombre de biomes",
                valeur: self.biomes.len() as f32,
            });
        }
        let palettes: BTreeMap<String, Biome> = self
            .biomes
            .iter()
            .map(|(id, b)| (id.clone(), b.biome.clone()))
            .collect();
        valider_biomes(&palettes)?;
        if !(self.densite_globale.is_finite() && (0.0..=1.0).contains(&self.densite_globale)) {
            return Err(ErreurVegetation::Parametre {
                champ: "densite_globale",
                valeur: self.densite_globale,
            });
        }
        if let Some(n) = &self.neige {
            n.valider()?;
        }
        self.retouches.valider()?;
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

    /// Strates de biome prêtes pour le générateur : (identifiant de zone, graine, préréglage, image de densité,
    /// arrêt sous la neige), dans l'ordre des biomes puis des strates. Ne valide pas : appeler [`Self::valider`] à
    /// la lecture.
    pub fn strates(&self) -> Vec<StrateCarte<'_>> {
        let mut v = Vec::new();
        for (rang, (id, b)) in self.biomes.iter().enumerate() {
            if b.densite.is_empty() {
                continue;
            }
            for (i, s) in b.biome.strates.iter().enumerate() {
                v.push(StrateCarte {
                    biome: id,
                    rang_strate: i,
                    id_zone: id_strate(rang, i),
                    graine: crate::hachage::combiner(b.graine, i as u64),
                    prereglage: s.prereglage(&b.biome.nom),
                    densite: &b.densite,
                    neige: if b.biome.arret_neige { self.neige } else { None },
                });
            }
        }
        v
    }
}

/// Une strate de biome de la carte, prête pour [`crate::Generateur::peint`].
#[derive(Debug, Clone)]
pub struct StrateCarte<'a> {
    /// Identifiant du biome.
    pub biome: &'a str,
    /// Rang de la strate dans le biome.
    pub rang_strate: usize,
    /// Identifiant de zone des instances.
    pub id_zone: u32,
    /// Graine de la strate.
    pub graine: u64,
    /// Préréglage équivalent.
    pub prereglage: Prereglage,
    /// Image de densité du biome.
    pub densite: &'a CoucheDensite,
    /// Neige qui arrête la strate.
    pub neige: Option<NeigeAltitude>,
}
