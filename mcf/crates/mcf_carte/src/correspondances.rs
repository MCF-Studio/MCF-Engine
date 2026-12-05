//! Correspondances d'identifiants (`<dossier>/correspondances.json`) : quand un générateur (bâti procédural, réseau
//! refait, import OSM) remplace un élément sans pouvoir garder son [`Id`], il écrit ici la paire `ancien → nouveau`
//! (ou `ancien → supprimé`). Le serveur de jeu, qui attache des données persistantes aux `Id`, migre ses données au
//! chargement d'une nouvelle révision (`mcf/docs/mcf-monde.md`, « Identifiants stables »).
//!
//! Fichier en ajout seul, horodaté. Lecture : [`crate::io::lire_correspondances`]. Les générateurs l'écriront dans
//! une étape suivante ; ce module ne fait que le format et sa validation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::Id;

/// Nom du fichier dans le dossier de carte.
pub const FICHIER: &str = "correspondances.json";
/// Taille maximale du fichier (octets).
pub const MAX_OCTETS: u64 = 16 * 1024 * 1024;
/// Nombre maximal d'entrées.
pub const MAX_ENTREES: usize = 200_000;
/// Longueur maximale d'un horodatage (ISO 8601).
pub const MAX_DATE: usize = 40;
/// Format attendu.
pub const FORMAT: &str = "mcfcorrespondances";
/// Version du format.
pub const VERSION: u32 = 1;

/// Une entrée : `ancien` a été remplacé par `nouveau` (`None` : supprimé sans remplaçant).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entree {
    /// Identifiant remplacé.
    pub ancien: Id,
    /// Remplaçant, ou `None` si l'élément a disparu.
    pub nouveau: Option<Id>,
    /// Horodatage ISO 8601 (UTC conseillé), ex. `2026-12-05T10:00:00Z`.
    pub date: String,
}

/// Table complète.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Correspondances {
    /// Toujours [`FORMAT`].
    pub format: String,
    /// Toujours [`VERSION`].
    pub version: u32,
    /// Entrées, dans l'ordre d'ajout.
    pub entrees: Vec<Entree>,
}

impl Default for Correspondances {
    fn default() -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            entrees: Vec::new(),
        }
    }
}

fn date_valide(d: &str) -> bool {
    !d.is_empty()
        && d.len() <= MAX_DATE
        && d.starts_with(|c: char| c.is_ascii_digit())
        && d.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b':' | b'T' | b'Z' | b'+' | b'.'))
}

impl Correspondances {
    /// Vérifie le format : en-tête, bornes, horodatages, un seul remplacement par ancien identifiant, pas de boucle.
    pub fn valider(&self) -> Result<(), String> {
        if self.format != FORMAT || self.version != VERSION {
            return Err(format!("format attendu : {FORMAT} version {VERSION}"));
        }
        if self.entrees.len() > MAX_ENTREES {
            return Err(format!("trop d'entrées (max {MAX_ENTREES})"));
        }
        let mut suivant = BTreeMap::new();
        for e in &self.entrees {
            if !date_valide(&e.date) {
                return Err(format!("horodatage illisible pour {}", e.ancien));
            }
            if e.nouveau == Some(e.ancien) {
                return Err(format!("{} remplacé par lui-même", e.ancien));
            }
            if suivant.insert(e.ancien, e.nouveau).is_some() {
                return Err(format!("{} remplacé deux fois", e.ancien));
            }
        }
        // Chaînes a → b → c : chacune doit finir (pas de boucle). Temps linéaire : chaque identifiant n'est
        // parcouru qu'une fois (une chaîne qui rejoint une chaîne déjà vérifiée s'arrête là).
        let mut verifie = std::collections::BTreeSet::new();
        for &depart in suivant.keys() {
            let mut chemin = std::collections::BTreeSet::new();
            let mut id = depart;
            while !verifie.contains(&id) {
                if !chemin.insert(id) {
                    return Err(format!("boucle de correspondances depuis {depart}"));
                }
                match suivant.get(&id) {
                    Some(Some(n)) => id = *n,
                    _ => break,
                }
            }
            verifie.extend(chemin);
        }
        Ok(())
    }

    /// Successeur direct de chaque ancien identifiant (table déjà validée).
    pub fn table(&self) -> BTreeMap<Id, Option<Id>> {
        self.entrees.iter().map(|e| (e.ancien, e.nouveau)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entree(a: u64, n: Option<u64>) -> Entree {
        Entree {
            ancien: Id(a),
            nouveau: n.map(Id),
            date: "2026-12-05T10:00:00Z".into(),
        }
    }

    #[test]
    fn chaine_valide_boucle_et_double_refuses() {
        let mut c = Correspondances {
            entrees: vec![entree(1, Some(2)), entree(2, Some(3)), entree(4, None)],
            ..Correspondances::default()
        };
        assert_eq!(c.valider(), Ok(()));
        c.entrees.push(entree(3, Some(1)));
        assert!(c.valider().is_err_and(|e| e.contains("boucle")));
        c.entrees.pop();
        c.entrees.push(entree(1, Some(5)));
        assert!(c.valider().is_err_and(|e| e.contains("deux fois")));
        c.entrees.pop();
        c.entrees.push(entree(6, Some(6)));
        assert!(c.valider().is_err_and(|e| e.contains("lui-même")));
        c.entrees.pop();
        c.entrees.push(Entree {
            date: "hier".into(),
            ..entree(7, None)
        });
        assert!(c.valider().is_err_and(|e| e.contains("horodatage")));
    }

    /// Une chaîne de la taille maximale se valide en temps linéaire (en quadratique : 4 × 10¹⁰ pas).
    #[test]
    fn longue_chaine_lineaire() {
        let n = MAX_ENTREES as u64;
        let mut c = Correspondances {
            entrees: (1..=n).map(|i| entree(i, Some(i + 1))).collect(),
            ..Correspondances::default()
        };
        let t = std::time::Instant::now();
        assert_eq!(c.valider(), Ok(()));
        assert!(t.elapsed().as_secs() < 10, "{:?}", t.elapsed());
        c.entrees[MAX_ENTREES - 1].nouveau = Some(Id(1));
        assert!(c.valider().is_err_and(|e| e.contains("boucle")));
    }

    #[test]
    fn format_strict() {
        let texte = r#"{"format":"mcfcorrespondances","version":1,"entrees":[
            {"ancien":"0000000000000001","nouveau":null,"date":"2026-12-05T10:00:00Z"}]}"#;
        let c: Correspondances = serde_json::from_str(texte).expect("lu");
        assert_eq!(c.valider(), Ok(()));
        let inconnu = texte.replace("\"date\"", "\"autre\":1,\"date\"");
        assert!(serde_json::from_str::<Correspondances>(&inconnu).is_err());
        let version = texte.replace("\"version\":1", "\"version\":2");
        let c: Correspondances = serde_json::from_str(&version).expect("lu");
        assert!(c.valider().is_err());
    }
}
