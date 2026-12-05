//! Distance entre deux convexes (GJK, sous-algorithme de Johnson par régions de Voronoï, Ericson ch. 5 et 9),
//! enfoncement par les faces du solide, balayage par avance prudente (« conservative advancement »).
//!
//! Formes de requête : un noyau convexe ([`Noyau`]) gonflé d'une marge (capsule = segment + rayon). La distance se
//! calcule entre noyaux, la marge est retranchée ensuite : précis et sans cas particulier pour les capsules.

use crate::geometrie::{Appui, Convexe, Decale, Noyau, V3};

/// Itérations au plus de GJK (converge en moins de 10 sur des boîtes).
const MAX_ITERATIONS: usize = 64;
/// Itérations au plus d'un balayage.
const MAX_AVANCES: usize = 48;
/// Écart laissé entre la forme balayée et le solide au contact (m) : la position rendue ne touche pas.
pub(crate) const PEAU_M: f64 = 0.002;

/// Plus courte distance entre deux noyaux.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Proximite {
    /// Les noyaux se coupent (distance nulle, points sans signification).
    pub chevauche: bool,
    /// Distance entre noyaux (m).
    pub distance: f64,
    /// Point le plus proche sur A.
    pub pa: V3,
    /// Point le plus proche sur B.
    pub pb: V3,
}

#[derive(Debug, Clone, Copy, Default)]
struct Sommet {
    w: V3,
    pa: V3,
    pb: V3,
    l: f64,
}

/// Point du simplexe le plus proche de l'origine ; le simplexe est réduit aux sommets utiles (poids `l` mis à
/// jour). `None` : l'origine est dans le tétraèdre (chevauchement).
fn plus_proche(s: &mut [Sommet; 4], n: &mut usize) -> Option<V3> {
    match *n {
        1 => {
            s[0].l = 1.0;
            Some(s[0].w)
        }
        2 => Some(segment(s, n, 0, 1)),
        3 => Some(triangle(s, n, [0, 1, 2])),
        _ => tetraedre(s, n),
    }
}

/// Garde les sommets `garde` (avec leurs poids) dans cet ordre.
fn garder(s: &mut [Sommet; 4], n: &mut usize, garde: &[(usize, f64)]) -> V3 {
    let copie = *s;
    let mut v = V3::ZERO;
    for (k, &(i, l)) in garde.iter().enumerate() {
        s[k] = copie[i];
        s[k].l = l;
        v = v + copie[i].w * l;
    }
    *n = garde.len();
    v
}

fn segment(s: &mut [Sommet; 4], n: &mut usize, ia: usize, ib: usize) -> V3 {
    let (a, b) = (s[ia].w, s[ib].w);
    let ab = b - a;
    let l2 = ab.len2();
    if l2 <= 1e-24 {
        return garder(s, n, &[(ib, 1.0)]);
    }
    let t = -a.dot(ab) / l2;
    if t <= 0.0 {
        garder(s, n, &[(ia, 1.0)])
    } else if t >= 1.0 {
        garder(s, n, &[(ib, 1.0)])
    } else {
        garder(s, n, &[(ia, 1.0 - t), (ib, t)])
    }
}

