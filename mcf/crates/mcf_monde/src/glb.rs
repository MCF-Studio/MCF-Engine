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
//! - Seuls l'en-tête, le JSON et les plages d'octets des accesseurs `-col` et des vitres sont lus : un modèle de
//!   75 Mo coûte quelques kilo-octets.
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
    let (x, y, z, w) = (q[0] / l, q[1] / l, q[2] / l, q[3] / l);
    let r = [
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
    ];
    Ok([
        [r[0][0] * s[0], r[0][1] * s[1], r[0][2] * s[2], t[0]],
        [r[1][0] * s[0], r[1][1] * s[1], r[1][2] * s[2], t[1]],
        [r[2][0] * s[0], r[2][1] * s[1], r[2][2] * s[2], t[2]],
    ])
}

fn animable(n: &Noeud) -> bool {
    n.extras
        .as_ref()
        .and_then(|x| x.as_object())
        .is_some_and(|o| CLES_MOUVEMENT.iter().any(|k| o.contains_key(*k)))
}

fn nom_court(n: &Noeud) -> String {
    n.name.as_deref().unwrap_or("").chars().take(NOM_MAX).collect()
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
            (Genre::Positions, "VEC3", 5126, false) => 12,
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
        let Brut {
            octets: o,
            pas,
            nombre: n,
            ..
        } = self.octets(k, Genre::Positions)?;
        self.sommets += n;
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
}

/// Lit les maillages `-col` d'un `.glb` de `taille` octets.
pub fn lire_collisions<R: Read + Seek>(
    r: &mut R,
    taille: u64,
    limites: &LimitesGlb,
) -> Result<Vec<MaillageCol>, String> {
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
    let json: Json = serde_json::from_slice(&texte).map_err(|e| format!("JSON illisible : {e}"))?;
    drop(texte);
    // Bloc binaire (facultatif) : juste après le JSON.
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
    let n = json.nodes.len();
    if n > limites.noeuds {
        return Err(format!("plus de {} nœuds", limites.noeuds));
    }
    // Un parent au plus par nœud : l'arbre ne peut pas boucler depuis une racine.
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
    let mut lecteur = Lecteur {
        r,
        json: &json,
        bin,
        limites,
        sommets: 0,
        triangles: 0,
    };
    let mut sortie = Vec::new();
    let mut vitres = Vec::new();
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
    let mut pile: Vec<(usize, Affine, Option<String>, usize)> = (0..n)
        .rev()
        .filter(|&i| parent[i].is_none())
        .map(|i| (i, IDENTITE, None, 1))
        .collect();
    while let Some((i, m_parent, porte, profondeur)) = pile.pop() {
        if profondeur > limites.profondeur {
            return Err(format!("arbre des nœuds plus profond que {}", limites.profondeur));
        }
        let noeud = &json.nodes[i];
        let m = composer(&m_parent, &locale(noeud).map_err(|e| format!("nœud {i} : {e}"))?);
        let nom = noeud.name.as_deref().unwrap_or("");
        if nom.contains("-col")
            && let Some(mk) = noeud.mesh
        {
            let mut triangles = Vec::new();
            lecteur.maillage(mk, &m, |_| true, &mut triangles)?;
            sortie.push(MaillageCol {
                nom: nom_court(noeud),
                ouvrant: porte.is_some() || ouvrant(nom),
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
            pile.push((c, m, porte_enfants.clone(), profondeur + 1));
        }
    }
    // Vitres seulement si le modèle a un `-col` fixe : sinon il reste un bloc plein (E-42).
    if sortie.iter().any(|c| !c.ouvrant && !c.triangles.is_empty()) {
        sortie.extend(vitres);
    }
    Ok(sortie)
}

/// [`lire_collisions`] sur des octets en mémoire (tests, fuzzing).
pub fn lire_collisions_octets(octets: &[u8], limites: &LimitesGlb) -> Result<Vec<MaillageCol>, String> {
    lire_collisions(&mut std::io::Cursor::new(octets), octets.len() as u64, limites)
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
        }
    }
}
