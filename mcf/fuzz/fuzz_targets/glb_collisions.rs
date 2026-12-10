//! Maillages de collision `-col` et portes animables d'un modèle `.glb` non fiable (B-03 étape b,
//! C-2026-12-10-OUVRANTS) : `mcf_monde::glb`. Plafonds réduits pour que chaque exécution reste rapide ; les
//! vérifications de bornes sont les mêmes.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|donnees: &[u8]| {
    let mut limites = mcf_monde::LimitesGlb::default();
    limites.octets_json = 1 << 20;
    limites.sommets = 4_096;
    limites.triangles = 4_096;
    limites.sommets_portes = 4_096;
    let _ = mcf_monde::glb::lire_modele_octets(donnees, &limites);
});