/// Poids barycentriques du point du triangle le plus proche de l'origine (Ericson, `ClosestPtPointTriangle`).
fn poids_triangle(a: V3, b: V3, c: V3) -> [f64; 3] {
    let (ab, ac) = (b - a, c - a);
    let ap = -a;
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = -b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return [1.0 - v, v, 0.0];
    }
    let cp = -c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return [0.0, 0.0, 1.0];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return [1.0 - w, 0.0, w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return [0.0, 1.0 - w, w];
    }
    let somme = va + vb + vc;
    if somme.abs() <= 1e-300 || !somme.is_finite() {
        // Triangle plat : le meilleur des trois côtés.
        let cotes = [(a, b, 0, 1), (b, c, 1, 2), (a, c, 0, 2)];
        let mut meilleur = ([1.0, 0.0, 0.0], f64::INFINITY);
        for (p, q, i, j) in cotes {
            let pq = q - p;
            let l2 = pq.len2();
            let t = if l2 > 1e-24 {
                (-p.dot(pq) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let d = (p + pq * t).len2();
            if d < meilleur.1 {
                let mut w = [0.0; 3];
                w[i] = 1.0 - t;
                w[j] = t;
                meilleur = (w, d);
            }
        }
        return meilleur.0;
    }
    let denom = 1.0 / somme;
    let (v, w) = (vb * denom, vc * denom);
    [1.0 - v - w, v, w]
}

fn triangle(s: &mut [Sommet; 4], n: &mut usize, idx: [usize; 3]) -> V3 {
    let w = poids_triangle(s[idx[0]].w, s[idx[1]].w, s[idx[2]].w);
    let mut garde = [(0usize, 0.0f64); 3];
    let mut k = 0;
    for j in 0..3 {
        if w[j] > 0.0 {
            garde[k] = (idx[j], w[j]);
            k += 1;
        }
    }
    if k == 0 {
        return garder(s, n, &[(idx[0], 1.0)]);
    }
    garder(s, n, &garde[..k])
}

fn tetraedre(s: &mut [Sommet; 4], n: &mut usize) -> Option<V3> {
    // Faces (trois sommets) et sommet opposé.
    const FACES: [([usize; 3], usize); 4] = [([0, 1, 2], 3), ([0, 2, 3], 1), ([0, 3, 1], 2), ([1, 3, 2], 0)];
    let mut meilleur: Option<([usize; 3], f64)> = None;
    for (f, opp) in FACES {
        let (a, b, c) = (s[f[0]].w, s[f[1]].w, s[f[2]].w);
        let normale = (b - a).cross(c - a);
        let cote_origine = normale.dot(-a);
        let cote_opp = normale.dot(s[opp].w - a);
        let plat = cote_opp.abs() <= 1e-18 * (1.0 + normale.len2());
        if !(plat || cote_origine * cote_opp < 0.0) {
            continue;
        }
        let w = poids_triangle(a, b, c);
        let p = a * w[0] + b * w[1] + c * w[2];
        let d = p.len2();
        if meilleur.is_none_or(|(_, m)| d < m) {
            meilleur = Some((f, d));
        }
    }
    let (f, _) = meilleur?;
    Some(triangle(s, n, f))
}

/// Distance entre le noyau `a` et le convexe `b` (GJK).
pub(crate) fn distance<A: Appui + ?Sized>(a: &A, b: &Convexe) -> Proximite {
    let appui = |d: V3| {
        let pa = a.appui(d);
        let pb = b.appui(-d);
        Sommet {
            w: pa - pb,
            pa,
            pb,
            l: 0.0,
        }
    };
    let mut s = [Sommet::default(); 4];
    s[0] = appui(V3::new(1.0, 0.0, 0.0));
    s[0].l = 1.0;
    let mut n = 1usize;
    let mut v = s[0].w;
    let chevauche = Proximite {
        chevauche: true,
        distance: 0.0,
        pa: V3::ZERO,
        pb: V3::ZERO,
    };
    for _ in 0..MAX_ITERATIONS {
        let v2 = v.len2();
        if v2 <= 1e-20 {
            return chevauche;
        }
        let w = appui(-v);
        // Plus de progrès possible : `v` est (à la tolérance près) le point de A − B le plus proche de l'origine.
        if v2 - v.dot(w.w) <= (1e-11 * v2).max(1e-18) {
            break;
        }
        if s[..n].iter().any(|q| (q.w - w.w).len2() <= 1e-24) {
            break;
        }
        let ancien = (s, n);
        s[n] = w;
        n += 1;
        let Some(nv) = plus_proche(&mut s, &mut n) else {
            return chevauche;
        };
        if nv.len2() >= v2 {
            // Pas de progrès (arrondi) : on garde le simplexe précédent.
            (s, n) = ancien;
            break;
        }
        v = nv;
    }
    let (mut pa, mut pb) = (V3::ZERO, V3::ZERO);
    for q in &s[..n] {
        pa = pa + q.pa * q.l;
        pb = pb + q.pb * q.l;
    }
    Proximite {
        chevauche: false,
        distance: v.len(),
        pa,
        pb,
    }
}

/// Contact d'une forme avec un solide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ContactBrut {
    /// Fraction du déplacement parcourue, dans `[0, 1]`.
    pub fraction: f64,
    /// Point de contact (sur le solide).
    pub point: V3,
    /// Normale du solide vers la forme (unitaire).
    pub normale: V3,
    /// Enfoncement au départ (m), 0 si la forme ne touchait pas.
    pub profondeur: f64,
}

