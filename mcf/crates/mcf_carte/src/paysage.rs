//! Paysage (`paysage.json`, `docs/SPEC_PAYSAGE.md`) : marqueurs, rivières (avec cascades) et grottes.
//!
//! - **Marqueur** : point nommé, posé sur la carte (repère, apparition, danger…). Depuis la version 2 : type de jeu
//!   (`apparition_joueur`, `comptoir`…), lacet et propriétés clé → valeur bornées, lus par le jeu (`mcf_monde`).
//! - **Rivière** : tracé cliqué de la source vers l'embouchure. Son lit est **dérivé**, borné à sa profondeur :
//!   il creuse le terrain final, jamais le relief sculpté. Le niveau d'eau se lit sur le relief **source**
//!   (axe et berges hors du lit) et ne remonte jamais : le calcul est stable. Une chute raide devient une cascade.
//! - **Grotte** : tracé souterrain depuis l'entrée, avec l'altitude du sol à chaque point. Le terrain est percé là où
//!   sa surface traverse le volume de la grotte (voir [`GeoGrotte::perce`]).
//!
//! Données **non fiables** : champs connus seulement, tout est borné et vérifié par [`Paysage::valider`].

use std::collections::BTreeMap;

use mcf_geo::{P2, distance};
use serde::{Deserialize, Serialize};

use crate::ids::Id;
use crate::manifeste::Manifeste;
use crate::relief::{BLOC_TERRAIN, Relief};

/// Valeur du champ `format`.
pub const FORMAT: &str = "mcfpaysage";
/// Version écrite.
pub const VERSION: u32 = 2;
/// Versions lues (1 : marqueurs sans type, lacet ni propriétés).
pub const VERSIONS_LUES: [u32; 2] = [1, 2];
/// Marqueurs au plus.
pub const MAX_MARQUEURS: usize = 10_000;
/// Rivières au plus.
pub const MAX_RIVIERES: usize = 2_000;
/// Grottes au plus.
pub const MAX_GROTTES: usize = 500;
/// Points cliqués au plus par tracé.
pub const MAX_POINTS: usize = 500;
/// Cascades posées au plus par rivière.
pub const MAX_CASCADES: usize = 64;
/// Longueur maximale d'un nom (caractères).
pub const MAX_NOM: usize = 64;
/// Longueur maximale d'une note (caractères).
pub const MAX_NOTE: usize = 1_000;
/// Distance minimale entre deux points cliqués successifs (m).
pub const ECART_MIN_M: f64 = 0.5;
/// Largeur d'une rivière (m).
pub const LARGEUR_RIVIERE_M: (f64, f64) = (1.0, 200.0);
/// Profondeur d'une rivière (m).
pub const PROFONDEUR_RIVIERE_M: (f64, f64) = (0.2, 20.0);
/// Hauteur d'une cascade posée (m).
pub const HAUTEUR_CASCADE_M: (f64, f64) = (0.5, 300.0);
/// Largeur d'une grotte (m).
pub const LARGEUR_GROTTE_M: (f64, f64) = (2.0, 60.0);
/// Hauteur d'une grotte (m).
pub const HAUTEUR_GROTTE_M: (f64, f64) = (2.0, 40.0);
/// Profondeur maximale d'un sol de grotte sous l'altitude minimale de la carte (m).
pub const SOUS_MINIMUM_M: f64 = 500.0;

/// Pas d'échantillonnage du profil d'une rivière (m).
pub const PAS_RIVIERE_M: f64 = 2.0;
/// Pas d'échantillonnage de l'axe d'une grotte (m).
pub const PAS_GROTTE_M: f64 = 1.0;
/// Hauteur de la berge au-dessus de l'eau, au bord du lit creusé (m).
pub const BERGE_M: f64 = 0.4;
/// Pente des berges : mètres à l'horizontale pour un mètre à la verticale.
pub const PENTE_BERGE: f64 = 1.5;
/// Pente de l'eau au-delà de laquelle elle chute (tan 35°).
pub const PENTE_CASCADE: f64 = 0.7;
/// Chute minimale d'une cascade (m) : en dessous, c'est un rapide.
pub const CHUTE_CASCADE_M: f64 = 1.5;
/// Roche gardée au-dessus de la voûte quand l'éditeur propose les sols d'une grotte (m).
pub const COUVERTURE_M: f64 = 3.0;

/// Longueur maximale du type d'un marqueur (octets, identifiant sûr).
pub const MAX_TYPE: usize = 32;
/// Propriétés au plus par marqueur.
pub const MAX_PROPRIETES: usize = 32;
/// Longueur maximale d'une clé de propriété (octets, identifiant sûr).
pub const MAX_CLE: usize = 64;
/// Longueur maximale d'une valeur de propriété (octets UTF-8, sans caractère de contrôle).
pub const MAX_VALEUR: usize = 256;
/// Types de marqueur connus du jeu (l'éditeur les propose ; un autre identifiant sûr reste accepté, pour les mods).
pub const TYPES_CONNUS: [&str; 3] = ["apparition_joueur", "comptoir", "garage"];

/// Icône proposée par défaut (pack de marqueurs de l'éditeur).
pub const ICONE_DEFAUT: &str = "carte_repere";
/// Couleur proposée par défaut (sRGB).
pub const COULEUR_DEFAUT: [u8; 3] = [240, 200, 40];

/// Un marqueur.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marqueur {
    /// Nom affiché.
    pub nom: String,
    /// Identifiant de l'icône dans le pack de marqueurs (`services_police`…), jamais un chemin. Une icône inconnue
    /// n'empêche pas d'ouvrir la carte : l'éditeur montre l'icône par défaut.
    pub icone: String,
    /// Couleur de l'icône (sRGB) : les icônes sont blanches, recolorées à l'affichage.
    pub couleur: [u8; 3],
    /// Position au sol `(x, z)`.
    pub position: P2,
    /// Note libre (texte, jamais interprété).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Type de jeu (`apparition_joueur`, `comptoir`…) : identifiant sûr d'au plus [`MAX_TYPE`] octets ; vide : simple
    /// repère de l'éditeur. Version 2.
    #[serde(default, rename = "type", skip_serializing_if = "String::is_empty")]
    pub genre: String,
    /// Lacet (degrés, [0 ; 360[) : rotation autour de +Y, même convention que le cap du décor et des bâtiments
    /// (à 0, l'avant regarde vers +Z, le sud). Version 2.
    #[serde(default, skip_serializing_if = "est_nul")]
    pub lacet_deg: f64,
    /// Propriétés de jeu (`magasin`, `batiment`, `pnj`…) : au plus [`MAX_PROPRIETES`], clé = identifiant sûr d'au
    /// plus [`MAX_CLE`] octets, valeur d'au plus [`MAX_VALEUR`] octets sans caractère de contrôle. Le moteur ne les
    /// interprète pas : le jeu décide de leur sens. Version 2.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub proprietes: BTreeMap<String, String>,
}

