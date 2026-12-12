//! Fondations des bâtiments (spec `mcf/docs/fondations-batiments.md`) : géométrie **dérivée** du terrain, jamais
//! stockée. Une seule source pour l'éditeur, le jeu et le serveur dédié : même calcul, au bit près (opérations
//! `f64` élémentaires seulement, aucune fonction trigonométrique).
//!
//! Étape F2 a (cette version) : sol du bâtiment et jupe (géométrie pure, testée). Ensuite : déblai dérivé côté amont
//! dans le terrain final (F2 b), rendu et collisions de la jupe (F2 c), escaliers (F3), rampes (F4), talus (F5).
//!
//! Menaces (carte non fiable) : entrées non finies refusées (`None`), échantillons de jupe plafonnés
//! ([`ECHANTILLONS_JUPE_MAX`]), hauteur de jupe plafonnée ([`HAUTEUR_JUPE_MAX_M`]).

use mcf_carte::Batiment;
use mcf_geo::{P2, distance, polygone};

/// Pas maximal d'échantillonnage de la jupe le long de l'empreinte (m) : celui du relief.
pub const PAS_JUPE_M: f64 = 1.0;
/// Débord de la jupe hors de l'empreinte (m) : il couvre le raccord avec les murs du modèle.
pub const DEBORD_JUPE_M: f64 = 0.05;
/// Profondeur du pied de la jupe sous le terrain (m) : aucun jour visible au raccord avec le sol.
pub const ENFOUISSEMENT_M: f64 = 0.3;
/// Hauteur maximale de la jupe sous la dalle (m). Au-delà : jupe coupée et avertissement dans l'éditeur.
pub const HAUTEUR_JUPE_MAX_M: f64 = 12.0;
/// Échantillons maximum de la jupe d'un bâtiment (au-delà, le pas grandit).
pub const ECHANTILLONS_JUPE_MAX: usize = 4096;
/// Hauteur sous laquelle un morceau de jupe est omis (m) : terrain au niveau de la dalle.
const HAUTEUR_NEGLIGEABLE_M: f64 = 1e-3;

/// Altitude du sol (dalle du rez-de-chaussée) du bâtiment `b` sur le terrain `terrain` (altitude en un point du
/// plan `(x, z)`), décalage vertical compris. Même règle que le rendu et les collisions actuels :
///
/// - bâtiment modélisé : terrain sous le centre de l'empreinte + décalage ;
/// - bloc : idem, relevé au besoin au-dessus du point le plus bas de l'empreinte (murs prolongés jusque-là).
///
/// Le terrain à passer est celui **d'avant** le déblai des fondations (sinon le bâtiment s'enfoncerait dans son
/// propre déblai).
pub fn sol_batiment(b: &Batiment, terrain: impl Fn(P2) -> f64) -> f64 {
    let centre = terrain(b.centre());
    if b.modele.is_some() {
        return centre + b.decalage_y_m;
    }
    let bas = b
        .empreinte
        .iter()
        .map(|p| terrain(*p))
        .fold(f64::INFINITY, f64::min)
        - ENFOUISSEMENT_M
        + b.decalage_y_m.min(0.0);
    centre.max(bas + ENFOUISSEMENT_M) + b.decalage_y_m
}

/// Jupe d'un bâtiment : murs verticaux en béton, de la dalle jusque sous le terrain, le long de l'empreinte.
/// Un maillage (sommets séparés par face pour des normales nettes), coordonnées en mètres.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Jupe {
    /// Positions `(x, y, z)`.
    pub positions: Vec<[f32; 3]>,
    /// Normales (horizontales, vers l'extérieur).
    pub normales: Vec<[f32; 3]>,
    /// Coordonnées de texture (m) : `u` le long de l'empreinte, `v` vers le bas.
    pub uv: Vec<[f32; 2]>,
    /// Triangles (sens direct vu de l'extérieur).
    pub indices: Vec<u32>,
    /// Jupe coupée à [`HAUTEUR_JUPE_MAX_M`] quelque part : « bâtiment trop haut sur ce relief ».
    pub coupee: bool,
}

impl Jupe {
    /// Nombre de triangles.
    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }
}

