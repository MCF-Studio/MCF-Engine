//! Sol de la physique des véhicules ([`mcf_vehicule::Sol`]) tiré du monde : terrain affiché et sols posés (toits,
//! dalles des bâtiments, sols des grottes et des tunnels ; ponts à l'étape 4 de E-8), adhérence selon la surface et
//! le mouillage.

use std::sync::Arc;

use bevy::math::{Mat3, Quat, Vec3};
use mcf_vehicule::{Boite, Contact, PlanDecor, Sol, plan_boite_contre_boite};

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

impl crate::Obb {
    /// Boîte du monde convertie en obstacle de véhicule. Le signe du troisième axe
    /// ne change pas la boîte, même pour un modèle retourné par une échelle négative.
    pub fn boite_vehicule(&self) -> Boite {
        let v = |p: [f64; 3]| Vec3::from_array(p.map(|x| x as f32));
        let x = v(self.axes[0]);
        let y = v(self.axes[1]);
        Boite {
            centre: v(self.centre),
            demi: v(self.demi),
            rotation: Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y))).normalize(),
        }
    }
}

/// Instantané des portes à l'entrée en conduite. Les angles et les boîtes sont calculés une seule fois.
struct SolPortes {
    sol: SolMonde,
    portes: Vec<(usize, Boite)>,
    rayon_max: f32,
}

impl SolMonde {
    /// Ajoute les obstacles des portes dans leur pose actuelle. Si une porte bouge,
    /// renouveler l'instantané. Le rang dans `Monde::portes` donne un identifiant stable.
    pub fn avec_portes(
        self,
        mut ouverture: impl FnMut(&crate::PorteCollision) -> f64,
    ) -> impl Sol + Send + Sync + 'static {
        let mut portes: Vec<_> = self
            .monde
            .portes()
            .iter()
            .map(|p| p.boite_a(ouverture(p)).boite_vehicule())
            .enumerate()
            .collect();
        let rayon_max = portes.iter().map(|(_, p)| p.demi.length()).fold(0.0, f32::max);
        portes.sort_unstable_by(|a, b| a.1.centre.x.total_cmp(&b.1.centre.x));
        SolPortes {
            sol: self,
            portes,
            rayon_max,
        }
    }
}

// Deux recherches binaires dans le tableau trié une fois à la prise du volant.
// Les indices restent ceux du monde, même si deux battants ont la même abscisse.
fn portes_proches(
    portes: &[(usize, Boite)],
    caisse: &Boite,
    rayon_max: f32,
) -> impl Iterator<Item = (usize, Boite)> {
    let marge = caisse.demi.length() + rayon_max;
    let x = caisse.centre.x;
    let debut = portes.partition_point(|(_, b)| b.centre.x < x - marge);
    let fin = portes.partition_point(|(_, b)| b.centre.x <= x + marge);
    portes[debut..fin].iter().copied()
}

fn plans_portes(portes: impl Iterator<Item = (usize, Boite)>, caisse: &Boite, sortie: &mut Vec<PlanDecor>) {
    let rayon2 = caisse.demi.length_squared();
    const MAX: usize = 16;
    let debut = sortie.len();
    let profondeur = |p: &PlanDecor| (p.point - caisse.centre).dot(p.normale) + caisse.rayon_sur(p.normale);
    let comparer =
        |a: &PlanDecor, b: &PlanDecor| profondeur(b).total_cmp(&profondeur(a)).then(a.id.cmp(&b.id));
    for (rang, porte) in portes {
        // (a + b)² ≤ 2(a² + b²) : rejet large sans racine par porte.
        if porte.centre.distance_squared(caisse.centre) > 2.0 * (rayon2 + porte.demi.length_squared()) {
            continue;
        }
        let Some(mut plan) = plan_boite_contre_boite(&porte, caisse, 1.0, rang as u64) else {
            continue;
        };
        // Projeter le centre de la caisse sur le plan, au lieu de prendre
        // le centre parfois lointain d'une porte de hangar.
        plan.point = caisse.centre + plan.normale * (plan.point - caisse.centre).dot(plan.normale);
        if sortie.len() - debut < MAX {
            sortie.push(plan);
        } else if let Some(dernier) = sortie[debut..].iter_mut().max_by(|a, b| comparer(a, b))
            && comparer(&plan, dernier).is_lt()
        {
            *dernier = plan;
        }
    }
    sortie[debut..].sort_unstable_by_key(|p| p.id);
}

