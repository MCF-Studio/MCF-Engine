//! Surfaces de marche et obstacles d'un pont, conservés dans le repère du navire.
//! L'index est construit une fois ; aucune lecture des maillages pendant la marche.

use bevy::prelude::*;

const PAS: f32 = 0.5;
/// Rayon du personnage sur le pont (m).
pub const RAYON: f32 = 0.24;
const MARCHE: f32 = 0.32;

/// Géométrie praticable d'un navire, utilisable aussi sans rendu.
#[derive(Component, Debug)]
pub struct PontPraticable {
    sols: Vec<[Vec3; 3]>,
    murs: Vec<[Vec3; 3]>,
    origine: Vec2,
    nx: usize,
    nz: usize,
    index: Vec<(Vec<u32>, Vec<u32>)>,
    poste: Vec3,
}

/// Hauteur du triangle `t` à la verticale de `p` (x, z), s'il le couvre.
pub(crate) fn hauteur(t: &[Vec3; 3], p: Vec2) -> Option<f32> {
    let a = t[0].xz();
    let u = t[1].xz() - a;
    let v = t[2].xz() - a;
    let determinant = u.perp_dot(v);
    if determinant.abs() < 1e-8 {
        return None;
    }
    let q = p - a;
    let s = q.perp_dot(v) / determinant;
    let r = u.perp_dot(q) / determinant;
    (s >= -1e-5 && r >= -1e-5 && s + r <= 1.00001)
        .then(|| t[0].y + s * (t[1].y - t[0].y) + r * (t[2].y - t[0].y))
}

