//! Calque `.mcfmap` (texte JSON non fiable) : lecture et validation par `mcf_map::load_str`, sans catalogue.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|donnees: &[u8]| {
    if let Ok(texte) = std::str::from_utf8(donnees) {
        let _ = mcf_map::load_str(texte, None);
    }
});
