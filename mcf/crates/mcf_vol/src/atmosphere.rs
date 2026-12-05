//! Atmosphère standard (ISA, troposphère) : densité de l'air selon l'altitude.

use bevy::math::ops;

/// Densité de l'air au niveau de la mer (kg/m³).
pub const RHO_MER: f32 = 1.225;
/// Accélération de la pesanteur (m/s²).
pub const G: f32 = 9.81;

/// Densité de l'air (kg/m³) à l'altitude `altitude_m` (bornée de −500 à 11 000 m, troposphère ISA).
/// Une altitude non finie donne la densité au niveau de la mer.
pub fn densite(altitude_m: f32) -> f32 {
    let h = if altitude_m.is_finite() {
        altitude_m.clamp(-500.0, 11_000.0)
    } else {
        0.0
    };
    RHO_MER * ops::powf(1.0 - 2.255_77e-5 * h, 4.255_9)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn densite_isa() {
        assert!((densite(0.0) - 1.225).abs() < 1e-6);
        // Valeur de la table ISA à 2 500 m : 0,957 kg/m³.
        assert!((densite(2_500.0) - 0.957).abs() < 0.002, "{}", densite(2_500.0));
        assert_eq!(densite(f32::NAN), RHO_MER);
        assert_eq!(densite(1e9), densite(11_000.0));
    }
}
