//! Lecteur des maillages de collision `-col` d'un modèle `.glb` (B-03 étape b ; spec : `mcf/docs/mcf-monde.md`,
//! « Étape 2 / B-03 »). Fichier **non fiable** (bibliothèque de modèles, mods) : tout est vérifié, rien n'est exécuté.
//!
//! Pourquoi pas la crate `gltf` : sa dernière version publiée (1.4.1) panique sur des fichiers malformés (conteneur
//! binaire, lecture des accesseurs, validation) ; le correctif amont (PR gltf-rs/gltf#471, mai 2026) n'est pas
//! publié. Ce lecteur fait seulement ce qu'il faut ici : le conteneur GLB, le JSON (`serde_json`, déjà dans l'arbre),
//! l'arbre des nœuds, et les positions et indices des nœuds `-col`, avec des lectures bornées.
//!
//! - Vitres = murs (décision de Boss, 2026-12-10, C-2026-12-10-FENETRES) : les primitives d'un nœud visuel dont le
//!   matériau est du verre ([`verre`]) deviennent un maillage de collision fixe, si le nœud n'est pas une porte (ni
//!   sous une porte animable, ni nommé comme une porte) et si le modèle a déjà un `-col` fixe. Raison : des modèles
//!   livrés ont un `-col` troué aux fenêtres (kit `11_Batiments` : 0 à 11 % des vitres couvertes) ; le joueur passait
//!   à travers. Sans `-col` fixe, le modèle reste un bloc plein (E-42) : les vitres ne changent pas cette règle.
//! - Portes animables (C-2026-12-10-OUVRANTS) : pour chaque nœud dont les `extras` décrivent un mouvement lisible
//!   ([`PorteGlb`]), repère du nœud, mouvement et boîte (repère du nœud) des points de ses `-col`, ou à défaut de
//!   ses maillages visuels (positions seulement, plafond à part [`LimitesGlb::sommets_portes`]). Le monde en fait
//!   UNE boîte orientée par porte : le maillage complet ne sert qu'au rendu.
//! - Seuls l'en-tête, le JSON et les plages d'octets des accesseurs `-col`, des vitres et des portes sans `-col`
//!   sont lus : un modèle de 75 Mo coûte quelques kilo-octets.
//! - Panneaux cassables ([`PanneauGlb`], C-2026-12-19-F1, étape 8) : un nœud qui porte l'extra `mcf_cassable`
//!   valide est une vitrine. Ses `-col` fixes et ses vitres restent dans [`ModeleGlb::cols`] ; le panneau donne leurs
//!   rangs et une boîte. Lus seulement par [`lire_modele_panneaux`] : [`lire_modele`] ne lit pas l'extra. Un panneau
//!   refusé reste un mur : une erreur de contenu ne fait jamais un trou.
//! - Nœuds nommés ([`lire_noeuds`], C-2026-12-19-F1) : nom, parent, repère et `-col` de chaque nœud, pour les
//!   contrats par nom de nœud (`MORCEAU_<n>`, `SOCLE`, `SOCK_*` des objets du décor, lus par `mcf_destruction`).
//!   Lecture à part : [`lire_modele`] ne change pas.
//! - Plafonds ([`LimitesGlb`]) : taille du fichier, du JSON, nœuds, profondeur, sommets et triangles `-col` (vitres
//!   comprises) ; refus
//!   explicite au-delà, jamais de troncature.
//! - Arithmétique vérifiée sur chaque décalage ; indices bornés ; nombres finis seulement ; tampon externe, accesseur
//!   creux (`sparse`), mode autre que triangles et composante inattendue refusés.
//! - Déterminisme (principe 3 de la spec) : nombres du JSON lus en `f64` (`float_roundtrip`), positions `f32`
//!   converties en `f64` (exact), transformations composées avec `+ − × ÷ sqrt` dans un ordre fixe.

use std::io::{Read, Seek, SeekFrom};

use serde::Deserialize;

/// `glTF` en petit-boutiste.
const MAGIE: u32 = 0x4654_6C67;
/// Bloc JSON.
const BLOC_JSON: u32 = 0x4E4F_534A;
/// Bloc binaire.
const BLOC_BIN: u32 = 0x004E_4942;
/// Mode « triangles » d'une primitive.
const MODE_TRIANGLES: u32 = 4;
/// Pas maximal d'une vue (spécification glTF).
const PAS_MAX: u64 = 252;
/// Caractères gardés d'un nom de nœud.
const NOM_MAX: usize = 128;
/// Clés des `extras` d'une porte animable (mêmes que la promenade de l'éditeur) : contrat, puis alias des livraisons
/// du Character Studio (`angle_ouvert_deg`, `course_m`).
const CLES_MOUVEMENT: [&str; 5] = [
    "hinge_axis",
    "move_axis",
    "open_mode",
    "angle_ouvert_deg",
    "course_m",
];

/// Clé de l'extra glTF d'un panneau cassable (`mcf/docs/objets-dynamiques.md`, « Panneau cassable d'un bâtiment »).
pub const CLE_PANNEAU: &str = "mcf_cassable";
/// Bornes de `seuil_rupture_ns` d'un panneau (N·s) : celles de la fiche d'un objet cassable (`mcf_destruction`).
pub const BORNES_SEUIL_PANNEAU_NS: (f64, f64) = (100.0, 200_000.0);
/// Panneaux cassables d'un modèle. Au-delà, les panneaux en trop sont refusés : ils restent des murs.
pub const PANNEAUX_PAR_MODELE_MAX: usize = 64;
/// Bornes des deux grands côtés de la boîte d'un panneau (m).
pub const BORNES_COTE_PANNEAU_M: (f64, f64) = (0.05, 6.0);
/// Épaisseur maximale de la boîte d'un panneau (m) : son plus petit côté.
pub const EPAISSEUR_PANNEAU_MAX_M: f64 = 0.3;
/// Épaisseur minimale de la boîte d'un panneau (m). Une vitre plane (épaisseur nulle) reçoit cette épaisseur.
pub const EPAISSEUR_PANNEAU_MIN_M: f64 = 0.02;
/// Avis de refus gardés pour un modèle (un fichier piégé ne remplit pas la mémoire).
const AVIS_PANNEAUX_MAX: usize = 32;

/// Plafonds de lecture d'un modèle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct LimitesGlb {
    /// Taille du fichier (octets). Le fichier n'est pas lu en entier : ce plafond borne seulement les décalages.
    pub taille_fichier: u64,
    /// Bloc JSON (octets).
    pub octets_json: usize,
    /// Nœuds.
    pub noeuds: usize,
    /// Profondeur de l'arbre des nœuds.
    pub profondeur: usize,
    /// Sommets lus dans les nœuds `-col` (tout le modèle).
    pub sommets: usize,
    /// Triangles des nœuds `-col` (tout le modèle).
    pub triangles: usize,
    /// Sommets lus dans les maillages visuels des portes animables sans `-col` (boîte de collision, C-2026-12-10-
    /// OUVRANTS), tout le modèle. À part de [`LimitesGlb::sommets`] : une porte détaillée ne fait pas refuser les
    /// murs.
    pub sommets_portes: usize,
}

impl Default for LimitesGlb {
    fn default() -> Self {
        LimitesGlb {
            taille_fichier: 1 << 30,
            octets_json: 16 << 20,
            noeuds: 10_000,
            profondeur: 64,
            // 2026-12-10 : 60 000 / 20 000 refusaient tour_appartements (31 482 triangles -col) et hotel_affaires
            // (35 130) ; avec leurs vitres (vitres = murs) : 42 206 et 44 230 triangles, 74 230 et 75 802 sommets.
            // Marge × 2 environ ; borne d'un fichier piégé : ≈ 12 Mo par modèle (f64).
            sommets: 200_000,
            triangles: 100_000,
            sommets_portes: 200_000,
        }
    }
}

/// Maillage de collision d'un nœud `-col` (ou `-colonly`), ou vitres d'un nœud visuel (nom suivi de ` #vitres`,
/// toujours fixe), dans le repère du modèle (transformations des nœuds
/// appliquées), dans l'ordre du parcours de l'arbre (fixe pour un fichier donné).
#[derive(Debug, Clone, PartialEq)]
pub struct MaillageCol {
    /// Nom du nœud (128 caractères au plus).
    pub nom: String,
    /// Pas un mur fixe (décision de Boss, 2026-12-10, règle B) : nœud **sous** une porte animable, ou nom qui contient
    /// `door`, `shutter`, `porte` ou `volet`.
    pub ouvrant: bool,
    /// Ancêtre animable le plus proche (ses `extras` décrivent un mouvement de porte), s'il y en a un.
    pub porte: Option<String>,
    /// Triangles `[a, b, c]`, sens de l'enroulement du fichier (normale `(b − a) × (c − a)`).
    pub triangles: Vec<[[f64; 3]; 3]>,
}

/// Mouvement d'une porte animable, lu dans les `extras` de son nœud, dans le repère du modèle (mêmes règles que la
/// promenade de l'éditeur : `mcf_editor::conception::promenade::mouvement`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MouvementGlb {
    /// Rotation autour de l'axe unitaire `axe`, passant par l'origine du nœud ; angle signé (radians) de la porte
    /// ouverte.
    Rotation {
        /// Axe unitaire.
        axe: [f64; 3],
        /// Angle de la porte ouverte (radians, borné à ±π).
        angle_rad: f64,
    },
    /// Porte coulissante : déplacement complet (m).
    Translation {
        /// Déplacement de la porte ouverte.
        deplacement: [f64; 3],
    },
    /// Volet roulant : échelle le long de l'axe unitaire `axe`, depuis l'origine du nœud.
    Enroulement {
        /// Axe unitaire.
        axe: [f64; 3],
        /// Échelle du volet ouvert (0,01 à 1).
        echelle: f64,
    },
}

/// Porte animable (nœud dont les `extras` décrivent un mouvement lisible) : repère, mouvement et boîte de collision,
/// position fermée, repère du modèle (C-2026-12-10-OUVRANTS).
#[derive(Debug, Clone, PartialEq)]
pub struct PorteGlb {
    /// Nom du nœud animable (128 caractères au plus) : le nœud que le rendu fait tourner.
    pub noeud: String,
    /// Indice du nœud dans le fichier (`nodes[k]`).
    pub indice: usize,
    /// Origine du nœud (charnière d'une rotation).
    pub pivot: [f64; 3],
    /// Axes du nœud (unitaires, orthogonaux), axes de la boîte.
    pub axes: [[f64; 3]; 3],
    /// Mouvement.
    pub mouvement: MouvementGlb,
    /// Boîte dans le repère `pivot` + `axes` : minimum et maximum sur chaque axe. Points des `-col` sous le nœud
    /// s'il y en a, sinon des maillages visuels du nœud et de ses descendants.
    pub boite: [[f64; 3]; 2],
    /// La boîte vient des `-col` (sinon : des maillages visuels).
    pub depuis_col: bool,
}

/// Panneau cassable d'un bâtiment (vitrine, C-2026-12-19-F1, étape 8) : nœud qui porte l'extra `mcf_cassable`
/// valide. Le panneau prend les `-col` fixes et les vitres de son nœud et de sa descendance. Ces maillages restent
/// dans [`ModeleGlb::cols`] : un appelant qui ignore les panneaux garde les mêmes murs.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PanneauGlb {
    /// Nom du nœud (128 caractères au plus) : le nœud que le rendu masque quand le panneau est ouvert.
    pub noeud: String,
    /// Indice du nœud dans le fichier (`nodes[k]`).
    pub indice: usize,
    /// Centre de la boîte, repère du modèle.
    pub centre: [f64; 3],
    /// Axes de la boîte : axes du nœud, unitaires et orthogonaux, repère du modèle.
    pub axes: [[f64; 3]; 3],
    /// Demi-longueurs de la boîte sur `axes` (m). Le plus petit côté vaut [`EPAISSEUR_PANNEAU_MIN_M`] au moins.
    pub demi: [f64; 3],
    /// Impulsion qui casse le panneau (N·s), dans [`BORNES_SEUIL_PANNEAU_NS`].
    pub seuil_rupture_ns: f64,
    /// Rangs, dans [`ModeleGlb::cols`], des maillages du panneau, en ordre croissant. Jamais vide. Un monde qui gère
    /// les panneaux sort ces maillages de ses murs fixes.
    pub cols: Vec<usize>,
}

impl PanneauGlb {
    /// Boîte du panneau, repère du modèle.
    pub fn boite(&self) -> crate::portes::Obb {
        crate::portes::Obb {
            centre: self.centre,
            axes: self.axes,
            demi: self.demi,
        }
    }
}

/// Lecture d'un modèle : maillages `-col` (et vitres), portes animables et panneaux cassables.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModeleGlb {
    /// Maillages `-col` et vitres ([`lire_collisions`]).
    pub cols: Vec<MaillageCol>,
    /// Portes animables qui ont un mouvement lisible et au moins un point, dans l'ordre du parcours.
    pub portes: Vec<PorteGlb>,
    /// Panneaux cassables valides, dans l'ordre du parcours, [`PANNEAUX_PAR_MODELE_MAX`] au plus. Vide si le modèle
    /// est lu par [`lire_modele`] : seul [`lire_modele_panneaux`] lit l'extra `mcf_cassable`.
    pub panneaux: Vec<PanneauGlb>,
}

impl From<Vec<MaillageCol>> for ModeleGlb {
    fn from(cols: Vec<MaillageCol>) -> Self {
        ModeleGlb {
            cols,
            portes: Vec::new(),
            panneaux: Vec::new(),
        }
    }
}

