//! Sol de la physique des véhicules ([`mcf_vehicule::Sol`]) tiré du monde : terrain affiché et sols posés (toits,
//! dalles des bâtiments, sols des grottes et des tunnels ; ponts à l'étape 4 de E-8), adhérence selon la surface et
//! le mouillage.

use std::sync::Arc;

use bevy::math::Vec3;
use mcf_vehicule::{Contact, Sol};

use crate::{Monde, Roles, SourceSol};

/// Longueur maximale d'un lancer, en mailles du terrain : au-delà, le lancer est refusé (borne du travail d'une
/// requête, même borne qu'avant l'étape c de B-03).
const LONGUEUR_MAX_MAILLES: f64 = 50_000.0;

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
    /// Premier sol le long du rayon ([`Monde::rayon`] avec [`Roles::ROUES`]) : une roue sous un tablier, une dalle
    /// ou le terrain au-dessus d'un tunnel ne les touche pas, car le rayon part de la roue vers le bas. Adhérence :
    /// routes, peinture et herbe sur le terrain ([`Monde::adherence`]), nature du triangle ailleurs.
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
        if !(origine.is_finite() && direction.is_finite() && longueur.is_finite()) || longueur < 0.0 {
            return None;
        }
        let l = f64::from(longueur);
        if l > self.monde.terrain().resolution * LONGUEUR_MAX_MAILLES {
            return None;
        }
        let o = [f64::from(origine.x), f64::from(origine.y), f64::from(origine.z)];
        let d = [
            f64::from(direction.x),
            f64::from(direction.y),
            f64::from(direction.z),
        ];
        let i = self.monde.rayon(o, d, l, Roles::ROUES)?;
        let adherence = match i.source {
            SourceSol::Terrain => self.monde.adherence([i.point[0], i.point[2]], self.mouillage),
            _ => i.nature.adherence_a(self.mouillage),
        };
        Some(Contact {
            distance: i.t as f32,
            point: Vec3::new(i.point[0] as f32, i.point[1] as f32, i.point[2] as f32),
            normale: Vec3::new(i.normale[0] as f32, i.normale[1] as f32, i.normale[2] as f32),
            adherence,
        })
    }
}
