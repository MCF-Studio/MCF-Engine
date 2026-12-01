//! Format `*.mcfscene.json` (version 1) : structures, validation stricte, lecture et écriture texte.
//!
//! Un fichier de scène est **non fiable** (spec `docs/SPEC_GESTIONNAIRE_SCENES.md`, § 5) : taille et profondeur
//! contrôlées avant l'analyse, champs inconnus refusés partout, aucun chemin (modèles et prefabs par identifiant),
//! nombres finis et bornés, textes sans caractère de contrôle. Rien dans le fichier n'est exécuté.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Valeur du champ `format`.
pub const FORMAT: &str = "mcfscene";
/// Version du format.
pub const VERSION: u32 = 1;
/// Extension des fichiers de scène.
pub const EXTENSION: &str = ".mcfscene.json";
/// Taille maximale d'un fichier (octets).
pub const MAX_OCTETS: u64 = 4 * 1024 * 1024;
/// Profondeur maximale d'imbrication JSON.
pub const MAX_PROFONDEUR_JSON: usize = 16;
/// Entités par fichier au plus.
pub const MAX_ENTITES: usize = 20_000;
/// Longueur maximale d'un nom affiché (caractères).
pub const MAX_NOM: usize = 80;
/// Comportements par entité au plus.
pub const MAX_COMPORTEMENTS: usize = 16;
/// Paramètres par comportement au plus.
pub const MAX_PARAMETRES: usize = 32;
/// Longueur maximale d'un texte de paramètre (caractères).
pub const MAX_TEXTE: usize = 256;
/// Coordonnée maximale (m, en valeur absolue).
pub const MAX_POSITION: f32 = 1.0e6;
/// Échelle (valeur absolue) admise.
pub const ECHELLE: (f32, f32) = (1.0e-4, 1.0e4);
/// Écart admis entre la norme d'un quaternion et 1.
pub const TOLERANCE_QUATERNION: f32 = 1.0e-3;
/// Intensité maximale d'une lumière ponctuelle ou spot (lumens).
pub const MAX_LUMENS: f32 = 1.0e7;
/// Éclairement maximal d'un soleil (lux).
pub const MAX_LUX: f32 = 2.0e5;
/// Portée d'une lumière (m).
pub const PORTEE: (f32, f32) = (0.01, 1_000.0);
/// Demi-angle d'un spot (degrés).
pub const ANGLE_SPOT: (f32, f32) = (1.0, 89.0);
/// Champ de vision vertical d'une caméra (degrés).
pub const FOV: (f32, f32) = (10.0, 150.0);
/// Dimension d'une forme de collision (m).
pub const DIMENSION: (f32, f32) = (0.001, 1_000.0);
/// Segments d'un identifiant de scène au plus.
pub const MAX_SEGMENTS: usize = 6;
/// Longueur maximale d'un identifiant de scène (octets).
pub const MAX_ID_SCENE: usize = 200;

// ---------------------------------------------------------------------------------------------------------------
// Identifiants
// ---------------------------------------------------------------------------------------------------------------

/// Identifiant stable d'une entité : 64 bits écrits en 16 caractères hexadécimaux minuscules.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct IdEntite(pub u64);

/// Finaliseur de SplitMix64 (bijection sur 64 bits).
fn melanger(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl IdEntite {
    /// Nouvel identifiant : graine du processus (horloge + adresse) combinée à un compteur puis mélangée. Jamais deux
    /// fois le même dans un processus ; entre sessions, collision improbable (64 bits).
    pub fn nouveau() -> Self {
        static GRAINE: OnceLock<u64> = OnceLock::new();
        static COMPTEUR: AtomicU64 = AtomicU64::new(0);
        let graine = *GRAINE.get_or_init(|| {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0);
            let pile = &nanos as *const u64 as u64;
            melanger(nanos ^ pile.rotate_left(32))
        });
        let n = COMPTEUR.fetch_add(1, Ordering::Relaxed);
        Self(melanger(graine ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15)))
    }
}

