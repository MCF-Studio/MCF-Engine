//! E-24, étape 2 : migration du relief d'une carte v1 (15 625 tuiles) vers la v2 (pages 8 × 8)
//! (`mcf/docs/relief-pages.md` § 5).
//!
//! ```text
//! cargo run -p mcf_carte --example migrer_relief -- <dossier de carte> [--essai | --finir]
//! ```
//! - sans option : migration réelle, étapes 1 à 6 (pages écrites, relues et comparées code par code, journal,
//!   manifeste v2, suppression des tuiles). Avant : copie de la carte, éditeur fermé (skill `mcf-carte`). Après :
//!   relecture complète en v2 et comparaison code par code avec la grille lue avant la migration ;
//! - `--essai` : étapes 1 à 3 dans un dossier temporaire. La carte n'est pas modifiée. Affiche les temps et les
//!   tailles ;
//! - `--finir` : reprise après une coupure entre la bascule du manifeste et la fin des suppressions. Contrôle chaque
//!   tuile restante contre son SHA-256 du journal, puis supprime les tuiles et le journal.
//!
//! Code de sortie : 0 si tout est bon, 1 sinon (message sur la sortie d'erreur).

use std::path::{Path, PathBuf};
use std::time::Instant;

use mcf_carte::Carte;
use mcf_carte::relief_fichiers::{self, GrilleCodes};

fn ms(debut: Instant) -> u128 {
    debut.elapsed().as_millis()
}

fn mo(octets: u64) -> String {
    format!("{:.2} Mo", octets as f64 / 1e6)
}

fn manifeste(dossier: &Path) -> Result<mcf_carte::Manifeste, String> {
    // Lecture validée par `Carte::ouvrir` serait trop large ici : seul le manifeste est utile.
    let texte =
        std::fs::read_to_string(dossier.join(mcf_carte::io::FICHIER_MANIFESTE)).map_err(|e| e.to_string())?;
    if texte.len() as u64 > mcf_carte::io::MAX_MANIFESTE {
        return Err("manifeste trop gros".into());
    }
    let m: mcf_carte::Manifeste = serde_json::from_str(&texte).map_err(|e| format!("manifeste : {e}"))?;
    m.valider()?;
    Ok(m)
}

fn essai(dossier: &Path) -> Result<(), String> {
    let temp = std::env::temp_dir().join(format!("mcf_migrer_relief_essai_{}", std::process::id()));
    if temp.exists() {
        return Err(format!("{} existe déjà", temp.display()));
    }
    let debut = Instant::now();
    let r = relief_fichiers::ecrire_pages_verifiees(dossier, &temp);
    let duree = ms(debut);
    let _ = std::fs::remove_dir_all(&temp);
    let (_, grille, journal, prep) = r?;
    println!("essai (carte non modifiée) : étapes 1 à 3 en {duree} ms");
    println!(
        "  tuiles lues : {} ({}), empreintes : {}",
        prep.tuiles,
        mo(prep.octets_tuiles),
        journal.tuiles.len()
    );
    println!(
        "  pages écrites, relues, comparées : {} ({}), grille {} × {} : 0 écart",
        prep.pages,
        mo(prep.octets_pages),
        grille.nx,
        grille.nz
    );
    Ok(())
}

fn finir(dossier: &Path) -> Result<(), String> {
    let debut = Instant::now();
    let fin = relief_fichiers::finir_migration(dossier)?;
    println!(
        "fin de migration en {} ms : {} tuile(s) supprimée(s), journal supprimé : {}",
        ms(debut),
        fin.tuiles_supprimees,
        fin.journal_supprime
    );
    Ok(())
}

fn migrer(dossier: &Path) -> Result<(), String> {
    let m1 = manifeste(dossier)?;
    let debut = Instant::now();
    let avant: GrilleCodes = relief_fichiers::lire_codes(dossier, &m1)?;
    println!("grille v1 lue en {} ms ({} × {})", ms(debut), avant.nx, avant.nz);

    let debut = Instant::now();
    let prep = relief_fichiers::preparer_migration(dossier)?;
    println!(
        "étapes 1 à 4 en {} ms : {} tuiles ({}) → {} pages ({}), relues sans écart, journal écrit",
        ms(debut),
        prep.tuiles,
        mo(prep.octets_tuiles),
        prep.pages,
        mo(prep.octets_pages)
    );
    let debut = Instant::now();
    relief_fichiers::basculer(dossier, &prep)?;
    println!("étape 5 en {} ms : manifeste en version 2", ms(debut));
    finir(dossier)?;

    let m2 = manifeste(dossier)?;
    let debut = Instant::now();
    let apres = relief_fichiers::lire_codes(dossier, &m2)?;
    println!("grille v2 relue en {} ms", ms(debut));
    if apres != avant {
        let ecarts = avant
            .codes
            .iter()
            .zip(&apres.codes)
            .filter(|(a, b)| a != b)
            .count();
        return Err(format!("ÉCART après migration : {ecarts} code(s) différent(s)"));
    }
    println!("grille identique code par code ({} codes)", avant.codes.len());
    let debut = Instant::now();
    Carte::ouvrir(dossier)?;
    println!("Carte::ouvrir (v2) en {} ms", ms(debut));
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (dossier, mode) = match args.as_slice() {
        [d] => (PathBuf::from(d), ""),
        [d, o] if o == "--essai" || o == "--finir" => (PathBuf::from(d), o.as_str()),
        _ => {
            eprintln!("usage : migrer_relief <dossier de carte> [--essai | --finir]");
            std::process::exit(2);
        }
    };
    let r = match mode {
        "--essai" => essai(&dossier),
        "--finir" => finir(&dossier),
        _ => migrer(&dossier),
    };
    if let Err(e) = r {
        eprintln!("refusé : {e}");
        std::process::exit(1);
    }
}
