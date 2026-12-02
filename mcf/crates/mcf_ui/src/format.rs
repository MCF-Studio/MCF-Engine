//! Format `*.mcfui.json` (version 1) : structures, validation stricte, lecture et écriture texte.
//!
//! Un fichier d'interface est **non fiable** (spec `docs/SPEC_EDITEUR_INTERFACES.md`, § 5) : taille et profondeur
//! contrôlées avant l'analyse, champs inconnus refusés partout, aucun chemin (images par nom, boutons par nom
//! d'action), nombres finis et bornés, textes sans caractère de contrôle. Rien dans le fichier n'est exécuté.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

pub use mcf_scene::format::{IdEntite, ident_sur, nom_sur};

/// Valeur du champ `format`.
pub const FORMAT: &str = "mcfui";
/// Version du format.
pub const VERSION: u32 = 1;
/// Extension des fichiers d'interface.
pub const EXTENSION: &str = ".mcfui.json";
/// Taille maximale d'un fichier (octets).
pub const MAX_OCTETS: u64 = 2 * 1024 * 1024;
/// Profondeur maximale d'imbrication JSON.
pub const MAX_PROFONDEUR_JSON: usize = 16;
/// Éléments par interface au plus.
pub const MAX_ELEMENTS: usize = 5_000;
/// Longueur maximale d'un texte affiché (caractères).
pub const MAX_TEXTE: usize = 2_000;
/// Coordonnée maximale d'un décalage (px, en valeur absolue).
pub const MAX_POSITION: f32 = 100_000.0;
/// Taille maximale d'un élément, d'une marge, d'un écart (px).
pub const MAX_TAILLE: f32 = 100_000.0;
/// Taille de police admise (px).
pub const POLICE: (f32, f32) = (4.0, 512.0);
/// Épaisseur de bordure maximale (px).
pub const MAX_BORDURE: f32 = 256.0;
/// Résolution de référence admise : largeur, hauteur (px).
pub const REFERENCE_MIN: [u32; 2] = [320, 240];
/// Résolution de référence admise, maximum (px).
pub const REFERENCE_MAX: [u32; 2] = [7680, 4320];
/// Segments d'un identifiant d'interface au plus.
pub const MAX_SEGMENTS: usize = 6;
/// Longueur maximale d'un identifiant d'interface (octets).
pub const MAX_ID_INTERFACE: usize = 200;
/// Longueur maximale d'un nom d'action ou d'image (octets).
pub const MAX_IDENT: usize = 64;
/// Options d'une liste de choix, onglets d'un groupe d'onglets, au plus.
pub const MAX_OPTIONS: usize = 64;
/// Limite de caractères d'un champ de saisie, au plus.
pub const MAX_CARACTERES: u32 = 1_000;
/// Bornes d'un curseur (valeur absolue).
pub const MAX_CURSEUR: f32 = 1.0e9;

// ---------------------------------------------------------------------------------------------------------------
// Identifiants
// ---------------------------------------------------------------------------------------------------------------

/// Identifiant d'interface : chemin relatif sous `<projet>/interfaces/`, sans extension, segments [`ident_sur`]
/// séparés par `/` (au plus [`MAX_SEGMENTS`]). Jamais `.`, `..`, `\`, `:` ni chemin absolu.
pub fn id_interface_sur(s: &str) -> bool {
    s.len() <= MAX_ID_INTERFACE && {
        let n = s.split('/').count();
        (1..=MAX_SEGMENTS).contains(&n) && s.split('/').all(ident_sur)
    }
}

/// Nom d'action de bouton : 1 à 64 octets parmi `a-z 0-9 _ - .`, sans point au début ni à la fin, ni deux points
/// de suite (`menu.jouer`).
pub fn action_sure(s: &str) -> bool {
    (1..=MAX_IDENT).contains(&s.len())
        && s.split('.').all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        })
}

/// Nom d'image : `<ident>.png`, sans dossier.
pub fn nom_image_sur(s: &str) -> bool {
    s.len() <= MAX_IDENT && s.strip_suffix(".png").is_some_and(ident_sur)
}

/// Texte affiché : borné, sans caractère de contrôle sauf retour à la ligne et tabulation.
pub fn texte_sur(s: &str) -> bool {
    s.chars().count() <= MAX_TEXTE && !s.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
}

// ---------------------------------------------------------------------------------------------------------------
// Structures
// ---------------------------------------------------------------------------------------------------------------

/// Couleur sRGB `[r, g, b, a]`, composantes dans [0, 1].
pub type Couleur = [f32; 4];

/// Blanc opaque.
pub const BLANC: Couleur = [1.0, 1.0, 1.0, 1.0];
/// Transparent.
pub const TRANSPARENT: Couleur = [0.0, 0.0, 0.0, 0.0];

/// Une interface : arbre d'éléments (liste plate, `parent` par identifiant).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interface {
    /// Toujours [`FORMAT`].
    pub format: String,
    /// Toujours [`VERSION`].
    pub version: u32,
    /// Nom affiché.
    pub nom: String,
    /// Résolution pour laquelle l'interface est dessinée (px).
    #[serde(default = "reference_defaut")]
    pub reference: [u32; 2],
    /// Éléments ; l'ordre de la liste est l'ordre des frères (le dernier est dessiné au-dessus).
    #[serde(default)]
    pub elements: Vec<Element>,
}

fn reference_defaut() -> [u32; 2] {
    [1920, 1080]
}

