//! Lueur de la ville (C-2026-12-19-E10, étape 2, `mcf/docs/ambiance.md` § « Étape 5, partie 2 ») : halo orangé
//! au-dessus des quartiers éclairés, vu de loin, sur l'horizon et le ciel.
//!
//! Les zones viennent du **bâti de la carte** (déjà lu et validé par `mcf_carte`), pas d'un nouveau fichier :
//! [`zones_depuis_bati`] range les bâtiments dans une grille de [`CASE_M`] et garde une zone par case dont la
//! surface de plancher dépasse [`SEUIL_PLANCHER_M2`]. Calcul pur, sans rendu : l'éditeur et le jeu l'appellent au
//! chargement et à chaque révision du bâti, jamais à chaque image.
//!
//! Le bâti reste une entrée non fiable : nombres non finis ignorés, coordonnées bornées à [`COORD_MAX_M`], surface
//! d'un bâtiment bornée à [`PLANCHER_MAX_M2`], au plus [`ZONES_MAX`] zones (les plus fortes gardées). Par image,
//! au plus [`DESSINEES_MAX`] zones dessinées ([`zones_a_dessiner`], demande de Boss : ville dense).

use bevy::math::{Vec2, Vec3};

/// Côté d'une case de la grille (m).
pub const CASE_M: f32 = 400.0;
/// Coordonnées horizontales et altitude acceptées (± m) : la carte fait 32 km de côté.
pub const COORD_MAX_M: f32 = 20_000.0;
/// Surface de plancher maximale comptée pour un seul bâtiment (m²) : un bâtiment faux ne fait pas une ville.
pub const PLANCHER_MAX_M2: f32 = 500_000.0;
/// Surface de plancher minimale d'une case pour porter une zone (m²) : ≈ un pâté de petits immeubles.
pub const SEUIL_PLANCHER_M2: f32 = 20_000.0;
/// Surface de plancher d'une case pour une force de 1 (m²) : centre dense (≈ 1,9 fois la surface de la case).
pub const PLANCHER_PLEIN_M2: f32 = 300_000.0;
/// Nombre maximal de zones gardées sur toute la carte.
pub const ZONES_MAX: usize = 2_048;
/// Nombre maximal de zones dessinées par image.
pub const DESSINEES_MAX: usize = 256;
/// Rayon horizontal d'une zone (m), de la force 0 à la force 1. Plus grand que la demi-case : les zones voisines se
/// recouvrent et le halo n'a pas de bord de grille.
pub const RAYON_M: (f32, f32) = (300.0, 600.0);
/// Bornes du rayon (m), quelle que soit la formule.
pub const RAYON_BORNES_M: (f32, f32) = (200.0, 800.0);
/// Hauteur d'une zone au-dessus du sol (m), de la force 0 à la force 1.
pub const HAUTEUR_M: (f32, f32) = (150.0, 400.0);

/// Un bâtiment vu par la lueur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointBati {
    /// Centre de l'empreinte (x, z monde, m).
    pub centre: Vec2,
    /// Altitude du sol au pied du bâtiment (m).
    pub sol: f32,
    /// Surface de plancher (aire de l'empreinte × niveaux, m²).
    pub plancher_m2: f32,
}

/// Une zone de lueur : ellipsoïde aplati posé au sol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoneLueur {
    /// Centre au sol (m) : barycentre des bâtiments de la case, pondéré par leur plancher.
    pub centre: Vec3,
    /// Demi-axe horizontal (m).
    pub rayon: f32,
    /// Demi-axe vertical (m).
    pub hauteur: f32,
    /// Force dans [0, 1].
    pub force: f32,
}

#[derive(Default, Clone, Copy)]
struct Cumul {
    plancher: f64,
    x: f64,
    z: f64,
    sol: f64,
}

fn valide(p: &PointBati) -> bool {
    p.centre.is_finite()
        && p.sol.is_finite()
        && p.plancher_m2.is_finite()
        && p.plancher_m2 > 0.0
        && p.centre.x.abs() <= COORD_MAX_M
        && p.centre.y.abs() <= COORD_MAX_M
        && p.sol.abs() <= COORD_MAX_M
}

