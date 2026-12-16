//! Découpe du terrain fin et grossier contre les sections de la voûte.
use bevy::prelude::*;
use mcf_carte::paysage::{GenreSouterrain, GeoGrotte};

use crate::collisions::ARC;

fn gauche(g: &GeoGrotte, i: usize) -> Vec3 {
    let a = g.axe[i.saturating_sub(1)];
    let b = g.axe[(i + 1).min(g.axe.len() - 1)];
    Vec3::new((b[1] - a[1]) as f32, 0., (a[0] - b[0]) as f32).normalize_or_zero()
}

/// Point `i` de l'axe, relatif à `origine` (m, coordonnées monde `[x, y, z]`) : la différence est faite en `f64`,
/// avant le passage en `f32` (`docs/origine-rendu.md`). Origine nulle : coordonnées monde, comme avant.
fn centre(g: &GeoGrotte, i: usize, origine: [f64; 3]) -> Vec3 {
    Vec3::new(
        (g.axe[i][0] - origine[0]) as f32,
        (g.sols[i] - origine[1]) as f32,
        (g.axe[i][1] - origine[2]) as f32,
    )
}

/// Demi-espace intérieur du côté négatif. Origine locale pour les cartes de plusieurs km.
struct Plan(Vec3, Vec3);

impl Plan {
    fn distance(&self, p: Vec3) -> f32 {
        self.1.dot(p - self.0)
    }
}

pub(super) struct Tranche {
    min: Vec3,
    max: Vec3,
    plans: Vec<Plan>,
}

impl Tranche {
    fn touche(&self, min: Vec3, max: Vec3) -> bool {
        self.min.cmple(max).all() && self.max.cmpge(min).all()
    }

    /// Soustrait un volume convexe. À chaque plan, le morceau extérieur est définitif.
    /// On garde les polygones entiers jusqu'à la dernière coupe pour éviter les éclats.
    fn retirer(&self, mut poly: Vec<Vec3>, sortie: &mut Vec<Vec<Vec3>>) {
        if self
            .plans
            .iter()
            .any(|plan| poly.iter().all(|&p| plan.distance(p) >= 0.))
        {
            sortie.push(poly);
            return;
        }
        for plan in &self.plans {
            if poly.iter().all(|&p| plan.distance(p) <= 0.) {
                continue;
            }
            let mut dehors = Vec::new();
            let mut dedans = Vec::new();
            let mut a = poly[poly.len() - 1];
            let mut da = plan.distance(a);
            for b in poly {
                let db = plan.distance(b);
                if da * db < 0. {
                    // Interpoler le déplacement local pour éviter les éclats aux grandes coordonnées.
                    let p = a + (b - a) * (da / (da - db));
                    dehors.push(p);
                    dedans.push(p);
                }
                if db >= 0. {
                    dehors.push(b);
                }
                if db <= 0. {
                    dedans.push(b);
                }
                a = b;
                da = db;
            }
            if dehors.len() >= 3 {
                sortie.push(dehors);
            }
            if dedans.len() < 3 {
                return;
            }
            poly = dedans;
        }
    }
    // Les deux premières faces délimitent la tranche mais ne bloquent jamais la vue.
    fn obstacle(&self, cible: Vec3, rayon: Vec3, limite: &mut f32) {
        let mut debut = 0.0_f32;
        let mut fin = *limite;
        let (mut entree, mut sortie) = (false, false);
        for (i, plan) in self.plans.iter().enumerate() {
            let d = plan.distance(cible);
            let v = plan.1.dot(rayon);
            if v.abs() < 1e-6 {
                if d > 0. {
                    return;
                }
                continue;
            }
            let t = -d / v;
            if v < 0. && t > debut {
                debut = t;
                entree = i >= 2;
            }
            if v > 0. && t < fin {
                fin = t;
                sortie = i >= 2;
            }
            if debut > fin {
                return;
            }
        }
        if entree {
            *limite = debut;
        } else if sortie {
            *limite = fin;
        }
    }
}

