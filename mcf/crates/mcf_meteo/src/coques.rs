//! Coques étanches : l'eau de l'océan n'est **jamais** dessinée à l'intérieur d'une coque.
//!
//! La surface de l'océan est un maillage continu : sans rien de plus, une vague qui monte le long d'un navire
//! traverse la coque et apparaît sur le pont, entre les pavois, ou coupe la coque en deux. Une entité qui porte
//! [`CoqueEtanche`] chasse l'eau de son volume : le fragment shader de l'océan rejette (`discard`) tout point de la
//! surface situé dans la section exacte de la coque à sa hauteur. Ce qui reste visible, c'est l'eau autour de la
//! coque, jusqu'à son bordé ; les éclaboussures et l'écume (autres effets) ne sont pas concernées.
//!
//! Au-dessus de la coque, l'eau est chassée de l'**emprise du pont** sur toute la hauteur : une vague plus haute
//! que le pavois s'ouvre autour du navire, elle ne noie jamais le pont (choix de rendu du projet).
//!
//! Le volume est un **profil** : pour `NX` stations le long de l'axe X du modèle et `NY` hauteurs, la demi-largeur
//! de la section (|z| le plus grand du bordé à cette hauteur), mesurée sur les triangles de la coque
//! ([`ProfilCoque::depuis_triangles`]). Une coque symétrique bâbord / tribord, avant vers ±X, Y en haut (convention de
//! `mcf_navire`) ; un pont ouvert ou des pavois creux sont remplis jusqu'au bordé extérieur. La rentrée des hauts
//! (coque plus étroite au pavois qu'à la flottaison) est respectée : la section est celle de la hauteur, pas la
//! plus large en dessous.
//!
//! Côté GPU (`ocean.rs`, feature `rendu`) : les [`MAX_COQUES`] coques visibles les plus proches de la caméra météo.

use std::sync::Arc;

use bevy::prelude::*;

/// Stations le long de la coque.
pub const NX: usize = 48;
/// Hauteurs.
pub const NY: usize = 24;
/// Coques prises en compte à la fois (les plus proches de la caméra).
pub const MAX_COQUES: usize = 16;

/// Section d'une coque, dans le repère de l'entité qui porte [`CoqueEtanche`].
#[derive(Debug, Clone, PartialEq)]
pub struct ProfilCoque {
    /// Coin bas (x, y) du profil (m).
    pub min: Vec2,
    /// Coin haut (x, y).
    pub max: Vec2,
    /// Demi-largeur (m) à la station `i` (x) et la hauteur `j` (y) : `largeurs[j * NX + i]`, 0 hors de la coque.
    pub largeurs: Vec<f32>,
}

impl ProfilCoque {
    /// Abscisse de la station `i` (les stations vont d'un bout à l'autre, bouts compris).
    pub fn x(&self, i: usize) -> f32 {
        self.min.x + (self.max.x - self.min.x) * i as f32 / (NX - 1) as f32
    }

    /// Hauteur de la ligne `j`.
    pub fn y(&self, j: usize) -> f32 {
        self.min.y + (self.max.y - self.min.y) * j as f32 / (NY - 1) as f32
    }