fn est_nul(v: &f64) -> bool {
    *v == 0.0
}

/// Identifiant sûr d'au plus `max` octets : minuscules ASCII, chiffres, `_`, `-`.
fn identifiant_sur(s: &str, max: usize) -> bool {
    s.len() <= max && crate::manifeste::nom_sur(s)
}

/// Vérifie un type de jeu (marqueur, zone) : vide, ou identifiant sûr d'au plus [`MAX_TYPE`] octets.
pub fn valider_genre(genre: &str) -> Result<(), String> {
    if genre.is_empty() || identifiant_sur(genre, MAX_TYPE) {
        Ok(())
    } else {
        Err(format!(
            "type non sûr ou de plus de {MAX_TYPE} octets : {genre:?}"
        ))
    }
}

/// Vérifie des propriétés de jeu (marqueur, zone) : [`MAX_PROPRIETES`], [`MAX_CLE`], [`MAX_VALEUR`].
pub fn valider_proprietes(proprietes: &BTreeMap<String, String>) -> Result<(), String> {
    if proprietes.len() > MAX_PROPRIETES {
        return Err(format!("plus de {MAX_PROPRIETES} propriétés"));
    }
    for (cle, valeur) in proprietes {
        if !identifiant_sur(cle, MAX_CLE) {
            return Err(format!(
                "clé de propriété non sûre ou de plus de {MAX_CLE} octets"
            ));
        }
        if valeur.len() > MAX_VALEUR || valeur.chars().any(char::is_control) {
            return Err(format!(
                "propriété « {cle} » : valeur de plus de {MAX_VALEUR} octets ou avec des caractères de contrôle"
            ));
        }
    }
    Ok(())
}

/// Vérifie un nom facultatif (zone, quartier) : au plus [`MAX_NOM`] caractères, sans caractère de contrôle.
pub fn valider_nom_facultatif(nom: &str) -> Result<(), String> {
    if texte_valide(nom, MAX_NOM, false) {
        Ok(())
    } else {
        Err(format!(
            "nom de plus de {MAX_NOM} caractères ou avec des caractères de contrôle"
        ))
    }
}

/// Une cascade posée sur une rivière.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cascade {
    /// Distance depuis la source, le long de l'axe arrondi (m).
    pub distance_m: f64,
    /// Hauteur de la chute (m).
    pub hauteur_m: f64,
    /// Pied B le long de la rivière ; absent : chute ponctuelle historique.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin_m: Option<f64>,
    /// Altitude choisie du point A ; absente : niveau entrant de la rivière.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub niveau_amont_m: Option<f64>,
}

/// Une rivière.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Riviere {
    /// Nom (facultatif).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub nom: String,
    /// Points cliqués, de la source vers l'embouchure.
    pub points: Vec<P2>,
    /// Largeur du lit (m).
    pub largeur_m: f64,
    /// Profondeur d'eau (m).
    pub profondeur_m: f64,
    /// Cascades posées à la main (les chutes raides du terrain en font aussi, sans être enregistrées ici).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cascades: Vec<Cascade>,
}

/// Genre d'un ouvrage souterrain (même modèle de données : tracé, sols, section).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenreSouterrain {
    /// Grotte naturelle (parois rocheuses).
    #[default]
    Grotte,
    /// Tunnel routier ou piéton.
    Tunnel,
    /// Égout.
    Egout,
    /// Tunnel de métro.
    Metro,
    /// Galerie technique (câbles, canalisations).
    Galerie,
    /// Passage secret (parois rocheuses, étroit).
    Passage,
}

impl GenreSouterrain {
    /// Tous, dans l'ordre de l'interface.
    pub const TOUS: [Self; 6] = [
        Self::Grotte,
        Self::Tunnel,
        Self::Egout,
        Self::Metro,
        Self::Galerie,
        Self::Passage,
    ];

    /// Nom affiché.
    pub const fn nom(self) -> &'static str {
        match self {
            Self::Grotte => "Grotte",
            Self::Tunnel => "Tunnel",
            Self::Egout => "Égout",
            Self::Metro => "Métro",
            Self::Galerie => "Galerie technique",
            Self::Passage => "Passage secret",
        }
    }

    /// Couleur dans le Plan (sRGB).
    pub const fn couleur(self) -> [u8; 3] {
        match self {
            Self::Grotte => [160, 108, 62],
            Self::Tunnel => [70, 70, 80],
            Self::Egout => [110, 125, 60],
            Self::Metro => [130, 70, 190],
            Self::Galerie => [215, 130, 40],
            Self::Passage => [150, 40, 40],
        }
    }

    /// Parois rocheuses (sinon béton lisse).
    pub const fn rocheux(self) -> bool {
        matches!(self, Self::Grotte | Self::Passage)
    }

    /// Largeur et hauteur proposées (m).
    pub const fn section_defaut(self) -> (f64, f64) {
        match self {
            Self::Grotte => (6.0, 4.5),
            Self::Tunnel => (10.0, 6.0),
            Self::Egout => (3.0, 2.5),
            Self::Metro => (9.0, 5.5),
            Self::Galerie => (2.5, 2.5),
            Self::Passage => (2.0, 2.2),
        }
    }
}

fn est_grotte(g: &GenreSouterrain) -> bool {
    *g == GenreSouterrain::Grotte
}

/// Une grotte ou un autre ouvrage souterrain (tunnel, égout, métro…).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grotte {
    /// Nom.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub nom: String,
    /// Genre (grotte si absent).
    #[serde(default, skip_serializing_if = "est_grotte")]
    pub genre: GenreSouterrain,
    /// Points cliqués, depuis l'entrée.
    pub points: Vec<P2>,
    /// Altitude du sol à chaque point (m).
    pub sols: Vec<f64>,
    /// Largeur (m).
    pub largeur_m: f64,
    /// Hauteur sous voûte (m).
    pub hauteur_m: f64,
}

/// Tout le paysage d'une carte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paysage {
    /// Toujours [`FORMAT`].
    pub format: String,
    /// Toujours [`VERSION`].
    pub version: u32,
    /// Marqueurs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub marqueurs: BTreeMap<Id, Marqueur>,
    /// Rivières.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rivieres: BTreeMap<Id, Riviere>,
    /// Grottes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub grottes: BTreeMap<Id, Grotte>,
}

impl Default for Paysage {
    fn default() -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            marqueurs: BTreeMap::new(),
            rivieres: BTreeMap::new(),
            grottes: BTreeMap::new(),
        }
    }
}

fn texte_valide(s: &str, max: usize, multiligne: bool) -> bool {
    s.chars().count() <= max && s.chars().all(|c| !c.is_control() || (multiligne && c == '\n'))
}

