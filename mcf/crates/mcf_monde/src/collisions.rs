//! Index des collisions (B-03, étape a ; spec : `mcf/docs/mcf-monde.md`, « Étape 2 / B-03 ») : triangles 3D en `f64`
//! rangés par bloc puis en cellules, pour le sol à plusieurs niveaux ([`crate::Monde::sol_sous`]), les rayons
//! ([`crate::Monde::rayon`]) et les données de collision du jeu ([`crate::Monde::collisions_bloc`]).
//!
//! Sources de l'étape a : grottes et souterrains (sol, voûte, fond), bâti en bloc (toit, murs), terrain troué par
//! les grottes (requête directe sur la grille, pas dans l'index). Étape b : maillages `-col` fixes des bâtiments
//! modélisés (`.glb` lus par [`crate::glb`]), terrain troué sous leurs cavités ; portes et volets animables à part,
//! une boîte orientée chacun ([`PorteCollision`], C-2026-12-10-OUVRANTS : leur état ouvert ou fermé appartient au
//! jeu). Les `-col` des ouvrants ne sont jamais des murs ; ils ne sont plus copiés par bâtiment.
//!
//! Déterminisme (principe 3 de la spec) : seulement `+ − × ÷ sqrt` en `f64` (exacts en IEEE 754), des constantes
//! écrites en littéraux, un ordre fixe (numéro de triangle croissant, qui suit l'ordre des sources : grottes puis
//! bâtiments, chacun par `Id` croissant). Aucun `sin`, `cos`, `atan2` de std. Mêmes résultats au bit près sur
//! Windows et Linux : test de valeur de référence en bas de ce fichier.

use std::collections::{BTreeMap, BTreeSet};

use mcf_carte::fondations::Assise;
use mcf_carte::paysage::{GenreSouterrain, GeoGrotte};
use mcf_carte::relief::Relief;
use mcf_carte::{Batiment, Fiche, Fondation, Id, ModelePose};
use mcf_geo::P2;

use crate::fondations::{
    CouloirRampe, Jupe, couloirs_rampes_ext, escaliers_ext, passages, rampes_ext, socle,
};
use crate::glb::{LimitesGlb, MaillageCol, MouvementGlb, PanneauGlb, PorteGlb};
use crate::modeles::Modeles;
use crate::monde::BlocId;
use crate::nature::NatureSol;
use crate::panneaux::{AVIS_PANNEAUX_MONDE_MAX, PANNEAUX_PAR_MONDE_MAX, PanneauCollision};
use crate::portes::{MouvementPorte, Obb, PorteCollision};

/// Cosinus de la pente maximale d'un sol (50°) : un triangle dont la normale a une composante Y plus petite est une
/// paroi.
pub const COS_PENTE_SOL_MAX: f64 = 0.642_787_609_686_539_3;
/// Côté visé d'une cellule de l'index (m). Le côté réel partage le bloc en parts égales (16 m sur la carte du jeu).
pub const CELLULE_COLLISION_M: f64 = 16.0;
/// Marge du perçage du terrain par une grotte (m) : la même que le rendu.
pub const MARGE_PERCAGE_M: f64 = 0.3;
/// Un triangle qui touche plus de blocs que ce nombre va dans la liste des grands triangles
/// ([`crate::Monde::grands_triangles`]), testée à chaque requête, au lieu d'être copié dans chaque bloc.
pub const MAX_BLOCS_PAR_TRIANGLE: usize = 16;
/// Un maillage `-col` qui descend plus bas que cette profondeur sous le sol de son modèle est une cavité : il perce
/// le terrain (règle `PROFONDEUR_TROU` du noyau du jeu, m).
pub const PROFONDEUR_CAVITE_M: f64 = 0.5;
/// Avancée de l'entrée d'une grotte hors de son premier point (m) : la même que le rendu (cache le bord du trou).
const AVANCEE_ENTREE_M: f64 = 1.5;

/// Voûte : cosinus et sinus de `π·k/14`, k = 0..=14 (14 facettes, comme le rendu). Littéraux symétriques : aucune
/// fonction trigonométrique à l'exécution.
pub(crate) const ARC: usize = 14;
const COS_ARC: [f64; ARC + 1] = [
    1.0,
    0.974_927_912_181_823_6,
    0.900_968_867_902_419_1,
    0.781_831_482_468_029_8,
    0.623_489_801_858_733_6,
    0.433_883_739_117_558_2,
    0.222_520_933_956_314_45,
    0.0,
    -0.222_520_933_956_314_45,
    -0.433_883_739_117_558_2,
    -0.623_489_801_858_733_6,
    -0.781_831_482_468_029_8,
    -0.900_968_867_902_419_1,
    -0.974_927_912_181_823_6,
    -1.0,
];
const SIN_ARC: [f64; ARC + 1] = [
    0.0,
    0.222_520_933_956_314_4,
    0.433_883_739_117_558_1,
    0.623_489_801_858_733_5,
    0.781_831_482_468_029_8,
    0.900_968_867_902_419_1,
    0.974_927_912_181_823_6,
    1.0,
    0.974_927_912_181_823_6,
    0.900_968_867_902_419_1,
    0.781_831_482_468_029_8,
    0.623_489_801_858_733_5,
    0.433_883_739_117_558_1,
    0.222_520_933_956_314_4,
    0.0,
];

/// Rôle d'un triangle, tiré de sa normale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    /// Normale vers le haut, pente d'au plus 50° : on s'y tient, une roue y roule.
    Sol,
    /// Le reste : murs, plafonds, voûtes, dessous.
    Paroi,
}

impl Role {
    fn depuis_normale(n: [f64; 3]) -> Role {
        if n[1] >= COS_PENTE_SOL_MAX {
            Role::Sol
        } else {
            Role::Paroi
        }
    }
}

/// Rôles retenus par un rayon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Roles(u8);

impl Roles {
    /// Sols seulement (roues).
    pub const SOL: Roles = Roles(1);
    /// Parois seulement.
    pub const PAROI: Roles = Roles(2);
    /// Tout (caméra, balles).
    pub const TOUS: Roles = Roles(3);
    /// Roues des véhicules (B-03, étape c) : les sols de l'index, et **tout** le terrain, même une pente raide
    /// classée paroi. Vu d'en haut, le terrain porte toujours : une roue qui touche une pente raide ne passe pas au
    /// travers (comportement d'avant l'étape c, où la roue suivait la hauteur du terrain).
    pub const ROUES: Roles = Roles(1 | 4);

    /// Le rôle `r` est-il retenu ?
    pub fn contient(self, r: Role) -> bool {
        let bit = match r {
            Role::Sol => 1,
            Role::Paroi => 2,
        };
        self.0 & bit != 0
    }

    /// Le terrain est-il retenu quelle que soit sa pente ?
    fn terrain_entier(self) -> bool {
        self.0 & 4 != 0
    }
}

/// D'où vient une surface de collision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum SourceSol {
    /// Terrain (grille de relief).
    Terrain,
    /// Bâtiment (en bloc à l'étape a ; modélisé à l'étape b).
    Batiment(Id),
    /// Objet de décor solide (étape b).
    Decor(Id),
    /// Grotte ou souterrain.
    Grotte(Id),
    /// Pont (E-8, étape 4).
    Pont(Id),
}

/// Triangle de collision, en coordonnées du monde (m, `f64`).
#[derive(Debug, Clone, PartialEq)]
pub struct TriangleCollision {
    /// Numéro dans ce monde (ordre fixe des sources). Un triangle qui touche plusieurs blocs est copié dans chacun
    /// avec le même numéro : il sert à retirer les doublons.
    pub numero: u32,
    /// Sommets `[x, y, z]`.
    pub sommets: [[f64; 3]; 3],
    /// Normale unitaire, du côté praticable (vers le haut pour un sol, vers l'intérieur d'une grotte, vers
    /// l'extérieur d'un bâtiment).
    pub normale: [f64; 3],
    /// Sol ou paroi (tiré de la normale).
    pub role: Role,
    /// Source.
    pub source: SourceSol,
    /// Nature de la surface (pas, pneus, sons).
    pub nature: NatureSol,
}

/// Triangles de collision d'un bloc, par numéro croissant, rangés en cellules pour les requêtes.
#[derive(Debug, Clone, Default)]
pub struct CollisionsBloc {
    triangles: Vec<TriangleCollision>,
    /// Début de chaque cellule dans `entrees` (cellules du bloc ligne par ligne, puis la fin).
    debuts: Vec<u32>,
    /// Indices dans `triangles`, croissants dans chaque cellule.
    entrees: Vec<u32>,
}

impl CollisionsBloc {
    /// Triangles du bloc, par numéro croissant (sans les grands triangles, communs à tous les blocs).
    pub fn triangles(&self) -> &[TriangleCollision] {
        &self.triangles
    }

    fn cellule(&self, k: usize) -> impl Iterator<Item = &TriangleCollision> {
        let (a, b) = (self.debuts[k] as usize, self.debuts[k + 1] as usize);
        self.entrees[a..b].iter().map(|&i| &self.triangles[i as usize])
    }
}

/// Contact avec un sol ([`crate::Monde::sol_sous`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContactSol {
    /// Altitude du sol (m).
    pub y: f64,
    /// Normale unitaire, vers le haut du sol.
    pub normale: [f64; 3],
    /// Nature du sol.
    pub nature: NatureSol,
    /// Source.
    pub source: SourceSol,
}

/// Point touché par un rayon ([`crate::Monde::rayon`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impact {
    /// Paramètre du rayon (`o + t·d` ; distance en mètres si `d` est unitaire).
    pub t: f64,
    /// Point touché.
    pub point: [f64; 3],
    /// Normale unitaire de la surface touchée, du côté praticable (pas retournée vers le rayon).
    pub normale: [f64; 3],
    /// Rôle de la surface.
    pub role: Role,
    /// Source.
    pub source: SourceSol,
    /// Nature de la surface (pneus, pas, sons). Terrain : [`crate::Monde::nature_sol`] au point touché.
    pub nature: NatureSol,
}

/// Plafonds de l'index des collisions : au-delà, refus explicite à la construction du monde, jamais de troncature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limites {
    /// Triangles dans un bloc.
    pub triangles_par_bloc: usize,
    /// Triangles au total.
    pub triangles_total: usize,
    /// Entrées (cellule, triangle) au total.
    pub entrees_total: usize,
    /// Grands triangles (plus de [`MAX_BLOCS_PAR_TRIANGLE`] blocs).
    pub grands_triangles: usize,
    /// Triangles de terrain examinés pour le perçage (grottes, cavités des modèles).
    pub triangles_perces: usize,
    /// Lecture d'un modèle `.glb` (étape b).
    pub glb: LimitesGlb,
    /// Portes animables de tous les bâtiments ([`crate::Monde::portes`]).
    pub portes: usize,
}

impl Default for Limites {
    fn default() -> Self {
        Limites {
            triangles_par_bloc: 200_000,
            triangles_total: 20_000_000,
            entrees_total: 40_000_000,
            // 256 (mesure du 2026-12-09, profil de test) : 0,62 µs par `sol_sous`, 2,6 µs par rayon de 100 m ; à 10 000,
            // 23 µs et 92 µs. Une carte normale n'en a aucun : la liste ne sert que contre une carte piégée.
            grands_triangles: 256,
            triangles_perces: 20_000_000,
            glb: LimitesGlb::default(),
            // Carte du 2026-12-10 (97e8e265) : 1 434 portes. Environ 250 octets par porte.
            portes: 500_000,
        }
    }
}

/// Triangle de la grille de terrain : case `(x, z)` et moitié (`false` : sommets `(x0, z0)`, `(x1, z0)`, `(x0, z1)` ;
/// `true` : `(x1, z1)`, `(x0, z1)`, `(x1, z0)`), comme `Relief::hauteur_maillage`.
type CleTerrain = (u32, u32, bool);

/// Index des collisions d'un monde (immuable).
#[derive(Debug, Default)]
pub(crate) struct Collisions {
    origine: P2,
    /// Côté d'une cellule (m).
    cellule: f64,
    /// Cellules par côté de bloc.
    par_bloc: u32,
    /// Cellules de la grille entière (x, z).
    cellules: (u32, u32),
    blocs: BTreeMap<BlocId, CollisionsBloc>,
    grands: Vec<TriangleCollision>,
    perces: BTreeSet<CleTerrain>,
    // Les portails traversent parfois une seule grande maille. Tester le point de contact
    // exact évite les trous de collision à côté et les marches invisibles dans la chaussée.
    tunnels: Vec<([P2; 2], GeoGrotte)>,
    nb_triangles: usize,
    /// Triées par identifiant.
    portes: Vec<PorteCollision>,
    /// Panneaux cassables, triés par (bâtiment, indice du nœud). Leurs maillages ne sont pas dans l'index.
    panneaux: Vec<PanneauCollision>,
    /// Panneaux refusés par le plafond du monde (ils restent des murs de l'index).
    avis_panneaux: Vec<String>,
    /// Bâtiments modélisés sans `-col` fixe : rangés en bloc (empreinte × hauteur).
    modeles_en_bloc: Vec<Id>,
}

// --- Petits calculs (déterministes)

