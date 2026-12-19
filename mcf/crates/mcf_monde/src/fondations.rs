//! Fondations des bâtiments (spec `mcf/docs/fondations-batiments.md`) : géométrie **dérivée** du terrain, jamais
//! stockée. Une seule source pour l'éditeur, le jeu et le serveur dédié : même calcul, au bit près (opérations
//! `f64` élémentaires seulement, aucune fonction trigonométrique).
//!
//! Étapes F2 a à c : jupe (géométrie pure, testée), dessinée par `rendu::bati` et rangée dans `collisions` pour un
//! bâtiment modélisé ; le sol du bâtiment (`y0` de l'assise) et le déblai dérivé sont dans `mcf_carte::fondations`.
//! Étape F3 : escaliers en béton devant les portes dont le seuil est au-dessus du terrain ([`escaliers`]), dessinés
//! avec la jupe et rangés dans les collisions. Étape F4 : rampes devant les portes de garage ([`rampes`]). Étape
//! F4 b : la rampe descendante côté amont est creusée dans le terrain final par son couloir ([`couloirs_rampes`],
//! calculé sur le relief source, donné à `Carte::fixer_couloirs`) puis dessinée. Étape F5 : talus
//! ([`talus`]), tronc de pyramide à la place de la jupe si le genre de la fondation est talus ([`socle`] choisit) ;
//! seule exception à la règle « aucune trigonométrie » : `libm::tan` de la pente (mêmes bits partout). Étape F5 b :
//! le talus est entaillé sous les escaliers et les rampes ([`talus_entaille`], [`Passage`]) : aucune face inclinée
//! sous une marche ni sous une rampe ; une joue verticale ferme l'entaille là où la face est plus haute que le
//! passage.
//!
//! Menaces (carte non fiable) : entrées non finies refusées (`None`), échantillons de jupe plafonnés
//! ([`ECHANTILLONS_JUPE_MAX`]), hauteur de jupe plafonnée ([`HAUTEUR_JUPE_MAX_M`]), au plus [`MARCHES_MAX`] marches
//! et [`PORTES_ESCALIER_MAX`] portes (escaliers, puis autant de garages) traitées par bâtiment, rampes de
//! [`LONGUEUR_RAMPE_MAX_M`] au plus, au plus [`PASSAGES_MAX`] passages par talus (passage aux valeurs non finies ou
//! hors bornes ignoré) et au plus 64 morceaux par triangle entaillé.

use mcf_geo::{P2, distance, distance_segment, polygone};

use crate::portes::{MouvementPorte, PorteCollision};

/// Règle du sol et profondeur du pied des murs : une seule source, dans `mcf_carte` (le déblai du terrain final en
/// dépend).
pub use mcf_carte::fondations::{ENFOUISSEMENT_M, sol_batiment};

use mcf_carte::batiments::{Fondation, PENTE_TALUS_MAX_DEG, PENTE_TALUS_MIN_DEG};
pub use mcf_carte::fondations::CouloirRampe;

/// Pas maximal d'échantillonnage de la jupe le long de l'empreinte (m) : celui du relief.
pub const PAS_JUPE_M: f64 = 1.0;
/// Débord de la jupe hors de l'empreinte (m) : il couvre le raccord avec les murs du modèle.
pub const DEBORD_JUPE_M: f64 = 0.05;
/// Hauteur maximale de la jupe sous la dalle (m). Au-delà : jupe coupée et avertissement dans l'éditeur.
pub const HAUTEUR_JUPE_MAX_M: f64 = 12.0;
/// Échantillons maximum de la jupe d'un bâtiment (au-delà, le pas grandit).
pub const ECHANTILLONS_JUPE_MAX: usize = 4096;
/// Hauteur sous laquelle un morceau de jupe est omis (m) : terrain au niveau de la dalle.
const HAUTEUR_NEGLIGEABLE_M: f64 = 1e-3;
/// Profondeur du dessus du socle sous la dalle (m) : le sol du modèle posé à `y0` reste devant (aucun scintillement
/// entre deux faces au même niveau) ; la marche de 2 cm au bord ne se voit pas.
pub const DESSUS_SOUS_DALLE_M: f64 = 0.02;
/// Sommets au plus d'une empreinte dont le dessus est triangulé ([`socle`]) : la découpe d'oreilles coûte n³ au pire
/// cas, une carte piégée pourrait bloquer le client ou le serveur. Au-delà : aucun dessus, mais
/// [`Jupe::dessus_incomplet`] (signalé, jamais un trou silencieux). Carte d'Aroun (19/12) : 4 sommets au plus.
pub const SOMMETS_DESSUS_MAX: usize = 512;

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
    /// Dessus du socle incomplet ([`socle`]) : empreinte dégénérée que la triangulation n'a pas couverte en entier
    /// (signalé dans l'inspecteur et le contrôle de la carte, jamais un trou silencieux).
    pub dessus_incomplet: bool,
}

impl Jupe {
    /// Nombre de triangles.
    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    /// Ajoute le dessus du socle (E6 point 4) : face horizontale pleine à `y0 −` [`DESSUS_SOUS_DALLE_M`], sous
    /// l'empreinte `empreinte` décalée de [`DEBORD_JUPE_M`] (même contour que la jupe et que le haut du talus),
    /// normale vers le haut. Sans elle, une empreinte plus large que les murs du modèle (débord du toit) laissait
    /// voir le terrain entre le bord du béton et le mur. Triangulation mesurée (profil dev) : spirale de 1 024
    /// sommets 5 ms, de 2 046 sommets 22 ms. Plus de [`SOMMETS_DESSUS_MAX`] sommets, triangulation incomplète
    /// (empreinte dégénérée) ou contour non décalable : [`Jupe::dessus_incomplet`].
    fn dessus(&mut self, empreinte: &[P2], y0: f64) {
        if empreinte.len() > SOMMETS_DESSUS_MAX {
            self.dessus_incomplet = true;
            return;
        }
        let Some(contour) = decaler(empreinte, DEBORD_JUPE_M) else {
            self.dessus_incomplet = true;
            return;
        };
        let y = y0 - DESSUS_SOUS_DALLE_M;
        let base = self.positions.len() as u32;
        // Coordonnées de texture relatives au 1er sommet (arrondi au mètre) : petites valeurs, précises en `f32` même
        // à 16 km de l'origine. Les positions restent dans le repère de la jupe (voir la garde de `rendu::maillage`).
        let o = contour.first().map_or([0.0; 2], |c| [c[0].floor(), c[1].floor()]);
        for p in &contour {
            self.positions.push([p[0] as f32, y as f32, p[1] as f32]);
            self.normales.push([0.0, 1.0, 0.0]);
            self.uv.push([(p[0] - o[0]) as f32, (p[1] - o[1]) as f32]);
        }
        // `trianguler` rend des triangles d'aire positive dans (x, z) : à l'envers vus de +Y, donc retournés.
        let triangles = polygone::trianguler(&contour);
        // Couverture jugée par l'aire (un sommet plat sauté par la triangulation ne retire aucune surface).
        let couverte: f64 = triangles
            .iter()
            .map(|t| polygone::aire(&t.map(|k| contour[k])))
            .sum();
        let aire = polygone::aire(&contour);
        self.dessus_incomplet |= (couverte - aire).abs() > 1e-6 * aire.max(1.0);
        for [a, b, c] in triangles {
            self.indices
                .extend([base + a as u32, base + c as u32, base + b as u32]);
        }
    }
}

/// Normale extérieure unitaire de l'arête `a → b` d'un polygone d'aire signée de signe `signe`.
fn normale_ext(a: P2, b: P2, signe: f64) -> Option<P2> {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let l = (dx * dx + dz * dz).sqrt();
    (l > 1e-9).then(|| [signe * dz / l, -signe * dx / l])
}

/// Onglet d'un sommet entre les normales extérieures unitaires `n1` (arête d'avant) et `n2` (arête d'après) :
/// `(n1 + n2) / (1 + n1·n2)`, décalage du sommet pour 1 m de décalage des arêtes. Angle très aigu : `n2` (borne).
fn onglet(n1: P2, n2: P2) -> P2 {
    let c = 1.0 + n1[0] * n2[0] + n1[1] * n2[1];
    if c > 0.125 {
        [(n1[0] + n2[0]) / c, (n1[1] + n2[1]) / c]
    } else {
        n2
    }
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
                let o = onglet(normales[(k + n - 1) % n], normales[k]);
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

/// Pas de recherche du pied d'un talus le long de sa pente (m, à l'horizontale), avant la dichotomie.
const PAS_PIED_TALUS_M: f64 = 0.25;
/// Itérations de la dichotomie du pied d'un talus (pas final < 1 µm).
const ITERATIONS_PIED_TALUS: usize = 20;

/// Pied du talus parti du point `p` du contour vers la direction horizontale `o` : premier point où la pente
/// (`y0 − s × tan`, `s` = distance à l'horizontale le long de la normale de l'arête) passe sous
/// `terrain − ENFOUISSEMENT_M`. Rend `(s, y_pied, coupé)` ; coupé : la pente atteint [`HAUTEUR_JUPE_MAX_M`] sous `y0`
/// avant le terrain (pied laissé à cette hauteur). `None` : terrain non fini.
fn pied_talus(p: P2, o: P2, y0: f64, tan: f64, terrain: &impl Fn(P2) -> f64) -> Option<(f64, f64, bool)> {
    // Écart entre la pente et le pied voulu à la distance s : positif tant que la pente est au-dessus.
    let ecart = |s: f64| -> Option<f64> {
        let h = terrain([p[0] + o[0] * s, p[1] + o[1] * s]);
        h.is_finite().then_some((y0 - s * tan) - (h - ENFOUISSEMENT_M))
    };
    if ecart(0.0)? <= HAUTEUR_NEGLIGEABLE_M {
        // Terrain au niveau de la dalle ou au-dessus : pas de talus ici.
        return Some((0.0, y0, false));
    }
    let s_max = HAUTEUR_JUPE_MAX_M / tan;
    let pas = ((s_max / PAS_PIED_TALUS_M).ceil() as usize).max(1);
    let mut avant = 0.0;
    for i in 1..=pas {
        let s = (i as f64 * PAS_PIED_TALUS_M).min(s_max);
        if ecart(s)? <= 0.0 {
            let (mut a, mut b) = (avant, s);
            for _ in 0..ITERATIONS_PIED_TALUS {
                let m = 0.5 * (a + b);
                if ecart(m)? > 0.0 {
                    a = m;
                } else {
                    b = m;
                }
            }
            return Some((b, y0 - b * tan, false));
        }
        avant = s;
    }
    Some((s_max, y0 - HAUTEUR_JUPE_MAX_M, true))
}

/// Nombre maximal de passages (escaliers et rampes) qui entaillent un talus : au plus [`PORTES_ESCALIER_MAX`]
/// escaliers et autant de rampes.
pub const PASSAGES_MAX: usize = 2 * PORTES_ESCALIER_MAX;
/// Nombre maximal de morceaux d'un triangle du talus découpé par les passages (borne contre une carte piégée).
const MORCEAUX_ENTAILLE_MAX: usize = 64;
/// Nombre maximal de morceaux du dessus d'un passage (un escalier en a au plus [`MARCHES_MAX`], une rampe 10).
const DESSUS_PASSAGE_MAX: usize = 64;
/// Tolérance des tests « point dans un triangle » et des surfaces nulles (m, m²).
const EPS_ENTAILLE: f64 = 1e-9;
/// Double surface (m²) sous laquelle un triangle d'un morceau entaillé ou d'une joue est omis (sommets en `f32`) :
/// triangle de 1 m de long et de moins de 0,1 mm de haut, bien au-dessus de l'arrondi des `f32` (environ 8 µm à
/// 100 m de l'origine).
const AIRE_TRIANGLE_MIN: f64 = 1e-4;

/// Passage d'un escalier ou d'une rampe devant une porte, vu par le talus (F5 b) : rectangle au sol, de la façade
/// (`le_long = 0`) à son bout ([`Passage::longueur`]), de `−demi_largeur` à `+demi_largeur` le long de la façade,
/// et dessus du béton. Le talus est entaillé sous ce rectangle ([`socle`]) : aucune face inclinée sous une marche ni
/// sous une rampe.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Passage {
    /// Départ sur la façade (pied de la perpendiculaire du centre de la porte).
    pub depart: P2,
    /// Normale extérieure unitaire de la façade.
    pub n: P2,
    /// Direction unitaire de la façade.
    pub t: P2,
    /// Demi-largeur (m).
    pub demi_largeur: f64,
    /// Dessus en morceaux `[de, à, y_de, y_à]` : distances à la façade le long de `n` (m), contigus et croissants
    /// depuis 0 ; altitude linéaire dans chaque morceau.
    pub dessus: Vec<[f64; 4]>,
}

impl Passage {
    /// Longueur depuis la façade (m) : bout du dernier morceau du dessus.
    pub fn longueur(&self) -> f64 {
        self.dessus.last().map_or(0.0, |m| m[1])
    }

    fn le_long(&self, q: P2) -> f64 {
        (q[0] - self.depart[0]) * self.n[0] + (q[1] - self.depart[1]) * self.n[1]
    }

    fn travers(&self, q: P2) -> f64 {
        (q[0] - self.depart[0]) * self.t[0] + (q[1] - self.depart[1]) * self.t[1]
    }

    fn point(&self, le_long: f64, travers: f64) -> P2 {
        [
            self.depart[0] + self.n[0] * le_long + self.t[0] * travers,
            self.depart[1] + self.n[1] * le_long + self.t[1] * travers,
        ]
    }

    /// Donnée acceptée : valeurs finies, `n` et `t` unitaires et orthogonaux, largeur et longueur bornées, dessus
    /// contigu et croissant depuis la façade.
    fn valide(&self) -> bool {
        let unitaire = |v: P2| (v[0] * v[0] + v[1] * v[1] - 1.0).abs() < 1e-6;
        let finis = self
            .depart
            .iter()
            .chain(&self.n)
            .chain(&self.t)
            .all(|v| v.is_finite())
            && self.dessus.iter().flatten().all(|v| v.is_finite());
        finis
            && unitaire(self.n)
            && unitaire(self.t)
            && (self.n[0] * self.t[0] + self.n[1] * self.t[1]).abs() < 1e-6
            && self.demi_largeur > 0.0
            && self.demi_largeur <= LONGUEUR_RAMPE_MAX_M
            && (1..=DESSUS_PASSAGE_MAX).contains(&self.dessus.len())
            && self.dessus[0][0] == 0.0
            && self.dessus.windows(2).all(|w| w[0][1] == w[1][0])
            && self.dessus.iter().all(|m| m[1] > m[0])
            && self.longueur() <= 2.0 * LONGUEUR_RAMPE_MAX_M
    }

    /// Rectangle englobant au sol `[min, max]`.
    fn englobant(&self) -> [P2; 2] {
        let (l, d) = (self.longueur(), self.demi_largeur);
        englobant_plan(&[
            self.point(0.0, -d),
            self.point(0.0, d),
            self.point(l, -d),
            self.point(l, d),
        ])
    }
}

/// Rectangle englobant au sol `[min, max]` de points.
fn englobant_plan(pts: &[P2]) -> [P2; 2] {
    pts.iter()
        .fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |[lo, hi], p| {
            [
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            ]
        })
}

fn chevauchent(a: [P2; 2], b: [P2; 2]) -> bool {
    a[0][0] <= b[1][0] + EPS_ENTAILLE
        && b[0][0] <= a[1][0] + EPS_ENTAILLE
        && a[0][1] <= b[1][1] + EPS_ENTAILLE
        && b[0][1] <= a[1][1] + EPS_ENTAILLE
}

/// Partie du polygone convexe `poly` (au sol) où `f ≤ 0`, `f` affine (Sutherland-Hodgman). Un sommet à moins de
/// [`EPS_ENTAILLE`] du bord compte dedans : redécouper un morceau par le même bord le rend inchangé.
fn garder(poly: &[P2], f: impl Fn(P2) -> f64) -> Vec<P2> {
    let mut r = Vec::with_capacity(poly.len() + 1);
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        let (fp, fq) = (f(p), f(q));
        if fp <= EPS_ENTAILLE {
            r.push(p);
        }
        if (fp <= EPS_ENTAILLE) != (fq <= EPS_ENTAILLE) {
            let s = fp / (fp - fq);
            r.push([p[0] + (q[0] - p[0]) * s, p[1] + (q[1] - p[1]) * s]);
        }
    }
    r
}

/// Morceaux du polygone convexe `poly` (au sol) hors du rectangle du passage `p` : au plus 4 polygones convexes
/// (de part et d'autre, au-delà du bout, derrière la façade), surfaces nulles omises.
fn hors_passage(poly: &[P2], p: &Passage) -> Vec<Vec<P2>> {
    let (d, l) = (p.demi_largeur, p.longueur());
    let milieu = garder(&garder(poly, |q| -d - p.travers(q)), |q| p.travers(q) - d);
    [
        garder(poly, |q| p.travers(q) + d),
        garder(poly, |q| d - p.travers(q)),
        garder(&milieu, |q| l - p.le_long(q)),
        garder(&milieu, |q| p.le_long(q)),
    ]
    .into_iter()
    .filter(|m| m.len() >= 3 && polygone::aire(m) > EPS_ENTAILLE)
    .collect()
}

