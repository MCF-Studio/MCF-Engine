//! Fiche d'un objet du décor : `<modele>.objet.json`, voisine du `.glb` (`objets-dynamiques.md` § 2).
//!
//! La fiche est un fichier **non fiable** (bibliothèque, mod). La lecture est donc stricte :
//! - taille bornée ([`TAILLE_MAX_OCTETS`]) avant toute analyse ;
//! - version lue en premier : une version inconnue est refusée avec son numéro ;
//! - champ inconnu, champ en double, type faux : refus ;
//! - chaque nombre est fini et dans ses bornes, même s'il ne sert pas à la classe de la fiche ;
//! - les règles entre champs sont vérifiées (seuil seulement pour `cassable`, morceaux seulement pour `cassable`) ;
//! - une fiche fausse est refusée **en entier**, avec le champ en cause dans le message. Aucune valeur n'est corrigée
//!   en silence.
//!
//! Un modèle sans fiche est `fixe` (décision Q-E1) : [`lire_voisine`] rend `None`, l'appelant écrit l'avertissement.
//!
//! Le champ facultatif `lumiere` (décision de Boss, C-2026-12-19-F1, point 6) donne les réglages de la lampe portée
//! par l'objet. La place et l'axe de la lampe viennent du modèle (`SOCK_LUMIERE`), pas de la fiche.

use std::{
    fmt,
    fs::File,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use thiserror::Error;

/// Version de fiche lue par ce moteur.
pub const VERSION: u64 = 1;
/// Taille maximale d'une fiche (octets). Une fiche réelle fait moins de 400 octets.
pub const TAILLE_MAX_OCTETS: usize = 16 * 1024;
/// Nombre maximal de morceaux d'un objet `cassable`. L'état réseau tient les morceaux détachés sur 32 bits.
pub const MORCEAUX_MAX: usize = 32;

/// Bornes de `masse_kg` (kg).
pub const BORNES_MASSE_KG: (f64, f64) = (1.0, 5_000.0);
/// Bornes de `seuil_rupture_ns` (N·s).
pub const BORNES_SEUIL_RUPTURE_NS: (f64, f64) = (100.0, 200_000.0);
/// Bornes de `reapparition_s` (s).
pub const BORNES_REAPPARITION_S: (f64, f64) = (30.0, 7_200.0);
/// Bornes de `degats_vehicule` (part de dégâts, sans unité).
pub const BORNES_DEGATS_VEHICULE: (f64, f64) = (0.0, 1.0);
/// Bornes de `lumiere.lumens` (lm). La rampe de stade de la bibliothèque envoie 90 000 lm.
pub const BORNES_LUMENS: (f64, f64) = (100.0, 200_000.0);
/// Bornes de `lumiere.portee_m` (m).
pub const BORNES_PORTEE_M: (f64, f64) = (1.0, 150.0);
/// Bornes de `lumiere.demi_angle_rad` (rad) : de 3° environ à 90°.
pub const BORNES_DEMI_ANGLE_RAD: (f64, f64) = (0.05, std::f64::consts::FRAC_PI_2);

/// Préfixe du nom d'un morceau dans le modèle et dans la fiche.
pub(crate) const PREFIXE_MORCEAU: &str = "MORCEAU_";
/// Longueur maximale d'un texte de la fiche repris dans un message d'erreur (caractères).
const TEXTE_MAX: usize = 160;

/// Classe d'un objet du décor (`objets-dynamiques.md` § 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Classe {
    /// Collision statique. Rien ne bouge.
    Fixe,
    /// Ancré au sol. L'ancrage cède au-delà du seuil d'impulsion.
    Cassable,
    /// Dort au repos. Devient dynamique au premier contact.
    Mobile,
}

impl Classe {
    /// Nom de la classe dans la fiche.
    pub const fn nom(self) -> &'static str {
        match self {
            Self::Fixe => "fixe",
            Self::Cassable => "cassable",
            Self::Mobile => "mobile",
        }
    }
}

impl fmt::Display for Classe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.nom())
    }
}

/// Matériau de l'objet : son et particules du choc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Materiau {
    /// Métal.
    Metal,
    /// Bois.
    Bois,
    /// Plastique.
    Plastique,
    /// Verre.
    Verre,
    /// Béton.
    Beton,
    /// Végétal.
    Vegetal,
}

/// Réglages physiques d'un objet `cassable` ou `mobile`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CorpsFiche {
    /// Masse de l'objet entier (kg).
    pub masse_kg: f32,
    /// Délai avant le retour à la place d'origine (s).
    pub reapparition_s: f32,
    /// Part de dégâts donnée au véhicule par le choc, de 0 à 1.
    pub degats_vehicule: f32,
}

/// Comportement de l'objet, selon sa classe. Un état impossible (seuil sur un objet `mobile`, morceaux sur un objet
/// `fixe`) ne peut pas être construit.
#[derive(Debug, Clone, PartialEq)]
pub enum Comportement {
    /// Objet fixe.
    Fixe,
    /// Objet cassable.
    Cassable {
        /// Réglages physiques.
        corps: CorpsFiche,
        /// Impulsion d'un seul choc qui fait céder l'ancrage (N·s).
        seuil_rupture_ns: f32,
        /// Numéros `n` des `MORCEAU_<n>`, triés, sans double, de 1 à [`MORCEAUX_MAX`]. Vide : l'objet part entier.
        morceaux: Vec<u8>,
    },
    /// Objet mobile.
    Mobile {
        /// Réglages physiques.
        corps: CorpsFiche,
    },
}