/// Normale extérieure unitaire de l'arête `a → b` d'un polygone d'aire signée de signe `signe`.
fn normale_ext(a: P2, b: P2, signe: f64) -> Option<P2> {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let l = (dx * dx + dz * dz).sqrt();
    (l > 1e-9).then(|| [signe * dz / l, -signe * dx / l])
}

/// Empreinte décalée vers l'extérieur de `d` (onglet borné à 4 `d` aux angles aigus). `None` : arête nulle.
fn decaler(poly: &[P2], d: f64) -> Option<Vec<P2>> {
    let n = poly.len();
    let signe = polygone::aire_signee(poly).signum();
    let normales: Vec<P2> = (0..n)
        .map(|k| normale_ext(poly[k], poly[(k + 1) % n], signe))
        .collect::<Option<_>>()?;
    Some(
        (0..n)
            .map(|k| {
                let (n1, n2) = (normales[(k + n - 1) % n], normales[k]);
                let c = 1.0 + n1[0] * n2[0] + n1[1] * n2[1];
                // Onglet : (n1 + n2) / (1 + n1·n2), borné (angle très aigu : normale de l'arête suivante).
                let o = if c > 0.125 {
                    [(n1[0] + n2[0]) / c, (n1[1] + n2[1]) / c]
                } else {
                    n2
                };
                [poly[k][0] + d * o[0], poly[k][1] + d * o[1]]
            })
            .collect(),
    )
}

