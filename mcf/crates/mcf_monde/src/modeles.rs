//! Bibliothèque des modèles de bâtiments, pour leurs collisions (B-03 étape b) : catalogue `catalogue.json` et
//! fichiers `.glb` sous [`crate::Options::racine_modeles`], en lecture seule.
//!
//! Menaces (spec, « Étape 2 / B-03 ») : catalogue plafonné et validé par `mcf_carte` (chemins `fichier_sur` :
//! relatifs, sans `..`) ; aucun lien symbolique sous la racine ; chemin résolu confiné à la racine ; `.glb` lu par
//! [`crate::glb`] (plafonds, bornes, nombres finis). Une fiche inconnue ou un modèle illisible refuse le monde : le
//! serveur et le client ne doivent jamais construire deux index différents en silence.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mcf_carte::catalogue::MAX_OCTETS;
use mcf_carte::{CatalogueBatiments, Fiche};

use crate::glb::{self, LimitesGlb, ModeleGlb};

/// Nom du catalogue dans la racine des modèles (le même que celui de l'éditeur).
pub const FICHIER_CATALOGUE: &str = "catalogue.json";

/// Fiches utilisées par la carte, avec les maillages `-col`, les portes et les panneaux cassables de leur modèle.
#[derive(Debug, Default)]
pub(crate) struct Modeles {
    fiches: BTreeMap<String, (Fiche, Arc<ModeleGlb>)>,
    /// Panneaux cassables refusés (fiche, nœud, raison), en nombre borné par modèle. Vide sans la lecture des
    /// panneaux.
    avis_panneaux: Vec<String>,
}

pub(crate) fn pas_lien(chemin: &Path) -> Result<std::fs::Metadata, String> {
    let m = std::fs::symlink_metadata(chemin).map_err(|e| format!("{} : {e}", chemin.display()))?;
    if m.file_type().is_symlink() {
        return Err(format!("{} : lien symbolique refusé", chemin.display()));
    }
    Ok(m)
}

impl Modeles {
    /// Lit le catalogue et les modèles des fiches `voulues` (chacune une fois). `panneaux` : lire aussi les
    /// panneaux cassables ([`glb::lire_modele_panneaux`], [`crate::Options::panneaux_cassables`]) ; sinon la
    /// lecture est celle d'avant l'étape 8 de la destruction.
    pub(crate) fn charger<'a>(
        racine: &Path,
        voulues: impl IntoIterator<Item = &'a str>,
        limites: &LimitesGlb,
        panneaux: bool,
    ) -> Result<Modeles, String> {
        let voulues: BTreeSet<&str> = voulues.into_iter().collect();
        if voulues.is_empty() {
            return Ok(Modeles::default());
        }
        let racine_reelle = racine
            .canonicalize()
            .map_err(|e| format!("{} : {e}", racine.display()))?;
        let chemin = racine.join(FICHIER_CATALOGUE);
        let meta = pas_lien(&chemin)?;
        if !meta.is_file() || meta.len() > MAX_OCTETS {
            return Err(format!(
                "{} : pas un fichier ordinaire ou trop gros (max {MAX_OCTETS} octets)",
                chemin.display()
            ));
        }
        let texte = std::fs::read_to_string(&chemin).map_err(|e| format!("{} : {e}", chemin.display()))?;
        let catalogue = CatalogueBatiments::lire(&texte)?;
        let mut fiches = BTreeMap::new();
        let mut avis_panneaux = Vec::new();
        for id in voulues {
            let fiche = catalogue
                .fiches
                .iter()
                .find(|f| f.id == id)
                .ok_or_else(|| format!("fiche {id:?} absente du catalogue"))?;
            let (modele, avis) = lire_modele(racine, &racine_reelle, &fiche.fichier, limites, panneaux)
                .map_err(|e| format!("fiche {id:?} : {e}"))?;
            avis_panneaux.extend(avis.into_iter().map(|a| format!("fiche {id:?} : {a}")));
            fiches.insert(id.to_owned(), (fiche.clone(), Arc::new(modele)));
        }
        Ok(Modeles {
            fiches,
            avis_panneaux,
        })
    }

    /// Modèles déjà lus (tests).
    #[cfg(test)]
    pub(crate) fn depuis(fiches: BTreeMap<String, (Fiche, Arc<ModeleGlb>)>) -> Modeles {
        Modeles {
            fiches,
            avis_panneaux: Vec::new(),
        }
    }

    /// Panneaux cassables refusés à la lecture des modèles (fiche, nœud, raison).
    pub(crate) fn avis_panneaux(&self) -> &[String] {
        &self.avis_panneaux
    }

    /// Fiche `id` et son modèle (maillages `-col`, portes).
    pub(crate) fn fiche(&self, id: &str) -> Option<&(Fiche, Arc<ModeleGlb>)> {
        self.fiches.get(id)
    }

    /// Fiches dont le modèle n'a aucun `-col` fixe (E-42) : leurs bâtiments sont des blocs pleins, au rendu comme
    /// dans l'index des collisions ([`crate::collisions::en_modele`]).
    pub(crate) fn fiches_en_bloc(&self) -> BTreeSet<String> {
        self.fiches
            .iter()
            .filter(|(_, (_, modele))| !crate::collisions::a_col_fixe(&modele.cols))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Fiches lues (celles de la carte), sans leurs maillages : gardées par le monde pour le rendu (B-05).
    pub(crate) fn fiches(&self) -> BTreeMap<String, Fiche> {
        self.fiches
            .iter()
            .map(|(id, (f, _))| (id.clone(), f.clone()))
            .collect()
    }
}