/// Zones de lueur depuis le bâti. Sortie triée par force décroissante (puis par case : ordre stable, le même
/// sur toutes les machines), au plus [`ZONES_MAX`] zones.
pub fn zones_depuis_bati(points: impl IntoIterator<Item = PointBati>) -> Vec<ZoneLueur> {
    // Coordonnées bornées : au plus 100 × 100 cases, un tableau fixe suffit (pas de table de hachage).
    const COTE: usize = (2.0 * COORD_MAX_M / CASE_M) as usize + 1;
    let mut cases = vec![Cumul::default(); COTE * COTE];
    for p in points.into_iter().filter(valide) {
        let i = (((p.centre.x + COORD_MAX_M) / CASE_M) as usize).min(COTE - 1);
        let j = (((p.centre.y + COORD_MAX_M) / CASE_M) as usize).min(COTE - 1);
        let w = f64::from(p.plancher_m2.min(PLANCHER_MAX_M2));
        let c = &mut cases[j * COTE + i];
        c.plancher += w;
        c.x += w * f64::from(p.centre.x);
        c.z += w * f64::from(p.centre.y);
        c.sol += w * f64::from(p.sol);
    }
    let mut zones: Vec<(usize, ZoneLueur)> = cases
        .iter()
        .enumerate()
        .filter(|(_, c)| c.plancher >= f64::from(SEUIL_PLANCHER_M2))
        .map(|(k, c)| {
            let force = ((c.plancher / f64::from(PLANCHER_PLEIN_M2)) as f32).clamp(0.0, 1.0);
            let centre = Vec3::new(
                (c.x / c.plancher) as f32,
                (c.sol / c.plancher) as f32,
                (c.z / c.plancher) as f32,
            );
            let rayon =
                (RAYON_M.0 + (RAYON_M.1 - RAYON_M.0) * force).clamp(RAYON_BORNES_M.0, RAYON_BORNES_M.1);
            let hauteur = HAUTEUR_M.0 + (HAUTEUR_M.1 - HAUTEUR_M.0) * force;
            (
                k,
                ZoneLueur {
                    centre,
                    rayon,
                    hauteur,
                    force,
                },
            )
        })
        .collect();
    zones.sort_by(|a, b| b.1.force.total_cmp(&a.1.force).then(a.0.cmp(&b.0)));
    zones.truncate(ZONES_MAX);
    zones.into_iter().map(|(_, z)| z).collect()
}

