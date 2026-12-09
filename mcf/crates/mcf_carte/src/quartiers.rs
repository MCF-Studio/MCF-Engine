//! Quartiers (`quartiers.json`) : affectation des îlots à une famille et une densité, zones libres hors réseau.
//!
//! Une affectation retient un **point repère** (là où l'auteur a cliqué) plutôt qu'un identifiant d'îlot : l'îlot
//! qui contient ce point hérite de l'affectation, même après une retouche du réseau.
//!
//! Version 2 (besoin B-08 du jeu) : nom facultatif des quartiers ; type de jeu et propriétés bornées des zones libres
//! (mêmes bornes que les marqueurs, `crate::paysage`). Lus par le jeu (`mcf_monde::Monde::quartier_en`, `zones_en`).

use std::collections::BTreeMap;

use mcf_geo::P2;
use serde::{Deserialize, Serialize};

use crate::gabarits::{Densite, Famille};
use crate::ids::Id;
use crate::manifeste::Manifeste;

/// Valeur du champ `format`.
pub const FORMAT: &str = "mcfquartiers";
/// Version écrite.
pub const VERSION: u32 = 2;
/// Versions lues (1 : sans nom, type ni propriétés).
pub const VERSIONS_LUES: [u32; 2] = [1, 2];
/// Affectations et zones maximum.
pub const MAX_ELEMENTS: usize = 20_000;
/// Sommets maximum d'une zone libre.
pub const MAX_SOMMETS: usize = 500;

/// Un îlot affecté.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Affectation {
    /// Point repère dans l'îlot.
    pub repere: P2,
    /// Famille.
    pub famille: Famille,
    /// Densité.
    pub densite: Densite,
    /// Nom affiché (facultatif, version 2).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub nom: String,
}

/// Une zone dessinée librement (port, zone industrielle sans rues internes, champs…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneLibre {
    /// Contour.
    pub polygone: Vec<P2>,
    /// Famille.
    pub famille: Famille,
    /// Densité.
    pub densite: Densite,
    /// Nom affiché (facultatif, version 2).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub nom: String,
    /// Type de jeu (identifiant sûr, `crate::paysage::MAX_TYPE` octets au plus) ; vide : simple zone de quartier.
    /// Version 2.
    #[serde(default, rename = "type", skip_serializing_if = "String::is_empty")]
    pub genre: String,
    /// Propriétés de jeu, bornes de `crate::paysage` ; le moteur ne leur donne aucun sens. Version 2.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub proprietes: BTreeMap<String, String>,
}

/// Tous les quartiers d'une carte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quartiers {
    /// Toujours `mcfquartiers`.
    pub format: String,
    /// Version.
    pub version: u32,
    /// Îlots affectés.
    pub affectations: BTreeMap<Id, Affectation>,
    /// Zones libres.
    pub zones: BTreeMap<Id, ZoneLibre>,
}

impl Default for Quartiers {
    fn default() -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            affectations: BTreeMap::new(),
            zones: BTreeMap::new(),
        }
    }
}

impl Quartiers {
    /// Vérifie les quartiers.
    pub fn valider(&self, m: &Manifeste) -> Result<(), String> {
        if self.format != FORMAT || !VERSIONS_LUES.contains(&self.version) {
            return Err(format!(
                "format attendu « {FORMAT} » en version {VERSIONS_LUES:?}"
            ));
        }
        if self.version == 1
            && (self.affectations.values().any(|a| !a.nom.is_empty())
                || self
                    .zones
                    .values()
                    .any(|z| !z.nom.is_empty() || !z.genre.is_empty() || !z.proprietes.is_empty()))
        {
            return Err("quartiers v1 avec nom, type ou propriétés (réservés à la v2)".into());
        }
        if self.affectations.len() + self.zones.len() > MAX_ELEMENTS {
            return Err("trop de quartiers".into());
        }
        for (id, a) in &self.affectations {
            if !m.contient(a.repere) {
                return Err(format!("affectation {id} hors de la carte"));
            }
            crate::paysage::valider_nom_facultatif(&a.nom).map_err(|e| format!("affectation {id} : {e}"))?;
        }
        for (id, z) in &self.zones {
            if z.polygone.len() > MAX_SOMMETS
                || z.polygone.iter().any(|p| !m.contient(*p))
                || !mcf_geo::polygone::est_simple(&z.polygone)
            {
                return Err(format!(
                    "zone {id} : contour invalide (hors carte, croisé ou trop long)"
                ));
            }
            crate::paysage::valider_nom_facultatif(&z.nom)
                .and_then(|()| crate::paysage::valider_genre(&z.genre))
                .and_then(|()| crate::paysage::valider_proprietes(&z.proprietes))
                .map_err(|e| format!("zone {id} : {e}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone() -> ZoneLibre {
        ZoneLibre {
            polygone: vec![[0.0, 0.0], [50.0, 0.0], [50.0, 50.0], [0.0, 50.0]],
            famille: Famille::Activite,
            densite: Densite::Faible,
            nom: "Port de Kavala".into(),
            genre: "port".into(),
            proprietes: [("peche".to_owned(), "oui".to_owned())].into(),
        }
    }

    #[test]
    fn zone_typee_bornee_et_versions() {
        let m = Manifeste::nouveau("q", 512.0);
        let mut q = Quartiers::default();
        q.zones.insert(Id::nouveau(), zone());
        q.valider(&m).expect("valide");
        let json = serde_json::to_string(&q).expect("json");
        assert!(json.contains(r#""type":"port""#), "{json}");
        assert_eq!(serde_json::from_str::<Quartiers>(&json).expect("relu"), q);
        let pieges: [fn(&mut ZoneLibre); 4] = [
            |z| z.genre = "Port!".into(),
            |z| {
                z.proprietes
                    .insert("peche".into(), "x".repeat(crate::paysage::MAX_VALEUR + 1));
            },
            |z| z.nom = format!("a{}b", char::from(7u8)),
            |z| z.nom = "n".repeat(crate::paysage::MAX_NOM + 1),
        ];
        for piege in pieges {
            let mut r = q.clone();
            r.zones.values_mut().for_each(piege);
            assert!(r.valider(&m).is_err());
        }
        let mut r = q.clone();
        r.version = 1;
        assert!(r.valider(&m).is_err(), "v1 avec type");
        r.zones.values_mut().for_each(|z| {
            z.nom.clear();
            z.genre.clear();
            z.proprietes.clear();
        });
        r.valider(&m).expect("v1 simple");
        let v1 = r#"{"format":"mcfquartiers","version":1,"affectations":{},"zones":{}}"#;
        serde_json::from_str::<Quartiers>(v1)
            .expect("v1 lue")
            .valider(&m)
            .expect("v1 valide");
    }
}
