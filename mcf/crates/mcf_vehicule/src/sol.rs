//! Ce que touchent les roues et la caisse : un trait [`Sol`] (lancer de rayon), un plan, une fonction de hauteur.
//! Les maillages de collision (`-col`) viendront avec `mcf_collision` (étape 2).

use bevy::math::Vec3;

/// Point touché par un lancer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    /// Distance depuis l'origine du lancer (m).
    pub distance: f32,
    /// Point touché (monde).
    pub point: Vec3,
    /// Normale du sol au point touché (unitaire, vers le haut du sol).
    pub normale: Vec3,
    /// Adhérence relative du sol (1 = sec de référence ; mouillé, terre, herbe : moins).
    pub adherence: f32,
}

/// Sol interrogé par la physique des véhicules.
pub trait Sol {
    /// Premier point du sol le long du rayon `origine + t · direction` (direction unitaire), pour `t` dans
    /// `[0, longueur]`.
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact>;
}

/// Sol plan horizontal.
#[derive(Debug, Clone, Copy)]
pub struct SolPlan {
    /// Hauteur du plan (m).
    pub hauteur: f32,
    /// Adhérence relative.
    pub adherence: f32,
}

impl Default for SolPlan {
    fn default() -> Self {
        Self {
            hauteur: 0.0,
            adherence: 1.0,
        }
    }
}

impl Sol for SolPlan {
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
        let au_dessus = origine.y - self.hauteur;
        if au_dessus < 0.0 || direction.y >= -1e-6 {
            return None;
        }
        let t = au_dessus / -direction.y;
        (t <= longueur).then(|| Contact {
            distance: t,
            point: origine + direction * t,
            normale: Vec3::Y,
            adherence: self.adherence,
        })
    }
}

/// Sol donné par une fonction de hauteur `h(x, z)` (terrain, rampe de banc d'essai).
pub struct SolHauteur<F: Fn(f32, f32) -> f32> {
    /// Hauteur du sol (m) en (x, z).
    pub hauteur: F,
    /// Adhérence relative.
    pub adherence: f32,
}

impl<F: Fn(f32, f32) -> f32> SolHauteur<F> {
    fn au_dessus(&self, p: Vec3) -> f32 {
        p.y - (self.hauteur)(p.x, p.z)
    }

    /// Normale du sol en (x, z), par différences finies.
    pub fn normale(&self, x: f32, z: f32) -> Vec3 {
        let e = 0.05;
        let h = &self.hauteur;
        let dx = (h(x + e, z) - h(x - e, z)) / (2.0 * e);
        let dz = (h(x, z + e) - h(x, z - e)) / (2.0 * e);
        Vec3::new(-dx, 1.0, -dz).normalize()
    }
}

impl<F: Fn(f32, f32) -> f32> Sol for SolHauteur<F> {
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
        if self.au_dessus(origine) < 0.0 {
            return None;
        }
        let fin = origine + direction * longueur;
        if self.au_dessus(fin) > 0.0 {
            return None;
        }
        // Dichotomie : le rayon est court (une roue, un coin de caisse), 20 itérations = précision sous le mm.
        let (mut a, mut b) = (0.0_f32, longueur);
        for _ in 0..20 {
            let m = 0.5 * (a + b);
            if self.au_dessus(origine + direction * m) > 0.0 {
                a = m;
            } else {
                b = m;
            }
        }
        let point = origine + direction * b;
        Some(Contact {
            distance: b,
            point,
            normale: self.normale(point.x, point.z),
            adherence: self.adherence,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_touche_sous_l_origine() {
        let s = SolPlan::default();
        let c = s.lancer(Vec3::new(1.0, 0.5, 2.0), -Vec3::Y, 1.0).expect("touche");
        assert!((c.distance - 0.5).abs() < 1e-6);
        assert!(
            s.lancer(Vec3::new(0.0, 2.0, 0.0), -Vec3::Y, 1.0).is_none(),
            "trop court"
        );
        assert!(
            s.lancer(Vec3::new(0.0, -0.1, 0.0), -Vec3::Y, 1.0).is_none(),
            "sous le sol"
        );
    }

    #[test]
    fn pente_de_la_fonction_de_hauteur() {
        let s = SolHauteur {
            hauteur: |_x: f32, z: f32| -0.1 * z,
            adherence: 1.0,
        };
        let c = s.lancer(Vec3::new(0.0, 1.0, 5.0), -Vec3::Y, 3.0).expect("touche");
        assert!((c.point.y + 0.5).abs() < 1e-3);
        let attendu = Vec3::new(0.0, 1.0, 0.1).normalize();
        assert!((c.normale - attendu).length() < 1e-3);
    }
}