/// Ne construit les plans que pour les tronçons proches du morceau de terrain. `min`, `max` et les plans rendus sont
/// relatifs à `origine` (m, coordonnées monde) ; origine nulle : coordonnées monde.
pub(super) fn tranches<'a>(
    grottes: impl Iterator<Item = &'a GeoGrotte>,
    min: Vec3,
    max: Vec3,
    origine: [f64; 3],
) -> Vec<Tranche> {
    let mut resultat = Vec::new();
    for g in grottes.filter(|g| g.genre == GenreSouterrain::Tunnel) {
        let w = g.demi_largeur as f32;
        let h = g.hauteur as f32;
        for i in 1..g.axe.len() {
            let (a, b) = (centre(g, i - 1, origine), centre(g, i, origine));
            let (l, r) = (gauche(g, i - 1), gauche(g, i));
            let marge = l.abs().max(r.abs()) * w + Vec3::splat(0.03);
            let mut tranche = Tranche {
                min: a.min(b) - marge,
                max: a.max(b) + marge + Vec3::Y * h,
                plans: Vec::new(),
            };
            if !tranche.touche(min, max) {
                continue;
            }
            let axe = b - a;
            let longueur = axe.xz().length();
            if longueur < 1e-5 {
                continue;
            }
            let avant = Vec3::new(axe.x, 0., axe.z) / longueur;
            let haut = Vec3::Y - avant * (axe.y / longueur);
            let droite = avant.cross(Vec3::Y);
            tranche.plans.reserve_exact(ARC + 3);
            // Les sections internes se recouvrent de quelques millimètres pour absorber
            // les arrondis f32, sans jamais dépasser les portails.
            let debut = if i == 1 { a } else { a - avant * 0.005 };
            let fin = if i + 1 == g.axe.len() {
                b
            } else {
                b + avant * 0.005
            };
            tranche.plans.extend([
                Plan(debut, Vec3::Y.cross(l)),
                Plan(fin, r.cross(Vec3::Y)),
                Plan(a - Vec3::Y * 0.02, -haut),
            ]);
            // Demi-ellipse polygonale, avec 2 cm de recouvrement sous le parement.
            let pas = std::f32::consts::PI / ARC as f32;
            for k in 0..ARC {
                let (s, c) = bevy::math::ops::sin_cos((k as f32 + 0.5) * pas);
                let n = droite * (c / w) + haut * (s / h);
                tranche.plans.push(Plan(
                    a + n * (bevy::math::ops::cos(pas * 0.5) / n.length_squared()) - n.normalize() * 0.02,
                    n,
                ));
            }
            resultat.push(tranche);
            // Un tracé qui repasse des milliers de fois sur la même tuile ne doit pas
            // épuiser la mémoire. Laisser le terrain intact au-delà du budget.
            if resultat.len() >= 16_384 {
                return Vec::new();
            }
        }
    }
    resultat
}

pub(super) fn decouper(tri: [Vec3; 3], tranches: &[Tranche]) -> Option<Vec<Vec<Vec3>>> {
    let min = tri[0].min(tri[1]).min(tri[2]);
    let max = tri[0].max(tri[1]).max(tri[2]);
    let mut proches = tranches.iter().filter(|t| t.touche(min, max)).peekable();
    proches.peek()?;
    let mut morceaux = vec![tri.to_vec()];
    for t in proches {
        let mut suite = Vec::new();
        for p in morceaux {
            t.retirer(p, &mut suite);
            if suite.len() > 1024 {
                return None;
            }
        }
        morceaux = suite;
        if morceaux.is_empty() {
            break;
        }
    }
    Some(morceaux)
}

/// Position de la caméra en promenade, avec une garde devant la voûte.
/// Les deux plans des portails laissent passer le bras de caméra.
pub fn oeil_promenade(d: &mcf_carte::Derive, cible: Vec3, oeil: Vec3) -> Vec3 {
    let rayon = oeil - cible;
    let mut limite = 1.;
    for t in tranches(d.grottes.values(), cible.min(oeil), cible.max(oeil), [0.0; 3]) {
        t.obstacle(cible, rayon, &mut limite);
    }
    if limite < 1. {
        cible + rayon.normalize_or_zero() * (limite * rayon.length() - 0.25).max(0.05)
    } else {
        oeil
    }
}