/// Coordonnées barycentriques `(λ1, λ2)` du point `q` au sol dans le triangle `tri` (vu de dessus). `None` :
/// triangle vertical ou nul.
fn barycentre(tri: &[[f64; 3]; 3], q: P2) -> Option<(f64, f64)> {
    let (a, b, c) = (tri[0], tri[1], tri[2]);
    let (ux, uz, vx, vz) = (b[0] - a[0], b[2] - a[2], c[0] - a[0], c[2] - a[2]);
    let det = ux * vz - uz * vx;
    if det.abs() < EPS_ENTAILLE {
        return None;
    }
    let (qx, qz) = (q[0] - a[0], q[1] - a[2]);
    Some(((qx * vz - qz * vx) / det, (ux * qz - uz * qx) / det))
}

/// Altitude du plan du triangle `tri` au point `q` (au sol). `None` : triangle vertical ou nul.
fn altitude_plan(tri: &[[f64; 3]; 3], q: P2) -> Option<f64> {
    let (l1, l2) = barycentre(tri, q)?;
    Some(tri[0][1] + l1 * (tri[1][1] - tri[0][1]) + l2 * (tri[2][1] - tri[0][1]))
}

/// Le point `q` (au sol) est dans le triangle `tri` vu de dessus (bords compris).
fn dans_triangle(tri: &[[f64; 3]; 3], q: P2) -> bool {
    barycentre(tri, q)
        .is_some_and(|(l1, l2)| l1 >= -EPS_ENTAILLE && l2 >= -EPS_ENTAILLE && l1 + l2 <= 1.0 + EPS_ENTAILLE)
}

impl Jupe {
    /// Polygone plan convexe `pts` (3D, dans l'ordre du pourtour) en éventail, chaque triangle tourné vers
    /// `normale`. Le sens et le test de surface quasi nulle ([`AIRE_TRIANGLE_MIN`]) se font sur les sommets arrondis
    /// en `f32` (ceux du maillage, relus par les collisions) : le rendu et les collisions gardent les mêmes
    /// triangles, et aucun triangle mince ne se retourne.
    fn polygone(&mut self, pts: &[[f64; 3]], normale: [f64; 3], uv: &[[f64; 2]]) {
        let n = pts.len();
        if n < 3 {
            return;
        }
        let arrondi: Vec<[f64; 3]> = pts.iter().map(|p| p.map(|v| f64::from(v as f32))).collect();
        let croix = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
            let (u, v) = (
                [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
                [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
            );
            [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ]
        };
        // (i, direct) de chaque triangle (0, i, i + 1) gardé.
        let fan: Vec<(usize, bool)> = (1..n - 1)
            .filter_map(|i| {
                let g = croix(arrondi[0], arrondi[i], arrondi[i + 1]);
                let direct = g[0] * normale[0] + g[1] * normale[1] + g[2] * normale[2] >= 0.0;
                ((g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt() > AIRE_TRIANGLE_MIN).then_some((i, direct))
            })
            .collect();
        if fan.is_empty() {
            return;
        }
        let base = self.positions.len() as u32;
        for (p, t) in arrondi.iter().zip(uv) {
            self.positions.push(p.map(|v| v as f32));
            self.normales.push(normale.map(|v| v as f32));
            self.uv.push(t.map(|v| v as f32));
        }
        for (i, direct) in fan {
            let (b, c) = (base + i as u32, base + i as u32 + 1);
            if direct {
                self.indices.extend([base, b, c]);
            } else {
                self.indices.extend([base, c, b]);
            }
        }
    }
}

/// Triangle `tri` du talus (coordonnées de texture `uv`, normale `normale`) découpé hors des rectangles des passages
/// `passages`, émis dans `j`. Au plus [`MORCEAUX_ENTAILLE_MAX`] morceaux : au-delà (passages piégés qui se
/// recoupent), le découpage s'arrête et les morceaux déjà faits sont émis.
fn triangle_entaille(
    j: &mut Jupe,
    tri: [[f64; 3]; 3],
    uv: [[f64; 2]; 3],
    normale: [f64; 3],
    passages: &[&Passage],
) {
    let plan = |p: [f64; 3]| [p[0], p[2]];
    let mut morceaux = vec![tri.map(plan).to_vec()];
    for p in passages {
        let e = p.englobant();
        let mut suivants = Vec::with_capacity(morceaux.len() + 3);
        for m in &morceaux {
            if chevauchent(englobant_plan(m), e) {
                suivants.extend(hors_passage(m, p));
            } else {
                suivants.push(m.clone());
            }
        }
        if suivants.len() > MORCEAUX_ENTAILLE_MAX {
            break;
        }
        morceaux = suivants;
    }
    for m in morceaux {
        let mut pts = Vec::with_capacity(m.len());
        let mut tex = Vec::with_capacity(m.len());
        for q in m {
            let Some((l1, l2)) = barycentre(&tri, q) else {
                return;
            };
            let l0 = 1.0 - l1 - l2;
            let y = l0 * tri[0][1] + l1 * tri[1][1] + l2 * tri[2][1];
            pts.push([q[0], y, q[1]]);
            tex.push([
                l0 * uv[0][0] + l1 * uv[1][0] + l2 * uv[2][0],
                l0 * uv[0][1] + l1 * uv[1][1] + l2 * uv[2][1],
            ]);
        }
        j.polygone(&pts, normale, &tex);
    }
}

/// Joue d'une entaille le long d'une ligne du rectangle d'un passage (côté ou bout) : face verticale du talus entre
/// le dessus du passage et la face inclinée, seulement là où la face inclinée est plus haute que le dessus (porte
/// sous la dalle, par exemple). Sinon le côté ou le bout du béton du passage ferme déjà l'entaille.
///
/// - `point(w)` : point de la ligne au paramètre `w` ; `ecart(q)` : distance signée d'un point à la ligne ;
///   `param(q)` : paramètre `w` du point de la ligne le plus proche de `q`.
/// - `dessus` : morceaux `[w0, w1, y0, y1]` du dessus du passage le long de la ligne.
/// - `tris` : triangles du talus (avant entaille) près du passage.
///
/// La face inclinée est exacte (coupure à chaque arête de triangle traversée par la ligne).
fn joue(
    j: &mut Jupe,
    tris: &[[[f64; 3]; 3]],
    dessus: &[[f64; 4]],
    point: impl Fn(f64) -> P2,
    ecart: impl Fn(P2) -> f64,
    param: impl Fn(P2) -> f64,
    normale: [f64; 3],
) {
    let (Some(debut), Some(fin)) = (dessus.first(), dessus.last()) else {
        return;
    };
    let (w_min, w_max) = (debut[0], fin[1]);
    // Coupures : bouts des morceaux du dessus, puis arêtes de triangles traversées par la ligne.
    let mut coupures: Vec<f64> = dessus.iter().flat_map(|m| [m[0], m[1]]).collect();
    for tri in tris {
        for i in 0..3 {
            let (a, b) = ([tri[i][0], tri[i][2]], [tri[(i + 1) % 3][0], tri[(i + 1) % 3][2]]);
            let (fa, fb) = (ecart(a), ecart(b));
            if (fa <= 0.0) != (fb <= 0.0) {
                let s = fa / (fa - fb);
                let w = param([a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s]);
                if w > w_min && w < w_max {
                    coupures.push(w);
                }
            }
        }
    }
    coupures.sort_by(f64::total_cmp);
    coupures.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    for w in coupures.windows(2) {
        let (w0, w1) = (w[0], w[1]);
        let milieu = 0.5 * (w0 + w1);
        // Morceau du dessus et triangle du talus au milieu de l'intervalle : linéaires sur tout l'intervalle.
        let Some(m) = dessus.iter().find(|m| (m[0]..=m[1]).contains(&milieu)) else {
            continue;
        };
        let q_milieu = point(milieu);
        let Some(tri) = tris.iter().filter(|t| dans_triangle(t, q_milieu)).max_by(|a, b| {
            let (ya, yb) = (altitude_plan(a, q_milieu), altitude_plan(b, q_milieu));
            ya.unwrap_or(f64::NEG_INFINITY)
                .total_cmp(&yb.unwrap_or(f64::NEG_INFINITY))
        }) else {
            continue;
        };
        let haut_dessus = |w: f64| m[2] + (m[3] - m[2]) * (w - m[0]) / (m[1] - m[0]);
        let (q0, q1) = (point(w0), point(w1));
        let (Some(h0), Some(h1)) = (altitude_plan(tri, q0), altitude_plan(tri, q1)) else {
            continue;
        };
        let (d0, d1) = (h0 - haut_dessus(w0), h1 - haut_dessus(w1));
        if d0 <= 0.0 && d1 <= 0.0 {
            continue;
        }
        let c3 = |q: P2, y: f64| [q[0], y, q[1]];
        let (pts, ws): (Vec<[f64; 3]>, Vec<f64>) = if d0 > 0.0 && d1 > 0.0 {
            (
                vec![
                    c3(q0, haut_dessus(w0)),
                    c3(q1, haut_dessus(w1)),
                    c3(q1, h1),
                    c3(q0, h0),
                ],
                vec![w0, w1, w1, w0],
            )
        } else {
            // La face inclinée passe sous le dessus dans l'intervalle : seulement la partie au-dessus.
            let wc = w0 + (w1 - w0) * d0 / (d0 - d1);
            let qc = point(wc);
            let yc = haut_dessus(wc);
            if d0 > 0.0 {
                (
                    vec![c3(q0, haut_dessus(w0)), c3(qc, yc), c3(q0, h0)],
                    vec![w0, wc, w0],
                )
            } else {
                (
                    vec![c3(qc, yc), c3(q1, haut_dessus(w1)), c3(q1, h1)],
                    vec![wc, w1, w1],
                )
            }
        };
        let uv: Vec<[f64; 2]> = pts.iter().zip(&ws).map(|(p, w)| [*w, -p[1]]).collect();
        j.polygone(&pts, normale, &uv);
    }
}

/// Joues des entailles de tous les passages `passages` dans le talus de triangles `tris` (avant entaille).
fn joues(j: &mut Jupe, tris: &[[[f64; 3]; 3]], passages: &[&Passage]) {
    for p in passages {
        let e = p.englobant();
        let pres: Vec<[[f64; 3]; 3]> = tris
            .iter()
            .filter(|t| chevauchent(englobant_plan(&t.map(|s| [s[0], s[2]])), e))
            .copied()
            .collect();
        if pres.is_empty() {
            continue;
        }
        let (d, l) = (p.demi_largeur, p.longueur());
        // Côtés : la joue regarde l'intérieur de l'entaille.
        for (cote, signe) in [(-d, 1.0), (d, -1.0)] {
            joue(
                j,
                &pres,
                &p.dessus,
                |w| p.point(w, cote),
                |q| p.travers(q) - cote,
                |q| p.le_long(q),
                [signe * p.t[0], 0.0, signe * p.t[1]],
            );
        }
        // Bout : la joue regarde la façade, dessus du passage constant (celui de son bout).
        let y_bout = p.dessus.last().map_or(0.0, |m| m[3]);
        joue(
            j,
            &pres,
            &[[-d, d, y_bout, y_bout]],
            |w| p.point(l, w),
            |q| p.le_long(q) - l,
            |q| p.travers(q),
            [-p.n[0], 0.0, -p.n[1]],
        );
    }
}

/// Talus d'une fondation (F5) : tronc de pyramide en béton sous l'empreinte `empreinte` (mêmes règles que [`jupe`] :
/// au moins 3 sommets, débord de [`DEBORD_JUPE_M`], échantillons tous les [`PAS_JUPE_M`] au plus). Ses bords
/// descendent de la dalle `y0` vers l'extérieur avec la pente `pente_deg` (de [`PENTE_TALUS_MIN_DEG`] à
/// [`PENTE_TALUS_MAX_DEG`] degrés), jusqu'à `terrain − ENFOUISSEMENT_M` : débord au sol =
/// hauteur / tan(pente). Aux sommets, le pied part selon l'onglet (arêtiers du tronc de pyramide, aucune fente).
/// Hauteur bornée à [`HAUTEUR_JUPE_MAX_M`] : au-delà, talus coupé (`coupee`). `tan` de `libm` : mêmes bits partout.
///
/// `None` : pente hors bornes ou non finie, ou mêmes refus que [`jupe`] (bâtiment ignoré).
pub fn talus(empreinte: &[P2], y0: f64, pente_deg: f64, terrain: impl Fn(P2) -> f64) -> Option<Jupe> {
    talus_entaille(empreinte, y0, pente_deg, terrain, &[])
}

/// [`talus`] entaillé sous les passages `passages` (escaliers et rampes des portes, F5 b) : aucune face inclinée
/// dans le rectangle d'un passage, donc aucune marche ni rampe sous la face inclinée. Les faces coupées s'arrêtent
/// au bord du rectangle, que le béton du passage (plein jusque sous le terrain) ferme ; là où la face inclinée est
/// plus haute que le dessus du passage, une joue verticale ferme l'entaille. Passage refusé (valeurs non finies,
/// bornes) : ignoré ; au plus [`PASSAGES_MAX`] passages. Sans passage qui touche un triangle : même maillage que
/// [`talus`].
pub fn talus_entaille(
    empreinte: &[P2],
    y0: f64,
    pente_deg: f64,
    terrain: impl Fn(P2) -> f64,
    passages: &[Passage],
) -> Option<Jupe> {
    if !(pente_deg.is_finite() && (PENTE_TALUS_MIN_DEG..=PENTE_TALUS_MAX_DEG).contains(&pente_deg))
        || !(3..ECHANTILLONS_JUPE_MAX / 2).contains(&empreinte.len())
        || !y0.is_finite()
        || empreinte.iter().any(|p| !(p[0].is_finite() && p[1].is_finite()))
        || polygone::aire(empreinte) <= 1e-9
    {
        return None;
    }
    let tan = libm::tan(pente_deg.to_radians());
    // Normale de la face inclinée : (n × sin, cos, ...) avec sin et cos tirés de tan (aucune autre trigonométrie).
    let r = (1.0 + tan * tan).sqrt();
    let (sin, cos) = (tan / r, 1.0 / r);
    let contour = decaler(empreinte, DEBORD_JUPE_M)?;
    let n = contour.len();
    let signe = polygone::aire_signee(&contour).signum();
    let normales: Vec<P2> = (0..n)
        .map(|k| normale_ext(contour[k], contour[(k + 1) % n], signe))
        .collect::<Option<_>>()?;
    let perimetre: f64 = (0..n).map(|k| distance(contour[k], contour[(k + 1) % n])).sum();
    let pas = PAS_JUPE_M.max(perimetre / (ECHANTILLONS_JUPE_MAX - n) as f64);
    let mut j = Jupe::default();
    let passages: Vec<&Passage> = passages
        .iter()
        .filter(|p| p.valide())
        .take(PASSAGES_MAX)
        .collect();
    // Triangles du talus (avant entaille) touchés par un passage : pour les joues.
    let mut pres: Vec<[[f64; 3]; 3]> = Vec::new();
    // Pied de chaque sommet du contour, selon l'onglet : calculé une fois, partagé par les deux arêtes voisines.
    let mut coins = Vec::with_capacity(n);
    for k in 0..n {
        let o = onglet(normales[(k + n - 1) % n], normales[k]);
        let (s, y, coupe) = pied_talus(contour[k], o, y0, tan, &terrain)?;
        j.coupee |= coupe;
        coins.push(([contour[k][0] + o[0] * s, contour[k][1] + o[1] * s], y));
    }
    let mut u = 0.0f64;
    for k in 0..n {
        let (a, b) = (contour[k], contour[(k + 1) % n]);
        let l = distance(a, b);
        let no = normales[k];
        let normale = [no[0] * sin, cos, no[1] * sin];
        let morceaux = ((l / pas).ceil() as usize).max(1);
        // (haut, pied, altitude du pied, u) de chaque échantillon de l'arête.
        let mut points = Vec::with_capacity(morceaux + 1);
        for i in 0..=morceaux {
            let t = i as f64 / morceaux as f64;
            let (haut, (pied, y)) = if i == 0 {
                (a, coins[k])
            } else if i == morceaux {
                (b, coins[(k + 1) % n])
            } else {
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                let (s, y, coupe) = pied_talus(p, no, y0, tan, &terrain)?;
                j.coupee |= coupe;
                (p, ([p[0] + no[0] * s, p[1] + no[1] * s], y))
            };
            points.push((haut, pied, y, u + l * t));
        }
        for w in points.windows(2) {
            let ((hp, pp, yp, up), (hq, pq, yq, uq)) = (w[0], w[1]);
            if y0 - yp < HAUTEUR_NEGLIGEABLE_M && y0 - yq < HAUTEUR_NEGLIGEABLE_M {
                continue;
            }
            // `v` = longueur le long de la pente (texture sans étirement).
            let quad = [
                [pp[0], yp, pp[1]],
                [pq[0], yq, pq[1]],
                [hq[0], y0, hq[1]],
                [hp[0], y0, hp[1]],
            ];
            let uv = [[up, (y0 - yp) / sin], [uq, (y0 - yq) / sin], [uq, 0.0], [up, 0.0]];
            let e = englobant_plan(&quad.map(|c| [c[0], c[2]]));
            if !passages.iter().any(|p| chevauchent(e, p.englobant())) {
                j.quad(quad, normale, uv);
                continue;
            }
            // Quadrilatère touché par un passage : ses deux triangles (même partage que `Jupe::quad`), entaillés.
            for [i0, i1, i2] in [[0, 1, 2], [0, 2, 3]] {
                let tri = [quad[i0], quad[i1], quad[i2]];
                pres.push(tri);
                triangle_entaille(&mut j, tri, [uv[i0], uv[i1], uv[i2]], normale, &passages);
            }
        }
        u += l;
    }
    joues(&mut j, &pres, &passages);
    Some(j)
}

/// Béton sous la dalle d'un bâtiment avec la fondation `fondation` : [`talus_entaille`] si son genre est talus
/// (entaillé sous les passages `passages` : escaliers et rampes du bâtiment, [`Escaliers::passages`] et
/// [`Rampes::passages`]), sinon [`jupe`] (aussi pour `None` : assise fournie sans fondation connue ; la jupe ignore
/// les passages, ses murs verticaux sont au bord de l'empreinte), fermé par un dessus plein sous la dalle (E6
/// point 4, [`DESSUS_SOUS_DALLE_M`]). Une seule entrée pour le rendu du jeu, les collisions et l'éditeur.
pub fn socle(
    empreinte: &[P2],
    y0: f64,
    fondation: Option<&Fondation>,
    terrain: impl Fn(P2) -> f64,
    passages: &[Passage],
) -> Option<Jupe> {
    let mut j = match fondation.and_then(Fondation::pente_talus_deg) {
        Some(pente) => talus_entaille(empreinte, y0, pente, terrain, passages),
        None => jupe(empreinte, y0, terrain),
    }?;
    j.dessus(empreinte, y0);
    Some(j)
}

/// Passages des escaliers puis des rampes d'un bâtiment, pour l'entaille du talus ([`socle`], F5 b).
pub fn passages(escaliers: Option<&Escaliers>, rampes: Option<&Rampes>) -> Vec<Passage> {
    escaliers
        .into_iter()
        .flat_map(|e| e.passages.iter())
        .chain(rampes.into_iter().flat_map(|r| r.passages.iter()))
        .cloned()
        .collect()
}

/// Hauteur maximale d'une marche (m).
pub const HAUTEUR_MARCHE_MAX_M: f64 = 0.17;
/// Giron d'une marche (m).
pub const GIRON_M: f64 = 0.28;
/// Profondeur du palier devant la porte (m).
pub const PALIER_M: f64 = 1.2;
/// Largeur de l'escalier en plus de la largeur de la porte (m).
pub const MARGE_LARGEUR_ESCALIER_M: f64 = 0.4;
/// Nombre maximal de marches d'un escalier. Au-delà : escalier coupé et avertissement.
pub const MARCHES_MAX: usize = 15;
/// Nombre maximal de portes traitées par bâtiment (dans l'ordre de [`PorteCollision::id`]).
pub const PORTES_ESCALIER_MAX: usize = 8;
/// Hauteur à franchir sous laquelle aucun escalier n'est posé (m).
pub const SEUIL_SANS_ESCALIER_M: f64 = 0.15;
/// Une porte est au rez-de-chaussée si le bas de sa boîte est à moins de cette hauteur au-dessus de la dalle (m).
pub const HAUTEUR_REZ_DE_CHAUSSEE_M: f64 = 1.5;
/// Une porte est en façade si le centre de sa boîte est à moins de cette distance d'une arête de l'empreinte (m).
/// L'empreinte d'un modèle suit ses bornes, débord de toit et auvent compris : la façade des maisons du catalogue
/// est en retrait de 1,1 à 1,75 m (porte d'entrée et garage de maison_a à 1,12 m, entrée de la supérette à 1,35 m,
/// entrée de maison_b sous son auvent à 1,75 m, entrées des cités à 1,72 m ; vues sans escalier ni rampe à l'écran
/// le 2026-12-13). Audit du catalogue (26 modèles) : entre 1 et 2 m, seules des portes d'entrée parallèles à
/// l'arête ; les portes intérieures proches sont perpendiculaires (garde [`DISTANCE_FACADE_SURE_M`]). Exclure les
/// débords de l'empreinte ne suffit pas : poteaux d'auvent et perrons descendent jusqu'au sol.
pub const DISTANCE_FACADE_MAX_M: f64 = 2.0;
/// Au-delà de cette distance (m), et jusqu'à [`DISTANCE_FACADE_MAX_M`], la porte doit aussi être parallèle à
/// l'arête (plus large le long de l'arête qu'en travers) : une porte intérieure perpendiculaire à la façade, près
/// d'elle, ne reçoit pas d'escalier.
pub const DISTANCE_FACADE_SURE_M: f64 = 1.0;
/// Itérations au plus pour accorder le nombre de marches au terrain sous le pied de l'escalier.
const ITERATIONS_MARCHES: usize = 8;

/// Escaliers d'un bâtiment ([`escaliers`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Escaliers {
    /// Maillage, même disposition que la jupe (quadrilatères de 4 sommets, normales nettes, `v` vers le bas sur les
    /// faces verticales). `maillage.coupee` : un escalier au moins est coupé à [`MARCHES_MAX`] marches.
    pub maillage: Jupe,
    /// Nombre de marches de chaque escalier posé (palier compris dans la première), dans l'ordre des portes
    /// traitées.
    pub marches: Vec<usize>,
    /// Passage de chaque escalier posé, même ordre : entaille du talus ([`socle`], F5 b).
    pub passages: Vec<Passage>,
}

/// Porte de garage : volet roulant, ou nom de nœud qui contient `garage`. Elle reçoit une rampe (F4), pas un
/// escalier.
pub fn porte_de_garage(p: &PorteCollision) -> bool {
    matches!(p.mouvement, MouvementPorte::Enroulement { .. })
        || p.noeud.to_ascii_lowercase().contains("garage")
}

impl Jupe {
    /// Quadrilatère `coins` (dans l'ordre du pourtour, `coins[0] → coins[1]` = sens de `u`), tourné vers
    /// `normale`.
    fn quad(&mut self, coins: [[f64; 3]; 4], normale: [f64; 3], uv: [[f64; 2]; 4]) {
        let base = self.positions.len() as u32;
        for (c, t) in coins.iter().zip(uv) {
            self.positions.push(c.map(|v| v as f32));
            self.normales.push(normale.map(|v| v as f32));
            self.uv.push(t.map(|v| v as f32));
        }
        // Sens du pourtour : normale de Newell du quadrilatère entier. Le premier triangle seul ne suffit pas : il
        // est plat quand un bout du quadrilatère a une hauteur nulle (talus au passage amont / aval), et le second
        // triangle se retournait (F5 b).
        let mut g = [0.0f64; 3];
        for i in 0..4 {
            let (p, q) = (coins[i], coins[(i + 1) % 4]);
            g[0] += (p[1] - q[1]) * (p[2] + q[2]);
            g[1] += (p[2] - q[2]) * (p[0] + q[0]);
            g[2] += (p[0] - q[0]) * (p[1] + q[1]);
        }
        if g[0] * normale[0] + g[1] * normale[1] + g[2] * normale[2] >= 0.0 {
            self.indices
                .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        } else {
            self.indices
                .extend([base, base + 2, base + 1, base, base + 3, base + 2]);
        }
    }
}

/// Escalier d'une porte en façade : point de départ sur l'arête, normale extérieure, direction de l'arête, largeur
/// de la porte, seuil.
struct PorteFacade {
    depart: P2,
    n: P2,
    t: P2,
    largeur: f64,
    seuil: f64,
    /// Distance (m, ≥ 0) du centre de la porte à l'arête, vers l'intérieur : façade en retrait sous un débord.
    retrait: f64,
}

/// Porte `p` du bâtiment d'empreinte `e` (aire signée de signe `signe`) et de dalle `y0`, si elle reçoit un
/// escalier (`garage` faux) ou une rampe (`garage` vrai) possible : garage ou non selon `garage`, valeurs finies,
/// au rez-de-chaussée, en façade.
///
/// `forcee` : porte extérieure par la fiche du modèle (`Fiche::portes_exterieures`) ; elle est en façade quelle
/// que soit sa distance à l'arête la plus proche, et son palier va jusqu'à elle.
fn porte_facade(
    p: &PorteCollision,
    e: &[P2],
    signe: f64,
    y0: f64,
    garage: bool,
    forcee: bool,
) -> Option<PorteFacade> {
    let o = &p.obb;
    let finie = o
        .centre
        .iter()
        .chain(o.demi.iter())
        .chain(o.axes.iter().flatten())
        .all(|v| v.is_finite());
    if porte_de_garage(p) != garage || !finie {
        return None;
    }
    // Bas de la boîte : centre moins la demi-étendue verticale.
    let seuil = o.centre[1] - (0..3).map(|i| o.axes[i][1].abs() * o.demi[i]).sum::<f64>();
    if seuil - y0 >= HAUTEUR_REZ_DE_CHAUSSEE_M {
        return None;
    }
    let c = [o.centre[0], o.centre[2]];
    let n_ar = e.len();
    let (k, dist) = (0..n_ar)
        .map(|k| (k, distance_segment(c, e[k], e[(k + 1) % n_ar])))
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    if dist > DISTANCE_FACADE_MAX_M && !forcee {
        return None;
    }
    let (a, b) = (e[k], e[(k + 1) % n_ar]);
    let n = normale_ext(a, b, signe)?;
    let l = distance(a, b);
    let t = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
    // Pied de la perpendiculaire du centre sur l'arête (droite) : départ de l'escalier.
    let s = (c[0] - a[0]) * t[0] + (c[1] - a[1]) * t[1];
    let depart = [a[0] + t[0] * s, a[1] + t[1] * s];
    // Étendue de la boîte selon une direction horizontale `d`.
    let etendue = |d: P2| {
        2.0 * (0..3)
            .map(|i| (o.axes[i][0] * d[0] + o.axes[i][2] * d[1]).abs() * o.demi[i])
            .sum::<f64>()
    };
    let largeur = etendue(t);
    if dist > DISTANCE_FACADE_SURE_M && etendue(n) >= largeur && !forcee {
        return None;
    }
    // Retrait borné par la distance à l'arête (porte forcée), sinon par la règle de façade.
    let retrait_max = if forcee { dist } else { DISTANCE_FACADE_MAX_M };
    let retrait = ((depart[0] - c[0]) * n[0] + (depart[1] - c[1]) * n[1]).clamp(0.0, retrait_max);
    Some(PorteFacade {
        depart,
        n,
        t,
        largeur,
        seuil,
        retrait,
    })
}

/// Escaliers en béton devant les portes `portes` (coordonnées du monde, celles du bâtiment) d'un bâtiment
/// d'empreinte `empreinte` et de dalle `y0`, sur le terrain final `terrain`.
///
/// - Portes traitées : pas de garage ([`porte_de_garage`]), au rez-de-chaussée ([`HAUTEUR_REZ_DE_CHAUSSEE_M`]), en
///   façade ([`DISTANCE_FACADE_MAX_M`], parallèle à l'arête au-delà de [`DISTANCE_FACADE_SURE_M`]) ; les [`PORTES_ESCALIER_MAX`] premières dans l'ordre de
///   [`PorteCollision::id`] (le résultat ne dépend pas de l'ordre de `portes`). Une porte aux valeurs non finies
///   est ignorée.
/// - Seuil `s` = bas de la boîte de la porte ; hauteur à franchir `d = s − terrain` au bout du palier. `d ≤`
///   [`SEUIL_SANS_ESCALIER_M`] : rien.
/// - Escalier droit perpendiculaire à l'arête la plus proche, vers l'extérieur : palier de [`PALIER_M`] au niveau
///   du seuil, puis des marches de [`GIRON_M`] et de [`HAUTEUR_MARCHE_MAX_M`] au plus ; la dernière contremarche
///   arrive au terrain. Largeur = porte + [`MARGE_LARGEUR_ESCALIER_M`]. Au plus [`MARCHES_MAX`] marches
///   (escalier coupé, `maillage.coupee`).
/// - Chaque marche est un bloc plein jusqu'à `terrain − ENFOUISSEMENT_M` (point le plus bas sous la marche).
///
/// `None` : empreinte refusée (comme [`jupe`]), dalle ou terrain non fini.
pub fn escaliers<'a>(
    empreinte: &[P2],
    y0: f64,
    portes: impl IntoIterator<Item = &'a PorteCollision>,
    terrain: impl Fn(P2) -> f64,
) -> Option<Escaliers> {
    escaliers_ext(empreinte, y0, portes, &[], terrain)
}