fn dans(v: f64, (a, b): (f64, f64)) -> bool {
    v.is_finite() && (a..=b).contains(&v)
}

fn trace_valide(points: &[P2], m: &Manifeste) -> Result<(), String> {
    if !(2..=MAX_POINTS).contains(&points.len()) {
        return Err(format!("tracé de 2 à {MAX_POINTS} points"));
    }
    if points
        .iter()
        .any(|p| !p.iter().all(|c| c.is_finite()) || !m.contient(*p))
    {
        return Err("point hors de la carte".into());
    }
    if points.windows(2).any(|s| distance(s[0], s[1]) < ECART_MIN_M) {
        return Err("points confondus".into());
    }
    Ok(())
}

/// Garde les points cliqués distincts (écart minimal) : un double-clic ne double pas le dernier point.
pub fn nettoyer_trace(points: &[P2]) -> Vec<P2> {
    let mut v: Vec<P2> = Vec::with_capacity(points.len());
    for &p in points {
        if v.last().is_none_or(|q| distance(*q, p) >= ECART_MIN_M) {
            v.push(p);
        }
    }
    v
}

impl Marqueur {
    /// Vérifie le marqueur.
    pub fn valider(&self, m: &Manifeste) -> Result<(), String> {
        if self.nom.trim().is_empty() || !texte_valide(&self.nom, MAX_NOM, false) {
            return Err("nom vide, trop long ou avec des caractères de contrôle".into());
        }
        if !crate::manifeste::nom_sur(&self.icone) {
            return Err(format!("identifiant d'icône non sûr : {:?}", self.icone));
        }
        if !texte_valide(&self.note, MAX_NOTE, true) {
            return Err("note trop longue ou avec des caractères de contrôle".into());
        }
        if !self.position.iter().all(|c| c.is_finite()) || !m.contient(self.position) {
            return Err("position hors de la carte".into());
        }
        valider_genre(&self.genre)?;
        if !(self.lacet_deg.is_finite() && (0.0..360.0).contains(&self.lacet_deg)) {
            return Err("lacet hors de [0 ; 360[ degrés".into());
        }
        valider_proprietes(&self.proprietes)
    }

    /// Le marqueur n'utilise-t-il que les champs de la version 1 ?
    fn version_1(&self) -> bool {
        self.genre.is_empty() && self.lacet_deg == 0.0 && self.proprietes.is_empty()
    }

    /// Avant du marqueur dans le plan `(x, z)` (vecteur unitaire), selon [`Marqueur::lacet_deg`].
    pub fn direction(&self) -> P2 {
        let a = self.lacet_deg.to_radians();
        [a.sin(), a.cos()]
    }
}

impl Riviere {
    /// Vérifie la rivière.
    pub fn valider(&self, m: &Manifeste) -> Result<(), String> {
        if !texte_valide(&self.nom, MAX_NOM, false) {
            return Err("nom trop long ou avec des caractères de contrôle".into());
        }
        trace_valide(&self.points, m)?;
        if !dans(self.largeur_m, LARGEUR_RIVIERE_M) {
            return Err(format!(
                "largeur hors de [{} ; {}] m",
                LARGEUR_RIVIERE_M.0, LARGEUR_RIVIERE_M.1
            ));
        }
        if !dans(self.profondeur_m, PROFONDEUR_RIVIERE_M) {
            return Err(format!(
                "profondeur hors de [{} ; {}] m",
                PROFONDEUR_RIVIERE_M.0, PROFONDEUR_RIVIERE_M.1
            ));
        }
        if self.cascades.len() > MAX_CASCADES {
            return Err("trop de cascades".into());
        }
        // Borne large (l'axe arrondi est un peu plus court que la ligne cliquée).
        let longueur = mcf_geo::longueur(&self.points);
        for c in &self.cascades {
            if !dans(c.distance_m, (0.0, longueur)) || !dans(c.hauteur_m, HAUTEUR_CASCADE_M) {
                return Err("cascade hors de la rivière ou de hauteur invalide".into());
            }
            if c.fin_m
                .is_some_and(|b| !b.is_finite() || b <= c.distance_m || b > longueur)
            {
                return Err("Point B de la cascade : après A et dans la rivière.".into());
            }
            if c.niveau_amont_m.is_some_and(|h| {
                !dans(h, (m.altitude_min_m, m.altitude_max_m)) || h - c.hauteur_m < m.altitude_min_m
            }) {
                return Err("Altitudes de cascade hors des limites de la carte.".into());
            }
        }
        Ok(())
    }

    /// Talus de chaque berge, du fond du lit au terrain (m, à l'horizontale).
    pub fn talus_m(&self) -> f64 {
        (self.profondeur_m + BERGE_M) * PENTE_BERGE
    }

    /// Portée du lit creusé de part et d'autre de l'axe (m).
    pub fn portee_m(&self) -> f64 {
        self.largeur_m * 0.5 + self.talus_m()
    }

    /// Demi-largeur du plan d'eau : là où la berge en pente sort de l'eau (m).
    pub fn demi_largeur_eau(&self) -> f64 {
        self.largeur_m * 0.5 + self.talus_m() * self.profondeur_m / (self.profondeur_m + BERGE_M)
    }

    /// Altitude du lit à `ecart` mètres de l'axe pour un niveau d'eau `eau` (`None` au-delà de la portée).
    pub fn lit(&self, eau: f64, ecart: f64) -> Option<f64> {
        let w = self.largeur_m * 0.5;
        let fond = eau - self.profondeur_m;
        if ecart <= w {
            Some(fond)
        } else if ecart <= self.portee_m() {
            Some(fond + (ecart - w) / PENTE_BERGE)
        } else {
            None
        }
    }

    /// Axe arrondi (virages au rayon de quelques largeurs, comme une route), rééchantillonné tous les
    /// [`PAS_RIVIERE_M`].
    pub fn axe(&self) -> Vec<P2> {
        let rayon = (self.largeur_m * 3.0).max(12.0);
        let n = self.points.len();
        let rayons: Vec<f64> = (0..n)
            .map(|i| if i == 0 || i + 1 == n { 0.0 } else { rayon })
            .collect();
        reechantillonner(&mcf_geo::discretiser(&self.points, &rayons, 0.1), PAS_RIVIERE_M)
    }

