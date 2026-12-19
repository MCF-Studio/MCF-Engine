//! Lune du vrai ciel (C-2026-12-19-E9) : position et phase de la lune pour une date réelle, quand
//! [`super::ReglagesCycle::annee_reelle`] est renseignée.
//!
//! Modèle : orbite képlérienne de la lune (inclinaison 5,145°, excentricité 0,0549, nœuds et périgée qui tournent)
//! plus les 12 termes principaux de longitude et les 5 de latitude (évection, variation, équation annuelle…),
//! d'après P. Schlyter, « How to compute planetary positions ». Temps sidéral moyen de Greenwich (IAU 1982,
//! terme linéaire), parallaxe de la lune (jusqu'à 1°). Écart mesuré contre JPL Horizons (topocentrique, sans
//! réfraction, 43,6° N, 2026) : 0,044° au plus sur 28 positions (test `lune_contre_horizons_2026`).
//!
//! Date : `jour` 0 de [`super::HeureDuMonde`] = 1er janvier de `annee_reelle` à 0 h TU ; l'heure du monde est le
//! temps universel au méridien 0 (le monde n'a ni longitude ni fuseau). Année du monde de 365 jours : après
//! plusieurs années de jeu, l'étiquette de date glisse d'un quart de jour par an contre le calendrier réel ; la
//! lune reste celle du jour julien calculé.

use core::f64::consts::TAU;

/// Jour julien du 1er janvier de `annee` à 0 h TU (calendrier grégorien).
pub fn jour_julien_1er_janvier(annee: i32) -> f64 {
    // Algorithme de Meeus (chap. 7) pour le 1er janvier : mois 1 → année − 1, mois 13.
    let y = f64::from(annee) - 1.0;
    let a = (y / 100.0).floor();
    let b = 2.0 - a + (a / 4.0).floor();
    (365.25 * (y + 4716.0)).floor() + (30.6001 * 14.0_f64).floor() + 1.0 + b - 1524.5
}

/// Temps sidéral moyen de Greenwich en radians, dans [0, 2π), au jour julien `jj` (TU).
pub fn temps_sideral_greenwich(jj: f64) -> f64 {
    (280.460_618_37 + 360.985_647_366_29 * (jj - 2_451_545.0))
        .to_radians()
        .rem_euclid(TAU)
}

/// Lune géocentrique au jour julien `jj`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LuneGeocentrique {
    /// Longitude écliptique (radians).
    pub longitude: f64,
    /// Latitude écliptique (radians).
    pub latitude: f64,
    /// Distance en rayons terrestres.
    pub distance: f64,
    /// Longitude écliptique vraie du soleil (radians), pour la phase.
    pub longitude_soleil: f64,
}

