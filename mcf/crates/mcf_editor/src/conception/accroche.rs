//! Aimant géométrique (lot S2, `mcf/docs/aimant-editeur.md`) : un point posé ou glissé saute sur la géométrie proche
//! de la carte. Priorité **sommet > intersection > segment** ; sinon le point reste libre.
//!
//! Calcul en `f64`, Rust pur, ordre de parcours fixe (couches dans un ordre fixe, objets par identifiant croissant,
//! segments dans l'ordre du tracé) : le résultat est identique au bit près d'une machine à l'autre. Les égalités
//! de distance gardent le premier candidat trouvé.
//!
//! Index : un segment = un élément de la grille `mcf_carte::grille` (cases de [`COTE_CASE_M`]). Une couche est refaite
//! seulement quand la révision de sa partie de la carte change.

use bevy::prelude::*;
use mcf_carte::{
    Carte,
    grille::{Boite, Grille},
};
use mcf_geo::{P2, polygone};

use super::calques::Categorie;

/// Côté d'une case de l'index (m).
pub const COTE_CASE_M: f64 = 64.0;
/// Tolérance par défaut, en pixels à l'écran.
pub const TOLERANCE_PX: f32 = 10.0;

/// Genre d'accroche, par priorité décroissante.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Genre {
    /// Sommet d'un polygone ou d'une polyligne.
    Sommet,
    /// Croisement de deux segments.
    Intersection,
    /// Point le plus proche sur un segment.
    Segment,
}

/// Point accroché.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Accroche {
    /// Point sur la géométrie.
    pub point: P2,
    /// Ce qui a attiré le point.
    pub genre: Genre,
}

/// Point de `[a, b]` le plus proche de `p`.
fn projeter(p: P2, a: P2, b: P2) -> P2 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    if l2 <= 1e-18 {
        return a;
    }
    let t = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0);
    [a[0] + ab[0] * t, a[1] + ab[1] * t]
}

/// Accroche de `p` aux segments donnés, à `tolerance_m` près. Fonction pure.
pub fn accrocher(p: P2, segments: &[[P2; 2]], tolerance_m: f64) -> Option<Accroche> {
    if tolerance_m.is_nan() || tolerance_m <= 0.0 || !p[0].is_finite() || !p[1].is_finite() {
        return None;
    }
    let plus_proche = |points: &mut dyn Iterator<Item = P2>| -> Option<P2> {
        let mut meilleur: Option<(f64, P2)> = None;
        for q in points {
            let d = mcf_geo::distance(p, q);
            if d <= tolerance_m && meilleur.is_none_or(|(m, _)| d < m) {
                meilleur = Some((d, q));
            }
        }
        meilleur.map(|(_, q)| q)
    };
    // 1. Sommets (les deux bouts de chaque segment).
    if let Some(q) = plus_proche(&mut segments.iter().flat_map(|s| [s[0], s[1]])) {
        return Some(Accroche {
            point: q,
            genre: Genre::Sommet,
        });
    }
    // Segments à portée : les seuls qui comptent pour l'intersection et la projection.
    let proches: Vec<[P2; 2]> = segments
        .iter()
        .copied()
        .filter(|s| mcf_geo::distance_segment(p, s[0], s[1]) <= tolerance_m)
        .collect();
    // 2. Intersections entre segments à portée.
    let mut croisements = proches.iter().enumerate().flat_map(|(i, s)| {
        proches[i + 1..]
            .iter()
            .filter_map(move |t| polygone::intersection_segments(s[0], s[1], t[0], t[1]).map(|(q, _)| q))
    });
    if let Some(q) = plus_proche(&mut croisements) {
        return Some(Accroche {
            point: q,
            genre: Genre::Intersection,
        });
    }
    // 3. Point le plus proche sur un segment.
    plus_proche(&mut proches.iter().map(|s| projeter(p, s[0], s[1]))).map(|q| Accroche {
        point: q,
        genre: Genre::Segment,
    })
}

/// Axe permis d'un déplacement accroché.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axe {
    /// Libre au sol.
    Libre,
    /// X seul (flèche rouge du gizmo).
    X,
    /// Z seul (flèche bleue du gizmo).
    Z,
}