/// [`escaliers`], avec `exterieurs` : noms de nœuds ([`PorteCollision::noeud`]) des portes toujours en façade
/// (`Fiche::portes_exterieures` du modèle : porte en retrait de plus de [`DISTANCE_FACADE_MAX_M`]). Les autres
/// règles (garage, rez-de-chaussée, valeurs finies, nombre de portes) ne changent pas.
pub fn escaliers_ext<'a>(
    empreinte: &[P2],
    y0: f64,
    portes: impl IntoIterator<Item = &'a PorteCollision>,
    exterieurs: &[String],
    terrain: impl Fn(P2) -> f64,
) -> Option<Escaliers> {
    if !empreinte_valide(empreinte, y0) {
        return None;
    }
    let signe = polygone::aire_signee(empreinte).signum();
    let mut candidates: Vec<(&str, PorteFacade)> = portes
        .into_iter()
        .filter_map(|p| {
            let forcee = exterieur(p, exterieurs);
            Some((
                p.id.as_str(),
                porte_facade(p, empreinte, signe, y0, false, forcee)?,
            ))
        })
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(b.0));
    candidates.truncate(PORTES_ESCALIER_MAX);
    let mut r = Escaliers::default();
    for (_, p) in candidates {
        let point = |le_long: f64, travers: f64| -> P2 {
            [
                p.depart[0] + p.n[0] * le_long + p.t[0] * travers,
                p.depart[1] + p.n[1] * le_long + p.t[1] * travers,
            ]
        };
        let h_palier = terrain(point(PALIER_M, 0.0));
        if !h_palier.is_finite() {
            return None;
        }
        if p.seuil - h_palier <= SEUIL_SANS_ESCALIER_M {
            continue;
        }
        // Nombre de contremarches : accordé au terrain sous le pied (dernière contremarche).
        let contremarches = |hauteur: f64| ((hauteur / HAUTEUR_MARCHE_MAX_M).ceil() as usize).max(1);
        let mut n = contremarches(p.seuil - h_palier);
        let mut h_pied = h_palier;
        for _ in 0..ITERATIONS_MARCHES {
            if n > MARCHES_MAX {
                break;
            }
            h_pied = terrain(point(PALIER_M + (n - 1) as f64 * GIRON_M, 0.0));
            if !h_pied.is_finite() {
                return None;
            }
            let suivant = contremarches(p.seuil - h_pied);
            if suivant == n {
                break;
            }
            n = suivant;
        }
        let coupe = n > MARCHES_MAX;
        let (n, hauteur) = if coupe {
            r.maillage.coupee = true;
            (MARCHES_MAX, HAUTEUR_MARCHE_MAX_M)
        } else {
            (
                n,
                ((p.seuil - h_pied) / n as f64).clamp(0.0, HAUTEUR_MARCHE_MAX_M),
            )
        };
        let demi = 0.5 * (p.largeur + MARGE_LARGEUR_ESCALIER_M);
        // Coordonnées de texture du dessus : `u` le long de l'arête, `v` selon Y × t (sens de la tangente du
        // rendu).
        let (t, yt) = (p.t, [p.t[1], -p.t[0]]);
        let uv_sol = |q: P2| [q[0] * t[0] + q[1] * t[1], q[0] * yt[0] + q[1] * yt[1]];
        let le_long_n = |q: P2| q[0] * p.n[0] + q[1] * p.n[1];
        let le_long_t = |q: P2| q[0] * t[0] + q[1] * t[1];
        let mut dessus = Vec::with_capacity(n);
        for k in 0..n {
            // Bloc k : palier (k = 0) puis marche k, de `a` à `b` le long de la normale.
            let (a, b) = if k == 0 {
                (0.0, PALIER_M)
            } else {
                (PALIER_M + (k - 1) as f64 * GIRON_M, PALIER_M + k as f64 * GIRON_M)
            };
            let haut = p.seuil - k as f64 * hauteur;
            dessus.push([a, b, haut, haut]);
            // Palier prolongé jusqu'à la porte (façade en retrait sous un débord) : sol continu au seuil, la bande
            // entre la porte et l'arête ne reste pas à la dalle avec une marche de 0,15 à 0,35 m (vu à l'écran sur
            // maison_a, 2026-12-13). Le passage (entaille du talus) commence toujours à l'arête.
            let a = if k == 0 { -p.retrait } else { a };
            let mut sol = f64::INFINITY;
            for q in [
                point(a, -demi),
                point(a, demi),
                point(b, -demi),
                point(b, demi),
                point(a, 0.0),
                point(b, 0.0),
            ] {
                let h = terrain(q);
                if !h.is_finite() {
                    return None;
                }
                sol = sol.min(h);
            }
            let bas = (sol - ENFOUISSEMENT_M)
                .min(haut - 0.05)
                .max(haut - HAUTEUR_JUPE_MAX_M);
            let (ag, ad, bg, bd) = (point(a, -demi), point(a, demi), point(b, -demi), point(b, demi));
            let c3 = |q: P2, y: f64| [q[0], y, q[1]];
            // Dessus.
            r.maillage.quad(
                [c3(ag, haut), c3(ad, haut), c3(bd, haut), c3(bg, haut)],
                [0.0, 1.0, 0.0],
                [ag, ad, bd, bg].map(uv_sol),
            );
            // Devant (contremarche).
            r.maillage.quad(
                [c3(bg, bas), c3(bd, bas), c3(bd, haut), c3(bg, haut)],
                [p.n[0], 0.0, p.n[1]],
                [
                    [le_long_t(bg), -bas],
                    [le_long_t(bd), -bas],
                    [le_long_t(bd), -haut],
                    [le_long_t(bg), -haut],
                ],
            );
            // Côtés.
            for (q0, q1, signe_t) in [(ag, bg, -1.0), (ad, bd, 1.0)] {
                r.maillage.quad(
                    [c3(q0, bas), c3(q1, bas), c3(q1, haut), c3(q0, haut)],
                    [signe_t * t[0], 0.0, signe_t * t[1]],
                    [
                        [le_long_n(q0), -bas],
                        [le_long_n(q1), -bas],
                        [le_long_n(q1), -haut],
                        [le_long_n(q0), -haut],
                    ],
                );
            }
        }
        r.marches.push(n);
        r.passages.push(Passage {
            depart: p.depart,
            n: p.n,
            t: p.t,
            demi_largeur: demi,
            dessus,
        });
    }
    Some(r)
}