fn sous(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn croix(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn scalaire(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Normale unitaire de `a, b, c` (sens direct) ; `None` si le triangle est dégénéré.
fn normale_triangle(s: [[f64; 3]; 3]) -> Option<[f64; 3]> {
    let n = croix(sous(s[1], s[0]), sous(s[2], s[0]));
    let l = scalaire(n, n).sqrt();
    (l > 1e-12 && l.is_finite()).then(|| [n[0] / l, n[1] / l, n[2] / l])
}

/// Projection de `p` sur le segment `[a, b]` : point et paramètre dans [0 ; 1].
fn projection(p: P2, a: P2, b: P2) -> (P2, f64) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ([a[0] + d[0] * t, a[1] + d[1] * t], t)
}

fn distance(a: P2, b: P2) -> f64 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    (dx * dx + dz * dz).sqrt()
}

/// Indice de case d'une grille (origine `o`, pas `pas`, `n` cases), borné à la grille.
fn indice(v: f64, o: f64, pas: f64, n: u32) -> u32 {
    let f = ((v - o) / pas).floor();
    if f.is_nan() || f < 0.0 {
        0
    } else if f >= f64::from(n) {
        n - 1
    } else {
        f as u32
    }
}

/// Nature du sol d'un souterrain.
fn nature_souterrain(g: GenreSouterrain) -> NatureSol {
    if g.rocheux() {
        NatureSol::Terre
    } else if g == GenreSouterrain::Tunnel {
        NatureSol::Asphalte
    } else {
        NatureSol::Beton
    }
}

// --- Terrain

/// Case et moitié du triangle de terrain sous `p` (mêmes triangles que `Relief::hauteur_maillage`).
fn cle_terrain(t: &Relief, p: P2) -> CleTerrain {
    let fx = ((p[0] - t.origine[0]) / t.resolution).clamp(0.0, (t.nx - 1) as f64);
    let fz = ((p[1] - t.origine[1]) / t.resolution).clamp(0.0, (t.nz - 1) as f64);
    let (x0, z0) = (
        (fx.floor() as usize).min(t.nx - 2),
        (fz.floor() as usize).min(t.nz - 2),
    );
    let (tx, tz) = (fx - x0 as f64, fz - z0 as f64);
    (x0 as u32, z0 as u32, tx + tz > 1.0)
}

/// Sommets du triangle de terrain `cle`, en coordonnées du monde, sens qui donne une normale vers le haut.
fn sommets_terrain(t: &Relief, (x, z, moitie): CleTerrain) -> [[f64; 3]; 3] {
    let (x, z) = (x as usize, z as usize);
    let s = |ix: usize, iz: usize| {
        [
            t.origine[0] + ix as f64 * t.resolution,
            f64::from(t.h[t.index(ix, iz)]),
            t.origine[1] + iz as f64 * t.resolution,
        ]
    };
    // Vue de dessus (x vers la droite, z vers le bas), (x0, z1) puis (x1, z0) tourne vers +Y.
    if moitie {
        [s(x + 1, z + 1), s(x + 1, z), s(x, z + 1)]
    } else {
        [s(x, z), s(x, z + 1), s(x + 1, z)]
    }
}

/// Centre `(x, z)` et altitude moyenne d'un triangle de terrain (test de perçage, comme le rendu).
fn centre_terrain(t: &Relief, cle: CleTerrain) -> (P2, f64) {
    let s = sommets_terrain(t, cle);
    let c = [
        (s[0][0] + s[1][0] + s[2][0]) / 3.0,
        (s[0][1] + s[1][1] + s[2][1]) / 3.0,
        (s[0][2] + s[1][2] + s[2][2]) / 3.0,
    ];
    ([c[0], c[2]], c[1])
}

/// Triangles de terrain percés par la grotte `g` (même règle que `GeoGrotte::perce` avec la marge du rendu, au
/// centre de chaque triangle). Pour chaque triangle proche, le point de l'axe le plus proche est cherché parmi les
/// segments dont l'emprise élargie le contient : si le plus proche de tout l'axe est hors de ces segments, il est à
/// plus de `demi-largeur + marge`, et le triangle n'est percé dans aucun des deux cas.
fn perces_grotte(
    g: &GeoGrotte,
    t: &Relief,
    sortie: &mut BTreeSet<CleTerrain>,
    examines: &mut usize,
    limites: &Limites,
) -> Result<(), String> {
    let n = g.axe.len();
    if n < 2 || g.sols.len() != n || t.nx < 2 || t.nz < 2 {
        return Ok(());
    }
    let r = g.demi_largeur + MARGE_PERCAGE_M;
    let (cx, cz) = ((t.nx - 1) as u32, (t.nz - 1) as u32);
    let mut meilleur: BTreeMap<CleTerrain, (f64, f64)> = BTreeMap::new();
    for i in 0..n - 1 {
        let (a, b) = (g.axe[i], g.axe[i + 1]);
        let lo = [a[0].min(b[0]) - r, a[1].min(b[1]) - r];
        let hi = [a[0].max(b[0]) + r, a[1].max(b[1]) + r];
        let (x0, x1) = (
            indice(lo[0], t.origine[0], t.resolution, cx),
            indice(hi[0], t.origine[0], t.resolution, cx),
        );
        let (z0, z1) = (
            indice(lo[1], t.origine[1], t.resolution, cz),
            indice(hi[1], t.origine[1], t.resolution, cz),
        );
        for z in z0..=z1 {
            for x in x0..=x1 {
                for moitie in [false, true] {
                    let cle = (x, z, moitie);
                    let (c, _) = centre_terrain(t, cle);
                    let (q, s) = projection(c, a, b);
                    let ecart = distance(c, q);
                    if ecart > r {
                        continue;
                    }
                    let sol = g.sols[i] + (g.sols[i + 1] - g.sols[i]) * s;
                    // Segments parcourus dans l'ordre de l'axe : à égalité, le premier reste (comme `proche`).
                    let garder = meilleur.get(&cle).is_none_or(|(e, _)| ecart < *e);
                    if garder && meilleur.insert(cle, (ecart, sol)).is_none() {
                        *examines += 1;
                        if *examines > limites.triangles_perces {
                            return Err(format!(
                                "plus de {} triangles de terrain sous les grottes",
                                limites.triangles_perces
                            ));
                        }
                    }
                }
            }
        }
    }
    let dl = g.demi_largeur.max(1e-6);
    for (cle, (ecart, sol)) in meilleur {
        let (_, h) = centre_terrain(t, cle);
        let u = (ecart.min(g.demi_largeur) / dl).clamp(0.0, 1.0);
        let voute = g.hauteur * (1.0 - u * u).sqrt();
        if (sol - MARGE_PERCAGE_M..=sol + voute + MARGE_PERCAGE_M).contains(&h) {
            sortie.insert(cle);
        }
    }
    Ok(())
}

// --- Construction des triangles

/// Côté vers lequel orienter la normale d'un triangle.
#[derive(Clone, Copy)]
enum Vers {
    /// Garder l'enroulement donné (maillages `-col` : normales vers l'espace jouable, convention du noyau).
    Garder,
    /// Direction donnée.
    Direction([f64; 3]),
    /// Vers un point (intérieur d'une grotte).
    Point([f64; 3]),
}

struct Ajout<'a> {
    triangles: &'a mut Vec<TriangleCollision>,
    max: usize,
}

impl Ajout<'_> {
    /// Ajoute un triangle, normale orientée vers `vers` ; un triangle dégénéré est ignoré.
    fn triangle(
        &mut self,
        mut s: [[f64; 3]; 3],
        vers: Vers,
        source: SourceSol,
        nature: NatureSol,
    ) -> Result<(), String> {
        let Some(mut n) = normale_triangle(s) else {
            return Ok(());
        };
        let attendu = match vers {
            Vers::Garder => n,
            Vers::Direction(d) => d,
            Vers::Point(p) => {
                let c = [
                    (s[0][0] + s[1][0] + s[2][0]) / 3.0,
                    (s[0][1] + s[1][1] + s[2][1]) / 3.0,
                    (s[0][2] + s[1][2] + s[2][2]) / 3.0,
                ];
                sous(p, c)
            }
        };
        if scalaire(n, attendu) < 0.0 {
            s.swap(1, 2);
            n = [-n[0], -n[1], -n[2]];
        }
        if self.triangles.len() >= self.max {
            return Err(format!("plus de {} triangles de collision", self.max));
        }
        self.triangles.push(TriangleCollision {
            numero: self.triangles.len() as u32,
            sommets: s,
            normale: n,
            role: Role::depuis_normale(n),
            source,
            nature,
        });
        Ok(())
    }

    fn quad(
        &mut self,
        q: [[f64; 3]; 4],
        vers: Vers,
        source: SourceSol,
        nature: NatureSol,
    ) -> Result<(), String> {
        self.triangle([q[0], q[1], q[2]], vers, source, nature)?;
        self.triangle([q[0], q[2], q[3]], vers, source, nature)
    }
}