impl fmt::Display for IdEntite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

impl fmt::Debug for IdEntite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "IdEntite({self})")
    }
}

impl TryFrom<String> for IdEntite {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        if s.len() != 16
            || !s
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("identifiant d'entité : 16 caractères hexadécimaux minuscules attendus".into());
        }
        u64::from_str_radix(&s, 16)
            .map(Self)
            .map_err(|_| "identifiant d'entité illisible".into())
    }
}

impl From<IdEntite> for String {
    fn from(id: IdEntite) -> Self {
        id.to_string()
    }
}

/// Identifiant simple (modèle de la bibliothèque, comportement, groupe, paramètre) : 1 à 64 octets parmi
/// `a-z 0-9 _ -` (même règle que la bibliothèque d'assets).
pub fn ident_sur(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Identifiant de scène : chemin relatif sous `<projet>/scenes/`, sans extension, segments [`ident_sur`] séparés par
/// `/` (au plus [`MAX_SEGMENTS`]). Jamais `.`, `..`, `\`, `:` ni chemin absolu.
pub fn id_scene_sur(s: &str) -> bool {
    s.len() <= MAX_ID_SCENE && {
        let n = s.split('/').count();
        (1..=MAX_SEGMENTS).contains(&n) && s.split('/').all(ident_sur)
    }
}

/// Nom affiché valide : non vide, borné, sans caractère de contrôle.
pub fn nom_sur(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= MAX_NOM && !s.chars().any(char::is_control)
}

// ---------------------------------------------------------------------------------------------------------------
// Structures
// ---------------------------------------------------------------------------------------------------------------

/// Une scène : arbre d'entités (liste plate, `parent` par identifiant).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    /// Toujours [`FORMAT`].
    pub format: String,
    /// Toujours [`VERSION`].
    pub version: u32,
    /// Nom affiché.
    pub nom: String,
    /// Entités ; l'ordre de la liste est l'ordre des frères.
    #[serde(default)]
    pub entites: Vec<Entite>,
}

fn zero3() -> [f32; 3] {
    [0.0; 3]
}
fn est_zero3(v: &[f32; 3]) -> bool {
    *v == [0.0; 3]
}
fn un3() -> [f32; 3] {
    [1.0; 3]
}
fn est_un3(v: &[f32; 3]) -> bool {
    *v == [1.0; 3]
}
fn identite() -> [f32; 4] {
    [0.0, 0.0, 0.0, 1.0]
}
fn est_identite(q: &[f32; 4]) -> bool {
    *q == [0.0, 0.0, 0.0, 1.0]
}
fn vrai() -> bool {
    true
}
fn est_vrai(b: &bool) -> bool {
    *b
}
fn est_faux(b: &bool) -> bool {
    !*b
}

/// Une entité nommée, sa transformation locale et ses composants.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entite {
    /// Identifiant stable, unique dans la scène.
    pub id: IdEntite,
    /// Nom affiché.
    pub nom: String,
    /// Parent (`None` : racine).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<IdEntite>,
    /// Position locale (m).
    #[serde(default = "zero3", skip_serializing_if = "est_zero3")]
    pub position: [f32; 3],
    /// Rotation locale (quaternion x, y, z, w).
    #[serde(default = "identite", skip_serializing_if = "est_identite")]
    pub rotation: [f32; 4],
    /// Échelle locale.
    #[serde(default = "un3", skip_serializing_if = "est_un3")]
    pub echelle: [f32; 3],
    /// Visible (une entité masquée masque ses enfants).
    #[serde(default = "vrai", skip_serializing_if = "est_vrai")]
    pub visible: bool,
    /// Modèle 3D : identifiant d'un objet de la bibliothèque d'assets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modele: Option<String>,
    /// Lumière.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lumiere: Option<Lumiere>,
    /// Caméra.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraScene>,
    /// Forme de collision (décrite ; la simulation viendra avec la physique).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collision: Option<Collision>,
    /// Point d'apparition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apparition: Option<Apparition>,
    /// Comportements, par nom (résolus par le jeu dans un registre Rust).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comportements: Vec<Comportement>,
    /// Instance d'une autre scène du projet (prefab) : identifiant de scène.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
}

