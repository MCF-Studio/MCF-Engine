//! Conversion **partielle** d'une scène Godot 4 (`.tscn`, texte) vers une scène MCF (`.mcfscene.json`).
//!
//! Correspondance (spec `docs/SPEC_GESTIONNAIRE_SCENES.md`, § 8) : nœuds 3D et corps → entités avec transform ;
//! instance d'un `.glb` → `modele` (identifiant de la bibliothèque d'assets, retrouvé par son chemin) ; instance
//! d'un `.tscn` → `instance` (prefab) ; `CollisionShape3D` (boîte, sphère, capsule) → `collision` ; lumières,
//! caméras ; script → comportement nommé d'après le fichier. Le reste devient une entité vide, listée dans le
//! rapport : rien n'est perdu en silence.
//!
//! Le `.tscn` est **non fiable** : taille bornée, nombre de nœuds borné, chemins `res://` sans `..` uniquement,
//! aucun code exécuté (le GDScript n'est jamais lu).

use std::collections::{BTreeMap, HashMap};

use mcf_carte::bibliotheque::Bibliotheque;
use mcf_scene::format::{MAX_ENTITES, MAX_NOM, MAX_SEGMENTS, MAX_TEXTE, id_scene_sur, ident_sur};
use mcf_scene::{
    CameraScene, Collision, Comportement, Entite, Forme, GenreCollision, GenreLumiere, IdEntite, Lumiere,
    Scene, Valeur,
};

/// Taille maximale d'un `.tscn` lu (octets).
pub const MAX_OCTETS: usize = 4 * 1024 * 1024;
/// Préfixe des modèles du jeu, auquel correspondent les chemins `fichier` de la bibliothèque.
pub const PREFIXE_MODELES: &str = "res://resources/models/";
/// Dossier (sous `scenes/` du projet MCF) des scènes converties.
pub const DOSSIER_CONVERTIES: &str = "godot";

/// Une section `[...]` du `.tscn` : étiquette, attributs de l'en-tête, propriétés.
#[derive(Debug, Clone, Default)]
struct Section {
    etiquette: String,
    attributs: BTreeMap<String, String>,
    proprietes: Vec<(String, String)>,
}

impl Section {
    fn attribut(&self, cle: &str) -> Option<&str> {
        self.attributs.get(cle).map(String::as_str)
    }

    fn propriete(&self, cle: &str) -> Option<&str> {
        self.proprietes
            .iter()
            .find(|(k, _)| k == cle)
            .map(|(_, v)| v.as_str())
    }
}

/// Résultat d'une conversion.
#[derive(Debug, Clone)]
pub struct Conversion {
    /// La scène MCF (validée).
    pub scene: Scene,
    /// Scènes Godot instanciées (`res://…tscn`) : à convertir aussi pour que les prefabs se résolvent.
    pub dependances: Vec<String>,
    /// Ce qui n'a pas été converti ou l'a été approximativement.
    pub avertissements: Vec<String>,
    /// Nœuds convertis en entités.
    pub noeuds: usize,
}

/// Lit une valeur d'attribut d'en-tête : chaîne entre guillemets, ou jeton jusqu'à l'espace / `]` (parenthèses
/// équilibrées).
fn lire_valeur(octets: &[char], i: &mut usize) -> String {
    let mut v = String::new();
    if octets.get(*i) == Some(&'"') {
        *i += 1;
        while let Some(&c) = octets.get(*i) {
            *i += 1;
            match c {
                '\\' => {
                    if let Some(&n) = octets.get(*i) {
                        v.push(n);
                        *i += 1;
                    }
                }
                '"' => break,
                _ => v.push(c),
            }
        }
        return v;
    }
    let mut profondeur = 0i32;
    while let Some(&c) = octets.get(*i) {
        match c {
            '(' | '[' => profondeur += 1,
            ')' => profondeur -= 1,
            ']' if profondeur == 0 => break,
            ']' => profondeur -= 1,
            ' ' | '\t' if profondeur == 0 => break,
            '"' => {
                // Chaîne dans un appel : ExtResource("1_abc").
                v.push(c);
                *i += 1;
                while let Some(&d) = octets.get(*i) {
                    v.push(d);
                    *i += 1;
                    if d == '"' {
                        break;
                    }
                }
                continue;
            }
            _ => {}
        }
        v.push(c);
        *i += 1;
    }
    v
}

