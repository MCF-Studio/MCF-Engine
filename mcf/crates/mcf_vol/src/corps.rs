//! Corps rigide à 6 degrés de liberté : masse, inertie diagonale au centre de gravité, Euler semi-implicite.
//!
//! Les efforts s'accumulent dans un [`Efforts`] (force dans le repère du monde, moment dans le repère du corps) :
//! chaque effecteur (rotor, cellule, patins, plus tard aile et gouverne) y ajoute sa force à son point
//! d'application. Le noyau ne connaît pas les effecteurs : l'avion réutilisera le même corps.

use bevy::math::{Quat, Vec3};

/// État cinématique du corps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corps {
    /// Position du centre de gravité (monde, m).
    pub position: Vec3,
    /// Orientation (repère du corps → monde).
    pub rotation: Quat,
    /// Vitesse du centre de gravité (monde, m/s).
    pub vitesse: Vec3,
    /// Vitesse angulaire (repère du corps, rad/s).
    pub omega: Vec3,
}

/// Somme des efforts appliqués pendant un sous-pas.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Efforts {
    /// Force totale (monde, N).
    pub force: Vec3,
    /// Moment total au centre de gravité (repère du corps, N·m).
    pub moment: Vec3,
}

impl Efforts {
    /// Ajoute une force `force_corps` (repère du corps) appliquée au point `bras` (repère du corps, relatif au
    /// centre de gravité).
    pub fn ajouter_corps(&mut self, rotation: Quat, bras: Vec3, force_corps: Vec3) {
        self.force += rotation * force_corps;
        self.moment += bras.cross(force_corps);
    }

    /// Ajoute une force `force_monde` (repère du monde) appliquée au point `bras` (repère du corps).
    pub fn ajouter_monde(&mut self, rotation: Quat, bras: Vec3, force_monde: Vec3) {
        self.force += force_monde;
        self.moment += bras.cross(rotation.inverse() * force_monde);
    }
}

impl Corps {
    /// Vitesse (monde) du point `bras` (repère du corps, relatif au centre de gravité).
    pub fn vitesse_point(&self, bras: Vec3) -> Vec3 {
        self.vitesse + self.rotation * self.omega.cross(bras)
    }

    /// Position (monde) du point `bras`.
    pub fn point(&self, bras: Vec3) -> Vec3 {
        self.position + self.rotation * bras
    }

    /// Avance d'un sous-pas `dt` : vitesses d'abord (équations d'Euler avec l'effet gyroscopique), puis positions.
    pub fn integrer(&mut self, masse: f32, inertie: Vec3, efforts: &Efforts, dt: f32) {
        self.vitesse += efforts.force / masse * dt;
        let l = inertie * self.omega;
        let alpha = (efforts.moment - self.omega.cross(l)) / inertie;
        self.omega += alpha * dt;
        self.position += self.vitesse * dt;
        let angle = self.omega * dt;
        let theta = angle.length();
        if theta > 0.0 {
            self.rotation = (self.rotation * Quat::from_axis_angle(angle / theta, theta)).normalize();
        }
    }

    /// Vrai si toutes les valeurs sont finies.
    pub fn est_fini(&self) -> bool {
        self.position.is_finite()
            && self.rotation.is_finite()
            && self.vitesse.is_finite()
            && self.omega.is_finite()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chute_libre_et_rotation_libre() {
        let mut c = Corps {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            vitesse: Vec3::ZERO,
            omega: Vec3::new(0.0, 1.0, 0.0),
        };
        let e = Efforts {
            force: Vec3::new(0.0, -9.81, 0.0),
            moment: Vec3::ZERO,
        };
        for _ in 0..500 {
            c.integrer(1.0, Vec3::ONE, &e, 0.002);
        }
        // 1 s : v = −9,81 m/s ; y ≈ −4,9 m ; lacet de 1 rad autour de Y.
        assert!((c.vitesse.y + 9.81).abs() < 1e-3);
        assert!((c.position.y + 4.905).abs() < 0.02);
        let avant = c.rotation * Vec3::NEG_Z;
        assert!((avant.x + bevy::math::ops::sin(1.0)).abs() < 1e-3, "{avant}");
    }

    #[test]
    fn force_excentree_donne_un_moment() {
        let mut e = Efforts::default();
        // Poussée vers le haut à 1 m devant le centre (avant = −Z) : le nez se lève (moment autour de +X).
        e.ajouter_corps(Quat::IDENTITY, Vec3::new(0.0, 0.0, -1.0), Vec3::Y * 10.0);
        assert!(e.moment.x > 9.9, "{:?}", e.moment);
    }
}