/// Un élément d'interface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Element {
    /// Identifiant stable.
    pub id: IdEntite,
    /// Nom affiché (et nom par lequel le jeu retrouve l'élément).
    pub nom: String,
    /// Parent (absent : racine).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<IdEntite>,
    /// Affiché.
    #[serde(default = "vrai", skip_serializing_if = "est_vrai")]
    pub visible: bool,
    /// Point d'accroche dans le parent et dans l'élément, `[0, 0]` haut gauche, `[1, 1]` bas droite.
    #[serde(default, skip_serializing_if = "est_nul2")]
    pub ancre: [f32; 2],
    /// Décalage depuis le point d'accroche (px, Y vers le bas).
    #[serde(default, skip_serializing_if = "est_nul2")]
    pub position: [f32; 2],
    /// Largeur, hauteur (px).
    #[serde(default = "taille_defaut")]
    pub taille: [f32; 2],
    /// Remplit le parent moins ces marges `[gauche, haut, droite, bas]` (px) ; `ancre`, `position`, `taille`
    /// ignorés.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remplir: Option<[f32; 4]>,
    /// Ce que l'élément affiche.
    pub contenu: Contenu,
}

fn vrai() -> bool {
    true
}
fn est_vrai(b: &bool) -> bool {
    *b
}
fn est_nul2(v: &[f32; 2]) -> bool {
    *v == [0.0, 0.0]
}
fn taille_defaut() -> [f32; 2] {
    [200.0, 100.0]
}

/// Contenu d'un élément (exactement un genre).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Contenu {
    /// Rectangle (fond, bordure, coins arrondis), conteneur d'autres éléments.
    Panneau(Panneau),
    /// Texte.
    Texte(Texte),
    /// Bouton cliquable avec étiquette.
    Bouton(Bouton),
    /// Image PNG du projet.
    Image(ImageUi),
    /// Barre de progression (vie, chargement).
    Barre(Barre),
    /// Champ de saisie de texte.
    Saisie(Saisie),
    /// Case à cocher avec libellé.
    Case(Case),
    /// Curseur (glissière) entre deux valeurs.
    Curseur(Curseur),
    /// Liste de choix déroulante.
    Choix(Choix),
    /// Groupe d'onglets : un enfant (page) par onglet.
    Onglets(Onglets),
}

impl Contenu {
    /// Nom du genre, pour l'affichage.
    pub fn genre(&self) -> &'static str {
        match self {
            Self::Panneau(_) => "Panneau",
            Self::Texte(_) => "Texte",
            Self::Bouton(_) => "Bouton",
            Self::Image(_) => "Image",
            Self::Barre(_) => "Barre",
            Self::Saisie(_) => "Saisie",
            Self::Case(_) => "Case à cocher",
            Self::Curseur(_) => "Curseur",
            Self::Choix(_) => "Liste de choix",
            Self::Onglets(_) => "Onglets",
        }
    }
}

/// Disposition des enfants d'un panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    /// Chaque enfant placé par son ancre.
    #[default]
    Libre,
    /// Enfants empilés de haut en bas.
    Colonne,
    /// Enfants alignés de gauche à droite.
    Ligne,
}

/// Alignement des enfants dans un panneau en colonne ou en ligne.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignement {
    /// Au début (haut ou gauche).
    #[default]
    Debut,
    /// Au centre.
    Centre,
    /// À la fin (bas ou droite).
    Fin,
}

/// Alignement horizontal d'un texte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlignementTexte {
    /// À gauche.
    #[default]
    Gauche,
    /// Centré.
    Centre,
    /// À droite.
    Droite,
}

/// Alignement vertical d'un texte dans sa boîte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Vertical {
    /// En haut.
    #[default]
    Haut,
    /// Au milieu.
    Centre,
    /// En bas.
    Bas,
}

/// Sens de remplissage d'une barre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sens {
    /// Se remplit vers la droite.
    #[default]
    Droite,
    /// Se remplit vers la gauche.
    Gauche,
    /// Se remplit vers le haut.
    Haut,
    /// Se remplit vers le bas.
    Bas,
}

fn est_defaut<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}
fn est_zero(v: &f32) -> bool {
    *v == 0.0
}
fn est_blanc(c: &Couleur) -> bool {
    *c == BLANC
}

/// Panneau.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Panneau {
    /// Couleur de fond.
    #[serde(default = "fond_panneau")]
    pub fond: Couleur,
    /// Épaisseur de bordure (px).
    #[serde(default, skip_serializing_if = "est_zero")]
    pub bordure: f32,
    /// Couleur de bordure.
    #[serde(default = "couleur_bordure", skip_serializing_if = "est_couleur_bordure")]
    pub couleur_bordure: Couleur,
    /// Rayon des coins (px).
    #[serde(default, skip_serializing_if = "est_zero")]
    pub arrondi: f32,
    /// Placement des enfants.
    #[serde(default, skip_serializing_if = "est_defaut")]
    pub disposition: Disposition,
    /// Espace entre enfants (colonne, ligne) (px).
    #[serde(default, skip_serializing_if = "est_zero")]
    pub ecart: f32,
    /// Marge intérieure (colonne, ligne) (px).
    #[serde(default, skip_serializing_if = "est_zero")]
    pub marge_interne: f32,
    /// Alignement des enfants sur l'axe secondaire (colonne, ligne).
    #[serde(default, skip_serializing_if = "est_defaut")]
    pub alignement: Alignement,
    /// Contenu défilant (molette, barre de défilement) quand il dépasse : listes.
    #[serde(default, skip_serializing_if = "est_defaut")]
    pub defilement: bool,
}

fn fond_panneau() -> Couleur {
    [0.08, 0.09, 0.11, 0.85]
}
fn couleur_bordure() -> Couleur {
    [1.0, 1.0, 1.0, 0.25]
}
fn est_couleur_bordure(c: &Couleur) -> bool {
    *c == couleur_bordure()
}

impl Default for Panneau {
    fn default() -> Self {
        Self {
            fond: fond_panneau(),
            bordure: 0.0,
            couleur_bordure: couleur_bordure(),
            arrondi: 8.0,
            disposition: Disposition::Libre,
            ecart: 0.0,
            marge_interne: 0.0,
            alignement: Alignement::Debut,
            defilement: false,
        }
    }
}