impl Entite {
    /// Entité vide à l'origine.
    pub fn nouvelle(nom: impl Into<String>) -> Self {
        Self {
            id: IdEntite::nouveau(),
            nom: nom.into(),
            parent: None,
            position: zero3(),
            rotation: identite(),
            echelle: un3(),
            visible: true,
            modele: None,
            lumiere: None,
            camera: None,
            collision: None,
            apparition: None,
            comportements: Vec::new(),
            instance: None,
        }
    }
}

/// Genre de lumière.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenreLumiere {
    /// Lumière ponctuelle (lumens).
    Point,
    /// Spot (lumens), orienté vers −Z local.
    Spot,
    /// Soleil : lumière directionnelle (lux), orientée vers −Z local.
    Soleil,
}

fn blanc() -> [f32; 3] {
    [1.0; 3]
}
fn est_blanc(c: &[f32; 3]) -> bool {
    *c == [1.0; 3]
}
fn portee_defaut() -> f32 {
    20.0
}
fn angle_defaut() -> f32 {
    45.0
}

/// Lumière.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lumiere {
    /// Genre.
    pub genre: GenreLumiere,
    /// Couleur RVB linéaire (0 à 1).
    #[serde(default = "blanc", skip_serializing_if = "est_blanc")]
    pub couleur: [f32; 3],
    /// Intensité : lumens (point, spot) ou lux (soleil).
    pub intensite: f32,
    /// Portée (m ; point et spot).
    #[serde(default = "portee_defaut")]
    pub portee: f32,
    /// Demi-angle du cône (degrés ; spot).
    #[serde(default = "angle_defaut")]
    pub angle_deg: f32,
    /// Projette des ombres.
    #[serde(default, skip_serializing_if = "est_faux")]
    pub ombres: bool,
}

impl Lumiere {
    /// Lumière par défaut d'un genre.
    pub fn defaut(genre: GenreLumiere) -> Self {
        Self {
            genre,
            couleur: blanc(),
            intensite: if genre == GenreLumiere::Soleil {
                10_000.0
            } else {
                800.0
            },
            portee: portee_defaut(),
            angle_deg: angle_defaut(),
            ombres: genre == GenreLumiere::Soleil,
        }
    }
}

fn fov_defaut() -> f32 {
    60.0
}

/// Caméra (perspective), orientée vers −Z local.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "rendu", derive(bevy::prelude::Component))]
pub struct CameraScene {
    /// Champ de vision vertical (degrés).
    #[serde(default = "fov_defaut")]
    pub fov_deg: f32,
    /// Caméra utilisée au lancement de la scène.
    #[serde(default, skip_serializing_if = "est_faux")]
    pub principale: bool,
}

impl Default for CameraScene {
    fn default() -> Self {
        Self {
            fov_deg: fov_defaut(),
            principale: false,
        }
    }
}

/// Forme de collision, centrée sur l'entité.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Forme {
    /// Boîte : dimensions totales (m).
    Boite {
        /// Largeur, hauteur, profondeur.
        taille: [f32; 3],
    },
    /// Sphère.
    Sphere {
        /// Rayon (m).
        rayon: f32,
    },
    /// Capsule verticale.
    Capsule {
        /// Rayon (m).
        rayon: f32,
        /// Hauteur de la partie cylindrique (m).
        hauteur: f32,
    },
}

/// Rôle d'une collision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenreCollision {
    /// Obstacle immobile.
    #[default]
    Statique,
    /// Zone de déclenchement (traversable, signale les entrées / sorties).
    Declencheur,
}