/// Réglages de la lampe portée par l'objet (champ facultatif `lumiere`). Les mêmes réglages servent à chaque
/// `SOCK_LUMIERE` du modèle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LumiereFiche {
    /// Flux lumineux envoyé (lm) : dans le cône pour un spot.
    pub lumens: f32,
    /// Portée (m).
    pub portee_m: f32,
    /// Demi-angle extérieur du cône (rad). `None` : lumière ponctuelle (globe).
    pub demi_angle_rad: Option<f32>,
    /// Lumière chaude (sodium, ampoule) plutôt que froide (LED).
    pub chaude: bool,
}

/// Fiche validée d'un modèle.
#[derive(Debug, Clone, PartialEq)]
pub struct Fiche {
    /// Matériau (son et particules du choc).
    pub materiau: Materiau,
    /// Comportement selon la classe.
    pub comportement: Comportement,
    /// Lampe portée par l'objet, s'il en a une.
    pub lumiere: Option<LumiereFiche>,
}

/// Refus d'une fiche. Le message nomme le champ en cause.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum ErreurFiche {
    /// Le fichier dépasse [`TAILLE_MAX_OCTETS`].
    #[error("fiche trop grande : plus de {plafond} octets")]
    TropGrande {
        /// Plafond (octets).
        plafond: usize,
    },
    /// Le fichier n'a pas pu être lu.
    #[error("lecture du fichier impossible : {0}")]
    Lecture(String),
    /// Le contenu n'est pas une fiche : JSON faux, champ inconnu, champ en double, type faux.
    #[error("fiche illisible : {0}")]
    Json(String),
    /// Le champ `version` manque.
    #[error("champ « version » manquant (version lue par ce moteur : {lue})", lue = VERSION)]
    VersionAbsente,
    /// La version n'est pas celle que ce moteur lit.
    #[error("version {0} non gérée (version lue par ce moteur : {lue})", lue = VERSION)]
    Version(u64),
    /// Un champ obligatoire pour cette classe manque.
    #[error("champ « {champ} » manquant : il est obligatoire pour la classe {classe}")]
    ChampManquant {
        /// Nom du champ.
        champ: &'static str,
        /// Classe de la fiche.
        classe: Classe,
    },
    /// Un champ est présent alors que la classe ne l'accepte pas.
    #[error("champ « {champ} » interdit pour la classe {classe}")]
    ChampInterdit {
        /// Nom du champ.
        champ: &'static str,
        /// Classe de la fiche.
        classe: Classe,
    },
    /// Un nombre est hors de ses bornes.
    #[error("champ « {champ} » hors bornes : {valeur} (attendu : de {min} à {max})")]
    HorsBornes {
        /// Nom du champ.
        champ: &'static str,
        /// Valeur lue.
        valeur: f64,
        /// Borne basse, comprise.
        min: f64,
        /// Borne haute, comprise.
        max: f64,
    },
    /// La liste des morceaux est trop longue.
    #[error("trop de morceaux : {nombre} (plafond : {plafond})", plafond = MORCEAUX_MAX)]
    TropDeMorceaux {
        /// Nombre de morceaux de la fiche.
        nombre: usize,
    },
    /// Un nom de morceau n'a pas la forme attendue.
    #[error(
        "morceau « {0} » refusé : nom attendu MORCEAU_<n>, n de 1 à {plafond}, sans zéro devant",
        plafond = MORCEAUX_MAX
    )]
    NomMorceau(String),
    /// Un morceau est cité deux fois.
    #[error("morceau MORCEAU_{0} cité deux fois")]
    MorceauEnDouble(u8),
}

/// Fiche telle qu'elle est écrite dans le fichier, avant la validation.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FicheBrute {
    /// Déjà vérifiée par [`controler_forme`] ; gardée ici pour que le champ soit connu.
    #[serde(rename = "version")]
    _version: u64,
    classe: Classe,
    materiau: Materiau,
    masse_kg: Option<f64>,
    seuil_rupture_ns: Option<f64>,
    #[serde(default)]
    morceaux: Vec<String>,
    reapparition_s: Option<f64>,
    degats_vehicule: Option<f64>,
    lumiere: Option<LumiereBrute>,
}

/// Champ `lumiere` tel qu'il est écrit dans le fichier.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LumiereBrute {
    lumens: f64,
    portee_m: f64,
    demi_angle_rad: Option<f64>,
    #[serde(default)]
    chaude: bool,
}

/// Première lecture, sur la forme seule :
/// - la racine est un objet JSON. Sans ce contrôle, `serde` accepte aussi un tableau de valeurs dans l'ordre des
///   champs, une seconde écriture que la spec ne décrit pas ;
/// - la version est lue avant les autres champs : une fiche d'une version future est refusée pour sa version, et pas
///   pour un champ que ce moteur ne connaît pas ;
/// - `lumiere`, s'il est présent, est un objet (même raison que pour la racine).
fn controler_forme(octets: &[u8]) -> Result<(), ErreurFiche> {
    let racine: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(octets).map_err(erreur_json)?;
    match racine.get("version") {
        None | Some(serde_json::Value::Null) => return Err(ErreurFiche::VersionAbsente),
        Some(version) => match version.as_u64() {
            Some(VERSION) => {}
            Some(autre) => return Err(ErreurFiche::Version(autre)),
            None => {
                return Err(ErreurFiche::Json(
                    "champ « version » : entier positif attendu".to_owned(),
                ));
            }
        },
    }
    match racine.get("lumiere") {
        None | Some(serde_json::Value::Null | serde_json::Value::Object(_)) => Ok(()),
        Some(_) => Err(ErreurFiche::Json("champ « lumiere » : objet attendu".to_owned())),
    }
}