fn lire_entete(ligne: &str) -> Option<Section> {
    let interieur = ligne.trim().strip_prefix('[')?;
    let car: Vec<char> = interieur.chars().collect();
    let mut i = 0;
    let mut etiquette = String::new();
    while let Some(&c) = car.get(i) {
        if c == ' ' || c == ']' {
            break;
        }
        etiquette.push(c);
        i += 1;
    }
    let mut attributs = BTreeMap::new();
    loop {
        while car.get(i) == Some(&' ') {
            i += 1;
        }
        match car.get(i) {
            None | Some(']') => break,
            _ => {}
        }
        let mut cle = String::new();
        while let Some(&c) = car.get(i) {
            if c == '=' || c == ' ' || c == ']' {
                break;
            }
            cle.push(c);
            i += 1;
        }
        if car.get(i) != Some(&'=') {
            break;
        }
        i += 1;
        let v = lire_valeur(&car, &mut i);
        attributs.insert(cle, v);
    }
    Some(Section {
        etiquette,
        attributs,
        proprietes: Vec::new(),
    })
}

/// Découpe un `.tscn` en sections. Une propriété sur plusieurs lignes est recollée (une ligne qui ne commence pas
/// par `clé = ` continue la précédente).
fn sections(texte: &str) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    for ligne in texte.lines() {
        let l = ligne.trim_end();
        if l.starts_with('[')
            && !l.starts_with("[\"")
            && let Some(s) = lire_entete(l)
        {
            out.push(s);
            continue;
        }
        let Some(s) = out.last_mut() else { continue };
        if l.trim().is_empty() {
            continue;
        }
        let debut_cle = l
            .split_once(" = ")
            .filter(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || "_/:".contains(c)));
        match debut_cle {
            Some((k, v)) => s.proprietes.push((k.to_owned(), v.to_owned())),
            None => {
                if let Some((_, v)) = s.proprietes.last_mut() {
                    v.push('\n');
                    v.push_str(l);
                }
            }
        }
    }
    out
}

/// Nombres d'un appel `Nom(a, b, c)`.
fn nombres(v: &str, nom: &str) -> Option<Vec<f32>> {
    let interieur = v
        .trim()
        .strip_prefix(nom)?
        .trim()
        .strip_prefix('(')?
        .strip_suffix(')')?;
    interieur
        .split(',')
        .map(|x| x.trim().parse::<f32>().ok().filter(|f| f.is_finite()))
        .collect()
}

/// Argument chaîne d'un appel `ExtResource("id")` / `SubResource("id")`.
fn argument(v: &str, nom: &str) -> Option<String> {
    let interieur = v.trim().strip_prefix(nom)?.strip_prefix('(')?.strip_suffix(')')?;
    Some(interieur.trim().trim_matches('"').to_owned())
}

fn nombre(v: Option<&str>) -> Option<f32> {
    v?.trim().parse::<f32>().ok().filter(|f| f.is_finite())
}

