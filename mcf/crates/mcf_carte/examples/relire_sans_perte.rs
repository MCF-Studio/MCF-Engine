//! Relecture « sans perte » d'une carte : ouvre un dossier de carte et l'enregistre tel quel dans un dossier neuf.
//! La comparaison octet par octet des deux dossiers se fait ensuite, hors de ce programme.
//!
//! Usage : `cargo run -p mcf_carte --example relire_sans_perte -- <dossier_source> <dossier_neuf>`
//!
//! Le dossier source n'est que lu. Le dossier neuf doit être absent ou vide (règle de `Carte::enregistrer`).
//! Travailler sur une copie de la carte, jamais sur l'original.

use std::path::PathBuf;
use std::time::Instant;

use mcf_carte::Carte;

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let (Some(source), Some(cible)) = (args.next(), args.next()) else {
        return Err("usage : relire_sans_perte <dossier_source> <dossier_neuf>".into());
    };
    let (source, cible) = (PathBuf::from(source), PathBuf::from(cible));
    if source == cible {
        return Err("le dossier neuf doit être différent du dossier source".into());
    }
    let debut = Instant::now();
    let mut carte = Carte::ouvrir(&source)?;
    let ouverture = debut.elapsed();
    let debut = Instant::now();
    carte.enregistrer(Some(&cible))?;
    let enregistrement = debut.elapsed();
    println!(
        "ouverture : {:.1} s ; enregistrement : {:.1} s ; végétation vide : {}",
        ouverture.as_secs_f64(),
        enregistrement.as_secs_f64(),
        carte.vegetation.est_vide()
    );
    Ok(())
}