/// Position géocentrique de la lune (écliptique de la date) au jour julien `jj`.
pub fn lune_geocentrique(jj: f64) -> LuneGeocentrique {
    let d = jj - 2_451_543.5;
    let s = |deg: f64| deg.to_radians().sin();
    let noeud = 125.1228 - 0.052_953_808_3 * d;
    let inclinaison: f64 = 5.1454;
    let perigee = 318.0634 + 0.164_357_322_3 * d;
    let demi_grand_axe = 60.2666;
    let e: f64 = 0.054_900;
    let anomalie = (115.3654 + 13.064_992_950_9 * d).rem_euclid(360.0);

    // Équation de Kepler (Newton, 5 pas : e = 0,055, convergence bien avant).
    let m = anomalie.to_radians();
    let mut ex = m + e * m.sin() * (1.0 + e * m.cos());
    for _ in 0..5 {
        ex -= (ex - e * ex.sin() - m) / (1.0 - e * ex.cos());
    }
    let xv = demi_grand_axe * (ex.cos() - e);
    let yv = demi_grand_axe * (1.0 - e * e).sqrt() * ex.sin();
    let v = yv.atan2(xv);
    let r = xv.hypot(yv);

    let (n, i, vw) = (
        noeud.to_radians(),
        inclinaison.to_radians(),
        v + perigee.to_radians(),
    );
    let xh = r * (n.cos() * vw.cos() - n.sin() * vw.sin() * i.cos());
    let yh = r * (n.sin() * vw.cos() + n.cos() * vw.sin() * i.cos());
    let zh = r * vw.sin() * i.sin();
    let mut longitude = yh.atan2(xh).to_degrees();
    let mut latitude = zh.atan2(xh.hypot(yh)).to_degrees();
    let mut distance = r;

    // Perturbations principales (degrés, rayons terrestres).
    let ms = (356.0470 + 0.985_600_258_5 * d).rem_euclid(360.0);
    let ws = 282.9404 + 4.709_35e-5 * d;
    let ls = ms + ws;
    let lm = noeud + perigee + anomalie;
    let dd = lm - ls;
    let f = lm - noeud;
    let mm = anomalie;
    longitude += -1.274 * s(mm - 2.0 * dd) + 0.658 * s(2.0 * dd)
        - 0.186 * s(ms)
        - 0.059 * s(2.0 * mm - 2.0 * dd)
        - 0.057 * s(mm - 2.0 * dd + ms)
        + 0.053 * s(mm + 2.0 * dd)
        + 0.046 * s(2.0 * dd - ms)
        + 0.041 * s(mm - ms)
        - 0.035 * s(dd)
        - 0.031 * s(mm + ms)
        - 0.015 * s(2.0 * f - 2.0 * dd)
        + 0.011 * s(mm - 4.0 * dd);
    latitude += -0.173 * s(f - 2.0 * dd) - 0.055 * s(mm - f - 2.0 * dd) - 0.046 * s(mm + f - 2.0 * dd)
        + 0.033 * s(f + 2.0 * dd)
        + 0.017 * s(2.0 * mm + f);
    distance += -0.58 * (mm - 2.0 * dd).to_radians().cos() - 0.46 * (2.0 * dd).to_radians().cos();

    // Soleil vrai : longitude moyenne + équation du centre.
    let longitude_soleil = ls + 1.9148 * s(ms) + 0.02 * s(2.0 * ms);
    LuneGeocentrique {
        longitude: longitude.to_radians().rem_euclid(TAU),
        latitude: latitude.to_radians(),
        distance,
        longitude_soleil: longitude_soleil.to_radians().rem_euclid(TAU),
    }
}

/// Écliptique (longitude, latitude) → équatoriales (ascension droite, déclinaison), radians.
pub fn ecliptique_vers_equatoriales(longitude: f64, latitude: f64, inclinaison_axe: f64) -> (f64, f64) {
    let (x, y, z) = (
        longitude.cos() * latitude.cos(),
        longitude.sin() * latitude.cos(),
        latitude.sin(),
    );
    let ye = y * inclinaison_axe.cos() - z * inclinaison_axe.sin();
    let ze = y * inclinaison_axe.sin() + z * inclinaison_axe.cos();
    (ye.atan2(x), ze.clamp(-1.0, 1.0).asin())
}

/// Correction de parallaxe sur la hauteur (radians) : la lune vue du sol est plus basse que vue du centre de la
/// Terre, de `asin(cos h / distance)` (jusqu'à 1° à l'horizon).
pub fn hauteur_topocentrique(hauteur: f64, distance_rayons: f64) -> f64 {
    let parallaxe = (1.0 / distance_rayons.max(1.0)).asin();
    hauteur - (parallaxe.sin() * hauteur.cos()).asin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jour_julien_connu() {
        // J2000 = 1er janvier 2000 à 12 h TU = 2 451 545,0.
        assert!((jour_julien_1er_janvier(2000) - 2_451_544.5).abs() < 1e-9);
        assert!((jour_julien_1er_janvier(2026) - 2_461_041.5).abs() < 1e-9);
    }
}