fn est_statique(g: &GenreCollision) -> bool {
    *g == GenreCollision::Statique
}

/// Collision simple.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "rendu", derive(bevy::prelude::Component))]
pub struct Collision {
    /// Forme.
    pub forme: Forme,
    /// Rôle.
    #[serde(default, skip_serializing_if = "est_statique")]
    pub genre: GenreCollision,
}

fn joueurs() -> String {
    "joueurs".into()
}

/// Point d'apparition (le personnage apparaît à la position de l'entité, regard vers −Z local).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "rendu", derive(bevy::prelude::Component))]
pub struct Apparition {
    /// Groupe (`joueurs`, `police`, `pnj`…).
    #[serde(default = "joueurs")]
    pub groupe: String,
}

impl Default for Apparition {
    fn default() -> Self {
        Self { groupe: joueurs() }
    }
}

/// Valeur d'un paramètre de comportement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Valeur {
    /// Booléen.
    Booleen(bool),
    /// Nombre.
    Nombre(f64),
    /// Texte borné.
    Texte(String),
    /// Vecteur 3D.
    Vecteur([f32; 3]),
}

/// Comportement référencé par nom : aucun code dans le fichier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comportement {
    /// Nom dans le registre des comportements du jeu.
    pub nom: String,
    /// Paramètres (triés par nom).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parametres: BTreeMap<String, Valeur>,
}

// ---------------------------------------------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------------------------------------------

fn fini(v: &[f32]) -> bool {
    v.iter().all(|x| x.is_finite())
}

fn dans(x: f32, (a, b): (f32, f32)) -> bool {
    x.is_finite() && x >= a && x <= b
}