/// Texte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texte {
    /// Le texte (retours à la ligne permis).
    pub texte: String,
    /// Taille de police (px).
    #[serde(default = "police_defaut")]
    pub taille: f32,
    /// Couleur.
    #[serde(default = "blanc", skip_serializing_if = "est_blanc")]
    pub couleur: Couleur,
    /// Alignement horizontal.
    #[serde(default, skip_serializing_if = "est_defaut")]
    pub alignement: AlignementTexte,
    /// Alignement vertical dans la boîte.
    #[serde(default, skip_serializing_if = "est_defaut")]
    pub vertical: Vertical,
    /// En gras.
    #[serde(default, skip_serializing_if = "est_defaut")]
    pub gras: bool,
}

fn police_defaut() -> f32 {
    32.0
}
fn blanc() -> Couleur {
    BLANC
}

impl Default for Texte {
    fn default() -> Self {
        Self {
            texte: "Texte".into(),
            taille: police_defaut(),
            couleur: BLANC,
            alignement: AlignementTexte::Gauche,
            vertical: Vertical::Centre,
            gras: false,
        }
    }
}

/// Bouton.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bouton {
    /// Étiquette.
    pub texte: String,
    /// Taille de police (px).
    #[serde(default = "police_bouton")]
    pub taille_texte: f32,
    /// Couleur de l'étiquette.
    #[serde(default = "blanc", skip_serializing_if = "est_blanc")]
    pub couleur_texte: Couleur,
    /// Fond au repos.
    #[serde(default = "fond_bouton")]
    pub fond: Couleur,
    /// Fond au survol.
    #[serde(default = "fond_survol")]
    pub fond_survol: Couleur,
    /// Fond pendant l'appui.
    #[serde(default = "fond_appui")]
    pub fond_appui: Couleur,
    /// Épaisseur de bordure (px).
    #[serde(default, skip_serializing_if = "est_zero")]
    pub bordure: f32,
    /// Couleur de bordure.
    #[serde(default = "couleur_bordure", skip_serializing_if = "est_couleur_bordure")]
    pub couleur_bordure: Couleur,
    /// Rayon des coins (px).
    #[serde(default, skip_serializing_if = "est_zero")]
    pub arrondi: f32,
    /// Action envoyée au jeu au clic ([`action_sure`]).
    pub action: String,
}

fn police_bouton() -> f32 {
    28.0
}
fn fond_bouton() -> Couleur {
    [0.16, 0.42, 0.85, 1.0]
}
fn fond_survol() -> Couleur {
    [0.24, 0.52, 0.95, 1.0]
}
fn fond_appui() -> Couleur {
    [0.10, 0.30, 0.66, 1.0]
}

impl Default for Bouton {
    fn default() -> Self {
        Self {
            texte: "Bouton".into(),
            taille_texte: police_bouton(),
            couleur_texte: BLANC,
            fond: fond_bouton(),
            fond_survol: fond_survol(),
            fond_appui: fond_appui(),
            bordure: 0.0,
            couleur_bordure: couleur_bordure(),
            arrondi: 10.0,
            action: "bouton".into(),
        }
    }
}

/// Image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct ImageUi {
    /// Nom d'un PNG de `<projet>/interfaces/images/` ([`nom_image_sur`]) ; vide : pas encore choisie.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub image: String,
    /// Teinte multipliée (blanc : couleurs d'origine).
    #[serde(default = "blanc", skip_serializing_if = "est_blanc")]
    pub teinte: Couleur,
}

/// Barre de progression.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Barre {
    /// Remplissage dans [0, 1].
    pub valeur: f32,
    /// Couleur du fond.
    #[serde(default = "fond_barre")]
    pub fond: Couleur,
    /// Couleur du remplissage.
    #[serde(default = "couleur_barre")]
    pub couleur: Couleur,
    /// Rayon des coins (px).
    #[serde(default, skip_serializing_if = "est_zero")]
    pub arrondi: f32,
    /// Sens de remplissage.
    #[serde(default, skip_serializing_if = "est_defaut")]
    pub sens: Sens,
}

fn fond_barre() -> Couleur {
    [0.0, 0.0, 0.0, 0.55]
}
fn couleur_barre() -> Couleur {
    [0.30, 0.85, 0.40, 1.0]
}

impl Default for Barre {
    fn default() -> Self {
        Self {
            valeur: 0.75,
            fond: fond_barre(),
            couleur: couleur_barre(),
            arrondi: 6.0,
            sens: Sens::Droite,
        }
    }
}

/// Caractères admis dans un champ de saisie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filtre {
    /// Tout caractère imprimable.
    #[default]
    Tout,
    /// Chiffres seulement.
    Chiffres,
    /// Lettres, chiffres, espace, `_` et `-` (pseudo).
    Alphanumerique,
}

impl Filtre {
    /// Le caractère est admis.
    pub fn admet(self, c: char) -> bool {
        match self {
            Self::Tout => !c.is_control(),
            Self::Chiffres => c.is_ascii_digit(),
            Self::Alphanumerique => c.is_alphanumeric() || matches!(c, ' ' | '_' | '-'),
        }
    }
}

fn accent() -> Couleur {
    [0.24, 0.52, 0.95, 1.0]
}
fn police_controle() -> f32 {
    24.0
}
fn fond_saisie() -> Couleur {
    [0.05, 0.06, 0.08, 0.9]
}
fn deux() -> f32 {
    2.0
}
fn soixante_quatre() -> u32 {
    64
}