impl Fiche {
    /// Lit et valide une fiche depuis ses octets.
    pub fn lire(octets: &[u8]) -> Result<Self, ErreurFiche> {
        if octets.len() > TAILLE_MAX_OCTETS {
            return Err(ErreurFiche::TropGrande {
                plafond: TAILLE_MAX_OCTETS,
            });
        }
        // Marque d'ordre des octets (UTF-8) : des éditeurs de texte de Windows l'ajoutent. Elle ne change pas le sens.
        let octets = octets.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(octets);
        controler_forme(octets)?;
        // Seconde lecture, typée : champ inconnu, champ en double et type faux sont refusés ici.
        let brute: FicheBrute = serde_json::from_slice(octets).map_err(erreur_json)?;
        brute.valider()
    }

    /// Lit et valide le fichier `chemin`. Un fichier absent est une erreur ([`lire_voisine`] l'accepte).
    pub fn lire_fichier(chemin: &Path) -> Result<Self, ErreurFiche> {
        match lire_octets(chemin)? {
            Some(octets) => Self::lire(&octets),
            None => Err(ErreurFiche::Lecture("fichier absent".to_owned())),
        }
    }

    /// Classe de l'objet.
    pub const fn classe(&self) -> Classe {
        match self.comportement {
            Comportement::Fixe => Classe::Fixe,
            Comportement::Cassable { .. } => Classe::Cassable,
            Comportement::Mobile { .. } => Classe::Mobile,
        }
    }

    /// Réglages physiques (`None` pour un objet `fixe`).
    pub const fn corps(&self) -> Option<&CorpsFiche> {
        match &self.comportement {
            Comportement::Fixe => None,
            Comportement::Cassable { corps, .. } | Comportement::Mobile { corps } => Some(corps),
        }
    }

    /// Seuil de rupture (N·s), pour un objet `cassable` seulement.
    pub const fn seuil_rupture_ns(&self) -> Option<f32> {
        match self.comportement {
            Comportement::Cassable { seuil_rupture_ns, .. } => Some(seuil_rupture_ns),
            Comportement::Fixe | Comportement::Mobile { .. } => None,
        }
    }

    /// Numéros des morceaux, triés (vide hors `cassable`).
    pub fn morceaux(&self) -> &[u8] {
        match &self.comportement {
            Comportement::Cassable { morceaux, .. } => morceaux,
            Comportement::Fixe | Comportement::Mobile { .. } => &[],
        }
    }
}

/// Nom du nœud du morceau `n` dans le modèle (`MORCEAU_<n>`).
pub fn nom_morceau(n: u8) -> String {
    format!("{PREFIXE_MORCEAU}{n}")
}

/// Chemin de la fiche voisine d'un modèle : `<modele>.glb` → `<modele>.objet.json`.
pub fn chemin_fiche(chemin_glb: &Path) -> PathBuf {
    chemin_glb.with_extension("objet.json")
}

/// Lit la fiche voisine du modèle `chemin_glb`. `Ok(None)` : pas de fiche, l'objet est `fixe` (Q-E1) et l'appelant
/// écrit un avertissement. Une fiche présente mais fausse est une erreur : elle n'est pas remplacée par `fixe` en
/// silence.
pub fn lire_voisine(chemin_glb: &Path) -> Result<Option<Fiche>, ErreurFiche> {
    match lire_octets(&chemin_fiche(chemin_glb))? {
        Some(octets) => Fiche::lire(&octets).map(Some),
        None => Ok(None),
    }
}

/// Octets du fichier, lus au plus jusqu'au plafond + 1 : un fichier énorme n'est jamais chargé en entier.
/// `Ok(None)` : le fichier n'existe pas.
fn lire_octets(chemin: &Path) -> Result<Option<Vec<u8>>, ErreurFiche> {
    let fichier = match File::open(chemin) {
        Ok(fichier) => fichier,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ErreurFiche::Lecture(e.kind().to_string())),
    };
    let mut octets = Vec::new();
    fichier
        .take(TAILLE_MAX_OCTETS as u64 + 1)
        .read_to_end(&mut octets)
        .map_err(|e| ErreurFiche::Lecture(e.kind().to_string()))?;
    if octets.len() > TAILLE_MAX_OCTETS {
        return Err(ErreurFiche::TropGrande {
            plafond: TAILLE_MAX_OCTETS,
        });
    }
    Ok(Some(octets))
}

impl FicheBrute {
    fn valider(self) -> Result<Fiche, ErreurFiche> {
        let classe = self.classe;
        // Tout nombre présent est vérifié, même sans usage pour la classe : une valeur absurde est une fiche fausse.
        let masse_kg = borne_facultative("masse_kg", self.masse_kg, BORNES_MASSE_KG)?;
        let seuil_rupture_ns =
            borne_facultative("seuil_rupture_ns", self.seuil_rupture_ns, BORNES_SEUIL_RUPTURE_NS)?;
        let reapparition_s = borne_facultative("reapparition_s", self.reapparition_s, BORNES_REAPPARITION_S)?;
        let degats_vehicule =
            borne_facultative("degats_vehicule", self.degats_vehicule, BORNES_DEGATS_VEHICULE)?;
        let morceaux = numeros_morceaux(&self.morceaux)?;
        let lumiere = self.lumiere.map(LumiereBrute::valider).transpose()?;

        let exiger = |champ: &'static str, valeur: Option<f32>| {
            valeur.ok_or(ErreurFiche::ChampManquant { champ, classe })
        };
        let corps = || -> Result<CorpsFiche, ErreurFiche> {
            Ok(CorpsFiche {
                masse_kg: exiger("masse_kg", masse_kg)?,
                reapparition_s: exiger("reapparition_s", reapparition_s)?,
                degats_vehicule: exiger("degats_vehicule", degats_vehicule)?,
            })
        };
        // Seuil et morceaux n'ont un sens que pour `cassable` (`objets-dynamiques.md` § 2).
        let sans_rupture = || -> Result<(), ErreurFiche> {
            if seuil_rupture_ns.is_some() {
                return Err(ErreurFiche::ChampInterdit {
                    champ: "seuil_rupture_ns",
                    classe,
                });
            }
            if !morceaux.is_empty() {
                return Err(ErreurFiche::ChampInterdit {
                    champ: "morceaux",
                    classe,
                });
            }
            Ok(())
        };
        let comportement = match classe {
            Classe::Fixe => {
                sans_rupture()?;
                Comportement::Fixe
            }
            Classe::Cassable => Comportement::Cassable {
                corps: corps()?,
                seuil_rupture_ns: exiger("seuil_rupture_ns", seuil_rupture_ns)?,
                morceaux,
            },
            Classe::Mobile => {
                sans_rupture()?;
                Comportement::Mobile { corps: corps()? }
            }
        };
        Ok(Fiche {
            materiau: self.materiau,
            comportement,
            lumiere,
        })
    }
}