    /// Profil d'une coque d'après ses triangles (repère de l'entité). `None` : coque vide ou plate.
    pub fn depuis_triangles(triangles: &[[Vec3; 3]]) -> Option<Self> {
        let sommets = triangles.iter().flatten().filter(|p| p.is_finite());
        let (a, b) = sommets.fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(a, b), p| {
            (a.min(*p), b.max(*p))
        });
        if !(b.x - a.x > 0.01 && b.y - a.y > 0.01) {
            return None;
        }
        let mut p = Self {
            min: Vec2::new(a.x, a.y),
            max: Vec2::new(b.x, b.y),
            largeurs: vec![0.0; NX * NY],
        };
        let pas_y = (p.max.y - p.min.y) / (NY - 1) as f32;
        for t in triangles {
            if t.iter().any(|s| !s.is_finite()) {
                continue;
            }
            let (tx0, tx1) = (t[0].x.min(t[1].x).min(t[2].x), t[0].x.max(t[1].x).max(t[2].x));
            for i in 0..NX {
                let x = p.x(i);
                if x < tx0 || x > tx1 {
                    continue;
                }
                // Points où le plan x = station coupe les arêtes du triangle (y, |z|).
                let mut coupe: Vec<Vec2> = Vec::with_capacity(3);
                for (u, v) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    if (u.x - x) * (v.x - x) > 0.0 {
                        continue;
                    }
                    if (u.x - v.x).abs() < 1e-6 {
                        // Arête dans le plan : ses deux bouts.
                        coupe.push(Vec2::new(u.y, u.z));
                        coupe.push(Vec2::new(v.y, v.z));
                    } else {
                        let s = (x - u.x) / (v.x - u.x);
                        let q = u.lerp(v, s);
                        coupe.push(Vec2::new(q.y, q.z));
                    }
                }
                // Le segment (ou les points) de la coupe : la demi-largeur à chaque hauteur qu'il traverse.
                for k in 0..coupe.len() {
                    for l in k..coupe.len() {
                        let (c, d) = (coupe[k], coupe[l]);
                        let (y0, y1) = (c.x.min(d.x), c.x.max(d.x));
                        let j0 = ((y0 - p.min.y) / pas_y).ceil().max(0.0) as usize;
                        let j1 = (((y1 - p.min.y) / pas_y).floor() as usize).min(NY - 1);
                        for j in j0..=j1 {
                            let y = p.y(j);
                            let z = if (d.x - c.x).abs() < 1e-6 {
                                c.y.abs().max(d.y.abs())
                            } else {
                                c.y.lerp(d.y, (y - c.x) / (d.x - c.x)).abs()
                            };
                            let w = &mut p.largeurs[j * NX + i];
                            *w = w.max(z);
                        }
                    }
                }
            }
        }
        // Ligne du haut : l'emprise du pont (la plus grande demi-largeur de la station). Au-dessus de la coque,
        // l'eau est chassée de cette emprise : une vague plus haute que le pavois s'ouvre autour du navire au lieu
        // de noyer le pont.
        for i in 0..NX {
            let emprise = (0..NY).map(|j| p.largeurs[j * NX + i]).fold(0.0, f32::max);
            p.largeurs[(NY - 1) * NX + i] = emprise;
        }
        p.largeurs.iter().any(|w| *w > 0.0).then_some(p)
    }

    /// Demi-largeur interpolée en `(x, y)` (repère de la coque), comme le shader de l'océan.
    pub fn demi_largeur(&self, x: f32, y: f32) -> f32 {
        if x <= self.min.x || x >= self.max.x || y <= self.min.y {
            return 0.0;
        }
        // Au-dessus de la coque : son emprise (ligne du haut), sur toute la hauteur.
        let y = y.min(self.max.y);
        let fx = (x - self.min.x) / (self.max.x - self.min.x) * (NX - 1) as f32;
        let fy = (y - self.min.y) / (self.max.y - self.min.y) * (NY - 1) as f32;
        let (i, j) = ((fx as usize).min(NX - 2), (fy as usize).min(NY - 2));
        let (sx, sy) = (fx - i as f32, fy - j as f32);
        let l = |i: usize, j: usize| self.largeurs[j * NX + i];
        let bas = l(i, j) + (l(i + 1, j) - l(i, j)) * sx;
        let haut = l(i, j + 1) + (l(i + 1, j + 1) - l(i, j + 1)) * sx;
        bas + (haut - bas) * sy
    }

    /// Le point `p` (repère de la coque) est-il dans la coque ? `marge` : retrait vers l'intérieur (m).
    pub fn contient(&self, p: Vec3, marge: f32) -> bool {
        p.z.abs() < self.demi_largeur(p.x, p.y) - marge
    }
}

