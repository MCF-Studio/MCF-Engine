//! Lecture de `apparence.json` (livré par le Studio avec chaque corps de base). Fichier **non fiable** :
//! taille bornée, champs inconnus refusés, noms et nombres contrôlés. Une erreur refuse tout le fichier.
//!
//! Format v1 (voir `mcf/docs/apparence-joueur.md`, § 7) :
//! ```json
//! {
//!   "version": 1,
//!   "cibles": [ { "nom": "muscle_plus" }, { "nom": "gras_plus", "max": 0.8 } ],
//!   "decalages_os": { "proportions_plus": { "mixamorig:LeftLeg": [0.0, 0.03, 0.0] } },
//!   "os_hanches": "mixamorig:Hips",
//!   "os_pieds": ["mixamorig:LeftFoot", "mixamorig:RightFoot"],
//!   "coupes": ["courte"], "barbes": ["rasee"],
//!   "couleurs": { "yeux": ["#3b2a1a"] }
//! }
//! ```

use bevy::math::Vec3;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Taille maximale du fichier (octets).
pub const TAILLE_FICHIER_MAX: usize = 64 * 1024;
/// Nombre maximal de cibles par corps (contrat : 40 ; Bevy accepte 256).
pub const CIBLES_MAX: usize = 40;
/// Nombre maximal d'os décalés par cible.
pub const OS_PAR_CIBLE_MAX: usize = 32;
/// Décalage maximal d'un os, par axe, à poids 1 (mètres).
pub const DECALAGE_MAX_M: f32 = 0.25;
/// Longueur maximale d'un nom (cible, os, coupe, couleur).
pub const NOM_MAX: usize = 64;
/// Nombre maximal d'éléments d'une liste du jeu (coupes, barbes, couleurs d'un groupe).
pub const LISTE_MAX: usize = 64;
/// Bornes de l'échelle de taille (squelette entier).
pub const TAILLE_MIN: f32 = 0.92;
/// Voir [`TAILLE_MIN`].
pub const TAILLE_MAX: f32 = 1.08;