/// Jupe de l'empreinte `empreinte` (au moins 3 sommets, simple) sous une dalle à l'altitude `y0`, sur le terrain
/// `terrain` (terrain final, déblai compris). Chaque échantillon (tous les [`PAS_JUPE_M`] au plus, débord de
/// [`DEBORD_JUPE_M`]) descend de `y0` jusqu'à `terrain − ENFOUISSEMENT_M`, au plus [`HAUTEUR_JUPE_MAX_M`] sous `y0`.
/// Là où le terrain dépasse la dalle, la jupe s'arrête (hauteur nulle, morceau omis).
///
/// `None` : moins de 3 sommets (ou plus de 2 047), arête nulle, aire nulle ou nombre non fini (bâtiment ignoré).
pub fn jupe(empreinte: &[P2], y0: f64, terrain: impl Fn(P2) -> f64) -> Option<Jupe> {
    if !(3..ECHANTILLONS_JUPE_MAX / 2).contains(&empreinte.len())
        || !y0.is_finite()
        || empreinte.iter().any(|p| !(p[0].is_finite() && p[1].is_finite()))
        || polygone::aire(empreinte) <= 1e-9
    {
        return None;
    }
    let contour = decaler(empreinte, DEBORD_JUPE_M)?;
    let n = contour.len();
    let perimetre: f64 = (0..n).map(|k| distance(contour[k], contour[(k + 1) % n])).sum();
    // Pas effectif : PAS_JUPE_M, agrandi si le plafond d'échantillons le demande (un échantillon de plus par arête).
    let pas = PAS_JUPE_M.max(perimetre / (ECHANTILLONS_JUPE_MAX - n) as f64);
    let signe = polygone::aire_signee(&contour).signum();
    let mut j = Jupe::default();
    let mut u = 0.0f64;
    for k in 0..n {
        let (a, b) = (contour[k], contour[(k + 1) % n]);
        let l = distance(a, b);
        let no = normale_ext(a, b, signe)?;
        let normale = [no[0] as f32, 0.0, no[1] as f32];
        let morceaux = ((l / pas).ceil() as usize).max(1);
        // Bas de chaque échantillon de l'arête.
        let mut bas = Vec::with_capacity(morceaux + 1);
        for i in 0..=morceaux {
            let t = i as f64 / morceaux as f64;
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let h = terrain(p);
            if !h.is_finite() {
                return None;
            }
            let voulu = h - ENFOUISSEMENT_M;
            if voulu < y0 - HAUTEUR_JUPE_MAX_M {
                j.coupee = true;
            }
            bas.push((p, voulu.clamp(y0 - HAUTEUR_JUPE_MAX_M, y0), u + l * t));
        }
        for w in bas.windows(2) {
            let ((p, yb0, u0), (q, yb1, u1)) = (w[0], w[1]);
            if y0 - yb0 < HAUTEUR_NEGLIGEABLE_M && y0 - yb1 < HAUTEUR_NEGLIGEABLE_M {
                continue;
            }
            let base = j.positions.len() as u32;
            // Bas p, bas q, haut q, haut p.
            for (s, y, us) in [(p, yb0, u0), (q, yb1, u1), (q, y0, u1), (p, y0, u0)] {
                j.positions.push([s[0] as f32, y as f32, s[1] as f32]);
                j.normales.push(normale);
                j.uv.push([us as f32, -(y as f32)]);
            }
            // Sens direct vu de l'extérieur : (bas p, bas q, haut q) a pour normale géométrique
            // (q − p) × (haut − bas), à comparer à la normale extérieure.
            let (dx, dz) = (q[0] - p[0], q[1] - p[1]);
            // (dx, 0, dz) × (0, 1, 0) = (−dz, 0, dx).
            let direct = -dz * no[0] + dx * no[1] > 0.0;
            if direct {
                j.indices
                    .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            } else {
                j.indices
                    .extend([base, base + 2, base + 1, base, base + 3, base + 2]);
            }
        }
        u += l;
    }
    Some(j)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcf_carte::{Famille, Origine};

    fn rectangle(l: f64, p: f64) -> Vec<P2> {
        vec![[0.0, 0.0], [l, 0.0], [l, p], [0.0, p]]
    }

    fn batiment(empreinte: Vec<P2>, modele: bool, decalage: f64) -> Batiment {
        Batiment {
            empreinte,
            niveaux: 2,
            hauteur_niveau_m: 3.0,
            famille: Famille::Residentiel,
            origine: Origine::Manuel,
            verrou: false,
            affectation: None,
            modele: modele.then(|| mcf_carte::ModelePose {
                enseigne: None,
                fiche: "maison".into(),
                cap_deg: 0.0,
                tangage_deg: 0.0,
                roulis_deg: 0.0,
            }),
            decalage_y_m: decalage,
            fondation: None,
        }
    }

    /// Pente de 15 % vers +X : terrain(x) = 100 − 0,15 x.
    fn pente(p: P2) -> f64 {
        100.0 - 0.15 * p[0]
    }

    fn normale_geo(j: &Jupe, t: usize) -> [f64; 3] {
        let s = |i: usize| j.positions[j.indices[3 * t + i] as usize].map(f64::from);
        let (a, b, c) = (s(0), s(1), s(2));
        let (u, v) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    }

    #[test]
    fn sol_comme_le_rendu_actuel() {
        let m = batiment(rectangle(20.0, 12.0), true, 0.5);
        // Centre (10, 6) : 100 − 1,5 = 98,5, plus 0,5.
        assert!((sol_batiment(&m, pente) - 99.0).abs() < 1e-12);
        let b = batiment(rectangle(20.0, 12.0), false, 0.0);
        assert!((sol_batiment(&b, pente) - 98.5).abs() < 1e-12);
        // Bloc enfoncé de 2 m : le sol suit le décalage.
        let e = batiment(rectangle(20.0, 12.0), false, -2.0);
        assert!((sol_batiment(&e, pente) - 96.5).abs() < 1e-12);
    }

    #[test]
    fn jupe_sur_une_pente_de_15_pourcent() {
        let r = rectangle(20.0, 12.0);
        let y0 = 98.5;
        let j = jupe(&r, y0, pente).expect("jupe");
        assert!(!j.coupee);
        // Jupe seulement là où le pied (terrain − 0,3) passe sous la dalle : x > 8 m. Arêtes z = 0 et z = 12 : 13
        // morceaux de 1 m chacune ; arête aval x = 20 : 12 ; arête amont x = 0 : aucun. 38 morceaux, 76 à 78
        // triangles (les morceaux de bord dépendent du débord de 5 cm).
        assert!((74..=80).contains(&j.triangles()), "{}", j.triangles());
        assert_eq!(j.positions.len(), j.normales.len());
        assert_eq!(j.positions.len(), j.uv.len());
        // Le haut est à y0, le bas jamais au-dessus de y0 ni sous y0 − 12 m.
        for p in &j.positions {
            assert!(f64::from(p[1]) <= y0 + 1e-4);
            assert!(f64::from(p[1]) >= y0 - HAUTEUR_JUPE_MAX_M - 1e-4);
        }
        // Côté aval (x = 20,05) : terrain 96,9925, pied à 96,6925 (sous le terrain de 0,3 m).
        let aval = j
            .positions
            .iter()
            .filter(|p| (f64::from(p[0]) - 20.05).abs() < 1e-3)
            .map(|p| f64::from(p[1]))
            .fold(f64::INFINITY, f64::min);
        assert!(
            (aval - (pente([20.05, 0.0]) - ENFOUISSEMENT_M)).abs() < 1e-3,
            "{aval}"
        );
        // Débord : aucun sommet dans l'empreinte, tous à 5 cm (onglet aux coins) au plus.
        for p in &j.positions {
            let (x, z) = (f64::from(p[0]), f64::from(p[2]));
            let dedans = x > 1e-3 && x < 20.0 - 1e-3 && z > 1e-3 && z < 12.0 - 1e-3;
            assert!(!dedans, "({x}, {z})");
            assert!((-0.051..=20.051).contains(&x) && (-0.051..=12.051).contains(&z));
        }
    }

    #[test]
    fn triangles_tournes_vers_l_exterieur() {
        for r in [
            rectangle(20.0, 12.0),
            rectangle(20.0, 12.0).into_iter().rev().collect(),
        ] {
            let j = jupe(&r, 110.0, pente).expect("jupe");
            assert!(j.triangles() > 0);
            for t in 0..j.triangles() {
                let g = normale_geo(&j, t);
                let n = j.normales[j.indices[3 * t] as usize].map(f64::from);
                assert!(g[0] * n[0] + g[1] * n[1] + g[2] * n[2] > 0.0, "triangle {t}");
                assert!(n[1] == 0.0);
            }
        }
    }

    #[test]
    fn jupe_coupee_a_12_m() {
        let j = jupe(&rectangle(20.0, 12.0), 120.0, pente).expect("jupe");
        assert!(j.coupee);
        let bas = j
            .positions
            .iter()
            .map(|p| f64::from(p[1]))
            .fold(f64::INFINITY, f64::min);
        assert!((bas - 108.0).abs() < 1e-4, "{bas}");
    }

    #[test]
    fn terrain_au_dessus_de_la_dalle_rien() {
        let j = jupe(&rectangle(20.0, 12.0), 50.0, pente).expect("jupe");
        assert_eq!(j.triangles(), 0);
        assert!(!j.coupee);
    }

    #[test]
    fn entrees_piegees_refusees() {
        let r = rectangle(20.0, 12.0);
        assert!(jupe(&r[..2], 98.0, pente).is_none());
        assert!(jupe(&r, f64::NAN, pente).is_none());
        assert!(jupe(&r, 98.0, |_| f64::INFINITY).is_none());
        assert!(jupe(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]], 98.0, pente).is_none());
        assert!(jupe(&[[0.0, 0.0], [f64::NAN, 0.0], [0.0, 1.0]], 98.0, pente).is_none());
        let doublon = vec![[0.0, 0.0], [0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        assert!(jupe(&doublon, 98.0, pente).is_none());
    }

    #[test]
    fn echantillons_plafonnes() {
        // Empreinte de 30 km de périmètre : le pas grandit, le plafond tient.
        let j = jupe(&rectangle(10_000.0, 5_000.0), 100.0, |_| 90.0).expect("jupe");
        assert!(
            j.positions.len() <= 4 * ECHANTILLONS_JUPE_MAX,
            "{}",
            j.positions.len()
        );
    }

    #[test]
    fn meme_resultat_a_chaque_appel() {
        let r = vec![[3.0, 1.0], [17.5, 2.0], [19.0, 11.0], [8.0, 14.0], [1.0, 9.0]];
        assert_eq!(jupe(&r, 99.0, pente), jupe(&r, 99.0, pente));
    }
}
