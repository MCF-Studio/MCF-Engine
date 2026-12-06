//! Bruit de valeur 2D déterministe (bosquets et clairières). Opérations de base seulement (pas de trigonométrie) :
//! même résultat sur toute machine IEEE 754.

use crate::hachage::{combiner, unite};

#[inline]
fn lisser(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn melange(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Une octave de bruit de valeur dans [0, 1), à l'échelle `echelle_m` (taille d'une maille, en mètres).
fn octave(graine: u64, x: f32, z: f32, echelle_m: f32) -> f32 {
    let u = x / echelle_m;
    let v = z / echelle_m;
    let iu = u.floor();
    let iv = v.floor();
    let su = lisser(u - iu);
    let sv = lisser(v - iv);
    let i = iu as i64;
    let j = iv as i64;
    let noeud = |a: i64, b: i64| unite(combiner(combiner(graine, a as u64), b as u64));
    let bas = melange(noeud(i, j), noeud(i + 1, j), su);
    let haut = melange(noeud(i, j + 1), noeud(i + 1, j + 1), su);
    melange(bas, haut, sv)
}

/// Bruit des bosquets : deux octaves (grands massifs + groupes plus fins), valeur dans [0, 1).
pub fn bosquets(graine: u64, x: f32, z: f32, echelle_m: f32) -> f32 {
    0.65 * octave(graine, x, z, echelle_m) + 0.35 * octave(graine ^ 0x5EED_B05C, x, z, echelle_m * 0.43)
}