/// Erreur de lecture de `apparence.json`.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ErreurDefinition {
    /// Fichier trop gros.
    #[error("apparence.json : {0} octets, maximum {TAILLE_FICHIER_MAX}")]
    TropGros(usize),
    /// JSON invalide ou champ inconnu.
    #[error("apparence.json : JSON invalide : {0}")]
    Json(String),
    /// Version non prise en charge.
    #[error("apparence.json : version {0} inconnue (attendu : 1)")]
    Version(u32),
    /// Trop de cibles, ou aucune.
    #[error("apparence.json : {0} cibles (1 à {CIBLES_MAX})")]
    NombreCibles(usize),
    /// Nom refusé (vide, trop long, caractère interdit).
    #[error("apparence.json : nom refusé : {0:?}")]
    Nom(String),
    /// Cible présente deux fois.
    #[error("apparence.json : cible en double : {0}")]
    Doublon(String),
    /// Bornes invalides (hors 0..1, min > max, défaut hors bornes, valeur non finie).
    #[error("apparence.json : bornes invalides pour {0}")]
    Bornes(String),
    /// Décalage d'os pour une cible inconnue.
    #[error("apparence.json : décalage d'os pour une cible inconnue : {0}")]
    CibleInconnue(String),
    /// Décalage d'os non fini ou trop grand, ou trop d'os.
    #[error("apparence.json : décalage d'os invalide : {cible} / {os}")]
    Decalage {
        /// Cible concernée.
        cible: String,
        /// Os concerné.
        os: String,
    },
    /// Liste du jeu trop longue.
    #[error("apparence.json : liste trop longue : {0}")]
    Liste(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Brut {
    version: u32,
    cibles: Vec<CibleBrute>,
    #[serde(default)]
    decalages_os: BTreeMap<String, BTreeMap<String, [f32; 3]>>,
    os_hanches: Option<String>,
    os_pieds: Option<[String; 2]>,
    #[serde(default)]
    coupes: Vec<String>,
    #[serde(default)]
    barbes: Vec<String>,
    #[serde(default)]
    couleurs: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CibleBrute {
    nom: String,
    #[serde(default)]
    min: Option<f32>,
    #[serde(default)]
    max: Option<f32>,
    #[serde(default)]
    defaut: Option<f32>,
}

/// Une cible de morphose du corps, avec ses bornes.
#[derive(Debug, Clone, PartialEq)]
pub struct Cible {
    /// Nom exact, identique dans le corps et dans chaque vêtement.
    pub nom: String,
    /// Poids minimal (≥ 0).
    pub min: f32,
    /// Poids maximal (≤ 1).
    pub max: f32,
    /// Poids de départ.
    pub defaut: f32,
}

/// Décalage d'un os à poids 1, dans l'espace de translation locale de l'os (repère de son parent), en mètres.
#[derive(Debug, Clone, PartialEq)]
pub struct DecalageOs {
    /// Nom du nœud glTF de l'os.
    pub os: String,
    /// Décalage à poids 1.
    pub vecteur: Vec3,
}

/// Contenu validé de `apparence.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct DefinitionApparence {
    /// Cibles, dans l'ordre du fichier (cet ordre indexe les poids de [`crate::Apparence`]).
    pub cibles: Vec<Cible>,
    /// Décalages d'os, par indice de cible.
    pub decalages: Vec<Vec<DecalageOs>>,
    /// Os des hanches (compensation de hauteur des pieds).
    pub os_hanches: String,
    /// Os des pieds (gauche, droit).
    pub os_pieds: [String; 2],
    /// Coupes de cheveux (lues par le jeu).
    pub coupes: Vec<String>,
    /// Barbes (lues par le jeu).
    pub barbes: Vec<String>,
    /// Couleurs par groupe, en `#rrggbb` (lues par le jeu).
    pub couleurs: BTreeMap<String, Vec<String>>,
}

fn nom_valide(n: &str) -> bool {
    // Lettres, chiffres, `_`, `-`, `.`, `:` (os Mixamo « mixamorig:Hips »). Pas d'espace, pas de contrôle.
    !n.is_empty()
        && n.len() <= NOM_MAX
        && n.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
}

fn controler_nom(n: &str) -> Result<(), ErreurDefinition> {
    if nom_valide(n) {
        Ok(())
    } else {
        Err(ErreurDefinition::Nom(n.chars().take(NOM_MAX).collect()))
    }
}

fn couleur_valide(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

impl DefinitionApparence {
    /// Lit et valide le contenu de `apparence.json`.
    pub fn lire(octets: &[u8]) -> Result<Self, ErreurDefinition> {
        if octets.len() > TAILLE_FICHIER_MAX {
            return Err(ErreurDefinition::TropGros(octets.len()));
        }
        let brut: Brut = serde_json::from_slice(octets).map_err(|e| ErreurDefinition::Json(e.to_string()))?;
        if brut.version != 1 {
            return Err(ErreurDefinition::Version(brut.version));
        }
        if brut.cibles.is_empty() || brut.cibles.len() > CIBLES_MAX {
            return Err(ErreurDefinition::NombreCibles(brut.cibles.len()));
        }
        let mut cibles = Vec::with_capacity(brut.cibles.len());
        for c in brut.cibles {
            controler_nom(&c.nom)?;
            if cibles.iter().any(|x: &Cible| x.nom == c.nom) {
                return Err(ErreurDefinition::Doublon(c.nom));
            }
            let min = c.min.unwrap_or(0.0);
            let max = c.max.unwrap_or(1.0);
            let defaut = c.defaut.unwrap_or(min);
            let ok = [min, max, defaut]
                .iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
                && min <= max
                && (min..=max).contains(&defaut);
            if !ok {
                return Err(ErreurDefinition::Bornes(c.nom));
            }
            cibles.push(Cible {
                nom: c.nom,
                min,
                max,
                defaut,
            });
        }
        let mut decalages = vec![Vec::new(); cibles.len()];
        for (cible, os) in brut.decalages_os {
            let Some(i) = cibles.iter().position(|c| c.nom == cible) else {
                return Err(ErreurDefinition::CibleInconnue(
                    cible.chars().take(NOM_MAX).collect(),
                ));
            };
            if os.len() > OS_PAR_CIBLE_MAX {
                return Err(ErreurDefinition::Decalage {
                    cible,
                    os: format!("{} os", os.len()),
                });
            }
            for (nom_os, v) in os {
                controler_nom(&nom_os)?;
                if !v.iter().all(|x| x.is_finite() && x.abs() <= DECALAGE_MAX_M) {
                    return Err(ErreurDefinition::Decalage { cible, os: nom_os });
                }
                decalages[i].push(DecalageOs {
                    os: nom_os,
                    vecteur: Vec3::from_array(v),
                });
            }
        }
        let os_hanches = brut.os_hanches.unwrap_or_else(|| "mixamorig:Hips".to_owned());
        controler_nom(&os_hanches)?;
        let os_pieds = brut
            .os_pieds
            .unwrap_or_else(|| ["mixamorig:LeftFoot".to_owned(), "mixamorig:RightFoot".to_owned()]);
        for p in &os_pieds {
            controler_nom(p)?;
        }
        for (nom, liste) in [("coupes", &brut.coupes), ("barbes", &brut.barbes)] {
            if liste.len() > LISTE_MAX {
                return Err(ErreurDefinition::Liste(nom.to_owned()));
            }
            for n in liste {
                controler_nom(n)?;
            }
        }
        if brut.couleurs.len() > LISTE_MAX {
            return Err(ErreurDefinition::Liste("couleurs".to_owned()));
        }
        for (groupe, liste) in &brut.couleurs {
            controler_nom(groupe)?;
            if liste.len() > LISTE_MAX {
                return Err(ErreurDefinition::Liste(groupe.clone()));
            }
            if let Some(c) = liste.iter().find(|c| !couleur_valide(c)) {
                return Err(ErreurDefinition::Nom(c.chars().take(NOM_MAX).collect()));
            }
        }
        Ok(Self {
            cibles,
            decalages,
            os_hanches,
            os_pieds,
            coupes: brut.coupes,
            barbes: brut.barbes,
            couleurs: brut.couleurs,
        })
    }

    /// Indice d'une cible par son nom.
    pub fn indice(&self, nom: &str) -> Option<usize> {
        self.cibles.iter().position(|c| c.nom == nom)
    }

    /// Noms de tous les os décalés par au moins une cible (sans doublon, ordre stable).
    pub fn os_decales(&self) -> Vec<&str> {
        let mut v: Vec<&str> = Vec::new();
        for d in self.decalages.iter().flatten() {
            if !v.contains(&d.os.as_str()) {
                v.push(&d.os);
            }
        }
        v
    }

    /// Décalage total d'un os pour des poids donnés (indexés comme [`Self::cibles`]).
    pub fn decalage_os(&self, os: &str, poids: &[f32]) -> Vec3 {
        self.decalages
            .iter()
            .zip(poids)
            .flat_map(|(ds, &p)| ds.iter().filter(move |d| d.os == os).map(move |d| d.vecteur * p))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BON: &str = r##"{
        "version": 1,
        "cibles": [ { "nom": "muscle_plus" }, { "nom": "gras_plus", "max": 0.8, "defaut": 0.2 },
                    { "nom": "proportions_plus" } ],
        "decalages_os": { "proportions_plus": { "mixamorig:LeftLeg": [0.0, 0.03, 0.0],
                                                "mixamorig:RightLeg": [0.0, 0.03, 0.0] } },
        "coupes": ["courte"], "couleurs": { "yeux": ["#3b2a1a"] }
    }"##;

    #[test]
    fn lit_un_fichier_valide() {
        let d = DefinitionApparence::lire(BON.as_bytes()).expect("valide");
        assert_eq!(d.cibles.len(), 3);
        assert_eq!(d.cibles[1].max, 0.8);
        assert_eq!(d.cibles[1].defaut, 0.2);
        assert_eq!(d.os_hanches, "mixamorig:Hips");
        assert_eq!(d.os_decales(), vec!["mixamorig:LeftLeg", "mixamorig:RightLeg"]);
        let v = d.decalage_os("mixamorig:LeftLeg", &[1.0, 1.0, 0.5]);
        assert!((v - Vec3::new(0.0, 0.015, 0.0)).length() < 1e-6);
    }

    fn refuse(json: &str) -> ErreurDefinition {
        DefinitionApparence::lire(json.as_bytes()).expect_err("doit être refusé")
    }

    #[test]
    fn refuse_les_fichiers_pieges() {
        assert!(matches!(
            refuse(r#"{"version":1,"cibles":[{"nom":"a"}],"x":1}"#),
            ErreurDefinition::Json(_)
        ));
        assert_eq!(
            refuse(r#"{"version":2,"cibles":[{"nom":"a"}]}"#),
            ErreurDefinition::Version(2)
        );
        assert_eq!(
            refuse(r#"{"version":1,"cibles":[]}"#),
            ErreurDefinition::NombreCibles(0)
        );
        assert!(matches!(
            refuse(r#"{"version":1,"cibles":[{"nom":"a b"}]}"#),
            ErreurDefinition::Nom(_)
        ));
        assert!(matches!(
            refuse(r#"{"version":1,"cibles":[{"nom":"a"},{"nom":"a"}]}"#),
            ErreurDefinition::Doublon(_)
        ));
        assert!(matches!(
            refuse(r#"{"version":1,"cibles":[{"nom":"a","max":2}]}"#),
            ErreurDefinition::Bornes(_)
        ));
        assert!(matches!(
            refuse(r#"{"version":1,"cibles":[{"nom":"a","min":0.6,"max":0.5}]}"#),
            ErreurDefinition::Bornes(_)
        ));
        assert!(matches!(
            refuse(r#"{"version":1,"cibles":[{"nom":"a","defaut":0.9,"max":0.5}]}"#),
            ErreurDefinition::Bornes(_)
        ));
        assert!(matches!(
            refuse(r#"{"version":1,"cibles":[{"nom":"a"}],"decalages_os":{"b":{"os":[0,0,0]}}}"#),
            ErreurDefinition::CibleInconnue(_)
        ));
        assert!(matches!(
            refuse(r#"{"version":1,"cibles":[{"nom":"a"}],"decalages_os":{"a":{"os":[0,1.0,0]}}}"#),
            ErreurDefinition::Decalage { .. }
        ));
        assert!(matches!(
            refuse(r##"{"version":1,"cibles":[{"nom":"a"}],"couleurs":{"yeux":["#12345g"]}}"##),
            ErreurDefinition::Nom(_)
        ));
        // NaN n'existe pas en JSON ; un nombre énorme devient infini et doit être refusé.
        assert!(matches!(
            refuse(r#"{"version":1,"cibles":[{"nom":"a","max":1e999}]}"#),
            ErreurDefinition::Json(_) | ErreurDefinition::Bornes(_)
        ));
        let gros = format!(
            r#"{{"version":1,"cibles":[{{"nom":"a"}}],"coupes":["{}"]}}"#,
            "x".repeat(TAILLE_FICHIER_MAX)
        );
        assert!(matches!(refuse(&gros), ErreurDefinition::TropGros(_)));
        let trop: Vec<String> = (0..=CIBLES_MAX).map(|i| format!(r#"{{"nom":"c{i}"}}"#)).collect();
        assert_eq!(
            refuse(&format!(r#"{{"version":1,"cibles":[{}]}}"#, trop.join(","))),
            ErreurDefinition::NombreCibles(CIBLES_MAX + 1)
        );
    }
}