/// Tunnel ouvert aux deux bouts. Autres souterrains : fond fermé, entrée ouverte et avancée de
/// 1,5 m (comme le rendu de l'éditeur, sans le bruit des parois rocheuses, ± 0,18 m).
fn triangles_grotte(id: Id, g: &GeoGrotte, aj: &mut Ajout<'_>) -> Result<(), String> {
    let n = g.axe.len();
    if n < 2 || g.sols.len() != n {
        return Ok(());
    }
    let (w, h) = (g.demi_largeur, g.hauteur);
    let source = SourceSol::Grotte(id);
    let nature = nature_souterrain(g.genre);
    // Gauche de la marche au point i (direction de i − 1 à i + 1, comme le rendu).
    let gauche = |i: usize| -> P2 {
        let (a, b) = (g.axe[i.saturating_sub(1)], g.axe[(i + 1).min(n - 1)]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
        if l > 0.0 {
            [d[1] / l, -d[0] / l]
        } else {
            [0.0, 0.0]
        }
    };
    // Anneaux : centre au sol et gauche.
    let mut anneaux: Vec<([f64; 3], P2)> = Vec::with_capacity(n + 1);
    if g.genre != GenreSouterrain::Tunnel {
        let g0 = gauche(0);
        let avant = [-g0[1], g0[0]];
        anneaux.push((
            [
                g.axe[0][0] - avant[0] * AVANCEE_ENTREE_M,
                g.sols[0],
                g.axe[0][1] - avant[1] * AVANCEE_ENTREE_M,
            ],
            g0,
        ));
    }
    for (i, (p, s)) in g.axe.iter().zip(&g.sols).enumerate() {
        anneaux.push(([p[0], *s, p[1]], gauche(i)));
    }
    let arc = |c: [f64; 3], l: P2, k: usize| {
        [
            c[0] - l[0] * w * COS_ARC[k],
            c[1] + h * SIN_ARC[k],
            c[2] - l[1] * w * COS_ARC[k],
        ]
    };
    let bord = |c: [f64; 3], l: P2, cote: f64| [c[0] + l[0] * w * cote, c[1], c[2] + l[1] * w * cote];
    for paire in anneaux.windows(2) {
        let ((cp, lp), (c, l)) = (paire[0], paire[1]);
        let interieur = [
            (cp[0] + c[0]) * 0.5,
            (cp[1] + c[1]) * 0.5 + h * 0.4,
            (cp[2] + c[2]) * 0.5,
        ];
        for k in 0..ARC {
            aj.quad(
                [arc(cp, lp, k), arc(cp, lp, k + 1), arc(c, l, k + 1), arc(c, l, k)],
                Vers::Point(interieur),
                source,
                nature,
            )?;
        }
        aj.quad(
            [
                bord(cp, lp, -1.0),
                bord(cp, lp, 1.0),
                bord(c, l, 1.0),
                bord(c, l, -1.0),
            ],
            Vers::Direction([0.0, 1.0, 0.0]),
            source,
            nature,
        )?;
    }
    if g.genre == GenreSouterrain::Tunnel {
        return Ok(());
    }
    // Fond : éventail depuis le milieu de la dernière section, normale vers l'avant-dernier anneau.
    let (c, l) = anneaux[anneaux.len() - 1];
    let (cp, _) = anneaux[anneaux.len() - 2];
    let milieu = [c[0], c[1] + h * 0.4, c[2]];
    let vers = Vers::Point([cp[0], cp[1] + h * 0.4, cp[2]]);
    for k in 0..ARC {
        aj.triangle([milieu, arc(c, l, k), arc(c, l, k + 1)], vers, source, nature)?;
    }
    aj.triangle([milieu, bord(c, l, -1.0), bord(c, l, 1.0)], vers, source, nature)
}

/// Bâtiment en bloc : toit plat (sol) et murs (parois), posés comme le rendu de l'éditeur (pieds enterrés jusqu'au
/// point le plus bas de l'empreinte, décalage vertical compris). Pas de dalle dessous : le bloc est plein.
/// Bâtiment avec fondation (`assise`) : sol = `y0` de l'assise (relief source), les murs couvrent déjà la jupe.
fn triangles_bati(
    id: Id,
    b: &Batiment,
    assise: Option<&Assise>,
    t: &Relief,
    aj: &mut Ajout<'_>,
) -> Result<(), String> {
    let e = &b.empreinte;
    if e.len() < 3 {
        return Ok(());
    }
    let source = SourceSol::Batiment(id);
    let nature = NatureSol::Beton;
    let bas = e.iter().map(|p| t.hauteur(*p)).fold(f64::INFINITY, f64::min) - 0.3 + b.decalage_y_m.min(0.0);
    let sol = match assise {
        Some(a) => a.y0,
        None => t.hauteur(b.centre()).max(bas + 0.3) + b.decalage_y_m,
    };
    let bas = bas.min(sol - 0.3);
    let haut = sol + b.hauteur();
    let haut3 = |p: P2| [p[0], haut, p[1]];
    for k in mcf_geo::polygone::trianguler(e) {
        aj.triangle(
            [haut3(e[k[0]]), haut3(e[k[1]]), haut3(e[k[2]])],
            Vers::Direction([0.0, 1.0, 0.0]),
            source,
            nature,
        )?;
    }
    // Aire signée dans (x, z) : son signe donne l'extérieur de chaque mur.
    let n = e.len();
    let aire: f64 = (0..n)
        .map(|k| {
            let (p, q) = (e[k], e[(k + 1) % n]);
            p[0] * q[1] - q[0] * p[1]
        })
        .sum();
    let signe = if aire >= 0.0 { 1.0 } else { -1.0 };
    for k in 0..n {
        let (a, c) = (e[k], e[(k + 1) % n]);
        let exterieur = [(c[1] - a[1]) * signe, 0.0, -(c[0] - a[0]) * signe];
        aj.quad(
            [
                [a[0], bas, a[1]],
                [c[0], bas, c[1]],
                [c[0], haut, c[1]],
                [a[0], haut, a[1]],
            ],
            Vers::Direction(exterieur),
            source,
            nature,
        )?;
    }
    Ok(())
}

/// Béton des fondations d'un bâtiment modélisé avec la fondation `f` : la géométrie du rendu, dans le même ordre.
/// - Socle ([`socle`]) : jupe (F2 c) ou talus (F5), talus entaillé sous les escaliers et les rampes (F5 b) ;
///   `None` : jupe.
/// - Escaliers aux portes (F3, [`escaliers`]) si `f.escaliers`.
/// - Rampes aux portes de garage (F4, [`rampes`]) si `f.rampes` : montantes et côté amont creusées (`couloirs` :
///   couloirs creusés du bâtiment, F4 b).
///
/// `portes` : portes du bâtiment (coordonnées du monde) ; `exterieurs` : portes extérieures de sa fiche
/// (`Fiche::portes_exterieures`). Assise refusée (nombre non fini, aire nulle, pente hors
/// bornes) : aucun béton, comme le rendu.
fn triangles_fondation(
    a: &Assise,
    f: Option<&Fondation>,
    portes: &[PorteCollision],
    exterieurs: &[String],
    couloirs: &[CouloirRampe],
    t: &Relief,
    source: SourceSol,
    aj: &mut Ajout<'_>,
) -> Result<(), String> {
    let terrain = |p: P2| t.hauteur(p);
    let e = if f.is_some_and(|f| f.escaliers) {
        escaliers_ext(&a.empreinte, a.y0, portes, exterieurs, terrain)
    } else {
        None
    };
    let r = if f.is_some_and(|f| f.rampes) {
        rampes_ext(&a.empreinte, a.y0, portes, exterieurs, terrain, couloirs)
    } else {
        None
    };
    let entailles = passages(e.as_ref(), r.as_ref());
    if let Some(j) = socle(&a.empreinte, a.y0, f, terrain, &entailles) {
        triangles_beton(&j, source, aj)?;
    }
    for m in e.iter().map(|e| &e.maillage).chain(r.iter().map(|r| &r.maillage)) {
        triangles_beton(m, source, aj)?;
    }
    Ok(())
}

/// Couloirs des rampes côté amont de chaque bâtiment modélisé avec fondation et rampes (F4 b), sur le relief source
/// `source` : mêmes portes que les collisions (même pose, mêmes identifiants), même fonction que l'éditeur
/// ([`crate::fondations::couloirs_rampes`]). Résultat pour `Carte::fixer_couloirs`. Un bâtiment sans modèle chargé, sans `-col` fixe
/// (bloc plein, sans portes) ou sans assise n'a aucun couloir.
pub(crate) fn couloirs_batiments(
    batiments: &BTreeMap<Id, Batiment>,
    assises: &BTreeMap<Id, Assise>,
    modeles: &Modeles,
    source: &Relief,
) -> BTreeMap<Id, Vec<CouloirRampe>> {
    let mut r = BTreeMap::new();
    for (id, b) in batiments {
        if !b.fondation.is_some_and(|f| f.rampes) {
            continue;
        }
        let (Some(a), Some(m)) = (assises.get(id), &b.modele) else {
            continue;
        };
        let Some((fiche, modele)) = modeles.fiche(&m.fiche) else {
            continue;
        };
        if !a_col_fixe(&modele.cols) || modele.portes.is_empty() {
            continue;
        }
        let portes = poser_portes(&Pose::de(m, fiche, b, Some(a), source), &modele.portes, *id);
        let ext = &fiche.portes_exterieures;
        if let Some(c) = couloirs_rampes_ext(&a.empreinte, a.y0, &portes, ext, |p| source.hauteur(p))
            && !c.is_empty()
        {
            r.insert(*id, c);
        }
    }
    r
}

/// Triangles d'un maillage de béton des fondations, normales du maillage.
fn triangles_beton(j: &Jupe, source: SourceSol, aj: &mut Ajout<'_>) -> Result<(), String> {
    for tri in j.indices.as_chunks::<3>().0 {
        let s = [0, 1, 2].map(|k| j.positions[tri[k] as usize].map(f64::from));
        let n = j.normales[tri[0] as usize].map(f64::from);
        aj.triangle(s, Vers::Direction(n), source, NatureSol::Beton)?;
    }
    Ok(())
}

/// Pose d'un bâtiment modélisé : rotation `Ry(cap) · Rx(tangage) · Rz(roulis)` puis translation, comme l'éditeur
/// (`mcf_editor::conception::modeles::placement`) : le centre d'encombrement de la fiche tombe sur le centre de
/// l'empreinte, au sol sous ce centre plus le décalage vertical. Sinus et cosinus de `libm` (mêmes bits partout).
struct Pose {
    r: [[f64; 3]; 3],
    t: [f64; 3],
}

fn produit(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut m = [[0.0; 3]; 3];
    for (i, ligne) in m.iter_mut().enumerate() {
        for (j, v) in ligne.iter_mut().enumerate() {
            *v = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    m
}

fn tourner(r: &[[f64; 3]; 3], p: [f64; 3]) -> [f64; 3] {
    [
        r[0][0] * p[0] + r[0][1] * p[1] + r[0][2] * p[2],
        r[1][0] * p[0] + r[1][1] * p[1] + r[1][2] * p[2],
        r[2][0] * p[0] + r[2][1] * p[1] + r[2][2] * p[2],
    ]
}

impl Pose {
    /// `assise` : bâtiment avec fondation, posé au `y0` de son assise (décalage compris), pas sur le terrain final.
    fn de(m: &ModelePose, fiche: &Fiche, b: &Batiment, assise: Option<&Assise>, terrain: &Relief) -> Pose {
        let sc = |deg: f64| {
            let a = deg * (std::f64::consts::PI / 180.0);
            (libm::sin(a), libm::cos(a))
        };
        let ((sy, cy), (sx, cx), (sz, cz)) = (sc(m.cap_deg), sc(m.tangage_deg), sc(m.roulis_deg));
        let ry = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
        let rx = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
        let rz = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
        let r = produit(&produit(&ry, &rx), &rz);
        let c = b.centre();
        let d = tourner(&r, [fiche.centre_m[0], 0.0, fiche.centre_m[1]]);
        let sol = assise.map_or_else(|| terrain.hauteur(c) + b.decalage_y_m, |a| a.y0);
        let ancre = [c[0], sol, c[1]];
        Pose {
            r,
            t: [ancre[0] - d[0], ancre[1] - d[1], ancre[2] - d[2]],
        }
    }

    fn appliquer(&self, p: [f64; 3]) -> [f64; 3] {
        let q = tourner(&self.r, p);
        [q[0] + self.t[0], q[1] + self.t[1], q[2] + self.t[2]]
    }

    fn triangle(&self, s: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
        [self.appliquer(s[0]), self.appliquer(s[1]), self.appliquer(s[2])]
    }

    /// Porte du modèle posée dans le monde (`id` déjà choisi).
    fn porte(&self, p: &PorteGlb, batiment: Id, id: String) -> PorteCollision {
        let [min, max] = p.boite;
        let centre = p
            .axes
            .iter()
            .zip(min.iter().zip(&max))
            .fold(p.pivot, |c, (a, (lo, hi))| {
                let m = 0.5 * (lo + hi);
                [c[0] + a[0] * m, c[1] + a[1] * m, c[2] + a[2] * m]
            });
        let obb = Obb {
            centre: self.appliquer(centre),
            axes: p.axes.map(|a| tourner(&self.r, a)),
            demi: [
                0.5 * (max[0] - min[0]),
                0.5 * (max[1] - min[1]),
                0.5 * (max[2] - min[2]),
            ],
        };
        let mouvement = match p.mouvement {
            MouvementGlb::Rotation { axe, angle_rad } => MouvementPorte::Rotation {
                pivot: self.appliquer(p.pivot),
                axe: tourner(&self.r, axe),
                angle_ouvert_rad: angle_rad,
            },
            MouvementGlb::Translation { deplacement } => {
                let d = tourner(&self.r, deplacement);
                let l = scalaire(d, d).sqrt();
                MouvementPorte::Translation {
                    // Course nulle : direction quelconque (premier axe de la boîte), la porte ne bouge pas.
                    direction: if l > 0.0 {
                        [d[0] / l, d[1] / l, d[2] / l]
                    } else {
                        obb.axes[0]
                    },
                    course_m: l,
                }
            }
            MouvementGlb::Enroulement { axe, echelle } => MouvementPorte::Enroulement {
                origine: self.appliquer(p.pivot),
                axe: tourner(&self.r, axe),
                echelle_ouverte: echelle,
            },
        };
        PorteCollision {
            id,
            batiment,
            noeud: p.noeud.clone(),
            indice_noeud: p.indice,
            obb,
            mouvement,
        }
    }

    /// Panneau cassable du modèle posé dans le monde.
    fn panneau(&self, p: &PanneauGlb, batiment: Id) -> PanneauCollision {
        PanneauCollision {
            batiment,
            indice_noeud: p.indice,
            noeud: p.noeud.clone(),
            obb: Obb {
                centre: self.appliquer(p.centre),
                axes: p.axes.map(|a| tourner(&self.r, a)),
                demi: p.demi,
            },
            seuil_rupture_ns: p.seuil_rupture_ns,
        }
    }
}

/// Portes `portes` d'un modèle posées dans le monde pour le bâtiment `id`. Identifiant `<bâtiment>/<nœud>`,
/// `#<indice>` en plus pour un nom déjà pris dans ce modèle.
fn poser_portes(pose: &Pose, portes: &[PorteGlb], id: Id) -> Vec<PorteCollision> {
    let mut noms = BTreeSet::new();
    portes
        .iter()
        .map(|p| {
            let cle = if noms.insert(p.noeud.as_str()) {
                format!("{id}/{}", p.noeud)
            } else {
                format!("{id}/{}#{}", p.noeud, p.indice)
            };
            pose.porte(p, id, cle)
        })
        .collect()
}

/// Portes du bâtiment modélisé `id` en coordonnées du monde, sans construire de monde : même pose et mêmes
/// identifiants que l'index des collisions ([`crate::Monde::portes`]). `portes` : portes du modèle de la fiche
/// `fiche` ([`crate::lire_portes_modele`]) ; `assise` : bâtiment avec fondation ; `terrain` : terrain final. Sert
/// à l'éditeur pour dessiner les escaliers des fondations ([`crate::fondations::escaliers`]). Bâtiment sans
/// modèle : aucune porte.
pub fn portes_posees(
    id: Id,
    b: &Batiment,
    fiche: &Fiche,
    portes: &[PorteGlb],
    assise: Option<&Assise>,
    terrain: &Relief,
) -> Vec<PorteCollision> {
    let Some(m) = &b.modele else {
        return Vec::new();
    };
    poser_portes(&Pose::de(m, fiche, b, assise, terrain), portes, id)
}

/// Le maillage descend-il de plus de [`PROFONDEUR_CAVITE_M`] sous le sol de son modèle (repère du modèle) ?
fn cavite(col: &MaillageCol) -> bool {
    col.triangles
        .iter()
        .flatten()
        .any(|p| p[1] < -PROFONDEUR_CAVITE_M)
}

/// Triangles de terrain percés par le sol d'une cavité : ceux dont le centre est à la verticale d'un triangle `Sol`
/// de la cavité qui passe sous lui (le sol de la cavité serait caché par le terrain).
fn perces_cavite(
    sols: &[TriangleCollision],
    t: &Relief,
    sortie: &mut BTreeSet<CleTerrain>,
    examines: &mut usize,
    limites: &Limites,
) -> Result<(), String> {
    if t.nx < 2 || t.nz < 2 {
        return Ok(());
    }
    let (cx, cz) = ((t.nx - 1) as u32, (t.nz - 1) as u32);
    for s in sols.iter().filter(|s| s.role == Role::Sol) {
        let v = &s.sommets;
        let (lo, hi) = (
            [
                v[0][0].min(v[1][0]).min(v[2][0]),
                v[0][2].min(v[1][2]).min(v[2][2]),
            ],
            [
                v[0][0].max(v[1][0]).max(v[2][0]),
                v[0][2].max(v[1][2]).max(v[2][2]),
            ],
        );
        let (x0, x1) = (
            indice(lo[0], t.origine[0], t.resolution, cx),
            indice(hi[0], t.origine[0], t.resolution, cx),
        );
        let (z0, z1) = (
            indice(lo[1], t.origine[1], t.resolution, cz),
            indice(hi[1], t.origine[1], t.resolution, cz),
        );
        for z in z0..=z1 {
            for x in x0..=x1 {
                for moitie in [false, true] {
                    *examines += 1;
                    if *examines > limites.triangles_perces {
                        return Err(format!(
                            "plus de {} triangles de terrain sous les cavités",
                            limites.triangles_perces
                        ));
                    }
                    let cle = (x, z, moitie);
                    let (c, h) = centre_terrain(t, cle);
                    if hauteur_sur(s, c).is_some_and(|y| y <= h) {
                        sortie.insert(cle);
                    }
                }
            }
        }
    }
    Ok(())
}

// --- Requêtes sur un triangle

/// Altitude du triangle `t` à la verticale de `p`, si `p` est dans sa projection (bords compris).
fn hauteur_sur(t: &TriangleCollision, p: P2) -> Option<f64> {
    let [a, b, c] = t.sommets;
    let bord = |u: [f64; 3], v: [f64; 3]| (v[0] - u[0]) * (p[1] - u[2]) - (v[2] - u[2]) * (p[0] - u[0]);
    let (e0, e1, e2) = (bord(a, b), bord(b, c), bord(c, a));
    let dedans = (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0) || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0);
    if !dedans || t.normale[1] <= 0.0 {
        return None;
    }
    Some(a[1] - (t.normale[0] * (p[0] - a[0]) + t.normale[2] * (p[1] - a[2])) / t.normale[1])
}

/// Paramètre `t ≥ 0` où le rayon `o + t·d` touche le triangle (deux faces, bords compris).
fn intersection(o: [f64; 3], d: [f64; 3], s: &[[f64; 3]; 3]) -> Option<f64> {
    let (e1, e2) = (sous(s[1], s[0]), sous(s[2], s[0]));
    let pv = croix(d, e2);
    let det = scalaire(e1, pv);
    if det == 0.0 {
        return None;
    }
    let inv = 1.0 / det;
    let tv = sous(o, s[0]);
    let u = scalaire(tv, pv) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let qv = croix(tv, e1);
    let v = scalaire(d, qv) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = scalaire(e2, qv) * inv;
    (t >= 0.0).then_some(t)
}

/// Garde `(t, numéro)` le plus petit.
fn meilleur_impact(
    meilleur: &mut Option<(f64, u32, Impact)>,
    t: f64,
    numero: u32,
    impact: impl FnOnce() -> Impact,
) {
    if meilleur.is_none_or(|(tm, nm, _)| t < tm || (t == tm && numero < nm)) {
        *meilleur = Some((t, numero, impact()));
    }
}

/// Cases d'une grille (origine, pas, `n` cases par côté) traversées par `o + t·d`, `t` dans [0 ; `t_max`], dans
/// l'ordre ; `visiter(x, z, t_entree)` rend `false` pour arrêter. Bornes recalculées à chaque pas (pas de cumul).
fn parcourir_grille(
    o: P2,
    d: P2,
    t_max: f64,
    origine: P2,
    pas: f64,
    n: (u32, u32),
    mut visiter: impl FnMut(u32, u32, f64) -> bool,
) {
    if n.0 == 0 || n.1 == 0 {
        return;
    }
    let nb = [i64::from(n.0), i64::from(n.1)];
    let fin = [origine[0] + pas * n.0 as f64, origine[1] + pas * n.1 as f64];
    let (mut t0, mut t1) = (0.0f64, t_max);
    for k in 0..2 {
        if d[k] == 0.0 {
            if !(origine[k]..=fin[k]).contains(&o[k]) {
                return;
            }
        } else {
            let (ta, tb) = ((origine[k] - o[k]) / d[k], (fin[k] - o[k]) / d[k]);
            t0 = t0.max(ta.min(tb));
            t1 = t1.min(ta.max(tb));
        }
    }
    if t0 > t1 {
        return;
    }
    let p = [o[0] + d[0] * t0, o[1] + d[1] * t0];
    let mut c = [
        i64::from(indice(p[0], origine[0], pas, n.0)),
        i64::from(indice(p[1], origine[1], pas, n.1)),
    ];
    let sens = |v: f64| -> i64 {
        if v > 0.0 {
            1
        } else if v < 0.0 {
            -1
        } else {
            0
        }
    };
    let pas_c = [sens(d[0]), sens(d[1])];
    let suivant = |c: [i64; 2], k: usize| -> f64 {
        if pas_c[k] == 0 {
            return f64::INFINITY;
        }
        let bord = if pas_c[k] > 0 { c[k] + 1 } else { c[k] };
        (origine[k] + bord as f64 * pas - o[k]) / d[k]
    };
    let mut t_entree = t0;
    for _ in 0..(nb[0] + nb[1] + 2) {
        if !visiter(c[0] as u32, c[1] as u32, t_entree) {
            return;
        }
        let (tx, tz) = (suivant(c, 0), suivant(c, 1));
        let k = if tx <= tz { 0 } else { 1 };
        let tk = tx.min(tz);
        if tk > t1 {
            return;
        }
        t_entree = t_entree.max(tk);
        c[k] += pas_c[k];
        if !(0..nb[k]).contains(&c[k]) {
            return;
        }
    }
}

/// Le bâtiment prend-il la forme de son modèle (sinon : son bloc, empreinte × hauteur) ? Règle commune au dessin
/// (`rendu::bati`, par [`crate::Monde::en_modele`]) et à cet index : ce qui est dessiné a une collision, et ce qui a
/// une collision est dessiné. Sans bibliothèque de modèles (`avec_modeles` faux), un bâtiment modélisé est un bloc
/// plein, dessiné et rangé dans l'index : aucun intérieur n'est chargé, il n'y a rien à visiter. E-42 : une fiche
/// de `fiches_en_bloc` (modèle sans `-col` fixe, [`a_col_fixe`]) n'est jamais dessinée en modèle : son bâtiment
/// est un bloc plein, dessiné et rangé dans l'index (sinon on traverserait le modèle dessiné).
pub(crate) fn en_modele(b: &Batiment, avec_modeles: bool, fiches_en_bloc: &BTreeSet<String>) -> bool {
    avec_modeles
        && b.modele
            .as_ref()
            .is_some_and(|m| !fiches_en_bloc.contains(&m.fiche))
}

/// Le modèle a-t-il au moins un maillage `-col` fixe (pas une porte ni un volet) non vide ? Sans lui, le bâtiment
/// est un bloc plein (E-42, [`en_modele`]).
pub(crate) fn a_col_fixe(cols: &[MaillageCol]) -> bool {
    cols.iter().any(|col| !col.ouvrant && !col.triangles.is_empty())
}

impl Collisions {
    /// Construit l'index sans couloirs de rampe ([`Collisions::construire_avec_couloirs`]).
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn construire(
        terrain: &Relief,
        cote_bloc: f64,
        nb_blocs: (u32, u32),
        grottes: &BTreeMap<Id, GeoGrotte>,
        batiments: &BTreeMap<Id, Batiment>,
        assises: &BTreeMap<Id, Assise>,
        modeles: Option<&Modeles>,
        limites: &Limites,
    ) -> Result<Collisions, String> {
        Self::construire_avec_couloirs(
            terrain,
            cote_bloc,
            nb_blocs,
            grottes,
            batiments,
            assises,
            &BTreeMap::new(),
            modeles,
            limites,
        )
    }

    /// Construit l'index. `cote_bloc` : côté d'un bloc (m) ; `nb_blocs` : blocs de la grille (x, z) ; `assises` :
    /// bâtiments avec fondation (`Derive::assises`), posés à leur `y0`, jupe comprise pour un bâtiment modélisé ;
    /// `couloirs` : couloirs creusés des rampes côté amont (`Derive::couloirs`, F4 b).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn construire_avec_couloirs(
        terrain: &Relief,
        cote_bloc: f64,
        nb_blocs: (u32, u32),
        grottes: &BTreeMap<Id, GeoGrotte>,
        batiments: &BTreeMap<Id, Batiment>,
        assises: &BTreeMap<Id, Assise>,
        couloirs: &BTreeMap<Id, Vec<CouloirRampe>>,
        modeles: Option<&Modeles>,
        limites: &Limites,
    ) -> Result<Collisions, String> {
        let par_bloc = ((cote_bloc / CELLULE_COLLISION_M).round().max(1.0)) as u32;
        let mut c = Collisions {
            origine: terrain.origine,
            cellule: cote_bloc / f64::from(par_bloc),
            par_bloc,
            cellules: (nb_blocs.0 * par_bloc, nb_blocs.1 * par_bloc),
            ..Collisions::default()
        };
        // Triangles, dans l'ordre fixe des sources.
        let mut triangles = Vec::new();
        let mut aj = Ajout {
            triangles: &mut triangles,
            max: limites.triangles_total,
        };
        let mut examines = 0;
        for (id, g) in grottes {
            triangles_grotte(*id, g, &mut aj).map_err(|e| format!("grotte {id} : {e}"))?;
            if g.genre == GenreSouterrain::Tunnel {
                if let Some(rect) = g.englobant(g.demi_largeur) {
                    c.tunnels.push((rect, g.clone()));
                }
                continue;
            }
            perces_grotte(g, terrain, &mut c.perces, &mut examines, limites)
                .map_err(|e| format!("grotte {id} : {e}"))?;
        }
        for (id, b) in batiments {
            let err = |e: String| format!("bâtiment {id} : {e}");
            let assise = assises.get(id);
            let (pose, fiche) = match (&b.modele, modeles) {
                (Some(m), Some(mods)) => (m, mods.fiche(&m.fiche)),
                // Bloc : bâtiment sans modèle, ou modèle dans un monde sans bibliothèque (le rendu dessine alors son
                // bloc). Mêmes cas que `en_modele`, que le test `dessine_si_et_seulement_si_collision` vérifie.
                _ => {
                    triangles_bati(*id, b, assise, terrain, &mut aj).map_err(err)?;
                    continue;
                }
            };
            let (fiche, modele) = fiche.ok_or_else(|| err(format!("fiche {:?} non chargée", pose.fiche)))?;
            let pose = Pose::de(pose, fiche, b, assise, terrain);
            let source = SourceSol::Batiment(*id);
            if !a_col_fixe(&modele.cols) {
                // Modèle sans `-col` fixe : le bloc plutôt que rien (on ne traverse pas les murs) ; le rendu dessine
                // aussi ce bloc, pas le modèle (E-42, `en_modele`). Pas de portes : le bloc est plein.
                triangles_bati(*id, b, assise, terrain, &mut aj).map_err(err)?;
                c.modeles_en_bloc.push(*id);
                continue;
            }
            // Portes : une boîte chacune, hors de l'index fixe. Identifiant `<bâtiment>/<nœud>`, `#<indice>` en plus
            // pour un nom déjà pris dans ce modèle.
            if c.portes.len() + modele.portes.len() > limites.portes {
                return Err(err(format!("plus de {} portes", limites.portes)));
            }
            let portes_du_batiment = c.portes.len();
            c.portes.extend(poser_portes(&pose, &modele.portes, *id));
            // Panneaux cassables (`modele.panneaux` est vide sans `Options::panneaux_cassables`) : une boîte chacun,
            // hors de l'index fixe. Au-delà du plafond du monde, le panneau est refusé : ses maillages restent des
            // murs de l'index. Une erreur de contenu ne fait jamais un trou.
            let mut gardes = modele
                .panneaux
                .len()
                .min(PANNEAUX_PAR_MONDE_MAX.saturating_sub(c.panneaux.len()));
            if gardes < modele.panneaux.len() && c.avis_panneaux.len() < AVIS_PANNEAUX_MONDE_MAX {
                c.avis_panneaux.push(format!(
                    "bâtiment {id} : {} panneaux cassables refusés (plus de {PANNEAUX_PAR_MONDE_MAX} dans le \
                     monde) ; ils restent des murs",
                    modele.panneaux.len() - gardes
                ));
            }
            let mut hors_index = vec![false; if gardes > 0 { modele.cols.len() } else { 0 }];
            for p in &modele.panneaux[..gardes] {
                for &k in &p.cols {
                    if let Some(h) = hors_index.get_mut(k) {
                        *h = true;
                    }
                }
            }
            // Étape 9a de la destruction : un maillage sort de l'index seulement pour un panneau gardé, et le reste
            // du modèle garde ses murs. Le lecteur refuse déjà les panneaux d'un modèle sans autre `-col` fixe
            // (`glb::lire_modele_panneaux`). Garde pour un modèle construit autrement : si aucun mur fixe ne reste
            // dans l'index, tous ses panneaux sont refusés et ses maillages restent des murs.
            if gardes > 0
                && !modele
                    .cols
                    .iter()
                    .zip(&hors_index)
                    .any(|(col, hors)| !hors && !col.ouvrant && !col.triangles.is_empty())
            {
                if c.avis_panneaux.len() < AVIS_PANNEAUX_MONDE_MAX {
                    c.avis_panneaux.push(format!(
                        "bâtiment {id} : {gardes} panneaux cassables refusés (aucun autre mur fixe dans le modèle) ; \
                         ils restent des murs"
                    ));
                }
                gardes = 0;
                hors_index.clear();
            }
            for p in &modele.panneaux[..gardes] {
                c.panneaux.push(pose.panneau(p, *id));
            }
            for (k, col) in modele.cols.iter().enumerate() {
                // Ouvrants (portes animables ou nommées) : jamais des murs. Les animables ont leur boîte ; les autres
                // restent traversables (aucun geste ne les ouvre). Maillages d'un panneau gardé : sa boîte les
                // remplace, hors de l'index.
                if col.ouvrant || hors_index.get(k).is_some_and(|h| *h) {
                    continue;
                }
                let debut = aj.triangles.len();
                for s in &col.triangles {
                    aj.triangle(pose.triangle(s), Vers::Garder, source, NatureSol::Beton)
                        .map_err(err)?;
                }
                if cavite(col) {
                    perces_cavite(
                        &aj.triangles[debut..],
                        terrain,
                        &mut c.perces,
                        &mut examines,
                        limites,
                    )
                    .map_err(err)?;
                }
            }
            if let Some(a) = assise {
                let portes = &c.portes[portes_du_batiment..];
                let couloirs = couloirs.get(id).map_or(&[][..], Vec::as_slice);
                triangles_fondation(
                    a,
                    b.fondation.as_ref(),
                    portes,
                    &fiche.portes_exterieures,
                    couloirs,
                    terrain,
                    source,
                    &mut aj,
                )
                .map_err(err)?;
            }
        }
        c.nb_triangles = triangles.len();
        // Ordre fixe, le même chez le serveur et le client : le jeu fait du rang un numéro réseau.
        c.portes.sort_by(|a, b| a.id.cmp(&b.id));
        c.panneaux.sort_by_key(|p| (p.batiment, p.indice_noeud));
        // Répartition par bloc (numéros croissants), grands triangles à part.
        let mut par_bloc_num: BTreeMap<BlocId, Vec<u32>> = BTreeMap::new();
        for t in &triangles {
            let ([gx0, gz0], [gx1, gz1]) = c.plage_cellules(&t.sommets);
            let (bx0, bx1, bz0, bz1) = (gx0 / par_bloc, gx1 / par_bloc, gz0 / par_bloc, gz1 / par_bloc);
            let nb = (bx1 - bx0 + 1) as usize * (bz1 - bz0 + 1) as usize;
            if nb > MAX_BLOCS_PAR_TRIANGLE {
                if c.grands.len() >= limites.grands_triangles {
                    return Err(format!(
                        "plus de {} grands triangles de collision",
                        limites.grands_triangles
                    ));
                }
                c.grands.push(t.clone());
                continue;
            }
            for z in bz0..=bz1 {
                for x in bx0..=bx1 {
                    par_bloc_num.entry(BlocId { x, z }).or_default().push(t.numero);
                }
            }
        }
        let mut entrees_total = 0usize;
        let pb = par_bloc as usize;
        for (bloc, numeros) in par_bloc_num {
            if numeros.len() > limites.triangles_par_bloc {
                return Err(format!(
                    "bloc ({}, {}) : plus de {} triangles de collision",
                    bloc.x, bloc.z, limites.triangles_par_bloc
                ));
            }
            let tris: Vec<TriangleCollision> =
                numeros.iter().map(|&k| triangles[k as usize].clone()).collect();
            // Cellules du bloc touchées par chaque triangle (emprise du triangle, bornée au bloc).
            let (cx0, cz0) = (bloc.x * par_bloc, bloc.z * par_bloc);
            let plages: Vec<[u32; 4]> = tris
                .iter()
                .map(|t| {
                    let ([gx0, gz0], [gx1, gz1]) = c.plage_cellules(&t.sommets);
                    [
                        gx0.max(cx0) - cx0,
                        gx1.min(cx0 + par_bloc - 1) - cx0,
                        gz0.max(cz0) - cz0,
                        gz1.min(cz0 + par_bloc - 1) - cz0,
                    ]
                })
                .collect();
            let mut comptes = vec![0u32; pb * pb + 1];
            for [x0, x1, z0, z1] in &plages {
                for z in *z0..=*z1 {
                    for x in *x0..=*x1 {
                        comptes[z as usize * pb + x as usize + 1] += 1;
                    }
                }
            }
            let mut cumul = 0u32;
            for v in &mut comptes {
                cumul += *v;
                *v = cumul;
            }
            let total = comptes[pb * pb] as usize;
            entrees_total += total;
            if entrees_total > limites.entrees_total {
                return Err(format!(
                    "plus de {} entrées dans l'index des collisions",
                    limites.entrees_total
                ));
            }
            let mut entrees = vec![0u32; total];
            let mut curseur = comptes.clone();
            for (i, [x0, x1, z0, z1]) in plages.iter().enumerate() {
                for z in *z0..=*z1 {
                    for x in *x0..=*x1 {
                        let k = z as usize * pb + x as usize;
                        entrees[curseur[k] as usize] = i as u32;
                        curseur[k] += 1;
                    }
                }
            }
            c.blocs.insert(
                bloc,
                CollisionsBloc {
                    triangles: tris,
                    debuts: comptes,
                    entrees,
                },
            );
        }
        Ok(c)
    }

    /// Cellules (globales) couvertes par l'emprise `(x, z)` d'un triangle, bornées à la grille.
    fn plage_cellules(&self, s: &[[f64; 3]; 3]) -> ([u32; 2], [u32; 2]) {
        let lo = [
            s[0][0].min(s[1][0]).min(s[2][0]),
            s[0][2].min(s[1][2]).min(s[2][2]),
        ];
        let hi = [
            s[0][0].max(s[1][0]).max(s[2][0]),
            s[0][2].max(s[1][2]).max(s[2][2]),
        ];
        (
            [
                indice(lo[0], self.origine[0], self.cellule, self.cellules.0),
                indice(lo[1], self.origine[1], self.cellule, self.cellules.1),
            ],
            [
                indice(hi[0], self.origine[0], self.cellule, self.cellules.0),
                indice(hi[1], self.origine[1], self.cellule, self.cellules.1),
            ],
        )
    }

    /// Triangles de la cellule globale `(gx, gz)`.
    fn triangles_cellule(&self, gx: u32, gz: u32) -> impl Iterator<Item = &TriangleCollision> {
        let bloc = BlocId {
            x: gx / self.par_bloc,
            z: gz / self.par_bloc,
        };
        let k = ((gz % self.par_bloc) * self.par_bloc + gx % self.par_bloc) as usize;
        self.blocs.get(&bloc).into_iter().flat_map(move |b| b.cellule(k))
    }

    pub(crate) fn bloc(&self, b: BlocId) -> Option<&CollisionsBloc> {
        self.blocs.get(&b)
    }

    pub(crate) fn grands(&self) -> &[TriangleCollision] {
        &self.grands
    }

    pub(crate) fn nb_triangles(&self) -> usize {
        self.nb_triangles
    }

    pub(crate) fn portes(&self) -> &[PorteCollision] {
        &self.portes
    }

    pub(crate) fn panneaux(&self) -> &[PanneauCollision] {
        &self.panneaux
    }

    pub(crate) fn avis_panneaux(&self) -> &[String] {
        &self.avis_panneaux
    }

    pub(crate) fn modeles_en_bloc(&self) -> &[Id] {
        &self.modeles_en_bloc
    }

    /// Mémoire de l'index (octets, estimation : triangles, entrées, débuts de cellules, grands triangles, terrain
    /// percé, portes), pour les mesures.
    pub(crate) fn octets(&self) -> usize {
        let t = std::mem::size_of::<TriangleCollision>();
        let blocs: usize = self
            .blocs
            .values()
            .map(|b| b.triangles.len() * t + (b.entrees.len() + b.debuts.len()) * 4)
            .sum();
        let portes: usize = self
            .portes
            .iter()
            .map(|p| std::mem::size_of::<PorteCollision>() + p.id.len() + p.noeud.len())
            .sum();
        let panneaux: usize = self
            .panneaux
            .iter()
            .map(|p| std::mem::size_of::<PanneauCollision>() + p.noeud.len())
            .sum();
        blocs
            + self.grands.len() * t
            + self.perces.len() * std::mem::size_of::<CleTerrain>()
            + portes
            + panneaux
    }

    /// Le terrain est-il percé par une grotte sous `p` ?
    pub(crate) fn troue(&self, terrain: &Relief, p: P2) -> bool {
        (!self.perces.is_empty() && self.perces.contains(&cle_terrain(terrain, p)))
            || (!self.tunnels.is_empty() && self.dans_tunnel(p, terrain.hauteur_maillage(p)))
    }

    fn dans_tunnel(&self, p: P2, h: f64) -> bool {
        self.tunnels.iter().any(|([min, max], g)| {
            p[0] >= min[0] && p[0] <= max[0] && p[1] >= min[1] && p[1] <= max[1] && g.perce(p, h, 0.0)
        })
    }

    /// Premier sol sous `p`, entre `p.y − descente_max` et `p.y` : `(y, normale, source, nature)` ; nature `None`
    /// pour le terrain (le monde la donne). Égalité : le triangle de plus petit numéro, puis un triangle avant le
    /// terrain. L'appelant a vérifié que `p` est dans la carte et que les nombres sont finis.
    pub(crate) fn sol_sous(
        &self,
        terrain: &Relief,
        p: [f64; 3],
        descente_max: f64,
    ) -> Option<(f64, [f64; 3], SourceSol, Option<NatureSol>)> {
        let p2 = [p[0], p[2]];
        let y_min = p[1] - descente_max;
        let mut meilleur: Option<(f64, &TriangleCollision)> = None;
        let gx = indice(p2[0], self.origine[0], self.cellule, self.cellules.0);
        let gz = indice(p2[1], self.origine[1], self.cellule, self.cellules.1);
        for t in self.triangles_cellule(gx, gz).chain(self.grands.iter()) {
            if t.role != Role::Sol {
                continue;
            }
            let Some(y) = hauteur_sur(t, p2) else { continue };
            if (y_min..=p[1]).contains(&y)
                && meilleur.is_none_or(|(ym, tm)| y > ym || (y == ym && t.numero < tm.numero))
            {
                meilleur = Some((y, t));
            }
        }
        let mut resultat = meilleur.map(|(y, t)| (y, t.normale, t.source, Some(t.nature)));
        if !self.troue(terrain, p2) {
            let y = terrain.hauteur_maillage(p2);
            if (y_min..=p[1]).contains(&y) && resultat.is_none_or(|(ym, ..)| y > ym) {
                let n = normale_triangle(sommets_terrain(terrain, cle_terrain(terrain, p2)))
                    .unwrap_or([0.0, 1.0, 0.0]);
                resultat = Some((y, n, SourceSol::Terrain, None));
            }
        }
        resultat
    }

    /// Premier point touché par `o + t·d`, `t` dans [0 ; `t_max`] (rôles de `filtre`). Égalité : le plus petit numéro
    /// de triangle, puis le terrain. L'appelant a vérifié les nombres (finis, `d` non nul, `t_max ≥ 0`).
    pub(crate) fn rayon(
        &self,
        terrain: &Relief,
        o: [f64; 3],
        d: [f64; 3],
        t_max: f64,
        filtre: Roles,
    ) -> Option<Impact> {
        let mut meilleur: Option<(f64, u32, Impact)> = None;
        let tester = |t: &TriangleCollision, meilleur: &mut Option<(f64, u32, Impact)>| {
            if !filtre.contient(t.role) {
                return;
            }
            if let Some(s) = intersection(o, d, &t.sommets).filter(|s| *s <= t_max) {
                meilleur_impact(meilleur, s, t.numero, || Impact {
                    t: s,
                    point: [o[0] + d[0] * s, o[1] + d[1] * s, o[2] + d[2] * s],
                    normale: t.normale,
                    role: t.role,
                    source: t.source,
                    nature: t.nature,
                });
            }
        };
        for t in &self.grands {
            tester(t, &mut meilleur);
        }
        let (o2, d2) = ([o[0], o[2]], [d[0], d[2]]);
        parcourir_grille(
            o2,
            d2,
            t_max,
            self.origine,
            self.cellule,
            self.cellules,
            |gx, gz, t_entree| {
                if meilleur.is_some_and(|(s, ..)| s < t_entree) {
                    return false;
                }
                for t in self.triangles_cellule(gx, gz) {
                    tester(t, &mut meilleur);
                }
                true
            },
        );
        // Terrain : les deux triangles de chaque case traversée, sauf ceux percés par une grotte. Numéro u32::MAX :
        // à distance égale, un triangle de l'index passe avant.
        if terrain.nx >= 2 && terrain.nz >= 2 {
            let n = ((terrain.nx - 1) as u32, (terrain.nz - 1) as u32);
            parcourir_grille(
                o2,
                d2,
                t_max,
                terrain.origine,
                terrain.resolution,
                n,
                |x, z, t_entree| {
                    if meilleur.is_some_and(|(s, ..)| s < t_entree) {
                        return false;
                    }
                    for moitie in [false, true] {
                        let cle = (x, z, moitie);
                        if self.perces.contains(&cle) {
                            continue;
                        }
                        let s = sommets_terrain(terrain, cle);
                        let Some(nt) = normale_triangle(s) else { continue };
                        let role = Role::depuis_normale(nt);
                        if !(filtre.terrain_entier() || filtre.contient(role)) {
                            continue;
                        }
                        if let Some(t) = intersection(o, d, &s).filter(|t| *t <= t_max) {
                            if self.dans_tunnel([o[0] + d[0] * t, o[2] + d[2] * t], o[1] + d[1] * t) {
                                continue;
                            }
                            meilleur_impact(&mut meilleur, t, u32::MAX, || Impact {
                                t,
                                point: [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t],
                                normale: nt,
                                role,
                                source: SourceSol::Terrain,
                                // Le monde la remplace (`Monde::rayon`) : peinture, routes, eau.
                                nature: NatureSol::Inconnu,
                            });
                        }
                    }
                    true
                },
            );
        }
        meilleur.map(|(.., i)| i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fondations::{escaliers, jupe, rampes};
    use mcf_carte::paysage::Grotte;
    use mcf_carte::{Famille, Origine};

    /// Terrain 33 × 33 (pas de 4 m, origine (−64, −64)) : pente douce + bosses, valeurs exactes en `f32`.
    fn terrain() -> Relief {
        let (nx, nz) = (33usize, 33usize);
        let h = (0..nx * nz)
            .map(|i| {
                let (x, z) = ((i % nx) as f32, (i / nx) as f32);
                10.0 + x * 0.25 + ((i * 7) % 13) as f32 * 0.125 - z * 0.125
            })
            .collect();
        Relief {
            nx,
            nz,
            resolution: 4.0,
            origine: [-64.0, -64.0],
            h,
        }
    }

    fn grotte_test() -> GeoGrotte {
        let t = terrain();
        let points = vec![[-40.0, 4.0], [-10.0, 6.0], [10.0, 30.0], [40.0, 34.0]];
        // Entrée au niveau du terrain, puis descente : le terrain est percé à l'entrée seulement.
        let s0 = t.hauteur(points[0]) - 1.0;
        Grotte {
            nom: String::new(),
            genre: GenreSouterrain::Grotte,
            sols: vec![s0, s0 - 3.0, s0 - 9.0, s0 - 10.0],
            points,
            largeur_m: 6.0,
            hauteur_m: 4.5,
        }
        .geo()
    }

    fn bati(empreinte: Vec<P2>, niveaux: u32, decalage: f64) -> Batiment {
        Batiment {
            empreinte,
            niveaux,
            hauteur_niveau_m: 3.0,
            famille: Famille::Residentiel,
            origine: Origine::Manuel,
            verrou: false,
            affectation: None,
            modele: None,
            decalage_y_m: decalage,
            fondation: None,
        }
    }

    fn index() -> (Relief, Collisions) {
        let t = terrain();
        let mut grottes = BTreeMap::new();
        grottes.insert(Id(7), grotte_test());
        let mut batiments = BTreeMap::new();
        // Carré, L concave (sens horaire), long bâtiment à cheval sur quatre blocs.
        batiments.insert(
            Id(11),
            bati(
                vec![[20.0, -40.0], [36.0, -40.0], [36.0, -24.0], [20.0, -24.0]],
                3,
                0.0,
            ),
        );
        batiments.insert(
            Id(12),
            bati(
                vec![
                    [-50.0, -50.0],
                    [-50.0, -30.0],
                    [-42.0, -30.0],
                    [-42.0, -42.0],
                    [-30.0, -42.0],
                    [-30.0, -50.0],
                ],
                2,
                1.5,
            ),
        );
        batiments.insert(
            Id(13),
            bati(
                vec![[-6.0, -60.0], [6.0, -60.0], [6.0, -8.0], [-6.0, -8.0]],
                5,
                -2.0,
            ),
        );
        // Blocs de 32 m (8 échantillons × 4 m) : 4 × 4 blocs, deux cellules de 16 m par côté.
        let c = Collisions::construire(
            &t,
            32.0,
            (4, 4),
            &grottes,
            &batiments,
            &BTreeMap::new(),
            None,
            &Limites::default(),
        )
        .expect("index");
        (t, c)
    }

    #[test]
    fn toit_puis_terrain_premier_sol_sous_le_point() {
        let (t, c) = index();
        let p = [28.0, 500.0, -32.0];
        let (y, n, s, nature) = c.sol_sous(&t, p, 1000.0).expect("toit");
        assert_eq!(s, SourceSol::Batiment(Id(11)));
        assert_eq!(nature, Some(NatureSol::Beton));
        assert_eq!(n, [0.0, 1.0, 0.0]);
        // Sous le toit (dans le bloc plein) : le terrain.
        let (yt, _, st, _) = c.sol_sous(&t, [28.0, y - 0.5, -32.0], 1000.0).expect("terrain");
        assert_eq!(st, SourceSol::Terrain);
        assert_eq!(yt, t.hauteur_maillage([28.0, -32.0]));
        // Descente trop courte : rien.
        assert!(c.sol_sous(&t, [28.0, y + 2.0, -32.0], 1.0).is_none());
    }

    #[test]
    fn grotte_perce_le_terrain_a_l_entree_et_porte_le_pieton() {
        let (t, c) = index();
        let g = grotte_test();
        assert!(
            g.axe[..4].iter().any(|p| c.troue(&t, *p)),
            "le terrain est percé à l'entrée"
        );
        // Plus loin, la grotte passe sous le terrain : non percé, deux sols empilés.
        let loin = g.axe[g.axe.len() / 2];
        assert!(!c.troue(&t, loin));
        let sol_grotte = g.sols[g.axe.len() / 2];
        let (y, _, s, nature) = c
            .sol_sous(&t, [loin[0], sol_grotte + 1.0, loin[1]], 5.0)
            .expect("sol de la grotte");
        assert_eq!(s, SourceSol::Grotte(Id(7)));
        assert_eq!(nature, Some(NatureSol::Terre));
        assert!((y - sol_grotte).abs() < 0.05, "{y} contre {sol_grotte}");
        let (_, _, s, _) = c
            .sol_sous(&t, [loin[0], 500.0, loin[1]], 1000.0)
            .expect("terrain au-dessus");
        assert_eq!(s, SourceSol::Terrain);
    }

    #[test]
    fn rayon_horizontal_arrete_par_un_mur_et_filtre_des_roles() {
        let (t, c) = index();
        let y = t.hauteur([28.0, -32.0]) + 3.0;
        let i = c
            .rayon(&t, [10.0, y, -32.0], [1.0, 0.0, 0.0], 100.0, Roles::TOUS)
            .expect("mur");
        assert_eq!(i.source, SourceSol::Batiment(Id(11)));
        assert_eq!(i.role, Role::Paroi);
        assert!((i.t - 10.0).abs() < 1e-9 && (i.point[0] - 20.0).abs() < 1e-9);
        assert_eq!(i.normale, [-1.0, 0.0, 0.0], "normale vers l'extérieur");
        // Roues : le mur ne compte pas ; le rayon horizontal finit dans le terrain qui monte, ou rien.
        let roue = c.rayon(&t, [10.0, y, -32.0], [1.0, 0.0, 0.0], 100.0, Roles::SOL);
        assert!(roue.is_none_or(|i| i.source == SourceSol::Terrain));
        // Rayon vertical vers le bas sur le toit.
        let i = c
            .rayon(&t, [28.0, 500.0, -32.0], [0.0, -1.0, 0.0], 1000.0, Roles::SOL)
            .expect("toit");
        assert_eq!(i.source, SourceSol::Batiment(Id(11)));
        assert_eq!(i.role, Role::Sol);
    }

    #[test]
    fn grand_batiment_reparti_dans_les_blocs_et_bati_concave_oriente() {
        let (_, c) = index();
        // Bâtiment 13 : de z = −60 à −8, x de −6 à 6 → blocs x 1..=2, z 0..=1.
        let n: usize = c
            .blocs
            .values()
            .map(|b| {
                b.triangles()
                    .iter()
                    .filter(|t| t.source == SourceSol::Batiment(Id(13)))
                    .count()
            })
            .sum();
        assert!(n > 10);
        assert!(c.grands().is_empty());
        for b in c.blocs.values() {
            assert!(
                b.triangles().windows(2).all(|w| w[0].numero < w[1].numero),
                "ordre fixe"
            );
        }
        // L concave : chaque mur regarde vers l'extérieur (le milieu du mur décalé selon la normale sort du L).
        for b in c.blocs.values() {
            for t in b
                .triangles()
                .iter()
                .filter(|t| t.source == SourceSol::Batiment(Id(12)) && t.role == Role::Paroi)
            {
                let m = [
                    (t.sommets[0][0] + t.sommets[1][0] + t.sommets[2][0]) / 3.0 + t.normale[0] * 0.5,
                    (t.sommets[0][2] + t.sommets[1][2] + t.sommets[2][2]) / 3.0 + t.normale[2] * 0.5,
                ];
                let dans_l = (-50.0..=-42.0).contains(&m[0]) && (-50.0..=-30.0).contains(&m[1])
                    || (-50.0..=-30.0).contains(&m[0]) && (-50.0..=-42.0).contains(&m[1]);
                assert!(!dans_l, "mur tourné vers l'intérieur en {m:?}");
            }
        }
    }

    #[test]
    fn plafonds_refus_explicite() {
        let t = terrain();
        let mut batiments = BTreeMap::new();
        batiments.insert(
            Id(11),
            bati(
                vec![[20.0, -40.0], [36.0, -40.0], [36.0, -24.0], [20.0, -24.0]],
                3,
                0.0,
            ),
        );
        let l = Limites {
            triangles_total: 3,
            ..Limites::default()
        };
        let e = Collisions::construire(
            &t,
            32.0,
            (4, 4),
            &BTreeMap::new(),
            &batiments,
            &BTreeMap::new(),
            None,
            &l,
        )
        .expect_err("plafond");
        assert!(e.contains("plus de 3 triangles"), "{e}");
        let l = Limites {
            triangles_par_bloc: 2,
            ..Limites::default()
        };
        assert!(
            Collisions::construire(
                &t,
                32.0,
                (4, 4),
                &BTreeMap::new(),
                &batiments,
                &BTreeMap::new(),
                None,
                &l
            )
            .is_err()
        );
    }

    /// FNV-1a 64 bits : suffit pour comparer deux plateformes (pas de sécurité ici).
    struct Empreinte(u64);

    impl Empreinte {
        fn octets(&mut self, o: &[u8]) {
            for b in o {
                self.0 ^= u64::from(*b);
                self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        fn f(&mut self, v: f64) {
            self.octets(&v.to_bits().to_le_bytes());
        }
        fn v3(&mut self, v: [f64; 3]) {
            v.iter().for_each(|x| self.f(*x));
        }
        fn source(&mut self, s: SourceSol) {
            let (k, id) = match s {
                SourceSol::Terrain => (0u8, 0),
                SourceSol::Batiment(i) => (1, i.0),
                SourceSol::Decor(i) => (2, i.0),
                SourceSol::Grotte(i) => (3, i.0),
                SourceSol::Pont(i) => (4, i.0),
            };
            self.octets(&[k]);
            self.octets(&id.to_le_bytes());
        }
    }

    /// Valeur de référence (principe 3) : triangles de l'index, terrain percé, 10 000 `sol_sous` et 10 000 rayons
    /// sur des points tirés par un générateur entier (exacts en `f64`). La même valeur doit sortir sur le PC Windows
    /// et en CI Linux. Si elle change, c'est que la géométrie ou les calculs ont changé : vérifier pourquoi avant de
    /// remplacer la valeur.
    #[test]
    fn valeur_de_reference_identique_windows_linux() {
        let (t, c) = index();
        let mut e = Empreinte(0xcbf2_9ce4_8422_2325);
        for (b, cb) in &c.blocs {
            e.octets(&b.x.to_le_bytes());
            e.octets(&b.z.to_le_bytes());
            for tr in cb.triangles() {
                e.octets(&tr.numero.to_le_bytes());
                tr.sommets.iter().for_each(|s| e.v3(*s));
                e.v3(tr.normale);
                e.octets(&[tr.role as u8, tr.nature as u8]);
                e.source(tr.source);
            }
            for k in &cb.entrees {
                e.octets(&k.to_le_bytes());
            }
        }
        for (x, z, m) in &c.perces {
            e.octets(&x.to_le_bytes());
            e.octets(&z.to_le_bytes());
            e.octets(&[u8::from(*m)]);
        }
        let mut graine: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut tirer = |min: f64, max: f64| {
            graine = graine
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            min + (max - min) * ((graine >> 11) as f64 / (1u64 << 53) as f64)
        };
        let (mut sols, mut impacts) = (0, 0);
        for _ in 0..10_000 {
            let p = [tirer(-63.0, 63.0), tirer(-5.0, 40.0), tirer(-63.0, 63.0)];
            match c.sol_sous(&t, p, tirer(0.0, 30.0)) {
                Some((y, n, s, nature)) => {
                    sols += 1;
                    e.f(y);
                    e.v3(n);
                    e.source(s);
                    e.octets(&[nature.map_or(255, |x| x as u8)]);
                }
                None => e.octets(&[0xee]),
            }
            e.octets(&[u8::from(c.troue(&t, [p[0], p[2]]))]);
            let d = [tirer(-1.0, 1.0), tirer(-1.0, 0.3), tirer(-1.0, 1.0)];
            let l = scalaire(d, d).sqrt();
            let d = [d[0] / l, d[1] / l, d[2] / l];
            let filtre = if tirer(0.0, 1.0) < 0.5 {
                Roles::TOUS
            } else {
                Roles::SOL
            };
            match c.rayon(&t, p, d, 100.0, filtre) {
                Some(i) => {
                    impacts += 1;
                    e.f(i.t);
                    e.v3(i.point);
                    e.v3(i.normale);
                    e.octets(&[i.role as u8]);
                    e.source(i.source);
                }
                None => e.octets(&[0xdd]),
            }
        }
        // Les requêtes doivent toucher quelque chose assez souvent pour que la valeur ait un sens.
        assert!(sols > 2_000 && impacts > 2_000, "sols {sols}, impacts {impacts}");
        assert!(c.nb_triangles() > 200, "{} triangles", c.nb_triangles());
        assert!(!c.perces.is_empty());
        // Prise sur le PC Windows (2026-12-09) ; la CI Linux doit donner la même.
        const REFERENCE: u64 = 0x4757_d380_7873_9895;
        assert_eq!(
            e.0,
            REFERENCE,
            "valeur de référence : 0x{:016x} ({} triangles)",
            e.0,
            c.nb_triangles()
        );
    }

    // --- Étape b : bâtiments modélisés

    use std::sync::Arc;

    use crate::glb::ModeleGlb;

    fn fiche(id: &str, centre: P2) -> Fiche {
        Fiche {
            materiaux_enseigne: Vec::new(),
            id: id.into(),
            nom: id.into(),
            famille: Famille::Residentiel,
            fichier: format!("{id}.glb"),
            largeur_m: 10.0,
            profondeur_m: 10.0,
            hauteur_m: 3.0,
            centre_m: centre,
            portes_exterieures: Vec::new(),
        }
    }

    fn col(nom: &str, porte: Option<&str>, triangles: Vec<[[f64; 3]; 3]>) -> MaillageCol {
        MaillageCol {
            nom: nom.into(),
            ouvrant: crate::glb::ouvrant(nom),
            porte: porte.map(Into::into),
            triangles,
        }
    }

    /// Pièce de 10 × 10 m centrée en (cx, cz) du modèle, sol à `y_sol` (normale vers le haut), quatre murs de 3 m
    /// (normales vers l'intérieur : bâtiment visitable).
    fn piece(cx: f64, cz: f64, y_sol: f64) -> Vec<[[f64; 3]; 3]> {
        let (x0, x1, z0, z1, h) = (cx - 5.0, cx + 5.0, cz - 5.0, cz + 5.0, y_sol + 3.0);
        let quad = |a: [f64; 3], b: [f64; 3], c: [f64; 3], d: [f64; 3]| [[a, b, c], [a, c, d]];
        let mut t = Vec::new();
        t.extend(quad(
            [x0, y_sol, z0],
            [x0, y_sol, z1],
            [x1, y_sol, z1],
            [x1, y_sol, z0],
        ));
        t.extend(quad([x0, y_sol, z0], [x1, y_sol, z0], [x1, h, z0], [x0, h, z0]));
        t.extend(quad([x1, y_sol, z1], [x0, y_sol, z1], [x0, h, z1], [x1, h, z1]));
        t.extend(quad([x0, y_sol, z1], [x0, y_sol, z0], [x0, h, z0], [x0, h, z1]));
        t.extend(quad([x1, y_sol, z0], [x1, y_sol, z1], [x1, h, z1], [x1, h, z0]));
        t
    }

    fn modelise(empreinte: Vec<P2>, fiche: &str, cap: f64) -> Batiment {
        Batiment {
            modele: Some(ModelePose {
                enseigne: None,
                fiche: fiche.into(),
                cap_deg: cap,
                tangage_deg: 0.0,
                roulis_deg: 0.0,
            }),
            ..bati(empreinte, 1, 0.0)
        }
    }

    fn carre(cx: f64, cz: f64) -> Vec<P2> {
        vec![
            [cx - 5.0, cz - 5.0],
            [cx + 5.0, cz - 5.0],
            [cx + 5.0, cz + 5.0],
            [cx - 5.0, cz + 5.0],
        ]
    }

    fn index_modeles() -> (Relief, Collisions) {
        let t = terrain();
        let c = Collisions::construire(
            &t,
            32.0,
            (4, 4),
            &BTreeMap::new(),
            &batiments_modeles(),
            &BTreeMap::new(),
            Some(&modeles_test()),
            &Limites::default(),
        )
        .expect("index");
        (t, c)
    }

    /// Bibliothèque de [`index_modeles`] : « piece », « cave », « vide ».
    fn modeles_test() -> Modeles {
        let mut fiches = BTreeMap::new();
        // « piece » : centre d'encombrement décalé (2, 1) dans le modèle, une porte animable et une porte morte.
        let porte = vec![[[2.0, 0.0, -4.0], [3.0, 0.0, -4.0], [3.0, 2.0, -4.0]]];
        let mut modele = ModeleGlb::from(vec![
            col("Piece_Shell-col", None, piece(2.0, 1.0, 0.0)),
            col("Piece_Door_01-col", Some("Pivot_01"), porte.clone()),
            col("Piece_Door_02-col", None, porte),
        ]);
        // Pivot_01 : charnière verticale en (2, 0, −4), porte de 1 × 2 × 0,04 m le long de +X, ouverte à +90°.
        modele.portes.push(PorteGlb {
            noeud: "Pivot_01".into(),
            indice: 3,
            pivot: [2.0, 0.0, -4.0],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            mouvement: MouvementGlb::Rotation {
                axe: [0.0, 1.0, 0.0],
                angle_rad: std::f64::consts::FRAC_PI_2,
            },
            boite: [[0.0, 0.0, -0.02], [1.0, 2.0, 0.02]],
            depuis_col: true,
        });
        fiches.insert(
            "piece".to_string(),
            (fiche("piece", [2.0, 1.0]), Arc::new(modele)),
        );
        // « cave » : sous-sol 3 m sous le sol du modèle (cavité).
        fiches.insert(
            "cave".to_string(),
            (
                fiche("cave", [0.0, 0.0]),
                Arc::new(vec![col("Cave-col", None, piece(0.0, 0.0, -3.0))].into()),
            ),
        );
        // « vide » : une porte seulement, aucun `-col` fixe.
        fiches.insert(
            "vide".to_string(),
            (
                fiche("vide", [0.0, 0.0]),
                Arc::new(
                    vec![col(
                        "Door-col",
                        None,
                        vec![[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]],
                    )]
                    .into(),
                ),
            ),
        );
        Modeles::depuis(fiches)
    }

    /// Bâtiments de [`index_modeles`] : trois modélisés (« piece », « cave », « vide »). Ne pas en ajouter : la valeur
    /// de référence des modèles en dépend.
    fn batiments_modeles() -> BTreeMap<Id, Batiment> {
        let mut batiments = BTreeMap::new();
        batiments.insert(Id(20), modelise(carre(28.0, -32.0), "piece", 90.0));
        batiments.insert(Id(21), modelise(carre(-36.0, 30.0), "cave", 30.0));
        batiments.insert(Id(22), modelise(carre(30.0, 30.0), "vide", 0.0));
        batiments
    }

    /// Identifiants des bâtiments qui ont au moins un triangle dans l'index (blocs et grands triangles).
    fn batiments_dans_l_index(c: &Collisions) -> BTreeSet<Id> {
        c.blocs
            .values()
            .flat_map(|b| b.triangles())
            .chain(c.grands())
            .filter_map(|t| match t.source {
                SourceSol::Batiment(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    /// E-40 : ce qui est dessiné a une collision, et ce qui a une collision est dessiné, avec et sans bibliothèque
    /// de modèles. Le rendu (`rendu::bati::construire`) dessine le bloc de tout bâtiment d'au moins 3 points
    /// (`geometrie_bloc`) : avec fondu vers le modèle si `en_modele`, sinon seul et plein.
    #[test]
    fn dessine_si_et_seulement_si_collision() {
        let t = terrain();
        // Les trois bâtiments modélisés et un bloc sans modèle.
        let mut batiments = batiments_modeles();
        batiments.insert(Id(23), bati(carre(-30.0, -30.0), 2, 0.0));
        let modeles = modeles_test();
        let construire = |modeles: Option<&Modeles>| {
            Collisions::construire(
                &t,
                32.0,
                (4, 4),
                &BTreeMap::new(),
                &batiments,
                &BTreeMap::new(),
                modeles,
                &Limites::default(),
            )
            .expect("index")
        };
        let (avec, sans) = (construire(Some(&modeles)), construire(None));
        let en_bloc = modeles.fiches_en_bloc();
        for (c, avec_modeles) in [(&avec, true), (&sans, false)] {
            let mut dans_l_index = batiments_dans_l_index(c);
            for (id, b) in &batiments {
                let dessine = b.empreinte.len() >= 3;
                assert_eq!(
                    dessine,
                    dans_l_index.remove(id),
                    "bâtiment {id} (bibliothèque : {avec_modeles}, en modèle : {})",
                    en_modele(b, avec_modeles, &en_bloc)
                );
            }
            assert!(
                dans_l_index.is_empty(),
                "collision sans bâtiment : {dans_l_index:?}"
            );
        }
        // Avec bibliothèque : « vide » (porte seulement) est un bloc au rendu comme dans l'index (E-42).
        let en_modele_avec: Vec<Id> = batiments
            .iter()
            .filter(|(_, b)| en_modele(b, true, &en_bloc))
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(en_modele_avec, vec![Id(20), Id(21)]);
        assert_eq!(avec.modeles_en_bloc(), &[Id(22)]);
        // Sans bibliothèque : quatre blocs pleins (toit 2 + murs 8 triangles chacun), aucune porte, aucun modèle.
        assert!(batiments.values().all(|b| !en_modele(b, false, &BTreeSet::new())));
        assert_eq!(sans.nb_triangles(), 4 * 10);
        assert!(sans.portes().is_empty() && sans.modeles_en_bloc().is_empty());
        // Le joueur ne traverse plus le bloc dessiné de la « piece » : toit trouvé au-dessus, mur trouvé de côté.
        let (_, _, s, _) = sans.sol_sous(&t, [28.0, 100.0, -32.0], 200.0).expect("toit");
        assert_eq!(s, SourceSol::Batiment(Id(20)));
        // À 1,5 m au-dessus du sol sous le centre : entre le pied du bloc (≤ sol − 0,3 m sur ce relief) et son toit.
        let y = t.hauteur([28.0, -32.0]) + 1.5;
        let i = sans
            .rayon(&t, [20.0, y, -32.0], [1.0, 0.0, 0.0], 10.0, Roles::PAROI)
            .expect("mur du bloc");
        assert_eq!(i.source, SourceSol::Batiment(Id(20)));
        assert!((i.t - 3.0).abs() < 1e-9, "{i:?}");
    }

    /// F2 c : un bâtiment avec fondation est posé au `y0` de son assise, pas sur le terrain final ; un bâtiment
    /// modélisé reçoit en plus la jupe du rendu ([`jupe`]), parois vers l'extérieur.
    #[test]
    fn fondation_y0_de_l_assise_et_jupe() {
        let t = terrain();
        let batiments = batiments_modeles();
        let modeles = modeles_test();
        let b = &batiments[&Id(20)];
        // Dalle 2 m au-dessus de la pose sans fondation : la jupe descend partout jusque sous le terrain.
        let y0 = t.hauteur(b.centre()) + b.decalage_y_m + 2.0;
        let assise = Assise {
            y0,
            empreinte: b.empreinte.clone(),
        };
        let attendue = socle(&assise.empreinte, y0, None, |p| t.hauteur(p), &[]).expect("jupe");
        assert!(attendue.triangles() > 0);
        let assises = BTreeMap::from([(Id(20), assise)]);
        let construire = |m: Option<&Modeles>, a: &BTreeMap<Id, Assise>| {
            Collisions::construire(
                &t,
                32.0,
                (4, 4),
                &BTreeMap::new(),
                &batiments,
                a,
                m,
                &Limites::default(),
            )
            .expect("index")
        };
        let (sans, avec) = (
            construire(Some(&modeles), &BTreeMap::new()),
            construire(Some(&modeles), &assises),
        );
        assert_eq!(avec.nb_triangles(), sans.nb_triangles() + attendue.triangles());
        // Paroi de la jupe trouvée de côté, 1 m sous la dalle, à 5 cm hors de l'empreinte (x = 23 − 0,05 = 22,95).
        let i = avec
            .rayon(&t, [20.0, y0 - 1.0, -32.0], [1.0, 0.0, 0.0], 10.0, Roles::PAROI)
            .expect("jupe");
        assert_eq!(i.source, SourceSol::Batiment(Id(20)));
        assert!((i.t - 2.95).abs() < 1e-4, "{i:?}");
        // Sans bibliothèque : bloc plein, toit à y0 + hauteur (pas sur le terrain), sans jupe.
        let bloc = construire(None, &assises);
        let (y, _, s, _) = bloc.sol_sous(&t, [28.0, 100.0, -32.0], 200.0).expect("toit");
        assert_eq!(s, SourceSol::Batiment(Id(20)));
        assert!((y - (y0 + b.hauteur())).abs() < 1e-9, "{y}");
        assert_eq!(
            bloc.nb_triangles(),
            construire(None, &BTreeMap::new()).nb_triangles()
        );
    }

    /// F5 : un bâtiment modélisé avec un talus reçoit le talus du rendu ([`socle`]) à la place de la jupe, triangles
    /// tournés vers l'extérieur (le rayon horizontal touche la face inclinée avant l'endroit de la jupe).
    #[test]
    fn fondation_talus_comme_le_rendu() {
        let t = terrain();
        let mut batiments = batiments_modeles();
        let modeles = modeles_test();
        let b = batiments.get_mut(&Id(20)).expect("bâtiment");
        let talus = mcf_carte::Fondation {
            genre: mcf_carte::GenreFondation::Talus,
            pente_deg: Some(45.0),
            escaliers: false,
            rampes: false,
        };
        b.fondation = Some(talus);
        let y0 = t.hauteur(b.centre()) + b.decalage_y_m + 2.0;
        let assise = Assise {
            y0,
            empreinte: b.empreinte.clone(),
        };
        let attendu = socle(&assise.empreinte, y0, Some(&talus), |p| t.hauteur(p), &[]).expect("talus");
        assert!(attendu.triangles() > 0);
        assert_ne!(
            Some(attendu.clone()),
            jupe(&assise.empreinte, y0, |p| t.hauteur(p))
        );
        let assises = BTreeMap::from([(Id(20), assise)]);
        let construire = |a: &BTreeMap<Id, Assise>| {
            Collisions::construire(
                &t,
                32.0,
                (4, 4),
                &BTreeMap::new(),
                &batiments,
                a,
                Some(&modeles),
                &Limites::default(),
            )
            .expect("index")
        };
        let (sans, avec) = (construire(&BTreeMap::new()), construire(&assises));
        assert_eq!(avec.nb_triangles(), sans.nb_triangles() + attendu.triangles());
        // 0,5 m sous la dalle, la face inclinée à 45° (rôle sol : pente sous 50°) est à 0,5 m hors du contour :
        // x = 23 − 0,05 − 0,5 = 22,45.
        let i = avec
            .rayon(&t, [20.0, y0 - 0.5, -32.0], [1.0, 0.0, 0.0], 10.0, Roles::TOUS)
            .expect("talus");
        assert_eq!(i.source, SourceSol::Batiment(Id(20)));
        assert!((i.t - 2.45).abs() < 1e-3, "{i:?}");
    }

    /// F3 : un bâtiment modélisé avec fondation (escaliers demandés) reçoit l'escalier du rendu ([`escaliers`])
    /// devant sa porte en façade ; `escaliers: false` le retire.
    #[test]
    fn fondation_escalier_devant_la_porte() {
        let t = terrain();
        let mut batiments = batiments_modeles();
        let modeles = modeles_test();
        let b = batiments.get_mut(&Id(20)).expect("bâtiment");
        b.fondation = Some(mcf_carte::Fondation::JUPE);
        // Dalle 2 m au-dessus de la pose sans fondation : le seuil de la porte est 2 m au-dessus du terrain.
        let y0 = t.hauteur(b.centre()) + b.decalage_y_m + 2.0;
        let assise = Assise {
            y0,
            empreinte: b.empreinte.clone(),
        };
        let jupe_seule = socle(&assise.empreinte, y0, None, |p| t.hauteur(p), &[]).expect("jupe");
        let assises = BTreeMap::from([(Id(20), assise.clone())]);
        let construire = |batiments: &BTreeMap<Id, Batiment>, a: &BTreeMap<Id, Assise>| {
            Collisions::construire(
                &t,
                32.0,
                (4, 4),
                &BTreeMap::new(),
                batiments,
                a,
                Some(&modeles),
                &Limites::default(),
            )
            .expect("index")
        };
        let sans = construire(&batiments, &BTreeMap::new());
        let avec = construire(&batiments, &assises);
        let portes: Vec<&PorteCollision> = avec.portes().iter().filter(|p| p.batiment == Id(20)).collect();
        assert_eq!(portes.len(), 1);
        // L'éditeur obtient les mêmes portes sans construire de monde (F3 b).
        let b = &batiments[&Id(20)];
        let (fiche, modele) = modeles
            .fiche(&b.modele.as_ref().expect("modèle").fiche)
            .expect("fiche");
        let posees = portes_posees(Id(20), b, fiche, &modele.portes, Some(&assise), &t);
        assert_eq!(posees.iter().collect::<Vec<_>>(), portes);
        let e = escaliers(&assise.empreinte, y0, portes, |p| t.hauteur(p)).expect("escaliers");
        assert_eq!(e.marches.len(), 1, "un escalier devant la porte");
        assert!(
            (2..=crate::fondations::MARCHES_MAX).contains(&e.marches[0]),
            "{:?}",
            e.marches
        );
        assert_eq!(
            avec.nb_triangles(),
            sans.nb_triangles() + jupe_seule.triangles() + e.maillage.triangles()
        );
        // Escaliers refusés dans la fondation : la jupe seule.
        let b = batiments.get_mut(&Id(20)).expect("bâtiment");
        b.fondation = Some(mcf_carte::Fondation {
            escaliers: false,
            ..mcf_carte::Fondation::JUPE
        });
        let sans_escalier = construire(&batiments, &assises);
        assert_eq!(
            sans_escalier.nb_triangles(),
            sans.nb_triangles() + jupe_seule.triangles()
        );
    }

    /// F5 b : un bâtiment modélisé avec un talus et des escaliers reçoit le talus du rendu entaillé sous l'escalier
    /// ([`socle`] avec les passages de [`escaliers`]), puis l'escalier : mêmes triangles que le rendu.
    #[test]
    fn fondation_talus_entaille_sous_l_escalier() {
        let t = terrain();
        let mut batiments = batiments_modeles();
        let modeles = modeles_test();
        let b = batiments.get_mut(&Id(20)).expect("bâtiment");
        let talus = mcf_carte::Fondation {
            genre: mcf_carte::GenreFondation::Talus,
            pente_deg: Some(45.0),
            escaliers: true,
            rampes: false,
        };
        b.fondation = Some(talus);
        let y0 = t.hauteur(b.centre()) + b.decalage_y_m + 2.0;
        let assise = Assise {
            y0,
            empreinte: b.empreinte.clone(),
        };
        let assises = BTreeMap::from([(Id(20), assise.clone())]);
        let construire = |a: &BTreeMap<Id, Assise>| {
            Collisions::construire(
                &t,
                32.0,
                (4, 4),
                &BTreeMap::new(),
                &batiments,
                a,
                Some(&modeles),
                &Limites::default(),
            )
            .expect("index")
        };
        let sans = construire(&BTreeMap::new());
        let avec = construire(&assises);
        let portes: Vec<&PorteCollision> = avec.portes().iter().filter(|p| p.batiment == Id(20)).collect();
        assert_eq!(portes.len(), 1);
        let e =
            escaliers(&assise.empreinte, y0, portes.iter().copied(), |p| t.hauteur(p)).expect("escaliers");
        assert_eq!(e.passages.len(), 1, "un passage par escalier");
        let entier = socle(&assise.empreinte, y0, Some(&talus), |p| t.hauteur(p), &[]).expect("talus");
        let entaille =
            socle(&assise.empreinte, y0, Some(&talus), |p| t.hauteur(p), &e.passages).expect("talus");
        assert_ne!(entaille, entier, "talus entaillé sous l'escalier");
        assert_eq!(
            avec.nb_triangles(),
            sans.nb_triangles() + entaille.triangles() + e.maillage.triangles()
        );
    }

    /// F4 : la porte de « piece » devenue volet roulant reçoit la rampe du rendu ([`rampes`]), pas d'escalier ;
    /// `rampes: false` la retire.
    #[test]
    fn fondation_rampe_devant_le_garage() {
        let t = terrain();
        let mut batiments = batiments_modeles();
        let (f, m) = modeles_test().fiche("piece").expect("fiche").clone();
        let mut m = (*m).clone();
        m.portes[0].mouvement = MouvementGlb::Enroulement {
            axe: [1.0, 0.0, 0.0],
            echelle: 0.1,
        };
        let modeles = Modeles::depuis(BTreeMap::from([("piece".to_string(), (f, Arc::new(m)))]));
        batiments.retain(|id, _| *id == Id(20));
        let b = batiments.get_mut(&Id(20)).expect("bâtiment");
        b.fondation = Some(mcf_carte::Fondation::JUPE);
        // Dalle 2 m au-dessus de la pose sans fondation : seuil du garage au-dessus du terrain (côté aval).
        let y0 = t.hauteur(b.centre()) + b.decalage_y_m + 2.0;
        let assise = Assise {
            y0,
            empreinte: b.empreinte.clone(),
        };
        let jupe_seule = socle(&assise.empreinte, y0, None, |p| t.hauteur(p), &[]).expect("jupe");
        let assises = BTreeMap::from([(Id(20), assise.clone())]);
        let construire = |batiments: &BTreeMap<Id, Batiment>, a: &BTreeMap<Id, Assise>| {
            Collisions::construire(
                &t,
                32.0,
                (4, 4),
                &BTreeMap::new(),
                batiments,
                a,
                Some(&modeles),
                &Limites::default(),
            )
            .expect("index")
        };
        let sans = construire(&batiments, &BTreeMap::new());
        let avec = construire(&batiments, &assises);
        let portes: Vec<&PorteCollision> = avec.portes().iter().filter(|p| p.batiment == Id(20)).collect();
        assert_eq!(portes.len(), 1);
        assert!(crate::fondations::porte_de_garage(portes[0]));
        let e =
            escaliers(&assise.empreinte, y0, portes.iter().copied(), |p| t.hauteur(p)).expect("escaliers");
        assert!(e.marches.is_empty(), "un garage n'a pas d'escalier");
        let r = rampes(
            &assise.empreinte,
            y0,
            portes.iter().copied(),
            |p| t.hauteur(p),
            &[],
        )
        .expect("rampes");
        assert_eq!(r.rampes.len(), 1, "une rampe devant le garage");
        assert!(!r.rampes[0].amont && r.maillage.triangles() > 0, "{:?}", r.rampes);
        assert_eq!(
            avec.nb_triangles(),
            sans.nb_triangles() + jupe_seule.triangles() + r.maillage.triangles()
        );
        // Rampes refusées dans la fondation : la jupe seule.
        let b = batiments.get_mut(&Id(20)).expect("bâtiment");
        b.fondation = Some(mcf_carte::Fondation {
            rampes: false,
            ..mcf_carte::Fondation::JUPE
        });
        let sans_rampe = construire(&batiments, &assises);
        assert_eq!(
            sans_rampe.nb_triangles(),
            sans.nb_triangles() + jupe_seule.triangles()
        );
    }

    /// F4 b : garage côté amont. Les couloirs viennent du relief source (même pose que les collisions) ; le terrain
    /// final creusé, la rampe amont est rangée dans l'index comme le rendu la dessine (même géométrie). Sans couloir :
    /// rien ; `rampes: false` : aucun couloir.
    #[test]
    fn fondation_rampe_amont_creusee() {
        let t = terrain();
        let mut batiments = batiments_modeles();
        let (f, m) = modeles_test().fiche("piece").expect("fiche").clone();
        let mut m = (*m).clone();
        m.portes[0].mouvement = MouvementGlb::Enroulement {
            axe: [1.0, 0.0, 0.0],
            echelle: 0.1,
        };
        let modeles = Modeles::depuis(BTreeMap::from([("piece".to_string(), (f, Arc::new(m)))]));
        batiments.retain(|id, _| *id == Id(20));
        let b = batiments.get_mut(&Id(20)).expect("bâtiment");
        b.fondation = Some(mcf_carte::Fondation::JUPE);
        // Dalle 2,5 m sous la pose sans fondation : seuil du garage sous le terrain (côté amont), bosses comprises.
        let y0 = t.hauteur(b.centre()) + b.decalage_y_m - 2.5;
        let assise = Assise {
            y0,
            empreinte: b.empreinte.clone(),
        };
        let assises = BTreeMap::from([(Id(20), assise.clone())]);
        let couloirs = couloirs_batiments(&batiments, &assises, &modeles, &t);
        assert_eq!(couloirs.len(), 1, "un couloir pour le garage");
        assert_eq!(couloirs[&Id(20)].len(), 1);
        // Terrain final : relief source creusé par le couloir (comme `Carte::derive`).
        let mut tf = t.clone();
        mcf_carte::fondations::creuser_deblais(&mut tf, &BTreeMap::new(), &couloirs, None);
        assert!(tf.h.iter().zip(&t.h).any(|(a, b)| a < b), "couloir creusé");
        let construire = |couloirs: &BTreeMap<Id, Vec<CouloirRampe>>| {
            Collisions::construire_avec_couloirs(
                &tf,
                32.0,
                (4, 4),
                &BTreeMap::new(),
                &batiments,
                &assises,
                couloirs,
                Some(&modeles),
                &Limites::default(),
            )
            .expect("index")
        };
        let sans = construire(&BTreeMap::new());
        let avec = construire(&couloirs);
        let portes: Vec<&PorteCollision> = avec.portes().iter().filter(|p| p.batiment == Id(20)).collect();
        let r = rampes(
            &assise.empreinte,
            y0,
            portes.iter().copied(),
            |p| tf.hauteur(p),
            &couloirs[&Id(20)],
        )
        .expect("rampes");
        assert_eq!(r.rampes.len(), 1);
        assert!(r.rampes[0].amont && r.rampes[0].creusee, "{:?}", r.rampes);
        assert!(r.maillage.triangles() > 0);
        let r_sans = rampes(
            &assise.empreinte,
            y0,
            portes.iter().copied(),
            |p| tf.hauteur(p),
            &[],
        )
        .expect("rampes");
        assert_eq!(
            avec.nb_triangles(),
            sans.nb_triangles() - r_sans.maillage.triangles() + r.maillage.triangles(),
            "collisions = rendu"
        );
        // Rampes refusées dans la fondation : aucun couloir.
        let mut sans_rampes = batiments.clone();
        sans_rampes.get_mut(&Id(20)).expect("bâtiment").fondation = Some(mcf_carte::Fondation {
            rampes: false,
            ..mcf_carte::Fondation::JUPE
        });
        assert!(couloirs_batiments(&sans_rampes, &assises, &modeles, &t).is_empty());
        // Sans assise : aucun couloir.
        assert!(couloirs_batiments(&batiments, &BTreeMap::new(), &modeles, &t).is_empty());
    }

    /// E-42 : une fiche dont le modèle n'a aucun `-col` est un bloc plein (dessiné et rangé dans l'index) ; une fiche
    /// avec un `-col` fixe garde son modèle.
    #[test]
    fn fiche_sans_col_en_bloc() {
        let t = terrain();
        let mut fiches = BTreeMap::new();
        fiches.insert(
            "nu".to_string(),
            (fiche("nu", [0.0, 0.0]), Arc::new(ModeleGlb::default())),
        );
        fiches.insert(
            "cave".to_string(),
            (
                fiche("cave", [0.0, 0.0]),
                Arc::new(vec![col("Cave-col", None, piece(0.0, 0.0, -3.0))].into()),
            ),
        );
        let modeles = Modeles::depuis(fiches);
        let en_bloc = modeles.fiches_en_bloc();
        assert_eq!(en_bloc, BTreeSet::from(["nu".to_string()]));
        let mut batiments = BTreeMap::new();
        batiments.insert(Id(30), modelise(carre(28.0, -32.0), "nu", 0.0));
        batiments.insert(Id(31), modelise(carre(-36.0, 30.0), "cave", 0.0));
        assert!(
            !en_modele(&batiments[&Id(30)], true, &en_bloc),
            "sans -col : bloc"
        );
        assert!(
            en_modele(&batiments[&Id(31)], true, &en_bloc),
            "avec -col : modèle"
        );
        let c = Collisions::construire(
            &t,
            32.0,
            (4, 4),
            &BTreeMap::new(),
            &batiments,
            &BTreeMap::new(),
            Some(&modeles),
            &Limites::default(),
        )
        .expect("index");
        assert_eq!(c.modeles_en_bloc(), &[Id(30)]);
        // Le bloc dessiné a sa collision : toit trouvé au-dessus.
        let (_, _, s, _) = c.sol_sous(&t, [28.0, 100.0, -32.0], 200.0).expect("toit du bloc");
        assert_eq!(s, SourceSol::Batiment(Id(30)));
    }

    #[test]
    fn batiment_modelise_sol_murs_et_portes_a_part() {
        let (t, c) = index_modeles();
        // Le centre d'encombrement tombe sur le centre de l'empreinte, au sol sous ce centre.
        let sol = t.hauteur([28.0, -32.0]);
        let (y, n, s, nature) = c.sol_sous(&t, [28.0, sol + 1.5, -32.0], 3.0).expect("sol");
        assert_eq!(s, SourceSol::Batiment(Id(20)));
        assert_eq!(nature, Some(NatureSol::Beton));
        assert!((y - sol).abs() < 1e-9 && n[1] > 0.999, "{y} {sol} {n:?}");
        // Murs à 5 m du centre dans les quatre directions (la pièce est carrée, quel que soit le cap).
        for d in [
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
        ] {
            let i = c
                .rayon(&t, [28.0, sol + 1.0, -32.0], d, 20.0, Roles::PAROI)
                .expect("mur");
            assert_eq!(i.source, SourceSol::Batiment(Id(20)));
            assert!((i.t - 5.0).abs() < 1e-9 && i.role == Role::Paroi, "{d:?} {i:?}");
        }
        // Portes : hors de l'index, une boîte par porte animable, posée comme le bâtiment. La porte morte
        // (`Piece_Door_02-col`, sans nœud animable) n'a pas de boîte et n'est pas un mur : traversable.
        let portes: Vec<_> = c.portes().iter().filter(|o| o.batiment == Id(20)).collect();
        assert_eq!(portes.len(), 1);
        let p = portes[0];
        assert_eq!(p.id, "0000000000000014/Pivot_01");
        assert_eq!((p.noeud.as_str(), p.indice_noeud), ("Pivot_01", 3));
        let proche = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9);
        // Cap 90° : le point (2, 0, −4) du modèle, à (0, 0, −5) du centre d'encombrement, va à (−5, 0, 0) du centre ;
        // l'axe +X du modèle va vers −Z.
        let MouvementPorte::Rotation {
            pivot,
            axe,
            angle_ouvert_rad,
        } = p.mouvement
        else {
            panic!("rotation attendue : {:?}", p.mouvement)
        };
        assert!(proche(pivot, [23.0, sol, -32.0]), "{pivot:?}");
        assert!(proche(axe, [0.0, 1.0, 0.0]) && angle_ouvert_rad == std::f64::consts::FRAC_PI_2);
        assert!(proche(p.obb.centre, [23.0, sol + 1.0, -32.5]), "{:?}", p.obb);
        assert!(proche(p.obb.axes[0], [0.0, 0.0, -1.0]) && proche(p.obb.demi, [0.5, 1.0, 0.02]));
        // Ouverte : quart de tour autour de la charnière.
        let b = p.boite_a(1.0);
        assert!(
            proche(b.centre, [22.5, sol + 1.0, -32.0]) && proche(b.axes[0], [-1.0, 0.0, 0.0]),
            "{b:?}"
        );
        // Rayon vers la porte fermée depuis le centre de la pièce : touché sur sa face intérieure (x = 23,02).
        let (t_porte, n) = p
            .obb
            .rayon([28.0, sol + 1.0, -32.5], [-1.0, 0.0, 0.0], 10.0)
            .expect("porte touchée");
        assert!(
            (t_porte - 4.98).abs() < 1e-9 && proche(n, [1.0, 0.0, 0.0]),
            "{t_porte} {n:?}"
        );
        assert_eq!(c.modeles_en_bloc(), &[Id(22)]);
        // Le modèle sans `-col` fixe garde son bloc : toit plat trouvé au-dessus.
        let (_, _, s, _) = c.sol_sous(&t, [30.0, 100.0, 30.0], 200.0).expect("toit");
        assert_eq!(s, SourceSol::Batiment(Id(22)));
        // 10 triangles par pièce (sol + 4 murs) pour « piece » et « cave », 10 pour le bloc de « vide » (toit 2,
        // murs 8).
        assert_eq!(c.nb_triangles(), 10 + 10 + 10);
    }

    /// Étape 8 de la destruction (C-2026-12-19-F1) : les maillages d'un panneau cassable sortent de l'index, et sa
    /// boîte est listée à part. Le même modèle lu sans ses panneaux garde tous ses murs.
    #[test]
    fn panneaux_cassables_hors_de_l_index() {
        let t = terrain();
        // Pièce de 10 × 10 m, et une vitre au milieu : plan x = 0, z ∈ [−1, 1], y ∈ [0, 2].
        let vitre = vec![
            [[0.0, 0.0, -1.0], [0.0, 0.0, 1.0], [0.0, 2.0, 1.0]],
            [[0.0, 0.0, -1.0], [0.0, 2.0, 1.0], [0.0, 2.0, -1.0]],
        ];
        let sans = ModeleGlb::from(vec![
            col("Shell-col", None, piece(0.0, 0.0, 0.0)),
            col("Vitre-col", None, vitre),
        ]);
        let mut avec = sans.clone();
        avec.panneaux.push(PanneauGlb {
            noeud: "Vitre".into(),
            indice: 2,
            centre: [0.0, 1.0, 0.0],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            demi: [0.01, 1.0, 1.0],
            seuil_rupture_ns: 800.0,
            cols: vec![1],
        });
        let construire = |modele: &ModeleGlb, deux: bool| {
            let mut fiches = BTreeMap::new();
            fiches.insert(
                "vitrine".to_string(),
                (fiche("vitrine", [0.0, 0.0]), Arc::new(modele.clone())),
            );
            let mut batiments = BTreeMap::new();
            batiments.insert(Id(20), modelise(carre(28.0, -32.0), "vitrine", 90.0));
            if deux {
                batiments.insert(Id(9), modelise(carre(-36.0, 30.0), "vitrine", 0.0));
            }
            Collisions::construire(
                &t,
                32.0,
                (4, 4),
                &BTreeMap::new(),
                &batiments,
                &BTreeMap::new(),
                Some(&Modeles::depuis(fiches)),
                &Limites::default(),
            )
            .expect("index")
        };
        let sol = t.hauteur([28.0, -32.0]);
        // Cap 90° : l'axe +X du modèle va vers −Z. La vitre est dans le plan z = −32, x ∈ [27, 29].
        let (o, d) = ([28.0, sol + 1.0, -30.0], [0.0, 0.0, -1.0]);
        // Sans les panneaux : la vitre est un mur de l'index, touché à 2 m.
        let c = construire(&sans, false);
        assert_eq!((c.nb_triangles(), c.panneaux().len()), (12, 0));
        let i = c.rayon(&t, o, d, 20.0, Roles::PAROI).expect("vitre");
        assert!(
            (i.t - 2.0).abs() < 1e-9 && i.source == SourceSol::Batiment(Id(20)),
            "{i:?}"
        );
        // Avec le panneau : la vitre n'est plus dans l'index, le rayon va jusqu'au mur du fond, à 7 m.
        let c = construire(&avec, false);
        assert_eq!((c.nb_triangles(), c.panneaux().len()), (10, 1));
        assert!(c.avis_panneaux().is_empty());
        let i = c.rayon(&t, o, d, 20.0, Roles::PAROI).expect("mur");
        assert!((i.t - 7.0).abs() < 1e-9, "{i:?}");
        // La boîte du panneau est à la place de la vitre, posée comme le bâtiment.
        let p = &c.panneaux()[0];
        assert_eq!(
            (p.batiment, p.indice_noeud, p.noeud.as_str()),
            (Id(20), 2, "Vitre")
        );
        assert_eq!(p.seuil_rupture_ns, 800.0);
        let proche = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9);
        assert!(proche(p.obb.centre, [28.0, sol + 1.0, -32.0]), "{:?}", p.obb);
        assert!(proche(p.obb.axes[0], [0.0, 0.0, -1.0]) && p.obb.demi == [0.01, 1.0, 1.0]);
        let (t_boite, _) = p.obb.rayon(o, d, 20.0).expect("panneau touché");
        assert!((t_boite - 1.99).abs() < 1e-9, "{t_boite}");
        // Deux bâtiments : ordre fixe (bâtiment, indice du nœud), quel que soit l'ordre de la pose.
        let c = construire(&avec, true);
        let ordre: Vec<Id> = c.panneaux().iter().map(|p| p.batiment).collect();
        assert_eq!(ordre, [Id(9), Id(20)]);
        assert_eq!(c.nb_triangles(), 20);
    }

    /// Étape 9a de la destruction (remarque d'Engine, règle de Boss) : le seul `-col` fixe du modèle est celui de son
    /// panneau. Le modèle passe le contrôle « a un `-col` fixe » (il n'est pas un bloc). Son panneau est refusé : la
    /// vitre reste un mur de l'index, le modèle ne perd aucun mur.
    #[test]
    fn panneau_refuse_s_il_est_le_seul_mur_du_modele() {
        let t = terrain();
        // Une vitre seule : plan x = 0, z ∈ [−1, 1], y ∈ [0, 2].
        let vitre = vec![
            [[0.0, 0.0, -1.0], [0.0, 0.0, 1.0], [0.0, 2.0, 1.0]],
            [[0.0, 0.0, -1.0], [0.0, 2.0, 1.0], [0.0, 2.0, -1.0]],
        ];
        let mut modele = ModeleGlb::from(vec![col("Vitre-col", None, vitre)]);
        modele.panneaux.push(PanneauGlb {
            noeud: "Vitre".into(),
            indice: 0,
            centre: [0.0, 1.0, 0.0],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            demi: [0.01, 1.0, 1.0],
            seuil_rupture_ns: 800.0,
            cols: vec![0],
        });
        assert!(a_col_fixe(&modele.cols));
        let mut fiches = BTreeMap::new();
        fiches.insert(
            "vitrine".to_string(),
            (fiche("vitrine", [0.0, 0.0]), Arc::new(modele)),
        );
        let mut batiments = BTreeMap::new();
        batiments.insert(Id(20), modelise(carre(28.0, -32.0), "vitrine", 90.0));
        let c = Collisions::construire(
            &t,
            32.0,
            (4, 4),
            &BTreeMap::new(),
            &batiments,
            &BTreeMap::new(),
            Some(&Modeles::depuis(fiches)),
            &Limites::default(),
        )
        .expect("index");
        // Dessiné en modèle (pas en bloc), aucun panneau listé, les 2 triangles de la vitre dans l'index.
        assert!(c.modeles_en_bloc().is_empty());
        assert_eq!((c.nb_triangles(), c.panneaux().len()), (2, 0));
        let avis = c.avis_panneaux();
        assert!(
            avis.len() == 1
                && avis[0].contains("1 panneaux cassables refusés")
                && avis[0].contains("restent des murs"),
            "{avis:?}"
        );
        // Cap 90° : la vitre est dans le plan z = −32. Le rayon la touche à 2 m : elle est un mur.
        let sol = t.hauteur([28.0, -32.0]);
        let i = c
            .rayon(&t, [28.0, sol + 1.0, -30.0], [0.0, 0.0, -1.0], 20.0, Roles::PAROI)
            .expect("vitre");
        assert!(
            (i.t - 2.0).abs() < 1e-9 && i.source == SourceSol::Batiment(Id(20)),
            "{i:?}"
        );
    }

    #[test]
    fn cavite_perce_le_terrain_et_son_sol_est_trouve() {
        let (t, c) = index_modeles();
        let centre = [-36.0, 30.0];
        let sol = t.hauteur(centre);
        assert!(c.troue(&t, centre), "terrain non percé au-dessus de la cave");
        assert!(!c.troue(&t, [28.0, -32.0]), "pièce de plain-pied : pas de cavité");
        let (y, _, s, _) = c
            .sol_sous(&t, [centre[0], sol + 0.5, centre[1]], 10.0)
            .expect("sol de la cave");
        assert_eq!(s, SourceSol::Batiment(Id(21)));
        assert!((y - (sol - 3.0)).abs() < 1e-9, "{y} {sol}");
    }

    #[test]
    fn plafonds_des_triangles_et_des_portes() {
        let t = terrain();
        let mut fiches = BTreeMap::new();
        // Les `-col` d'un ouvrant ne sont plus copiés : seuls les 10 triangles du mur comptent.
        let porte = vec![[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]; 5];
        let mut modele = ModeleGlb::from(vec![
            col("Mur-col", None, piece(0.0, 0.0, 0.0)),
            col("Door-col", Some("Door"), porte),
        ]);
        modele.portes.push(PorteGlb {
            noeud: "Door".into(),
            indice: 1,
            pivot: [0.0; 3],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            mouvement: MouvementGlb::Translation {
                deplacement: [0.0; 3],
            },
            boite: [[0.0; 3], [1.0, 1.0, 0.0]],
            depuis_col: true,
        });
        fiches.insert("p".to_string(), (fiche("p", [0.0, 0.0]), Arc::new(modele)));
        let modeles = Modeles::depuis(fiches);
        let mut batiments = BTreeMap::new();
        batiments.insert(Id(1), modelise(carre(5.0, 5.0), "p", 0.0));
        let construire = |l: &Limites| {
            Collisions::construire(
                &t,
                32.0,
                (4, 4),
                &BTreeMap::new(),
                &batiments,
                &BTreeMap::new(),
                Some(&modeles),
                l,
            )
        };
        let l = Limites {
            triangles_total: 10,
            ..Limites::default()
        };
        let c = construire(&l).expect("10 triangles : accepté");
        assert_eq!((c.nb_triangles(), c.portes().len()), (10, 1));
        let l = Limites {
            triangles_total: 9,
            ..Limites::default()
        };
        let e = construire(&l).expect_err("plafond des triangles");
        assert!(e.contains("plus de 9 triangles"), "{e}");
        let l = Limites {
            portes: 0,
            ..Limites::default()
        };
        let e = construire(&l).expect_err("plafond des portes");
        assert!(e.contains("plus de 0 portes"), "{e}");
        // Fiche non chargée : refus explicite.
        let vide = Modeles::default();
        let l = Limites::default();
        assert!(
            Collisions::construire(
                &t,
                32.0,
                (4, 4),
                &BTreeMap::new(),
                &batiments,
                &BTreeMap::new(),
                Some(&vide),
                &l
            )
            .is_err()
        );
    }

    /// Valeur de référence des données de l'étape b (bâtiments modélisés : pose avec `libm`, cavité, portes),
    /// même principe que [`valeur_de_reference_identique_windows_linux`].
    #[test]
    fn valeur_de_reference_modeles_identique_windows_linux() {
        let (t, c) = index_modeles();
        let mut e = Empreinte(0xcbf2_9ce4_8422_2325);
        for cb in c.blocs.values() {
            for tr in cb.triangles() {
                e.octets(&tr.numero.to_le_bytes());
                tr.sommets.iter().for_each(|s| e.v3(*s));
                e.v3(tr.normale);
                e.octets(&[tr.role as u8]);
                e.source(tr.source);
            }
        }
        for p in c.portes() {
            e.octets(p.id.as_bytes());
            e.v3(p.obb.centre);
            p.obb.axes.iter().for_each(|a| e.v3(*a));
            e.v3(p.obb.demi);
            let ouverte = p.boite_a(0.5);
            e.v3(ouverte.centre);
            ouverte.axes.iter().for_each(|a| e.v3(*a));
        }
        for (x, z, m) in &c.perces {
            e.octets(&x.to_le_bytes());
            e.octets(&z.to_le_bytes());
            e.octets(&[u8::from(*m)]);
        }
        let mut graine: u64 = 0x2545_f491_4f6c_dd1d;
        let mut tirer = |min: f64, max: f64| {
            graine = graine
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            min + (max - min) * ((graine >> 11) as f64 / (1u64 << 53) as f64)
        };
        for _ in 0..10_000 {
            let p = [tirer(-63.0, 63.0), tirer(0.0, 30.0), tirer(-63.0, 63.0)];
            match c.sol_sous(&t, p, 30.0) {
                Some((y, n, s, _)) => {
                    e.f(y);
                    e.v3(n);
                    e.source(s);
                }
                None => e.octets(&[0xee]),
            }
            let d = [tirer(-1.0, 1.0), tirer(-0.5, 0.5), tirer(-1.0, 1.0)];
            let l = scalaire(d, d).sqrt();
            if let Some(i) = c.rayon(&t, p, [d[0] / l, d[1] / l, d[2] / l], 100.0, Roles::TOUS) {
                e.f(i.t);
                e.v3(i.point);
                e.source(i.source);
            }
        }
        // Prise sur le PC Windows (2026-12-09, créneau cargo de Boss) ; la CI Linux doit donner la même. Reprise le
        // 2026-12-10 sur le serveur de build Linux (C-2026-12-10-OUVRANTS : boîtes des portes au lieu de leurs
        // triangles ; sinus et cosinus de `libm`, mêmes bits sous Windows).
        const REFERENCE: u64 = 0x7610_cf85_0d09_283f;
        assert_eq!(e.0, REFERENCE, "valeur de référence des modèles : 0x{:016x}", e.0);
    }

    /// Mesure (B-03 étape b, consigne de Boss) : temps de `sol_sous` et d'un rayon de 100 m avec `n` grands triangles
    /// (testés à chaque requête). Commande : `cargo test -p mcf_monde --no-default-features --lib -j 2 --
    /// --ignored --nocapture mesure_grands_triangles`.
    #[test]
    #[ignore = "mesure manuelle"]
    fn mesure_grands_triangles() {
        let t = terrain();
        for n in [10_000usize, 1_000, 256] {
            let mut c = Collisions {
                origine: t.origine,
                cellule: 16.0,
                par_bloc: 2,
                cellules: (8, 8),
                ..Collisions::default()
            };
            for k in 0..n {
                // Triangles géants (10 km) à des hauteurs différentes : sols horizontaux et parois verticales.
                let y = (k % 97) as f64 * 0.25;
                let s = if k % 3 == 0 {
                    [[-5000.0, y, -5000.0], [-5000.0, y, 5000.0], [5000.0, y, -5000.0]]
                } else {
                    let z = 3.0 + k as f64 * 1e-3;
                    [[-5000.0, y, z], [5000.0, y, z], [0.0, y + 50.0, z]]
                };
                let normale = normale_triangle(s).expect("normale");
                let normale = if normale[1] < 0.0 {
                    [-normale[0], -normale[1], -normale[2]]
                } else {
                    normale
                };
                c.grands.push(TriangleCollision {
                    numero: k as u32,
                    sommets: s,
                    normale,
                    role: Role::depuis_normale(normale),
                    source: SourceSol::Batiment(Id(1)),
                    nature: NatureSol::Beton,
                });
            }
            let requetes = 20_000;
            let debut = std::time::Instant::now();
            let mut trouves = 0;
            for i in 0..requetes {
                let p = [-60.0 + (i % 120) as f64, 30.0, -50.0 + (i % 100) as f64];
                if c.sol_sous(&t, p, 40.0).is_some() {
                    trouves += 1;
                }
            }
            let sol = debut.elapsed().as_secs_f64() * 1e6 / requetes as f64;
            let d = [0.6, -0.1, 0.8];
            let l = scalaire(d, d).sqrt();
            let d = [d[0] / l, d[1] / l, d[2] / l];
            let debut = std::time::Instant::now();
            let mut touches = 0;
            for i in 0..requetes {
                let o = [-60.0 + (i % 120) as f64, 20.0, -50.0];
                if c.rayon(&t, o, d, 100.0, Roles::TOUS).is_some() {
                    touches += 1;
                }
            }
            let rayon = debut.elapsed().as_secs_f64() * 1e6 / requetes as f64;
            eprintln!(
                "{n} grands triangles : sol_sous {sol:.2} µs ({trouves}/{requetes}), \
                 rayon 100 m {rayon:.2} µs ({touches}/{requetes})"
            );
        }
    }
}