/// Pente normale d'une rampe de garage (12 %).
pub const PENTE_RAMPE: f64 = 0.12;
/// Pente d'une rampe de garage quand la place manque (15 %).
pub const PENTE_RAMPE_MAX: f64 = 0.15;
/// Place devant une porte de garage : longueur maximale d'une rampe (m). Une rampe à 12 % plus longue passe à
/// 15 % ; plus longue encore à 15 %, elle est coupée à cette longueur (avertissement dans l'éditeur).
pub const LONGUEUR_RAMPE_MAX_M: f64 = 10.0;
/// Largeur de la rampe en plus de la largeur de la porte (m).
pub const MARGE_LARGEUR_RAMPE_M: f64 = 0.5;
/// Écart entre le seuil et le terrain sous lequel aucune rampe n'est posée (m) : une voiture le franchit.
pub const SEUIL_SANS_RAMPE_M: f64 = 0.05;
/// Distance de la façade où le terrain décide du sens de la rampe (m).
const DISTANCE_SENS_RAMPE_M: f64 = 0.5;
/// Longueur maximale d'un tronçon de rampe (m) : le dessous de chaque tronçon suit le terrain.
pub const TRONCON_RAMPE_M: f64 = 1.0;
/// Pas de la recherche du pied de la rampe (m), puis itérations de dichotomie.
const PAS_RECHERCHE_RAMPE_M: f64 = 0.25;
const ITERATIONS_RAMPE: usize = 20;

/// Rampe d'une porte de garage ([`rampes`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rampe {
    /// Longueur horizontale, de la façade au pied (m).
    pub longueur_m: f64,
    /// Pente ([`PENTE_RAMPE`] ou [`PENTE_RAMPE_MAX`]).
    pub pente: f64,
    /// Rampe descendante côté amont (terrain source au-dessus du seuil). Elle demande un terrain creusé devant la
    /// porte : dessinée seulement si son couloir est creusé ([`Rampe::creusee`]).
    pub amont: bool,
    /// Rampe côté amont dont le couloir est creusé dans le terrain final ([`CouloirRampe`]) : dessinée et rangée
    /// dans les collisions. Faux pour une rampe montante.
    pub creusee: bool,
    /// Rampe coupée à [`LONGUEUR_RAMPE_MAX_M`] : son pied n'atteint pas le terrain.
    pub coupee: bool,
    /// Largeur (m) : porte + [`MARGE_LARGEUR_RAMPE_M`].
    pub largeur_m: f64,
}

/// Rampes d'un bâtiment ([`rampes`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rampes {
    /// Maillage des rampes montantes (côté aval) et des rampes amont creusées, même disposition que la jupe.
    /// `maillage.coupee` : une rampe dessinée au moins est coupée.
    pub maillage: Jupe,
    /// Chaque rampe calculée, dans l'ordre des portes traitées (rampes côté amont comprises).
    pub rampes: Vec<Rampe>,
    /// Passage de chaque rampe dessinée (montante ou amont creusée), même ordre : entaille du talus ([`socle`],
    /// F5 b).
    pub passages: Vec<Passage>,
}

impl Rampes {
    /// Nombre de rampes coupées (côté amont compris).
    pub fn coupees(&self) -> usize {
        self.rampes.iter().filter(|r| r.coupee).count()
    }

    /// Nombre de rampes côté amont (creusées ou non).
    pub fn amont(&self) -> usize {
        self.rampes.iter().filter(|r| r.amont).count()
    }

    /// Nombre de rampes côté amont non creusées (couloir absent) : ni dessinées ni rangées dans les collisions.
    pub fn non_creusees(&self) -> usize {
        self.rampes.iter().filter(|r| r.amont && !r.creusee).count()
    }
}

/// Empreinte acceptée par la géométrie des escaliers et des rampes (mêmes bornes que [`jupe`]) et dalle finie.
fn empreinte_valide(empreinte: &[P2], y0: f64) -> bool {
    (3..ECHANTILLONS_JUPE_MAX / 2).contains(&empreinte.len())
        && y0.is_finite()
        && empreinte.iter().all(|p| p[0].is_finite() && p[1].is_finite())
        && polygone::aire(empreinte) > 1e-9
}

/// Premier `l` de `]0 ; LONGUEUR_RAMPE_MAX_M]` où `ecart(l) ≤ 0`, par pas de [`PAS_RECHERCHE_RAMPE_M`] puis
/// dichotomie. `Some(None)` : aucun dans la place. `None` : terrain non fini.
fn pied_rampe(ecart: impl Fn(f64) -> Option<f64>) -> Option<Option<f64>> {
    let pas = (LONGUEUR_RAMPE_MAX_M / PAS_RECHERCHE_RAMPE_M).ceil() as usize;
    for k in 1..=pas {
        let l = (k as f64 * PAS_RECHERCHE_RAMPE_M).min(LONGUEUR_RAMPE_MAX_M);
        if ecart(l)? <= 0.0 {
            let (mut lo, mut hi) = ((k - 1) as f64 * PAS_RECHERCHE_RAMPE_M, l);
            for _ in 0..ITERATIONS_RAMPE {
                let m = 0.5 * (lo + hi);
                if ecart(m)? <= 0.0 {
                    hi = m;
                } else {
                    lo = m;
                }
            }
            return Some(Some(hi));
        }
    }
    Some(None)
}

/// Portes de garage retenues d'un bâtiment (mêmes règles que [`escaliers`]) : au rez-de-chaussée, en façade, les
/// [`PORTES_ESCALIER_MAX`] premières dans l'ordre de [`PorteCollision::id`].
fn garages<'a>(
    empreinte: &[P2],
    y0: f64,
    portes: impl IntoIterator<Item = &'a PorteCollision>,
    exterieurs: &[String],
) -> Vec<PorteFacade> {
    let signe = polygone::aire_signee(empreinte).signum();
    let mut candidates: Vec<(&str, PorteFacade)> = portes
        .into_iter()
        .filter_map(|p| {
            let forcee = exterieur(p, exterieurs);
            Some((
                p.id.as_str(),
                porte_facade(p, empreinte, signe, y0, true, forcee)?,
            ))
        })
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(b.0));
    candidates.truncate(PORTES_ESCALIER_MAX);
    candidates.into_iter().map(|(_, p)| p).collect()
}

/// La porte `p` est dans la liste `exterieurs` (noms de nœuds) : porte extérieure par la fiche du modèle.
fn exterieur(p: &PorteCollision, exterieurs: &[String]) -> bool {
    exterieurs.contains(&p.noeud)
}

/// Point à `le_long` m de la façade et `travers` m le long de l'arête, depuis le départ de la porte `p`.
fn point_porte(p: &PorteFacade, le_long: f64, travers: f64) -> P2 {
    [
        p.depart[0] + p.n[0] * le_long + p.t[0] * travers,
        p.depart[1] + p.n[1] * le_long + p.t[1] * travers,
    ]
}

/// Dalle plate au seuil de la porte `p`, de la porte jusqu'à l'arête (porte en retrait sous un débord, comme le
/// palier des escaliers) : dessus et côtés, largeur `2 demi`, pied sous le terrain. Rien si la porte est sur l'arête.
/// `None` : terrain non fini.
fn seuil_en_retrait(m: &mut Jupe, p: &PorteFacade, demi: f64, terrain: &impl Fn(P2) -> f64) -> Option<()> {
    if p.retrait <= 1e-6 {
        return Some(());
    }
    let (a, b, haut) = (-p.retrait, 0.0, p.seuil);
    let point = |le_long: f64, travers: f64| point_porte(p, le_long, travers);
    let (ag, ad, bg, bd) = (point(a, -demi), point(a, demi), point(b, -demi), point(b, demi));
    let mut sol = f64::INFINITY;
    for q in [ag, ad, bg, bd, point(a, 0.0), point(b, 0.0)] {
        let h = terrain(q);
        if !h.is_finite() {
            return None;
        }
        sol = sol.min(h);
    }
    let bas = (sol - ENFOUISSEMENT_M)
        .min(haut - 0.05)
        .max(haut - HAUTEUR_JUPE_MAX_M);
    let t = p.t;
    let yt = [t[1], -t[0]];
    let uv_sol = |q: P2| [q[0] * t[0] + q[1] * t[1], q[0] * yt[0] + q[1] * yt[1]];
    let le_long_n = |q: P2| q[0] * p.n[0] + q[1] * p.n[1];
    let c3 = |q: P2, y: f64| [q[0], y, q[1]];
    m.quad(
        [c3(ag, haut), c3(ad, haut), c3(bd, haut), c3(bg, haut)],
        [0.0, 1.0, 0.0],
        [ag, ad, bd, bg].map(uv_sol),
    );
    for (q0, q1, signe_t) in [(ag, bg, -1.0), (ad, bd, 1.0)] {
        m.quad(
            [c3(q0, bas), c3(q1, bas), c3(q1, haut), c3(q0, haut)],
            [signe_t * t[0], 0.0, signe_t * t[1]],
            [
                [le_long_n(q0), -bas],
                [le_long_n(q1), -bas],
                [le_long_n(q1), -haut],
                [le_long_n(q0), -haut],
            ],
        );
    }
    Some(())
}

/// Rampe de la porte de garage `p` sur le terrain `terrain` : `(longueur, pente, amont, coupée)`. `Some(None)` :
/// écart d'au plus [`SEUIL_SANS_RAMPE_M`], aucune rampe. `None` : terrain non fini.
fn rampe_porte(p: &PorteFacade, terrain: &impl Fn(P2) -> f64) -> Option<Option<(f64, f64, bool, bool)>> {
    let fini = |h: f64| h.is_finite().then_some(h);
    let ecart = fini(p.seuil - terrain(point_porte(p, DISTANCE_SENS_RAMPE_M, 0.0)))?;
    if ecart.abs() <= SEUIL_SANS_RAMPE_M {
        return Some(None);
    }
    // Sens : +1 montante (le dessus descend vers le terrain), −1 descendante (il monte vers le terrain).
    let sens = ecart.signum();
    for pente in [PENTE_RAMPE, PENTE_RAMPE_MAX] {
        let l = pied_rampe(|l| Some(sens * (p.seuil - fini(terrain(point_porte(p, l, 0.0)))?) - pente * l))?;
        if let Some(l) = l {
            return Some(Some((l.max(PAS_RECHERCHE_RAMPE_M), pente, sens < 0.0, false)));
        }
    }
    Some(Some((LONGUEUR_RAMPE_MAX_M, PENTE_RAMPE_MAX, sens < 0.0, true)))
}

/// Couloirs des rampes côté amont d'un bâtiment (F4 b) : mêmes portes et mêmes règles que [`rampes`], calculées
/// sur le **relief source** `source` (jamais le terrain final : la rampe dépendrait de son propre déblai). Le
/// résultat va à `Carte::fixer_couloirs`, qui les creuse dans le terrain final ; [`rampes`] les retrouve ensuite et
/// dessine ces rampes. Une seule fonction pour l'éditeur, le jeu et le serveur dédié : mêmes couloirs, au bit près.
///
/// `None` : empreinte refusée (comme [`jupe`]), dalle ou relief non fini.
pub fn couloirs_rampes<'a>(
    empreinte: &[P2],
    y0: f64,
    portes: impl IntoIterator<Item = &'a PorteCollision>,
    source: impl Fn(P2) -> f64,
) -> Option<Vec<CouloirRampe>> {
    couloirs_rampes_ext(empreinte, y0, portes, &[], source)
}

/// [`couloirs_rampes`], avec les portes extérieures `exterieurs` de la fiche (comme [`escaliers_ext`]).
pub fn couloirs_rampes_ext<'a>(
    empreinte: &[P2],
    y0: f64,
    portes: impl IntoIterator<Item = &'a PorteCollision>,
    exterieurs: &[String],
    source: impl Fn(P2) -> f64,
) -> Option<Vec<CouloirRampe>> {
    if !empreinte_valide(empreinte, y0) {
        return None;
    }
    let mut r = Vec::new();
    for p in garages(empreinte, y0, portes, exterieurs) {
        if let Some((longueur, pente, true, coupee)) = rampe_porte(&p, &source)? {
            r.push(CouloirRampe {
                depart: p.depart,
                n: p.n,
                demi_largeur: 0.5 * (p.largeur + MARGE_LARGEUR_RAMPE_M),
                longueur,
                seuil: p.seuil,
                pente,
                coupee,
            });
        }
    }
    Some(r)
}

/// Rampes en béton devant les portes de garage ([`porte_de_garage`]) `portes` (coordonnées du monde, celles du
/// bâtiment) d'un bâtiment d'empreinte `empreinte` et de dalle `y0`, sur le terrain final `terrain`. `couloirs` :
/// couloirs creusés de ce bâtiment (`Derive::couloirs`, F4 b).
///
/// - Portes traitées : garages au rez-de-chaussée et en façade (mêmes règles que [`escaliers`]) ; les
///   [`PORTES_ESCALIER_MAX`] premières dans l'ordre de [`PorteCollision::id`] (résultat indépendant de l'ordre de
///   `portes`). Une porte aux valeurs non finies est ignorée.
/// - Porte dont le couloir est dans `couloirs` (même départ, même normale, même seuil) : rampe côté amont creusée,
///   longueur et pente du couloir, dessinée ([`Rampe::creusee`]).
/// - Autre porte : sens selon le terrain à [`DISTANCE_SENS_RAMPE_M`] de la façade, comparé au seuil (bas de la boîte
///   de la porte). Écart d'au plus [`SEUIL_SANS_RAMPE_M`] : rien. Seuil plus haut : rampe montante (côté aval),
///   dessinée. Terrain plus haut : rampe côté amont sans couloir, calculée mais pas dessinée.
/// - Rampe droite perpendiculaire à l'arête la plus proche, vers l'extérieur, du seuil jusqu'au terrain : pente de
///   [`PENTE_RAMPE`], ou [`PENTE_RAMPE_MAX`] si la rampe dépasse [`LONGUEUR_RAMPE_MAX_M`] ; au-delà encore, rampe
///   coupée à cette longueur. Largeur = porte + [`MARGE_LARGEUR_RAMPE_M`].
/// - Maillage : tronçons de [`TRONCON_RAMPE_M`] au plus, pleins jusqu'à `terrain − ENFOUISSEMENT_M` (point le plus
///   bas sous le tronçon) : dessus incliné et deux côtés, puis la face du pied.
///
/// `None` : empreinte refusée (comme [`jupe`]), dalle ou terrain non fini.
pub fn rampes<'a>(
    empreinte: &[P2],
    y0: f64,
    portes: impl IntoIterator<Item = &'a PorteCollision>,
    terrain: impl Fn(P2) -> f64,
    couloirs: &[CouloirRampe],
) -> Option<Rampes> {
    rampes_ext(empreinte, y0, portes, &[], terrain, couloirs)
}

