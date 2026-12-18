//! Lumière du ciel selon l'heure, pour l'écume, les embruns et la pluie (C-2026-12-18-E5).
//!
//! Le soleil du cycle jour / nuit garde son éclairement hors atmosphère (130 000 lux) même couché : c'est le ciel
//! de Bevy qui l'éteint, dans le shader. Les luminances calculées ici, côté CPU, lisaient cet éclairement brut et
//! une lumière du ciel fixe (25 000 lux) : la nuit, l'écume de la mer était un champ de points blancs (capture
//! d'Aroun du 22 mars, 0 h 54). Ce module donne :
//! - [`eclairement_astres`] : l'éclairement de l'astre le plus fort, éteint sous l'horizon (la nuit : la lune) ;
//! - [`part_ciel_de_jour`] : la part de la lumière d'un ciel de plein jour selon la hauteur des astres.

use bevy::math::ops;
use bevy::prelude::*;

use crate::nuages::facteur_horizon;

/// Éclairement (lux) d'un soleil de plein jour : la référence de [`part_ciel_de_jour`].
pub const ECLAIREMENT_JOUR_LUX: f32 = 100_000.0;

/// Lumière du ciel (part de celle d'un ciel de plein jour, soleil haut) selon la hauteur du soleil, en degrés.
/// Ordres de grandeur d'un ciel dégagé (éclairement diffus du ciel, sans le soleil direct) : ≈ 25 000 lux soleil
/// haut, ≈ 9 000 lux à 10°, ≈ 500 lux au coucher, ≈ 3 lux à la fin du crépuscule civil (−6°), presque rien à −12°.
/// Interpolation linéaire du logarithme entre ces points.
const PART_CIEL_SELON_HAUTEUR: [(f32, f32); 8] = [
    (-12.0, 1e-6),
    (-6.0, 1.2e-4),
    (-3.0, 2.0e-3),
    (0.0, 0.02),
    (5.0, 0.15),
    (10.0, 0.35),
    (20.0, 0.6),
    (40.0, 1.0),
];

/// Part de la lumière d'un ciel de plein jour pour un soleil à `hauteur_deg`, dans [0, 1]. Non fini : 0.
pub fn part_ciel_selon_hauteur(hauteur_deg: f32) -> f32 {
    if !hauteur_deg.is_finite() {
        return 0.0;
    }
    let premier = PART_CIEL_SELON_HAUTEUR[0];
    let dernier = PART_CIEL_SELON_HAUTEUR[PART_CIEL_SELON_HAUTEUR.len() - 1];
    if hauteur_deg <= premier.0 {
        return 0.0;
    }
    if hauteur_deg >= dernier.0 {
        return dernier.1;
    }
    for paire in PART_CIEL_SELON_HAUTEUR.windows(2) {
        let ((h0, p0), (h1, p1)) = (paire[0], paire[1]);
        if hauteur_deg <= h1 {
            let t = (hauteur_deg - h0) / (h1 - h0);
            return ops::exp(ops::ln(p0) + (ops::ln(p1) - ops::ln(p0)) * t);
        }
    }
    dernier.1
}

/// Hauteur (degrés) d'un astre vu dans la direction `vers_l_astre`. Direction nulle ou non finie : −90°.
fn hauteur_deg(vers_l_astre: Vec3) -> f32 {
    let d = vers_l_astre.normalize_or_zero();
    if d == Vec3::ZERO {
        return -90.0;
    }
    ops::asin(d.y.clamp(-1.0, 1.0)).to_degrees()
}

/// Direction vers l'astre d'une `DirectionalLight` (la lumière part vers −Z local : l'astre est vers +Z local).
fn vers_l_astre(transformation: &GlobalTransform) -> Vec3 {
    transformation.back().as_vec3()
}

/// Éclairement brut d'une lumière, ≥ 0 (non fini : 0).
fn lux(lumiere: &DirectionalLight) -> f32 {
    if lumiere.illuminance.is_finite() {
        lumiere.illuminance.max(0.0)
    } else {
        0.0
    }
}