/// Rang de priorité (petit = prioritaire).
fn rang(g: Genre) -> u8 {
    match g {
        Genre::Sommet => 0,
        Genre::Intersection => 1,
        Genre::Segment => 2,
    }
}

/// Déplacement accroché d'un groupe de points (sommets d'empreintes, positions d'objets) déplacé de `brut` (S2 b) :
/// le point du groupe le mieux accroché (priorité du genre, puis distance) donne le déplacement. Sur un axe, seule la
/// composante de cet axe est gardée. `None` : rien à portée (les crans habituels s'appliquent). Fonction pure.
pub fn deplacement_accroche(
    points: &[P2],
    brut: P2,
    segments: &[[P2; 2]],
    tolerance_m: f64,
    axe: Axe,
) -> Option<P2> {
    let mut meilleur: Option<((u8, f64), P2)> = None;
    for v in points {
        let q = [v[0] + brut[0], v[1] + brut[1]];
        let Some(a) = accrocher(q, segments, tolerance_m) else {
            continue;
        };
        let cle = (rang(a.genre), mcf_geo::distance(q, a.point));
        if meilleur.is_none_or(|(m, _)| cle.0 < m.0 || (cle.0 == m.0 && cle.1 < m.1)) {
            meilleur = Some((cle, [a.point[0] - v[0], a.point[1] - v[1]]));
        }
    }
    meilleur.map(|(_, d)| match axe {
        Axe::Libre => d,
        Axe::X => [d[0], 0.0],
        Axe::Z => [0.0, d[1]],
    })
}

/// Segments d'une partie de la carte, indexés.
struct Couche {
    revision: Option<u64>,
    segments: Vec<[P2; 2]>,
    grille: Grille,
}

impl Default for Couche {
    fn default() -> Self {
        Self {
            revision: None,
            segments: Vec::new(),
            grille: Grille::new(COTE_CASE_M),
        }
    }
}

/// Ajoute les segments d'une polyligne (fermée : polygone).
fn ajouter_ligne(segments: &mut Vec<[P2; 2]>, points: &[P2], fermee: bool) {
    let n = points.len();
    if n < 2 {
        return;
    }
    segments.extend(points.windows(2).map(|w| [w[0], w[1]]));
    if fermee && n >= 3 {
        segments.push([points[n - 1], points[0]]);
    }
}

impl Couche {
    /// Refait la couche si sa révision a changé.
    fn suivre(&mut self, revision: u64, remplir: impl FnOnce(&mut Vec<[P2; 2]>)) {
        if self.revision == Some(revision) {
            return;
        }
        let mut segments = Vec::new();
        remplir(&mut segments);
        let mut grille = Grille::new(COTE_CASE_M);
        for s in &segments {
            grille.ajouter(mcf_carte::grille::boite(s));
        }
        *self = Self {
            revision: Some(revision),
            segments,
            grille,
        };
    }

    fn autour(&self, b: &Boite, sortie: &mut Vec<[P2; 2]>) {
        sortie.extend(
            self.grille
                .proches(b)
                .into_iter()
                .map(|i| self.segments[i as usize]),
        );
    }
}

/// Mesures groupées par journal (S2 c).
pub const MESURES_PAR_JOURNAL: u32 = 300;

/// Temps d'accroche cumulés depuis le dernier journal.
#[derive(Default)]
struct Mesure {
    nombre: u32,
    total_s: f64,
    max_s: f64,
    segments_max: usize,
}

/// Index des cibles de l'aimant, par partie de la carte.
#[derive(Resource, Default)]
pub struct IndexAccroche {
    bati: Couche,
    quartiers: Couche,
    paysage: Couche,
    electrique: Couche,
    mesure: Mesure,
}