/// Fichier `fichier` (chemin relatif déjà validé : segments sûrs, séparés par `/`) sous `racine` : aucun segment
/// n'est un lien, le dernier est un fichier ordinaire, et le chemin résolu reste dans `racine_reelle` (la racine
/// résolue). Rend le chemin résolu. La racine elle-même est donnée par l'hôte : elle peut être un lien.
pub(crate) fn fichier_confine(racine: &Path, racine_reelle: &Path, fichier: &str) -> Result<PathBuf, String> {
    let mut chemin = PathBuf::from(racine);
    let mut meta = None;
    for segment in fichier.split('/') {
        chemin.push(segment);
        meta = Some(pas_lien(&chemin)?);
    }
    if !meta.is_some_and(|m| m.is_file()) {
        return Err(format!("{} : pas un fichier ordinaire", chemin.display()));
    }
    let reel = chemin
        .canonicalize()
        .map_err(|e| format!("{} : {e}", chemin.display()))?;
    if !reel.starts_with(racine_reelle) {
        return Err(format!("{} : hors de la racine des modèles", chemin.display()));
    }
    Ok(reel)
}

/// Portes du modèle de `fiche` sous `racine`, lues avec les contrôles du monde (chemin confiné à la racine, aucun
/// lien, plafonds de `limites`). Modèle sans `-col` fixe : aucune porte, le bâtiment est un bloc plein
/// (`a_col_fixe`, E-42). Avec [`crate::portes_posees`], l'éditeur obtient les portes de
/// [`crate::Monde::portes`] sans construire de monde.
pub fn lire_portes_modele(
    racine: &Path,
    fiche: &Fiche,
    limites: &LimitesGlb,
) -> Result<Vec<glb::PorteGlb>, String> {
    let racine_reelle = racine
        .canonicalize()
        .map_err(|e| format!("{} : {e}", racine.display()))?;
    let (m, _) = lire_modele(racine, &racine_reelle, &fiche.fichier, limites, false)?;
    Ok(if crate::collisions::a_col_fixe(&m.cols) {
        m.portes
    } else {
        Vec::new()
    })
}