/// Éclairement (lux) de l'astre le plus fort, éteint sous l'horizon ([`facteur_horizon`]) : la nuit, c'est la
/// lune, pas le soleil couché. `None` sans lumière directionnelle.
pub fn eclairement_astres<'a>(
    lumieres: impl IntoIterator<Item = (&'a DirectionalLight, &'a GlobalTransform)>,
) -> Option<f32> {
    lumieres
        .into_iter()
        .map(|(l, t)| lux(l) * facteur_horizon(vers_l_astre(t)))
        .reduce(f32::max)
}

/// Part de la lumière d'un ciel de plein jour, dans [0, 1] : pour chaque astre, [`part_ciel_selon_hauteur`] ×
/// son éclairement rapporté à [`ECLAIREMENT_JOUR_LUX`] ; on garde le plus fort. La lune (8 lux « de jeu ») donne
/// moins de 1e-4. `None` sans lumière directionnelle (l'appelant garde alors la lumière de jour).
pub fn part_ciel_de_jour<'a>(
    lumieres: impl IntoIterator<Item = (&'a DirectionalLight, &'a GlobalTransform)>,
) -> Option<f32> {
    lumieres
        .into_iter()
        .map(|(l, t)| {
            let relatif = (lux(l) / ECLAIREMENT_JOUR_LUX).min(1.0);
            relatif * part_ciel_selon_hauteur(hauteur_deg(vers_l_astre(t)))
        })
        .reduce(f32::max)
        .map(|p| p.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lumière directionnelle d'un astre à `hauteur` degrés, d'éclairement `lux`.
    fn astre(hauteur: f32, lux: f32) -> (DirectionalLight, GlobalTransform) {
        let h = hauteur.to_radians();
        let (sin, cos) = ops::sin_cos(h);
        let vers = Vec3::new(0.0, sin, -cos);
        let lumiere = DirectionalLight {
            illuminance: lux,
            ..default()
        };
        (
            lumiere,
            GlobalTransform::from(Transform::default().looking_to(-vers, Vec3::Y)),
        )
    }

    fn part(astres: &[(DirectionalLight, GlobalTransform)]) -> Option<f32> {
        part_ciel_de_jour(astres.iter().map(|(l, t)| (l, t)))
    }

    #[test]
    fn courbe_croissante_et_bornee() {
        let mut avant = 0.0;
        for k in -200..=600 {
            let p = part_ciel_selon_hauteur(k as f32 * 0.1);
            assert!((0.0..=1.0).contains(&p), "{k} : {p}");
            assert!(p >= avant, "{k} : {p} < {avant}");
            avant = p;
        }
        assert_eq!(part_ciel_selon_hauteur(-30.0), 0.0);
        assert_eq!(part_ciel_selon_hauteur(60.0), 1.0);
        assert!((part_ciel_selon_hauteur(0.0) - 0.02).abs() < 1e-6);
        assert_eq!(part_ciel_selon_hauteur(f32::NAN), 0.0);
    }

    /// Capture d'Aroun (22 mars, 0 h 54) : soleil à −44,6° (130 000 lux hors atmosphère), lune à +3,2°.
    #[test]
    fn la_nuit_le_ciel_de_jour_est_eteint() {
        let nuit = [astre(-44.6, 130_000.0), astre(3.2, 5.6)];
        let p = part(&nuit).expect("lumières");
        assert!(p < 1e-4, "{p}");
        // Éclairement des astres : la lune, pas le soleil couché.
        let e = eclairement_astres(nuit.iter().map(|(l, t)| (l, t))).expect("lumières");
        assert!((e - 5.6).abs() < 0.01, "{e}");
    }

    #[test]
    fn le_jour_et_au_coucher() {
        let midi = part(&[astre(50.0, 130_000.0), astre(-20.0, 8.0)]).expect("lumières");
        assert_eq!(midi, 1.0);
        let coucher = part(&[astre(0.0, 130_000.0)]).expect("lumières");
        assert!((0.015..0.03).contains(&coucher), "{coucher}");
        let crepuscule = part(&[astre(-6.0, 130_000.0)]).expect("lumières");
        assert!(crepuscule < 2e-4, "{crepuscule}");
    }

    #[test]
    fn sans_lumiere_ou_valeurs_folles() {
        assert_eq!(part(&[]), None);
        assert_eq!(eclairement_astres(core::iter::empty()), None);
        let p = part(&[astre(30.0, f32::NAN), astre(30.0, f32::INFINITY)]).expect("lumières");
        assert!((0.0..=1.0).contains(&p), "{p}");
    }
}