/// Enfoncement de la forme dans le convexe par les faces du convexe : la face dont le plan sort la forme avec le
/// moins de translation. Pousser la forme de `normale × profondeur` la sépare toujours (le plan de la face devient
/// un plan séparateur), même si ce n'est pas toujours la translation minimale (axes de la forme non testés).
fn enfoncement_faces<N: Noyau + ?Sized>(forme: &N, b: &Convexe) -> ContactBrut {
    let mut meilleur = (f64::INFINITY, V3::Y);
    for f in &b.plans {
        let min_forme = forme.appui(-f.n).dot(f.n) - forme.marge();
        let p = f.d - min_forme;
        if p < meilleur.0 {
            meilleur = (p, f.n);
        }
    }
    let (p, n) = meilleur;
    ContactBrut {
        fraction: 0.0,
        point: forme.appui(-n) - n * forme.marge() + n * p.max(0.0),
        normale: n,
        profondeur: p.max(0.0),
    }
}

/// La forme touche-t-elle le convexe ?
pub(crate) fn chevauche<N: Noyau + ?Sized>(forme: &N, b: &Convexe) -> bool {
    let p = distance(forme, b);
    p.chevauche || p.distance <= forme.marge()
}

/// Enfoncement de la forme dans le convexe (`None` : ils ne se touchent pas).
pub(crate) fn enfoncement<N: Noyau + ?Sized>(forme: &N, b: &Convexe) -> Option<ContactBrut> {
    let p = distance(forme, b);
    if p.chevauche {
        return Some(enfoncement_faces(forme, b));
    }
    if p.distance > forme.marge() {
        return None;
    }
    // Noyaux séparés, marge entamée : normale exacte entre les points les plus proches.
    let normale = (p.pa - p.pb).unitaire().unwrap_or(V3::Y);
    Some(ContactBrut {
        fraction: 0.0,
        point: p.pb,
        normale,
        profondeur: forme.marge() - p.distance,
    })
}

