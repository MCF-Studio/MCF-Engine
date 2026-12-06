//! Codes 16 bits du relief d'une carte, lus par `Carte::ouvrir` (v1 ou v2), écrits dans un fichier brut.
//!
//! Sert de référence aux outils Python de la carte (`commun.py`, E-24 § 6) : le relief qu'ils lisent ou écrivent doit
//! être celui que le moteur voit à l'ouverture.
//!
//! ```text
//! cargo run -p mcf_carte --example relief_codes -- <dossier de carte> <sortie.u16>
//! ```
//!
//! Sortie : `nz × nx` codes `u16` petit-boutistes, ligne par ligne (Z puis X), sans en-tête. Les dimensions, la
//! version du projet et le temps d'ouverture sont affichés. La carte est lue, jamais écrite.

use std::fs;
use std::path::Path;
use std::time::Instant;

use mcf_carte::Carte;
use mcf_carte::relief_fichiers::GrilleCodes;

fn executer(dossier: &Path, sortie: &Path) -> Result<(), String> {
    let debut = Instant::now();
    let carte = Carte::ouvrir(dossier)?;
    let ms = debut.elapsed().as_millis();
    let g = GrilleCodes::depuis_relief(&carte.relief, &carte.manifeste);
    let mut octets = Vec::with_capacity(g.codes.len() * 2);
    for c in &g.codes {
        octets.extend_from_slice(&c.to_le_bytes());
    }
    fs::write(sortie, &octets).map_err(|e| format!("{} : {e}", sortie.display()))?;
    println!(
        "version {} ; grille {} × {} (nx × nz) ; Carte::ouvrir en {ms} ms ; {} octets écrits",
        carte.manifeste.version,
        g.nx,
        g.nz,
        octets.len()
    );
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dossier, sortie] = args.as_slice() else {
        eprintln!("usage : relief_codes <dossier de carte> <sortie.u16>");
        std::process::exit(2);
    };
    if let Err(e) = executer(Path::new(dossier), Path::new(sortie)) {
        eprintln!("erreur : {e}");
        std::process::exit(1);
    }
}
