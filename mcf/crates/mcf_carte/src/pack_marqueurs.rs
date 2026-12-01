//! Catalogue du pack de marqueurs (`catalogue.json` écrit par `tools/marqueurs_pack.py`) : icônes blanches d'un
//! atlas, recolorées à l'affichage. Lecture bornée et validée (taille, nombre d'icônes, identifiants sûrs, rectangles
//! dans l'atlas, pas de doublon) : l'éditeur et le jeu lisent le même fichier.

use std::path::Path;

use serde::Deserialize;

/// Taille maximale du fichier.
pub const TAILLE_MAX: u64 = 1024 * 1024;
/// Icônes au plus.
pub const ICONES_MAX: usize = 4096;

/// Le fichier.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fichier {
    /// Toujours `mcfmarqueurs`.
    pub format: String,
    /// Toujours 1.
    pub version: u32,
    /// Taille de l'atlas (pixels).
    pub atlas: [u32; 2],
    /// Familles, dans l'ordre du pack.
    pub categories: Vec<CategorieFichier>,
    /// Icônes, dans l'ordre du pack.
    pub icones: Vec<IconeFichier>,
}

/// Une famille d'icônes.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CategorieFichier {
    /// Identifiant.
    pub id: String,
    /// Nom affiché.
    pub nom: String,
}

/// Une icône : son rectangle dans l'atlas.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IconeFichier {
    /// Identifiant (enregistré dans les cartes).
    pub id: String,
    /// Nom affiché.
    pub nom: String,
    /// Famille.
    pub categorie: String,
    /// Coin gauche (pixels).
    pub x: u32,
    /// Coin haut (pixels).
    pub y: u32,
    /// Largeur (pixels).
    pub l: u32,
    /// Hauteur (pixels).
    pub h: u32,
}

impl Fichier {
    /// Vérifie le catalogue.
    pub fn valider(&self) -> Result<(), String> {
        if self.format != "mcfmarqueurs" || self.version != 1 {
            return Err("format attendu « mcfmarqueurs » v1".into());
        }
        if self.icones.len() > ICONES_MAX || self.atlas[0] == 0 || self.atlas[1] == 0 {
            return Err("catalogue hors bornes".into());
        }
        let mut vus = std::collections::BTreeSet::new();
        for i in &self.icones {
            let dedans = i.x.checked_add(i.l).is_some_and(|x| x <= self.atlas[0])
                && i.y.checked_add(i.h).is_some_and(|y| y <= self.atlas[1]);
            if !crate::manifeste::nom_sur(&i.id)
                || !dedans
                || i.nom.chars().count() > 64
                || i.nom.chars().any(char::is_control)
                || !vus.insert(i.id.as_str())
            {
                return Err(format!("icône invalide : {:?}", i.id));
            }
        }
        Ok(())
    }
}

/// Lit et valide le catalogue.
pub fn lire(chemin: &Path) -> Result<Fichier, String> {
    let taille = std::fs::metadata(chemin).map_err(|e| e.to_string())?.len();
    if taille > TAILLE_MAX {
        return Err("catalogue trop gros".into());
    }
    let texte = std::fs::read_to_string(chemin).map_err(|e| e.to_string())?;
    let f: Fichier = serde_json::from_str(&texte).map_err(|e| e.to_string())?;
    f.valider()?;
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieges_refuses() {
        let icone = |id: &str, x: u32| IconeFichier {
            id: id.into(),
            nom: "x".into(),
            categorie: "c".into(),
            x,
            y: 0,
            l: 64,
            h: 64,
        };
        let f = |icones| Fichier {
            format: "mcfmarqueurs".into(),
            version: 1,
            atlas: [128, 64],
            categories: Vec::new(),
            icones,
        };
        assert!(f(vec![icone("a", 0), icone("b", 64)]).valider().is_ok());
        assert!(f(vec![icone("../x", 0)]).valider().is_err(), "chemin");
        assert!(f(vec![icone("a", 100)]).valider().is_err(), "hors atlas");
        assert!(f(vec![icone("a", u32::MAX)]).valider().is_err(), "débordement");
        assert!(
            f(vec![icone("a", 0), icone("a", 64)]).valider().is_err(),
            "doublon"
        );
        assert!(
            serde_json::from_str::<Fichier>(
                r#"{"format":"mcfmarqueurs","version":1,"atlas":[1,1],"categories":[],"icones":[],"x":1}"#
            )
            .is_err()
        );
    }
}