/// Champ de saisie d'une ligne. Entrée envoie l'action avec le texte. (Pas de masquage de mot de passe : Bevy 0.20
/// ne le permet pas encore.)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Saisie {
    /// Texte initial.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub valeur: String,
    /// Texte indicatif affiché quand le champ est vide (« Votre pseudo »).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub indice: String,
    /// Taille de police (px).
    #[serde(default = "police_controle")]
    pub taille_texte: f32,
    /// Couleur du texte.
    #[serde(default = "blanc", skip_serializing_if = "est_blanc")]
    pub couleur_texte: Couleur,
    /// Fond.
    #[serde(default = "fond_saisie")]
    pub fond: Couleur,
    /// Bordure au repos.
    #[serde(default = "couleur_bordure", skip_serializing_if = "est_couleur_bordure")]
    pub couleur_bordure: Couleur,
    /// Bordure quand le champ a le clavier.
    #[serde(default = "accent")]
    pub couleur_focus: Couleur,
    /// Épaisseur de bordure (px).
    #[serde(default = "deux")]
    pub bordure: f32,
    /// Rayon des coins (px).
    #[serde(default, skip_serializing_if = "est_zero")]
    pub arrondi: f32,
    /// Nombre de caractères au plus.
    #[serde(default = "soixante_quatre")]
    pub max_caracteres: u32,
    /// Caractères admis.
    #[serde(default, skip_serializing_if = "est_defaut")]
    pub filtre: Filtre,
    /// Action envoyée avec le texte quand on appuie sur Entrée.
    pub action: String,
}

impl Default for Saisie {
    fn default() -> Self {
        Self {
            valeur: String::new(),
            indice: "Écrire ici…".into(),
            taille_texte: police_controle(),
            couleur_texte: BLANC,
            fond: fond_saisie(),
            couleur_bordure: couleur_bordure(),
            couleur_focus: accent(),
            bordure: 2.0,
            arrondi: 8.0,
            max_caracteres: 64,
            filtre: Filtre::Tout,
            action: "saisie".into(),
        }
    }
}

/// Case à cocher.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    /// Libellé à droite de la case.
    pub texte: String,
    /// Cochée au départ.
    #[serde(default, skip_serializing_if = "est_defaut")]
    pub cochee: bool,
    /// Taille de police (px).
    #[serde(default = "police_controle")]
    pub taille_texte: f32,
    /// Couleur du libellé.
    #[serde(default = "blanc", skip_serializing_if = "est_blanc")]
    pub couleur_texte: Couleur,
    /// Couleur de la case cochée.
    #[serde(default = "accent")]
    pub couleur: Couleur,
    /// Action envoyée (avec vrai / faux) à chaque changement.
    pub action: String,
}

impl Default for Case {
    fn default() -> Self {
        Self {
            texte: "Option".into(),
            cochee: false,
            taille_texte: police_controle(),
            couleur_texte: BLANC,
            couleur: accent(),
            action: "case".into(),
        }
    }
}

/// Curseur (glissière).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Curseur {
    /// Valeur à gauche.
    #[serde(default)]
    pub min: f32,
    /// Valeur à droite.
    pub max: f32,
    /// Valeur de départ.
    pub valeur: f32,
    /// Pas (0 : continu).
    #[serde(default, skip_serializing_if = "est_zero")]
    pub pas: f32,
    /// Couleur du rail.
    #[serde(default = "fond_barre")]
    pub fond: Couleur,
    /// Couleur de la partie remplie.
    #[serde(default = "accent")]
    pub couleur: Couleur,
    /// Couleur de la poignée.
    #[serde(default = "blanc", skip_serializing_if = "est_blanc")]
    pub couleur_poignee: Couleur,
    /// Action envoyée avec la valeur à chaque changement.
    pub action: String,
}

impl Default for Curseur {
    fn default() -> Self {
        Self {
            min: 0.0,
            max: 100.0,
            valeur: 50.0,
            pas: 1.0,
            fond: fond_barre(),
            couleur: accent(),
            couleur_poignee: BLANC,
            action: "curseur".into(),
        }
    }
}

/// Liste de choix déroulante.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choix {
    /// Options (1 à 64).
    pub options: Vec<String>,
    /// Option choisie au départ (indice).
    #[serde(default, skip_serializing_if = "est_defaut")]
    pub choisi: u32,
    /// Taille de police (px).
    #[serde(default = "police_controle")]
    pub taille_texte: f32,
    /// Couleur du texte.
    #[serde(default = "blanc", skip_serializing_if = "est_blanc")]
    pub couleur_texte: Couleur,
    /// Fond.
    #[serde(default = "fond_choix")]
    pub fond: Couleur,
    /// Fond d'une ligne survolée.
    #[serde(default = "fond_choix_survol")]
    pub fond_survol: Couleur,
    /// Fond de la liste ouverte.
    #[serde(default = "fond_liste")]
    pub fond_liste: Couleur,
    /// Rayon des coins (px).
    #[serde(default, skip_serializing_if = "est_zero")]
    pub arrondi: f32,
    /// Action envoyée avec l'option choisie.
    pub action: String,
}

fn fond_choix() -> Couleur {
    [0.16, 0.18, 0.22, 1.0]
}
fn fond_choix_survol() -> Couleur {
    [0.24, 0.27, 0.33, 1.0]
}
fn fond_liste() -> Couleur {
    [0.11, 0.12, 0.15, 1.0]
}

impl Default for Choix {
    fn default() -> Self {
        Self {
            options: vec!["Basse".into(), "Moyenne".into(), "Haute".into()],
            choisi: 1,
            taille_texte: police_controle(),
            couleur_texte: BLANC,
            fond: fond_choix(),
            fond_survol: fond_choix_survol(),
            fond_liste: fond_liste(),
            arrondi: 8.0,
            action: "choix".into(),
        }
    }
}

/// Groupe d'onglets : barre de titres en haut, et les enfants de l'élément comme pages (le 1er enfant pour le 1er
/// onglet…). Seule la page de l'onglet choisi est affichée.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Onglets {
    /// Titres des onglets (1 à 64).
    pub onglets: Vec<String>,
    /// Onglet affiché au départ (indice).
    #[serde(default, skip_serializing_if = "est_defaut")]
    pub choisi: u32,
    /// Hauteur de la barre des titres (px).
    #[serde(default = "hauteur_barre")]
    pub hauteur_barre: f32,
    /// Taille de police (px).
    #[serde(default = "police_controle")]
    pub taille_texte: f32,
    /// Couleur des titres.
    #[serde(default = "blanc", skip_serializing_if = "est_blanc")]
    pub couleur_texte: Couleur,
    /// Fond de la barre.
    #[serde(default = "fond_liste")]
    pub fond: Couleur,
    /// Fond de l'onglet actif.
    #[serde(default = "accent")]
    pub fond_actif: Couleur,
    /// Fond de la page.
    #[serde(default = "fond_panneau")]
    pub fond_page: Couleur,
    /// Rayon des coins (px).
    #[serde(default, skip_serializing_if = "est_zero")]
    pub arrondi: f32,
    /// Action envoyée avec l'onglet choisi.
    pub action: String,
}

