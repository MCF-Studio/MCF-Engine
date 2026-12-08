//! Bloc de peinture du sol (`peinture/p_X_Z.png`) : `peinture::decoder_bloc`.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|donnees: &[u8]| {
    let _ = mcf_carte::peinture::decoder_bloc(donnees);
});
