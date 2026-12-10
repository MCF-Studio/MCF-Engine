//! Portes et autres ouvrants animables des bâtiments modélisés (C-2026-12-10-OUVRANTS, décision de Boss) : UNE
//! boîte orientée ([`Obb`]) par porte, position fermée, et son mouvement ([`MouvementPorte`]), en coordonnées du
//! monde. Le maillage complet de la porte sert seulement au rendu.
//!
//! - Une porte = un nœud du modèle dont les `extras` décrivent un mouvement lisible (mêmes règles que la promenade
//!   de l'éditeur : `hinge_axis`, `move_axis`, `open_mode: roll`, alias du Studio `type` + `axe`). Un ouvrant nommé
//!   sans mouvement lisible (« ouvrant mort ») n'a pas de boîte : il reste traversable, comme avant.
//! - Boîte : axes du nœud ; étendue = points des `-col` sous le nœud, ou à défaut de ses maillages visuels.
//! - L'état (ouvert, fermé, fraction) appartient au jeu : le serveur décide et le réplique. [`PorteCollision::
//!   boite_a`] donne la boîte pour une fraction d'ouverture.
//! - Ordre de [`crate::Monde::portes`] : trié par [`PorteCollision::id`], le même chez le serveur et le client.
//! - Calculs en `f64` avec `+ − × ÷ sqrt` et `libm` (sinus, cosinus) : mêmes résultats sous Windows et Linux.

use mcf_carte::Id;

/// Boîte orientée : centre, trois axes unitaires orthogonaux, demi-longueurs (m) sur ces axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Obb {
    /// Centre.
    pub centre: [f64; 3],
    /// Axes unitaires et orthogonaux.
    pub axes: [[f64; 3]; 3],
    /// Demi-longueurs sur `axes` (m, ≥ 0).
    pub demi: [f64; 3],
}

/// Mouvement d'une porte, repère du monde, de la position fermée (0) à la position ouverte (1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MouvementPorte {
    /// Rotation autour de la charnière : droite qui passe par `pivot`, d'axe unitaire `axe`. Angle signé (radians,
    /// sens direct autour de `axe`) de la porte ouverte.
    Rotation {
        /// Point de la charnière (origine du nœud animable).
        pivot: [f64; 3],
        /// Axe unitaire de la charnière.
        axe: [f64; 3],
        /// Angle de la porte ouverte (radians, borné à ±π).
        angle_ouvert_rad: f64,
    },
    /// Porte coulissante.
    Translation {
        /// Direction unitaire.
        direction: [f64; 3],
        /// Course de la porte ouverte (m, ≥ 0).
        course_m: f64,
    },
    /// Volet roulant : la boîte se réduit le long de `axe`, vers le plan qui passe par `origine`.
    Enroulement {
        /// Origine du nœud animable.
        origine: [f64; 3],
        /// Axe unitaire.
        axe: [f64; 3],
        /// Échelle du volet ouvert sur `axe` (0,01 à 1).
        echelle_ouverte: f64,
    },
}

/// Porte d'un bâtiment modélisé : boîte fermée, mouvement, et de quoi retrouver le nœud visuel à animer.
#[derive(Debug, Clone, PartialEq)]
pub struct PorteCollision {
    /// Identifiant stable : `<bâtiment>/<nœud>` (bâtiment en 16 chiffres hexadécimaux, comme `Id` affiché). Si deux
    /// portes d'un même modèle ont le même nom de nœud, la deuxième et les suivantes ont `#<indice du nœud>` en plus.
    pub id: String,
    /// Bâtiment.
    pub batiment: Id,
    /// Nom du nœud animable dans le modèle (128 caractères au plus) : le nœud que le rendu fait bouger.
    pub noeud: String,
    /// Indice du nœud dans le `.glb` du modèle (`nodes[k]`).
    pub indice_noeud: usize,
    /// Boîte de collision, porte fermée.
    pub obb: Obb,
    /// Mouvement.
    pub mouvement: MouvementPorte,
}

/// Contact d'une capsule avec une boîte ([`Obb::capsule`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContactObb {
    /// Normale unitaire : sens dans lequel pousser la capsule pour la sortir de la boîte.
    pub normale: [f64; 3],
    /// Enfoncement (m, > 0 si contact) : déplacer la capsule de `normale × profondeur` la sort de la boîte.
    pub profondeur: f64,
    /// Point de la boîte le plus proche de l'axe de la capsule.
    pub point: [f64; 3],
}