/// Balayage de la forme le long de `deplacement` contre le convexe : premier contact. Avance prudente : à chaque
/// pas, la forme avance de (distance / vitesse de rapprochement le long de la normale), ce qui ne peut pas faire
/// traverser le plan séparateur ; la position rendue garde un écart d'environ [`PEAU_M`] avec le solide.
pub(crate) fn balayer<N: Noyau + ?Sized>(forme: &N, deplacement: V3, b: &Convexe) -> Option<ContactBrut> {
    if let Some(c) = enfoncement(forme, b) {
        return Some(c);
    }
    let longueur = deplacement.len();
    if longueur <= 1e-12 {
        return None;
    }
    let marge = forme.marge();
    let mut t = 0.0f64;
    for _ in 0..MAX_AVANCES {
        let decale = Decale {
            forme,
            decalage: deplacement * t,
        };
        let p = distance(&decale, b);
        if p.chevauche {
            // Ne doit pas arriver (on s'arrête avant) ; prudence : contact à la dernière position sûre.
            return Some(ContactBrut {
                fraction: t,
                point: b.appui(-deplacement),
                normale: (-deplacement).unitaire().unwrap_or(V3::Y),
                profondeur: 0.0,
            });
        }
        let ecart = p.distance - marge;
        let normale = (p.pa - p.pb).unitaire().unwrap_or(V3::Y);
        if ecart <= PEAU_M {
            return Some(ContactBrut {
                fraction: t,
                point: p.pb,
                normale,
                profondeur: 0.0,
            });
        }
        let rapprochement = -deplacement.dot(normale);
        if rapprochement <= 1e-12 * longueur {
            return None;
        }
        t += (ecart - 0.5 * PEAU_M) / rapprochement;
        if t > 1.0 {
            return None;
        }
    }
    // Pas convergé (cas rasant) : contact prudent à la dernière position atteinte, jamais au-delà.
    let decale = Decale {
        forme,
        decalage: deplacement * t,
    };
    let p = distance(&decale, b);
    Some(ContactBrut {
        fraction: t,
        point: p.pb,
        normale: (p.pa - p.pb).unitaire().unwrap_or(V3::Y),
        profondeur: 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometrie::{BoiteOrientee, SegmentGonfle};

    fn mur() -> Convexe {
        // Mur de x = 0 à 1, z de −5 à 5, y de 0 à 3.
        Convexe::prisme(&[[0.0, -5.0], [1.0, -5.0], [1.0, 5.0], [0.0, 5.0]], 0.0, 3.0).expect("mur")
    }

    fn capsule(x: f64, z: f64) -> SegmentGonfle {
        SegmentGonfle {
            a: V3::new(x, 0.5, z),
            b: V3::new(x, 1.5, z),
            rayon: 0.4,
        }
    }

    #[test]
    fn distance_exacte_face_et_coin() {
        let p = distance(&capsule(-2.0, 0.0), &mur());
        assert!(!p.chevauche);
        assert!((p.distance - 2.0).abs() < 1e-9, "{p:?}");
        // Coin (0, −5) vu de (−3, −9) : distance 5 dans le plan.
        let p = distance(&capsule(-3.0, -9.0), &mur());
        assert!((p.distance - 5.0).abs() < 1e-9, "{p:?}");
        assert!((p.pb - V3::new(0.0, p.pb.y, -5.0)).len() < 1e-9);
        assert!(distance(&capsule(0.5, 0.0), &mur()).chevauche);
    }

    #[test]
    fn balayage_contre_un_mur() {
        let c = balayer(&capsule(-3.0, 0.0), V3::new(5.0, 0.0, 0.0), &mur()).expect("contact");
        // Le bord de la capsule s'arrête à la peau du mur : centre à x = −0,4 − peau.
        let x = -3.0 + 5.0 * c.fraction;
        assert!(x < -0.4 && x > -0.4 - 2.0 * PEAU_M, "x = {x}");
        assert!((c.normale - V3::new(-1.0, 0.0, 0.0)).len() < 1e-9, "{c:?}");
        assert_eq!(c.profondeur, 0.0);
        // Trop court, ou qui s'éloigne : rien.
        assert!(balayer(&capsule(-3.0, 0.0), V3::new(2.0, 0.0, 0.0), &mur()).is_none());
        assert!(balayer(&capsule(-3.0, 0.0), V3::new(-5.0, 0.0, 0.0), &mur()).is_none());
        // Parallèle au mur, à côté : rien.
        assert!(balayer(&capsule(-1.0, 0.0), V3::new(0.0, 0.0, 20.0), &mur()).is_none());
    }

    #[test]
    fn balayage_a_tres_grande_vitesse_ne_traverse_pas() {
        let c = balayer(&capsule(-100.0, 0.3), V3::new(1000.0, 0.0, 0.0), &mur()).expect("contact");
        let x = -100.0 + 1000.0 * c.fraction;
        assert!(x < -0.4 && x > -0.41, "x = {x}");
    }

    #[test]
    fn enfoncement_sort_par_la_face_la_plus_proche() {
        let c = enfoncement(&capsule(0.2, 0.0), &mur()).expect("dedans");
        assert!((c.normale - V3::new(-1.0, 0.0, 0.0)).len() < 1e-12);
        assert!((c.profondeur - 0.6).abs() < 1e-9, "{c:?}");
        // Marge seulement entamée (noyau dehors) : normale exacte.
        let c = enfoncement(&capsule(-0.3, 0.0), &mur()).expect("touche");
        assert!((c.profondeur - 0.1).abs() < 1e-9 && (c.normale.x + 1.0).abs() < 1e-9, "{c:?}");
    }

    #[test]
    fn boite_tournee_contre_un_coin() {
        let (s, co) = (std::f64::consts::FRAC_PI_4.sin(), std::f64::consts::FRAC_PI_4.cos());
        let b = BoiteOrientee {
            centre: V3::new(-5.0, 1.0, -6.0),
            axes: [V3::new(co, 0.0, -s), V3::Y, V3::new(s, 0.0, co)],
            demi: [1.0, 0.5, 2.0],
        };
        let c = balayer(&b, V3::new(10.0, 0.0, 0.0), &mur()).expect("contact");
        assert!(c.fraction > 0.0 && c.fraction < 1.0);
        // À la position de contact, la boîte ne chevauche pas le mur.
        let d = Decale {
            forme: &b,
            decalage: V3::new(10.0 * c.fraction, 0.0, 0.0),
        };
        let p = distance(&d, &mur());
        assert!(!p.chevauche && p.distance > 0.0 && p.distance < 2.0 * PEAU_M, "{p:?}");
    }
}
