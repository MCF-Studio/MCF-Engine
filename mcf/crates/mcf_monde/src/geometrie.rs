//! Géométrie 3D des collisions, en `f64`, sans dépendance : vecteur [`V3`], polyèdre convexe [`Convexe`] (sommets et
//! plans des faces), formes de requête (segment de capsule, boîte orientée) et leurs fonctions d'appui.
//!
//! Tout est déterministe : mêmes opérations dans le même ordre, aucun hasard, aucun parcours de table de hachage.

use std::ops::{Add, Mul, Neg, Sub};

use mcf_geo::P2;

/// Vecteur 3D (m).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl V3 {
    pub const ZERO: V3 = V3::new(0.0, 0.0, 0.0);
    pub const Y: V3 = V3::new(0.0, 1.0, 0.0);

    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn de(a: [f64; 3]) -> Self {
        Self::new(a[0], a[1], a[2])
    }

    pub fn t(self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }

    pub fn dot(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: V3) -> V3 {
        V3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn len2(self) -> f64 {
        self.dot(self)
    }

    pub fn len(self) -> f64 {
        self.len2().sqrt()
    }

    /// Vecteur unitaire, `None` si (presque) nul ou non fini.
    pub fn unitaire(self) -> Option<V3> {
        let l = self.len();
        (l > 1e-12 && l.is_finite()).then(|| self * (1.0 / l))
    }

    pub fn min(self, o: V3) -> V3 {
        V3::new(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }

    pub fn max(self, o: V3) -> V3 {
        V3::new(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }

    pub fn fini(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        V3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        V3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Neg for V3 {
    type Output = V3;
    fn neg(self) -> V3 {
        V3::new(-self.x, -self.y, -self.z)
    }
}

impl Mul<f64> for V3 {
    type Output = V3;
    fn mul(self, k: f64) -> V3 {
        V3::new(self.x * k, self.y * k, self.z * k)
    }
}

/// Rotation d'un objet de la carte : cap autour de +Y, puis tangage (axe X de l'objet), puis roulis (axe Z), comme
/// `Quat::from_rotation_y(cap) * from_rotation_x(tangage) * from_rotation_z(roulis)` de l'éditeur. Matrice 3 × 3 par
/// lignes. Trigo `f64` de la bibliothèque standard, comme `mcf_carte::batiments::tourner`.
pub(crate) fn rotation_objet(cap_deg: f64, tangage_deg: f64, roulis_deg: f64) -> [[f64; 3]; 3] {
    let (sy, cy) = cap_deg.to_radians().sin_cos();
    let (sx, cx) = tangage_deg.to_radians().sin_cos();
    let (sz, cz) = roulis_deg.to_radians().sin_cos();
    let ry = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let rx = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let rz = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    produit(produit(ry, rx), rz)
}

fn produit(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut m = [[0.0; 3]; 3];
    for (i, ligne) in m.iter_mut().enumerate() {
        for (j, v) in ligne.iter_mut().enumerate() {
            *v = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    m
}

/// Applique une matrice 3 × 3 (par lignes).
pub(crate) fn appliquer(m: &[[f64; 3]; 3], v: V3) -> V3 {
    V3::new(
        m[0][0] * v.x + m[0][1] * v.y + m[0][2] * v.z,
        m[1][0] * v.x + m[1][1] * v.y + m[1][2] * v.z,
        m[2][0] * v.x + m[2][1] * v.y + m[2][2] * v.z,
    )
}

/// Plan d'une face : l'intérieur vérifie `n · x <= d` (`n` unitaire, vers l'extérieur).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Plan {
    pub n: V3,
    pub d: f64,
}

/// Polyèdre convexe : sommets et plans des faces, boîte englobante.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Convexe {
    pub sommets: Vec<V3>,
    pub plans: Vec<Plan>,
    pub min: V3,
    pub max: V3,
}

/// Fonction d'appui d'une forme convexe : point le plus loin dans la direction `d` (`d` non nul, pas forcément
/// unitaire). Égalité : le premier point, pour rester déterministe.
pub(crate) trait Appui {
    fn appui(&self, d: V3) -> V3;
}

impl Appui for Convexe {
    fn appui(&self, d: V3) -> V3 {
        let mut meilleur = self.sommets[0];
        let mut m = meilleur.dot(d);
        for s in &self.sommets[1..] {
            let v = s.dot(d);
            if v > m {
                m = v;
                meilleur = *s;
            }
        }
        meilleur
    }
}

impl Convexe {
    /// Polyèdre de ces sommets et de ces faces (normale non normalisée, point de la face). Les normales sont
    /// tournées vers l'extérieur d'après le centre des sommets. `None` : dégénéré ou non fini.
    fn depuis_faces(sommets: Vec<V3>, faces: &[(V3, V3)]) -> Option<Self> {
        if sommets.len() < 4 || !sommets.iter().all(|s| s.fini()) {
            return None;
        }
        let k = 1.0 / sommets.len() as f64;
        let centre = sommets.iter().fold(V3::ZERO, |a, s| a + *s * k);
        let mut plans = Vec::with_capacity(faces.len());
        for (n, p) in faces {
            let Some(mut n) = n.unitaire() else { continue };
            if n.dot(centre - *p) > 0.0 {
                n = -n;
            }
            // Face qui ne sépare pas le centre (volume plat) : polyèdre refusé.
            if n.dot(*p - centre) < 1e-6 {
                return None;
            }
            plans.push(Plan { n, d: n.dot(*p) });
        }
        if plans.len() < 4 {
            return None;
        }
        let (min, max) = sommets
            .iter()
            .fold((sommets[0], sommets[0]), |(a, b), s| (a.min(*s), b.max(*s)));
        Some(Self {
            sommets,
            plans,
            min,
            max,
        })
    }

    /// Prisme droit : polygone **convexe** `poly` (plan `(x, z)`, sens quelconque) extrudé de `y0` à `y1`.
    pub fn prisme(poly: &[P2], y0: f64, y1: f64) -> Option<Self> {
        let n = poly.len();
        if n < 3 || y1 - y0 < 1e-3 {
            return None;
        }
        let mut sommets = Vec::with_capacity(2 * n);
        for p in poly {
            sommets.push(V3::new(p[0], y0, p[1]));
        }
        for p in poly {
            sommets.push(V3::new(p[0], y1, p[1]));
        }
        let mut faces = Vec::with_capacity(n + 2);
        faces.push((V3::Y, V3::new(poly[0][0], y1, poly[0][1])));
        faces.push((-V3::Y, V3::new(poly[0][0], y0, poly[0][1])));
        for k in 0..n {
            let (a, b) = (poly[k], poly[(k + 1) % n]);
            let e = [b[0] - a[0], b[1] - a[1]];
            if e[0].hypot(e[1]) < 1e-6 {
                continue;
            }
            faces.push((V3::new(e[1], 0.0, -e[0]), V3::new(a[0], y0, a[1])));
        }
        Self::depuis_faces(sommets, &faces)
    }

    /// Parallélépipède de 8 coins : le coin `i` a le bit `k` de `i` à 1 du côté + de son axe `k` (boîte orientée
    /// transformée par une application affine quelconque, cisaillement compris).
    pub fn parallelepipede(coins: [V3; 8]) -> Option<Self> {
        let mut faces = Vec::with_capacity(6);
        for k in 0..3 {
            let (a, b) = ((k + 1) % 3, (k + 2) % 3);
            for cote in [0usize, 1] {
                let base = cote << k;
                let p0 = coins[base];
                let p1 = coins[base | (1 << a)];
                let p2 = coins[base | (1 << b)];
                faces.push(((p1 - p0).cross(p2 - p0), p0));
            }
        }
        Self::depuis_faces(coins.to_vec(), &faces)
    }

    /// Le point est dedans (bord compris).
    pub fn contient(&self, p: V3) -> bool {
        self.plans.iter().all(|f| f.n.dot(p) <= f.d + 1e-9)
    }

    /// Entrée du rayon `o + t·d` (`t` dans `[0, t_max]`) : `(t, normale)`. Rayon parti de l'intérieur : `t = 0`,
    /// normale opposée au rayon.
    pub fn rayon(&self, o: V3, d: V3, t_max: f64) -> Option<(f64, V3)> {
        let (mut t0, mut t1) = (0.0f64, t_max);
        let mut normale = None;
        for f in &self.plans {
            let denom = f.n.dot(d);
            let dist = f.d - f.n.dot(o);
            if denom.abs() < 1e-15 {
                if dist < 0.0 {
                    return None;
                }
                continue;
            }
            let t = dist / denom;
            if denom < 0.0 {
                if t > t0 {
                    t0 = t;
                    normale = Some(f.n);
                }
            } else if t < t1 {
                t1 = t;
            }
            if t0 > t1 {
                return None;
            }
        }
        Some((t0, normale.unwrap_or(-d)))
    }
}

/// Noyau d'une forme de requête : la forme est ce noyau convexe gonflé de `marge` (capsule = segment + rayon).
pub(crate) trait Noyau: Appui {
    fn marge(&self) -> f64;
    fn englobant(&self) -> (V3, V3);
}

/// Segment `[a, b]` gonflé de `rayon` : capsule (sphère si `a == b`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct SegmentGonfle {
    pub a: V3,
    pub b: V3,
    pub rayon: f64,
}

impl Appui for SegmentGonfle {
    fn appui(&self, d: V3) -> V3 {
        if self.b.dot(d) > self.a.dot(d) {
            self.b
        } else {
            self.a
        }
    }
}

impl Noyau for SegmentGonfle {
    fn marge(&self) -> f64 {
        self.rayon
    }
    fn englobant(&self) -> (V3, V3) {
        let r = V3::new(self.rayon, self.rayon, self.rayon);
        (self.a.min(self.b) - r, self.a.max(self.b) + r)
    }
}

/// Boîte orientée : centre, axes unitaires orthogonaux, demi-dimensions.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BoiteOrientee {
    pub centre: V3,
    pub axes: [V3; 3],
    pub demi: [f64; 3],
}

impl Appui for BoiteOrientee {
    fn appui(&self, d: V3) -> V3 {
        let mut p = self.centre;
        for k in 0..3 {
            let s = if self.axes[k].dot(d) >= 0.0 { 1.0 } else { -1.0 };
            p = p + self.axes[k] * (s * self.demi[k]);
        }
        p
    }
}

impl Noyau for BoiteOrientee {
    fn marge(&self) -> f64 {
        0.0
    }
    fn englobant(&self) -> (V3, V3) {
        let mut e = V3::ZERO;
        for k in 0..3 {
            let a = self.axes[k] * self.demi[k];
            e = e + V3::new(a.x.abs(), a.y.abs(), a.z.abs());
        }
        (self.centre - e, self.centre + e)
    }
}

/// Forme décalée d'une translation.
pub(crate) struct Decale<'a, F: Appui + ?Sized> {
    pub forme: &'a F,
    pub decalage: V3,
}

impl<F: Appui + ?Sized> Appui for Decale<'_, F> {
    fn appui(&self, d: V3) -> V3 {
        self.forme.appui(d) + self.decalage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Convexe {
        Convexe::prisme(&[[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]], 0.0, 2.0).expect("cube")
    }

    #[test]
    fn prisme_dans_les_deux_sens_et_plans_exterieurs() {
        let a = cube();
        let b = Convexe::prisme(&[[0.0, 2.0], [2.0, 2.0], [2.0, 0.0], [0.0, 0.0]], 0.0, 2.0).expect("cube");
        for c in [&a, &b] {
            assert_eq!(c.plans.len(), 6);
            assert!(c.contient(V3::new(1.0, 1.0, 1.0)));
            assert!(!c.contient(V3::new(3.0, 1.0, 1.0)));
            assert!(!c.contient(V3::new(1.0, 2.5, 1.0)));
        }
        assert!(Convexe::prisme(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]], 0.0, 1.0).is_none());
        assert!(Convexe::prisme(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], 0.0, 0.0).is_none());
    }

    #[test]
    fn rayon_entre_par_la_bonne_face() {
        let c = cube();
        let (t, n) = c.rayon(V3::new(-3.0, 1.0, 1.0), V3::new(1.0, 0.0, 0.0), 10.0).expect("touché");
        assert!((t - 3.0).abs() < 1e-12 && (n - V3::new(-1.0, 0.0, 0.0)).len() < 1e-12);
        assert!(c.rayon(V3::new(-3.0, 1.0, 1.0), V3::new(1.0, 0.0, 0.0), 2.9).is_none());
        assert!(c.rayon(V3::new(-3.0, 3.0, 1.0), V3::new(1.0, 0.0, 0.0), 10.0).is_none());
        let (t, n) = c.rayon(V3::new(1.0, 1.0, 1.0), V3::new(0.0, 0.0, 1.0), 10.0).expect("dedans");
        assert_eq!(t, 0.0);
        assert_eq!(n, V3::new(0.0, 0.0, -1.0));
    }

    #[test]
    fn rotation_comme_l_editeur() {
        // Cap de 90° : +X tourne vers −Z (vue de dessus), comme `tourner` de mcf_carte.
        let m = rotation_objet(90.0, 0.0, 0.0);
        let v = appliquer(&m, V3::new(1.0, 0.0, 0.0));
        assert!((v - V3::new(0.0, 0.0, -1.0)).len() < 1e-12, "{v:?}");
        let q = mcf_carte::batiments::tourner([1.0, 0.0], [0.0, 0.0], 90.0);
        assert!((v.x - q[0]).abs() < 1e-12 && (v.z - q[1]).abs() < 1e-12);
        // Tangage de 90° : +Y tourne vers +Z.
        let v = appliquer(&rotation_objet(0.0, 90.0, 0.0), V3::Y);
        assert!((v - V3::new(0.0, 0.0, 1.0)).len() < 1e-12, "{v:?}");
    }

    #[test]
    fn parallelepipede_tourne() {
        let m = rotation_objet(30.0, 10.0, -5.0);
        let mut coins = [V3::ZERO; 8];
        for (i, c) in coins.iter_mut().enumerate() {
            let s = |k: usize| if i >> k & 1 == 1 { 1.0 } else { -1.0 };
            *c = appliquer(&m, V3::new(s(0) * 2.0, s(1) * 1.0, s(2) * 0.5)) + V3::new(10.0, 0.0, 0.0);
        }
        let p = Convexe::parallelepipede(coins).expect("boîte");
        assert_eq!(p.plans.len(), 6);
        assert!(p.contient(V3::new(10.0, 0.0, 0.0)));
        assert!(!p.contient(V3::new(10.0, 1.5, 0.0)));
    }
}