fn hauteur_barre() -> f32 {
    48.0
}

impl Default for Onglets {
    fn default() -> Self {
        Self {
            onglets: vec!["Général".into(), "Son".into(), "Contrôles".into()],
            choisi: 0,
            hauteur_barre: hauteur_barre(),
            taille_texte: police_controle(),
            couleur_texte: BLANC,
            fond: fond_liste(),
            fond_actif: accent(),
            fond_page: fond_panneau(),
            arrondi: 10.0,
            action: "onglets".into(),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Interface : construction, arbre, validation, texte
// ---------------------------------------------------------------------------------------------------------------

impl Element {
    /// Nouvel élément (identifiant neuf) à la racine.
    pub fn nouveau(nom: impl Into<String>, contenu: Contenu) -> Self {
        let taille = match &contenu {
            Contenu::Panneau(_) => [400.0, 300.0],
            Contenu::Texte(_) => [320.0, 60.0],
            Contenu::Bouton(_) => [260.0, 64.0],
            Contenu::Image(_) => [128.0, 128.0],
            Contenu::Barre(_) => [300.0, 24.0],
            Contenu::Saisie(_) => [360.0, 56.0],
            Contenu::Case(_) => [280.0, 40.0],
            Contenu::Curseur(_) => [320.0, 32.0],
            Contenu::Choix(_) => [300.0, 52.0],
            Contenu::Onglets(_) => [640.0, 420.0],
        };
        Self {
            id: IdEntite::nouveau(),
            nom: nom.into(),
            parent: None,
            visible: true,
            ancre: [0.0, 0.0],
            position: [0.0, 0.0],
            taille,
            remplir: None,
            contenu,
        }
    }
}

impl Interface {
    /// Interface vide (référence 1920 × 1080).
    pub fn nouvelle(nom: impl Into<String>) -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            nom: nom.into(),
            reference: reference_defaut(),
            elements: Vec::new(),
        }
    }

    /// Position d'un élément dans la liste.
    pub fn index(&self, id: IdEntite) -> Option<usize> {
        self.elements.iter().position(|e| e.id == id)
    }

    /// Élément par identifiant.
    pub fn element(&self, id: IdEntite) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }

    /// Élément par identifiant, modifiable.
    pub fn element_mut(&mut self, id: IdEntite) -> Option<&mut Element> {
        self.elements.iter_mut().find(|e| e.id == id)
    }

    /// Enfants directs d'un parent (ou racines), dans l'ordre.
    pub fn enfants(&self, parent: Option<IdEntite>) -> impl Iterator<Item = &Element> {
        self.elements.iter().filter(move |e| e.parent == parent)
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
            if garde > self.elements.len() {
                return false;
            }
            courant = self.element(c).and_then(|e| e.parent);
        }
        false
    }

    /// Identifiants d'un élément et de tous ses descendants (lui d'abord, ordre de la liste ensuite).
    pub fn sous_arbre(&self, id: IdEntite) -> Vec<IdEntite> {
        self.elements
            .iter()
            .filter(|e| self.est_ancetre(id, e.id))
            .map(|e| e.id)
            .collect()
    }

    /// Indices des éléments, chaque parent avant ses enfants (ordre des frères conservé). `None` si l'arbre est
    /// incohérent (parent absent, cycle).
    pub fn ordre_parents_dabord(&self) -> Option<Vec<usize>> {
        let index: HashMap<IdEntite, usize> =
            self.elements.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
        let mut enfants: HashMap<Option<IdEntite>, Vec<usize>> = HashMap::new();
        for (i, e) in self.elements.iter().enumerate() {
            if let Some(p) = e.parent
                && !index.contains_key(&p)
            {
                return None;
            }
            enfants.entry(e.parent).or_default().push(i);
        }
        let mut ordre = Vec::with_capacity(self.elements.len());
        let mut pile: Vec<usize> = enfants
            .get(&None)
            .map(|v| v.iter().rev().copied().collect())
            .unwrap_or_default();
        while let Some(i) = pile.pop() {
            ordre.push(i);
            if let Some(v) = enfants.get(&Some(self.elements[i].id)) {
                pile.extend(v.iter().rev().copied());
            }
        }
        (ordre.len() == self.elements.len()).then_some(ordre)
    }

    /// Validation complète (schéma déjà fermé par serde).
    pub fn valider(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!(
                "format « {} » inattendu (attendu « {FORMAT} »)",
                self.format
            ));
        }
        if self.version != VERSION {
            return Err(format!(
                "version {} non prise en charge (attendu {VERSION})",
                self.version
            ));
        }
        if !nom_sur(&self.nom) {
            return Err("nom d'interface vide, trop long ou avec caractère de contrôle".into());
        }
        let [l, h] = self.reference;
        if !(REFERENCE_MIN[0]..=REFERENCE_MAX[0]).contains(&l)
            || !(REFERENCE_MIN[1]..=REFERENCE_MAX[1]).contains(&h)
        {
            return Err(format!(
                "résolution de référence {l} × {h} hors bornes ({} × {} à {} × {})",
                REFERENCE_MIN[0], REFERENCE_MIN[1], REFERENCE_MAX[0], REFERENCE_MAX[1]
            ));
        }
        if self.elements.len() > MAX_ELEMENTS {
            return Err(format!("trop d'éléments (max {MAX_ELEMENTS})"));
        }
        let mut vus = HashSet::new();
        for e in &self.elements {
            if !vus.insert(e.id) {
                return Err(format!("identifiant en double : {}", e.id));
            }
            valider_element(e).map_err(|m| format!("élément « {} » : {m}", e.nom))?;
        }
        if self.ordre_parents_dabord().is_none() {
            return Err("arbre incohérent : parent absent ou cycle de parents".into());
        }
        Ok(())
    }

    /// Lit et valide un texte (taille et profondeur contrôlées avant l'analyse).
    pub fn depuis_json(texte: &str) -> Result<Self, String> {
        if texte.len() as u64 > MAX_OCTETS {
            return Err(format!("fichier d'interface trop gros (max {MAX_OCTETS} octets)"));
        }
        let texte = texte.strip_prefix('\u{FEFF}').unwrap_or(texte);
        if profondeur_json(texte) > MAX_PROFONDEUR_JSON {
            return Err("JSON trop imbriqué".into());
        }
        let i: Self = serde_json::from_str(texte).map_err(|e| format!("interface illisible : {e}"))?;
        i.valider()?;
        Ok(i)
    }

    /// Texte JSON indenté, terminé par un saut de ligne. Refuse une interface que la relecture refuserait.
    pub fn vers_json(&self) -> Result<String, String> {
        self.valider()?;
        let mut t =
            serde_json::to_string_pretty(self).map_err(|e| format!("sérialisation impossible : {e}"))?;
        t.push('\n');
        if t.len() as u64 > MAX_OCTETS {
            return Err("interface trop grosse pour être enregistrée".into());
        }
        Ok(t)
    }
}

