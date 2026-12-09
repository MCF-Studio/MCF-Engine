//! Bibliothèque des modèles du décor, pour le rendu (B-05) : catalogue [`FICHIER_BIBLIOTHEQUE`] et modèles sous
//! [`DOSSIER_BIBLIOTHEQUE`], dans [`crate::Options::racine_decor`], en lecture seule.
//!
//! Menaces (spec, « Étape 4 / B-05 ») : mêmes mesures que pour les modèles de bâtiments (catalogue plafonné et validé
//! par `mcf_carte`, chemins `chemin_sur`, aucun lien sous la racine, chemin résolu confiné). Différence voulue : le
//! décor n'a pas de collision (le serveur et le client ne peuvent pas diverger), donc un modèle inconnu ou absent ne
//! refuse pas le monde : l'objet n'est pas affiché et son modèle est listé
//! ([`crate::Monde::modeles_decor_absents`]). Un catalogue illisible ou refusé refuse le monde : l'hôte a demandé le
//! décor, il ne doit pas disparaître en silence.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mcf_carte::Bibliotheque;
use mcf_carte::bibliotheque::MAX_OCTETS;

use crate::modeles::{fichier_confine, pas_lien};

/// Catalogue de la bibliothèque dans la racine du décor (le même que celui de l'éditeur, dans ses `assets`).
pub const FICHIER_BIBLIOTHEQUE: &str = "bibliotheque.json";
/// Dossier des modèles du décor dans la racine (les chemins du catalogue sont relatifs à ce dossier).
pub const DOSSIER_BIBLIOTHEQUE: &str = "bibliotheque";

/// Modèles du décor demandés par la carte : chemin relatif (sous [`DOSSIER_BIBLIOTHEQUE`]) de ceux qui sont
/// présents et sûrs, et liste des autres.
#[derive(Debug, Default)]
pub(crate) struct ModelesDecor {
    /// Identifiant de modèle → chemin relatif (séparateur `/`).
    pub(crate) chemins: BTreeMap<String, String>,
    /// Identifiants inconnus du catalogue, ou dont le fichier manque ou est refusé.
    pub(crate) absents: BTreeSet<String>,
}

/// Lit le catalogue de `racine` et cherche le modèle de chaque identifiant `voulu` (chacun une fois). Aucun voulu :
/// rien n'est lu.
pub(crate) fn charger<'a>(
    racine: &Path,
    voulus: impl IntoIterator<Item = &'a str>,
) -> Result<ModelesDecor, String> {
    let voulus: BTreeSet<&str> = voulus.into_iter().collect();
    if voulus.is_empty() {
        return Ok(ModelesDecor::default());
    }
    let chemin = racine.join(FICHIER_BIBLIOTHEQUE);
    let meta = pas_lien(&chemin)?;
    if !meta.is_file() || meta.len() > MAX_OCTETS {
        return Err(format!(
            "{} : pas un fichier ordinaire ou trop gros (max {MAX_OCTETS} octets)",
            chemin.display()
        ));
    }
    let texte = std::fs::read_to_string(&chemin).map_err(|e| format!("{} : {e}", chemin.display()))?;
    let biblio = Bibliotheque::depuis_json(&texte).map_err(|e| format!("{} : {e}", chemin.display()))?;
    let dossier = racine.join(DOSSIER_BIBLIOTHEQUE);
    // Dossier des modèles absent : tous les modèles sont absents (la carte s'ouvre, sans décor visible).
    let reelle = dossier.canonicalize().ok();
    let mut m = ModelesDecor::default();
    for id in voulus {
        let present = biblio.chercher_id(id).filter(|o| {
            reelle
                .as_deref()
                .is_some_and(|r| fichier_confine(&dossier, r, &o.fichier).is_ok())
        });
        match present {
            Some(o) => {
                m.chemins.insert(id.to_owned(), o.fichier.clone());
            }
            None => {
                m.absents.insert(id.to_owned());
            }
        }
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Dossier temporaire propre au test.
    fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcf_monde_decor_{nom}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(DOSSIER_BIBLIOTHEQUE).join("arbres")).expect("dossier");
        d
    }

    fn catalogue(fichier: &str) -> String {
        format!(
            r#"{{"format":"mcfbibliotheque","version":1,"sections":[{{"id":"nature","nom":"Nature","icone":"",
            "familles":[{{"id":"arbres","nom":"Arbres","objets":[{{"id":"chene","nom":"Chêne",
            "fichier":"{fichier}","mots":[]}}]}}]}}]}}"#
        )
    }

    #[test]
    fn trouve_les_modeles_presents_et_liste_les_autres() {
        let d = dossier("ok");
        std::fs::write(d.join(FICHIER_BIBLIOTHEQUE), catalogue("arbres/chene.glb")).expect("catalogue");
        std::fs::write(
            d.join(DOSSIER_BIBLIOTHEQUE).join("arbres").join("chene.glb"),
            b"x",
        )
        .expect("modèle");
        let m = charger(&d, ["chene", "inconnu", "chene"]).expect("chargé");
        assert_eq!(
            m.chemins.get("chene").map(String::as_str),
            Some("arbres/chene.glb")
        );
        assert_eq!(m.absents.iter().collect::<Vec<_>>(), ["inconnu"]);
        // Aucun modèle voulu : rien n'est lu (pas même le catalogue).
        assert!(charger(&d.join("absent"), std::iter::empty()).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn fichier_absent_ou_dossier_ne_refuse_pas_le_monde() {
        let d = dossier("absent");
        std::fs::write(d.join(FICHIER_BIBLIOTHEQUE), catalogue("arbres/chene.glb")).expect("catalogue");
        let m = charger(&d, ["chene"]).expect("chargé");
        assert!(m.chemins.is_empty());
        assert!(m.absents.contains("chene"));
        // Un dossier à la place du fichier : absent.
        std::fs::create_dir_all(d.join(DOSSIER_BIBLIOTHEQUE).join("arbres").join("chene.glb"))
            .expect("dossier");
        let m = charger(&d, ["chene"]).expect("chargé");
        assert!(m.absents.contains("chene"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn catalogue_absent_illisible_ou_piege_refuse() {
        let d = dossier("refus");
        assert!(charger(&d, ["chene"]).is_err(), "catalogue absent");
        std::fs::write(d.join(FICHIER_BIBLIOTHEQUE), "{pas du json").expect("catalogue");
        assert!(charger(&d, ["chene"]).is_err(), "catalogue illisible");
        // Chemin qui sort du dossier : refusé dès la validation du catalogue (`chemin_sur`).
        std::fs::write(d.join(FICHIER_BIBLIOTHEQUE), catalogue("../chene.glb")).expect("catalogue");
        assert!(charger(&d, ["chene"]).is_err(), "chemin hors du dossier");
        let _ = std::fs::remove_dir_all(&d);
    }
}