impl Sol for SolPortes {
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
        self.sol.lancer(origine, direction, longueur)
    }

    fn plans_contre_boite(&self, caisse: &Boite, sortie: &mut Vec<PlanDecor>) {
        plans_portes(
            portes_proches(&self.portes, caisse, self.rayon_max),
            caisse,
            sortie,
        );
    }
}

impl Sol for SolMonde {
    /// Sans état d'ouverture fourni, les portes du monde sont fermées.
    fn plans_contre_boite(&self, caisse: &Boite, sortie: &mut Vec<PlanDecor>) {
        if self.monde.portes().is_empty() {
            return;
        }
        let portes = self.monde.portes().iter().map(|p| p.obb.boite_vehicule());
        plans_portes(portes.enumerate(), caisse, sortie);
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MouvementPorte, Obb, PorteCollision};
    use mcf_vehicule::{Commandes, Fiche, Preferences, SolPlan, Vehicule, fiche::BERLINE};

    struct Garage(Boite);
    impl Sol for Garage {
        fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
            SolPlan::default().lancer(origine, direction, longueur)
        }
        fn plans_contre_boite(&self, caisse: &Boite, sortie: &mut Vec<PlanDecor>) {
            plans_portes(std::iter::once((0, self.0)), caisse, sortie);
        }
    }

    fn porte() -> PorteCollision {
        PorteCollision {
            id: "garage".into(),
            batiment: mcf_carte::Id(1),
            noeud: "volet".into(),
            indice_noeud: 0,
            obb: Obb {
                centre: [0., 1.5, -8.],
                axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                demi: [3., 1.5, 0.04],
            },
            mouvement: MouvementPorte::Enroulement {
                origine: [0., 3., -8.],
                axe: [0., -1., 0.],
                echelle_ouverte: 0.01,
            },
        }
    }

    #[test]
    fn berline_et_porte_de_garage() {
        let fiche = Arc::new(Fiche::lire(BERLINE.as_bytes()).expect("berline"));
        for fraction in [0., 0.1, 1.] {
            let sol = Garage(porte().boite_a(fraction).boite_vehicule());
            let mut v = Vehicule::nouveau(fiche.clone(), Vec3::ZERO, Quat::IDENTITY);
            v.vitesse = Vec3::NEG_Z * 12.0;
            let mut choc = false;
            for _ in 0..80 {
                v.avancer(1.0 / 64.0, Commandes::default(), &Preferences::default(), &sol);
                choc |= v.choc.is_some();
            }
            println!("ouverture {fraction}, centre {:?}, choc {choc}", v.centre);
            assert_eq!(choc, fraction < 1.);
            assert!(if fraction < 1. {
                v.centre.z > -8.
            } else {
                v.centre.z < -10.
            });
        }
    }

    #[test]
    fn recherche_des_portes_conserve_les_identifiants_du_monde() {
        let b = porte().obb.boite_vehicule();
        let mut battants: Vec<_> = (-1000..=1000)
            .rev()
            .enumerate()
            .map(|(i, k)| {
                (
                    i,
                    Boite {
                        centre: b.centre + Vec3::X * (k as f32 * 6.0),
                        ..b
                    },
                )
            })
            .collect();
        battants.sort_unstable_by(|a, b| a.1.centre.x.total_cmp(&b.1.centre.x));
        let voisins: Vec<_> = portes_proches(&battants, &b, b.demi.length())
            .map(|(id, _)| id)
            .collect();
        assert_eq!(voisins, [1001, 1000, 999]);
    }

    #[test]
    fn portes_limitees_par_profondeur_et_triees_par_identifiant() {
        let caisse = Boite {
            centre: Vec3::new(0., 1., -6.1),
            demi: Vec3::new(1., 0.6, 2.),
            rotation: Quat::IDENTITY,
        };
        let mut plans = Vec::new();
        let portes = (0..40).map(|k| {
            let mut b = porte().obb.boite_vehicule();
            b.centre.z += k as f32 * 0.001;
            b
        });
        plans_portes(portes.enumerate(), &caisse, &mut plans);
        assert!(plans.iter().map(|p| p.id).eq(24..40));
    }
}