impl IndexAccroche {
    /// Mesure S2 c : note le temps d'une accroche (index compris) ; une ligne `info!` toutes les
    /// [`MESURES_PAR_JOURNAL`] accroches (moyenne, max, segments examinés au plus). Coût nul hors de l'aimant.
    pub fn noter(&mut self, duree: std::time::Duration, segments: usize) {
        let m = &mut self.mesure;
        let s = duree.as_secs_f64();
        m.nombre += 1;
        m.total_s += s;
        m.max_s = m.max_s.max(s);
        m.segments_max = m.segments_max.max(segments);
        if m.nombre >= MESURES_PAR_JOURNAL {
            info!(
                target: "mcf_editor::mesure_aimant",
                "aimant : {} accroches, moyenne {:.3} ms, max {:.3} ms, segments examinés au plus {} \
                 (index : {} segments de bâti, {} de quartiers)",
                m.nombre,
                m.total_s * 1000.0 / f64::from(m.nombre),
                m.max_s * 1000.0,
                m.segments_max,
                self.bati.segments.len(),
                self.quartiers.segments.len(),
            );
            self.mesure = Mesure::default();
        }
    }

    /// Remet à jour les couches dont la carte a changé.
    pub fn suivre(&mut self, carte: &Carte) {
        let r = carte.revisions;
        self.bati.suivre(r.batiments, |s| {
            for b in carte.batiments.values() {
                ajouter_ligne(s, &b.empreinte, true);
            }
        });
        self.quartiers.suivre(r.quartiers, |s| {
            for z in carte.quartiers.zones.values() {
                ajouter_ligne(s, &z.polygone, true);
            }
        });
        self.paysage.suivre(r.paysage, |s| {
            for riviere in carte.paysage.rivieres.values() {
                ajouter_ligne(s, &riviere.points, false);
            }
            for grotte in carte.paysage.grottes.values() {
                ajouter_ligne(s, &grotte.points, false);
            }
        });
        self.electrique.suivre(r.reseau, |s| {
            for l in carte.reseau.lignes_electriques.values() {
                ajouter_ligne(s, &l.points, false);
            }
        });
    }

    /// Segments à moins de `tolerance_m` de `p` (boîte), dans les catégories `visible` (œil ouvert dans la vue du geste).
    /// Ordre fixe.
    pub fn segments_autour(
        &self,
        p: P2,
        tolerance_m: f64,
        visible: impl Fn(Categorie) -> bool,
    ) -> Vec<[P2; 2]> {
        let b = [
            [p[0] - tolerance_m, p[1] - tolerance_m],
            [p[0] + tolerance_m, p[1] + tolerance_m],
        ];
        let mut v = Vec::new();
        for (categorie, couche) in [
            (Categorie::Bati, &self.bati),
            (Categorie::Quartiers, &self.quartiers),
            (Categorie::Rivieres, &self.paysage),
            (Categorie::ReseauElectrique, &self.electrique),
        ] {
            if visible(categorie) {
                couche.autour(&b, &mut v);
            }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARRE: [[P2; 2]; 4] = [
        [[0.0, 0.0], [10.0, 0.0]],
        [[10.0, 0.0], [10.0, 10.0]],
        [[10.0, 10.0], [0.0, 10.0]],
        [[0.0, 10.0], [0.0, 0.0]],
    ];

    #[test]
    fn sommet_avant_segment() {
        let a = accrocher([9.5, 0.4], &CARRE, 1.0).expect("accroche");
        assert_eq!(a.genre, Genre::Sommet);
        assert_eq!(a.point, [10.0, 0.0]);
    }

    #[test]
    fn segment_si_aucun_sommet_a_portee() {
        let a = accrocher([5.0, 0.6], &CARRE, 1.0).expect("accroche");
        assert_eq!(a.genre, Genre::Segment);
        assert_eq!(a.point, [5.0, 0.0]);
    }

    #[test]
    fn intersection_avant_segment() {
        let croix = [[[-5.0, 0.0], [5.0, 0.0]], [[0.0, -5.0], [0.0, 5.0]]];
        let a = accrocher([0.3, 0.2], &croix, 1.0).expect("accroche");
        assert_eq!(a.genre, Genre::Intersection);
        assert!(mcf_geo::distance(a.point, [0.0, 0.0]) < 1e-12);
    }

    #[test]
    fn libre_hors_tolerance() {
        assert_eq!(accrocher([5.0, 5.0], &CARRE, 1.0), None);
        assert_eq!(accrocher([5.0, 0.5], &CARRE, 0.0), None);
        assert_eq!(accrocher([f64::NAN, 0.0], &CARRE, 1.0), None);
        assert_eq!(accrocher([5.0, 0.5], &[], 1.0), None);
    }

    #[test]
    fn egalite_garde_le_premier() {
        // Deux sommets à la même distance : le premier dans l'ordre gagne, toujours.
        let deux = [[[0.0, 0.0], [0.0, 20.0]], [[2.0, 0.0], [2.0, 20.0]]];
        for _ in 0..3 {
            let a = accrocher([1.0, 0.0], &deux, 1.5).expect("accroche");
            assert_eq!(a.point, [0.0, 0.0]);
        }
    }

    #[test]
    fn segment_degenere_sans_panique() {
        let a = accrocher([0.2, 0.0], &[[[0.0, 0.0], [0.0, 0.0]]], 1.0).expect("accroche");
        assert_eq!(a.point, [0.0, 0.0]);
    }

    #[test]
    fn polygone_ferme_par_son_dernier_bord() {
        let mut s = Vec::new();
        ajouter_ligne(&mut s, &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], true);
        assert_eq!(s.len(), 3);
        assert_eq!(s[2], [[10.0, 10.0], [0.0, 0.0]]);
        let mut o = Vec::new();
        ajouter_ligne(&mut o, &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], false);
        assert_eq!(o.len(), 2);
        ajouter_ligne(&mut o, &[[1.0, 1.0]], true);
        assert_eq!(o.len(), 2);
    }