/// [`rampes`], avec les portes extérieures `exterieurs` de la fiche (comme [`escaliers_ext`]).
pub fn rampes_ext<'a>(
    empreinte: &[P2],
    y0: f64,
    portes: impl IntoIterator<Item = &'a PorteCollision>,
    exterieurs: &[String],
    terrain: impl Fn(P2) -> f64,
    couloirs: &[CouloirRampe],
) -> Option<Rampes> {
    if !empreinte_valide(empreinte, y0) {
        return None;
    }
    let mut r = Rampes::default();
    for p in garages(empreinte, y0, portes, exterieurs) {
        let couloir = couloirs
            .iter()
            .find(|c| c.depart == p.depart && c.n == p.n && c.seuil == p.seuil);
        let (longueur, pente, amont, coupee) = match couloir {
            Some(c) => (c.longueur, c.pente, true, c.coupee),
            None => match rampe_porte(&p, &terrain)? {
                Some(v) => v,
                None => continue,
            },
        };
        let creusee = couloir.is_some();
        let largeur = p.largeur + MARGE_LARGEUR_RAMPE_M;
        r.rampes.push(Rampe {
            longueur_m: longueur,
            pente,
            amont,
            creusee,
            coupee,
            largeur_m: largeur,
        });
        if amont && !creusee {
            continue;
        }
        r.maillage.coupee |= coupee;
        seuil_en_retrait(&mut r.maillage, &p, 0.5 * largeur, &terrain)?;
        let dessus = maillage_rampe(&mut r.maillage, &p, longueur, pente, amont, largeur, &terrain)?;
        r.passages.push(Passage {
            depart: p.depart,
            n: p.n,
            t: p.t,
            demi_largeur: 0.5 * largeur,
            dessus,
        });
    }
    Some(r)
}

