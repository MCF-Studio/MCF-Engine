//! Maillages de collision `-col` d'un modèle `.glb` non fiable (B-03 étape b) : `mcf_monde::glb`. Plafonds réduits
//! pour que chaque exécution reste rapide ; les vérifications de bornes sont les mêmes.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|donnees: &[u8]| {
    let mut limites = mcf_monde::LimitesGlb::default();
    limites.octets_json = 1 << 20;
    limites.sommets = 4_096;
    limites.triangles = 4_096;
    let _ = mcf_monde::glb::lire_collisions_octets(donnees, &limites);
});