fn fini_dans(v: f32, min: f32, max: f32) -> bool {
    v.is_finite() && (min..=max).contains(&v)
}

fn couleur_sure(c: &Couleur) -> bool {
    c.iter().all(|&v| fini_dans(v, 0.0, 1.0))
}

fn verifier_couleur(c: &Couleur, quoi: &str) -> Result<(), String> {
    if couleur_sure(c) {
        Ok(())
    } else {
        Err(format!("{quoi} : composantes dans [0, 1] attendues"))
    }
}

fn verifier_borne(v: f32, min: f32, max: f32, quoi: &str) -> Result<(), String> {
    if fini_dans(v, min, max) {
        Ok(())
    } else {
        Err(format!("{quoi} : {v} hors de [{min}, {max}]"))
    }
}

fn valider_element(e: &Element) -> Result<(), String> {
    if !nom_sur(&e.nom) {
        return Err("nom vide, trop long ou avec caractère de contrôle".into());
    }
    if e.parent == Some(e.id) {
        return Err("parent de lui-même".into());
    }
    for v in e.ancre {
        verifier_borne(v, 0.0, 1.0, "ancre")?;
    }
    for v in e.position {
        verifier_borne(v, -MAX_POSITION, MAX_POSITION, "position")?;
    }
    for v in e.taille {
        verifier_borne(v, 0.0, MAX_TAILLE, "taille")?;
    }
    if let Some(m) = e.remplir {
        for v in m {
            verifier_borne(v, -MAX_TAILLE, MAX_TAILLE, "marge")?;
        }
    }
    match &e.contenu {
        Contenu::Panneau(p) => {
            verifier_couleur(&p.fond, "fond")?;
            verifier_couleur(&p.couleur_bordure, "couleur de bordure")?;
            verifier_borne(p.bordure, 0.0, MAX_BORDURE, "bordure")?;
            verifier_borne(p.arrondi, 0.0, MAX_TAILLE, "arrondi")?;
            verifier_borne(p.ecart, 0.0, MAX_TAILLE, "écart")?;
            verifier_borne(p.marge_interne, 0.0, MAX_TAILLE, "marge interne")?;
        }
        Contenu::Texte(t) => {
            if !texte_sur(&t.texte) {
                return Err(format!(
                    "texte trop long (max {MAX_TEXTE}) ou avec caractère de contrôle"
                ));
            }
            verifier_borne(t.taille, POLICE.0, POLICE.1, "taille de police")?;
            verifier_couleur(&t.couleur, "couleur")?;
        }
        Contenu::Bouton(b) => {
            if !texte_sur(&b.texte) {
                return Err(format!(
                    "étiquette trop longue (max {MAX_TEXTE}) ou avec caractère de contrôle"
                ));
            }
            verifier_borne(b.taille_texte, POLICE.0, POLICE.1, "taille de police")?;
            for (c, quoi) in [
                (&b.couleur_texte, "couleur du texte"),
                (&b.fond, "fond"),
                (&b.fond_survol, "fond au survol"),
                (&b.fond_appui, "fond à l'appui"),
                (&b.couleur_bordure, "couleur de bordure"),
            ] {
                verifier_couleur(c, quoi)?;
            }
            verifier_borne(b.bordure, 0.0, MAX_BORDURE, "bordure")?;
            verifier_borne(b.arrondi, 0.0, MAX_TAILLE, "arrondi")?;
            if !action_sure(&b.action) {
                return Err(format!(
                    "action « {} » invalide (a-z, 0-9, _, - et . ; 64 caractères au plus)",
                    b.action
                ));
            }
        }
        Contenu::Image(i) => {
            if !i.image.is_empty() && !nom_image_sur(&i.image) {
                return Err(format!(
                    "image « {} » invalide (nom de fichier .png du projet attendu)",
                    i.image
                ));
            }
            verifier_couleur(&i.teinte, "teinte")?;
        }
        Contenu::Barre(b) => {
            verifier_borne(b.valeur, 0.0, 1.0, "valeur")?;
            verifier_couleur(&b.fond, "fond")?;
            verifier_couleur(&b.couleur, "couleur")?;
            verifier_borne(b.arrondi, 0.0, MAX_TAILLE, "arrondi")?;
        }
        Contenu::Saisie(c) => {
            if !(1..=MAX_CARACTERES).contains(&c.max_caracteres) {
                return Err(format!("limite de caractères hors de [1, {MAX_CARACTERES}]"));
            }
            if !texte_sur(&c.valeur)
                || c.valeur.contains('\n')
                || c.valeur.chars().count() > c.max_caracteres as usize
            {
                return Err("valeur trop longue, sur plusieurs lignes ou avec caractère de contrôle".into());
            }
            if !texte_sur(&c.indice) || c.indice.contains('\n') {
                return Err("indice trop long ou avec caractère de contrôle".into());
            }
            verifier_borne(c.taille_texte, POLICE.0, POLICE.1, "taille de police")?;
            for (col, quoi) in [
                (&c.couleur_texte, "couleur du texte"),
                (&c.fond, "fond"),
                (&c.couleur_bordure, "couleur de bordure"),
                (&c.couleur_focus, "couleur de focus"),
            ] {
                verifier_couleur(col, quoi)?;
            }
            verifier_borne(c.bordure, 0.0, MAX_BORDURE, "bordure")?;
            verifier_borne(c.arrondi, 0.0, MAX_TAILLE, "arrondi")?;
            verifier_action(&c.action)?;
        }
        Contenu::Case(c) => {
            if !texte_sur(&c.texte) {
                return Err("libellé trop long ou avec caractère de contrôle".into());
            }
            verifier_borne(c.taille_texte, POLICE.0, POLICE.1, "taille de police")?;
            verifier_couleur(&c.couleur_texte, "couleur du texte")?;
            verifier_couleur(&c.couleur, "couleur")?;
            verifier_action(&c.action)?;
        }
        Contenu::Curseur(c) => {
            verifier_borne(c.min, -MAX_CURSEUR, MAX_CURSEUR, "minimum")?;
            verifier_borne(c.max, -MAX_CURSEUR, MAX_CURSEUR, "maximum")?;
            if c.min >= c.max {
                return Err("minimum supérieur ou égal au maximum".into());
            }
            verifier_borne(c.valeur, c.min, c.max, "valeur")?;
            verifier_borne(c.pas, 0.0, c.max - c.min, "pas")?;
            verifier_couleur(&c.fond, "fond")?;
            verifier_couleur(&c.couleur, "couleur")?;
            verifier_couleur(&c.couleur_poignee, "couleur de la poignée")?;
            verifier_action(&c.action)?;
        }
        Contenu::Choix(c) => {
            verifier_options(&c.options)?;
            if c.choisi as usize >= c.options.len() {
                return Err("option choisie hors de la liste".into());
            }
            verifier_borne(c.taille_texte, POLICE.0, POLICE.1, "taille de police")?;
            for (col, quoi) in [
                (&c.couleur_texte, "couleur du texte"),
                (&c.fond, "fond"),
                (&c.fond_survol, "fond au survol"),
                (&c.fond_liste, "fond de la liste"),
            ] {
                verifier_couleur(col, quoi)?;
            }
            verifier_borne(c.arrondi, 0.0, MAX_TAILLE, "arrondi")?;
            verifier_action(&c.action)?;
        }
        Contenu::Onglets(o) => {
            verifier_options(&o.onglets)?;
            if o.choisi as usize >= o.onglets.len() {
                return Err("onglet affiché hors de la liste".into());
            }
            verifier_borne(o.hauteur_barre, 8.0, MAX_TAILLE, "hauteur de la barre")?;
            verifier_borne(o.taille_texte, POLICE.0, POLICE.1, "taille de police")?;
            for (col, quoi) in [
                (&o.couleur_texte, "couleur du texte"),
                (&o.fond, "fond de la barre"),
                (&o.fond_actif, "fond de l'onglet actif"),
                (&o.fond_page, "fond de la page"),
            ] {
                verifier_couleur(col, quoi)?;
            }
            verifier_borne(o.arrondi, 0.0, MAX_TAILLE, "arrondi")?;
            verifier_action(&o.action)?;
        }
    }
    Ok(())
}