fn booleen(v: Option<&str>) -> Option<bool> {
    match v?.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// `Transform3D(…)` de Godot (base écrite **ligne par ligne**, puis origine) → position, rotation, échelle.
/// Rend aussi `true` si la base avait du cisaillement (perdu).
pub fn decomposer(t: &[f32]) -> Option<([f32; 3], [f32; 4], [f32; 3], bool)> {
    if t.len() != 12 {
        return None;
    }
    // Colonnes de la base = axes locaux.
    let col = |j: usize| [t[j], t[3 + j], t[6 + j]];
    let (mut x, y, z) = (col(0), col(1), col(2));
    let norme = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let det = x[0] * (y[1] * z[2] - y[2] * z[1]) - y[0] * (x[1] * z[2] - x[2] * z[1])
        + z[0] * (x[1] * y[2] - x[2] * y[1]);
    let mut s = [norme(x), norme(y), norme(z)];
    if s.iter().any(|v| *v < 1.0e-6) {
        return None;
    }
    if det < 0.0 {
        s[0] = -s[0];
        x = x.map(|v| -v);
    }
    let unit = |v: [f32; 3], n: f32| v.map(|c| c / n.abs());
    let (ux, uy, uz) = (unit(x, s[0]), unit(y, s[1]), unit(z, s[2]));
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cisaille = dot(ux, uy).abs() > 1.0e-3 || dot(ux, uz).abs() > 1.0e-3 || dot(uy, uz).abs() > 1.0e-3;
    // Matrice de rotation (colonnes ux, uy, uz) → quaternion.
    let (m00, m01, m02) = (ux[0], uy[0], uz[0]);
    let (m10, m11, m12) = (ux[1], uy[1], uz[1]);
    let (m20, m21, m22) = (ux[2], uy[2], uz[2]);
    let trace = m00 + m11 + m22;
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [(m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25 * s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [(m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [(m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s]
    };
    let n = (q.iter().map(|v| v * v).sum::<f32>()).sqrt();
    if !n.is_finite() || n < 1.0e-6 {
        return None;
    }
    // Rotation nulle écrite exactement (fichier lisible, valeur par défaut omise).
    let mut q = q.map(|v| v / n);
    if q[3] < 0.0 {
        q = q.map(|v| -v);
    }
    if (q[3] - 1.0).abs() < 1.0e-7 {
        q = [0.0, 0.0, 0.0, 1.0];
    }
    let arrondir = |v: f32| if (v - 1.0).abs() < 1.0e-6 { 1.0 } else { v };
    Some(([t[9], t[10], t[11]], q, s.map(arrondir), cisaille))
}

fn srgb_vers_lineaire(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.040_45 {
        c / 12.92
    } else {
        // f64 : `f32::powf` est proscrit (déterminisme libm), f64 suffit pour une conversion hors jeu.
        ((f64::from(c) + 0.055) / 1.055).powf(2.4) as f32
    }
}

/// `res://scenes/a/B.tscn` → identifiant de scène MCF `godot/a/b` (minuscules, caractères hors `a-z 0-9 _ -` remplacés
/// par `_`, segments en trop fusionnés).
pub fn id_scene_pour(res: &str) -> Option<String> {
    let rel = res.strip_prefix("res://")?.strip_suffix(".tscn")?;
    // Le dossier `scenes/` du jeu Godot n'est pas répété (`res://scenes/a/B.tscn` → `godot/a/b`).
    let rel = rel.strip_prefix("scenes/").unwrap_or(rel);
    if rel.split('/').any(|s| s.is_empty() || s == "." || s == "..") || rel.contains('\\') {
        return None;
    }
    let mut segments: Vec<String> = rel
        .split('/')
        .map(|s| {
            let s: String = s
                .chars()
                .flat_map(char::to_lowercase)
                .map(|c| {
                    if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .take(64)
                .collect();
            s
        })
        .collect();
    while segments.len() + 1 > MAX_SEGMENTS {
        let dernier = segments.pop()?;
        let avant = segments.pop()?;
        segments.push(format!("{avant}_{dernier}").chars().take(64).collect());
    }
    let id = format!("{DOSSIER_CONVERTIES}/{}", segments.join("/"));
    id_scene_sur(&id).then_some(id)
}

/// Chemin `res://` sûr (pas de `..`, pas de `\`, pas de `:` après le préfixe).
pub fn res_sur(res: &str) -> bool {
    res.strip_prefix("res://").is_some_and(|r| {
        !r.is_empty()
            && !r.contains('\\')
            && !r.contains(':')
            && r.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
    })
}

/// Propriétés de nœud propres à Godot : jamais reprises comme paramètres de comportement.
const PROPRIETES_GODOT: &[&str] = &[
    "transform",
    "script",
    "visible",
    "unique_name_in_owner",
    "collision_layer",
    "collision_mask",
    "monitorable",
    "monitoring",
    "process_mode",
    "editor_description",
    "top_level",
    "visibility_range_begin",
    "visibility_range_end",
    "layers",
    "cast_shadow",
    "mesh",
    "shape",
    "material_override",
    "skeleton",
    "gravity_scale",
    "mass",
    "freeze",
    "lock_rotation",
];

/// Paramètres devinés pour un comportement : propriétés scalaires simples qui ne sont pas des propriétés Godot.
fn parametres(n: &Section) -> BTreeMap<String, Valeur> {
    let mut p = BTreeMap::new();
    for (k, v) in &n.proprietes {
        if PROPRIETES_GODOT.contains(&k.as_str())
            || !ident_sur(k)
            || p.len() >= mcf_scene::format::MAX_PARAMETRES
        {
            continue;
        }
        let v = v.trim();
        let valeur = if let Some(b) = booleen(Some(v)) {
            Valeur::Booleen(b)
        } else if let Ok(x) = v.parse::<f64>() {
            if !x.is_finite() {
                continue;
            }
            Valeur::Nombre(x)
        } else if let Some(t) = v.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
            if t.chars().count() > MAX_TEXTE || t.chars().any(char::is_control) || t.contains('\n') {
                continue;
            }
            Valeur::Texte(t.to_owned())
        } else if let Some(t) = argument(v, "NodePath") {
            // Référence à un autre nœud (souvent une pièce du modèle) : gardée en texte pour le portage du script.
            if t.chars().count() > MAX_TEXTE || t.chars().any(char::is_control) {
                continue;
            }
            Valeur::Texte(t)
        } else if let Some(n) = nombres(v, "Vector3") {
            if n.len() != 3 {
                continue;
            }
            Valeur::Vecteur([n[0], n[1], n[2]])
        } else {
            continue;
        };
        p.insert(k.clone(), valeur);
    }
    p
}

/// Index « fichier relatif » → identifiant de la bibliothèque (et la même chose en minuscules).
pub struct IndexModeles {
    exact: HashMap<String, String>,
    minuscules: HashMap<String, String>,
}

impl IndexModeles {
    /// Index d'une bibliothèque.
    pub fn new(b: Option<&Bibliotheque>) -> Self {
        let mut exact = HashMap::new();
        let mut minuscules = HashMap::new();
        if let Some(b) = b {
            for o in b
                .sections
                .iter()
                .flat_map(|s| &s.familles)
                .flat_map(|f| &f.objets)
            {
                exact.entry(o.fichier.clone()).or_insert_with(|| o.id.clone());
                minuscules
                    .entry(o.fichier.to_lowercase())
                    .or_insert_with(|| o.id.clone());
            }
        }
        Self { exact, minuscules }
    }

    /// Identifiant du modèle d'un chemin `res://resources/models/…`.
    pub fn trouver(&self, res: &str) -> Option<&str> {
        let rel = res.strip_prefix(PREFIXE_MODELES)?;
        self.exact
            .get(rel)
            .or_else(|| self.minuscules.get(&rel.to_lowercase()))
            .map(String::as_str)
    }
}

fn nom_propre(n: &str) -> String {
    let n: String = n.chars().filter(|c| !c.is_control()).take(MAX_NOM).collect();
    if n.trim().is_empty() { "Nœud".into() } else { n }
}

fn ident_propre(s: &str) -> String {
    let s: String = s
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    if s.is_empty() { "script".into() } else { s }
}

/// Identifiant d'entité **déterministe** : dérivé du fichier source et du chemin du nœud (FNV-1a 64 bits puis
/// mélange). Reconvertir une scène redonne les mêmes identifiants : diffs Git propres, références stables.
fn id_stable(source: &str, chemin: &str) -> IdEntite {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in source.bytes().chain([0u8]).chain(chemin.bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    IdEntite(h ^ (h >> 31))
}

/// Convertit le texte d'un `.tscn`. `source` (chemin `res://…`) sert à dériver des identifiants stables.
pub fn convertir(texte: &str, modeles: &IndexModeles, source: &str) -> Result<Conversion, String> {
    if texte.len() > MAX_OCTETS {
        return Err(format!("fichier trop gros (max {MAX_OCTETS} octets)"));
    }
    let tout = sections(texte);
    if tout.first().map(|s| s.etiquette.as_str()) != Some("gd_scene") {
        return Err("en-tête [gd_scene …] attendu (scène Godot 4 au format texte)".into());
    }
    let mut ext: HashMap<String, (String, String)> = HashMap::new(); // id → (type, path)
    let mut sub: HashMap<String, &Section> = HashMap::new();
    for s in &tout {
        match s.etiquette.as_str() {
            "ext_resource" => {
                if let (Some(id), Some(p)) = (s.attribut("id"), s.attribut("path")) {
                    ext.insert(
                        id.to_owned(),
                        (s.attribut("type").unwrap_or("").to_owned(), p.to_owned()),
                    );
                }
            }
            "sub_resource" => {
                if let Some(id) = s.attribut("id") {
                    sub.insert(id.to_owned(), s);
                }
            }
            _ => {}
        }
    }
    let noeuds: Vec<&Section> = tout.iter().filter(|s| s.etiquette == "node").collect();
    if noeuds.is_empty() {
        return Err("aucun nœud".into());
    }
    if noeuds.len() > MAX_ENTITES {
        return Err(format!("trop de nœuds ({}, max {MAX_ENTITES})", noeuds.len()));
    }

    let mut avertissements = Vec::new();
    let mut ignores: BTreeMap<String, usize> = BTreeMap::new();
    let mut dependances = Vec::new();
    let mut chemins: HashMap<String, (IdEntite, String)> = HashMap::new(); // chemin Godot → (id, type)
    let mut entites: Vec<Entite> = Vec::new();
    let mut nom_scene = String::from("Scène");

    for n in noeuds {
        let nom = n.attribut("name").unwrap_or("Nœud");
        let (chemin, parent) = match n.attribut("parent") {
            None => {
                nom_scene = nom_propre(nom);
                (String::new(), None)
            }
            Some(".") => (nom.to_owned(), Some(String::new())),
            Some(p) => (format!("{p}/{nom}"), Some(p.to_owned())),
        };
        let parent = match parent {
            None => None,
            Some(p) => match chemins.get(&p) {
                Some(x) => Some(x.clone()),
                None => {
                    // Enfant modifié d'une scène instanciée (« enfants modifiables ») ou parent ignoré.
                    *ignores
                        .entry("nœud dans une instance (enfants modifiables)".into())
                        .or_default() += 1;
                    continue;
                }
            },
        };
        if parent.is_some() && n.attribut("type").is_none() && n.attribut("instance").is_none() {
            // Sans type ni instance : surcharge d'un nœud d'une scène instanciée, pas un nouveau nœud.
            *ignores
                .entry("nœud dans une instance (enfants modifiables)".into())
                .or_default() += 1;
            continue;
        }
        let genre = n.attribut("type").unwrap_or("").to_owned();
        let mut e = Entite::nouvelle(nom_propre(nom));
        e.id = id_stable(source, &chemin);
        e.parent = parent.as_ref().map(|(id, _)| *id);

        if let Some(t) = n.propriete("transform") {
            match nombres(t, "Transform3D").and_then(|v| decomposer(&v)) {
                Some((p, q, s, cisaille)) => {
                    e.position = p;
                    e.rotation = q;
                    e.echelle = s;
                    if cisaille {
                        avertissements.push(format!("« {chemin} » : cisaillement perdu"));
                    }
                }
                None => avertissements.push(format!("« {chemin} » : transform illisible, ignoré")),
            }
        }
        if booleen(n.propriete("visible")) == Some(false) {
            e.visible = false;
        }

        // Instance : modèle ou prefab.
        if let Some(i) = n.attribut("instance") {
            match argument(i, "ExtResource").and_then(|id| ext.get(&id)) {
                Some((_, p)) if !res_sur(p) => {
                    avertissements.push(format!("« {chemin} » : chemin refusé {p}"));
                }
                Some((_, p)) if p.ends_with(".glb") || p.ends_with(".gltf") => match modeles.trouver(p) {
                    Some(m) => e.modele = Some(m.to_owned()),
                    None => {
                        avertissements.push(format!("« {chemin} » : modèle absent de la bibliothèque : {p}"))
                    }
                },
                Some((_, p)) if p.ends_with(".tscn") => match id_scene_pour(p) {
                    Some(s) => {
                        e.instance = Some(s);
                        if !dependances.contains(p) {
                            dependances.push(p.clone());
                        }
                    }
                    None => avertissements.push(format!("« {chemin} » : scène instanciée illisible : {p}")),
                },
                Some((_, p)) => {
                    *ignores
                        .entry(format!("instance de {}", p.rsplit('.').next().unwrap_or("?")))
                        .or_default() += 1;
                }
                None => avertissements.push(format!("« {chemin} » : ressource d'instance introuvable")),
            }
        }

        match genre.as_str() {
            "" | "Node3D" | "Marker3D" | "StaticBody3D" | "Area3D" | "RigidBody3D" | "CharacterBody3D"
            | "AnimatableBody3D" => {}
            "CollisionShape3D" => {
                let forme = n
                    .propriete("shape")
                    .and_then(|v| argument(v, "SubResource"))
                    .and_then(|id| sub.get(&id).copied());
                let forme = forme.and_then(|s| match s.attribut("type") {
                    Some("BoxShape3D") => {
                        let t = s
                            .propriete("size")
                            .and_then(|v| nombres(v, "Vector3"))
                            .filter(|v| v.len() == 3)
                            .unwrap_or(vec![1.0; 3]);
                        Some(Forme::Boite {
                            taille: [t[0], t[1], t[2]],
                        })
                    }
                    Some("SphereShape3D") => Some(Forme::Sphere {
                        rayon: nombre(s.propriete("radius")).unwrap_or(0.5),
                    }),
                    Some("CapsuleShape3D") => {
                        let r = nombre(s.propriete("radius")).unwrap_or(0.5);
                        let h = nombre(s.propriete("height")).unwrap_or(2.0);
                        Some(Forme::Capsule {
                            rayon: r,
                            hauteur: (h - 2.0 * r).max(0.0),
                        })
                    }
                    Some("CylinderShape3D") => {
                        let r = nombre(s.propriete("radius")).unwrap_or(0.5);
                        let h = nombre(s.propriete("height")).unwrap_or(2.0);
                        avertissements.push(format!("« {chemin} » : cylindre converti en boîte"));
                        Some(Forme::Boite {
                            taille: [2.0 * r, h, 2.0 * r],
                        })
                    }
                    autre => {
                        *ignores
                            .entry(format!("forme de collision {}", autre.unwrap_or("?")))
                            .or_default() += 1;
                        None
                    }
                });
                if let Some(forme) = forme {
                    let declencheur = parent.as_ref().is_some_and(|(_, t)| t == "Area3D");
                    e.collision = Some(Collision {
                        forme,
                        genre: if declencheur {
                            GenreCollision::Declencheur
                        } else {
                            GenreCollision::Statique
                        },
                    });
                }
            }
            "OmniLight3D" | "SpotLight3D" | "DirectionalLight3D" => {
                let g = match genre.as_str() {
                    "OmniLight3D" => GenreLumiere::Point,
                    "SpotLight3D" => GenreLumiere::Spot,
                    _ => GenreLumiere::Soleil,
                };
                let mut l = Lumiere::defaut(g);
                let energie = nombre(n.propriete("light_energy")).unwrap_or(1.0).max(0.0);
                // Godot n'a pas d'unités physiques ici : correspondance grossière, à recalibrer à l'œil.
                l.intensite = match g {
                    GenreLumiere::Soleil => (energie * 10_000.0).min(mcf_scene::format::MAX_LUX),
                    _ => (energie * 800.0).min(mcf_scene::format::MAX_LUMENS),
                };
                if let Some(c) = n.propriete("light_color").and_then(|v| nombres(v, "Color"))
                    && c.len() >= 3
                {
                    l.couleur = [c[0], c[1], c[2]].map(srgb_vers_lineaire);
                }
                l.ombres = booleen(n.propriete("shadow_enabled")).unwrap_or(false);
                let portee = if g == GenreLumiere::Spot {
                    "spot_range"
                } else {
                    "omni_range"
                };
                l.portee = nombre(n.propriete(portee)).unwrap_or(5.0).clamp(0.01, 1_000.0);
                if g == GenreLumiere::Spot {
                    l.angle_deg = nombre(n.propriete("spot_angle")).unwrap_or(45.0).clamp(1.0, 89.0);
                }
                e.lumiere = Some(l);
            }
            "Camera3D" => {
                e.camera = Some(CameraScene {
                    fov_deg: nombre(n.propriete("fov")).unwrap_or(75.0).clamp(10.0, 150.0),
                    principale: booleen(n.propriete("current")).unwrap_or(false),
                });
            }
            autre => {
                *ignores.entry(format!("type {autre}")).or_default() += 1;
            }
        }

        if let Some(s) = n.propriete("script") {
            match argument(s, "ExtResource").and_then(|id| ext.get(&id)) {
                Some((_, p)) => {
                    let base = p.rsplit('/').next().unwrap_or(p);
                    let base = base.strip_suffix(".gd").unwrap_or(base);
                    e.comportements.push(Comportement {
                        nom: ident_propre(base),
                        parametres: parametres(n),
                    });
                }
                None => avertissements.push(format!("« {chemin} » : script introuvable")),
            }
        }

        chemins.insert(chemin, (e.id, genre));
        entites.push(e);
    }
    for (quoi, combien) in ignores {
        avertissements.push(format!("non converti : {quoi} × {combien}"));
    }
    let mut scene = Scene::nouvelle(nom_scene);
    let noeuds = entites.len();
    scene.entites = entites;
    scene
        .valider()
        .map_err(|e| format!("scène convertie invalide : {e}"))?;
    Ok(Conversion {
        scene,
        dependances,
        avertissements,
        noeuds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIVRAISON: &str = r#"[gd_scene format=3]

[ext_resource type="Script" path="res://scripts/missions3d/mission_site_3d.gd" id="1_site"]
[ext_resource type="Script" path="res://scripts/prototype3d/interaction_3d.gd" id="2_interaction"]
[ext_resource type="PackedScene" path="res://scenes/world3d/props/Crate3D.tscn" id="6_crate"]
[ext_resource type="PackedScene" path="res://resources/models/props/05_Industrie_Chantier_Port/Crates/CrateWoodLarge.glb" id="kit_model"]

[sub_resource type="BoxShape3D" id="BoxShape3D_zone"]
size = Vector3(3, 2, 3)

[node name="DeliverySite3D" type="Node3D"]
script = ExtResource("1_site")

[node name="Interaction" type="Area3D" parent="."]
unique_name_in_owner = true
collision_layer = 2
script = ExtResource("2_interaction")
action_label = "Livrer le colis"

[node name="Shape" type="CollisionShape3D" parent="Interaction"]
transform = Transform3D(1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 0)
shape = SubResource("BoxShape3D_zone")

[node name="Crate" parent="." instance=ExtResource("6_crate")]
transform = Transform3D(1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, -1.2)

[node name="Crate2" parent="." instance=ExtResource("6_crate")]
transform = Transform3D(0.92388, 0, 0.382683, 0, 1, 0, -0.382683, 0, 0.92388, 0.9, 0, -1.4)

[node name="Model" parent="." instance=ExtResource("kit_model")]
transform = Transform3D(0.81, 0, 0, 0, 0.81, 0, 0, 0, 0.81, 0.0, 0.0, 0.0)

[node name="Mesh" parent="Crate" index="0"]
visible = false

[node name="Lampe" type="OmniLight3D" parent="."]
light_energy = 2.0
light_color = Color(1, 0.5, 0.25, 1)
omni_range = 8.0

[node name="Label" type="Label3D" parent="."]
text = "Bonjour"
"#;

    #[test]
    fn convertit_une_scene_de_mission() {
        let index = IndexModeles {
            exact: HashMap::from([(
                "props/05_Industrie_Chantier_Port/Crates/CrateWoodLarge.glb".to_string(),
                "cratewoodlarge".to_string(),
            )]),
            minuscules: HashMap::new(),
        };
        let c = convertir(LIVRAISON, &index, "res://livraison.tscn").expect("conversion");
        let c2 = convertir(LIVRAISON, &index, "res://livraison.tscn").expect("conversion");
        assert_eq!(
            c.scene, c2.scene,
            "identifiants stables d'une conversion à l'autre"
        );
        let s = &c.scene;
        assert_eq!(s.nom, "DeliverySite3D");
        assert_eq!(c.noeuds, 8);
        let par_nom = |n: &str| s.entites.iter().find(|e| e.nom == n).expect(n);
        let racine = par_nom("DeliverySite3D");
        assert_eq!(racine.comportements[0].nom, "mission_site_3d");
        let inter = par_nom("Interaction");
        assert_eq!(inter.parent, Some(racine.id));
        assert_eq!(
            inter.comportements[0].parametres.get("action_label"),
            Some(&Valeur::Texte("Livrer le colis".into()))
        );
        let forme = par_nom("Shape");
        assert_eq!(forme.parent, Some(inter.id));
        assert_eq!(forme.position, [0.0, 1.0, 0.0]);
        assert_eq!(
            forme.collision,
            Some(Collision {
                forme: Forme::Boite {
                    taille: [3.0, 2.0, 3.0]
                },
                genre: GenreCollision::Declencheur
            })
        );
        let caisse2 = par_nom("Crate2");
        assert_eq!(
            caisse2.instance.as_deref(),
            Some("godot/world3d/props/crate3d")
        );
        // Rotation de 22,5° autour de Y.
        let attendu = (22.5_f64.to_radians() / 2.0).sin() as f32;
        assert!(
            (caisse2.rotation[1] - attendu).abs() < 1.0e-4,
            "{:?}",
            caisse2.rotation
        );
        let modele = par_nom("Model");
        assert_eq!(modele.modele.as_deref(), Some("cratewoodlarge"));
        assert_eq!(modele.echelle, [0.81; 3]);
        let lampe = par_nom("Lampe");
        let l = lampe.lumiere.as_ref().expect("lumière");
        assert_eq!(l.intensite, 1600.0);
        assert_eq!(l.portee, 8.0);
        assert_eq!(
            c.dependances,
            vec!["res://scenes/world3d/props/Crate3D.tscn".to_string()]
        );
        assert!(c.avertissements.iter().any(|a| a.contains("Label3D")));
        assert!(c.avertissements.iter().any(|a| a.contains("enfants modifiables")));
        // La scène convertie s'écrit et se relit.
        let t = s.vers_json().expect("json");
        assert_eq!(&Scene::depuis_json(&t).expect("relue"), s);
    }

    #[test]
    fn chemins_pieges_refuses() {
        assert!(!res_sur("res://../secret.tscn"));
        assert!(!res_sur("res://a/../../b.glb"));
        assert!(!res_sur("C:/x.glb"));
        assert!(!res_sur("res://C:/x.glb"));
        assert!(id_scene_pour("res://../a.tscn").is_none());
        assert_eq!(
            id_scene_pour("res://scenes/World 3D/Île.tscn").as_deref(),
            Some("godot/world_3d/_le")
        );
        assert_eq!(
            id_scene_pour("res://a/b/c/d/e/f/g.tscn").as_deref(),
            Some("godot/a/b/c/d/e_f_g")
        );
        let piege = "[gd_scene format=3]\n[ext_resource type=\"PackedScene\" path=\"res://../../x.tscn\" id=\"1\"]\n\
                     [node name=\"R\" type=\"Node3D\"]\n[node name=\"X\" parent=\".\" instance=ExtResource(\"1\")]\n";
        let c = convertir(piege, &IndexModeles::new(None), "res://piege.tscn").expect("conversion");
        assert!(c.dependances.is_empty());
        assert!(c.scene.entites.iter().all(|e| e.instance.is_none()));
        assert!(convertir("pas une scène", &IndexModeles::new(None), "res://x.tscn").is_err());
    }

    #[test]
    fn decomposition_avec_echelle_negative() {
        let (_, q, s, cis) =
            decomposer(&[-2.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]).expect("ok");
        assert_eq!(s, [-2.0, 1.0, 1.0]);
        assert_eq!(q, [0.0, 0.0, 0.0, 1.0]);
        assert!(!cis);
    }
}
