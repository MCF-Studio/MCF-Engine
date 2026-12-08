//! Image d'un calque de référence (PNG non fiable, bombes de décompression) : `references::decoder_png`.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|donnees: &[u8]| {
    let _ = mcf_carte::references::decoder_png(donnees);
});