impl PontPraticable {
    /// Construit un index borné depuis le pont, les escaliers et les obstacles statiques.
    pub fn depuis_triangles(sols: &[[Vec3; 3]], obstacles: &[[Vec3; 3]]) -> Option<Self> {
        if sols.len() > 50_000 || obstacles.len() > 100_000 {
            return None;
        }
        let sols: Vec<_> = sols
            .iter()
            .copied()
            .filter(|t| {
                t.iter().all(|p| p.is_finite()) && {
                    let n = (t[1] - t[0]).cross(t[2] - t[0]);
                    n.length_squared() > 1e-8 && n.normalize().y.abs() > 0.65
                }
            })
            .collect();
        if sols.is_empty() {
            return None;
        }
        let (a, b) = sols
            .iter()
            .flatten()
            .fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(a, b), p| {
                (a.min(p.xz()), b.max(p.xz()))
            });
        let taille = ((b - a) / PAS).ceil();
        if taille.max_element() > 256.0 {
            return None;
        }
        let (nx, nz) = ((taille.x as usize).max(1), (taille.y as usize).max(1));
        if nx.checked_mul(nz)? > 16_384 {
            return None;
        }
        let murs: Vec<_> = obstacles
            .iter()
            .copied()
            .filter(|t| {
                t.iter().all(|p| p.is_finite()) && {
                    let n = (t[1] - t[0]).cross(t[2] - t[0]);
                    n.length_squared() > 1e-8 && n.normalize().y.abs() < 0.8
                }
            })
            .collect();
        let mut pont = Self {
            sols,
            murs,
            origine: a,
            nx,
            nz,
            index: vec![(Vec::new(), Vec::new()); nx * nz],
            poste: Vec3::ZERO,
        };
        let mut references = 0;
        for (genre, triangles) in [&pont.sols, &pont.murs].into_iter().enumerate() {
            for (id, t) in triangles.iter().enumerate() {
                let min = t.iter().fold(Vec2::splat(f32::MAX), |a, p| a.min(p.xz()));
                let max = t.iter().fold(Vec2::splat(f32::MIN), |a, p| a.max(p.xz()));
                let debut = ((min - a) / PAS).floor().max(Vec2::ZERO);
                let fin = ((max - a) / PAS)
                    .floor()
                    .min(Vec2::new(nx as f32 - 1.0, nz as f32 - 1.0));
                if debut.x > fin.x || debut.y > fin.y {
                    continue;
                }
                for z in debut.y as usize..=fin.y as usize {
                    for x in debut.x as usize..=fin.x as usize {
                        references += 1;
                        if references > 2_000_000 {
                            return None;
                        }
                        let case = &mut pont.index[x + z * nx];
                        if genre == 0 {
                            case.0.push(id as u32);
                        } else {
                            case.1.push(id as u32);
                        }
                    }
                }
            }
        }
        // Avant +X : le poste virtuel est sur la partie arrière, au centre du pont supérieur.
        let cible = Vec2::new(a.x + (b.x - a.x) * 0.18, (a.y + b.y) * 0.5);
        let mut meilleur = None;
        for z in 0..nz {
            for x in 0..nx {
                let p = a + Vec2::new(x as f32 + 0.5, z as f32 + 0.5) * PAS;
                let Some(y) = pont.sol(p, None) else { continue };
                let position = Vec3::new(p.x, y, p.y);
                if !pont.appui(position) || pont.repousser(position).distance(position) > 0.01 {
                    continue;
                }
                let distance = p.distance_squared(cible);
                if meilleur.is_none_or(|(d, _)| distance < d) {
                    meilleur = Some((distance, position));
                }
            }
        }
        pont.poste = meilleur?.1;
        Some(pont)
    }

    fn case(&self, p: Vec2) -> Option<&(Vec<u32>, Vec<u32>)> {
        let q = ((p - self.origine) / PAS).floor();
        if !q.is_finite() || q.x < 0.0 || q.y < 0.0 || q.x >= self.nx as f32 || q.y >= self.nz as f32 {
            return None;
        }
        self.index.get(q.x as usize + q.y as usize * self.nx)
    }

    fn sol(&self, p: Vec2, reference: Option<f32>) -> Option<f32> {
        self.case(p)?
            .0
            .iter()
            .filter_map(|i| hauteur(&self.sols[*i as usize], p))
            .filter(|h| reference.is_none_or(|y| *h <= y + MARCHE && *h >= y - 0.55))
            .max_by(f32::total_cmp)
    }

    fn appui(&self, p: Vec3) -> bool {
        // Tout le disque reste porté : ni chute à travers le pont, ni pas au-dessus du bordé.
        [
            Vec2::ZERO,
            Vec2::X,
            Vec2::NEG_X,
            Vec2::Y,
            Vec2::NEG_Y,
            Vec2::new(0.707, 0.707),
            Vec2::new(-0.707, 0.707),
            Vec2::new(0.707, -0.707),
            Vec2::new(-0.707, -0.707),
        ]
        .iter()
        .all(|d| {
            // Le disque peut chevaucher deux marches ; le centre limite séparément la hauteur du pas.
            let point = p.xz() + *d * RAYON;
            self.case(point).is_some_and(|case| {
                case.0
                    .iter()
                    .any(|i| hauteur(&self.sols[*i as usize], point).is_some_and(|h| (h - p.y).abs() <= 0.55))
            })
        })
    }

    fn repousser(&self, mut p: Vec3) -> Vec3 {
        for _ in 0..3 {
            let centre = p.xz();
            let min = ((centre - Vec2::splat(RAYON) - self.origine) / PAS)
                .floor()
                .max(Vec2::ZERO);
            let max = ((centre + Vec2::splat(RAYON) - self.origine) / PAS)
                .floor()
                .min(Vec2::new(self.nx as f32 - 1.0, self.nz as f32 - 1.0));
            if min.x > max.x || min.y > max.y {
                return p;
            }
            for z in min.y as usize..=max.y.max(min.y) as usize {
                for x in min.x as usize..=max.x.max(min.x) as usize {
                    let Some(case) = self.index.get(x + z * self.nx) else {
                        continue;
                    };
                    for i in &case.1 {
                        let t = &self.murs[*i as usize];
                        let y = p.y + 0.8;
                        let mut points = [Vec2::ZERO; 3];
                        let mut n = 0;
                        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                            if (a.y - y) * (b.y - y) > 0.0 || (b.y - a.y).abs() < 1e-6 {
                                continue;
                            }
                            let point = (a + (b - a) * ((y - a.y) / (b.y - a.y))).xz();
                            if points[..n].iter().all(|p| p.distance_squared(point) > 1e-8) {
                                points[n] = point;
                                n += 1;
                            }
                        }
                        if n < 2 {
                            continue;
                        }
                        let v = points[1] - points[0];
                        let u = ((p.xz() - points[0]).dot(v) / v.length_squared().max(1e-8)).clamp(0.0, 1.0);
                        let proche = points[0] + u * v;
                        let d = p.xz() - proche;
                        let longueur = d.length();
                        if longueur < RAYON && longueur > 1e-6 {
                            let q = proche + d * (RAYON / longueur);
                            p.x = q.x;
                            p.z = q.y;
                        }
                    }
                }
            }
        }
        p
    }

    /// Poste virtuel du pont arrière, pieds dans le repère du navire.
    pub fn poste_arriere(&self) -> Vec3 {
        self.poste
    }

    /// Marche avec glissement sur les obstacles, marches d'escalier et garde au bord du pont.
    pub fn deplacer(&self, depart: Vec3, deplacement: Vec2) -> Vec3 {
        if !depart.is_finite() || !deplacement.is_finite() {
            return depart;
        }
        let nombre = (deplacement.length() / 0.1).ceil().clamp(1.0, 64.0) as usize;
        let pas = deplacement.clamp_length_max(6.4) / nombre as f32;
        let mut p = depart;
        for _ in 0..nombre {
            let essais = [pas, Vec2::new(pas.x, 0.0), Vec2::new(0.0, pas.y)];
            for d in essais {
                let cible = p.xz() + d;
                let Some(y) = self.sol(cible, Some(p.y)) else {
                    continue;
                };
                let mut q = self.repousser(Vec3::new(cible.x, y, cible.y));
                let Some(sol) = self.sol(q.xz(), Some(p.y)) else {
                    continue;
                };
                q.y = sol;
                if self.appui(q) {
                    p = q;
                    break;
                }
            }
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn carre(x: f32, y: f32, z: f32, largeur: f32) -> [[Vec3; 3]; 2] {
        let (a, b, c, d) = (
            Vec3::new(x, y, z),
            Vec3::new(x + largeur, y, z),
            Vec3::new(x + largeur, y, z + largeur),
            Vec3::new(x, y, z + largeur),
        );
        [[a, b, c], [a, c, d]]
    }
    #[test]
    fn pont_borne_et_deplacement_nul_stable() {
        let p = PontPraticable::depuis_triangles(&carre(-2.0, 1.0, -2.0, 4.0), &[]).expect("pont valide");
        let pied = p.poste_arriere();
        let bord = p.deplacer(pied, Vec2::new(100.0, 0.0));
        assert!(bord.x < 2.0 - RAYON + 0.001 && bord.y == 1.0);
        assert_eq!(p.deplacer(pied, Vec2::ZERO), pied);
    }
    #[test]
    fn obstacle_marches_et_donnees_invalides() {
        let mut sols = carre(-2.0, 0.0, -2.0, 4.0).to_vec();
        sols.extend(carre(0.5, 0.2, -0.5, 1.0));
        let mur = [
            [
                Vec3::new(0.0, 0.0, -2.0),
                Vec3::new(0.0, 2.0, -2.0),
                Vec3::new(0.0, 2.0, 2.0),
            ],
            [
                Vec3::new(0.0, 0.0, -2.0),
                Vec3::new(0.0, 2.0, 2.0),
                Vec3::new(0.0, 0.0, 2.0),
            ],
        ];
        let p = PontPraticable::depuis_triangles(&sols, &mur).expect("pont valide");
        assert!(p.deplacer(Vec3::new(-1.0, 0.0, 0.0), Vec2::new(2.0, 0.0)).x <= -RAYON + 0.001);
        let p = PontPraticable::depuis_triangles(&sols, &[]).expect("pont valide");
        assert!((p.deplacer(Vec3::new(0.1, 0.0, 0.0), Vec2::new(0.8, 0.0)).y - 0.2).abs() < 0.001);
        assert!(PontPraticable::depuis_triangles(&[[Vec3::NAN; 3]], &[]).is_none());
    }

    #[test]
    fn partir_du_pont_arriere_et_descendre_par_escalier() {
        let rectangle = |x0: f32, x1: f32, y: f32, z0: f32, z1: f32| {
            let (a, b, c, d) = (
                Vec3::new(x0, y, z0),
                Vec3::new(x1, y, z0),
                Vec3::new(x1, y, z1),
                Vec3::new(x0, y, z1),
            );
            [[a, b, c], [a, c, d]]
        };
        let mut sols = rectangle(-7.0, 7.0, 1.7, -2.0, 2.0).to_vec();
        sols.extend(rectangle(-7.0, -3.35, 3.05, -2.0, 2.0));
        for i in 0..9 {
            let x = -3.35 + i as f32 * 0.15;
            sols.extend(rectangle(x, x + 0.15, 3.05 - (i + 1) as f32 * 0.15, -1.5, -0.8));
        }
        let pont = PontPraticable::depuis_triangles(&sols, &[]).expect("pont avec escalier");
        let depart = pont.poste_arriere();
        assert!((depart.y - 3.05).abs() < 0.001 && depart.x < -3.35);
        let direct = pont.deplacer(depart, Vec2::new(5.0, 0.0));
        assert!(
            direct.x < -3.2 && direct.y > 3.0,
            "pas de chute au bord du château"
        );
        let escalier = pont.deplacer(depart, Vec2::new(0.0, -1.15 - depart.z));
        let principal = pont.deplacer(escalier, Vec2::new(5.0, 0.0));
        assert!(
            principal.x > 0.0 && (principal.y - 1.7).abs() < 0.001,
            "escalier bloqué : {principal:?}"
        );
    }
}