fn verifier_action(a: &str) -> Result<(), String> {
    if action_sure(a) {
        Ok(())
    } else {
        Err(format!(
            "action « {a} » invalide (a-z, 0-9, _, - et . ; 64 caractères au plus)"
        ))
    }
}

/// Libellés d'options ou d'onglets : 1 à [`MAX_OPTIONS`], chacun un nom valide.
fn verifier_options(options: &[String]) -> Result<(), String> {
    if !(1..=MAX_OPTIONS).contains(&options.len()) {
        return Err(format!("1 à {MAX_OPTIONS} libellés attendus"));
    }
    if options.iter().any(|o| !nom_sur(o)) {
        return Err("libellé vide, trop long ou avec caractère de contrôle".into());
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

#[cfg(test)]
mod tests {
    use super::*;

    fn exemple() -> Interface {
        let mut i = Interface::nouvelle("Menu principal");
        let mut fond = Element::nouveau("Fond", Contenu::Panneau(Panneau::default()));
        fond.remplir = Some([0.0; 4]);
        let mut titre = Element::nouveau(
            "Titre",
            Contenu::Texte(Texte {
                texte: "DEAD OR ALIVE\nPaintball".into(),
                alignement: AlignementTexte::Centre,
                ..default_texte()
            }),
        );
        titre.parent = Some(fond.id);
        titre.ancre = [0.5, 0.2];
        let mut jouer = Element::nouveau(
            "Jouer",
            Contenu::Bouton(Bouton {
                action: "menu.jouer".into(),
                ..Bouton::default()
            }),
        );
        jouer.parent = Some(fond.id);
        jouer.ancre = [0.5, 0.6];
        jouer.position = [0.0, -12.5];
        let mut logo = Element::nouveau(
            "Logo",
            Contenu::Image(ImageUi {
                image: "logo_mcf.png".into(),
                teinte: BLANC,
            }),
        );
        logo.visible = false;
        let vie = Element::nouveau("Vie", Contenu::Barre(Barre::default()));
        i.elements = vec![fond, titre, jouer, logo, vie];
        for c in [
            Contenu::Saisie(Saisie::default()),
            Contenu::Case(Case::default()),
            Contenu::Curseur(Curseur::default()),
            Contenu::Choix(Choix::default()),
            Contenu::Onglets(Onglets::default()),
        ] {
            i.elements.push(Element::nouveau(c.genre(), c));
        }
        i
    }

    fn default_texte() -> Texte {
        Texte::default()
    }

    #[test]
    fn aller_retour_identique() {
        let i = exemple();
        let t = i.vers_json().expect("écriture");
        let relu = Interface::depuis_json(&t).expect("relecture");
        assert_eq!(relu, i);
        assert_eq!(relu.vers_json().expect("réécriture"), t, "octet pour octet");
    }

    #[test]
    fn valeurs_par_defaut_omises() {
        let t = exemple().vers_json().expect("écriture");
        assert!(!t.contains("\"visible\": true"));
        assert!(t.contains("\"visible\": false"));
        assert!(!t.contains("\"disposition\""));
    }

    #[test]
    fn champ_inconnu_refuse() {
        let t = exemple().vers_json().expect("écriture").replacen(
            "\"nom\": \"Fond\"",
            "\"nom\": \"Fond\", \"script\": \"x\"",
            1,
        );
        assert!(Interface::depuis_json(&t).is_err());
        let t = r#"{"format":"mcfui","version":1,"nom":"x","elements":[{"id":"0000000000000001","nom":"a","contenu":{"script":{}}}]}"#;
        assert!(Interface::depuis_json(t).is_err());
    }

    #[test]
    fn format_et_version_exacts() {
        let mut i = exemple();
        i.version = 2;
        assert!(i.valider().is_err());
        let mut i = exemple();
        i.format = "mcfscene".into();
        assert!(i.valider().is_err());
    }

    #[test]
    fn nombres_invalides_refuses() {
        let mut i = exemple();
        i.elements[1].taille[0] = f32::NAN;
        assert!(i.valider().is_err());
        let mut i = exemple();
        i.elements[1].ancre = [1.5, 0.0];
        assert!(i.valider().is_err());
        let mut i = exemple();
        i.elements[1].position = [1.0e9, 0.0];
        assert!(i.valider().is_err());
        let mut i = exemple();
        if let Contenu::Texte(t) = &mut i.elements[1].contenu {
            t.couleur = [2.0, 0.0, 0.0, 1.0];
        }
        assert!(i.valider().is_err());
        let mut i = exemple();
        if let Contenu::Barre(b) = &mut i.elements[4].contenu {
            b.valeur = -0.1;
        }
        assert!(i.valider().is_err());
        let mut i = exemple();
        i.reference = [100, 100];
        assert!(i.valider().is_err());
        // JSON : un nombre hors f32 est refusé à l'analyse.
        let t = r#"{"format":"mcfui","version":1,"nom":"x","elements":[{"id":"0000000000000001","nom":"a","taille":[1e60,1],"contenu":{"barre":{"valeur":0.5}}}]}"#;
        assert!(Interface::depuis_json(t).is_err());
    }

    #[test]
    fn noms_actions_images_pieges_refuses() {
        for a in [
            "",
            "Menu",
            "menu..jouer",
            ".menu",
            "menu.",
            "menu/jouer",
            "a b",
            &"a".repeat(65),
        ] {
            assert!(!action_sure(a), "{a}");
        }
        assert!(action_sure("menu.jouer"));
        assert!(action_sure("inventaire.slot-3_x"));
        for n in [
            "../x.png",
            "x.PNG",
            "x.jpg",
            "C:x.png",
            "dossier/x.png",
            ".png",
            "x.png.exe",
        ] {
            assert!(!nom_image_sur(n), "{n}");
        }
        assert!(nom_image_sur("logo_mcf.png"));
        let mut i = exemple();
        if let Contenu::Image(im) = &mut i.elements[3].contenu {
            im.image = "../../secret.png".into();
        }
        assert!(i.valider().is_err());
        let mut i = exemple();
        i.elements[0].nom = "a\u{0007}".into();
        assert!(i.valider().is_err());
        let mut i = exemple();
        if let Contenu::Texte(t) = &mut i.elements[1].contenu {
            t.texte = "a\u{001b}[31m".into();
        }
        assert!(i.valider().is_err());
        let mut i = exemple();
        if let Contenu::Texte(t) = &mut i.elements[1].contenu {
            t.texte = "x".repeat(MAX_TEXTE + 1);
        }
        assert!(i.valider().is_err());
    }

    #[test]
    fn arbre_incoherent_refuse() {
        let mut i = exemple();
        i.elements[1].parent = Some(IdEntite(42));
        assert!(i.valider().is_err(), "parent absent");
        let mut i = exemple();
        let (a, b) = (i.elements[0].id, i.elements[1].id);
        i.elements[0].parent = Some(b);
        i.elements[1].parent = Some(a);
        assert!(i.valider().is_err(), "cycle");
        let mut i = exemple();
        i.elements[2].id = i.elements[1].id;
        assert!(i.valider().is_err(), "doublon");
    }

    #[test]
    fn fichiers_enormes_ou_imbriques_refuses() {
        let t = format!("{}{}", "[".repeat(40), "]".repeat(40));
        assert!(matches!(Interface::depuis_json(&t), Err(e) if e.contains("imbriqué")));
        let gros = " ".repeat(MAX_OCTETS as usize + 1);
        assert!(matches!(Interface::depuis_json(&gros), Err(e) if e.contains("trop gros")));
    }

    #[test]
    fn ordre_et_sous_arbre() {
        let i = exemple();
        let ordre = i.ordre_parents_dabord().expect("arbre");
        assert_eq!(ordre.len(), 10);
        let fond = i.elements[0].id;
        assert_eq!(i.sous_arbre(fond).len(), 3);
        assert!(i.est_ancetre(fond, i.elements[2].id));
        assert!(!i.est_ancetre(i.elements[2].id, fond));
    }
}
