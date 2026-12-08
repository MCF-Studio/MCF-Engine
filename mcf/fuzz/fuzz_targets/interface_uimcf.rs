//! Interface `.uimcf` : `mcf_ui::format::Interface::depuis_json` (taille, profondeur, validation).
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|donnees: &[u8]| {
    if let Ok(texte) = std::str::from_utf8(donnees) {
        let _ = mcf_ui::format::Interface::depuis_json(texte);
    }
});