/// Maillage d'une rampe de la porte `p` : montante (le dessus descend vers l'extérieur) ou côté amont (`amont`, il
/// monte). Rend le dessus par tronçon (`[de, à, y_de, y_à]`, pour [`Passage::dessus`]). `None` : terrain non fini.
fn maillage_rampe(
    m: &mut Jupe,
    p: &PorteFacade,
    longueur: f64,
    pente: f64,
    amont: bool,
    largeur: f64,
    terrain: &impl Fn(P2) -> f64,
) -> Option<Vec<[f64; 4]>> {
    let fini = |h: f64| h.is_finite().then_some(h);
    let point = |le_long: f64, travers: f64| point_porte(p, le_long, travers);
    // +1 : le dessus descend vers l'extérieur ; −1 : il monte.
    let sens = if amont { -1.0 } else { 1.0 };
    let demi = 0.5 * largeur;
    let (t, yt) = (p.t, [p.t[1], -p.t[0]]);
    let uv_sol = |q: P2| [q[0] * t[0] + q[1] * t[1], q[0] * yt[0] + q[1] * yt[1]];
    let le_long_n = |q: P2| q[0] * p.n[0] + q[1] * p.n[1];
    let le_long_t = |q: P2| q[0] * t[0] + q[1] * t[1];
    let dessus = |l: f64| p.seuil - sens * pente * l;
    // Normale du dessus : penchée vers l'extérieur s'il descend, vers la façade s'il monte.
    let k = 1.0 / (1.0 + pente * pente).sqrt();
    let normale_dessus = [sens * pente * p.n[0] * k, k, sens * pente * p.n[1] * k];
    let troncons = ((longueur / TRONCON_RAMPE_M).ceil() as usize).max(1);
    let c3 = |q: P2, y: f64| [q[0], y, q[1]];
    let mut r = Vec::with_capacity(troncons);
    for i in 0..troncons {
        let a = longueur * i as f64 / troncons as f64;
        let b = longueur * (i + 1) as f64 / troncons as f64;
        let (ya, yb) = (dessus(a), dessus(b));
        r.push([a, b, ya, yb]);
        let mut sol = f64::INFINITY;
        for q in [
            point(a, -demi),
            point(a, demi),
            point(b, -demi),
            point(b, demi),
            point(a, 0.0),
            point(b, 0.0),
        ] {
            sol = sol.min(fini(terrain(q))?);
        }
        let bas = (sol - ENFOUISSEMENT_M)
            .min(ya.min(yb) - 0.05)
            .max(ya.max(yb) - HAUTEUR_JUPE_MAX_M);
        let (ag, ad, bg, bd) = (point(a, -demi), point(a, demi), point(b, -demi), point(b, demi));
        m.quad(
            [c3(ag, ya), c3(ad, ya), c3(bd, yb), c3(bg, yb)],
            normale_dessus,
            [ag, ad, bd, bg].map(uv_sol),
        );
        for (q0, q1, signe_t) in [(ag, bg, -1.0), (ad, bd, 1.0)] {
            m.quad(
                [c3(q0, bas), c3(q1, bas), c3(q1, yb), c3(q0, ya)],
                [signe_t * t[0], 0.0, signe_t * t[1]],
                [
                    [le_long_n(q0), -bas],
                    [le_long_n(q1), -bas],
                    [le_long_n(q1), -yb],
                    [le_long_n(q0), -ya],
                ],
            );
        }
        if i + 1 == troncons {
            // Face du pied.
            m.quad(
                [c3(bg, bas), c3(bd, bas), c3(bd, yb), c3(bg, yb)],
                [p.n[0], 0.0, p.n[1]],
                [
                    [le_long_t(bg), -bas],
                    [le_long_t(bd), -bas],
                    [le_long_t(bd), -yb],
                    [le_long_t(bg), -yb],
                ],
            );
        }
    }
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcf_carte::{Batiment, Famille, Origine};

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

    // ---- F5 : talus ----

    /// Distance horizontale maximale d'un sommet du talus au contour (empreinte + débord), côté x = 20,05.
    fn debord_est(j: &Jupe) -> f64 {
        j.positions
            .iter()
            .map(|p| f64::from(p[0]) - (20.0 + DEBORD_JUPE_M))
            .fold(f64::NEG_INFINITY, f64::max)
    }

    #[test]
    fn talus_debord_egal_hauteur_sur_tan() {
        // Terrain plat à 90, dalle à 100 : hauteur 10,3 m (pied 0,3 m sous le terrain).
        let r = rectangle(20.0, 12.0);
        for (pente_deg, tan) in [(45.0, 1.0), (30.0, 3f64.sqrt() / 3.0), (60.0, 3f64.sqrt())] {
            let t = talus(&r, 100.0, pente_deg, |_| 90.0).expect("talus");
            assert!(!t.coupee);
            let attendu = (10.0 + ENFOUISSEMENT_M) / tan;
            // Pieds de l'arête est hors des coins (1 < z < 11) : x = 20,05 + débord, à 89,7.
            let milieu = t
                .positions
                .iter()
                .filter(|p| (1.0..11.0).contains(&f64::from(p[2])) && f64::from(p[1]) < 95.0)
                .map(|p| f64::from(p[0]))
                .fold(f64::NEG_INFINITY, f64::max);
            assert!(
                (milieu - (20.0 + DEBORD_JUPE_M + attendu)).abs() < 1e-3,
                "{pente_deg}° : {milieu}"
            );
            // Aux coins, le pied suit l'onglet : même débord sur les deux axes, jamais plus loin.
            assert!((debord_est(&t) - attendu).abs() < 1e-3, "{pente_deg}°");
            for p in &t.positions {
                let y = f64::from(p[1]);
                assert!((90.0 - ENFOUISSEMENT_M - 1e-3..=100.0 + 1e-4).contains(&y), "{y}");
            }
            assert_eq!(t.positions.len(), t.normales.len());
            assert_eq!(t.positions.len(), t.uv.len());
        }
    }

    #[test]
    fn talus_sur_une_pente_de_15_pourcent() {
        // Côté aval (est), le terrain descend sous le pied : débord plus long qu'à plat (h / (tan − 0,15)).
        let r = rectangle(20.0, 12.0);
        let y0 = 98.5;
        let t = talus(&r, y0, 45.0, pente).expect("talus");
        assert!(!t.coupee);
        let x0 = 20.0 + DEBORD_JUPE_M;
        let h0 = y0 - (pente([x0, 0.0]) - ENFOUISSEMENT_M);
        assert!(
            (debord_est(&t) - h0 / (1.0 - 0.15)).abs() < 1e-3,
            "{}",
            debord_est(&t)
        );
        // Chaque pied (sommet sous la dalle) est à 0,3 m sous le terrain, à 1 mm près.
        for p in &t.positions {
            let (x, y, z) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
            if y < y0 - 1e-3 {
                assert!(
                    (y - (pente([x, z]) - ENFOUISSEMENT_M)).abs() < 1e-3,
                    "({x}, {y}, {z})"
                );
            }
        }
        // Côté amont (ouest), terrain au-dessus de la dalle : aucun sommet sous la dalle.
        assert!(
            t.positions
                .iter()
                .all(|p| f64::from(p[0]) > -0.06 || f64::from(p[1]) >= y0 - 1e-3)
        );
        // Au passage amont / aval des arêtes nord et sud (hauteur nulle à un bout), aucun triangle retourné (F5 b :
        // sens de `Jupe::quad` par la normale de Newell).
        faces_tournees_vers_leur_normale(&t);
    }

    #[test]
    fn talus_triangles_tournes_vers_l_exterieur() {
        for r in [
            rectangle(20.0, 12.0),
            rectangle(20.0, 12.0).into_iter().rev().collect(),
            vec![[3.0, 1.0], [17.5, 2.0], [19.0, 11.0], [8.0, 14.0], [1.0, 9.0]],
        ] {
            let t = talus(&r, 110.0, 45.0, pente).expect("talus");
            assert!(t.triangles() > 0);
            for k in 0..t.triangles() {
                let g = normale_geo(&t, k);
                let n = t.normales[t.indices[3 * k] as usize].map(f64::from);
                assert!(g[0] * n[0] + g[1] * n[1] + g[2] * n[2] > 0.0, "triangle {k}");
                // Normale inclinée de 45° : composante verticale = horizontale, vers le haut.
                let horiz = (n[0] * n[0] + n[2] * n[2]).sqrt();
                assert!(n[1] > 0.0 && (n[1] - horiz).abs() < 1e-5, "{n:?}");
            }
        }
    }

    #[test]
    fn talus_coupe_a_12_m() {
        let t = talus(&rectangle(20.0, 12.0), 120.0, 45.0, pente).expect("talus");
        assert!(t.coupee);
        let bas = t
            .positions
            .iter()
            .map(|p| f64::from(p[1]))
            .fold(f64::INFINITY, f64::min);
        assert!((bas - 108.0).abs() < 1e-4, "{bas}");
        // Débord au plus 12 m / tan(45°).
        assert!(debord_est(&t) <= HAUTEUR_JUPE_MAX_M + 1e-4);
    }

    #[test]
    fn talus_rien_sous_le_terrain() {
        let t = talus(&rectangle(20.0, 12.0), 50.0, 45.0, pente).expect("talus");
        assert_eq!(t.triangles(), 0);
        assert!(!t.coupee);
    }

    #[test]
    fn talus_pente_bornee_et_entrees_piegees() {
        let r = rectangle(20.0, 12.0);
        for p in [29.9, 60.1, 0.0, -45.0, 90.0, f64::NAN, f64::INFINITY] {
            assert!(talus(&r, 98.0, p, pente).is_none(), "{p}");
        }
        assert!(talus(&r, 98.0, 30.0, pente).is_some());
        assert!(talus(&r, 98.0, 60.0, pente).is_some());
        assert!(talus(&r[..2], 98.0, 45.0, pente).is_none());
        assert!(talus(&r, f64::NAN, 45.0, pente).is_none());
        assert!(talus(&r, 98.0, 45.0, |_| f64::INFINITY).is_none());
        assert!(talus(&r, 98.0, 45.0, |_| f64::NAN).is_none());
        assert!(talus(&[[0.0, 0.0], [f64::NAN, 0.0], [0.0, 1.0]], 98.0, 45.0, pente).is_none());
        let doublon = vec![[0.0, 0.0], [0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        assert!(talus(&doublon, 98.0, 45.0, pente).is_none());
        // Terrain non fini seulement loin du contour (sur le chemin du pied) : refusé aussi.
        assert!(talus(&r, 98.0, 45.0, |p| if p[0] > 21.0 { f64::NAN } else { 90.0 }).is_none());
    }

    #[test]
    fn talus_echantillons_plafonnes_et_stable() {
        let t = talus(&rectangle(10_000.0, 5_000.0), 100.0, 45.0, |_| 99.0).expect("talus");
        assert!(
            t.positions.len() <= 4 * ECHANTILLONS_JUPE_MAX,
            "{}",
            t.positions.len()
        );
        let r = vec![[3.0, 1.0], [17.5, 2.0], [19.0, 11.0], [8.0, 14.0], [1.0, 9.0]];
        assert_eq!(talus(&r, 99.0, 40.0, pente), talus(&r, 99.0, 40.0, pente));
    }

    /// Forme `j` fermée par le dessus, comme [`socle`].
    fn avec_dessus(j: Option<Jupe>, r: &[P2], y0: f64) -> Option<Jupe> {
        j.map(|mut j| {
            j.dessus(r, y0);
            j
        })
    }

    #[test]
    fn socle_choisit_jupe_ou_talus() {
        let r = rectangle(20.0, 12.0);
        let jupe_f = Fondation::JUPE;
        let j = avec_dessus(jupe(&r, 98.5, pente), &r, 98.5);
        assert_eq!(socle(&r, 98.5, Some(&jupe_f), pente, &[]), j);
        assert_eq!(socle(&r, 98.5, None, pente, &[]), j);
        let talus_f = Fondation {
            genre: mcf_carte::GenreFondation::Talus,
            pente_deg: Some(35.0),
            ..Fondation::JUPE
        };
        assert_eq!(
            socle(&r, 98.5, Some(&talus_f), pente, &[]),
            avec_dessus(talus(&r, 98.5, 35.0, pente), &r, 98.5)
        );
        // Talus sans pente : 45° par défaut.
        let defaut = Fondation {
            pente_deg: None,
            ..talus_f
        };
        assert_eq!(
            socle(&r, 98.5, Some(&defaut), pente, &[]),
            avec_dessus(talus(&r, 98.5, 45.0, pente), &r, 98.5)
        );
    }

    // ---- F3 : escaliers ----

    use crate::portes::Obb;

    /// Porte de 1 m × 2,1 m dont le bas est à `seuil`, centre `(x, z)`, mince sur X (`sur_x`) ou sur Z.
    fn porte(id: &str, x: f64, z: f64, seuil: f64, sur_x: bool) -> PorteCollision {
        PorteCollision {
            id: id.into(),
            batiment: mcf_carte::Id(1),
            noeud: id.into(),
            indice_noeud: 0,
            obb: Obb {
                centre: [x, seuil + 1.05, z],
                axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                demi: if sur_x {
                    [0.05, 1.05, 0.5]
                } else {
                    [0.5, 1.05, 0.05]
                },
            },
            mouvement: MouvementPorte::Rotation {
                pivot: [x, seuil, z],
                axe: [0.0, 1.0, 0.0],
                angle_ouvert_rad: 1.5,
            },
        }
    }

    fn y_des_dessus(e: &Escaliers) -> Vec<f64> {
        let mut y: Vec<f64> = e
            .maillage
            .positions
            .iter()
            .zip(&e.maillage.normales)
            .filter(|(_, n)| n[1] == 1.0)
            .map(|(p, _)| f64::from(p[1]))
            .collect();
        y.sort_by(|a, b| b.total_cmp(a));
        y.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        y
    }

    #[test]
    fn escalier_cote_aval_sur_une_pente_de_15_pourcent() {
        let r = rectangle(20.0, 12.0);
        let y0 = 98.5;
        let p = porte("aval", 20.0, 6.0, y0, true);
        let e = escaliers(&r, y0, [&p], pente).expect("escaliers");
        // Au bout du palier (x = 21,2) d = 1,68 m ; sous le pied (x ≈ 24,6) d ≈ 2,18 m : 13 contremarches.
        assert_eq!(e.marches, vec![13]);
        assert!(!e.maillage.coupee);
        // Un bloc par marche, 4 faces de 2 triangles.
        assert_eq!(e.maillage.triangles(), 13 * 8);
        let y = y_des_dessus(&e);
        assert_eq!(y.len(), 13);
        assert!((y[0] - y0).abs() < 1e-4, "palier au seuil : {}", y[0]);
        for w in y.windows(2) {
            let h = w[0] - w[1];
            assert!(h > 0.0 && h <= HAUTEUR_MARCHE_MAX_M + 1e-4, "contremarche {h}");
        }
        // La dernière contremarche arrive au terrain sous le pied de l'escalier.
        let pied = pente([20.0 + PALIER_M + 12.0 * GIRON_M, 6.0]);
        assert!(
            (y[12] - (y[11] - y[12]) - pied).abs() < 1e-3,
            "{} / {pied}",
            y[12]
        );
        // Largeur : porte (1 m) + 0,4 m, centrée sur la porte ; escalier vers +X depuis la façade.
        for q in &e.maillage.positions {
            let (x, z) = (f64::from(q[0]), f64::from(q[2]));
            assert!((5.3 - 1e-4..=6.7 + 1e-4).contains(&z), "{z}");
            assert!(
                (20.0 - 1e-4..=20.0 + PALIER_M + 12.0 * GIRON_M + 1e-4).contains(&x),
                "{x}"
            );
            // Pied des blocs sous le terrain.
            assert!(f64::from(q[1]) >= y0 - HAUTEUR_JUPE_MAX_M - 1e-4);
        }
    }

    #[test]
    fn escalier_terrain_plat_nombre_de_marches() {
        let r = rectangle(20.0, 12.0);
        // Seuil 1 m au-dessus du terrain : 6 contremarches de 16,7 cm.
        let p = porte("p", 10.0, 12.0, 101.0, false);
        let e = escaliers(&r, 101.0, [&p], |_| 100.0).expect("escaliers");
        assert_eq!(e.marches, vec![6]);
        let y = y_des_dessus(&e);
        assert!((y[0] - 101.0).abs() < 1e-4);
        assert!((y[5] - (101.0 - 5.0 / 6.0)).abs() < 1e-4, "{}", y[5]);
        // Escalier vers +Z (façade z = 12).
        assert!(
            e.maillage
                .positions
                .iter()
                .all(|q| f64::from(q[2]) >= 12.0 - 1e-4)
        );
        // Bas des blocs : terrain − 0,3 m.
        let bas = e
            .maillage
            .positions
            .iter()
            .map(|q| f64::from(q[1]))
            .fold(f64::INFINITY, f64::min);
        assert!((bas - (100.0 - ENFOUISSEMENT_M)).abs() < 1e-4, "{bas}");
    }

    #[test]
    fn pas_d_escalier_sous_15_cm_ni_cote_amont() {
        let r = rectangle(20.0, 12.0);
        let p = porte("p", 10.0, 12.0, 100.14, false);
        let e = escaliers(&r, 100.14, [&p], |_| 100.0).expect("escaliers");
        assert!(e.marches.is_empty() && e.maillage.triangles() == 0);
        // Côté amont de la pente (x = 0) : terrain au-dessus du seuil.
        let amont = porte("amont", 0.0, 6.0, 98.5, true);
        let e = escaliers(&r, 98.5, [&amont], pente).expect("escaliers");
        assert!(e.marches.is_empty());
    }

    #[test]
    fn escalier_coupe_a_15_marches() {
        let r = rectangle(20.0, 12.0);
        let p = porte("p", 10.0, 0.0, 105.0, false);
        let e = escaliers(&r, 105.0, [&p], |_| 100.0).expect("escaliers");
        assert_eq!(e.marches, vec![MARCHES_MAX]);
        assert!(e.maillage.coupee);
        let y = y_des_dessus(&e);
        assert_eq!(y.len(), MARCHES_MAX);
        assert!((y[0] - y[MARCHES_MAX - 1] - 14.0 * HAUTEUR_MARCHE_MAX_M).abs() < 1e-4);
    }

    #[test]
    fn au_plus_8_portes_dans_l_ordre_des_identifiants() {
        let r = rectangle(40.0, 12.0);
        let portes: Vec<PorteCollision> = (0..12)
            .map(|k| porte(&format!("p{k:02}"), 2.0 + 3.0 * k as f64, 12.0, 101.0, false))
            .collect();
        let e = escaliers(&r, 101.0, &portes, |_| 100.0).expect("escaliers");
        assert_eq!(e.marches.len(), PORTES_ESCALIER_MAX);
        // Les 8 premières par identifiant (x ≤ 23 m), quel que soit l'ordre de la liste.
        assert!(
            e.maillage
                .positions
                .iter()
                .all(|q| f64::from(q[0]) <= 23.0 + 0.7 + 1e-4)
        );
        let inverse: Vec<&PorteCollision> = portes.iter().rev().collect();
        assert_eq!(escaliers(&r, 101.0, inverse, |_| 100.0), Some(e));
    }

    #[test]
    fn portes_ignorees_interieur_etage_garage() {
        let r = rectangle(20.0, 12.0);
        let interieure = porte("int", 10.0, 6.0, 101.0, false);
        let etage = porte("etage", 10.0, 12.0, 104.0, false);
        let mut garage = porte("garage", 5.0, 12.0, 101.0, false);
        garage.mouvement = MouvementPorte::Enroulement {
            origine: [5.0, 103.1, 12.0],
            axe: [0.0, 1.0, 0.0],
            echelle_ouverte: 0.1,
        };
        let mut nommee = porte("porte_Garage_2", 15.0, 12.0, 101.0, false);
        nommee.noeud = "porte_Garage_2".into();
        assert!(porte_de_garage(&garage) && porte_de_garage(&nommee));
        let e = escaliers(&r, 101.0, [&interieure, &etage, &garage, &nommee], |_| 100.0).expect("escaliers");
        assert!(e.marches.is_empty(), "{:?}", e.marches);
    }

    #[test]
    fn escaliers_entrees_non_finies() {
        let r = rectangle(20.0, 12.0);
        let p = porte("p", 10.0, 12.0, 101.0, false);
        assert!(escaliers(&r, f64::NAN, [&p], |_| 100.0).is_none());
        assert!(escaliers(&r[..2], 101.0, [&p], |_| 100.0).is_none());
        assert!(escaliers(&r, 101.0, [&p], |_| f64::INFINITY).is_none());
        // Porte aux valeurs non finies : ignorée, le reste du bâtiment est traité.
        let mut folle = porte("folle", 10.0, 0.0, 101.0, false);
        folle.obb.demi[0] = f64::NAN;
        let e = escaliers(&r, 101.0, [&folle, &p], |_| 100.0).expect("escaliers");
        assert_eq!(e.marches.len(), 1);
    }

    #[test]
    fn faces_des_escaliers_tournees_vers_leur_normale() {
        let r = rectangle(20.0, 12.0);
        let portes = [
            porte("a", 20.0, 6.0, 101.0, true),
            porte("b", 10.0, 0.0, 101.0, false),
            porte("c", 0.0, 6.0, 101.0, true),
        ];
        for e in [
            escaliers(&r, 101.0, &portes, |_| 100.0).expect("escaliers"),
            escaliers(
                &r.iter().rev().copied().collect::<Vec<_>>(),
                101.0,
                &portes,
                |_| 100.0,
            )
            .expect("escaliers"),
        ] {
            assert_eq!(e.marches.len(), 3);
            assert_eq!(e.maillage.positions.len(), e.maillage.uv.len());
            for t in 0..e.maillage.triangles() {
                let g = normale_geo(&e.maillage, t);
                let n = e.maillage.normales[e.maillage.indices[3 * t] as usize].map(f64::from);
                assert!(g[0] * n[0] + g[1] * n[1] + g[2] * n[2] > 0.0, "triangle {t}");
            }
        }
    }

    // ---- F4 : rampes ----

    /// Porte de garage (volet roulant) de 1 m de large, comme [`porte`].
    fn garage(id: &str, x: f64, z: f64, seuil: f64, sur_x: bool) -> PorteCollision {
        let mut g = porte(id, x, z, seuil, sur_x);
        g.mouvement = MouvementPorte::Enroulement {
            origine: [x, seuil + 2.1, z],
            axe: [0.0, 1.0, 0.0],
            echelle_ouverte: 0.1,
        };
        g
    }

    fn y_extremes(j: &Jupe) -> (f64, f64) {
        let y = j
            .positions
            .iter()
            .zip(&j.normales)
            .filter(|(_, n)| n[1] > 0.5)
            .map(|(p, _)| f64::from(p[1]));
        y.fold((f64::NEG_INFINITY, f64::INFINITY), |(h, b), v| {
            (h.max(v), b.min(v))
        })
    }

    /// Maison A du catalogue (valeurs lues dans `House_A.glb`, modèle à l'origine, cap 0) : empreinte = bornes du
    /// modèle, x −5,9…9,2 et z −4,5…5 ; porte d'entrée (`House_A_Door_01-col`) et rideau du garage
    /// (`House_A_Shutter_06-col`) à z = 3,88, soit 1,12 m de l'arête avant. Avec 1 m, ni escalier ni rampe : 1,5 m
    /// de vide sous la porte à l'écran (2026-12-13). Une porte intérieure perpendiculaire à 1,3 m de la façade et
    /// une porte parallèle à 1,6 m restent sans escalier.
    #[test]
    fn maison_b_entree_sous_l_auvent() {
        // House_B.glb : empreinte 8,7 × 11,9 m centrée en (0 ; 0,65), auvent jusqu'à z = 6,6 ; Door_01-col à 1,75 m
        // de l'arête avant.
        let r = vec![[-4.35, -5.3], [4.35, -5.3], [4.35, 6.6], [-4.35, 6.6]];
        let mut entree = porte("House_B_Door_01", -1.805, 4.85, 0.0, false);
        entree.obb.centre = [-1.805, 1.47, 4.85];
        entree.obb.demi = [0.495, 1.07, 0.03];
        let e = escaliers(&r, 0.0, [&entree], |_| -1.5).expect("escaliers");
        assert_eq!(e.marches.len(), 1, "escalier devant l'entrée");
        let pa = &e.passages[0];
        assert!(
            (pa.depart[1] - 6.6).abs() < 1e-9,
            "départ sur l'arête : {:?}",
            pa.depart
        );
        assert_eq!(pa.n, [0.0, 1.0]);
        let z_min = e
            .maillage
            .positions
            .iter()
            .map(|q| f64::from(q[2]))
            .fold(f64::INFINITY, f64::min);
        assert!((z_min - 4.85).abs() < 1e-4, "palier jusqu'à la porte : {z_min}");
    }

    #[test]
    fn maison_a_porte_et_garage_en_retrait_de_la_facade() {
        let r = vec![[-5.9, -4.5], [9.2, -4.5], [9.2, 5.0], [-5.9, 5.0]];
        let boite = |id: &str, centre: [f64; 3], demi: [f64; 3]| {
            let mut p = porte(id, centre[0], centre[2], 0.0, false);
            p.obb.centre = centre;
            p.obb.demi = demi;
            p
        };
        let entree = boite("House_A_Door_01", [0.195, 1.42, 3.88], [0.495, 1.07, 0.07]);
        let mut rideau = boite("House_A_Shutter_06", [7.25, 1.22, 3.88], [1.3, 1.07, 0.03]);
        rideau.mouvement = MouvementPorte::Enroulement {
            origine: [7.25, 2.3, 3.88],
            axe: [0.0, 0.0, 1.0],
            echelle_ouverte: 0.04,
        };
        let perpendiculaire = boite("int_perp", [3.0, 1.42, 3.7], [0.07, 1.07, 0.45]);
        let trop_loin = boite("int_loin", [-2.0, 1.42, 2.9], [0.45, 1.07, 0.07]);
        // Dalle à 0, terrain à −1,5 (bâtiment monté de 1,5 m).
        let e = escaliers(&r, 0.0, [&entree, &perpendiculaire, &trop_loin], |_| -1.5).expect("escaliers");
        assert_eq!(e.marches.len(), 1, "seule la porte d'entrée");
        assert_eq!(e.passages.len(), 1);
        let pa = &e.passages[0];
        assert!(
            (pa.depart[1] - 5.0).abs() < 1e-9,
            "départ sur l'arête avant : {:?}",
            pa.depart
        );
        assert!((pa.depart[0] - 0.195).abs() < 1e-9);
        assert_eq!(pa.n, [0.0, 1.0]);
        // Palier au seuil (bas de la porte, 0,35 au-dessus de la dalle), dernière marche une contremarche au plus
        // au-dessus du terrain.
        let (haut, bas) = y_extremes(&e.maillage);
        assert!((haut - 0.35).abs() < 1e-4, "{haut}");
        assert!(bas <= -1.5 + HAUTEUR_MARCHE_MAX_M + 1e-6, "{bas}");
        // Palier prolongé jusqu'à la porte (z = 3,88) au seuil : pas de bande à la dalle entre la porte et l'arête.
        let z_min = e
            .maillage
            .positions
            .iter()
            .map(|q| f64::from(q[2]))
            .fold(f64::INFINITY, f64::min);
        assert!((z_min - 3.88).abs() < 1e-4, "{z_min}");
        let palier_interieur = e
            .maillage
            .positions
            .iter()
            .zip(&e.maillage.normales)
            .any(|(q, n)| {
                n[1] == 1.0 && (f64::from(q[2]) - 3.88).abs() < 1e-4 && (f64::from(q[1]) - 0.35).abs() < 1e-4
            });
        assert!(palier_interieur, "dessus du palier au seuil contre la porte");
        let g = rampes(&r, 0.0, [&rideau, &entree], |_| -1.5, &[]).expect("rampes");
        assert_eq!(g.rampes.len(), 1, "rampe du garage seulement");
        assert!(!g.rampes[0].amont);
        assert_eq!(g.passages.len(), 1);
        assert!((g.passages[0].depart[1] - 5.0).abs() < 1e-9);
        // Dalle au seuil du rideau (0,15) de la porte (z = 3,88) à l'arête, puis la rampe.
        let dalle = g
            .maillage
            .positions
            .iter()
            .zip(&g.maillage.normales)
            .any(|(q, n)| {
                n[1] == 1.0 && (f64::from(q[2]) - 3.88).abs() < 1e-4 && (f64::from(q[1]) - 0.15).abs() < 1e-4
            });
        assert!(dalle, "dalle au seuil contre le rideau");
    }

    /// Station-service du catalogue (valeurs lues dans `GasStation.glb`, modèle à l'origine, cap 0) : empreinte =
    /// centre (0 ; −2), 36 × 30 m ; porte arrière `GasStation_Door_02` (boîte de son `-col`) à 2,125 m de l'arête
    /// arrière (z = −17), sous le débord du toit : au-delà de [`DISTANCE_FACADE_MAX_M`].
    #[test]
    fn station_porte_exterieure_par_la_fiche() {
        let r = vec![[-18.0, -17.0], [18.0, -17.0], [18.0, 13.0], [-18.0, 13.0]];
        let mut porte2 = porte("GasStation_Door_02", 5.501, -14.875, 0.19, false);
        porte2.id = "e5e5e5e500000001/GasStation_Door_02".into();
        porte2.obb.demi = [0.494, 1.07, 0.025];
        porte2.obb.centre[1] = 0.19 + 1.07;
        let ext = vec!["GasStation_Door_02".to_string()];
        // Dalle à 0, terrain à −1,5 (bâtiment monté de 1,5 m, comme sur la copie de la carte).
        let sans = escaliers(&r, 0.0, [&porte2], |_| -1.5).expect("escaliers");
        assert!(
            sans.marches.is_empty(),
            "règle de façade seule : porte à 2,125 m refusée"
        );
        let e = escaliers_ext(&r, 0.0, [&porte2], &ext, |_| -1.5).expect("escaliers");
        assert_eq!(e.marches.len(), 1, "porte extérieure par la fiche");
        let pa = &e.passages[0];
        assert!(
            (pa.depart[1] + 17.0).abs() < 1e-9,
            "départ sur l'arête arrière : {:?}",
            pa.depart
        );
        assert!((pa.depart[0] - 5.501).abs() < 1e-9);
        assert_eq!(pa.n, [0.0, -1.0]);
        let (haut, bas) = y_extremes(&e.maillage);
        assert!((haut - 0.19).abs() < 1e-4, "palier au seuil : {haut}");
        assert!(bas <= -1.5 + HAUTEUR_MARCHE_MAX_M + 1e-6, "{bas}");
        // Palier prolongé jusqu'à la porte (z = −14,875), au seuil : pas de bande à la dalle sous le débord.
        let palier_contre_porte = e
            .maillage
            .positions
            .iter()
            .zip(&e.maillage.normales)
            .any(|(q, n)| {
                n[1] == 1.0
                    && (f64::from(q[2]) + 14.875).abs() < 1e-4
                    && (f64::from(q[1]) - 0.19).abs() < 1e-4
            });
        assert!(palier_contre_porte, "dessus du palier au seuil contre la porte");
        let z_max = e
            .maillage
            .positions
            .iter()
            .map(|q| f64::from(q[2]))
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            (z_max + 14.875).abs() < 1e-4,
            "rien au-delà de la porte : {z_max}"
        );
        // Une liste qui ne nomme pas la porte ne change rien ; une porte d'un autre nom n'est pas forcée.
        let autre = vec!["GasStation_Door_01_L".to_string()];
        assert_eq!(
            escaliers_ext(&r, 0.0, [&porte2], &autre, |_| -1.5),
            Some(sans.clone())
        );
        assert_eq!(escaliers_ext(&r, 0.0, [&porte2], &[], |_| -1.5), Some(sans));
        // Les autres règles restent : une porte forcée à l'étage n'a pas d'escalier.
        let mut etage = porte2.clone();
        etage.obb.centre[1] += 3.0;
        assert!(
            escaliers_ext(&r, 0.0, [&etage], &ext, |_| -1.5)
                .expect("escaliers")
                .marches
                .is_empty()
        );
    }

    /// Porte de garage forcée (fiche) en retrait de 3 m : rampe montante et couloir côté amont, comme une porte en
    /// façade ; sans la liste, rien.
    #[test]
    fn garage_exterieur_par_la_fiche() {
        let r = rectangle(20.0, 12.0);
        let mut g = garage("Garage_Fond", 10.0, 9.0, 100.6, false);
        g.noeud = "Garage_Fond".into();
        let ext = vec!["Garage_Fond".to_string()];
        assert!(
            rampes(&r, 100.6, [&g], |_| 100.0, &[])
                .expect("rampes")
                .rampes
                .is_empty()
        );
        let e = rampes_ext(&r, 100.6, [&g], &ext, |_| 100.0, &[]).expect("rampes");
        assert_eq!(e.rampes.len(), 1);
        assert!(!e.rampes[0].amont);
        // Terrain plus haut que le seuil : couloir côté amont seulement avec la liste.
        assert_eq!(couloirs_rampes(&r, 100.6, [&g], |_| 101.2), Some(vec![]));
        let c = couloirs_rampes_ext(&r, 100.6, [&g], &ext, |_| 101.2).expect("couloirs");
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].n, [0.0, 1.0]);
    }

    #[test]
    fn rampe_montante_a_12_pourcent_terrain_plat() {
        let r = rectangle(20.0, 12.0);
        // Seuil 60 cm au-dessus du terrain : 5 m à 12 %.
        let g = garage("g", 10.0, 12.0, 100.6, false);
        let e = rampes(&r, 100.6, [&g], |_| 100.0, &[]).expect("rampes");
        assert_eq!(e.rampes.len(), 1);
        let rp = e.rampes[0];
        assert_eq!(rp.pente, PENTE_RAMPE);
        assert!(!rp.amont && !rp.coupee);
        assert!((rp.longueur_m - 5.0).abs() < 1e-3, "{}", rp.longueur_m);
        assert!((rp.largeur_m - 1.5).abs() < 1e-9, "porte + 0,5 m");
        // 5 tronçons de 1 m (dessus + 2 côtés) et la face du pied.
        assert_eq!(e.maillage.triangles(), 5 * 6 + 2);
        let (haut, bas) = y_extremes(&e.maillage);
        assert!((haut - 100.6).abs() < 1e-4, "dessus au seuil : {haut}");
        assert!((bas - 100.0).abs() < 1e-3, "pied au terrain : {bas}");
        for q in &e.maillage.positions {
            let (x, y, z) = (f64::from(q[0]), f64::from(q[1]), f64::from(q[2]));
            assert!((9.25 - 1e-4..=10.75 + 1e-4).contains(&x), "{x}");
            assert!((12.0 - 1e-4..=17.0 + 1e-3).contains(&z), "{z}");
            assert!(y >= 100.0 - ENFOUISSEMENT_M - 1e-4, "{y}");
        }
        // Pente du dessus : 12 % au plus.
        for (p, n) in e.maillage.positions.iter().zip(&e.maillage.normales) {
            if n[1] > 0.5 {
                let l = f64::from(p[2]) - 12.0;
                assert!((f64::from(p[1]) - (100.6 - PENTE_RAMPE * l)).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn rampe_a_15_pourcent_si_la_place_manque_puis_coupee() {
        let r = rectangle(20.0, 12.0);
        // 1,4 m : 11,7 m à 12 % (plus que la place), 9,3 m à 15 %.
        let g = garage("g", 10.0, 12.0, 101.4, false);
        let e = rampes(&r, 101.4, [&g], |_| 100.0, &[]).expect("rampes");
        let rp = e.rampes[0];
        assert_eq!(rp.pente, PENTE_RAMPE_MAX);
        assert!(!rp.coupee && !e.maillage.coupee);
        assert!((rp.longueur_m - 1.4 / 0.15).abs() < 1e-3, "{}", rp.longueur_m);
        // 2 m : même à 15 %, la rampe dépasse la place. Coupée à 10 m.
        let g = garage("g", 10.0, 12.0, 102.0, false);
        let e = rampes(&r, 102.0, [&g], |_| 100.0, &[]).expect("rampes");
        let rp = e.rampes[0];
        assert!(rp.coupee && e.maillage.coupee);
        assert_eq!((rp.longueur_m, rp.pente), (LONGUEUR_RAMPE_MAX_M, PENTE_RAMPE_MAX));
        assert_eq!(e.coupees(), 1);
        assert!(
            e.maillage
                .positions
                .iter()
                .all(|q| f64::from(q[2]) <= 12.0 + LONGUEUR_RAMPE_MAX_M + 1e-4)
        );
    }

    #[test]
    fn rampe_descendante_cote_amont_sans_couloir_pas_dessinee() {
        let r = rectangle(20.0, 12.0);
        // Terrain qui monte de 5 % vers −X ; garage en façade x = 0, seuil 50 cm sous le terrain de la façade.
        let monte = |p: P2| 100.0 - 0.05 * p[0];
        let g = garage("g", 0.0, 6.0, 99.5, true);
        let e = rampes(&r, 99.5, [&g], monte, &[]).expect("rampes");
        assert_eq!(e.rampes.len(), 1);
        let rp = e.rampes[0];
        assert!(rp.amont && !rp.coupee);
        assert_eq!(rp.pente, PENTE_RAMPE);
        // Seuil + 12 % × l = terrain : 0,5 = 0,07 l.
        assert!((rp.longueur_m - 0.5 / 0.07).abs() < 1e-3, "{}", rp.longueur_m);
        assert_eq!((e.amont(), e.non_creusees()), (1, 1));
        assert!(!rp.creusee);
        assert_eq!(
            e.maillage.triangles(),
            0,
            "terrain pas encore creusé : rien de dessiné"
        );
    }

    // ---- F4 b : rampes côté amont creusées ----

    /// Terrain qui monte de 5 % vers −X, garage en façade x = 0 (normale −X), seuil 50 cm sous le terrain.
    fn amont() -> (Vec<P2>, PorteCollision, impl Fn(P2) -> f64) {
        (
            rectangle(20.0, 12.0),
            garage("g", 0.0, 6.0, 99.5, true),
            |p: P2| 100.0 - 0.05 * p[0],
        )
    }

    #[test]
    fn couloir_amont_calcule_sur_le_relief_source() {
        let (r, g, source) = amont();
        let c = couloirs_rampes(&r, 99.5, [&g], &source).expect("couloirs");
        assert_eq!(c.len(), 1);
        let c = c[0];
        assert!(c.valide());
        assert_eq!((c.n, c.pente, c.coupee), ([-1.0, 0.0], PENTE_RAMPE, false));
        assert!((c.seuil - 99.5).abs() < 1e-9, "{}", c.seuil);
        assert!((c.depart[0] - 0.0).abs() < 1e-12 && (c.depart[1] - 6.0).abs() < 1e-12);
        assert!((c.demi_largeur - 0.75).abs() < 1e-9, "(porte + 0,5 m) / 2");
        // Même longueur, au bit près, que la rampe calculée sur le même relief.
        let rp = rampes(&r, 99.5, [&g], &source, &[]).expect("rampes").rampes[0];
        assert_eq!(c.longueur.to_bits(), rp.longueur_m.to_bits());
        // Rampe montante (côté aval) : aucun couloir. Entrées non finies : `None`.
        let aval = garage("aval", 10.0, 12.0, 101.0, false);
        assert!(
            couloirs_rampes(&r, 101.0, [&aval], |_| 100.0)
                .expect("couloirs")
                .is_empty()
        );
        assert!(couloirs_rampes(&r, f64::NAN, [&g], &source).is_none());
        assert!(couloirs_rampes(&r, 99.5, [&g], |_| f64::NAN).is_none());
    }

    #[test]
    fn couloirs_bornes_et_ordre_indifferent() {
        let r = rectangle(12.0, 40.0);
        let source = |p: P2| 100.0 - 0.05 * p[0];
        let garages: Vec<PorteCollision> = (0..12)
            .map(|k| garage(&format!("g{k:02}"), 0.0, 2.0 + 3.0 * k as f64, 99.5, true))
            .collect();
        let c = couloirs_rampes(&r, 99.5, &garages, source).expect("couloirs");
        assert_eq!(c.len(), PORTES_ESCALIER_MAX);
        let inverse: Vec<&PorteCollision> = garages.iter().rev().collect();
        assert_eq!(couloirs_rampes(&r, 99.5, inverse, source), Some(c));
    }

    /// Le couloir creusé (comme `mcf_carte::fondations::creuser_deblais`) : la rampe amont est dessinée, son sol
    /// monte à 12 % de la façade au terrain, et le terrain final reste sous lui.
    #[test]
    fn rampe_amont_creusee_dessinee_terrain_dessous() {
        let (r, g, source) = amont();
        let couloirs = couloirs_rampes(&r, 99.5, [&g], &source).expect("couloirs");
        let c = couloirs[0];
        let marge = mcf_carte::fondations::marge_couloir(1.0);
        let final_ = |p: P2| source(p).min(c.borne(p, marge).unwrap_or(f64::INFINITY));
        // Sans le couloir, le terrain creusé ne montre plus la rampe (écart de 1 cm à 0,5 m) : c'est le couloir
        // qui la donne.
        assert!(
            rampes(&r, 99.5, [&g], final_, &[])
                .expect("rampes")
                .rampes
                .is_empty()
        );
        let e = rampes(&r, 99.5, [&g], final_, &couloirs).expect("rampes");
        assert_eq!(e.rampes.len(), 1);
        let rp = e.rampes[0];
        assert!(rp.amont && rp.creusee && !rp.coupee);
        assert_eq!((e.amont(), e.non_creusees()), (1, 0));
        assert_eq!(rp.longueur_m.to_bits(), c.longueur.to_bits());
        // 0,5 / 0,07 = 7,14 m : 8 tronçons (dessus + 2 côtés) et la face du pied.
        assert_eq!(e.maillage.triangles(), 8 * 6 + 2);
        let mut dessus = 0;
        for (q, n) in e.maillage.positions.iter().zip(&e.maillage.normales) {
            let (x, y, z) = (f64::from(q[0]), f64::from(q[1]), f64::from(q[2]));
            assert!((-c.longueur - 1e-4..=1e-4).contains(&x), "{x}");
            assert!((5.25 - 1e-4..=6.75 + 1e-4).contains(&z), "{z}");
            if n[1] > 0.5 {
                dessus += 1;
                // Sol de la rampe : seuil + 12 % × l, l = −x ; normale penchée vers la façade (+X).
                assert!(
                    (y - (99.5 - PENTE_RAMPE * x)).abs() < 1e-4,
                    "dessus {y} en x = {x}"
                );
                assert!(n[0] > 0.0, "{n:?}");
                assert!(
                    final_([x, z]) <= y - 0.05 + 1e-4,
                    "terrain au-dessus de la rampe en x = {x}"
                );
            }
        }
        assert_eq!(dessus, 8 * 4);
        // Faces tournées vers leur normale.
        for t in 0..e.maillage.triangles() {
            let gn = normale_geo(&e.maillage, t);
            let n = e.maillage.normales[e.maillage.indices[3 * t] as usize].map(f64::from);
            assert!(gn[0] * n[0] + gn[1] * n[1] + gn[2] * n[2] > 0.0, "triangle {t}");
        }
        // Un couloir d'une autre porte (seuil différent) n'est pas celui de ce garage.
        let mut autre = c;
        autre.seuil += 0.01;
        assert_eq!(
            rampes(&r, 99.5, [&g], &source, &[autre])
                .expect("rampes")
                .non_creusees(),
            1
        );
    }

    #[test]
    fn pas_de_rampe_sous_5_cm_ni_pour_une_porte_ordinaire() {
        let r = rectangle(20.0, 12.0);
        let g = garage("g", 10.0, 12.0, 100.04, false);
        let e = rampes(&r, 100.04, [&g], |_| 100.0, &[]).expect("rampes");
        assert!(e.rampes.is_empty() && e.maillage.triangles() == 0);
        let p = porte("p", 10.0, 12.0, 101.0, false);
        let mut nommee = porte("porte_Garage_2", 15.0, 12.0, 101.0, false);
        nommee.noeud = "porte_Garage_2".into();
        let e = rampes(&r, 101.0, [&p, &nommee], |_| 100.0, &[]).expect("rampes");
        assert_eq!(e.rampes.len(), 1, "seul le nœud « garage » reçoit une rampe");
        // Un garage en étage ou à l'intérieur : rien.
        let etage = garage("etage", 10.0, 12.0, 104.0, false);
        let interieur = garage("int", 10.0, 6.0, 101.0, false);
        assert!(
            rampes(&r, 101.0, [&etage, &interieur], |_| 100.0, &[])
                .expect("rampes")
                .rampes
                .is_empty()
        );
    }

    #[test]
    fn rampes_bornes_et_ordre_indifferent() {
        let r = rectangle(40.0, 12.0);
        let garages: Vec<PorteCollision> = (0..12)
            .map(|k| garage(&format!("g{k:02}"), 2.0 + 3.0 * k as f64, 12.0, 100.6, false))
            .collect();
        let e = rampes(&r, 100.6, &garages, |_| 100.0, &[]).expect("rampes");
        assert_eq!(e.rampes.len(), PORTES_ESCALIER_MAX);
        let inverse: Vec<&PorteCollision> = garages.iter().rev().collect();
        assert_eq!(rampes(&r, 100.6, inverse, |_| 100.0, &[]), Some(e));
        // Entrées non finies.
        let g = garage("g", 10.0, 12.0, 100.6, false);
        assert!(rampes(&r, f64::NAN, [&g], |_| 100.0, &[]).is_none());
        assert!(rampes(&r[..2], 100.6, [&g], |_| 100.0, &[]).is_none());
        assert!(rampes(&r, 100.6, [&g], |_| f64::NAN, &[]).is_none());
        let mut fou = garage("fou", 20.0, 12.0, 100.6, false);
        fou.obb.centre[0] = f64::INFINITY;
        assert_eq!(
            rampes(&r, 100.6, [&fou, &g], |_| 100.0, &[])
                .expect("rampes")
                .rampes
                .len(),
            1
        );
    }

    #[test]
    fn faces_des_rampes_tournees_vers_leur_normale() {
        let r = rectangle(20.0, 12.0);
        let garages = [
            garage("a", 20.0, 6.0, 100.6, true),
            garage("b", 10.0, 0.0, 100.6, false),
            garage("c", 0.0, 6.0, 100.6, true),
        ];
        for e in [
            rampes(&r, 100.6, &garages, |_| 100.0, &[]).expect("rampes"),
            rampes(
                &r.iter().rev().copied().collect::<Vec<_>>(),
                100.6,
                &garages,
                |_| 100.0,
                &[],
            )
            .expect("rampes"),
        ] {
            assert_eq!(e.rampes.len(), 3);
            assert_eq!(e.maillage.positions.len(), e.maillage.uv.len());
            for t in 0..e.maillage.triangles() {
                let g = normale_geo(&e.maillage, t);
                let n = e.maillage.normales[e.maillage.indices[3 * t] as usize].map(f64::from);
                assert!(g[0] * n[0] + g[1] * n[1] + g[2] * n[2] > 0.0, "triangle {t}");
            }
        }
    }

    // ---- F5 b : talus entaillé sous les escaliers et les rampes ----

    /// Triangles `(sommets, normale)` d'un maillage.
    fn triangles_de(j: &Jupe) -> Vec<([[f64; 3]; 3], [f64; 3])> {
        (0..j.triangles())
            .map(|k| {
                let s = |i: usize| j.positions[j.indices[3 * k + i] as usize].map(f64::from);
                (
                    [s(0), s(1), s(2)],
                    j.normales[j.indices[3 * k] as usize].map(f64::from),
                )
            })
            .collect()
    }

    /// Le triangle `tri` (vu de dessus) est hors du rectangle du passage `p` : ses trois sommets sont du même côté
    /// d'un bord du rectangle (à 1 mm près : sommets en `f32`).
    fn hors_du_rectangle(tri: &[[f64; 3]; 3], p: &Passage) -> bool {
        let (d, l, e) = (p.demi_largeur, p.longueur(), 1e-3);
        let q = |s: &[f64; 3]| [s[0], s[2]];
        tri.iter().all(|s| p.travers(q(s)) <= -d + e)
            || tri.iter().all(|s| p.travers(q(s)) >= d - e)
            || tri.iter().all(|s| p.le_long(q(s)) >= l - e)
            || tri.iter().all(|s| p.le_long(q(s)) <= e)
    }

    /// Faces inclinées dont le centre (vu de dessus) est dans le rectangle du passage `p`.
    fn inclines_dans(j: &Jupe, p: &Passage) -> usize {
        triangles_de(j)
            .iter()
            .filter(|(t, n)| {
                let c = [
                    (t[0][0] + t[1][0] + t[2][0]) / 3.0,
                    (t[0][2] + t[1][2] + t[2][2]) / 3.0,
                ];
                let (tr, ll) = (p.travers(c), p.le_long(c));
                n[1] > 1e-3 && tr.abs() < p.demi_largeur - 1e-3 && ll > 1e-3 && ll < p.longueur() - 1e-3
            })
            .count()
    }

    /// Surface vue de dessus d'un triangle.
    fn aire_plan(t: &[[f64; 3]; 3]) -> f64 {
        0.5 * ((t[1][0] - t[0][0]) * (t[2][2] - t[0][2]) - (t[1][2] - t[0][2]) * (t[2][0] - t[0][0])).abs()
    }

    /// Surface d'un triangle (3D).
    fn aire_3d(t: &[[f64; 3]; 3]) -> f64 {
        let (u, v) = (
            [t[1][0] - t[0][0], t[1][1] - t[0][1], t[1][2] - t[0][2]],
            [t[2][0] - t[0][0], t[2][1] - t[0][1], t[2][2] - t[0][2]],
        );
        let x = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        0.5 * (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt()
    }

    /// Chaque triangle non plat est tourné vers sa normale. Un triangle plat (surface nulle : morceau de talus de
    /// hauteur nulle d'un côté, fait par `Jupe::quad`) est invisible et omis par les collisions : ignoré.
    fn faces_tournees_vers_leur_normale(j: &Jupe) {
        for k in 0..j.triangles() {
            let g = normale_geo(j, k);
            if (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt() <= 1e-12 {
                continue;
            }
            let n = j.normales[j.indices[3 * k] as usize].map(f64::from);
            assert!(
                g[0] * n[0] + g[1] * n[1] + g[2] * n[2] > 0.0,
                "triangle {k} : {g:?} / {n:?}"
            );
        }
    }

    #[test]
    fn escalier_sur_un_talus_aucune_marche_sous_la_face() {
        // Pente de 15 % vers +X, porte côté aval au niveau de la dalle : 13 marches (voir le test des escaliers).
        let r = rectangle(20.0, 12.0);
        let y0 = 98.5;
        let e = escaliers(&r, y0, [&porte("aval", 20.0, 6.0, y0, true)], pente).expect("escaliers");
        assert_eq!(e.passages.len(), 1);
        let pa = &e.passages[0];
        assert_eq!(pa.dessus.len(), e.marches[0], "un morceau du dessus par marche");
        assert!((pa.longueur() - (PALIER_M + 12.0 * GIRON_M)).abs() < 1e-9);
        assert!((pa.demi_largeur - 0.7).abs() < 1e-9, "porte + 0,4 m");
        let entier = talus(&r, y0, 45.0, pente).expect("talus");
        assert!(
            inclines_dans(&entier, pa) > 0,
            "sans entaille, le talus passe sous l'escalier"
        );
        let t = talus_entaille(&r, y0, 45.0, pente, &e.passages).expect("talus");
        assert!(!t.coupee);
        assert_eq!(inclines_dans(&t, pa), 0);
        for (tri, _) in triangles_de(&t) {
            assert!(hors_du_rectangle(&tri, pa), "{tri:?}");
        }
        // Seuil au niveau de la dalle : le dessus de l'escalier est partout au-dessus de la face inclinée, aucune
        // joue (toutes les faces sont inclinées).
        assert!(triangles_de(&t).iter().all(|(_, n)| n[1] > 0.5));
        faces_tournees_vers_leur_normale(&t);
        // Hors du rectangle, rien ne change : surface vue de dessus = talus entier moins sa partie sous l'escalier.
        let (d, l) = (pa.demi_largeur, pa.longueur());
        let sous: f64 = triangles_de(&entier)
            .iter()
            .map(|(tri, _)| {
                let plan: Vec<P2> = tri.iter().map(|s| [s[0], s[2]]).collect();
                let m = garder(&plan, |q| -d - pa.travers(q));
                let m = garder(&m, |q| pa.travers(q) - d);
                let m = garder(&m, |q| pa.le_long(q) - l);
                let m = garder(&m, |q| -pa.le_long(q));
                if m.len() >= 3 { polygone::aire(&m) } else { 0.0 }
            })
            .sum();
        let aire = |j: &Jupe| triangles_de(j).iter().map(|(tri, _)| aire_plan(tri)).sum::<f64>();
        assert!(sous > 1.0, "{sous}");
        assert!(
            (aire(&t) - (aire(&entier) - sous)).abs() < 1e-2,
            "{} / {}",
            aire(&t),
            aire(&entier) - sous
        );
    }

    #[test]
    fn porte_sous_la_dalle_joues_ferment_l_entaille() {
        // Terrain plat à 96,5, dalle à 98,5, seuil 0,8 m sous la dalle : 8 marches de 15 cm. Talus à 45° : la face
        // inclinée (98,55 − x) dépasse le palier (97,7) de la façade (x = 0,05 m) à x = 0,85 m.
        let r = rectangle(20.0, 12.0);
        let (y0, seuil) = (98.5, 97.7);
        let e = escaliers(&r, y0, [&porte("bas", 20.0, 6.0, seuil, true)], |_| 96.5).expect("escaliers");
        assert_eq!(e.marches, vec![8]);
        let pa = &e.passages[0];
        let t = talus_entaille(&r, y0, 45.0, |_| 96.5, &e.passages).expect("talus");
        assert_eq!(inclines_dans(&t, pa), 0);
        for (tri, _) in triangles_de(&t) {
            assert!(hors_du_rectangle(&tri, pa), "{tri:?}");
        }
        faces_tournees_vers_leur_normale(&t);
        // Une joue de chaque côté (normales vers l'intérieur de l'entaille, ±Z) : triangle rectangle de 0,8 m sur
        // 0,8 m, du palier jusqu'à la face inclinée ; aucune au bout (dernière marche au-dessus de la face).
        let tris = triangles_de(&t);
        for signe in [1.0, -1.0] {
            let joue: Vec<&([[f64; 3]; 3], [f64; 3])> =
                tris.iter().filter(|(_, n)| (n[2] - signe).abs() < 1e-6).collect();
            assert!(!joue.is_empty(), "joue {signe}");
            let surface: f64 = joue.iter().map(|(tri, _)| aire_3d(tri)).sum();
            assert!((surface - 0.32).abs() < 1e-3, "joue {signe} : {surface}");
            for (tri, _) in &joue {
                for s in tri {
                    assert!((20.05 - 1e-4..=20.85 + 1e-4).contains(&s[0]), "{s:?}");
                    assert!((seuil - 1e-4..=y0 + 1e-4).contains(&s[1]), "{s:?}");
                    // Sur le bord du rectangle : z = 6 ∓ 0,7.
                    assert!((s[2] - (6.0 - signe * 0.7)).abs() < 1e-4, "{s:?}");
                }
            }
            // Le haut de la joue suit la face inclinée : y0 au contour.
            let haut = joue
                .iter()
                .flat_map(|(tri, _)| tri.iter().map(|s| s[1]))
                .fold(f64::NEG_INFINITY, f64::max);
            assert!((haut - y0).abs() < 1e-4, "{haut}");
        }
        assert!(
            tris.iter().all(|(_, n)| (n[0] + 1.0).abs() > 1e-6),
            "aucune joue au bout"
        );
    }

    #[test]
    fn rampe_sur_un_talus_entaillee() {
        // Terrain plat 1 m sous la dalle : rampe montante de 8,33 m à 12 % devant le garage de la façade est.
        let r = rectangle(20.0, 12.0);
        let y0 = 98.5;
        let g = garage("g", 20.0, 6.0, y0, true);
        let rp = rampes(&r, y0, [&g], |_| 97.5, &[]).expect("rampes");
        assert_eq!(rp.passages.len(), 1);
        let pa = &rp.passages[0];
        assert!((pa.longueur() - rp.rampes[0].longueur_m).abs() < 1e-9);
        assert!(
            (pa.longueur() - 1.0 / PENTE_RAMPE).abs() < 1e-3,
            "{}",
            pa.longueur()
        );
        assert!((pa.dessus[0][2] - y0).abs() < 1e-9, "dessus au seuil");
        let entier = talus(&r, y0, 45.0, |_| 97.5).expect("talus");
        assert!(inclines_dans(&entier, pa) > 0);
        let t = talus_entaille(&r, y0, 45.0, |_| 97.5, &rp.passages).expect("talus");
        assert_eq!(inclines_dans(&t, pa), 0);
        for (tri, _) in triangles_de(&t) {
            assert!(hors_du_rectangle(&tri, pa), "{tri:?}");
        }
        faces_tournees_vers_leur_normale(&t);
        // Rampe côté amont sans couloir : pas de passage (rien de dessiné).
        let amont = rampes(&r, y0, [&g], |_| 99.5, &[]).expect("rampes");
        assert_eq!((amont.rampes.len(), amont.passages.len()), (1, 0));
    }

    #[test]
    fn entaille_bornes_et_passages_pieges() {
        let r = rectangle(20.0, 12.0);
        let y0 = 98.5;
        let e = escaliers(&r, y0, [&porte("aval", 20.0, 6.0, y0, true)], pente).expect("escaliers");
        let pa = e.passages[0].clone();
        let entier = talus(&r, y0, 45.0, pente);
        let un = talus_entaille(&r, y0, 45.0, pente, std::slice::from_ref(&pa));
        assert_ne!(un, entier);
        assert_eq!(talus_entaille(&r, y0, 45.0, pente, &[]), entier);
        // Passage loin du talus : même maillage que sans passage.
        let mut loin = pa.clone();
        loin.depart = [500.0, 500.0];
        assert_eq!(talus_entaille(&r, y0, 45.0, pente, &[loin]), entier);
        // Passages refusés (valeurs non finies, bornes, dessus incohérent) : ignorés.
        let pieges: [fn(&mut Passage); 11] = [
            |p| p.depart[0] = f64::NAN,
            |p| p.n = [2.0, 0.0],
            |p| p.t = p.n,
            |p| p.demi_largeur = 0.0,
            |p| p.demi_largeur = f64::INFINITY,
            |p| p.demi_largeur = 50.0,
            |p| p.dessus.clear(),
            |p| p.dessus[0][0] = 0.5,
            |p| p.dessus[1][0] += 0.01,
            |p| p.dessus[3][2] = f64::NAN,
            |p| p.dessus.last_mut().expect("dessus")[1] = 100.0,
        ];
        for (k, f) in pieges.iter().enumerate() {
            let mut q = pa.clone();
            f(&mut q);
            assert_eq!(talus_entaille(&r, y0, 45.0, pente, &[q]), entier, "piège {k}");
        }
        // Le même passage 20 fois : comme une fois (au plus 16 passages, aucun morceau en double).
        assert_eq!(
            talus_entaille(
                &r,
                y0,
                45.0,
                pente,
                &std::iter::repeat_n(pa.clone(), 20).collect::<Vec<_>>()
            ),
            un
        );
        // 40 passages décalés qui se recoupent : maillage fini et borné, même résultat à chaque appel.
        let decales: Vec<Passage> = (0..40)
            .map(|i| {
                let mut q = pa.clone();
                q.depart[1] += 0.1 * i as f64;
                q.demi_largeur = 0.05 + 0.37 * (i % 3) as f64;
                q
            })
            .collect();
        let t = talus_entaille(&r, y0, 45.0, pente, &decales).expect("talus");
        let entier = entier.expect("talus");
        assert!(t.positions.iter().flatten().all(|v| v.is_finite()));
        assert!(
            t.triangles() <= entier.triangles() * MORCEAUX_ENTAILLE_MAX * 8,
            "{} / {}",
            t.triangles(),
            entier.triangles()
        );
        faces_tournees_vers_leur_normale(&t);
        assert_eq!(talus_entaille(&r, y0, 45.0, pente, &decales), Some(t));
    }

    #[test]
    fn socle_entaille_le_talus_pas_la_jupe() {
        let r = rectangle(20.0, 12.0);
        let y0 = 98.5;
        let e = escaliers(&r, y0, [&porte("aval", 20.0, 6.0, y0, true)], pente).expect("escaliers");
        let rp = rampes(&r, y0, [&garage("g", 20.0, 2.0, y0, true)], pente, &[]).expect("rampes");
        let p = passages(Some(&e), Some(&rp));
        assert_eq!(p.len(), 2, "escalier puis rampe");
        assert_eq!(p[0], e.passages[0]);
        assert_eq!(p[1], rp.passages[0]);
        assert_eq!(passages(None, None), Vec::new());
        assert_eq!(
            socle(&r, y0, Some(&Fondation::JUPE), pente, &p),
            avec_dessus(jupe(&r, y0, pente), &r, y0)
        );
        let talus_f = Fondation {
            genre: mcf_carte::GenreFondation::Talus,
            pente_deg: Some(40.0),
            ..Fondation::JUPE
        };
        assert_eq!(
            socle(&r, y0, Some(&talus_f), pente, &p),
            avec_dessus(talus_entaille(&r, y0, 40.0, pente, &p), &r, y0)
        );
        assert_ne!(
            socle(&r, y0, Some(&talus_f), pente, &p),
            avec_dessus(talus(&r, y0, 40.0, pente), &r, y0)
        );
    }

    /// E6 point 4 (capture `texture_manquante.png`) : le dessus du socle couvre toute l'empreinte, jusqu'au bord du
    /// béton, juste sous la dalle, face vers le haut. Empreinte concave en L : aire du dessus = aire du contour.
    #[test]
    fn socle_ferme_par_un_dessus_plein() {
        let l = vec![
            [0.0, 0.0],
            [12.0, 0.0],
            [12.0, 5.0],
            [5.0, 5.0],
            [5.0, 10.0],
            [0.0, 10.0],
        ];
        let y0 = 98.5;
        let talus_f = Fondation {
            genre: mcf_carte::GenreFondation::Talus,
            pente_deg: Some(45.0),
            ..Fondation::JUPE
        };
        for f in [Fondation::JUPE, talus_f] {
            let s = socle(&l, y0, Some(&f), pente, &[]).expect("socle");
            let contour = decaler(&l, DEBORD_JUPE_M).expect("contour");
            let attendu = polygone::aire(&contour);
            let mut aire = 0.0;
            let mut vus = 0;
            for t in s.indices.as_chunks::<3>().0 {
                let [a, b, c] = t.map(|k| s.positions[k as usize].map(f64::from));
                let haut = (y0 - DESSUS_SOUS_DALLE_M) as f32 as f64;
                if [a, b, c].iter().any(|p| (p[1] - haut).abs() > 1e-4) {
                    continue;
                }
                vus += 1;
                // Normale géométrique (b − a) × (c − a) : composante y positive (face vers le haut).
                let ny = (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]);
                assert!(ny > 0.0, "dessus à l'envers");
                assert_eq!(s.normales[t[0] as usize], [0.0, 1.0, 0.0]);
                aire += 0.5 * ny;
            }
            assert_eq!(vus, l.len() - 2, "un triangle par oreille");
            assert!((aire - attendu).abs() < 1e-3, "aire {aire} ≠ {attendu}");
            assert!(!s.dessus_incomplet);
        }
        // Empreinte à la borne : dessus complet ; au-delà (carte piégée) : aucun dessus, mais signalé.
        let cercle = |n: usize| -> Vec<P2> {
            (0..n)
                .map(|k| {
                    let a = k as f64 / n as f64 * std::f64::consts::TAU;
                    [10.0 + 80.0 * a.cos(), 10.0 + 80.0 * a.sin()]
                })
                .collect()
        };
        let n = SOMMETS_DESSUS_MAX;
        let s = socle(&cercle(n), y0, Some(&Fondation::JUPE), pente, &[]).expect("socle");
        assert!(!s.dessus_incomplet);
        let sans = jupe(&cercle(n), y0, pente).expect("jupe").triangles();
        assert_eq!(s.triangles(), sans + n - 2);
        let s = socle(&cercle(n + 1), y0, Some(&Fondation::JUPE), pente, &[]).expect("socle");
        assert!(s.dessus_incomplet, "au-delà de la borne : signalé");
        let sans = jupe(&cercle(n + 1), y0, pente).expect("jupe").triangles();
        assert_eq!(s.triangles(), sans);
    }
}