impl LumiereBrute {
    fn valider(self) -> Result<LumiereFiche, ErreurFiche> {
        Ok(LumiereFiche {
            lumens: borne("lumiere.lumens", self.lumens, BORNES_LUMENS)?,
            portee_m: borne("lumiere.portee_m", self.portee_m, BORNES_PORTEE_M)?,
            demi_angle_rad: borne_facultative(
                "lumiere.demi_angle_rad",
                self.demi_angle_rad,
                BORNES_DEMI_ANGLE_RAD,
            )?,
            chaude: self.chaude,
        })
    }
}

/// Vérifie qu'un nombre est fini et dans ses bornes (comprises), puis le rend en `f32`.
fn borne(champ: &'static str, valeur: f64, (min, max): (f64, f64)) -> Result<f32, ErreurFiche> {
    if valeur.is_finite() && valeur >= min && valeur <= max {
        // Bornes ≤ 200 000 : la valeur tient dans un `f32`.
        Ok(valeur as f32)
    } else {
        Err(ErreurFiche::HorsBornes {
            champ,
            valeur,
            min,
            max,
        })
    }
}

/// [`borne`] pour un champ facultatif.
fn borne_facultative(
    champ: &'static str,
    valeur: Option<f64>,
    bornes: (f64, f64),
) -> Result<Option<f32>, ErreurFiche> {
    valeur.map(|v| borne(champ, v, bornes)).transpose()
}

/// Numéros des morceaux d'une liste de noms `MORCEAU_<n>` : triés, sans double.
fn numeros_morceaux(noms: &[String]) -> Result<Vec<u8>, ErreurFiche> {
    if noms.len() > MORCEAUX_MAX {
        return Err(ErreurFiche::TropDeMorceaux { nombre: noms.len() });
    }
    let mut numeros = Vec::with_capacity(noms.len());
    for nom in noms {
        let n = numero_morceau(nom).ok_or_else(|| ErreurFiche::NomMorceau(texte_court(nom)))?;
        if numeros.contains(&n) {
            return Err(ErreurFiche::MorceauEnDouble(n));
        }
        numeros.push(n);
    }
    numeros.sort_unstable();
    Ok(numeros)
}

/// Numéro d'un nom `MORCEAU_<n>` : chiffres ASCII seulement, sans zéro devant (un numéro = un seul nom), de 1 à
/// [`MORCEAUX_MAX`].
pub(crate) fn numero_morceau(nom: &str) -> Option<u8> {
    let chiffres = nom.strip_prefix(PREFIXE_MORCEAU)?;
    if chiffres.is_empty()
        || chiffres.len() > 2
        || chiffres.starts_with('0')
        || !chiffres.bytes().all(|o| o.is_ascii_digit())
    {
        return None;
    }
    let n: u8 = chiffres.parse().ok()?;
    (usize::from(n) <= MORCEAUX_MAX).then_some(n)
}

/// Message de `serde_json`, borné : il peut reprendre un texte du fichier.
fn erreur_json(e: serde_json::Error) -> ErreurFiche {
    ErreurFiche::Json(texte_court(&e.to_string()))
}