fn scalaire(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn plus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn moins(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn fois(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn croix(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Vecteur `v` tourné de l'angle (sinus `s`, cosinus `c`) autour de l'axe unitaire `k` (Rodrigues).
fn tourner_axe(v: [f64; 3], k: [f64; 3], s: f64, c: f64) -> [f64; 3] {
    plus(
        plus(fois(v, c), fois(croix(k, v), s)),
        fois(k, scalaire(k, v) * (1.0 - c)),
    )
}

/// Itérations de la recherche du point de l'axe d'une capsule le plus proche d'une boîte (section d'or) : l'écart
/// final est 0,618⁶⁰ ≈ 3 × 10⁻¹³ de la longueur du segment.
const ITERATIONS_CAPSULE: usize = 60;

impl Obb {
    /// Coordonnées de `p` dans le repère de la boîte (centre, axes).
    pub fn local(&self, p: [f64; 3]) -> [f64; 3] {
        let d = moins(p, self.centre);
        [
            scalaire(d, self.axes[0]),
            scalaire(d, self.axes[1]),
            scalaire(d, self.axes[2]),
        ]
    }

    /// Point du monde de coordonnées `l` dans le repère de la boîte.
    pub fn monde(&self, l: [f64; 3]) -> [f64; 3] {
        self.axes
            .iter()
            .zip(l)
            .fold(self.centre, |p, (a, x)| plus(p, fois(*a, x)))
    }

    /// Vecteur `v` du monde dans le repère de la boîte.
    fn local_vecteur(&self, v: [f64; 3]) -> [f64; 3] {
        [
            scalaire(v, self.axes[0]),
            scalaire(v, self.axes[1]),
            scalaire(v, self.axes[2]),
        ]
    }

    /// `p` est-il dans la boîte (bord compris) ?
    pub fn contient(&self, p: [f64; 3]) -> bool {
        let l = self.local(p);
        (0..3).all(|k| l[k].abs() <= self.demi[k])
    }

    /// Point de la boîte le plus proche de `p` (`p` lui-même s'il est dedans).
    pub fn point_proche(&self, p: [f64; 3]) -> [f64; 3] {
        let l = self.local(p);
        self.monde(self.borner(l))
    }

    fn borner(&self, l: [f64; 3]) -> [f64; 3] {
        [
            l[0].clamp(-self.demi[0], self.demi[0]),
            l[1].clamp(-self.demi[1], self.demi[1]),
            l[2].clamp(-self.demi[2], self.demi[2]),
        ]
    }

    /// Carré de la distance de `l` (repère de la boîte) à la boîte.
    fn distance2_locale(&self, l: [f64; 3]) -> f64 {
        (0..3)
            .map(|k| {
                let e = (l[k].abs() - self.demi[k]).max(0.0);
                e * e
            })
            .sum()
    }

    /// Premier point d'entrée du rayon `o + t·d` dans la boîte, pour `0 ≤ t ≤ t_max` : `(t, normale unitaire de la
    /// face touchée, vers l'extérieur)`. Origine dans la boîte : `None` (le rayon sort, il n'entre pas).
    pub fn rayon(&self, o: [f64; 3], d: [f64; 3], t_max: f64) -> Option<(f64, [f64; 3])> {
        let (ol, dl) = (self.local(o), self.local_vecteur(d));
        let (mut entree, mut sortie) = (f64::NEG_INFINITY, f64::INFINITY);
        let mut face = None;
        for k in 0..3 {
            if dl[k].abs() < 1e-15 {
                if ol[k].abs() > self.demi[k] {
                    return None;
                }
                continue;
            }
            let (a, b) = ((-self.demi[k] - ol[k]) / dl[k], (self.demi[k] - ol[k]) / dl[k]);
            // Le rayon entre par la face −demi s'il va vers +axe, sinon par la face +demi.
            let (e, s, signe) = if dl[k] > 0.0 { (a, b, -1.0) } else { (b, a, 1.0) };
            if e > entree {
                entree = e;
                face = Some((k, signe));
            }
            sortie = sortie.min(s);
        }
        let (k, signe) = face?;
        if entree > sortie || entree < 0.0 || entree > t_max {
            return None;
        }
        Some((entree, fois(self.axes[k], signe)))
    }

    /// Contact de la capsule d'axe `[a, b]` et de rayon `rayon` avec la boîte, s'ils se touchent.
    pub fn capsule(&self, a: [f64; 3], b: [f64; 3], rayon: f64) -> Option<ContactObb> {
        let (al, bl) = (self.local(a), self.local(b));
        let ab = moins(bl, al);
        let point = |t: f64| plus(al, fois(ab, t));
        // Distance d'un point du segment à la boîte : convexe en t, minimum par section d'or (déterministe).
        let f = |t: f64| self.distance2_locale(point(t));
        let r = 0.5 * (5f64.sqrt() - 1.0);
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        let (mut x1, mut x2) = (hi - r * (hi - lo), lo + r * (hi - lo));
        let (mut f1, mut f2) = (f(x1), f(x2));
        for _ in 0..ITERATIONS_CAPSULE {
            if f1 <= f2 {
                hi = x2;
                x2 = x1;
                f2 = f1;
                x1 = hi - r * (hi - lo);
                f1 = f(x1);
            } else {
                lo = x1;
                x1 = x2;
                f1 = f2;
                x2 = lo + r * (hi - lo);
                f2 = f(x2);
            }
        }
        // Les bouts du segment d'abord (souvent le minimum quand la capsule est loin).
        let t = [0.0, 1.0, 0.5 * (lo + hi)]
            .into_iter()
            .min_by(|x, y| f(*x).total_cmp(&f(*y)))
            .unwrap_or(0.0);
        // Affinage par projections alternées (boîte puis segment) : la section d'or ne distingue plus deux points
        // dont les distances diffèrent de moins d'un ulp (bord d'un palier de distance égale).
        let mut t = t;
        let l2 = scalaire(ab, ab);
        for _ in 0..4 {
            if l2 <= 0.0 {
                break;
            }
            let q = self.borner(point(t));
            let tn = (scalaire(moins(q, al), ab) / l2).clamp(0.0, 1.0);
            if f(tn) > f(t) {
                break;
            }
            t = tn;
        }
        let p = point(t);
        let d2 = self.distance2_locale(p);
        if d2.is_nan() || d2 >= rayon * rayon {
            return None;
        }
        let (n, profondeur, q) = if d2 > 1e-24 {
            let q = self.borner(p);
            let d = d2.sqrt();
            (fois(moins(p, q), 1.0 / d), rayon - d, q)
        } else {
            // Axe de la capsule dans la boîte : sortie par la face la plus proche.
            let k = (0..3)
                .min_by(|x, y| (self.demi[*x] - p[*x].abs()).total_cmp(&(self.demi[*y] - p[*y].abs())))
                .unwrap_or(0);
            let signe = if p[k] < 0.0 { -1.0 } else { 1.0 };
            let mut n = [0.0; 3];
            n[k] = signe;
            let mut q = p;
            q[k] = signe * self.demi[k];
            (n, rayon + (self.demi[k] - p[k].abs()), q)
        };
        let normale = plus(
            plus(fois(self.axes[0], n[0]), fois(self.axes[1], n[1])),
            fois(self.axes[2], n[2]),
        );
        Some(ContactObb {
            normale,
            profondeur,
            point: self.monde(q),
        })
    }
}

impl PorteCollision {
    /// Boîte de la porte ouverte à la fraction `ouverture` du mouvement (0 : fermée, 1 : ouverte ; bornée à
    /// `[0, 1]`, valeur non finie = 0). Le jeu applique son lissage avant (la promenade de l'éditeur : `3u² − 2u³`).
    pub fn boite_a(&self, ouverture: f64) -> Obb {
        let u = if ouverture.is_finite() {
            ouverture.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut b = self.obb;
        match self.mouvement {
            MouvementPorte::Rotation {
                pivot,
                axe,
                angle_ouvert_rad,
            } => {
                let a = angle_ouvert_rad * u;
                let (s, c) = (libm::sin(a), libm::cos(a));
                b.centre = plus(pivot, tourner_axe(moins(b.centre, pivot), axe, s, c));
                for a in &mut b.axes {
                    *a = tourner_axe(*a, axe, s, c);
                }
            }
            MouvementPorte::Translation { direction, course_m } => {
                b.centre = plus(b.centre, fois(direction, course_m * u))
            }
            MouvementPorte::Enroulement {
                origine,
                axe,
                echelle_ouverte,
            } => {
                let f = 1.0 + (echelle_ouverte - 1.0) * u;
                // Axe de la boîte le plus proche de l'axe d'enroulement (le même, au signe près : axes du nœud).
                let k = (0..3)
                    .max_by(|x, y| {
                        scalaire(b.axes[*x], axe)
                            .abs()
                            .total_cmp(&scalaire(b.axes[*y], axe).abs())
                    })
                    .unwrap_or(0);
                let c = scalaire(moins(b.centre, origine), b.axes[k]);
                b.centre = plus(b.centre, fois(b.axes[k], c * f - c));
                b.demi[k] *= f;
            }
        }
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proche(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
    }

    /// Porte de 1 m (x) × 2 m (y) × 0,04 m (z), charnière verticale au bord x = 0, centre en (0,5 ; 1 ; 0).
    fn porte(mouvement: MouvementPorte) -> PorteCollision {
        PorteCollision {
            id: "0000000000000001/Door".into(),
            batiment: Id(1),
            noeud: "Door".into(),
            indice_noeud: 0,
            obb: Obb {
                centre: [0.5, 1.0, 0.0],
                axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                demi: [0.5, 1.0, 0.02],
            },
            mouvement,
        }
    }

    #[test]
    fn rotation_autour_de_la_charniere() {
        let p = porte(MouvementPorte::Rotation {
            pivot: [0.0; 3],
            axe: [0.0, 1.0, 0.0],
            angle_ouvert_rad: std::f64::consts::FRAC_PI_2,
        });
        assert_eq!(p.boite_a(0.0), p.obb);
        assert_eq!(p.boite_a(f64::NAN), p.obb, "non fini : fermée");
        // Quart de tour direct autour de +Y : +X va vers −Z.
        let b = p.boite_a(1.0);
        assert!(proche(b.centre, [0.0, 1.0, -0.5]), "{b:?}");
        assert!(proche(b.axes[0], [0.0, 0.0, -1.0]), "{b:?}");
        assert_eq!(b.demi, p.obb.demi);
        // Au-delà de 1 : borné.
        assert_eq!(p.boite_a(3.0), b);
    }

    #[test]
    fn translation_et_enroulement() {
        let t = porte(MouvementPorte::Translation {
            direction: [1.0, 0.0, 0.0],
            course_m: 0.9,
        });
        assert!(proche(t.boite_a(0.5).centre, [0.95, 1.0, 0.0]));
        // Volet : origine en haut (y = 2), échelle 0,1 sur Y : la boîte remonte vers le haut.
        let v = porte(MouvementPorte::Enroulement {
            origine: [0.0, 2.0, 0.0],
            axe: [0.0, -1.0, 0.0],
            echelle_ouverte: 0.1,
        });
        let b = v.boite_a(1.0);
        assert!((b.demi[1] - 0.1).abs() < 1e-12, "{b:?}");
        assert!(proche(b.centre, [0.5, 1.9, 0.0]), "{b:?}");
    }

    #[test]
    fn rayon_entre_par_la_bonne_face() {
        let b = porte(MouvementPorte::Translation {
            direction: [1.0, 0.0, 0.0],
            course_m: 0.0,
        })
        .obb;
        let (t, n) = b.rayon([0.5, 1.0, 5.0], [0.0, 0.0, -1.0], 10.0).expect("touché");
        assert!(
            (t - 4.98).abs() < 1e-12 && proche(n, [0.0, 0.0, 1.0]),
            "{t} {n:?}"
        );
        assert!(
            b.rayon([0.5, 1.0, 5.0], [0.0, 0.0, -1.0], 4.0).is_none(),
            "trop loin"
        );
        assert!(
            b.rayon([0.5, 1.0, 5.0], [0.0, 0.0, 1.0], 10.0).is_none(),
            "dos tourné"
        );
        assert!(
            b.rayon([2.0, 1.0, 5.0], [0.0, 0.0, -1.0], 10.0).is_none(),
            "à côté"
        );
        assert!(
            b.rayon([0.5, 1.0, 0.0], [0.0, 0.0, -1.0], 10.0).is_none(),
            "dedans"
        );
        assert!(b.contient([0.5, 1.0, 0.0]) && !b.contient([0.5, 1.0, 0.1]));
        assert!(proche(b.point_proche([0.5, 1.0, 3.0]), [0.5, 1.0, 0.02]));
    }

    #[test]
    fn capsule_poussee_hors_de_la_porte() {
        let b = porte(MouvementPorte::Translation {
            direction: [1.0, 0.0, 0.0],
            course_m: 0.0,
        })
        .obb;
        // Personnage debout (axe de 0,3 à 1,5 m), rayon 0,3 m, centre à 0,25 m de la face +Z.
        let c = b
            .capsule([0.5, 0.3, 0.27], [0.5, 1.5, 0.27], 0.3)
            .expect("contact");
        assert!(proche(c.normale, [0.0, 0.0, 1.0]), "{c:?}");
        assert!((c.profondeur - 0.05).abs() < 1e-9, "{c:?}");
        assert!(b.capsule([0.5, 0.3, 0.4], [0.5, 1.5, 0.4], 0.3).is_none());
        // Segment oblique qui frôle le coin haut : le minimum est au milieu, pas aux bouts.
        let c = b.capsule([-1.0, 2.2, 0.0], [2.0, 2.2, 0.0], 0.25).expect("coin");
        assert!(
            proche(c.normale, [0.0, 1.0, 0.0]) && (c.profondeur - 0.05).abs() < 1e-9,
            "{c:?}"
        );
        // Axe dans la boîte : sortie par la face la plus proche (z, 0,02 m).
        let c = b
            .capsule([0.5, 0.5, 0.01], [0.5, 1.5, 0.01], 0.3)
            .expect("dedans");
        assert!(
            proche(c.normale, [0.0, 0.0, 1.0]) && (c.profondeur - 0.31).abs() < 1e-9,
            "{c:?}"
        );
    }
}