/// Lit les `-col` et les portes du modèle `fichier` (chemin `fichier_sur`, validé par le catalogue). `panneaux` :
/// lire aussi les panneaux cassables ; rend alors leurs avis de refus.
fn lire_modele(
    racine: &Path,
    racine_reelle: &Path,
    fichier: &str,
    limites: &LimitesGlb,
    panneaux: bool,
) -> Result<(ModeleGlb, Vec<String>), String> {
    let reel = fichier_confine(racine, racine_reelle, fichier)?;
    let chemin = &reel;
    let mut f = std::fs::File::open(&reel).map_err(|e| format!("{} : {e}", chemin.display()))?;
    let taille = f
        .metadata()
        .map_err(|e| format!("{} : {e}", chemin.display()))?
        .len();
    let lu = if panneaux {
        glb::lire_modele_panneaux(&mut f, taille, limites)
    } else {
        glb::lire_modele(&mut f, taille, limites).map(|m| (m, Vec::new()))
    };
    lu.map_err(|e| format!("{} : {e}", chemin.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glb::tests::{glb, json, tampon};

    /// Dossier temporaire propre au test.
    fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mcf_monde_modeles_{nom}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sous")).expect("dossier");
        d
    }

    fn catalogue(fichier: &str) -> String {
        format!(
            r#"{{"format":"mcfcatalogue_batiments","version":1,"fiches":[{{"id":"boite","nom":"Boîte",
            "famille":"residentiel","fichier":"{fichier}","largeur_m":2.0,"profondeur_m":2.0,"hauteur_m":3.0,
            "centre_m":[0.0,0.0]}}]}}"#
        )
    }

    fn modele() -> Vec<u8> {
        let (b, lp, li) = tampon(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]], &[0, 1, 2]);
        glb(&json(r#"[{"name":"Sol-col","mesh":0}]"#, 3, lp, 3, li), &b)
    }

    #[test]
    fn lit_le_catalogue_et_les_modeles_voulus() {
        let d = dossier("ok");
        std::fs::write(d.join(FICHIER_CATALOGUE), catalogue("sous/boite.glb")).expect("catalogue");
        std::fs::write(d.join("sous").join("boite.glb"), modele()).expect("modèle");
        let m = Modeles::charger(&d, ["boite", "boite"], &LimitesGlb::default(), false).expect("chargé");
        let (fiche, modele) = m.fiche("boite").expect("fiche");
        assert_eq!(fiche.id, "boite");
        assert_eq!(modele.cols.len(), 1);
        assert_eq!(modele.cols[0].triangles.len(), 1);
        assert!(modele.portes.is_empty());
        // Aucune fiche voulue : rien n'est lu (pas même le catalogue).
        assert!(
            Modeles::charger(
                &d.join("absent"),
                std::iter::empty(),
                &LimitesGlb::default(),
                false
            )
            .is_ok()
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn refuse_fiche_inconnue_modele_absent_ou_pieges() {
        let d = dossier("refus");
        std::fs::write(d.join(FICHIER_CATALOGUE), catalogue("sous/boite.glb")).expect("catalogue");
        let lim = LimitesGlb::default();
        let e = Modeles::charger(&d, ["autre"], &lim, false).expect_err("fiche inconnue");
        assert!(e.contains("absente du catalogue"), "{e}");
        assert!(
            Modeles::charger(&d, ["boite"], &lim, false).is_err(),
            "modèle absent"
        );
        std::fs::write(d.join("sous").join("boite.glb"), b"pas un glb").expect("modèle");
        assert!(
            Modeles::charger(&d, ["boite"], &lim, false).is_err(),
            "modèle illisible"
        );
        // Un dossier à la place du fichier.
        std::fs::remove_file(d.join("sous").join("boite.glb")).expect("retrait");
        std::fs::create_dir_all(d.join("sous").join("boite.glb")).expect("dossier");
        assert!(
            Modeles::charger(&d, ["boite"], &lim, false).is_err(),
            "dossier accepté"
        );
        // Chemin qui sort de la racine : refusé dès le catalogue (`fichier_sur`).
        std::fs::write(d.join(FICHIER_CATALOGUE), catalogue("../boite.glb")).expect("catalogue");
        assert!(
            Modeles::charger(&d, ["boite"], &lim, false).is_err(),
            "chemin hors racine"
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