/// Nom d'une pièce qui s'ouvre en jeu (même règle que la promenade de l'éditeur). Un nœud sous une porte animable
/// est ouvrant aussi, quel que soit son nom ([`MaillageCol::ouvrant`]).
pub fn ouvrant(nom: &str) -> bool {
    let n = nom.to_ascii_lowercase();
    ["door", "shutter", "porte", "volet"]
        .iter()
        .any(|m| n.contains(m))
}

/// Nom de matériau d'une vitre : contient `glass`, `verre` ou `vitr` (vitre, vitrage, vitrine), casse ignorée.
pub fn verre(materiau: &str) -> bool {
    let n = materiau.to_ascii_lowercase();
    ["glass", "verre", "vitr"].iter().any(|m| n.contains(m))
}

// --- JSON (seulement les champs lus ; les autres sont ignorés)

#[derive(Deserialize, Default)]
#[serde(default)]
struct Json {
    nodes: Vec<Noeud>,
    meshes: Vec<Maillage>,
    accessors: Vec<Accesseur>,
    #[serde(rename = "bufferViews")]
    vues: Vec<Vue>,
    buffers: Vec<Tampon>,
    materials: Vec<Materiau>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Materiau {
    name: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Noeud {
    name: Option<String>,
    children: Vec<usize>,
    mesh: Option<usize>,
    matrix: Option<[f64; 16]>,
    translation: Option<[f64; 3]>,
    rotation: Option<[f64; 4]>,
    scale: Option<[f64; 3]>,
    extras: Option<serde_json::Value>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Maillage {
    primitives: Vec<Primitive>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Primitive {
    attributes: Attributs,
    indices: Option<usize>,
    mode: Option<u32>,
    material: Option<usize>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Attributs {
    #[serde(rename = "POSITION")]
    position: Option<usize>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Accesseur {
    #[serde(rename = "bufferView")]
    vue: Option<usize>,
    #[serde(rename = "byteOffset")]
    decalage: u64,
    #[serde(rename = "componentType")]
    composante: u32,
    count: u64,
    #[serde(rename = "type")]
    genre: String,
    normalized: bool,
    sparse: Option<serde_json::Value>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Vue {
    buffer: usize,
    #[serde(rename = "byteOffset")]
    decalage: u64,
    #[serde(rename = "byteLength")]
    longueur: u64,
    #[serde(rename = "byteStride")]
    pas: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Tampon {
    #[serde(rename = "byteLength")]
    longueur: u64,
    uri: Option<String>,
}

// --- Transformations affines (3 lignes × 4 colonnes)

type Affine = [[f64; 4]; 3];

const IDENTITE: Affine = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

fn composer(a: &Affine, b: &Affine) -> Affine {
    let mut m = [[0.0; 4]; 3];
    for (i, ligne) in m.iter_mut().enumerate() {
        for (j, v) in ligne.iter_mut().enumerate() {
            *v = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
        ligne[3] += a[i][3];
    }
    m
}

fn appliquer(m: &Affine, p: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
        m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
        m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3],
    ]
}

/// Transformation locale d'un nœud : `matrix` (colonnes d'abord) ou `T · R · S`.
fn locale(n: &Noeud) -> Result<Affine, String> {
    if let Some(c) = n.matrix {
        if !c.iter().all(|v| v.is_finite()) {
            return Err("matrice non finie".into());
        }
        return Ok([
            [c[0], c[4], c[8], c[12]],
            [c[1], c[5], c[9], c[13]],
            [c[2], c[6], c[10], c[14]],
        ]);
    }
    let t = n.translation.unwrap_or([0.0; 3]);
    let s = n.scale.unwrap_or([1.0; 3]);
    let q = n.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    if !t.iter().chain(&s).chain(&q).all(|v| v.is_finite()) {
        return Err("transformation non finie".into());
    }
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if l <= 1e-9 {
        return Err("rotation nulle".into());
    }
    let r = matrice_quaternion(q, l);
    Ok([
        [r[0][0] * s[0], r[0][1] * s[1], r[0][2] * s[2], t[0]],
        [r[1][0] * s[0], r[1][1] * s[1], r[1][2] * s[2], t[1]],
        [r[2][0] * s[0], r[2][1] * s[1], r[2][2] * s[2], t[2]],
    ])
}

/// Matrice de rotation du quaternion `q` (`[x, y, z, w]`) de norme `l` (> 0).
fn matrice_quaternion(q: [f64; 4], l: f64) -> [[f64; 3]; 3] {
    let (x, y, z, w) = (q[0] / l, q[1] / l, q[2] / l, q[3] / l);
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

fn animable(n: &Noeud) -> bool {
    n.extras
        .as_ref()
        .and_then(|x| x.as_object())
        .is_some_and(|o| CLES_MOUVEMENT.iter().any(|k| o.contains_key(*k)))
}

// --- Portes animables (C-2026-12-10-OUVRANTS)

fn scalaire(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unitaire(v: [f64; 3]) -> Option<[f64; 3]> {
    let l = scalaire(v, v).sqrt();
    (l.is_finite() && l > 1e-12).then(|| [v[0] / l, v[1] / l, v[2] / l])
}

/// Partie linéaire de `m` appliquée au vecteur `v`.
fn lineaire(m: &Affine, v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// Rotation d'un nœud, sans son échelle : quaternion, ou colonnes de `matrix` orthonormées (Gram-Schmidt). Colonnes
/// = axes du nœud dans le repère de son parent.
fn rotation_locale(n: &Noeud) -> Option<[[f64; 3]; 3]> {
    let colonnes = if let Some(c) = n.matrix {
        [[c[0], c[1], c[2]], [c[4], c[5], c[6]], [c[8], c[9], c[10]]]
    } else {
        let q = n.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        if !(l.is_finite() && l > 1e-9) {
            return None;
        }
        let r = matrice_quaternion(q, l);
        [
            [r[0][0], r[1][0], r[2][0]],
            [r[0][1], r[1][1], r[2][1]],
            [r[0][2], r[1][2], r[2][2]],
        ]
    };
    orthonormer(colonnes)
}

/// Trois vecteurs rendus unitaires et orthogonaux (Gram-Schmidt, dans l'ordre) ; `None` s'ils sont liés.
fn orthonormer(v: [[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let a = unitaire(v[0])?;
    let p = scalaire(v[1], a);
    let b = unitaire([v[1][0] - p * a[0], v[1][1] - p * a[1], v[1][2] - p * a[2]])?;
    let (p, q) = (scalaire(v[2], a), scalaire(v[2], b));
    let c = unitaire([
        v[2][0] - p * a[0] - q * b[0],
        v[2][1] - p * a[1] - q * b[1],
        v[2][2] - p * a[2] - q * b[2],
    ])?;
    Some([a, b, c])
}

/// Axe de Blender (`"X"`, `"Y"`, `"Z"`, Z en haut) dans le repère glTF (Y en haut, Y de Blender = −Z).
fn axe_blender(a: &str) -> Option<[f64; 3]> {
    match a {
        "X" => Some([1.0, 0.0, 0.0]),
        "Y" => Some([0.0, 0.0, -1.0]),
        "Z" => Some([0.0, 1.0, 0.0]),
        _ => None,
    }
}

type Objet = serde_json::Map<String, serde_json::Value>;

fn texte<'a>(o: &'a Objet, cle: &str) -> Option<&'a str> {
    o.get(cle)?.as_str()
}

/// Nombre fini du champ `cle` (nombre JSON ou texte, comme la promenade).
fn nombre(o: &Objet, cle: &str) -> Option<f64> {
    let v = o.get(cle)?;
    let x = v.as_f64().or_else(|| v.as_str()?.trim().parse::<f64>().ok())?;
    x.is_finite().then_some(x)
}

/// `axe` des livraisons du Studio : vecteur `[x, y, z]` de Blender (normalisé) ou lettre.
fn axe_alias(o: &Objet) -> Option<[f64; 3]> {
    match o.get("axe")? {
        serde_json::Value::Array(a) if a.len() == 3 => {
            let v = [a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?];
            // Blender (x, y, z) → glTF (x, z, −y).
            unitaire([v[0], v[2], -v[1]])
        }
        serde_json::Value::String(s) => axe_blender(s),
        _ => None,
    }
}

/// Mouvement d'une porte d'après les `extras` de son nœud (repère du nœud), mêmes règles et bornes que la
/// promenade de l'éditeur. Contrat (`blender-asset-modeling`) : `hinge_axis` + `open_angle_deg`, `move_axis` +
/// `travel_m`, `open_mode: roll` + `roll_axis` + `open_scale`. Alias (Character Studio) : `type: rotation` + `axe` +
/// `angle_ouvert_deg`, `type: translation` + `axe` + `course_m`. `None` si rien d'exploitable.
fn mouvement_local(extras: Option<&serde_json::Value>) -> Option<MouvementGlb> {
    let o = extras?.as_object()?;
    let degres = |cle: &str| nombre(o, cle).map(|a| a.clamp(-180.0, 180.0).to_radians());
    let fois = |a: [f64; 3], k: f64| [a[0] * k, a[1] * k, a[2] * k];
    match texte(o, "type") {
        Some("rotation") if !o.contains_key("hinge_axis") => {
            return Some(MouvementGlb::Rotation {
                axe: axe_alias(o)?,
                angle_rad: degres("angle_ouvert_deg")?,
            });
        }
        Some("translation") if !o.contains_key("move_axis") => {
            let course = nombre(o, "course_m")?.clamp(-20.0, 20.0);
            return Some(MouvementGlb::Translation {
                deplacement: fois(axe_alias(o)?, course),
            });
        }
        _ => {}
    }
    if texte(o, "open_mode") == Some("roll") {
        return Some(MouvementGlb::Enroulement {
            axe: axe_blender(texte(o, "roll_axis")?)?,
            echelle: nombre(o, "open_scale")?.clamp(0.01, 1.0),
        });
    }
    if let Some(a) = o.get("hinge_axis") {
        return Some(MouvementGlb::Rotation {
            axe: axe_blender(a.as_str()?)?,
            angle_rad: degres("open_angle_deg")?,
        });
    }
    let course = nombre(o, "travel_m")?.clamp(-20.0, 20.0);
    Some(MouvementGlb::Translation {
        deplacement: fois(axe_blender(texte(o, "move_axis")?)?, course),
    })
}

/// Porte en cours de lecture : repère, mouvement (repère du modèle) et boîte accumulée.
struct PorteEnCours {
    noeud: String,
    indice: usize,
    pivot: [f64; 3],
    axes: [[f64; 3]; 3],
    mouvement: MouvementGlb,
    /// Un `-col` est sous ce nœud (avant toute autre porte animable) : la boîte vient de lui seul.
    avec_col: bool,
    min: [f64; 3],
    max: [f64; 3],
    points: usize,
}

impl PorteEnCours {
    /// Porte du nœud `noeud` (indice `i`), de transformation `m` et de parent `m_parent` ; `None` si son mouvement
    /// est illisible ou son repère dégénéré (la porte reste alors traversable, comme dans la promenade).
    fn de(noeud: &Noeud, i: usize, m_parent: &Affine, m: &Affine, avec_col: bool) -> Option<PorteEnCours> {
        let local = mouvement_local(noeud.extras.as_ref())?;
        let r = rotation_locale(noeud)?;
        // Axes du nœud dans le modèle : rotation du nœud puis partie linéaire du parent (échelle comprise).
        let dans_modele = |v: [f64; 3]| {
            lineaire(
                m_parent,
                [
                    r[0][0] * v[0] + r[1][0] * v[1] + r[2][0] * v[2],
                    r[0][1] * v[0] + r[1][1] * v[1] + r[2][1] * v[2],
                    r[0][2] * v[0] + r[1][2] * v[1] + r[2][2] * v[2],
                ],
            )
        };
        let axes = orthonormer([
            dans_modele([1.0, 0.0, 0.0]),
            dans_modele([0.0, 1.0, 0.0]),
            dans_modele([0.0, 0.0, 1.0]),
        ])?;
        let mouvement = match local {
            MouvementGlb::Rotation { axe, angle_rad } => MouvementGlb::Rotation {
                axe: unitaire(dans_modele(axe))?,
                angle_rad,
            },
            MouvementGlb::Translation { deplacement } => {
                let d = dans_modele(deplacement);
                if !d.iter().all(|v| v.is_finite()) {
                    return None;
                }
                MouvementGlb::Translation { deplacement: d }
            }
            MouvementGlb::Enroulement { axe, echelle } => MouvementGlb::Enroulement {
                axe: unitaire(dans_modele(axe))?,
                echelle,
            },
        };
        Some(PorteEnCours {
            noeud: nom_court(noeud),
            indice: i,
            pivot: [m[0][3], m[1][3], m[2][3]],
            axes,
            mouvement,
            avec_col,
            min: [f64::INFINITY; 3],
            max: [f64::NEG_INFINITY; 3],
            points: 0,
        })
    }

    fn ajouter(&mut self, p: [f64; 3]) {
        let d = [p[0] - self.pivot[0], p[1] - self.pivot[1], p[2] - self.pivot[2]];
        for ((axe, min), max) in self.axes.iter().zip(&mut self.min).zip(&mut self.max) {
            let x = scalaire(d, *axe);
            *min = min.min(x);
            *max = max.max(x);
        }
        self.points += 1;
    }

    fn finir(self) -> Option<PorteGlb> {
        (self.points > 0).then_some(PorteGlb {
            noeud: self.noeud,
            indice: self.indice,
            pivot: self.pivot,
            axes: self.axes,
            mouvement: self.mouvement,
            boite: [self.min, self.max],
            depuis_col: self.avec_col,
        })
    }
}

fn nom_court(n: &Noeud) -> String {
    n.name.as_deref().unwrap_or("").chars().take(NOM_MAX).collect()
}

// --- Panneaux cassables (C-2026-12-19-F1, étape 8)

/// Valeur de l'extra `mcf_cassable` du nœud, s'il le porte.
fn extra_panneau(n: &Noeud) -> Option<&serde_json::Value> {
    n.extras.as_ref()?.as_object()?.get(CLE_PANNEAU)
}

/// Seuil de rupture (N·s) de l'extra `mcf_cassable`, ou la raison du refus. Validation stricte (donnée non
/// fiable) : un objet avec deux champs exacts, `materiau` (texte `"verre"`) et `seuil_rupture_ns` (nombre JSON fini
/// dans [`BORNES_SEUIL_PANNEAU_NS`]). Champ inconnu, champ absent, autre type : refus.
fn seuil_panneau(extra: &serde_json::Value) -> Result<f64, String> {
    let court = |t: &str| t.chars().take(32).collect::<String>();
    let o = extra.as_object().ok_or("l'extra n'est pas un objet")?;
    if let Some(cle) = o.keys().find(|c| *c != "materiau" && *c != "seuil_rupture_ns") {
        return Err(format!("champ inconnu « {} »", court(cle)));
    }
    match o.get("materiau") {
        None => return Err("champ « materiau » absent".into()),
        Some(serde_json::Value::String(m)) if m == "verre" => {}
        Some(serde_json::Value::String(m)) => {
            return Err(format!(
                "matériau « {} » refusé (seule valeur : « verre »)",
                court(m)
            ));
        }
        Some(_) => return Err("« materiau » n'est pas un texte".into()),
    }
    let seuil = match o.get("seuil_rupture_ns") {
        None => return Err("champ « seuil_rupture_ns » absent".into()),
        Some(serde_json::Value::Number(n)) => n
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or("« seuil_rupture_ns » n'est pas un nombre fini")?,
        Some(_) => return Err("« seuil_rupture_ns » n'est pas un nombre".into()),
    };
    let (min, max) = BORNES_SEUIL_PANNEAU_NS;
    if !(min..=max).contains(&seuil) {
        return Err(format!("seuil de {seuil} N·s hors de [{min}, {max}]"));
    }
    Ok(seuil)
}

/// Panneau en cours de lecture : repère du nœud, seuil, boîte accumulée et maillages pris.
struct PanneauEnCours {
    noeud: String,
    indice: usize,
    origine: [f64; 3],
    axes: [[f64; 3]; 3],
    seuil: f64,
    min: [f64; 3],
    max: [f64; 3],
    points: usize,
    /// Rangs de ses `-col` fixes dans la liste des `-col`.
    cols: Vec<usize>,
    /// Rangs de ses vitres dans la liste des vitres (placée après les `-col` à la fin de la lecture).
    vitres: Vec<usize>,
}

impl PanneauEnCours {
    fn ajouter(&mut self, triangles: &[[[f64; 3]; 3]]) {
        for p in triangles.iter().flatten() {
            let d = [
                p[0] - self.origine[0],
                p[1] - self.origine[1],
                p[2] - self.origine[2],
            ];
            for ((axe, min), max) in self.axes.iter().zip(&mut self.min).zip(&mut self.max) {
                let x = scalaire(d, *axe);
                *min = min.min(x);
                *max = max.max(x);
            }
            self.points += 1;
        }
    }

    /// Panneau fini, ou la raison du refus. `base_vitres` : rang de la première vitre dans [`ModeleGlb::cols`]
    /// (`None` : les vitres ne sont pas des murs, le modèle n'a aucun `-col` fixe).
    fn finir(self, base_vitres: Option<usize>) -> Result<PanneauGlb, String> {
        let Some(base) = base_vitres else {
            return Err("modèle sans -col fixe : le bâtiment est un bloc plein".into());
        };
        if self.points == 0 {
            return Err("aucun -col fixe ni vitre sous le nœud".into());
        }
        let cote = [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ];
        if !cote.iter().all(|c| c.is_finite()) {
            return Err("boîte non finie".into());
        }
        // Épaisseur : le plus petit côté (le premier en cas d'égalité : ordre fixe).
        let fin = (0..3).min_by(|a, b| cote[*a].total_cmp(&cote[*b])).unwrap_or(0);
        if cote[fin] > EPAISSEUR_PANNEAU_MAX_M {
            return Err(format!(
                "épaisseur de {:.3} m (max {EPAISSEUR_PANNEAU_MAX_M} m, mesurée sur les axes du nœud)",
                cote[fin]
            ));
        }
        let (cote_min, cote_max) = BORNES_COTE_PANNEAU_M;
        if let Some(k) = (0..3).find(|k| *k != fin && !(cote_min..=cote_max).contains(&cote[*k])) {
            return Err(format!(
                "côté de {:.3} m hors de [{cote_min}, {cote_max}] m",
                cote[k]
            ));
        }
        let mut demi = [0.5 * cote[0], 0.5 * cote[1], 0.5 * cote[2]];
        demi[fin] = demi[fin].max(0.5 * EPAISSEUR_PANNEAU_MIN_M);
        let milieu = [
            0.5 * (self.min[0] + self.max[0]),
            0.5 * (self.min[1] + self.max[1]),
            0.5 * (self.min[2] + self.max[2]),
        ];
        let centre = self.axes.iter().zip(milieu).fold(self.origine, |c, (a, m)| {
            [c[0] + a[0] * m, c[1] + a[1] * m, c[2] + a[2] * m]
        });
        let mut cols = self.cols;
        cols.extend(self.vitres.iter().map(|v| base + v));
        Ok(PanneauGlb {
            noeud: self.noeud,
            indice: self.indice,
            centre,
            axes: self.axes,
            demi,
            seuil_rupture_ns: self.seuil,
            cols,
        })
    }
}

/// Avis de refus des panneaux d'un modèle, bornés en nombre.
#[derive(Default)]
struct AvisPanneaux {
    avis: Vec<String>,
    en_trop: usize,
}

impl AvisPanneaux {
    fn refuser(&mut self, nom: &str, indice: usize, raison: &str) {
        if self.avis.len() < AVIS_PANNEAUX_MAX {
            self.avis.push(format!(
                "panneau cassable refusé, nœud « {nom} » (nodes[{indice}]) : {raison} ; il reste un mur"
            ));
        } else {
            self.en_trop += 1;
        }
    }

    fn finir(mut self) -> Vec<String> {
        if self.en_trop > 0 {
            self.avis.push(format!(
                "{} autres panneaux cassables refusés ; ils restent des murs",
                self.en_trop
            ));
        }
        self.avis
    }
}

// --- Lecture

fn lire_u32(r: &mut impl Read) -> Result<u32, String> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|e| format!("lecture : {e}"))?;
    Ok(u32::from_le_bytes(b))
}

/// Bloc binaire du fichier : début et longueur (octets).
#[derive(Clone, Copy)]
struct Bin {
    debut: u64,
    longueur: u64,
}

struct Lecteur<'a, R> {
    r: &'a mut R,
    json: &'a Json,
    bin: Option<Bin>,
    limites: &'a LimitesGlb,
    sommets: usize,
    triangles: usize,
    sommets_portes: usize,
}

/// Octets d'un accesseur, bornes vérifiées.
struct Brut {
    octets: Vec<u8>,
    /// Écart entre deux éléments (octets).
    pas: usize,
    /// Taille d'un élément (octets).
    element: usize,
    /// Type de composante glTF (5121, 5123, 5125, 5126).
    composante: u32,
    /// Nombre d'éléments.
    nombre: usize,
}

/// Genre attendu d'un accesseur.
#[derive(Clone, Copy, PartialEq)]
enum Genre {
    Positions,
    Indices,
    /// Positions d'un maillage visuel de porte (plafond [`LimitesGlb::sommets_portes`]).
    PositionsPorte,
}

impl<R: Read + Seek> Lecteur<'_, R> {
    /// Octets de l'accesseur `k`, bornes vérifiées.
    fn octets(&mut self, k: usize, genre: Genre) -> Result<Brut, String> {
        let a = self
            .json
            .accessors
            .get(k)
            .ok_or_else(|| format!("accesseur {k} absent"))?;
        if a.sparse.is_some() {
            return Err(format!("accesseur {k} creux (sparse) refusé"));
        }
        let element: u64 = match (genre, a.genre.as_str(), a.composante, a.normalized) {
            (Genre::Positions | Genre::PositionsPorte, "VEC3", 5126, false) => 12,
            (Genre::Indices, "SCALAR", 5121, false) => 1,
            (Genre::Indices, "SCALAR", 5123, false) => 2,
            (Genre::Indices, "SCALAR", 5125, false) => 4,
            _ => return Err(format!("accesseur {k} : type ou composante refusé")),
        };
        let nombre = usize::try_from(a.count).map_err(|_| format!("accesseur {k} : trop d'éléments"))?;
        match genre {
            Genre::Positions if nombre > self.limites.sommets.saturating_sub(self.sommets) => {
                return Err(format!(
                    "plus de {} sommets dans les maillages -col",
                    self.limites.sommets
                ));
            }
            Genre::Indices if nombre / 3 > self.limites.triangles.saturating_sub(self.triangles) => {
                return Err(format!(
                    "plus de {} triangles dans les maillages -col",
                    self.limites.triangles
                ));
            }
            Genre::PositionsPorte
                if nombre > self.limites.sommets_portes.saturating_sub(self.sommets_portes) =>
            {
                return Err(format!(
                    "plus de {} sommets dans les maillages des portes",
                    self.limites.sommets_portes
                ));
            }
            _ => {}
        }
        let vk = a.vue.ok_or_else(|| format!("accesseur {k} sans vue"))?;
        let v = self
            .json
            .vues
            .get(vk)
            .ok_or_else(|| format!("vue {vk} absente"))?;
        let t = self
            .json
            .buffers
            .get(v.buffer)
            .ok_or_else(|| format!("tampon {} absent", v.buffer))?;
        if v.buffer != 0 || t.uri.is_some() {
            return Err(format!("tampon {} externe refusé", v.buffer));
        }
        let bin = self.bin.ok_or("bloc binaire absent")?;
        if t.longueur > bin.longueur {
            return Err("tampon plus long que le bloc binaire".into());
        }
        let fin_vue = v.decalage.checked_add(v.longueur).ok_or("vue hors bornes")?;
        if fin_vue > t.longueur {
            return Err(format!("vue {vk} hors du tampon"));
        }
        let pas = v.pas.unwrap_or(element);
        if pas < element || pas > PAS_MAX {
            return Err(format!("vue {vk} : pas refusé"));
        }
        if nombre == 0 {
            return Ok(Brut {
                octets: Vec::new(),
                pas: pas as usize,
                element: element as usize,
                composante: a.composante,
                nombre: 0,
            });
        }
        let etendue = pas
            .checked_mul(a.count - 1)
            .and_then(|x| x.checked_add(element))
            .ok_or("accesseur hors bornes")?;
        let fin = a.decalage.checked_add(etendue).ok_or("accesseur hors bornes")?;
        if fin > v.longueur {
            return Err(format!("accesseur {k} hors de sa vue"));
        }
        let debut = bin
            .debut
            .checked_add(v.decalage)
            .and_then(|x| x.checked_add(a.decalage))
            .ok_or("accesseur hors bornes")?;
        let mut octets = vec![0u8; etendue as usize];
        self.r
            .seek(SeekFrom::Start(debut))
            .and_then(|_| self.r.read_exact(&mut octets))
            .map_err(|e| format!("accesseur {k} : lecture : {e}"))?;
        Ok(Brut {
            octets,
            pas: pas as usize,
            element: element as usize,
            composante: a.composante,
            nombre,
        })
    }

    fn positions(&mut self, k: usize, m: &Affine) -> Result<Vec<[f64; 3]>, String> {
        self.positions_genre(k, m, Genre::Positions)
    }

    fn positions_genre(&mut self, k: usize, m: &Affine, genre: Genre) -> Result<Vec<[f64; 3]>, String> {
        let Brut {
            octets: o,
            pas,
            nombre: n,
            ..
        } = self.octets(k, genre)?;
        if genre == Genre::PositionsPorte {
            self.sommets_portes += n;
        } else {
            self.sommets += n;
        }
        let f = |i: usize| f64::from(f32::from_le_bytes([o[i], o[i + 1], o[i + 2], o[i + 3]]));
        let mut sortie = Vec::with_capacity(n);
        for e in 0..n {
            let i = e * pas;
            let p = [f(i), f(i + 4), f(i + 8)];
            if !p.iter().all(|v| v.is_finite()) {
                return Err(format!("accesseur {k} : coordonnée non finie"));
            }
            let q = appliquer(m, p);
            if !q.iter().all(|v| v.is_finite()) {
                return Err(format!(
                    "accesseur {k} : coordonnée non finie après transformation"
                ));
            }
            sortie.push(q);
        }
        Ok(sortie)
    }

    fn indices(&mut self, k: usize) -> Result<Vec<u32>, String> {
        let Brut {
            octets: o,
            pas,
            element,
            composante,
            nombre: n,
        } = self.octets(k, Genre::Indices)?;
        let mut sortie = Vec::with_capacity(n);
        for e in 0..n {
            let i = e * pas;
            sortie.push(match (composante, element) {
                (5121, 1) => u32::from(o[i]),
                (5123, 2) => u32::from(u16::from_le_bytes([o[i], o[i + 1]])),
                _ => u32::from_le_bytes([o[i], o[i + 1], o[i + 2], o[i + 3]]),
            });
        }
        Ok(sortie)
    }

    /// Triangles des primitives du maillage `mk` retenues par `garder`.
    fn maillage(
        &mut self,
        mk: usize,
        m: &Affine,
        garder: impl Fn(&Primitive) -> bool,
        sortie: &mut Vec<[[f64; 3]; 3]>,
    ) -> Result<(), String> {
        let json = self.json;
        let maillage = json
            .meshes
            .get(mk)
            .ok_or_else(|| format!("maillage {mk} absent"))?;
        for p in maillage.primitives.iter().filter(|p| garder(p)) {
            if p.mode.unwrap_or(MODE_TRIANGLES) != MODE_TRIANGLES {
                return Err(format!("maillage {mk} : mode autre que triangles refusé"));
            }
            let pk = p
                .attributes
                .position
                .ok_or_else(|| format!("maillage {mk} sans positions"))?;
            let pos = self.positions(pk, m)?;
            let idx = match p.indices {
                Some(ik) => self.indices(ik)?,
                None => {
                    if pos.len() / 3 > self.limites.triangles.saturating_sub(self.triangles) {
                        return Err(format!(
                            "plus de {} triangles dans les maillages -col",
                            self.limites.triangles
                        ));
                    }
                    (0..pos.len() as u32).collect()
                }
            };
            if !idx.len().is_multiple_of(3) {
                return Err(format!("maillage {mk} : indices non multiples de 3"));
            }
            for t in idx.as_chunks::<3>().0 {
                let s = |i: u32| {
                    pos.get(i as usize)
                        .copied()
                        .ok_or_else(|| format!("maillage {mk} : indice {i} hors bornes"))
                };
                sortie.push([s(t[0])?, s(t[1])?, s(t[2])?]);
            }
            self.triangles += idx.len() / 3;
        }
        Ok(())
    }

    /// Positions des primitives en triangles du maillage visuel `mk` (porte sans `-col`) ; les autres modes sont
    /// ignorés (pas une surface).
    fn points_porte(&mut self, mk: usize, m: &Affine, porte: &mut PorteEnCours) -> Result<(), String> {
        let json = self.json;
        let maillage = json
            .meshes
            .get(mk)
            .ok_or_else(|| format!("maillage {mk} absent"))?;
        for p in &maillage.primitives {
            if p.mode.unwrap_or(MODE_TRIANGLES) != MODE_TRIANGLES {
                continue;
            }
            let pk = p
                .attributes
                .position
                .ok_or_else(|| format!("maillage {mk} sans positions"))?;
            for q in self.positions_genre(pk, m, Genre::PositionsPorte)? {
                porte.ajouter(q);
            }
        }
        Ok(())
    }
}

/// En-tête GLB et bloc JSON, bornés par `limites` : (JSON, longueur totale annoncée, longueur du JSON).
fn lire_bloc_json<R: Read + Seek>(
    r: &mut R,
    taille: u64,
    limites: &LimitesGlb,
) -> Result<(Vec<u8>, u64, u64), String> {
    if taille > limites.taille_fichier {
        return Err(format!(
            "fichier trop gros (max {} octets)",
            limites.taille_fichier
        ));
    }
    r.seek(SeekFrom::Start(0)).map_err(|e| format!("lecture : {e}"))?;
    if lire_u32(r)? != MAGIE {
        return Err("pas un fichier glb".into());
    }
    if lire_u32(r)? != 2 {
        return Err("version glb autre que 2".into());
    }
    let longueur = u64::from(lire_u32(r)?);
    if !(20..=taille).contains(&longueur) {
        return Err("longueur glb incohérente".into());
    }
    let longueur_json = u64::from(lire_u32(r)?);
    if lire_u32(r)? != BLOC_JSON {
        return Err("premier bloc autre que JSON".into());
    }
    if longueur_json > limites.octets_json as u64 || 20 + longueur_json > longueur {
        return Err("bloc JSON trop long".into());
    }
    let mut texte = vec![0u8; longueur_json as usize];
    r.read_exact(&mut texte).map_err(|e| format!("lecture : {e}"))?;
    Ok((texte, longueur, longueur_json))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct JsonUris {
    images: Vec<ImageUri>,
    buffers: Vec<Tampon>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ImageUri {
    uri: Option<String>,
}

/// Fichiers externes d'un modèle `.glb` : `uri` des images et des tampons qui ne sont pas des `data:`, tels
/// qu'écrits (relatifs au dossier du modèle, non vérifiés : l'appelant les contrôle). Lit seulement l'en-tête et
/// le JSON, avec les mêmes plafonds que [`lire_modele`].
pub fn uris_externes<R: Read + Seek>(
    r: &mut R,
    taille: u64,
    limites: &LimitesGlb,
) -> Result<Vec<String>, String> {
    let (texte, _, _) = lire_bloc_json(r, taille, limites)?;
    let json: JsonUris = serde_json::from_slice(&texte).map_err(|e| format!("JSON illisible : {e}"))?;
    Ok(json
        .images
        .into_iter()
        .filter_map(|i| i.uri)
        .chain(json.buffers.into_iter().filter_map(|b| b.uri))
        .filter(|u| !u.starts_with("data:"))
        .collect())
}

/// En-tête, JSON typé et bloc binaire (facultatif, juste après le JSON) d'un `.glb` de `taille` octets.
fn ouvrir<R: Read + Seek>(
    r: &mut R,
    taille: u64,
    limites: &LimitesGlb,
) -> Result<(Json, Option<Bin>), String> {
    let (texte, longueur, longueur_json) = lire_bloc_json(r, taille, limites)?;
    let json: Json = serde_json::from_slice(&texte).map_err(|e| format!("JSON illisible : {e}"))?;
    drop(texte);
    let apres = 20 + longueur_json;
    let bin = if apres + 8 <= longueur {
        let l = u64::from(lire_u32(r)?);
        let genre = lire_u32(r)?;
        (genre == BLOC_BIN && apres + 8 + l <= longueur).then_some(Bin {
            debut: apres + 8,
            longueur: l,
        })
    } else {
        None
    };
    Ok((json, bin))
}

/// Parent de chaque nœud (`None` : racine). Un parent au plus par nœud : l'arbre ne peut pas boucler depuis une
/// racine. Refus au-delà de [`LimitesGlb::noeuds`].
fn parents(json: &Json, limites: &LimitesGlb) -> Result<Vec<Option<usize>>, String> {
    let n = json.nodes.len();
    if n > limites.noeuds {
        return Err(format!("plus de {} nœuds", limites.noeuds));
    }
    let mut parent = vec![None; n];
    for (i, noeud) in json.nodes.iter().enumerate() {
        for &c in &noeud.children {
            if c >= n || c == i {
                return Err(format!("nœud {i} : enfant {c} refusé"));
            }
            if parent[c].replace(i).is_some() {
                return Err(format!("nœud {c} : deux parents"));
            }
        }
    }
    Ok(parent)
}

/// Nœud d'un modèle, lu par [`lire_noeuds`] : nom, place dans l'arbre, repère dans le modèle, et triangles de son
/// maillage `-col` s'il en a un. Sert aux contrats par nom de nœud (pièces et sockets des objets du décor :
/// `mcf_destruction`). Ce lecteur ne connaît pas ces contrats : il donne les nœuds, l'appelant applique ses règles.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct NoeudGlb {
    /// Nom du nœud (128 caractères au plus ; vide si le nœud n'a pas de nom).
    pub nom: String,
    /// Indice du nœud dans le fichier (`nodes[k]`).
    pub indice: usize,
    /// Indice du nœud parent dans le fichier (`None` : racine).
    pub parent: Option<usize>,
    /// Origine du nœud, repère du modèle.
    pub origine: [f64; 3],
    /// Axes X, Y, Z du nœud dans le repère du modèle, rendus unitaires et orthogonaux (Gram-Schmidt, dans cet
    /// ordre). `None` : repère dégénéré (échelle nulle).
    pub axes: Option<[[f64; 3]; 3]>,
    /// Triangles du maillage de collision, repère du modèle, si le nom du nœud contient `-col`, si le nœud a un
    /// maillage et si la lecture des `-col` est demandée. Mêmes règles et plafonds que [`MaillageCol::triangles`].
    pub col: Option<Vec<[[f64; 3]; 3]>>,
}

/// Lit les nœuds d'un `.glb` de `taille` octets, dans l'ordre du parcours de l'arbre (fixe pour un fichier donné).
/// `cols` : lire aussi les triangles des nœuds `-col` (plafonds [`LimitesGlb::sommets`] et
/// [`LimitesGlb::triangles`]) ; sinon seuls l'en-tête et le JSON sont lus. Un nœud hors de toute racine (boucle)
/// n'est pas rendu.
pub fn lire_noeuds<R: Read + Seek>(
    r: &mut R,
    taille: u64,
    limites: &LimitesGlb,
    cols: bool,
) -> Result<Vec<NoeudGlb>, String> {
    let (json, bin) = ouvrir(r, taille, limites)?;
    let parent = parents(&json, limites)?;
    let n = json.nodes.len();
    let mut lecteur = Lecteur {
        r,
        json: &json,
        bin,
        limites,
        sommets: 0,
        triangles: 0,
        sommets_portes: 0,
    };
    let mut sortie = Vec::new();
    // Même parcours que [`lire_modele`] : en profondeur, racines par ordre décroissant sur la pile.
    let mut pile: Vec<(usize, Affine, usize)> = (0..n)
        .rev()
        .filter(|&i| parent[i].is_none())
        .map(|i| (i, IDENTITE, 1))
        .collect();
    while let Some((i, m_parent, profondeur)) = pile.pop() {
        if profondeur > limites.profondeur {
            return Err(format!("arbre des nœuds plus profond que {}", limites.profondeur));
        }
        let noeud = &json.nodes[i];
        let m = composer(&m_parent, &locale(noeud).map_err(|e| format!("nœud {i} : {e}"))?);
        let origine = [m[0][3], m[1][3], m[2][3]];
        if !origine.iter().all(|v| v.is_finite()) {
            return Err(format!("nœud {i} : origine non finie"));
        }
        let col = match noeud.mesh {
            Some(mk) if cols && noeud.name.as_deref().unwrap_or("").contains("-col") => {
                let mut triangles = Vec::new();
                lecteur.maillage(mk, &m, |_| true, &mut triangles)?;
                Some(triangles)
            }
            _ => None,
        };
        sortie.push(NoeudGlb {
            nom: nom_court(noeud),
            indice: i,
            parent: parent[i],
            origine,
            axes: orthonormer([
                [m[0][0], m[1][0], m[2][0]],
                [m[0][1], m[1][1], m[2][1]],
                [m[0][2], m[1][2], m[2][2]],
            ]),
            col,
        });
        for &c in noeud.children.iter().rev() {
            pile.push((c, m, profondeur + 1));
        }
    }
    Ok(sortie)
}

/// [`lire_noeuds`] sur des octets en mémoire (tests, fuzzing).
pub fn lire_noeuds_octets(octets: &[u8], limites: &LimitesGlb, cols: bool) -> Result<Vec<NoeudGlb>, String> {
    lire_noeuds(
        &mut std::io::Cursor::new(octets),
        octets.len() as u64,
        limites,
        cols,
    )
}

/// Lit un `.glb` de `taille` octets : maillages `-col`, vitres et portes animables (repère, mouvement, boîte).
/// L'extra `mcf_cassable` n'est pas lu : [`ModeleGlb::panneaux`] est vide ([`lire_modele_panneaux`]).
pub fn lire_modele<R: Read + Seek>(
    r: &mut R,
    taille: u64,
    limites: &LimitesGlb,
) -> Result<ModeleGlb, String> {
    lire(r, taille, limites, false).map(|(m, _)| m)
}

/// [`lire_modele`], et les panneaux cassables du modèle ([`PanneauGlb`], extra `mcf_cassable`). Rend aussi les avis
/// de refus (nœud, raison), en nombre borné. [`ModeleGlb::cols`] et [`ModeleGlb::portes`] sont ceux de
/// [`lire_modele`], sans différence : un panneau refusé reste un mur, et un panneau accepté garde ses maillages dans
/// `cols`. Aucune lecture en plus dans le fichier : la boîte d'un panneau vient des triangles déjà lus.
///
/// Refus d'un panneau (le modèle reste lu) : extra non valide ; nœud de porte animable, ou sous une porte ; nœud
/// sous un autre panneau (ses maillages vont au panneau du dessus) ; aucun `-col` fixe ni vitre sous le nœud ;
/// boîte hors bornes ([`BORNES_COTE_PANNEAU_M`], [`EPAISSEUR_PANNEAU_MAX_M`]) ; plus de
/// [`PANNEAUX_PAR_MODELE_MAX`] panneaux ; modèle sans `-col` fixe (bloc plein).
pub fn lire_modele_panneaux<R: Read + Seek>(
    r: &mut R,
    taille: u64,
    limites: &LimitesGlb,
) -> Result<(ModeleGlb, Vec<String>), String> {
    lire(r, taille, limites, true)
}

/// Lecture commune de [`lire_modele`] et de [`lire_modele_panneaux`]. `avec_panneaux` faux : l'extra
/// `mcf_cassable` n'est pas regardé, le chemin est celui d'avant l'étape 8.
fn lire<R: Read + Seek>(
    r: &mut R,
    taille: u64,
    limites: &LimitesGlb,
    avec_panneaux: bool,
) -> Result<(ModeleGlb, Vec<String>), String> {
    let (json, bin) = ouvrir(r, taille, limites)?;
    let parent = parents(&json, limites)?;
    let n = json.nodes.len();
    // Portes animables qui ont un `-col` à elles (le plus proche ancêtre animable du `-col`, ou lui-même) : leur
    // boîte vient de ce `-col`, pas du maillage visuel. Remontée bornée (une boucle sans racine n'est pas visitée).
    let mut avec_col = vec![false; n];
    for (j, noeud) in json.nodes.iter().enumerate() {
        if noeud.mesh.is_none() || !noeud.name.as_deref().unwrap_or("").contains("-col") {
            continue;
        }
        let mut a = Some(j);
        for _ in 0..=limites.profondeur {
            let Some(k) = a else { break };
            if animable(&json.nodes[k]) {
                avec_col[k] = true;
                break;
            }
            a = parent[k];
        }
    }
    let mut lecteur = Lecteur {
        r,
        json: &json,
        bin,
        limites,
        sommets: 0,
        triangles: 0,
        sommets_portes: 0,
    };
    let mut sortie = Vec::new();
    let mut vitres = Vec::new();
    let mut portes: Vec<PorteEnCours> = Vec::new();
    let mut panneaux: Vec<PanneauEnCours> = Vec::new();
    let mut avis = AvisPanneaux::default();
    // Vitre : primitive en triangles, matériau de verre (une primitive d'un autre mode est ignorée, pas refusée :
    // elle n'est pas un mur).
    let est_vitre = |p: &Primitive| {
        p.mode.unwrap_or(MODE_TRIANGLES) == MODE_TRIANGLES
            && p.material
                .and_then(|k| json.materials.get(k))
                .and_then(|x| x.name.as_deref())
                .is_some_and(verre)
    };
    // Parcours en profondeur, racines par ordre décroissant sur la pile : ordre de visite fixe pour un fichier.
    // (nœud, transformation du parent, nom de la porte animable au-dessus, porte en cours de lecture, panneau en
    // cours de lecture, profondeur).
    type Visite = (usize, Affine, Option<String>, Option<usize>, Option<usize>, usize);
    let mut pile: Vec<Visite> = (0..n)
        .rev()
        .filter(|&i| parent[i].is_none())
        .map(|i| (i, IDENTITE, None, None, None, 1))
        .collect();
    while let Some((i, m_parent, porte, porte_lue, panneau, profondeur)) = pile.pop() {
        if profondeur > limites.profondeur {
            return Err(format!("arbre des nœuds plus profond que {}", limites.profondeur));
        }
        let noeud = &json.nodes[i];
        let m = composer(&m_parent, &locale(noeud).map_err(|e| format!("nœud {i} : {e}"))?);
        let nom = noeud.name.as_deref().unwrap_or("");
        // Porte de ce nœud et de sa descendance : la sienne s'il est animable (aucune si son mouvement est
        // illisible), sinon celle du parent.
        let porte_lue = if animable(noeud) {
            PorteEnCours::de(noeud, i, &m_parent, &m, avec_col[i]).map(|p| {
                portes.push(p);
                portes.len() - 1
            })
        } else {
            porte_lue
        };
        // Panneau de ce nœud et de sa descendance : le sien si son extra est valide, sinon celui du parent.
        let panneau = match extra_panneau(noeud).filter(|_| avec_panneaux) {
            None => panneau,
            Some(extra) => {
                let refus = if panneau.is_some() {
                    Err("nœud sous un autre panneau cassable".to_owned())
                } else if animable(noeud) {
                    Err("nœud de porte animable : il reste une porte".to_owned())
                } else if porte.is_some() {
                    Err("nœud sous une porte animable".to_owned())
                } else {
                    seuil_panneau(extra).and_then(|seuil| {
                        orthonormer([
                            [m[0][0], m[1][0], m[2][0]],
                            [m[0][1], m[1][1], m[2][1]],
                            [m[0][2], m[1][2], m[2][2]],
                        ])
                        .map(|axes| (seuil, axes))
                        .ok_or_else(|| "repère du nœud dégénéré".to_owned())
                    })
                };
                match refus {
                    Ok((seuil, axes)) => {
                        panneaux.push(PanneauEnCours {
                            noeud: nom_court(noeud),
                            indice: i,
                            origine: [m[0][3], m[1][3], m[2][3]],
                            axes,
                            seuil,
                            min: [f64::INFINITY; 3],
                            max: [f64::NEG_INFINITY; 3],
                            points: 0,
                            cols: Vec::new(),
                            vitres: Vec::new(),
                        });
                        Some(panneaux.len() - 1)
                    }
                    Err(raison) => {
                        avis.refuser(&nom_court(noeud), i, &raison);
                        panneau
                    }
                }
            }
        };
        if let (Some(k), Some(mk)) = (porte_lue, noeud.mesh)
            && !portes[k].avec_col
        {
            lecteur.points_porte(mk, &m, &mut portes[k])?;
        }
        if nom.contains("-col")
            && let Some(mk) = noeud.mesh
        {
            let mut triangles = Vec::new();
            lecteur.maillage(mk, &m, |_| true, &mut triangles)?;
            if let Some(k) = porte_lue
                && portes[k].avec_col
            {
                triangles.iter().flatten().for_each(|p| portes[k].ajouter(*p));
            }
            let est_ouvrant = porte.is_some() || ouvrant(nom);
            // Un `-col` d'ouvrant n'est jamais un mur : il n'entre pas dans un panneau.
            if let Some(k) = panneau
                && !est_ouvrant
            {
                panneaux[k].ajouter(&triangles);
                panneaux[k].cols.push(sortie.len());
            }
            sortie.push(MaillageCol {
                nom: nom_court(noeud),
                ouvrant: est_ouvrant,
                porte: porte.clone(),
                triangles,
            });
        } else if let Some(mk) = noeud.mesh
            && porte.is_none()
            && !animable(noeud)
            && !ouvrant(nom)
        {
            let mut triangles = Vec::new();
            lecteur.maillage(mk, &m, est_vitre, &mut triangles)?;
            if !triangles.is_empty() {
                if let Some(k) = panneau {
                    panneaux[k].ajouter(&triangles);
                    panneaux[k].vitres.push(vitres.len());
                }
                vitres.push(MaillageCol {
                    nom: format!("{} #vitres", nom_court(noeud)),
                    ouvrant: false,
                    porte: None,
                    triangles,
                });
            }
        }
        // La porte se transmet à toute la descendance ; une porte animable plus bas la remplace.
        let porte_enfants = if animable(noeud) {
            Some(nom_court(noeud))
        } else {
            porte
        };
        for &c in noeud.children.iter().rev() {
            pile.push((c, m, porte_enfants.clone(), porte_lue, panneau, profondeur + 1));
        }
    }
    // Vitres seulement si le modèle a un `-col` fixe : sinon il reste un bloc plein (E-42).
    let mut base_vitres = None;
    if sortie.iter().any(|c| !c.ouvrant && !c.triangles.is_empty()) {
        base_vitres = Some(sortie.len());
        sortie.extend(vitres);
    }
    // Panneaux : contrôle de la boîte, puis plafond par modèle. Un refus ne change pas `sortie`.
    let mut finis = Vec::new();
    for p in panneaux {
        let (nom, indice) = (p.noeud.clone(), p.indice);
        match p.finir(base_vitres) {
            Ok(p) if finis.len() < PANNEAUX_PAR_MODELE_MAX => finis.push(p),
            Ok(_) => avis.refuser(
                &nom,
                indice,
                &format!("plus de {PANNEAUX_PAR_MODELE_MAX} panneaux dans le modèle"),
            ),
            Err(raison) => avis.refuser(&nom, indice, &raison),
        }
    }
    // Règle de Boss (étape 9a de la destruction) : un `-col` sort de l'index fixe seulement s'il appartient à un
    // panneau accepté, et le reste du modèle garde ses murs. Le modèle doit donc garder un `-col` fixe non vide hors
    // de ses panneaux acceptés. Les vitres ne comptent pas : sans `-col` fixe, un modèle est un bloc plein (E-42).
    // Sinon tous ses panneaux sont refusés : ils restent des murs, et le modèle n'a pas de trou.
    if !finis.is_empty() {
        let mut pris = vec![false; base_vitres.unwrap_or(sortie.len())];
        for &k in finis.iter().flat_map(|p| &p.cols) {
            if let Some(x) = pris.get_mut(k) {
                *x = true;
            }
        }
        let reste = sortie
            .iter()
            .zip(&pris)
            .any(|(col, pris)| !pris && !col.ouvrant && !col.triangles.is_empty());
        if !reste {
            for p in finis.drain(..) {
                avis.refuser(
                    &p.noeud,
                    p.indice,
                    "modèle sans -col fixe hors des panneaux cassables",
                );
            }
        }
    }
    Ok((
        ModeleGlb {
            cols: sortie,
            portes: portes.into_iter().filter_map(PorteEnCours::finir).collect(),
            panneaux: finis,
        },
        avis.finir(),
    ))
}

/// Lit les maillages `-col` (et vitres) d'un `.glb` de `taille` octets : [`lire_modele`] sans les portes.
pub fn lire_collisions<R: Read + Seek>(
    r: &mut R,
    taille: u64,
    limites: &LimitesGlb,
) -> Result<Vec<MaillageCol>, String> {
    lire_modele(r, taille, limites).map(|m| m.cols)
}

/// [`lire_modele`] sur des octets en mémoire (tests, fuzzing).
pub fn lire_modele_octets(octets: &[u8], limites: &LimitesGlb) -> Result<ModeleGlb, String> {
    lire_modele(&mut std::io::Cursor::new(octets), octets.len() as u64, limites)
}

/// [`lire_collisions`] sur des octets en mémoire (tests, fuzzing).
pub fn lire_collisions_octets(octets: &[u8], limites: &LimitesGlb) -> Result<Vec<MaillageCol>, String> {
    lire_modele_octets(octets, limites).map(|m| m.cols)
}

/// [`lire_modele_panneaux`] sur des octets en mémoire (tests, fuzzing).
pub fn lire_modele_panneaux_octets(
    octets: &[u8],
    limites: &LimitesGlb,
) -> Result<(ModeleGlb, Vec<String>), String> {
    lire_modele_panneaux(&mut std::io::Cursor::new(octets), octets.len() as u64, limites)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Écrit un `.glb` : JSON (complété par des espaces) puis bloc binaire (complété par des zéros).
    pub(crate) fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
        let mut j = json.as_bytes().to_vec();
        while !j.len().is_multiple_of(4) {
            j.push(b' ');
        }
        let mut b = bin.to_vec();
        while !b.len().is_multiple_of(4) {
            b.push(0);
        }
        let total = 12 + 8 + j.len() + if b.is_empty() { 0 } else { 8 + b.len() };
        let mut o = Vec::with_capacity(total);
        for v in [MAGIE, 2, total as u32, j.len() as u32, BLOC_JSON] {
            o.extend_from_slice(&v.to_le_bytes());
        }
        o.extend_from_slice(&j);
        if !b.is_empty() {
            o.extend_from_slice(&(b.len() as u32).to_le_bytes());
            o.extend_from_slice(&BLOC_BIN.to_le_bytes());
            o.extend_from_slice(&b);
        }
        o
    }

    /// Positions (`f32`) puis indices (`u16`) : octets du bloc binaire et longueurs.
    pub(crate) fn tampon(pos: &[[f32; 3]], idx: &[u16]) -> (Vec<u8>, usize, usize) {
        let mut b = Vec::new();
        for p in pos {
            for v in p {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
        let lp = b.len();
        for i in idx {
            b.extend_from_slice(&i.to_le_bytes());
        }
        (b.clone(), lp, b.len() - lp)
    }

    /// JSON d'un modèle : `noeuds` (texte JSON des nœuds), un maillage 0 sur les accesseurs 0 (positions) et 1
    /// (indices `u16`).
    pub(crate) fn json(noeuds: &str, nb_pos: usize, lp: usize, nb_idx: usize, li: usize) -> String {
        format!(
            r#"{{"asset":{{"version":"2.0"}},"nodes":{noeuds},
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}],
            "accessors":[{{"bufferView":0,"componentType":5126,"count":{nb_pos},"type":"VEC3"}},
                         {{"bufferView":1,"componentType":5123,"count":{nb_idx},"type":"SCALAR"}}],
            "bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{lp}}},
                           {{"buffer":0,"byteOffset":{lp},"byteLength":{li}}}],
            "buffers":[{{"byteLength":{}}}]}}"#,
            lp + li
        )
    }

    fn carre() -> (Vec<u8>, usize, usize) {
        tampon(
            &[
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, -1.0],
                [0.0, 0.0, -1.0],
            ],
            &[0, 1, 2, 0, 2, 3],
        )
    }

    fn modele(noeuds: &str) -> Vec<u8> {
        let (b, lp, li) = carre();
        glb(&json(noeuds, 4, lp, 6, li), &b)
    }

    #[test]
    fn uris_externes_hors_data() {
        let json = concat!(
            r#"{"asset":{"version":"2.0"},"#,
            r#""images":[{"uri":"../_textures/brique.jpg"},{"uri":"data:image/png;base64,AA=="},{"bufferView":0}],"#,
            r#""buffers":[{"byteLength":4,"uri":"maison.bin"},{"byteLength":4}]}"#
        );
        let octets = glb(json, &[0; 4]);
        let mut c = std::io::Cursor::new(&octets);
        let uris = uris_externes(&mut c, octets.len() as u64, &LimitesGlb::default()).expect("uris");
        assert_eq!(
            uris,
            vec!["../_textures/brique.jpg".to_owned(), "maison.bin".to_owned()]
        );
        let mut pas_glb = std::io::Cursor::new(b"pas un glb du tout".to_vec());
        assert!(uris_externes(&mut pas_glb, 18, &LimitesGlb::default()).is_err());
    }

    #[test]
    fn lit_un_col_et_ignore_le_reste() {
        let o = modele(r#"[{"name":"Mur-col","mesh":0},{"name":"Visuel","mesh":0}]"#);
        let m = lire_collisions_octets(&o, &LimitesGlb::default()).expect("lu");
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].nom, "Mur-col");
        assert!(!m[0].ouvrant && m[0].porte.is_none());
        assert_eq!(m[0].triangles.len(), 2);
        assert_eq!(
            m[0].triangles[0],
            [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, -1.0]]
        );
    }