    /// Profil de l'eau, lu sur le relief **source** (indépendant du lit déjà creusé : stable).
    pub fn profil(&self, source: &Relief) -> ProfilRiviere {
        let axe = self.axe();
        let n = axe.len();
        let mut abscisses = Vec::with_capacity(n);
        let mut cumul = 0.0;
        for (i, p) in axe.iter().enumerate() {
            if i > 0 {
                cumul += distance(axe[i - 1], *p);
            }
            abscisses.push(cumul);
        }
        let ecart_berge = self.portee_m() + 1.0;
        let gauche = mcf_geo::decaler(&axe, ecart_berge);
        let droite = mcf_geo::decaler(&axe, -ecart_berge);
        let mut cascades_posees: Vec<Cascade> = self.cascades.clone();
        cascades_posees.sort_by(|a, b| a.distance_m.total_cmp(&b.distance_m));
        let mut eau: Vec<f64> = Vec::with_capacity(n);
        for i in 0..n {
            let terrain = source
                .hauteur(axe[i])
                .min(source.hauteur(gauche[i]))
                .min(source.hauteur(droite[i]));
            let mut niveau = match eau.last() {
                None => terrain,
                Some(&avant) => {
                    let chute: f64 = cascades_posees
                        .iter()
                        .filter(|c| {
                            c.fin_m.is_none()
                                && c.distance_m > abscisses[i - 1]
                                && c.distance_m <= abscisses[i]
                        })
                        .map(|c| c.hauteur_m)
                        .sum();
                    (avant - chute).min(terrain)
                }
            };
            for c in &cascades_posees {
                if let Some(b) = c.fin_m
                    && abscisses[i] >= c.distance_m
                {
                    let a = abscisses.partition_point(|s| *s < c.distance_m).min(i);
                    let haut = c
                        .niveau_amont_m
                        .unwrap_or_else(|| eau.get(a.saturating_sub(1)).copied().unwrap_or(terrain));
                    let pied = haut - c.hauteur_m;
                    if abscisses[i] <= b {
                        let t = ((abscisses[i] - c.distance_m) / (b - c.distance_m)).clamp(0.0, 1.0);
                        niveau = haut - c.hauteur_m * t;
                    } else {
                        niveau = niveau.min(pied);
                    }
                }
            }
            eau.push(niveau);
        }
        // Cascades : suites de pas plus raides que `PENTE_CASCADE` qui chutent d'au moins `CHUTE_CASCADE_M`.
        let mut cascades = Vec::new();
        let mut debut: Option<usize> = None;
        for i in 1..=n {
            let raide = i < n && {
                let dz = eau[i - 1] - eau[i];
                let dx = (abscisses[i] - abscisses[i - 1]).max(1e-6);
                dz / dx > PENTE_CASCADE
            };
            match (raide, debut) {
                (true, None) => debut = Some(i - 1),
                (false, Some(a)) => {
                    if eau[a] - eau[i - 1] >= CHUTE_CASCADE_M {
                        cascades.push((a, i - 1));
                    }
                    debut = None;
                }
                _ => {}
            }
        }
        for c in &cascades_posees {
            if let Some(b) = c.fin_m {
                let a = abscisses.partition_point(|s| *s < c.distance_m).saturating_sub(1);
                let b = abscisses.partition_point(|s| *s < b).min(n.saturating_sub(1));
                if b > a {
                    cascades.retain(|(x, y)| *y < a || *x > b);
                    cascades.push((a, b));
                }
            }
        }
        let contre_pentes = axe
            .iter()
            .zip(&eau)
            .enumerate()
            .filter(|(_, (p, h))| source.hauteur(**p) - **h > BERGE_M + 0.05)
            .map(|(i, _)| i)
            .collect();
        ProfilRiviere {
            contre_pentes,
            axe,
            abscisses,
            eau,
            cascades,
            demi_largeur_eau: self.demi_largeur_eau(),
        }
    }

    /// Distance depuis la source (le long de l'axe arrondi) du point de l'axe le plus proche de `p`, et l'écart.
    pub fn abscisse_de(&self, p: P2) -> Option<(f64, f64)> {
        abscisse_sur(&self.axe(), p)
    }
}

/// Distance depuis le début de la polyligne du point le plus proche de `p`, et la distance de `p` à la polyligne.
pub fn abscisse_sur(axe: &[P2], p: P2) -> Option<(f64, f64)> {
    let mut meilleur: Option<(f64, f64)> = None;
    let mut cumul = 0.0;
    for s in axe.windows(2) {
        let (q, t) = projection(p, s[0], s[1]);
        let l = distance(s[0], s[1]);
        let d = distance(p, q);
        if meilleur.is_none_or(|(_, e)| d < e) {
            meilleur = Some((cumul + l * t, d));
        }
        cumul += l;
    }
    meilleur
}

/// Profil de l'eau d'une rivière (dérivé).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProfilRiviere {
    /// Échantillons nécessitant de retoucher le relief ou le tracé ; le creusement est volontairement borné.
    pub contre_pentes: Vec<usize>,
    /// Axe arrondi, un point tous les [`PAS_RIVIERE_M`] environ.
    pub axe: Vec<P2>,
    /// Distance depuis la source de chaque point (m).
    pub abscisses: Vec<f64>,
    /// Niveau de l'eau à chaque point (m), jamais croissant.
    pub eau: Vec<f64>,
    /// Cascades : indices `(haut, pied)` dans l'axe.
    pub cascades: Vec<(usize, usize)>,
    /// Demi-largeur du plan d'eau (m).
    pub demi_largeur_eau: f64,
}

impl ProfilRiviere {
    /// Rectangle englobant `(min, max)` élargi de `marge`.
    pub fn englobant(&self, marge: f64) -> Option<[P2; 2]> {
        englobant(&self.axe, marge)
    }
}

fn englobant(axe: &[P2], marge: f64) -> Option<[P2; 2]> {
    let first = axe.first()?;
    let (mut a, mut b) = (*first, *first);
    for p in axe {
        a = [a[0].min(p[0]), a[1].min(p[1])];
        b = [b[0].max(p[0]), b[1].max(p[1])];
    }
    Some([[a[0] - marge, a[1] - marge], [b[0] + marge, b[1] + marge]])
}

/// Projection de `p` sur le segment `[a, b]` : point et paramètre dans [0 ; 1].
fn projection(p: P2, a: P2, b: P2) -> (P2, f64) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    if l2 <= f64::EPSILON {
        return (a, 0.0);
    }
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0);
    ([a[0] + d[0] * t, a[1] + d[1] * t], t)
}

/// Polyligne rééchantillonnée : un point tous les `pas` mètres (les extrémités sont gardées).
pub fn reechantillonner(ligne: &[P2], pas: f64) -> Vec<P2> {
    let total = mcf_geo::longueur(ligne);
    if ligne.len() < 2 || total <= 0.0 || pas <= 0.0 {
        return ligne.to_vec();
    }
    let n = ((total / pas).ceil() as usize).clamp(1, mcf_geo::trace::MAX_POINTS_DISCRETS);
    let mut v = Vec::with_capacity(n + 1);
    v.push(ligne[0]);
    let (mut i, mut debut_seg) = (0, 0.0);
    for k in 1..n {
        let d = total * k as f64 / n as f64;
        while i + 2 < ligne.len() && debut_seg + distance(ligne[i], ligne[i + 1]) < d {
            debut_seg += distance(ligne[i], ligne[i + 1]);
            i += 1;
        }
        let (a, b) = (ligne[i], ligne[i + 1]);
        let l = distance(a, b);
        let t = if l > 0.0 {
            ((d - debut_seg) / l).clamp(0.0, 1.0)
        } else {
            0.0
        };
        v.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
    }
    v.push(ligne[ligne.len() - 1]);
    v.dedup_by(|a, b| distance(*a, *b) < 1e-9);
    v
}

