//! Dossier de carte complet (`Carte::ouvrir`) : une carte de test valide sert de base, et l'entrée du fuzzer
//! remplace **un** de ses fichiers (premier octet = numéro du fichier, le reste = contenu). Les autres fichiers
//! restent valides : le fuzzer atteint la validation de chaque fichier, y compris les pages de relief, la
//! peinture, les calques `.mcfmap` et les correspondances.
//!
//! Graines : lancer une fois avec `MCF_FUZZ_GRAINES=<dossier>` : chaque fichier de la base y est écrit avec son
//! numéro en tête.
#![no_main]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use mcf_carte::Carte;

/// Fichiers facultatifs absents de la carte de test, ajoutés à la liste des fichiers que le fuzzer peut écrire.
const FACULTATIFS: &[&str] = &[
    "vegetation.json",
    "correspondances.json",
    "references.json",
    "calques/essai.mcfmap",
    "peinture/p_0_0.png",
    "decor/c_000_000.json",
    "batiments/c_000_000.json",
];

struct Base {
    /// Fichiers de la carte de test : chemin relatif et contenu.
    fichiers: Vec<(PathBuf, Vec<u8>)>,
    /// Chemins que le fuzzer peut remplacer (fichiers de la base, puis facultatifs).
    cibles: Vec<PathBuf>,
    /// Dossier de travail de ce processus.
    travail: PathBuf,
}

fn lister(racine: &Path, dossier: &Path, sortie: &mut Vec<(PathBuf, Vec<u8>)>) {
    let Ok(entrees) = fs::read_dir(dossier) else {
        return;
    };
    let mut chemins: Vec<PathBuf> = entrees.filter_map(|e| e.ok().map(|e| e.path())).collect();
    chemins.sort();
    for chemin in chemins {
        if chemin.is_dir() {
            lister(racine, &chemin, sortie);
        } else if let (Ok(rel), Ok(octets)) = (chemin.strip_prefix(racine), fs::read(&chemin)) {
            sortie.push((rel.to_path_buf(), octets));
        }
    }
}

fn base() -> &'static Base {
    static BASE: OnceLock<Base> = OnceLock::new();
    BASE.get_or_init(|| {
        let racine = std::env::temp_dir().join(format!("mcf_fuzz_carte_{}", std::process::id()));
        let _ = fs::remove_dir_all(&racine);
        let modele = racine.join("modele");
        fs::create_dir_all(&modele).expect("dossier du modèle");
        let mut carte = mcf_carte::carte_de_test::construire().expect("carte de test");
        carte
            .enregistrer(Some(&modele))
            .expect("enregistrer la carte de test");
        let mut fichiers = Vec::new();
        lister(&modele, &modele, &mut fichiers);
        assert!(!fichiers.is_empty(), "carte de test vide");
        let mut cibles: Vec<PathBuf> = fichiers.iter().map(|(p, _)| p.clone()).collect();
        for f in FACULTATIFS {
            let p = PathBuf::from(f);
            if !cibles.contains(&p) {
                cibles.push(p);
            }
        }
        if let Ok(dossier) = std::env::var("MCF_FUZZ_GRAINES") {
            let dossier = PathBuf::from(dossier);
            fs::create_dir_all(&dossier).expect("dossier des graines");
            for (i, (chemin, octets)) in fichiers.iter().enumerate() {
                let i = cibles.iter().position(|c| c == chemin).unwrap_or(i);
                let mut graine = vec![i as u8];
                graine.extend_from_slice(octets);
                fs::write(dossier.join(format!("graine_{i:03}")), graine).expect("graine");
            }
            eprintln!("{} graines écrites dans {}", fichiers.len(), dossier.display());
        }
        Base {
            fichiers,
            cibles,
            travail: racine.join("carte"),
        }
    })
}

fuzz_target!(|donnees: &[u8]| {
    let Some((&numero, contenu)) = donnees.split_first() else {
        return;
    };
    let b = base();
    let _ = fs::remove_dir_all(&b.travail);
    for (rel, octets) in &b.fichiers {
        let chemin = b.travail.join(rel);
        if let Some(parent) = chemin.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&chemin, octets);
    }
    let cible = b.travail.join(&b.cibles[numero as usize % b.cibles.len()]);
    if let Some(parent) = cible.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&cible, contenu);
    let _ = Carte::ouvrir(&b.travail);
    let _ = mcf_carte::io::lire_correspondances(&b.travail);
});