impl Scene {
    /// Scène vide.
    pub fn nouvelle(nom: impl Into<String>) -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            nom: nom.into(),
            entites: Vec::new(),
        }
    }

    /// Vérifie toutes les règles du format ; la première faute trouvée est rendue.
    pub fn valider(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!("format « {FORMAT} » attendu"));
        }
        if self.version != VERSION {
            return Err(format!(
                "version {} non prise en charge (attendu : {VERSION})",
                self.version
            ));
        }
        if !nom_sur(&self.nom) {
            return Err("nom de scène vide, trop long ou avec caractère de contrôle".into());
        }
        if self.entites.len() > MAX_ENTITES {
            return Err(format!(
                "trop d'entités ({}, max {MAX_ENTITES})",
                self.entites.len()
            ));
        }
        let mut ids = HashSet::with_capacity(self.entites.len());
        for e in &self.entites {
            if !ids.insert(e.id) {
                return Err(format!("identifiant d'entité en double : {}", e.id));
            }
        }
        for e in &self.entites {
            valider_entite(e).map_err(|m| format!("entité « {} » ({}) : {m}", e.nom, e.id))?;
            if let Some(p) = e.parent
                && !ids.contains(&p)
            {
                return Err(format!("entité « {} » : parent {p} introuvable", e.nom));
            }
        }
        if self.ordre_parents_dabord().is_none() {
            return Err("boucle dans la hiérarchie (une entité est son propre ancêtre)".into());
        }
        Ok(())
    }

    /// Indices des entités, chaque parent avant ses enfants (ordre de la liste conservé entre frères).
    /// `None` s'il y a une boucle ou un parent introuvable.
    pub fn ordre_parents_dabord(&self) -> Option<Vec<usize>> {
        let index: HashMap<IdEntite, usize> =
            self.entites.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
        let mut enfants: Vec<Vec<usize>> = vec![Vec::new(); self.entites.len()];
        let mut racines = Vec::new();
        for (i, e) in self.entites.iter().enumerate() {
            match e.parent {
                None => racines.push(i),
                Some(p) => enfants[*index.get(&p)?].push(i),
            }
        }
        let mut ordre = Vec::with_capacity(self.entites.len());
        let mut pile: Vec<usize> = racines.into_iter().rev().collect();
        while let Some(i) = pile.pop() {
            ordre.push(i);
            pile.extend(enfants[i].iter().rev());
        }
        // Une boucle n'est rattachée à aucune racine : ses entités manquent.
        (ordre.len() == self.entites.len()).then_some(ordre)
    }

    /// Index d'une entité.
    pub fn index(&self, id: IdEntite) -> Option<usize> {
        self.entites.iter().position(|e| e.id == id)
    }

    /// Enfants directs (dans l'ordre de la liste).
    pub fn enfants(&self, parent: Option<IdEntite>) -> impl Iterator<Item = &Entite> {
        self.entites.iter().filter(move |e| e.parent == parent)
    }

    /// `ancetre` est `id` ou l'un de ses ancêtres.
    pub fn est_ancetre(&self, ancetre: IdEntite, id: IdEntite) -> bool {
        let mut courant = Some(id);
        let mut garde = 0;
        while let Some(c) = courant {
            if c == ancetre {
                return true;
            }
            garde += 1;
            if garde > self.entites.len() {
                return false;
            }
            courant = self.index(c).and_then(|i| self.entites[i].parent);
        }
        false
    }

    /// Identifiants des scènes instanciées directement (sans doublon, triés).
    pub fn dependances(&self) -> Vec<String> {
        let mut v: Vec<String> = self.entites.iter().filter_map(|e| e.instance.clone()).collect();
        v.sort();
        v.dedup();
        v
    }

    /// Lit et valide un texte (taille et profondeur contrôlées avant l'analyse).
    pub fn depuis_json(texte: &str) -> Result<Self, String> {
        if texte.len() as u64 > MAX_OCTETS {
            return Err(format!("fichier de scène trop gros (max {MAX_OCTETS} octets)"));
        }
        let texte = texte.strip_prefix('\u{FEFF}').unwrap_or(texte);
        if profondeur_json(texte) > MAX_PROFONDEUR_JSON {
            return Err("JSON trop imbriqué".into());
        }
        let s: Self = serde_json::from_str(texte).map_err(|e| format!("scène illisible : {e}"))?;
        s.valider()?;
        Ok(s)
    }

    /// Texte JSON indenté, terminé par un saut de ligne. Refuse une scène que la relecture refuserait.
    pub fn vers_json(&self) -> Result<String, String> {
        self.valider()?;
        let mut t =
            serde_json::to_string_pretty(self).map_err(|e| format!("sérialisation impossible : {e}"))?;
        t.push('\n');
        if t.len() as u64 > MAX_OCTETS {
            return Err("scène trop grosse pour être enregistrée".into());
        }
        Ok(t)
    }
}

