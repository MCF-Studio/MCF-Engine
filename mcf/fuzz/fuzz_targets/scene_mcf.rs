//! Scène `.mcf` : `mcf_scene::format::Scene::depuis_json` (taille, profondeur, validation).
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|donnees: &[u8]| {
    if let Ok(texte) = std::str::from_utf8(donnees) {
        let _ = mcf_scene::format::Scene::depuis_json(texte);
    }
});