    #[test]
    fn compose_les_transformations_et_repere_les_portes() {
        // Parent animable : translation (10, 0, 0) puis quart de tour autour de Y ; enfant : échelle 2.
        let o = modele(
            r#"[{"name":"Pivot","translation":[10,0,0],"rotation":[0,0.7071067811865476,0,0.7071067811865476],
                 "extras":{"hinge_axis":"Z","open_angle_deg":90},"children":[1]},
                {"name":"Porte_01-col","mesh":0,"scale":[2,2,2]}]"#,
        );
        let m = lire_collisions_octets(&o, &LimitesGlb::default()).expect("lu");
        assert_eq!(m.len(), 1);
        assert!(m[0].ouvrant);
        assert_eq!(m[0].porte.as_deref(), Some("Pivot"));
        // (1, 0, 0) × 2 = (2, 0, 0), tourné de 90° autour de Y : (0, 0, −2), puis + (10, 0, 0).
        let p = m[0].triangles[0][1];
        assert!(
            (p[0] - 10.0).abs() < 1e-9 && p[1].abs() < 1e-9 && (p[2] + 2.0).abs() < 1e-9,
            "{p:?}"
        );
    }

    /// Règle B (Boss, 2026-12-10) : ouvrant = sous une porte animable (même loin, alias du Studio compris) OU nom de
    /// porte. Un `-col` sans porte animable ni nom de porte est fixe.
    #[test]
    fn ouvrant_sous_porte_animable_ou_par_le_nom() {
        let o = modele(
            r#"[{"name":"maison_portes-col","mesh":0},
                {"name":"Door_1","extras":{"type":"rotation","angle_ouvert_deg":-90,"axe":[0,0,1]},"children":[2]},
                {"name":"Groupe","children":[3]},
                {"name":"Panneau-col","mesh":0},
                {"name":"maison_fermetures-col","mesh":0}]"#,
        );
        let m = lire_collisions_octets(&o, &LimitesGlb::default()).expect("lu");
        let par_nom = |n: &str| m.iter().find(|c| c.nom == n).expect(n);
        let nomme = par_nom("maison_portes-col");
        assert!(
            nomme.ouvrant && nomme.porte.is_none(),
            "nom de porte sans porte animable : ouvrant"
        );
        let sous = par_nom("Panneau-col");
        assert!(
            sous.ouvrant,
            "sous une porte animable (petit-enfant) : ouvrant, quel que soit le nom"
        );
        assert_eq!(sous.porte.as_deref(), Some("Door_1"));
        let fixe = par_nom("maison_fermetures-col");
        assert!(
            !fixe.ouvrant && fixe.porte.is_none(),
            "ni porte animable ni nom de porte : fixe"
        );
    }

    /// Modèle à trois maillages sur les mêmes accesseurs (carré) : 0 sans matériau, 1 en verre (`M_Glass`, une
    /// primitive en triangles et une en lignes), 2 en béton.
    fn modele_vitre(noeuds: &str) -> Vec<u8> {
        let (b, lp, li) = carre();
        let j = json(noeuds, 4, lp, 6, li).replacen(
            r#""meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1}]}],"#,
            r#""meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1}]},
                {"primitives":[{"attributes":{"POSITION":0},"indices":1,"material":0},
                               {"attributes":{"POSITION":0},"indices":1,"material":0,"mode":1}]},
                {"primitives":[{"attributes":{"POSITION":0},"indices":1,"material":1}]}],
            "materials":[{"name":"M_Glass"},{"name":"M_Concrete"}],"#,
            1,
        );
        assert!(j.contains("M_Glass"), "gabarit du JSON changé");
        glb(&j, &b)
    }

    /// Vitres = murs (C-2026-12-10-FENETRES) : le verre d'un nœud visuel fixe devient un `-col` fixe ; pas celui
    /// d'une porte (animable ou nommée), ni d'un modèle sans `-col` fixe (bloc plein, E-42).
    #[test]
    fn vitres_fixes_en_collision() {
        let o = modele_vitre(
            r#"[{"name":"Coque-col","mesh":0},
                {"name":"Facade","mesh":1},
                {"name":"Beton","mesh":2},
                {"name":"Door_1","mesh":1,"extras":{"hinge_axis":"Y"},"children":[4]},
                {"name":"Vitre_de_porte","mesh":1},
                {"name":"Shop_Door_02","mesh":1}]"#,
        );
        let m = lire_collisions_octets(&o, &LimitesGlb::default()).expect("lu");
        let noms: Vec<&str> = m.iter().map(|c| c.nom.as_str()).collect();
        assert_eq!(noms, ["Coque-col", "Facade #vitres"], "verre fixe seulement");
        let v = &m[1];
        assert!(!v.ouvrant && v.porte.is_none());
        assert_eq!(v.triangles.len(), 2, "primitive en lignes ignorée");
        // Sans `-col` fixe : pas de vitres (le modèle reste un bloc plein).
        let o = modele_vitre(r#"[{"name":"Door-col","mesh":0},{"name":"Facade","mesh":1}]"#);
        let m = lire_collisions_octets(&o, &LimitesGlb::default()).expect("lu");
        assert_eq!(m.len(), 1);
        assert!(m[0].ouvrant);
        // Les vitres comptent dans le plafond des triangles : refus explicite, pas de troncature.
        let o = modele_vitre(r#"[{"name":"Coque-col","mesh":0},{"name":"Facade","mesh":1}]"#);
        let lim = LimitesGlb {
            triangles: 3,
            ..LimitesGlb::default()
        };
        assert!(lire_collisions_octets(&o, &lim).is_err());
        assert!(verre("BANK_Vitrage.007") && verre("verre") && verre("MI_Glass") && !verre("M_Concrete"));
    }

    /// C-2026-12-10-OUVRANTS : une porte par nœud animable lisible ; repère du nœud, mouvement dans le modèle, boîte
    /// depuis le `-col` s'il existe, sinon depuis le maillage visuel ; mouvement illisible : pas de porte.
    #[test]
    fn portes_animables_boite_et_mouvement() {
        let o = modele(
            r#"[{"name":"Door_A","mesh":0,"translation":[10,0,0],
                  "rotation":[0,0.7071067811865476,0,0.7071067811865476],
                  "extras":{"hinge_axis":"Z","open_angle_deg":-90}},
                {"name":"Door_B","mesh":0,"extras":{"type":"translation","axe":[1,0,0],"course_m":"0.8"},
                  "children":[2]},
                {"name":"Door_B-col","mesh":0,"scale":[2,2,2]},
                {"name":"Door_C","mesh":0,"extras":{"hinge_axis":"W","open_angle_deg":90}},
                {"name":"Volet","mesh":0,"extras":{"open_mode":"roll","roll_axis":"Z","open_scale":0.04}}]"#,
        );
        let m = lire_modele_octets(&o, &LimitesGlb::default()).expect("lu");
        let noms: Vec<&str> = m.portes.iter().map(|p| p.noeud.as_str()).collect();
        assert_eq!(noms, ["Door_A", "Door_B", "Volet"], "Door_C : axe illisible");
        let proche = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9);
        // Door_A : quart de tour autour de Y (+X du nœud → −Z du modèle), boîte du visuel dans le repère du nœud.
        let a = &m.portes[0];
        assert_eq!((a.indice, a.depuis_col), (0, false));
        assert!(proche(a.pivot, [10.0, 0.0, 0.0]));
        assert!(
            proche(a.axes[0], [0.0, 0.0, -1.0]) && proche(a.axes[2], [1.0, 0.0, 0.0]),
            "{:?}",
            a.axes
        );
        assert!(
            proche(a.boite[0], [0.0, 0.0, -1.0]) && proche(a.boite[1], [1.0, 0.0, 0.0]),
            "{:?}",
            a.boite
        );
        let MouvementGlb::Rotation { axe, angle_rad } = a.mouvement else {
            panic!("{:?}", a.mouvement)
        };
        assert!(proche(axe, [0.0, 1.0, 0.0]) && (angle_rad + std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        // Door_B : la boîte vient du `-col` (échelle 2), pas du visuel ; alias du Studio, course en texte.
        let b = &m.portes[1];
        assert!(b.depuis_col);
        assert!(
            proche(b.boite[0], [0.0, 0.0, -2.0]) && proche(b.boite[1], [2.0, 0.0, 0.0]),
            "{:?}",
            b.boite
        );
        let MouvementGlb::Translation { deplacement } = b.mouvement else {
            panic!("{:?}", b.mouvement)
        };
        assert!(proche(deplacement, [0.8, 0.0, 0.0]), "{deplacement:?}");
        assert_eq!(
            m.portes[2].mouvement,
            MouvementGlb::Enroulement {
                axe: [0.0, 1.0, 0.0],
                echelle: 0.04
            }
        );
        // Le `-col` de la porte reste un ouvrant (jamais un mur).
        assert_eq!(m.cols.len(), 1);
        assert!(m.cols[0].ouvrant && m.cols[0].porte.as_deref() == Some("Door_B"));
        // Plafond à part des maillages visuels des portes : 2 portes sans `-col` lues (8 sommets).
        let lim = LimitesGlb {
            sommets_portes: 7,
            ..LimitesGlb::default()
        };
        let e = lire_modele_octets(&o, &lim).expect_err("plafond des portes");
        assert!(e.contains("portes"), "{e}");
        // Il ne touche pas le plafond des `-col` : 4 sommets de `-col` seulement.
        let lim = LimitesGlb {
            sommets: 4,
            ..LimitesGlb::default()
        };
        assert!(lire_modele_octets(&o, &lim).is_ok());
    }

    #[test]
    fn matrice_colonnes_d_abord() {
        let o = modele(r#"[{"name":"A-col","mesh":0,"matrix":[1,0,0,0, 0,1,0,0, 0,0,1,0, 5,6,7,1]}]"#);
        let m = lire_collisions_octets(&o, &LimitesGlb::default()).expect("lu");
        assert_eq!(m[0].triangles[0][0], [5.0, 6.0, 7.0]);
    }

    #[test]
    fn refuse_les_fichiers_pieges() {
        let lim = LimitesGlb::default();
        let (b, lp, li) = carre();
        let ok = json(r#"[{"name":"A-col","mesh":0}]"#, 4, lp, 6, li);
        let cas: Vec<(&str, Vec<u8>)> = vec![
            ("vide", Vec::new()),
            ("magie", {
                let mut o = glb(&ok, &b);
                o[0] = b'x';
                o
            }),
            ("tronqué", {
                let o = glb(&ok, &b);
                o[..o.len() - 8].to_vec()
            }),
            ("indice hors bornes", {
                let (b, lp, li) = tampon(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], &[0, 1, 9]);
                glb(&json(r#"[{"name":"A-col","mesh":0}]"#, 3, lp, 3, li), &b)
            }),
            ("NaN", {
                let (b, lp, li) = tampon(
                    &[[f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
                    &[0, 1, 2],
                );
                glb(&json(r#"[{"name":"A-col","mesh":0}]"#, 3, lp, 3, li), &b)
            }),
            (
                "accesseur plus long que sa vue",
                glb(&json(r#"[{"name":"A-col","mesh":0}]"#, 40, lp, 6, li), &b),
            ),
            (
                "tampon externe",
                glb(
                    &ok.replace(r#"{"byteLength":"#, r#"{"uri":"x.bin","byteLength":"#),
                    &b,
                ),
            ),
            (
                "creux",
                glb(
                    &ok.replace(r#""type":"VEC3""#, r#""type":"VEC3","sparse":{}"#),
                    &b,
                ),
            ),
            (
                "lignes",
                glb(&ok.replace(r#""indices":1"#, r#""indices":1,"mode":1"#), &b),
            ),
            ("composante", glb(&ok.replace("5126", "5120"), &b)),
            (
                "pas énorme",
                glb(
                    &ok.replace(r#""byteLength":48}"#, r#""byteLength":48,"byteStride":4000}"#),
                    &b,
                ),
            ),
            (
                "décalage énorme",
                glb(
                    &ok.replace(
                        r#""bufferView":0,"#,
                        r#""bufferView":0,"byteOffset":18446744073709551000,"#,
                    ),
                    &b,
                ),
            ),
            ("deux parents", {
                let j = json(
                    r#"[{"children":[2]},{"children":[2]},{"name":"A-col","mesh":0}]"#,
                    4,
                    lp,
                    6,
                    li,
                );
                glb(&j, &b)
            }),
            (
                "boucle sur soi",
                glb(
                    &json(r#"[{"name":"A-col","mesh":0,"children":[0]}]"#, 4, lp, 6, li),
                    &b,
                ),
            ),
            (
                "maillage absent",
                glb(&json(r#"[{"name":"A-col","mesh":7}]"#, 4, lp, 6, li), &b),
            ),
            (
                "matrice infinie",
                glb(
                    &json(
                        r#"[{"name":"A-col","mesh":0,"scale":[1e308,1e308,1e308],"translation":[1e308,0,0]}]"#,
                        4,
                        lp,
                        6,
                        li,
                    ),
                    &b,
                ),
            ),
            ("JSON", glb("{", &b)),
            ("bloc JSON de longueur énorme", {
                let mut o = glb(&ok, &b);
                o[12..16].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
                o
            }),
            ("longueur totale énorme", {
                let mut o = glb(&ok, &b);
                o[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
                o
            }),
            ("version 1", {
                let mut o = glb(&ok, &b);
                o[4] = 1;
                o
            }),
        ];
        for (nom, o) in cas {
            assert!(lire_collisions_octets(&o, &lim).is_err(), "{nom} accepté");
        }
    }

    #[test]
    fn plafonds() {
        let o = modele(r#"[{"name":"A-col","mesh":0},{"name":"B-col","mesh":0}]"#);
        let lim = LimitesGlb {
            triangles: 3,
            ..LimitesGlb::default()
        };
        assert!(lire_collisions_octets(&o, &lim).is_err());
        let lim = LimitesGlb {
            sommets: 7,
            ..LimitesGlb::default()
        };
        assert!(lire_collisions_octets(&o, &lim).is_err());
        let lim = LimitesGlb {
            octets_json: 64,
            ..LimitesGlb::default()
        };
        assert!(lire_collisions_octets(&o, &lim).is_err());
        let lim = LimitesGlb {
            taille_fichier: 100,
            ..LimitesGlb::default()
        };
        assert!(lire_collisions_octets(&o, &lim).is_err());
        // Chaîne de 100 nœuds : profondeur refusée au-delà de 64.
        let noeuds: Vec<String> = (0..100)
            .map(|i| {
                if i < 99 {
                    format!(r#"{{"children":[{}]}}"#, i + 1)
                } else {
                    r#"{"name":"A-col","mesh":0}"#.into()
                }
            })
            .collect();
        let (b, lp, li) = carre();
        let o = glb(&json(&format!("[{}]", noeuds.join(",")), 4, lp, 6, li), &b);
        assert!(lire_collisions_octets(&o, &LimitesGlb::default()).is_err());
        assert_eq!(
            lire_collisions_octets(
                &modele(r#"[{"name":"A-col","mesh":0},{"name":"B-col","mesh":0}]"#),
                &LimitesGlb::default()
            )
            .map(|m| m.len()),
            Ok(2)
        );
    }

    #[test]
    fn octets_quelconques_sans_panique() {
        // Petit balayage déterministe (le vrai fuzzing est dans mcf/fuzz : cible `glb_collisions`).
        let base = modele(r#"[{"name":"A-col","mesh":0}]"#);
        let mut graine = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..2000 {
            let mut o = base.clone();
            for _ in 0..4 {
                graine ^= graine << 13;
                graine ^= graine >> 7;
                graine ^= graine << 17;
                let i = (graine % o.len() as u64) as usize;
                o[i] = (graine >> 32) as u8;
            }
            let _ = lire_collisions_octets(&o, &LimitesGlb::default());
            let _ = lire_noeuds_octets(&o, &LimitesGlb::default(), true);
        }
        // La même chose avec un panneau cassable, par le lecteur des panneaux.
        let base = modele(&facade(EXTRA_VERRE));
        for _ in 0..2000 {
            let mut o = base.clone();
            for _ in 0..4 {
                graine ^= graine << 13;
                graine ^= graine >> 7;
                graine ^= graine << 17;
                let i = (graine % o.len() as u64) as usize;
                o[i] = (graine >> 32) as u8;
            }
            if let Ok((m, _)) = lire_modele_panneaux_octets(&o, &LimitesGlb::default()) {
                // Un panneau accepté ne cite que des maillages présents.
                assert!(m.panneaux.iter().flat_map(|p| &p.cols).all(|k| *k < m.cols.len()));
            }
        }
    }

    // --- Panneaux cassables (C-2026-12-19-F1, étape 8)

    const EXTRA_VERRE: &str = r#"{"materiau":"verre","seuil_rupture_ns":800}"#;

    /// Nœuds d'une façade : un cadre fixe, et un nœud « Vitre » qui porte l'extra `extra`, avec son `-col`.
    fn facade(extra: &str) -> String {
        format!(
            r#"[{{"name":"Cadre-col","mesh":0}},
                {{"name":"Vitre","extras":{{"mcf_cassable":{extra}}},"translation":[2,0,0],"children":[2]}},
                {{"name":"Vitre-col","mesh":0}}]"#
        )
    }

    fn presque(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-12)
    }

    /// Critère de l'étape 8 : extra valide = panneau ; les murs lus ne changent pas, avec ou sans les panneaux.
    #[test]
    fn panneaux_cassables_lus_et_murs_gardes() {
        let o = modele(
            r#"[{"name":"Cadre-col","mesh":0},
                {"name":"Vitre_G","extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}},
                 "translation":[2,0,0],"children":[2]},
                {"name":"Vitre_G-col","mesh":0},
                {"name":"Vitre_D","extras":{"mcf_cassable":{"seuil_rupture_ns":1200.5,"materiau":"verre"}},
                 "translation":[4,1,0],"rotation":[0,0,0.7071067811865476,0.7071067811865476],"children":[4]},
                {"name":"Vitre_D-col","mesh":0}]"#,
        );
        let lim = LimitesGlb::default();
        // Lecteur d'avant l'étape 8 : aucun panneau.
        let sans = lire_modele_octets(&o, &lim).expect("lu");
        assert!(sans.panneaux.is_empty());
        let noms: Vec<&str> = sans.cols.iter().map(|c| c.nom.as_str()).collect();
        assert_eq!(noms, ["Cadre-col", "Vitre_G-col", "Vitre_D-col"]);
        assert!(sans.cols.iter().all(|c| !c.ouvrant));
        // Lecteur des panneaux : mêmes murs, mêmes portes, deux panneaux, aucun avis.
        let (avec, avis) = lire_modele_panneaux_octets(&o, &lim).expect("lu");
        assert!(avis.is_empty(), "{avis:?}");
        assert_eq!((&avec.cols, &avec.portes), (&sans.cols, &sans.portes));
        assert_eq!(avec.panneaux.len(), 2);
        // Vitre gauche : carré horizontal x ∈ [2, 3], z ∈ [−1, 0], épaisseur nulle portée au minimum.
        let g = &avec.panneaux[0];
        assert_eq!(
            (g.noeud.as_str(), g.indice, g.seuil_rupture_ns),
            ("Vitre_G", 1, 800.0)
        );
        assert_eq!(g.cols, [1]);
        assert!(presque(g.centre, [2.5, 0.0, -0.5]), "{g:?}");
        assert!(
            presque(g.demi, [0.5, 0.5 * EPAISSEUR_PANNEAU_MIN_M, 0.5]),
            "{g:?}"
        );
        assert_eq!(g.axes, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
        // Vitre droite : nœud tourné d'un quart de tour autour de Z. Carré vertical x = 4, y ∈ [1, 2].
        let d = &avec.panneaux[1];
        assert_eq!(
            (d.noeud.as_str(), d.indice, d.seuil_rupture_ns),
            ("Vitre_D", 3, 1200.5)
        );
        assert_eq!(d.cols, [2]);
        assert!(presque(d.centre, [4.0, 1.5, -0.5]), "{d:?}");
        assert!(
            presque(d.axes[0], [0.0, 1.0, 0.0]) && presque(d.axes[1], [-1.0, 0.0, 0.0]),
            "{d:?}"
        );
        assert!(
            presque(d.demi, [0.5, 0.5 * EPAISSEUR_PANNEAU_MIN_M, 0.5]),
            "{d:?}"
        );
        let b = d.boite();
        assert!(b.contient([4.0, 1.9, -0.9]) && !b.contient([4.1, 1.5, -0.5]));
        // Deux lectures : mêmes bits.
        assert_eq!(lire_modele_panneaux_octets(&o, &lim).expect("lu").0, avec);
    }

    /// Critère de l'étape 8 : un extra non valide ne fait jamais un panneau, ni un trou. Le mur reste.
    #[test]
    fn panneau_extra_non_valide_reste_un_mur() {
        let lim = LimitesGlb::default();
        let reference = lire_modele_octets(&modele(&facade(EXTRA_VERRE)), &lim).expect("lu");
        assert_eq!(reference.cols.len(), 2);
        let (valide, avis) = lire_modele_panneaux_octets(&modele(&facade(EXTRA_VERRE)), &lim).expect("lu");
        assert!(valide.panneaux.len() == 1 && avis.is_empty());
        let long = format!(
            r#"{{"materiau":"verre","seuil_rupture_ns":800,"{}":1}}"#,
            "x".repeat(10_000)
        );
        let cas: [(&str, &str); 13] = [
            ("true", "pas un objet"),
            ("[]", "pas un objet"),
            (r#"{"materiau":"verre"}"#, "« seuil_rupture_ns » absent"),
            (r#"{"seuil_rupture_ns":800}"#, "« materiau » absent"),
            (
                r#"{"materiau":"verre","seuil_rupture_ns":800,"couleur":"bleu"}"#,
                "champ inconnu « couleur »",
            ),
            (
                r#"{"materiau":"bois","seuil_rupture_ns":800}"#,
                "matériau « bois » refusé",
            ),
            (r#"{"materiau":7,"seuil_rupture_ns":800}"#, "n'est pas un texte"),
            (
                r#"{"materiau":"verre","seuil_rupture_ns":"800"}"#,
                "n'est pas un nombre",
            ),
            (
                r#"{"materiau":"verre","seuil_rupture_ns":null}"#,
                "n'est pas un nombre",
            ),
            (r#"{"materiau":"verre","seuil_rupture_ns":99.9}"#, "hors de"),
            (r#"{"materiau":"verre","seuil_rupture_ns":200001}"#, "hors de"),
            (r#"{"materiau":"verre","seuil_rupture_ns":-800}"#, "hors de"),
            (long.as_str(), "champ inconnu"),
        ];
        for (extra, raison) in cas {
            let (m, avis) = lire_modele_panneaux_octets(&modele(&facade(extra)), &lim).expect("modèle lu");
            assert!(m.panneaux.is_empty(), "{extra} : panneau accepté");
            assert_eq!(m.cols, reference.cols, "{extra} : les murs ont changé");
            assert_eq!(avis.len(), 1, "{extra} : {avis:?}");
            assert!(
                avis[0].contains("« Vitre » (nodes[1])")
                    && avis[0].contains(raison)
                    && avis[0].contains("reste un mur"),
                "{extra} : {}",
                avis[0]
            );
            assert!(avis[0].len() < 400, "avis de {} octets", avis[0].len());
        }
    }

    /// Refus par la place du nœud ou par sa boîte : le panneau reste un mur, ou une porte.
    #[test]
    fn panneau_refuse_par_sa_place_ou_sa_boite() {
        let lim = LimitesGlb::default();
        let lire = |noeuds: &str| lire_modele_panneaux_octets(&modele(noeuds), &lim).expect("modèle lu");
        let seul = |noeuds: &str, raison: &str| {
            let (m, avis) = lire(noeuds);
            assert!(m.panneaux.is_empty(), "{noeuds}");
            assert!(avis.len() == 1 && avis[0].contains(raison), "{raison} : {avis:?}");
            assert_eq!(
                m.cols,
                lire_modele_octets(&modele(noeuds), &lim).expect("lu").cols
            );
            m
        };
        // Nœud de porte animable : il reste une porte.
        let m = seul(
            r#"[{"name":"Cadre-col","mesh":0},
                {"name":"Door_1","extras":{"hinge_axis":"Z","open_angle_deg":90,"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}},"children":[2]},
                {"name":"Door_1-col","mesh":0}]"#,
            "porte animable : il reste une porte",
        );
        assert_eq!(m.portes.len(), 1);
        // Nœud sous une porte animable.
        seul(
            r#"[{"name":"Cadre-col","mesh":0},
                {"name":"Door_1","extras":{"hinge_axis":"Z","open_angle_deg":90},"children":[2]},
                {"name":"Vitre","extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}},"children":[3]},
                {"name":"Vitre-col","mesh":0}]"#,
            "sous une porte animable",
        );
        // Aucun maillage, ou seulement un `-col` d'ouvrant (jamais un mur).
        seul(
            r#"[{"name":"Cadre-col","mesh":0},
                {"name":"Vitre","extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}}}]"#,
            "aucun -col fixe ni vitre",
        );
        seul(
            r#"[{"name":"Cadre-col","mesh":0},
                {"name":"Vitre","extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}},"children":[2]},
                {"name":"Shop_Door-col","mesh":0}]"#,
            "aucun -col fixe ni vitre",
        );
        // Panneau de la taille d'une façade : 7 m.
        seul(
            r#"[{"name":"Cadre-col","mesh":0},
                {"name":"Vitre","extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}},"scale":[7,1,1],"children":[2]},
                {"name":"Vitre-col","mesh":0}]"#,
            "côté de 7.000 m",
        );
        // Panneau trop épais sur les axes de son nœud : `-col` tourné de 45° autour de X.
        seul(
            r#"[{"name":"Cadre-col","mesh":0},
                {"name":"Vitre","extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}},"children":[2]},
                {"name":"Vitre-col","mesh":0,"rotation":[0.3826834323650898,0,0,0.9238795325112867]}]"#,
            "épaisseur de 0.707 m",
        );
        // Repère dégénéré.
        seul(
            r#"[{"name":"Cadre-col","mesh":0},
                {"name":"Vitre","extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}},"scale":[0,1,1],"children":[2]},
                {"name":"Vitre-col","mesh":0}]"#,
            "repère du nœud dégénéré",
        );
        // Panneau sous un panneau : un seul panneau, celui du dessus, avec les deux maillages.
        let (m, avis) = lire(
            r#"[{"name":"Cadre-col","mesh":0},
                {"name":"Vitre_A","extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}},"children":[2,4]},
                {"name":"Vitre_B","extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":900}},"children":[3]},
                {"name":"Vitre_B-col","mesh":0},
                {"name":"Vitre_A-col","mesh":0}]"#,
        );
        assert!(
            avis.len() == 1 && avis[0].contains("« Vitre_B »") && avis[0].contains("sous un autre panneau")
        );
        assert_eq!(m.panneaux.len(), 1);
        assert_eq!(
            (m.panneaux[0].noeud.as_str(), &m.panneaux[0].cols[..]),
            ("Vitre_A", &[1, 2][..])
        );
        assert_eq!(m.panneaux[0].seuil_rupture_ns, 800.0);
    }

    /// Plafonds : 64 panneaux par modèle, 32 avis de refus et une ligne de total.
    #[test]
    fn panneaux_plafonds_du_modele() {
        let lim = LimitesGlb::default();
        let noeuds = |extra: &str, n: usize| {
            let mut t = String::from(r#"[{"name":"Cadre-col","mesh":0}"#);
            for k in 0..n {
                t.push_str(&format!(
                    r#",{{"name":"Vitre_{k}","extras":{{"mcf_cassable":{extra}}},"children":[{}]}},{{"name":"Vitre_{k}-col","mesh":0}}"#,
                    2 * k + 2
                ));
            }
            t.push(']');
            t
        };
        let (m, avis) = lire_modele_panneaux_octets(&modele(&noeuds(EXTRA_VERRE, 70)), &lim).expect("lu");
        assert_eq!(m.panneaux.len(), PANNEAUX_PAR_MODELE_MAX);
        assert_eq!(m.cols.len(), 71);
        assert_eq!(avis.len(), 6);
        assert!(avis.iter().all(|a| a.contains("plus de 64 panneaux")), "{avis:?}");
        // Les 64 premiers du parcours sont gardés ; les 6 autres restent des murs.
        assert_eq!(m.panneaux[63].noeud, "Vitre_63");
        assert!(avis[0].contains("« Vitre_64 »"));
        // 70 extras non valides : 32 avis, puis le total des autres.
        let (m, avis) = lire_modele_panneaux_octets(&modele(&noeuds("7", 70)), &lim).expect("lu");
        assert!(m.panneaux.is_empty());
        assert_eq!(avis.len(), AVIS_PANNEAUX_MAX + 1);
        assert!(
            avis[AVIS_PANNEAUX_MAX].starts_with("38 autres panneaux"),
            "{}",
            avis[AVIS_PANNEAUX_MAX]
        );
    }

    /// Panneau sans `-col` : ses vitres (vitres = murs) font sa boîte. Avec un `-col` et des vitres : les deux.
    #[test]
    fn panneau_de_vitres() {
        let lim = LimitesGlb::default();
        let o = modele_vitre(
            r#"[{"name":"Coque-col","mesh":0},
                {"name":"Vitrine","mesh":1,"translation":[3,0,0],
                 "extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}}}]"#,
        );
        let (m, avis) = lire_modele_panneaux_octets(&o, &lim).expect("lu");
        assert!(avis.is_empty(), "{avis:?}");
        assert_eq!(m.cols, lire_modele_octets(&o, &lim).expect("lu").cols);
        assert_eq!(m.cols[1].nom, "Vitrine #vitres");
        assert_eq!(m.panneaux.len(), 1);
        assert_eq!(m.panneaux[0].cols, [1]);
        assert!(presque(m.panneaux[0].centre, [3.5, 0.0, -0.5]));
        let o = modele_vitre(
            r#"[{"name":"Coque-col","mesh":0},
                {"name":"Vitrine","mesh":1,"children":[2],
                 "extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}}},
                {"name":"Vitrine-col","mesh":0}]"#,
        );
        let (m, avis) = lire_modele_panneaux_octets(&o, &lim).expect("lu");
        assert!(avis.is_empty(), "{avis:?}");
        let noms: Vec<&str> = m.cols.iter().map(|c| c.nom.as_str()).collect();
        assert_eq!(noms, ["Coque-col", "Vitrine-col", "Vitrine #vitres"]);
        assert_eq!(m.panneaux[0].cols, [1, 2]);
        // Modèle sans `-col` fixe : bloc plein, aucun panneau.
        let o = modele_vitre(
            r#"[{"name":"Vitrine","mesh":1,"extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}}}]"#,
        );
        let (m, avis) = lire_modele_panneaux_octets(&o, &lim).expect("lu");
        assert!(m.panneaux.is_empty() && m.cols.is_empty());
        assert!(avis.len() == 1 && avis[0].contains("bloc plein"), "{avis:?}");
    }

    /// Étape 9a (remarque d'Engine, règle de Boss) : si les seuls `-col` fixes du modèle sont ceux de ses panneaux,
    /// aucun panneau n'est accepté. Sinon le modèle passerait le contrôle « a un `-col` fixe » (dessiné en modèle,
    /// pas en bloc) et perdrait tous ses murs dans l'index. Un panneau refusé reste un mur.
    #[test]
    fn panneaux_refuses_si_le_modele_n_a_pas_d_autre_col_fixe() {
        let lim = LimitesGlb::default();
        let verre = r#""extras":{"mcf_cassable":{"materiau":"verre","seuil_rupture_ns":800}}"#;
        let bois = r#""extras":{"mcf_cassable":{"materiau":"bois","seuil_rupture_ns":800}}"#;
        let refuse = |a: &str, noeud: &str| {
            a.contains(noeud) && a.contains("sans -col fixe hors des panneaux") && a.contains("reste un mur")
        };
        // Cas exact : un seul `-col` fixe, sous le panneau.
        let o = modele(&format!(
            r#"[{{"name":"Vitre",{verre},"children":[1]}},{{"name":"Vitre-col","mesh":0}}]"#
        ));
        let sans = lire_modele_octets(&o, &lim).expect("lu");
        assert!(
            crate::collisions::a_col_fixe(&sans.cols),
            "le modèle passe le contrôle « a un -col fixe »"
        );
        let (m, avis) = lire_modele_panneaux_octets(&o, &lim).expect("lu");
        assert!(m.panneaux.is_empty(), "{:?}", m.panneaux);
        assert_eq!(m.cols, sans.cols);
        assert!(
            avis.len() == 1 && refuse(&avis[0], "« Vitre » (nodes[0])"),
            "{avis:?}"
        );
        // Deux panneaux, aucun autre `-col` : les deux sont refusés.
        let o = modele(&format!(
            r#"[{{"name":"Vitre_A",{verre},"children":[1]}},{{"name":"Vitre_A-col","mesh":0}},
                {{"name":"Vitre_B",{verre},"translation":[2,0,0],"children":[3]}},{{"name":"Vitre_B-col","mesh":0}}]"#
        ));
        let (m, avis) = lire_modele_panneaux_octets(&o, &lim).expect("lu");
        assert!(m.panneaux.is_empty(), "{:?}", m.panneaux);
        assert_eq!(m.cols, lire_modele_octets(&o, &lim).expect("lu").cols);
        assert!(
            avis.len() == 2 && refuse(&avis[0], "« Vitre_A »") && refuse(&avis[1], "« Vitre_B »"),
            "{avis:?}"
        );
        // Une vitre et un `-col` d'ouvrant hors du panneau ne sont pas des `-col` fixes : refus.
        let o = modele_vitre(&format!(
            r#"[{{"name":"Vitrine",{verre},"children":[1]}},{{"name":"Vitrine-col","mesh":0}},
                {{"name":"Baie","mesh":1,"translation":[3,0,0]}},{{"name":"Shop_Door-col","mesh":0}}]"#
        ));
        let (m, avis) = lire_modele_panneaux_octets(&o, &lim).expect("lu");
        assert!(m.panneaux.is_empty(), "{:?}", m.panneaux);
        let noms: Vec<&str> = m.cols.iter().map(|c| c.nom.as_str()).collect();
        assert_eq!(noms, ["Vitrine-col", "Shop_Door-col", "Baie #vitres"]);
        assert_eq!(m.cols, lire_modele_octets(&o, &lim).expect("lu").cols);
        assert!(avis.len() == 1 && refuse(&avis[0], "« Vitrine »"), "{avis:?}");
        // Un panneau refusé pour une autre raison reste un mur : il est le `-col` fixe du modèle, et l'autre panneau
        // est accepté.
        let o = modele(&format!(
            r#"[{{"name":"Vitre_A",{verre},"children":[1]}},{{"name":"Vitre_A-col","mesh":0}},
                {{"name":"Vitre_B",{bois},"translation":[2,0,0],"children":[3]}},{{"name":"Vitre_B-col","mesh":0}}]"#
        ));
        let (m, avis) = lire_modele_panneaux_octets(&o, &lim).expect("lu");
        assert_eq!(m.panneaux.len(), 1);
        assert_eq!(
            (m.panneaux[0].noeud.as_str(), &m.panneaux[0].cols[..]),
            ("Vitre_A", &[0][..])
        );
        assert!(
            avis.len() == 1 && avis[0].contains("« Vitre_B »") && avis[0].contains("bois"),
            "{avis:?}"
        );
    }

    /// [`lire_noeuds`] : ordre du parcours, parents, repère composé, triangles des `-col` seulement.
    #[test]
    fn noeuds_ordre_parents_et_reperes() {
        // Racine 2 (fichier) en dernier : le parcours suit l'ordre des racines, pas celui du fichier.
        let o = modele(
            r#"[{"name":"Objet","translation":[10,0,0],"rotation":[0,0.7071067811865476,0,0.7071067811865476],
                 "children":[1,3]},
                {"name":"MORCEAU_1","translation":[0,2,0],"scale":[2,2,2],"children":[2]},
                {"name":"MORCEAU_1-col","mesh":0},
                {"name":"SOCK_LUMIERE","translation":[1,0,0]},
                {"mesh":0}]"#,
        );
        let n = lire_noeuds_octets(&o, &LimitesGlb::default(), true).expect("lu");
        let noms: Vec<&str> = n.iter().map(|x| x.nom.as_str()).collect();
        assert_eq!(noms, ["Objet", "MORCEAU_1", "MORCEAU_1-col", "SOCK_LUMIERE", ""]);
        assert_eq!(n.iter().map(|x| x.indice).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
        assert_eq!(
            n.iter().map(|x| x.parent).collect::<Vec<_>>(),
            [None, Some(0), Some(1), Some(0), None]
        );
        let proche = |a: [f64; 3], b: [f64; 3]| a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-9);
        // Quart de tour autour de Y : X du nœud → −Z du modèle, Z du nœud → X du modèle.
        let axes = n[0].axes.expect("axes");
        assert!(proche(axes[0], [0.0, 0.0, -1.0]), "{axes:?}");
        assert!(proche(axes[1], [0.0, 1.0, 0.0]), "{axes:?}");
        assert!(proche(axes[2], [1.0, 0.0, 0.0]), "{axes:?}");
        assert!(proche(n[1].origine, [10.0, 2.0, 0.0]), "{:?}", n[1].origine);
        // Axes unitaires malgré l'échelle 2.
        assert!(proche(n[1].axes.expect("axes")[0], [0.0, 0.0, -1.0]));
        // Socket : (1, 0, 0) tourné → (0, 0, −1), puis + (10, 0, 0).
        assert!(proche(n[3].origine, [10.0, 0.0, -1.0]), "{:?}", n[3].origine);
        // Triangles du `-col` seulement, repère du modèle : (1, 0, 0) × 2, tourné, + (10, 2, 0).
        assert!(n[0].col.is_none() && n[1].col.is_none() && n[3].col.is_none());
        assert!(n[4].col.is_none(), "un maillage visuel n'est pas une collision");
        let col = n[2].col.as_ref().expect("col");
        assert_eq!(col.len(), 2);
        assert!(proche(col[0][1], [10.0, 2.0, -2.0]), "{:?}", col[0][1]);
        // Deux lectures : même résultat, bit à bit.
        assert_eq!(
            n,
            lire_noeuds_octets(&o, &LimitesGlb::default(), true).expect("lu")
        );
    }

    /// Sans `cols`, aucun accesseur n'est lu : un `-col` faux ou énorme ne fait pas refuser le modèle.
    #[test]
    fn noeuds_sans_cols_et_refus() {
        let (b, lp, li) = carre();
        let noeuds = r#"[{"name":"Mur-col","mesh":0},{"name":"SOCK_LUMIERE","scale":[0,1,1]}]"#;
        // Indices annoncés hors du tampon : refusé seulement si les `-col` sont lus.
        let o = glb(&json(noeuds, 4, lp, 600, li), &b);
        assert!(lire_noeuds_octets(&o, &LimitesGlb::default(), true).is_err());
        let n = lire_noeuds_octets(&o, &LimitesGlb::default(), false).expect("lu");
        assert_eq!(n.len(), 2);
        assert!(n[0].col.is_none());
        // Échelle nulle : repère dégénéré, signalé par `None`.
        assert!(n[1].axes.is_none());

        // Mêmes refus que `lire_modele` : nœuds en trop, profondeur, deux parents, boucle sans racine ignorée.
        let limites = LimitesGlb {
            noeuds: 1,
            ..LimitesGlb::default()
        };
        assert!(lire_noeuds_octets(&o, &limites, false).is_err());
        let chaine = modele(r#"[{"children":[1]},{"children":[2]},{}]"#);
        let limites = LimitesGlb {
            profondeur: 2,
            ..LimitesGlb::default()
        };
        assert!(lire_noeuds_octets(&chaine, &limites, false).is_err());
        let deux_parents = modele(r#"[{"children":[2]},{"children":[2]},{}]"#);
        assert!(lire_noeuds_octets(&deux_parents, &LimitesGlb::default(), false).is_err());
        let boucle = modele(r#"[{"children":[1]},{"children":[0]},{"name":"Seul"}]"#);
        let n = lire_noeuds_octets(&boucle, &LimitesGlb::default(), false).expect("lu");
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].nom, "Seul");
        // Plafond des sommets `-col` : même compteur que `lire_modele`.
        let limites = LimitesGlb {
            sommets: 3,
            ..LimitesGlb::default()
        };
        let col = modele(r#"[{"name":"A-col","mesh":0}]"#);
        assert!(lire_noeuds_octets(&col, &limites, true).is_err());
        assert!(lire_noeuds_octets(&col, &limites, false).is_ok());
    }
}
