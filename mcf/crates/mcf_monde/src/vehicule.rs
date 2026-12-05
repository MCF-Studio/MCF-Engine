//! Sol de la physique des véhicules ([`mcf_vehicule::Sol`]) tiré du monde : même hauteur que le terrain affiché,
//! adhérence selon la route, la peinture et le mouillage.

use std::sync::Arc;

use bevy::math::Vec3;
use mcf_vehicule::{Contact, Sol};

use crate::Monde;

/// Pas maximal de la marche le long d'un rayon, en fraction de la maille du terrain.
const PAS_RELATIF: f64 = 0.5;
/// Nombre maximal de pas d'un lancer (rayon très long) : au-delà, le lancer est refusé.
const MAX_PAS: usize = 100_000;

/// Sol des véhicules sur un monde partagé.
#[derive(Debug, Clone)]
pub struct SolMonde {
    /// Monde.
    pub monde: Arc<Monde>,
    /// Mouillage de la chaussée (0 = sec, 1 = détrempé).
    pub mouillage: f32,
}

impl SolMonde {
    /// Sol sec.
    pub fn new(monde: Arc<Monde>) -> Self {
        Self {
            monde,
            mouillage: 0.0,
        }
    }
}

impl Sol for SolMonde {
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
        if !(origine.is_finite() && direction.is_finite() && longueur.is_finite()) || longueur < 0.0 {
            return None;
        }
        let o = [f64::from(origine.x), f64::from(origine.y), f64::from(origine.z)];
        let d = [
            f64::from(direction.x),
            f64::from(direction.y),
            f64::from(direction.z),
        ];
        let point = |t: f64| [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
        let au_dessus = |t: f64| {
            let p = point(t);
            p[1] - self.monde.hauteur([p[0], p[2]])
        };
        let l = f64::from(longueur);
        if au_dessus(0.0) < 0.0 {
            return None;
        }
        // Marche à pas de demi-maille : un rayon qui traverse une butte et ressort n'est pas manqué.
        let pas_max = self.monde.terrain().resolution * PAS_RELATIF;
        let n = ((l / pas_max).ceil() as usize).max(1);
        if n > MAX_PAS {
            return None;
        }
        let (mut a, mut b) = (0.0, l);
        let mut trouve = false;
        for k in 1..=n {
            let t = l * k as f64 / n as f64;
            if au_dessus(t) <= 0.0 {
                (a, b) = (l * (k - 1) as f64 / n as f64, t);
                trouve = true;
                break;
            }
        }
        if !trouve {
            return None;
        }
        // Dichotomie : 30 itérations sur au plus une demi-maille, précision bien sous le millimètre.
        for _ in 0..30 {
            let m = 0.5 * (a + b);
            if au_dessus(m) > 0.0 {
                a = m;
            } else {
                b = m;
            }
        }
        let p = point(b);
        let n = self.monde.normale([p[0], p[2]]);
        Some(Contact {
            distance: b as f32,
            point: Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32),
            normale: Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32),
            adherence: self.monde.adherence([p[0], p[2]], self.mouillage),
        })
    }
}
