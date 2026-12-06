//! Géométrie plane (X, Z en mètres) : boîtes, polygones validés, distances.

use crate::{BORNE_COORDONNEE_M, ErreurVegetation, MAX_POINTS_POLYGONE};

/// Boîte alignée sur les axes, en mètres (`min` inclus, `max` inclus).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Boite {
    /// Coin bas (X, Z).
    pub min: [f32; 2],
    /// Coin haut (X, Z).
    pub max: [f32; 2],
}

impl Boite {
    /// Plus petite boîte qui contient les points (au moins un point).
    pub fn des_points(points: &[[f32; 2]]) -> Self {
        let mut b = Self {
            min: [f32::MAX; 2],
            max: [f32::MIN; 2],
        };
        for p in points {
            b.min[0] = b.min[0].min(p[0]);
            b.min[1] = b.min[1].min(p[1]);
            b.max[0] = b.max[0].max(p[0]);
            b.max[1] = b.max[1].max(p[1]);
        }
        b
    }

    /// Boîte agrandie de `marge` mètres de chaque côté.
    pub fn agrandie(self, marge: f32) -> Self {
        Self {
            min: [self.min[0] - marge, self.min[1] - marge],
            max: [self.max[0] + marge, self.max[1] + marge],
        }
    }

    /// Vrai si les deux boîtes se touchent.
    pub fn recoupe(&self, autre: &Boite) -> bool {
        self.min[0] <= autre.max[0]
            && autre.min[0] <= self.max[0]
            && self.min[1] <= autre.max[1]
            && autre.min[1] <= self.max[1]
    }

    /// Vrai si le point est dans la boîte.
    pub fn contient(&self, p: [f32; 2]) -> bool {
        p[0] >= self.min[0] && p[0] <= self.max[0] && p[1] >= self.min[1] && p[1] <= self.max[1]
    }
}

/// Distance du point `p` au segment `[a, b]`, en mètres.
pub fn distance_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ap = [p[0] - a[0], p[1] - a[1]];
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 > 0.0 {
        ((ap[0] * ab[0] + ap[1] * ab[1]) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let d = [ap[0] - ab[0] * t, ap[1] - ab[1] * t];
    (d[0] * d[0] + d[1] * d[1]).sqrt()
}

/// Vérifie qu'une coordonnée est finie et dans les bornes du monde.
pub(crate) fn verifier_point(p: [f32; 2]) -> Result<(), ErreurVegetation> {
    if p.iter().all(|c| c.is_finite() && c.abs() <= BORNE_COORDONNEE_M) {
        Ok(())
    } else {
        Err(ErreurVegetation::CoordonneeInvalide)
    }
}

/// Polygone simple validé (3 à [`MAX_POINTS_POLYGONE`] points, coordonnées finies et bornées, aire non nulle).
/// Le sens de parcours est libre. Le dernier point est relié au premier.
/// Dans un fichier : la liste des points `[[x, z], …]`, validée à la lecture.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "Vec<[f32; 2]>", into = "Vec<[f32; 2]>")]
pub struct Polygone {
    points: Vec<[f32; 2]>,
    boite: Boite,
}

impl Polygone {
    /// Valide et construit un polygone. Refuse une liste hors bornes (donnée de carte non fiable).
    pub fn nouveau(points: Vec<[f32; 2]>) -> Result<Self, ErreurVegetation> {
        if points.len() < 3 || points.len() > MAX_POINTS_POLYGONE {
            return Err(ErreurVegetation::PolygoneTaille { points: points.len() });
        }
        for p in &points {
            verifier_point(*p)?;
        }
        let mut aire2 = 0.0f64;
        for i in 0..points.len() {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            aire2 += f64::from(a[0]) * f64::from(b[1]) - f64::from(b[0]) * f64::from(a[1]);
        }
        if aire2.abs() < 1e-3 {
            return Err(ErreurVegetation::PolygoneDegenere);
        }
        let boite = Boite::des_points(&points);
        Ok(Self { points, boite })
    }

    /// Points du polygone.
    pub fn points(&self) -> &[[f32; 2]] {
        &self.points
    }

    /// Boîte englobante.
    pub fn boite(&self) -> Boite {
        self.boite
    }

    /// Vrai si le point est à l'intérieur (règle pair-impair).
    pub fn contient(&self, p: [f32; 2]) -> bool {
        if !self.boite.contient(p) {
            return false;
        }
        let mut dedans = false;
        let n = self.points.len();
        let mut j = n - 1;
        for i in 0..n {
            let a = self.points[i];
            let b = self.points[j];
            if (a[1] > p[1]) != (b[1] > p[1]) {
                let x = (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0];
                if p[0] < x {
                    dedans = !dedans;
                }
            }
            j = i;
        }
        dedans
    }

    /// Distance du point au bord du polygone, en mètres.
    pub fn distance_bord(&self, p: [f32; 2]) -> f32 {
        let n = self.points.len();
        let mut d = f32::MAX;
        for i in 0..n {
            d = d.min(distance_segment(p, self.points[i], self.points[(i + 1) % n]));
        }
        d
    }
}

impl TryFrom<Vec<[f32; 2]>> for Polygone {
    type Error = ErreurVegetation;

    fn try_from(points: Vec<[f32; 2]>) -> Result<Self, Self::Error> {
        Self::nouveau(points)
    }
}

impl From<Polygone> for Vec<[f32; 2]> {
    fn from(p: Polygone) -> Self {
        p.points
    }
}