/// Creuse le lit des rivières dans `terrain` (le terrain ne fait que baisser). Avec `blocs`, seuls les échantillons
/// de ces blocs de terrain ([`BLOC_TERRAIN`]) sont touchés.
pub fn creuser_rivieres<'a>(
    terrain: &mut Relief,
    source: &Relief,
    rivieres: impl IntoIterator<Item = (&'a Riviere, &'a ProfilRiviere)>,
    blocs: Option<&std::collections::BTreeSet<(usize, usize)>>,
) {
    let (nx, res, o) = (terrain.nx, terrain.resolution, terrain.origine);
    for (r, profil) in rivieres {
        let portee = r.portee_m();
        for i in 1..profil.axe.len() {
            let (a, b) = (profil.axe[i - 1], profil.axe[i]);
            let (ea, eb) = (profil.eau[i - 1], profil.eau[i]);
            let c = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            let zone = terrain.zone_disque(c, distance(a, b) * 0.5 + portee);
            for iz in zone.z0..zone.z1 {
                for ix in zone.x0..zone.x1 {
                    if blocs.is_some_and(|bl| !bl.contains(&(ix / BLOC_TERRAIN, iz / BLOC_TERRAIN))) {
                        continue;
                    }
                    let p = [o[0] + ix as f64 * res, o[1] + iz as f64 * res];
                    let (q, t) = projection(p, a, b);
                    let Some(lit) = r.lit(ea + (eb - ea) * t, distance(p, q)) else {
                        continue;
                    };
                    let h = &mut terrain.h[iz * nx + ix];
                    // Un tracé à contre-pente ne doit pas éventrer une colline jusqu'au niveau d'eau aval.
                    // Le lit est borné par la profondeur demandée, lue sur la source immuable (idempotence).
                    let minimum = source.h[iz * nx + ix] - (r.profondeur_m + BERGE_M) as f32;
                    let cible = (lit as f32).max(minimum);
                    if cible < *h {
                        *h = cible;
                    }
                }
            }
        }
    }
}

impl Grotte {
    /// Vérifie la grotte.
    pub fn valider(&self, m: &Manifeste) -> Result<(), String> {
        if !texte_valide(&self.nom, MAX_NOM, false) {
            return Err("nom trop long ou avec des caractères de contrôle".into());
        }
        trace_valide(&self.points, m)?;
        if self.sols.len() != self.points.len() {
            return Err("un sol par point".into());
        }
        let plage = (m.altitude_min_m - SOUS_MINIMUM_M, m.altitude_max_m);
        if self.sols.iter().any(|s| !dans(*s, plage)) {
            return Err("sol hors de la plage d'altitude".into());
        }
        if !dans(self.largeur_m, LARGEUR_GROTTE_M) {
            return Err(format!(
                "largeur hors de [{} ; {}] m",
                LARGEUR_GROTTE_M.0, LARGEUR_GROTTE_M.1
            ));
        }
        if !dans(self.hauteur_m, HAUTEUR_GROTTE_M) {
            return Err(format!(
                "hauteur hors de [{} ; {}] m",
                HAUTEUR_GROTTE_M.0, HAUTEUR_GROTTE_M.1
            ));
        }
        Ok(())
    }

    /// Géométrie dérivée : axe arrondi, un point par mètre, sol interpolé le long des points cliqués.
    pub fn geo(&self) -> GeoGrotte {
        let n = self.points.len();
        let rayon = (self.largeur_m * 2.0).max(6.0);
        let rayons: Vec<f64> = (0..n)
            .map(|i| if i == 0 || i + 1 == n { 0.0 } else { rayon })
            .collect();
        let axe = reechantillonner(&mcf_geo::discretiser(&self.points, &rayons, 0.05), PAS_GROTTE_M);
        // Sol : interpolé selon la distance parcourue, ramenée de l'axe arrondi à la ligne cliquée.
        let mut cumul_clic = vec![0.0];
        for s in self.points.windows(2) {
            cumul_clic.push(cumul_clic.last().copied().unwrap_or(0.0) + distance(s[0], s[1]));
        }
        let total_clic = cumul_clic.last().copied().unwrap_or(0.0);
        let total_axe = mcf_geo::longueur(&axe).max(1e-9);
        let mut sols = Vec::with_capacity(axe.len());
        let mut cumul = 0.0;
        for (i, p) in axe.iter().enumerate() {
            if i > 0 {
                cumul += distance(axe[i - 1], *p);
            }
            let d = cumul / total_axe * total_clic;
            let k = cumul_clic
                .windows(2)
                .position(|w| d <= w[1])
                .unwrap_or(n.saturating_sub(2));
            let (d0, d1) = (cumul_clic[k], cumul_clic[k + 1]);
            let t = if d1 > d0 {
                ((d - d0) / (d1 - d0)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            sols.push(self.sols[k] + (self.sols[k + 1] - self.sols[k]) * t);
        }
        GeoGrotte {
            axe,
            sols,
            demi_largeur: self.largeur_m * 0.5,
            hauteur: self.hauteur_m,
            genre: self.genre,
        }
    }
}

/// Rampe de pente constante entre les deux portails, y compris dans les courbes.
pub fn sols_tunnel(points: &[P2], terrain: &Relief) -> Vec<f64> {
    let (Some(&a), Some(&b)) = (points.first(), points.last()) else {
        return Vec::new();
    };
    let debut = terrain.hauteur_maillage(a);
    let pente = (terrain.hauteur_maillage(b) - debut) / mcf_geo::longueur(points).max(1e-9);
    let mut distance_m = 0.0;
    points
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            if i > 0 {
                distance_m += distance(points[i - 1], p);
            }
            debut + pente * distance_m
        })
        .collect()
}