fn valider_entite(e: &Entite) -> Result<(), String> {
    if !nom_sur(&e.nom) {
        return Err("nom vide, trop long ou avec caractère de contrôle".into());
    }
    if e.parent == Some(e.id) {
        return Err("est son propre parent".into());
    }
    if !fini(&e.position) || e.position.iter().any(|x| x.abs() > MAX_POSITION) {
        return Err(format!("position invalide ou hors bornes (±{MAX_POSITION} m)"));
    }
    let n2: f32 = e.rotation.iter().map(|x| x * x).sum();
    if !fini(&e.rotation) || (n2.sqrt() - 1.0).abs() > TOLERANCE_QUATERNION {
        return Err("rotation : quaternion unitaire attendu".into());
    }
    if !e.echelle.iter().all(|x| dans(x.abs(), ECHELLE)) {
        return Err(format!("échelle hors bornes ({}…{})", ECHELLE.0, ECHELLE.1));
    }
    if let Some(m) = &e.modele
        && !ident_sur(m)
    {
        return Err("identifiant de modèle invalide (a-z, 0-9, _ et -)".into());
    }
    if let Some(l) = &e.lumiere {
        if !l.couleur.iter().all(|c| dans(*c, (0.0, 1.0))) {
            return Err("couleur de lumière hors de 0…1".into());
        }
        let max = if l.genre == GenreLumiere::Soleil {
            MAX_LUX
        } else {
            MAX_LUMENS
        };
        if !dans(l.intensite, (0.0, max)) {
            return Err(format!("intensité de lumière hors de 0…{max}"));
        }
        if !dans(l.portee, PORTEE) {
            return Err(format!("portée de lumière hors de {}…{} m", PORTEE.0, PORTEE.1));
        }
        if !dans(l.angle_deg, ANGLE_SPOT) {
            return Err(format!(
                "angle de spot hors de {}…{}°",
                ANGLE_SPOT.0, ANGLE_SPOT.1
            ));
        }
    }
    if let Some(c) = &e.camera
        && !dans(c.fov_deg, FOV)
    {
        return Err(format!("champ de vision hors de {}…{}°", FOV.0, FOV.1));
    }
    if let Some(c) = &e.collision {
        let ok = match &c.forme {
            Forme::Boite { taille } => taille.iter().all(|x| dans(*x, DIMENSION)),
            Forme::Sphere { rayon } => dans(*rayon, DIMENSION),
            Forme::Capsule { rayon, hauteur } => {
                dans(*rayon, DIMENSION) && dans(*hauteur, (0.0, DIMENSION.1))
            }
        };
        if !ok {
            return Err(format!(
                "dimension de collision hors de {}…{} m",
                DIMENSION.0, DIMENSION.1
            ));
        }
    }
    if let Some(a) = &e.apparition
        && !ident_sur(&a.groupe)
    {
        return Err("groupe d'apparition invalide (a-z, 0-9, _ et -)".into());
    }
    if e.comportements.len() > MAX_COMPORTEMENTS {
        return Err(format!("trop de comportements (max {MAX_COMPORTEMENTS})"));
    }
    for c in &e.comportements {
        if !ident_sur(&c.nom) {
            return Err("nom de comportement invalide (a-z, 0-9, _ et -)".into());
        }
        if c.parametres.len() > MAX_PARAMETRES {
            return Err(format!("comportement « {} » : trop de paramètres", c.nom));
        }
        for (k, v) in &c.parametres {
            if !ident_sur(k) {
                return Err(format!("comportement « {} » : nom de paramètre invalide", c.nom));
            }
            let ok = match v {
                Valeur::Booleen(_) => true,
                Valeur::Nombre(x) => x.is_finite(),
                Valeur::Texte(t) => t.chars().count() <= MAX_TEXTE && !t.chars().any(char::is_control),
                Valeur::Vecteur(v) => fini(v) && v.iter().all(|x| x.abs() <= MAX_POSITION),
            };
            if !ok {
                return Err(format!("comportement « {} » : paramètre « {k} » invalide", c.nom));
            }
        }
    }
    if let Some(s) = &e.instance
        && !id_scene_sur(s)
    {
        return Err("identifiant de scène instanciée invalide".into());
    }
    Ok(())
}

/// Profondeur d'imbrication maximale (`{` / `[`) d'un texte JSON, chaînes ignorées. Ne va pas au-delà de
/// `MAX_PROFONDEUR_JSON + 1` (inutile de compter plus loin).
fn profondeur_json(texte: &str) -> usize {
    let (mut p, mut max, mut chaine, mut echap) = (0usize, 0usize, false, false);
    for b in texte.bytes() {
        if chaine {
            match (echap, b) {
                (true, _) => echap = false,
                (false, b'\\') => echap = true,
                (false, b'"') => chaine = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => chaine = true,
            b'{' | b'[' => {
                p += 1;
                max = max.max(p);
                if max > MAX_PROFONDEUR_JSON {
                    return max;
                }
            }
            b'}' | b']' => p = p.saturating_sub(1),
            _ => {}
        }
    }
    max
}
