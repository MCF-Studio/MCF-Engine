//! Bibliothèque de l'éditeur (`bibliotheque.json`) : `Bibliotheque::depuis_json`.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|donnees: &[u8]| {
    if let Ok(texte) = std::str::from_utf8(donnees) {
        let _ = mcf_carte::Bibliotheque::depuis_json(texte);
    }
});