/// Sols proposés pour une grotte tracée le long de `points` sous le terrain `terrain` : le sol part du terrain de
/// l'entrée, puis reste à plat ou descend pour garder [`COUVERTURE_M`] de roche au-dessus de la voûte (sauf dans les
/// premiers mètres, là où l'entrée perce le flanc). Jamais sous la borne de validation.
pub fn proposer_sols(points: &[P2], terrain: &Relief, hauteur: f64, m: &Manifeste) -> Vec<f64> {
    let plancher = m.altitude_min_m - SOUS_MINIMUM_M;
    let Some(&p0) = points.first() else {
        return Vec::new();
    };
    let entree = (hauteur + COUVERTURE_M) * 2.0;
    let mut sols = vec![terrain.hauteur(p0).max(plancher)];
    let mut parcouru = 0.0;
    for s in points.windows(2) {
        let l = distance(s[0], s[1]);
        let pas = ((l / 2.0).ceil() as usize).clamp(1, 10_000);
        let mut sol = sols.last().copied().unwrap_or(0.0);
        for k in 1..=pas {
            let t = k as f64 / pas as f64;
            if parcouru + l * t < entree {
                continue;
            }
            let q = [
                s[0][0] + (s[1][0] - s[0][0]) * t,
                s[0][1] + (s[1][1] - s[0][1]) * t,
            ];
            sol = sol.min(terrain.hauteur(q) - hauteur - COUVERTURE_M);
        }
        parcouru += l;
        sols.push(sol.max(plancher));
    }
    sols
}

/// Sols d'un ouvrage enterré sur toute sa longueur : voûte à `profondeur` mètres sous le terrain à chaque point
/// (aucune ouverture : les accès se font par des marqueurs ou d'autres ouvrages).
pub fn sols_enterres(
    points: &[P2],
    terrain: &Relief,
    hauteur: f64,
    profondeur: f64,
    m: &Manifeste,
) -> Vec<f64> {
    let plancher = m.altitude_min_m - SOUS_MINIMUM_M;
    points
        .iter()
        .map(|p| (terrain.hauteur(*p) - profondeur - hauteur).max(plancher))
        .collect()
}

/// Géométrie d'une grotte (dérivée).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GeoGrotte {
    /// Axe arrondi, un point par mètre environ.
    pub axe: Vec<P2>,
    /// Altitude du sol à chaque point de l'axe.
    pub sols: Vec<f64>,
    /// Demi-largeur (m).
    pub demi_largeur: f64,
    /// Hauteur sous voûte (m).
    pub hauteur: f64,
    /// Genre (aspect des parois).
    pub genre: GenreSouterrain,
}

impl GeoGrotte {
    /// Rectangle englobant `(min, max)` élargi de `marge`.
    pub fn englobant(&self, marge: f64) -> Option<[P2; 2]> {
        englobant(&self.axe, marge)
    }

    /// Point de l'axe le plus proche de `p` : écart à l'axe et altitude du sol à cet endroit.
    pub fn proche(&self, p: P2) -> Option<(f64, f64)> {
        let mut meilleur: Option<(f64, f64)> = None;
        let mut hors_portail = false;
        for (i, s) in self.axe.windows(2).enumerate() {
            let (q, t) = projection(p, s[0], s[1]);
            let d = distance(p, q);
            if meilleur.is_none_or(|(e, _)| d < e) {
                // Pas de demi-disque de terrain percé au-delà des deux portails plans.
                let cote = |q: P2| (p[0] - q[0]) * (s[1][0] - s[0][0]) + (p[1] - q[1]) * (s[1][1] - s[0][1]);
                hors_portail = self.genre == GenreSouterrain::Tunnel
                    && ((i == 0 && cote(s[0]) < 0.0) || (i + 2 == self.axe.len() && cote(s[1]) > 0.0));
                meilleur = Some((d, self.sols[i] + (self.sols[i + 1] - self.sols[i]) * t));
            }
        }
        if hors_portail { None } else { meilleur }
    }

    /// Hauteur de la voûte au-dessus du sol à `ecart` mètres de l'axe (demi-ellipse ; 0 au-delà de la largeur).
    pub fn voute(&self, ecart: f64) -> f64 {
        let u = (ecart / self.demi_largeur.max(1e-6)).clamp(0.0, 1.0);
        self.hauteur * (1.0 - u * u).sqrt()
    }

    /// Le terrain d'altitude `h` en `p` traverse-t-il le volume de la grotte (il faut alors le percer) ?
    /// Une marge de `marge` mètres élargit le volume (bords de l'ouverture).
    pub fn perce(&self, p: P2, h: f64, marge: f64) -> bool {
        let Some((ecart, sol)) = self.proche(p) else {
            return false;
        };
        ecart <= self.demi_largeur + marge
            && h >= sol - marge
            && h <= sol + self.voute(ecart.min(self.demi_largeur)) + marge
    }

    /// Altitude du sol de la grotte sous `p` si `p` est dans son emprise.
    pub fn sol(&self, p: P2) -> Option<f64> {
        self.proche(p)
            .filter(|(ecart, _)| *ecart <= self.demi_largeur)
            .map(|(_, sol)| sol)
    }
}

impl Paysage {
    /// Vérifie tout le paysage (donnée non fiable).
    pub fn valider(&self, m: &Manifeste) -> Result<(), String> {
        if self.format != FORMAT || !VERSIONS_LUES.contains(&self.version) {
            return Err(format!(
                "format attendu « {FORMAT} » en version {VERSIONS_LUES:?}"
            ));
        }
        if self.version == 1 && !self.marqueurs.values().all(Marqueur::version_1) {
            return Err("paysage v1 avec des marqueurs typés (réservé à la v2)".into());
        }
        if self.marqueurs.len() > MAX_MARQUEURS {
            return Err("trop de marqueurs".into());
        }
        if self.rivieres.len() > MAX_RIVIERES {
            return Err("trop de rivières".into());
        }
        if self.grottes.len() > MAX_GROTTES {
            return Err("trop de grottes".into());
        }
        for (id, x) in &self.marqueurs {
            x.valider(m).map_err(|e| format!("marqueur {id} : {e}"))?;
        }
        for (id, x) in &self.rivieres {
            x.valider(m).map_err(|e| format!("rivière {id} : {e}"))?;
        }
        for (id, x) in &self.grottes {
            x.valider(m).map_err(|e| format!("grotte {id} : {e}"))?;
        }
        Ok(())
    }