/// Texte venu du fichier, coupé à [`TEXTE_MAX`] caractères et sans caractère de contrôle, pour un message d'erreur
/// ou un journal.
pub(crate) fn texte_court(texte: &str) -> String {
    let mut court: String = texte
        .chars()
        .take(TEXTE_MAX)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if texte.chars().nth(TEXTE_MAX).is_some() {
        court.push('…');
    }
    court
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Fiche de l'exemple de `objets-dynamiques.md` § 2 (= `lampadaire_urbain.objet.json` du jeu).
    const LAMPADAIRE: &str = r#"{
  "version": 1,
  "classe": "cassable",
  "masse_kg": 250,
  "seuil_rupture_ns": 6000,
  "materiau": "metal",
  "morceaux": ["MORCEAU_1"],
  "reapparition_s": 600,
  "degats_vehicule": 0.05
}"#;

    fn lire(texte: &str) -> Result<Fiche, ErreurFiche> {
        Fiche::lire(texte.as_bytes())
    }

    /// Fiche `cassable` valide, avec un champ remplacé ou ajouté.
    fn cassable_avec(champ: &str, valeur: &str) -> String {
        let mut champs = vec![
            ("version", "1".to_owned()),
            ("classe", "\"cassable\"".to_owned()),
            ("masse_kg", "250".to_owned()),
            ("seuil_rupture_ns", "6000".to_owned()),
            ("materiau", "\"metal\"".to_owned()),
            ("reapparition_s", "600".to_owned()),
            ("degats_vehicule", "0.05".to_owned()),
        ];
        match champs.iter_mut().find(|(nom, _)| *nom == champ) {
            Some((_, v)) => *v = valeur.to_owned(),
            None => champs.push((champ, valeur.to_owned())),
        }
        let corps: Vec<String> = champs.iter().map(|(n, v)| format!("\"{n}\": {v}")).collect();
        format!("{{{}}}", corps.join(", "))
    }

    fn hors_bornes(texte: &str, champ_attendu: &str) {
        match lire(texte) {
            Err(ErreurFiche::HorsBornes { champ, .. }) => assert_eq!(champ, champ_attendu, "{texte}"),
            autre => panic!("attendu HorsBornes({champ_attendu}) pour {texte}, lu {autre:?}"),
        }
    }

    // ---- Fiches valides ----

    #[test]
    fn lampadaire_de_la_spec() {
        let fiche = lire(LAMPADAIRE).unwrap();
        assert_eq!(fiche.classe(), Classe::Cassable);
        assert_eq!(fiche.materiau, Materiau::Metal);
        assert_eq!(fiche.seuil_rupture_ns(), Some(6000.0));
        assert_eq!(fiche.morceaux(), &[1]);
        assert_eq!(
            fiche.corps(),
            Some(&CorpsFiche {
                masse_kg: 250.0,
                reapparition_s: 600.0,
                degats_vehicule: 0.05,
            })
        );
        assert_eq!(fiche.lumiere, None);
    }

    /// Les fiches déjà écrites par le jeu (copies du 2026-12-19) restent lisibles.
    #[test]
    fn fiches_du_jeu() {
        let banc = lire(
            r#"{ "version": 1, "classe": "mobile", "masse_kg": 60, "materiau": "bois", "morceaux": [],
                 "reapparition_s": 600, "degats_vehicule": 0.01 }"#,
        )
        .unwrap();
        assert_eq!(banc.classe(), Classe::Mobile);
        assert_eq!(banc.corps().unwrap().masse_kg, 60.0);
        assert_eq!(banc.seuil_rupture_ns(), None);
        assert!(banc.morceaux().is_empty());

        let abri = lire(
            r#"{ "version": 1, "classe": "cassable", "masse_kg": 600, "seuil_rupture_ns": 12000,
                 "materiau": "metal", "morceaux": ["MORCEAU_1", "MORCEAU_2", "MORCEAU_3", "MORCEAU_4"],
                 "reapparition_s": 1200, "degats_vehicule": 0.08 }"#,
        )
        .unwrap();
        assert_eq!(abri.morceaux(), &[1, 2, 3, 4]);

        // Bâtiment : `fixe`, sans masse ni délai.
        let banque =
            lire(r#"{ "version": 1, "classe": "fixe", "materiau": "beton", "morceaux": [] }"#).unwrap();
        assert_eq!(banque.classe(), Classe::Fixe);
        assert_eq!(banque.corps(), None);

        let caisse = lire(
            r#"{ "version": 1, "classe": "mobile", "masse_kg": 14, "materiau": "plastique", "morceaux": [],
                 "reapparition_s": 1800, "degats_vehicule": 0.0 }"#,
        )
        .unwrap();
        assert_eq!(caisse.corps().unwrap().degats_vehicule, 0.0);
    }

    #[test]
    fn morceaux_absents_et_tries() {
        let sans = lire(&cassable_avec("classe", "\"cassable\"")).unwrap();
        assert!(sans.morceaux().is_empty());
        let fiche = lire(&cassable_avec(
            "morceaux",
            r#"["MORCEAU_10", "MORCEAU_2", "MORCEAU_32"]"#,
        ))
        .unwrap();
        assert_eq!(fiche.morceaux(), &[2, 10, 32]);
        assert_eq!(nom_morceau(10), "MORCEAU_10");
    }

    #[test]
    fn bornes_comprises() {
        for (champ, valeurs) in [
            ("masse_kg", ["1", "5000"]),
            ("seuil_rupture_ns", ["100", "200000"]),
            ("reapparition_s", ["30", "7200"]),
            ("degats_vehicule", ["0", "1"]),
        ] {
            for valeur in valeurs {
                assert!(lire(&cassable_avec(champ, valeur)).is_ok(), "{champ} = {valeur}");
            }
        }
    }

    #[test]
    fn tous_les_materiaux() {
        for (nom, materiau) in [
            ("metal", Materiau::Metal),
            ("bois", Materiau::Bois),
            ("plastique", Materiau::Plastique),
            ("verre", Materiau::Verre),
            ("beton", Materiau::Beton),
            ("vegetal", Materiau::Vegetal),
        ] {
            let fiche = lire(&cassable_avec("materiau", &format!("\"{nom}\""))).unwrap();
            assert_eq!(fiche.materiau, materiau);
        }
    }

    #[test]
    fn lumiere_spot_et_globe() {
        let spot = lire(&cassable_avec(
            "lumiere",
            r#"{ "lumens": 9000, "portee_m": 30, "demi_angle_rad": 1.0 }"#,
        ))
        .unwrap();
        assert_eq!(
            spot.lumiere,
            Some(LumiereFiche {
                lumens: 9000.0,
                portee_m: 30.0,
                demi_angle_rad: Some(1.0),
                chaude: false,
            })
        );
        // Un objet `fixe` peut porter une lampe (applique murale).
        let globe = lire(
            r#"{ "version": 1, "classe": "fixe", "materiau": "metal",
                 "lumiere": { "lumens": 3500, "portee_m": 20, "chaude": true } }"#,
        )
        .unwrap();
        let lumiere = globe.lumiere.unwrap();
        assert_eq!(lumiere.demi_angle_rad, None);
        assert!(lumiere.chaude);
    }

    #[test]
    fn marque_utf8_acceptee() {
        let mut octets = b"\xEF\xBB\xBF".to_vec();
        octets.extend_from_slice(LAMPADAIRE.as_bytes());
        assert!(Fiche::lire(&octets).is_ok());
    }

    // ---- Fiches refusées ----

    #[test]
    fn trop_grande() {
        // Fiche valide suivie d'espaces : seule la taille la fait refuser, avant toute analyse.
        let mut texte = LAMPADAIRE.to_owned();
        texte.push_str(&" ".repeat(TAILLE_MAX_OCTETS));
        assert_eq!(
            lire(&texte),
            Err(ErreurFiche::TropGrande {
                plafond: TAILLE_MAX_OCTETS
            })
        );
        // À la taille exacte du plafond : acceptée.
        let mut juste = LAMPADAIRE.to_owned();
        juste.push_str(&" ".repeat(TAILLE_MAX_OCTETS - LAMPADAIRE.len()));
        assert!(lire(&juste).is_ok());
    }

    #[test]
    fn pas_du_json() {
        for texte in [
            "",
            "   ",
            "{",
            "[]",
            "null",
            "42",
            "\"cassable\"",
            "{\"version\": 1,}",
            "\u{0}",
        ] {
            assert!(matches!(lire(texte), Err(ErreurFiche::Json(_))), "{texte:?}");
        }
        assert!(matches!(
            Fiche::lire(&[0xFF, 0xFE, 0x00]),
            Err(ErreurFiche::Json(_))
        ));
    }

    /// `serde` lit aussi une structure depuis un tableau de valeurs dans l'ordre des champs. La spec ne décrit que
    /// l'objet : le tableau est refusé, à la racine comme pour `lumiere`.
    #[test]
    fn ecriture_en_tableau_refusee() {
        let racine = r#"[1, "fixe", "beton", null, null, [], null, null, null]"#;
        assert!(matches!(lire(racine), Err(ErreurFiche::Json(_))));
        let lumiere = cassable_avec("lumiere", "[9000, 30, null, false]");
        assert_eq!(
            lire(&lumiere),
            Err(ErreurFiche::Json("champ « lumiere » : objet attendu".to_owned()))
        );
        // `null` = champ absent.
        assert_eq!(lire(&cassable_avec("lumiere", "null")).unwrap().lumiere, None);
    }

    /// Imbrication profonde : `serde_json` s'arrête à sa limite de récursion, sans débordement de pile.
    #[test]
    fn imbrication_profonde() {
        let texte = format!(
            "{{\"version\": 1, \"lumiere\": {}{}}}",
            "[".repeat(5000),
            "]".repeat(5000)
        );
        assert!(matches!(lire(&texte), Err(ErreurFiche::Json(_))));
    }

    #[test]
    fn version() {
        assert_eq!(
            lire(r#"{ "classe": "fixe", "materiau": "beton" }"#),
            Err(ErreurFiche::VersionAbsente)
        );
        assert_eq!(
            lire(r#"{ "version": null, "classe": "fixe" }"#),
            Err(ErreurFiche::VersionAbsente)
        );
        // Une version future est refusée pour sa version, même avec des champs que ce moteur ne connaît pas.
        assert_eq!(
            lire(r#"{ "version": 2, "classe": "cassable", "graphe": { "appuis": [] } }"#),
            Err(ErreurFiche::Version(2))
        );
        assert_eq!(lire(&cassable_avec("version", "0")), Err(ErreurFiche::Version(0)));
        for faux in ["\"1\"", "1.0", "-1", "1e0", "18446744073709551616", "[1]", "true"] {
            assert!(
                matches!(lire(&cassable_avec("version", faux)), Err(ErreurFiche::Json(_))),
                "version = {faux}"
            );
        }
    }

    #[test]
    fn champ_inconnu_ou_en_double() {
        let inconnu = lire(&cassable_avec("script", "\"rm -rf\"")).unwrap_err();
        assert!(
            matches!(&inconnu, ErreurFiche::Json(m) if m.contains("script")),
            "{inconnu}"
        );
        // Champ en double : la seconde valeur ne remplace pas la première en silence.
        let double = r#"{ "version": 1, "classe": "fixe", "materiau": "beton", "classe": "mobile" }"#;
        assert!(matches!(lire(double), Err(ErreurFiche::Json(_))));
        let version_double = r#"{ "version": 1, "version": 1, "classe": "fixe", "materiau": "beton" }"#;
        assert!(matches!(lire(version_double), Err(ErreurFiche::Json(_))));
        let dans_lumiere = cassable_avec("lumiere", r#"{ "lumens": 9000, "portee_m": 30, "ombre": true }"#);
        assert!(matches!(lire(&dans_lumiere), Err(ErreurFiche::Json(_))));
    }

    #[test]
    fn classe_ou_materiau_faux() {
        for (champ, valeur) in [
            ("classe", "\"indestructible\""),
            ("classe", "\"Cassable\""),
            ("classe", "1"),
            ("classe", "null"),
            ("materiau", "\"or\""),
            ("materiau", "\"METAL\""),
            ("materiau", "[]"),
        ] {
            assert!(
                matches!(lire(&cassable_avec(champ, valeur)), Err(ErreurFiche::Json(_))),
                "{champ} = {valeur}"
            );
        }
        // `classe` et `materiau` sont obligatoires pour toutes les classes.
        assert!(matches!(
            lire(r#"{ "version": 1, "materiau": "beton" }"#),
            Err(ErreurFiche::Json(_))
        ));
        assert!(matches!(
            lire(r#"{ "version": 1, "classe": "fixe" }"#),
            Err(ErreurFiche::Json(_))
        ));
    }

    #[test]
    fn nombres_hors_bornes() {
        for (champ, valeurs) in [
            ("masse_kg", ["0.999", "5000.01", "-250", "0"]),
            ("seuil_rupture_ns", ["99.9", "200001", "-1", "1e30"]),
            ("reapparition_s", ["29", "7201", "0", "-600"]),
            ("degats_vehicule", ["-0.01", "1.01", "100", "-1e-9"]),
        ] {
            for valeur in valeurs {
                hors_bornes(&cassable_avec(champ, valeur), champ);
            }
        }
        // Valeur lue reprise dans le message, avec les bornes.
        let message = lire(&cassable_avec("masse_kg", "9000")).unwrap_err().to_string();
        assert_eq!(
            message,
            "champ « masse_kg » hors bornes : 9000 (attendu : de 1 à 5000)"
        );
    }

    /// NaN et l'infini ne sont pas du JSON ; un nombre trop grand pour un `f64` non plus pour `serde_json`.
    #[test]
    fn nombres_non_finis() {
        for valeur in [
            "NaN",
            "nan",
            "Infinity",
            "-Infinity",
            "1e999",
            "-1e999",
            "0x10",
            "\"250\"",
            "true",
        ] {
            assert!(
                matches!(
                    lire(&cassable_avec("masse_kg", valeur)),
                    Err(ErreurFiche::Json(_))
                ),
                "masse_kg = {valeur}"
            );
        }
        // Garde directe de `borne` : une valeur non finie ne passe pas, quel que soit le lecteur.
        for valeur in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(borne("masse_kg", valeur, BORNES_MASSE_KG).is_err());
        }
    }

    #[test]
    fn nombre_hors_bornes_meme_sans_usage() {
        // Une fiche `fixe` n'utilise pas la masse, mais une masse absurde reste une fiche fausse.
        hors_bornes(
            r#"{ "version": 1, "classe": "fixe", "materiau": "beton", "masse_kg": 1e9 }"#,
            "masse_kg",
        );
        // Une masse correcte sur une fiche `fixe` est acceptée et ignorée.
        let fiche =
            lire(r#"{ "version": 1, "classe": "fixe", "materiau": "beton", "masse_kg": 800 }"#).unwrap();
        assert_eq!(fiche.corps(), None);
    }

    #[test]
    fn champs_obligatoires_selon_la_classe() {
        for champ in [
            "masse_kg",
            "seuil_rupture_ns",
            "reapparition_s",
            "degats_vehicule",
        ] {
            assert_eq!(
                lire(&cassable_avec(champ, "null")),
                Err(ErreurFiche::ChampManquant {
                    champ,
                    classe: Classe::Cassable
                })
            );
        }
        let mobile_sans_masse = r#"{ "version": 1, "classe": "mobile", "materiau": "bois",
                                     "reapparition_s": 600, "degats_vehicule": 0.01 }"#;
        assert_eq!(
            lire(mobile_sans_masse),
            Err(ErreurFiche::ChampManquant {
                champ: "masse_kg",
                classe: Classe::Mobile
            })
        );
    }

    #[test]
    fn seuil_et_morceaux_seulement_pour_cassable() {
        for classe in [Classe::Fixe, Classe::Mobile] {
            let base = format!(
                r#""version": 1, "classe": "{classe}", "materiau": "bois", "masse_kg": 60,
                   "reapparition_s": 600, "degats_vehicule": 0.01"#
            );
            assert_eq!(
                lire(&format!("{{ {base}, \"seuil_rupture_ns\": 6000 }}")),
                Err(ErreurFiche::ChampInterdit {
                    champ: "seuil_rupture_ns",
                    classe
                })
            );
            assert_eq!(
                lire(&format!("{{ {base}, \"morceaux\": [\"MORCEAU_1\"] }}")),
                Err(ErreurFiche::ChampInterdit {
                    champ: "morceaux",
                    classe
                })
            );
        }
    }

    #[test]
    fn noms_de_morceaux_refuses() {
        for nom in [
            "MORCEAU_0",
            "MORCEAU_01",
            "MORCEAU_33",
            "MORCEAU_100",
            "MORCEAU_",
            "MORCEAU_+1",
            "MORCEAU_-1",
            "MORCEAU_1 ",
            " MORCEAU_1",
            "MORCEAU_1-col",
            "MORCEAU_١",
            "morceau_1",
            "SOCLE",
            "",
        ] {
            let texte = cassable_avec("morceaux", &format!("[\"{nom}\"]"));
            assert_eq!(
                lire(&texte),
                Err(ErreurFiche::NomMorceau(nom.to_owned())),
                "{nom:?}"
            );
        }
        for faux in ["[1]", "\"MORCEAU_1\"", "[[\"MORCEAU_1\"]]", "[null]", "{}"] {
            assert!(
                matches!(lire(&cassable_avec("morceaux", faux)), Err(ErreurFiche::Json(_))),
                "morceaux = {faux}"
            );
        }
    }

    #[test]
    fn morceau_en_double() {
        let texte = cassable_avec("morceaux", r#"["MORCEAU_2", "MORCEAU_1", "MORCEAU_2"]"#);
        assert_eq!(lire(&texte), Err(ErreurFiche::MorceauEnDouble(2)));
    }

    #[test]
    fn trop_de_morceaux() {
        let noms = |n: usize| -> String {
            let liste: Vec<String> = (1..=n).map(|i| format!("\"MORCEAU_{i}\"")).collect();
            format!("[{}]", liste.join(", "))
        };
        assert_eq!(
            lire(&cassable_avec("morceaux", &noms(32)))
                .unwrap()
                .morceaux()
                .len(),
            32
        );
        assert_eq!(
            lire(&cassable_avec("morceaux", &noms(33))),
            Err(ErreurFiche::TropDeMorceaux { nombre: 33 })
        );
        // Liste énorme de noms faux : refusée pour son nombre, sans lire les noms.
        let enorme = format!("[{}]", vec!["\"x\""; 3000].join(","));
        assert_eq!(
            lire(&cassable_avec("morceaux", &enorme)),
            Err(ErreurFiche::TropDeMorceaux { nombre: 3000 })
        );
    }

    /// Un nom très long ou avec des caractères de contrôle ne passe pas tel quel dans le message.
    #[test]
    fn message_borne() {
        let long = "A".repeat(4000);
        let erreur = lire(&cassable_avec("morceaux", &format!("[\"{long}\"]"))).unwrap_err();
        let ErreurFiche::NomMorceau(nom) = &erreur else {
            panic!("attendu NomMorceau, lu {erreur:?}");
        };
        assert_eq!(nom.chars().count(), TEXTE_MAX + 1);
        assert!(nom.ends_with('…'));

        let erreur = lire(&cassable_avec(
            "morceaux",
            r#"["MORCEAU_1\n[ERREUR] faux journal"]"#,
        ))
        .unwrap_err();
        assert!(!erreur.to_string().contains('\n'), "{erreur}");

        let champ_long = cassable_avec(&"b".repeat(4000), "1");
        let ErreurFiche::Json(message) = lire(&champ_long).unwrap_err() else {
            panic!("attendu Json");
        };
        assert!(message.chars().count() <= TEXTE_MAX + 1);
    }

    #[test]
    fn lumiere_refusee() {
        let avec = |lumiere: &str| lire(&cassable_avec("lumiere", lumiere));
        for (lumiere, champ) in [
            (r#"{ "lumens": 99, "portee_m": 30 }"#, "lumiere.lumens"),
            (r#"{ "lumens": 1e7, "portee_m": 30 }"#, "lumiere.lumens"),
            (r#"{ "lumens": 9000, "portee_m": 0.5 }"#, "lumiere.portee_m"),
            (r#"{ "lumens": 9000, "portee_m": 151 }"#, "lumiere.portee_m"),
            (
                r#"{ "lumens": 9000, "portee_m": 30, "demi_angle_rad": 0 }"#,
                "lumiere.demi_angle_rad",
            ),
            (
                r#"{ "lumens": 9000, "portee_m": 30, "demi_angle_rad": 1.6 }"#,
                "lumiere.demi_angle_rad",
            ),
        ] {
            match avec(lumiere) {
                Err(ErreurFiche::HorsBornes { champ: lu, .. }) => assert_eq!(lu, champ),
                autre => panic!("attendu HorsBornes({champ}), lu {autre:?}"),
            }
        }
        for faux in [
            r#"{ "portee_m": 30 }"#,
            r#"{ "lumens": 9000 }"#,
            "true",
            "[]",
            r#"{ "lumens": 9000, "portee_m": 30, "chaude": 1 }"#,
        ] {
            assert!(
                matches!(avec(faux), Err(ErreurFiche::Json(_))),
                "lumiere = {faux}"
            );
        }
    }

    // ---- Fichiers ----

    /// Dossier temporaire propre à un test, supprimé à la fin.
    struct Dossier(PathBuf);

    impl Dossier {
        fn nouveau(nom: &str) -> Self {
            let chemin = std::env::temp_dir().join(format!("mcf_destruction_{}_{nom}", std::process::id()));
            let _ = std::fs::remove_dir_all(&chemin);
            std::fs::create_dir_all(&chemin).unwrap();
            Self(chemin)
        }
    }

    impl Drop for Dossier {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn chemin_de_la_fiche_voisine() {
        assert_eq!(
            chemin_fiche(Path::new("decor/lampadaire_urbain.glb")),
            Path::new("decor/lampadaire_urbain.objet.json")
        );
        assert_eq!(
            chemin_fiche(Path::new("abri.v2.glb")),
            Path::new("abri.v2.objet.json")
        );
    }

    #[test]
    fn fiche_voisine_absente_presente_fausse() {
        let dossier = Dossier::nouveau("voisine");
        let glb = dossier.0.join("lampadaire.glb");
        // Pas de fiche : `None` (l'objet est `fixe`), pas une erreur.
        assert_eq!(lire_voisine(&glb), Ok(None));
        assert!(matches!(
            Fiche::lire_fichier(&chemin_fiche(&glb)),
            Err(ErreurFiche::Lecture(_))
        ));

        std::fs::write(chemin_fiche(&glb), LAMPADAIRE).unwrap();
        let fiche = lire_voisine(&glb).unwrap().unwrap();
        assert_eq!(fiche.classe(), Classe::Cassable);
        assert_eq!(Fiche::lire_fichier(&chemin_fiche(&glb)), Ok(fiche));

        // Fiche présente mais fausse : erreur, jamais `fixe` en silence.
        std::fs::write(chemin_fiche(&glb), cassable_avec("masse_kg", "1e9")).unwrap();
        assert!(matches!(lire_voisine(&glb), Err(ErreurFiche::HorsBornes { .. })));
    }

    #[test]
    fn fichier_enorme_refuse_sans_etre_charge() {
        let dossier = Dossier::nouveau("enorme");
        let glb = dossier.0.join("piege.glb");
        // 4 Mo : la lecture s'arrête au plafond + 1 octet.
        std::fs::write(chemin_fiche(&glb), vec![b' '; 4 * 1024 * 1024]).unwrap();
        assert_eq!(
            lire_voisine(&glb),
            Err(ErreurFiche::TropGrande {
                plafond: TAILLE_MAX_OCTETS
            })
        );
    }
}