    #[test]
    fn groupe_accroche_par_son_meilleur_sommet() {
        // Carré 2 × 2 déplacé de (7,6 ; 0,3) : son coin (2 ; 0) arrive en (9,6 ; 0,3), à 0,5 m du coin (10 ; 0).
        let bloc = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
        let d = deplacement_accroche(&bloc, [7.6, 0.3], &CARRE, 1.0, Axe::Libre).expect("accroche");
        assert!(mcf_geo::distance(d, [8.0, 0.0]) < 1e-12, "{d:?}");
        // Sur l'axe X : la composante Z est ignorée.
        let dx = deplacement_accroche(&bloc, [7.6, 0.3], &CARRE, 1.0, Axe::X).expect("accroche");
        assert_eq!(dx[1], 0.0);
        assert!((dx[0] - 8.0).abs() < 1e-12);
        let dz = deplacement_accroche(&bloc, [7.6, 0.3], &CARRE, 1.0, Axe::Z).expect("accroche");
        assert_eq!(dz[0], 0.0);
    }

    #[test]
    fn groupe_sommet_avant_segment_meme_plus_loin() {
        // Un point du groupe tombe à 0,1 m d'un bord, un autre à 0,8 m d'un sommet : le sommet gagne.
        let pts = [[5.0, 0.1], [9.2, 10.0 - 0.6]];
        let d = deplacement_accroche(&pts, [0.0, 0.0], &CARRE, 1.2, Axe::Libre).expect("accroche");
        assert!(mcf_geo::distance([9.2 + d[0], 9.4 + d[1]], [10.0, 10.0]) < 1e-12);
    }

    #[test]
    fn groupe_hors_tolerance() {
        assert_eq!(
            deplacement_accroche(&[[5.0, 5.0]], [0.0, 0.0], &CARRE, 1.0, Axe::Libre),
            None
        );
        assert_eq!(
            deplacement_accroche(&[], [0.0, 0.0], &CARRE, 1.0, Axe::Libre),
            None
        );
    }

    #[test]
    fn index_suit_la_carte_et_le_calque() {
        let mut couche = Couche::default();
        couche.suivre(1, |s| {
            ajouter_ligne(s, &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], true)
        });
        let mut v = Vec::new();
        couche.autour(&[[9.0, -1.0], [11.0, 1.0]], &mut v);
        assert_eq!(v.len(), 2);
        // Même révision : rien n'est refait.
        couche.suivre(1, |_| panic!("ne doit pas être refait"));
        // Loin de tout : aucun segment.
        let mut loin = Vec::new();
        couche.autour(&[[500.0, 500.0], [501.0, 501.0]], &mut loin);
        assert!(loin.is_empty());
    }
}