/// L'eau n'entre pas dans cette coque (voir le module). Le profil est dans le repère de l'entité.
#[derive(Component, Debug, Clone)]
pub struct CoqueEtanche(pub Arc<ProfilCoque>);

#[cfg(test)]
mod tests {
    use super::*;

    /// Boîte fermée `[-l/2, l/2] × [0, h] × [-w/2, w/2]` en 12 triangles.
    fn boite(l: f32, h: f32, w: f32) -> Vec<[Vec3; 3]> {
        let c = |x: f32, y: f32, z: f32| Vec3::new(x * l * 0.5, y * h, z * w * 0.5);
        let s = [
            c(-1.0, 0.0, -1.0),
            c(1.0, 0.0, -1.0),
            c(1.0, 0.0, 1.0),
            c(-1.0, 0.0, 1.0),
            c(-1.0, 1.0, -1.0),
            c(1.0, 1.0, -1.0),
            c(1.0, 1.0, 1.0),
            c(-1.0, 1.0, 1.0),
        ];
        let f = [
            [0, 1, 2, 3],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [3, 2, 6, 7],
            [0, 3, 7, 4],
            [1, 2, 6, 5],
        ];
        f.iter()
            .flat_map(|q| [[s[q[0]], s[q[1]], s[q[2]]], [s[q[0]], s[q[2]], s[q[3]]]])
            .collect()
    }

    #[test]
    fn une_boite_chasse_l_eau_de_tout_son_volume_et_pas_au_dela() {
        let p = ProfilCoque::depuis_triangles(&boite(20.0, 4.0, 6.0)).expect("profil");
        assert!(p.contient(Vec3::new(0.0, 2.0, 2.9), 0.0));
        assert!(p.contient(Vec3::new(9.0, 1.0, -2.5), 0.0));
        assert!(!p.contient(Vec3::new(0.0, 2.0, 3.1), 0.0), "hors du bordé");
        assert!(!p.contient(Vec3::new(10.5, 2.0, 0.0), 0.0), "devant l'étrave");
        assert!(
            p.contient(Vec3::new(0.0, 4.5, 0.0), 0.0),
            "au-dessus du pavois : la vague ne noie pas le pont"
        );
        assert!(
            p.contient(Vec3::new(0.0, 30.0, 2.9), 0.0),
            "toute la hauteur au-dessus de l'emprise"
        );
        assert!(
            !p.contient(Vec3::new(0.0, 4.5, 3.1), 0.0),
            "hors de l'emprise, l'eau reste"
        );
    }

    #[test]
    fn une_coque_qui_rentre_vers_le_haut_garde_sa_section_a_chaque_hauteur() {
        // Section en trapèze : 3 m de demi-largeur au fond, 2 m en haut (rentrée des hauts).
        let (l, h) = (20.0_f32, 4.0_f32);
        let mut t = Vec::new();
        for (x0, x1) in [(-l / 2.0, l / 2.0)] {
            for sz in [-1.0_f32, 1.0] {
                let b0 = Vec3::new(x0, 0.0, 3.0 * sz);
                let b1 = Vec3::new(x1, 0.0, 3.0 * sz);
                let h0 = Vec3::new(x0, h, 2.0 * sz);
                let h1 = Vec3::new(x1, h, 2.0 * sz);
                t.push([b0, b1, h1]);
                t.push([b0, h1, h0]);
            }
        }
        let p = ProfilCoque::depuis_triangles(&t).expect("profil");
        let w_bas = p.demi_largeur(0.0, 0.2);
        let w_haut = p.demi_largeur(0.0, 3.0);
        assert!((w_bas - 2.95).abs() < 0.06, "{w_bas}");
        assert!((w_haut - 2.25).abs() < 0.06, "{w_haut}");
        assert!(
            !p.contient(Vec3::new(0.0, 3.0, 2.6), 0.0),
            "sous la rentrée, l'eau reste dehors"
        );
    }

    #[test]
    fn rien_a_chasser_sans_triangles() {
        assert!(ProfilCoque::depuis_triangles(&[]).is_none());
    }
}