    /// Marqueur le plus proche de `p` à moins de `rayon` mètres.
    pub fn marqueur_en(&self, p: P2, rayon: f64) -> Option<Id> {
        self.marqueurs
            .iter()
            .map(|(id, x)| (*id, distance(x.position, p)))
            .filter(|(_, d)| *d <= rayon)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    /// Rivière dont le plan d'eau passe à moins de `marge` mètres de `p`.
    pub fn riviere_en(&self, p: P2, marge: f64) -> Option<Id> {
        self.rivieres
            .iter()
            .filter_map(|(id, r)| {
                let d = mcf_geo::distance_polyligne(p, &r.points) - r.largeur_m * 0.5;
                (d <= marge).then_some((*id, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    /// Grotte dont l'emprise passe à moins de `marge` mètres de `p`.
    pub fn grotte_en(&self, p: P2, marge: f64) -> Option<Id> {
        self.grottes
            .iter()
            .filter_map(|(id, g)| {
                let d = mcf_geo::distance_polyligne(p, &g.points) - g.largeur_m * 0.5;
                (d <= marge).then_some((*id, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m() -> Manifeste {
        Manifeste::nouveau("t", 512.0)
    }

    /// Pente douce vers +X avec une marche de 6 m à x = 0.
    fn relief_marche(m: &Manifeste) -> Relief {
        let mut r = Relief::plat(m, 0.0);
        for iz in 0..r.nz {
            for ix in 0..r.nx {
                let p = r.position(ix, iz);
                let h = 40.0 - p[0] * 0.02 - if p[0] > 0.0 { 6.0 } else { 0.0 };
                let i = r.index(ix, iz);
                r.h[i] = h as f32;
            }
        }
        r
    }

    fn riviere() -> Riviere {
        Riviere {
            nom: "Test".into(),
            points: vec![[-200.0, 0.0], [200.0, 0.0]],
            largeur_m: 8.0,
            profondeur_m: 1.5,
            cascades: Vec::new(),
        }
    }

    #[test]
    fn eau_qui_ne_remonte_jamais_et_cascade_sur_la_marche() {
        let m = m();
        let src = relief_marche(&m);
        let p = riviere().profil(&src);
        assert!(
            p.eau.windows(2).all(|w| w[1] <= w[0] + 1e-9),
            "l'eau descend toujours"
        );
        assert_eq!(
            p.cascades.len(),
            1,
            "une cascade sur la marche : {:?}",
            p.cascades
        );
        let (a, b) = p.cascades[0];
        assert!(p.eau[a] - p.eau[b] >= 5.0, "chute d'environ 6 m");
        let x = p.axe[b][0];
        assert!((-8.0..=8.0).contains(&x), "cascade à la marche (x = {x})");
    }

    #[test]
    fn lit_creuse_stable_et_relief_source_intact() {
        let m = m();
        let src = relief_marche(&m);
        let r = riviere();
        let profil = r.profil(&src);
        let mut t = src.clone();
        creuser_rivieres(&mut t, &src, [(&r, &profil)], None);
        // Au milieu du lit : profondeur sous l'eau.
        let p = [-100.0, 0.0];
        let i = profil
            .axe
            .iter()
            .position(|q| distance(*q, p) < 1.5)
            .expect("point");
        let fond = t.hauteur(p);
        assert!(
            (profil.eau[i] - r.profondeur_m - fond).abs() < 0.1,
            "fond à la profondeur voulue"
        );
        // Loin du lit : rien n'a bougé.
        assert_eq!(t.hauteur([-100.0, 60.0]), src.hauteur([-100.0, 60.0]));
        // Le profil se lit sur la source : il ne change pas quand on recreuse.
        assert_eq!(r.profil(&src), profil);
        let mut t2 = t.clone();
        creuser_rivieres(&mut t2, &src, [(&r, &profil)], None);
        assert_eq!(t2.h, t.h, "creuser deux fois = creuser une fois");
    }

    #[test]
    fn riviere_ne_transforme_pas_une_colline_en_canyon() {
        let m = m();
        let mut src = Relief::plat(&m, 0.0);
        for z in 0..src.nz {
            for x in 0..src.nx {
                let p = src.position(x, z);
                src.h[z * src.nx + x] = (20.0 * (1.0 - p[0].abs() / 50.0).max(0.0)) as f32;
            }
        }
        let r = riviere();
        let p = r.profil(&src);
        assert!(!p.contre_pentes.is_empty());
        let mut t = src.clone();
        creuser_rivieres(&mut t, &src, [(&r, &p)], None);
        for (h, avant) in t.h.iter().zip(&src.h) {
            assert!(*h >= *avant - (r.profondeur_m + BERGE_M) as f32 - 0.001);
        }
        assert!(t.hauteur([0.0, 0.0]) > 15.0, "colline conservée");
    }

    #[test]
    fn cascade_deux_points_reglables_et_ancienne_forme_lue() {
        let m = m();
        let src = Relief::plat(&m, 10.0);
        let mut r = riviere();
        r.cascades.push(Cascade {
            distance_m: 80.0,
            fin_m: Some(100.0),
            niveau_amont_m: Some(10.0),
            hauteur_m: 6.0,
        });
        assert_eq!(r.valider(&m), Ok(()));
        let p = r.profil(&src);
        let a = p.abscisses.iter().position(|s| *s >= 80.0).expect("A");
        let b = p.abscisses.iter().position(|s| *s >= 100.0).expect("B");
        assert!((p.eau[a] - 10.0).abs() < 0.7);
        assert!((p.eau[b] - 4.0).abs() < 0.7);
        assert!(!p.cascades.is_empty());
        let ancienne: Cascade =
            serde_json::from_str(r#"{"distance_m":10.0,"hauteur_m":2.0}"#).expect("cascade historique");
        assert!(ancienne.fin_m.is_none() && ancienne.niveau_amont_m.is_none());
        r.cascades[0].fin_m = Some(70.0);
        assert!(r.valider(&m).is_err());
    }

    #[test]
    fn cascade_posee_fait_chuter_l_eau() {
        let m = m();
        let src = Relief::plat(&m, 10.0);
        let mut r = riviere();
        r.cascades.push(Cascade {
            distance_m: 100.0,
            hauteur_m: 4.0,
            ..Default::default()
        });
        let p = r.profil(&src);
        assert!((p.eau[0] - 10.0).abs() < 1e-9);
        assert!((p.eau.last().copied().unwrap_or(0.0) - 6.0).abs() < 1e-9);
        assert_eq!(p.cascades.len(), 1);
    }

    #[test]
    fn grotte_percee_a_l_entree_seulement() {
        let m = m();
        // Colline vers +X : le terrain monte de 0 à 60 m entre x = 0 et x = 60, puis plateau.
        let mut src = Relief::plat(&m, 0.0);
        for iz in 0..src.nz {
            for ix in 0..src.nx {
                let p = src.position(ix, iz);
                let i = src.index(ix, iz);
                src.h[i] = p[0].clamp(0.0, 60.0) as f32;
            }
        }
        let points = vec![[-4.0, 0.0], [40.0, 0.0], [120.0, 0.0]];
        let sols = proposer_sols(&points, &src, 5.0, &m);
        let g = Grotte {
            nom: "G".into(),
            genre: GenreSouterrain::Grotte,
            points,
            sols,
            largeur_m: 6.0,
            hauteur_m: 5.0,
        };
        g.valider(&m).expect("valide");
        let geo = g.geo();
        // Entrée au pied de la colline : percée.
        assert!(geo.perce([1.0, 0.0], src.hauteur([1.0, 0.0]), 0.0));
        // Sous le plateau : la roche couvre la voûte.
        for x in [60.0, 100.0] {
            let (_, sol) = geo.proche([x, 0.0]).expect("axe");
            assert!(
                sol + 5.0 + COUVERTURE_M <= src.hauteur([x, 0.0]) + 1e-6,
                "couverture à x = {x}"
            );
            assert!(!geo.perce([x, 0.0], src.hauteur([x, 0.0]), 0.0));
        }
        // À côté de la grotte : jamais percé.
        assert!(!geo.perce([1.0, 20.0], src.hauteur([1.0, 20.0]), 0.0));
        assert_eq!(geo.sol([100.0, 1.0]).map(|s| s < 60.0), Some(true));
    }

    #[test]
    fn pieges_refuses() {
        let m = m();
        let mut p = Paysage::default();
        p.marqueurs.insert(
            Id::nouveau(),
            Marqueur {
                nom: "A".into(),
                icone: "carte_danger".into(),
                couleur: [230, 60, 50],
                position: [0.0, 0.0],
                note: "ligne 1\nligne 2".into(),
                genre: String::new(),
                lacet_deg: 0.0,
                proprietes: BTreeMap::new(),
            },
        );
        p.valider(&m).expect("valide");
        let mut q = p.clone();
        q.marqueurs.values_mut().for_each(|x| x.nom = "\u{1b}[31m".into());
        assert!(q.valider(&m).is_err(), "caractères de contrôle");
        let mut q = p.clone();
        q.marqueurs.values_mut().for_each(|x| x.position = [1e9, 0.0]);
        assert!(q.valider(&m).is_err(), "hors carte");
        let mut q = p.clone();
        q.marqueurs.values_mut().for_each(|x| x.icone = "../png/x".into());
        assert!(q.valider(&m).is_err(), "icône en chemin");
        let mut q = p.clone();
        let mut r = riviere();
        r.largeur_m = f64::NAN;
        q.rivieres.insert(Id::nouveau(), r);
        assert!(q.valider(&m).is_err(), "largeur NaN");
        let mut q = p.clone();
        q.grottes.insert(
            Id::nouveau(),
            Grotte {
                nom: String::new(),
                genre: GenreSouterrain::Egout,
                points: vec![[0.0, 0.0], [10.0, 0.0]],
                sols: vec![0.0],
                largeur_m: 6.0,
                hauteur_m: 4.0,
            },
        );
        assert!(q.valider(&m).is_err(), "sols incohérents");
        let json = r#"{"format":"mcfpaysage","version":1,"marqueurs":{},"pirate":1}"#;
        assert!(serde_json::from_str::<Paysage>(json).is_err(), "champ inconnu");
    }

    #[test]
    fn marqueurs_types_bornes() {
        let m = m();
        let mut p = Paysage::default();
        let id = Id::nouveau();
        p.marqueurs.insert(
            id,
            Marqueur {
                nom: "Épicerie".into(),
                icone: ICONE_DEFAUT.into(),
                couleur: COULEUR_DEFAUT,
                position: [10.0, -5.0],
                note: String::new(),
                genre: "comptoir".into(),
                lacet_deg: 90.0,
                proprietes: [
                    ("magasin".to_owned(), "epicerie_kavala".to_owned()),
                    ("batiment".to_owned(), "0123456789abcdef".to_owned()),
                    ("pnj".to_owned(), "vendeur_1".to_owned()),
                ]
                .into(),
            },
        );
        p.valider(&m).expect("valide");
        let d = p.marqueurs[&id].direction();
        assert!((d[0] - 1.0).abs() < 1e-12 && d[1].abs() < 1e-12, "{d:?}");
        // Aller-retour JSON : le type s'écrit `type`, les propriétés gardées.
        let json = serde_json::to_string(&p).expect("json");
        assert!(json.contains(r#""type":"comptoir""#), "{json}");
        let relu: Paysage = serde_json::from_str(&json).expect("relu");
        assert_eq!(relu, p);

        let cas: [(&str, fn(&mut Marqueur)); 9] = [
            ("valeur trop longue", |x| {
                x.proprietes.insert("magasin".into(), "a".repeat(MAX_VALEUR + 1));
            }),
            ("valeur multi-octets trop longue", |x| {
                x.proprietes
                    .insert("magasin".into(), "é".repeat(MAX_VALEUR / 2 + 1));
            }),
            ("clé trop longue", |x| {
                x.proprietes.insert("k".repeat(MAX_CLE + 1), "v".into());
            }),
            ("clé non sûre", |x| {
                x.proprietes.insert("../x".into(), "v".into());
            }),
            ("valeur avec contrôle", |x| {
                x.proprietes.insert("pnj".into(), "a\nb".into());
            }),
            ("trop de propriétés", |x| {
                for i in 0..=MAX_PROPRIETES {
                    x.proprietes.insert(format!("k{i}"), "v".into());
                }
            }),
            ("type non sûr", |x| x.genre = "Comptoir!".into()),
            ("type trop long", |x| x.genre = "a".repeat(MAX_TYPE + 1)),
            ("lacet hors bornes", |x| x.lacet_deg = 360.0),
        ];
        for (quoi, piege) in cas {
            let mut q = p.clone();
            q.marqueurs.values_mut().for_each(piege);
            assert!(q.valider(&m).is_err(), "{quoi}");
        }
        let mut q = p.clone();
        q.marqueurs.values_mut().for_each(|x| x.lacet_deg = f64::NAN);
        assert!(q.valider(&m).is_err(), "lacet NaN");
        // Bornes exactes acceptées.
        let mut q = p.clone();
        q.marqueurs.values_mut().for_each(|x| {
            x.genre = "a".repeat(MAX_TYPE);
            x.proprietes.clear();
            for i in 0..MAX_PROPRIETES - 1 {
                x.proprietes.insert(format!("k{i}"), "v".into());
            }
            x.proprietes
                .insert("k".repeat(MAX_CLE), "é".repeat(MAX_VALEUR / 2));
        });
        q.valider(&m).expect("bornes exactes");
        // Un paysage v1 ne porte pas de marqueur typé ; un v1 simple reste lu.
        let mut q = p.clone();
        q.version = 1;
        assert!(q.valider(&m).is_err(), "v1 typé");
        q.marqueurs.values_mut().for_each(|x| {
            x.genre.clear();
            x.lacet_deg = 0.0;
            x.proprietes.clear();
        });
        q.valider(&m).expect("v1 simple");
    }

    #[test]
    fn reechantillonnage_regulier() {
        let v = reechantillonner(&[[0.0, 0.0], [10.0, 0.0], [10.0, 7.0]], 2.0);
        assert_eq!(v.first(), Some(&[0.0, 0.0]));
        assert_eq!(v.last(), Some(&[10.0, 7.0]));
        assert!(v.windows(2).all(|w| distance(w[0], w[1]) <= 2.0 + 1e-9));
    }
}