/// Indices des zones à dessiner cette image, au plus `max` (borné à [`DESSINEES_MAX`]) : celles de plus grand
/// poids `force × rayon / distance` (une grosse ville lointaine passe avant un petit quartier proche, mais un
/// quartier très proche passe avant une ville à l'horizon). Caméra non finie : aucune zone.
pub fn zones_a_dessiner(zones: &[ZoneLueur], camera: Vec3, max: usize) -> Vec<usize> {
    let max = max.min(DESSINEES_MAX);
    if !camera.is_finite() || max == 0 {
        return Vec::new();
    }
    let mut poids: Vec<(f32, usize)> = zones
        .iter()
        .enumerate()
        .map(|(i, z)| {
            let d = camera.distance(z.centre).max(z.rayon);
            (z.force * z.rayon / d, i)
        })
        .collect();
    if poids.len() > max {
        poids.select_nth_unstable_by(max - 1, |a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        poids.truncate(max);
    }
    let mut indices: Vec<usize> = poids.into_iter().map(|(_, i)| i).collect();
    indices.sort_unstable();
    indices
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bati(x: f32, z: f32, plancher: f32) -> PointBati {
        PointBati {
            centre: Vec2::new(x, z),
            sol: 10.0,
            plancher_m2: plancher,
        }
    }

    /// Quartier : `n` immeubles de `plancher` m² autour de (x, z).
    fn quartier(x: f32, z: f32, n: usize, plancher: f32) -> Vec<PointBati> {
        (0..n)
            .map(|k| bati(x + (k % 10) as f32 * 15.0, z + (k / 10) as f32 * 15.0, plancher))
            .collect()
    }

    #[test]
    fn vide_et_quartier_maigre_sans_zone() {
        assert!(zones_depuis_bati(Vec::new()).is_empty());
        // 5 maisons de 150 m² : sous le seuil.
        assert!(zones_depuis_bati(quartier(0.0, 0.0, 5, 150.0)).is_empty());
    }

    #[test]
    fn centre_dense_force_pleine_et_barycentre() {
        let zones = zones_depuis_bati(quartier(100.0, 100.0, 60, 6_000.0));
        assert_eq!(zones.len(), 1);
        let z = zones[0];
        assert_eq!(z.force, 1.0);
        assert_eq!(z.rayon, RAYON_M.1);
        assert_eq!(z.hauteur, HAUTEUR_M.1);
        assert!((z.centre.y - 10.0).abs() < 1e-3);
        // Barycentre : x de 100 à 235, z de 100 à 175.
        assert!((z.centre.x - 167.5).abs() < 1e-2, "{z:?}");
        assert!((z.centre.z - 137.5).abs() < 1e-2, "{z:?}");
    }

    #[test]
    fn force_proportionnelle_et_tri() {
        let mut points = quartier(-5_000.0, 0.0, 10, 3_000.0); // 30 000 m² : force 0,1
        points.extend(quartier(5_000.0, 0.0, 10, 15_000.0)); // 150 000 m² : force 0,5
        let zones = zones_depuis_bati(points);
        assert_eq!(zones.len(), 2);
        assert!((zones[0].force - 0.5).abs() < 1e-4);
        assert!((zones[1].force - 0.1).abs() < 1e-4);
        assert!(zones[0].centre.x > 0.0);
        for z in &zones {
            assert!((RAYON_BORNES_M.0..=RAYON_BORNES_M.1).contains(&z.rayon));
            assert!((HAUTEUR_M.0..=HAUTEUR_M.1).contains(&z.hauteur));
        }
    }

    #[test]
    fn entrees_folles_ignorees_ou_bornees() {
        let mut points = vec![
            PointBati {
                centre: Vec2::new(f32::NAN, 0.0),
                sol: 0.0,
                plancher_m2: 1e6,
            },
            PointBati {
                centre: Vec2::new(0.0, 0.0),
                sol: f32::INFINITY,
                plancher_m2: 1e6,
            },
            PointBati {
                centre: Vec2::new(0.0, 0.0),
                sol: 0.0,
                plancher_m2: f32::NAN,
            },
            PointBati {
                centre: Vec2::new(0.0, 0.0),
                sol: 0.0,
                plancher_m2: -1e6,
            },
            PointBati {
                centre: Vec2::new(1e9, 0.0),
                sol: 0.0,
                plancher_m2: 1e6,
            },
            PointBati {
                centre: Vec2::new(0.0, -20_001.0),
                sol: 0.0,
                plancher_m2: 1e6,
            },
            PointBati {
                centre: Vec2::new(0.0, 0.0),
                sol: 1e7,
                plancher_m2: 1e6,
            },
        ];
        assert!(zones_depuis_bati(points.clone()).is_empty());
        // Un seul bâtiment énorme : borné à PLANCHER_MAX_M2, donc force pleine mais pas plus.
        points.push(bati(0.0, 0.0, f32::MAX));
        let zones = zones_depuis_bati(points);
        assert_eq!(zones.len(), 1);
        assert_eq!(zones[0].force, 1.0);
        assert!(zones[0].centre.is_finite());
        // Bords exacts de la carte acceptés, sans débordement d'indice.
        let bords = [bati(20_000.0, 20_000.0, 1e5), bati(-20_000.0, -20_000.0, 1e5)];
        assert_eq!(zones_depuis_bati(bords).len(), 2);
    }

    #[test]
    fn plafond_des_zones_garde_les_plus_fortes() {
        // 100 × 100 cases toutes remplies : 10 000 zones candidates.
        let mut points = Vec::new();
        for j in 0..100 {
            for i in 0..100 {
                let plancher = if i == 7 && j == 9 {
                    400_000.0
                } else {
                    25_000.0 + (i + j) as f32
                };
                points.push(bati(
                    -19_800.0 + i as f32 * CASE_M,
                    -19_800.0 + j as f32 * CASE_M,
                    plancher,
                ));
            }
        }
        let zones = zones_depuis_bati(points.clone());
        assert_eq!(zones.len(), ZONES_MAX);
        assert_eq!(zones[0].force, 1.0);
        assert!(zones.windows(2).all(|w| w[0].force >= w[1].force));
        // Même entrée, même sortie (ordre stable).
        assert_eq!(zones, zones_depuis_bati(points));
    }

    #[test]
    fn dessin_borne_et_proche_avant_lointain() {
        let zone = |x: f32, force: f32| ZoneLueur {
            centre: Vec3::new(x, 0.0, 0.0),
            rayon: 400.0,
            hauteur: 200.0,
            force,
        };
        let zones: Vec<ZoneLueur> = (0..1_000).map(|k| zone(k as f32 * 400.0, 0.5)).collect();
        let vues = zones_a_dessiner(&zones, Vec3::ZERO, usize::MAX);
        assert_eq!(vues.len(), DESSINEES_MAX);
        // À force égale : les plus proches.
        assert_eq!(vues, (0..DESSINEES_MAX).collect::<Vec<_>>());
        // Une ville forte au loin passe avant un quartier faible proche.
        let deux = [zone(1_000.0, 0.05), zone(8_000.0, 1.0)];
        assert_eq!(zones_a_dessiner(&deux, Vec3::ZERO, 1), vec![1]);
        // Caméra folle ou maximum nul : rien.
        assert!(zones_a_dessiner(&zones, Vec3::NAN, 10).is_empty());
        assert!(zones_a_dessiner(&zones, Vec3::ZERO, 0).is_empty());
        // Moins de zones que le maximum : toutes.
        assert_eq!(zones_a_dessiner(&deux, Vec3::ZERO, 10), vec![0, 1]);
    }
}
