//! Zones de lumière d'un modèle de bâtiment (`<modele>.zones.json`, C-2026-12-19-E5, f) : lecture, **validation
//! stricte** et pose sous une instance.
//!
//! Le fichier est calculé hors ligne, à la validation de l'asset (outil de Game) : une zone par niveau (jetons
//! `L00`, `B01`… des noms de maillages), les escaliers en petites zones voisines des deux niveaux. Spécification :
//! `mcf/docs/ambiance.md`, § E5 (f). Il est à part de la fiche `<modele>.objet.json` (lecteur de `mcf_destruction`) :
//! un format = un seul propriétaire.
//!
//! Le fichier est une donnée de contenu, donc non fiable : taille bornée, champs inconnus refusés, nombres finis et
//! bornés, boîtes non vides, voisines = indices existants. Un fichier refusé l'est avec le champ et la raison. Sans
//! fichier : aucune zone, rien ne change.

use std::io::Read;
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::lumieres::ZoneLumieres;

/// Taille maximale d'un fichier de zones (octets).
pub const TAILLE_MAX: usize = 64 * 1024;
/// Version du format lue par ce code.
pub const VERSION: u32 = 1;
/// Zones par modèle, au plus.
pub const ZONES_MAX: usize = 64;
/// Voisines par zone, au plus.
pub const VOISINES_MAX: usize = 16;
/// Coordonnée la plus loin de l'origine du modèle (m).
pub const COORD_MAX_M: f32 = 1_000.0;
/// Côté le plus petit d'une boîte (m).
pub const COTE_MIN_M: f32 = 0.1;
/// Longueur maximale d'un nom de zone (caractères).
pub const NOM_MAX: usize = 64;

/// Fichier de zones refusé.
#[derive(Debug, Error, PartialEq)]
pub enum ErreurZones {
    /// Fichier absent ou illisible sur le disque.
    #[error("fichier de zones inaccessible : {0}")]
    Disque(String),
    /// Fichier trop gros.
    #[error("fichier de zones trop gros : plus de {TAILLE_MAX} octets")]
    TropGros,
    /// JSON invalide, champ manquant ou champ inconnu.
    #[error("fichier de zones illisible : {0}")]
    Illisible(String),
    /// Valeur hors bornes ou incohérente.
    #[error("fichier de zones invalide, {champ} : {raison}")]
    Invalide {
        /// Chemin du champ (ex. `zones[2].min`).
        champ: String,
        /// Ce qui ne va pas.
        raison: String,
    },
}

/// Contenu d'un fichier de zones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FichierZones {
    /// Version du format ([`VERSION`]).
    pub version: u32,
    /// Zones, dans le repère du modèle (Y en haut, mètres).
    pub zones: Vec<ZoneFichier>,
}

/// Une zone du fichier : boîte alignée sur les axes du modèle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneFichier {
    /// Nom lisible (niveau ou escalier), pour le diagnostic.
    pub nom: String,
    /// Coin bas (m, repère du modèle).
    pub min: [f32; 3],
    /// Coin haut (m, repère du modèle).
    pub max: [f32; 3],
    /// Ses lampes éclairent quand la caméra est dehors ([`ZoneLumieres::visible_dehors`]).
    pub dehors: bool,
    /// Facteur de l'ambiante dans la zone, 0 à 1 ([`ZoneLumieres::ambiante`]).
    pub ambiante: f32,
    /// Indices des zones voisines (escalier, porte, trémie). Absent = aucune.
    #[serde(default)]
    pub voisines: Vec<u32>,
}

impl FichierZones {
    /// Lit et valide un fichier en mémoire.
    pub fn lire(octets: &[u8]) -> Result<Self, ErreurZones> {
        if octets.len() > TAILLE_MAX {
            return Err(ErreurZones::TropGros);
        }
        let f: Self = serde_json::from_slice(octets).map_err(|e| ErreurZones::Illisible(e.to_string()))?;
        f.valider()?;
        Ok(f)
    }

    /// Lit et valide le fichier `chemin`. Lit au plus [`TAILLE_MAX`] + 1 octets : un fichier énorme est refusé
    /// sans être chargé.
    pub fn lire_chemin(chemin: &Path) -> Result<Self, ErreurZones> {
        let disque = |e: std::io::Error| ErreurZones::Disque(format!("{} : {e}", chemin.display()));
        let mut octets = Vec::new();
        std::fs::File::open(chemin)
            .map_err(disque)?
            .take(TAILLE_MAX as u64 + 1)
            .read_to_end(&mut octets)
            .map_err(disque)?;
        Self::lire(&octets)
    }

    /// Vérifie chaque valeur. Appelée par [`FichierZones::lire`].
    pub fn valider(&self) -> Result<(), ErreurZones> {
        if self.version != VERSION {
            return Err(invalide(
                "version",
                format!("{} lue, {VERSION} attendue", self.version),
            ));
        }
        if self.zones.len() > ZONES_MAX {
            return Err(invalide(
                "zones",
                format!("{} zones, {ZONES_MAX} au plus", self.zones.len()),
            ));
        }
        for (i, z) in self.zones.iter().enumerate() {
            let champ = |c: &str| format!("zones[{i}].{c}");
            let n = z.nom.chars().count();
            if n == 0 || n > NOM_MAX || z.nom.chars().any(char::is_control) {
                return Err(invalide(
                    &champ("nom"),
                    format!("1 à {NOM_MAX} caractères, sans caractère de contrôle"),
                ));
            }
            for (nom, p) in [("min", z.min), ("max", z.max)] {
                if p.iter().any(|v| !v.is_finite() || v.abs() > COORD_MAX_M) {
                    return Err(invalide(
                        &champ(nom),
                        format!("nombres finis, à {COORD_MAX_M} m au plus"),
                    ));
                }
            }
            if (0..3).any(|k| z.max[k] - z.min[k] < COTE_MIN_M) {
                return Err(invalide(
                    &champ("max"),
                    format!("max − min d'au moins {COTE_MIN_M} m sur chaque axe"),
                ));
            }
            if !(z.ambiante.is_finite() && (0.0..=1.0).contains(&z.ambiante)) {
                return Err(invalide(&champ("ambiante"), "entre 0 et 1".to_owned()));
            }
            if z.voisines.len() > VOISINES_MAX {
                return Err(invalide(&champ("voisines"), format!("{VOISINES_MAX} au plus")));
            }
            for (k, v) in z.voisines.iter().enumerate() {
                let v = *v as usize;
                if v >= self.zones.len() || v == i || z.voisines[..k].contains(&(v as u32)) {
                    return Err(invalide(
                        &format!("zones[{i}].voisines[{k}]"),
                        "indice d'une autre zone du fichier, sans doublon".to_owned(),
                    ));
                }
            }
        }
        Ok(())
    }
}

fn invalide(champ: &str, raison: String) -> ErreurZones {
    ErreurZones::Invalide {
        champ: champ.to_owned(),
        raison,
    }
}

/// Pose les zones d'un fichier validé sous l'entité `parent` (racine d'une instance du modèle) : elles suivent sa
/// position, sa rotation et son échelle. Renvoie les entités créées, dans l'ordre du fichier.
pub fn poser_zones(commandes: &mut Commands, parent: Entity, fichier: &FichierZones) -> Vec<Entity> {
    let entites: Vec<Entity> = fichier
        .zones
        .iter()
        .map(|_| commandes.spawn_empty().id())
        .collect();
    for (z, entite) in fichier.zones.iter().zip(&entites) {
        let min = Vec3::from_array(z.min);
        let max = Vec3::from_array(z.max);
        let zone = ZoneLumieres {
            visible_dehors: z.dehors,
            ambiante: z.ambiante,
            ..ZoneLumieres::new((max - min) * 0.5)
        }
        .voisines(
            z.voisines
                .iter()
                .filter_map(|v| entites.get(*v as usize).copied()),
        );
        commandes.entity(*entite).insert((
            Name::new(format!("zone de lumière {}", z.nom)),
            zone,
            Transform::from_translation((min + max) * 0.5),
            ChildOf(parent),
        ));
    }
    entites
}

#[cfg(test)]
mod tests {
    use super::*;

    const BANQUE: &str = r#"{
        "version": 1,
        "zones": [
            { "nom": "B02", "min": [-32.4, -12.4, -22.4], "max": [32.4, -6.3, 25.6], "dehors": false, "ambiante": 0.2 },
            { "nom": "B01", "min": [-32.4, -6.3, -22.4], "max": [32.4, -0.3, 25.6], "dehors": false, "ambiante": 0.2 },
            { "nom": "B02-B01 escalier", "min": [10, -12, 0], "max": [14, -0.5, 4], "dehors": false,
              "ambiante": 0.2, "voisines": [0, 1] }
        ]
    }"#;

    fn avec(remplacer: &str, par: &str) -> Result<FichierZones, ErreurZones> {
        assert!(BANQUE.contains(remplacer), "{remplacer}");
        FichierZones::lire(BANQUE.replacen(remplacer, par, 1).as_bytes())
    }

    fn champ(r: Result<FichierZones, ErreurZones>) -> String {
        match r {
            Err(ErreurZones::Invalide { champ, .. }) => champ,
            autre => panic!("refus attendu : {autre:?}"),
        }
    }

    #[test]
    fn un_fichier_correct_est_lu() {
        let f = FichierZones::lire(BANQUE.as_bytes()).expect("lu");
        assert_eq!(f.zones.len(), 3);
        assert!(f.zones[0].voisines.is_empty());
        assert_eq!(f.zones[2].voisines, [0, 1]);
    }

    #[test]
    fn un_fichier_faux_est_refuse_avec_le_champ() {
        assert!(matches!(
            avec(
                r#""dehors": false, "ambiante": 0.2 },"#,
                r#""dehors": false, "ambiante": 0.2, "x": 1 },"#
            ),
            Err(ErreurZones::Illisible(_))
        ));
        assert!(matches!(
            avec(r#""version": 1"#, r#""version": 1, "inconnu": 0"#),
            Err(ErreurZones::Illisible(_))
        ));
        assert!(matches!(
            avec(r#""ambiante": 0.2 },"#, "},"),
            Err(ErreurZones::Illisible(_))
        ));
        assert_eq!(champ(avec(r#""version": 1"#, r#""version": 2"#)), "version");
        assert_eq!(champ(avec(r#""nom": "B02""#, r#""nom": """#)), "zones[0].nom");
        assert_eq!(
            champ(avec("[-32.4, -12.4, -22.4]", "[-32.4, -12.4, 1e30]")),
            "zones[0].min"
        );
        // 1e39 dépasse f32 : infini, ou refusé dès la lecture. Jamais accepté.
        assert!(matches!(
            avec("[-32.4, -12.4, -22.4]", "[-32.4, -12.4, 1e39]"),
            Err(ErreurZones::Illisible(_)) | Err(ErreurZones::Invalide { .. })
        ));
        assert_eq!(
            champ(avec("[32.4, -6.3, 25.6]", "[32.4, -12.4, 25.6]")),
            "zones[0].max"
        );
        assert_eq!(
            champ(avec(r#""ambiante": 0.2 },"#, r#""ambiante": 1.5 },"#)),
            "zones[0].ambiante"
        );
        assert_eq!(champ(avec("[0, 1]", "[0, 3]")), "zones[2].voisines[1]");
        assert_eq!(champ(avec("[0, 1]", "[0, 2]")), "zones[2].voisines[1]");
        assert_eq!(champ(avec("[0, 1]", "[0, 0]")), "zones[2].voisines[1]");
        let trop: Vec<String> = (0..=ZONES_MAX)
            .map(|i| {
                format!(
                    r#"{{ "nom": "z{i}", "min": [0,0,0], "max": [1,1,1], "dehors": true, "ambiante": 1 }}"#
                )
            })
            .collect();
        let gros = format!(r#"{{ "version": 1, "zones": [{}] }}"#, trop.join(","));
        assert_eq!(champ(FichierZones::lire(gros.as_bytes())), "zones");
        assert_eq!(
            FichierZones::lire(&vec![b' '; TAILLE_MAX + 1]),
            Err(ErreurZones::TropGros)
        );
    }

    #[test]
    fn les_zones_sont_posees_sous_l_instance() {
        let f = FichierZones::lire(BANQUE.as_bytes()).expect("lu");
        let mut monde = World::new();
        let instance = monde.spawn(Transform::from_xyz(100.0, 0.0, 0.0)).id();
        let entites = poser_zones(&mut monde.commands(), instance, &f);
        monde.flush();
        assert_eq!(entites.len(), 3);
        let escalier = monde.get::<ZoneLumieres>(entites[2]).expect("zone");
        assert_eq!(escalier.voisines, [entites[0], entites[1]]);
        assert!(!escalier.visible_dehors && escalier.ambiante == 0.2);
        assert_eq!(
            monde.get::<ChildOf>(entites[0]).map(ChildOf::parent),
            Some(instance)
        );
        let t = monde.get::<Transform>(entites[0]).expect("Transform");
        assert!(
            (t.translation - Vec3::new(0.0, -9.35, 1.6)).length() < 1e-4,
            "{:?}",
            t.translation
        );
        let b02 = monde.get::<ZoneLumieres>(entites[0]).expect("zone");
        assert!((b02.demi_taille - Vec3::new(32.4, 3.05, 24.0)).length() < 1e-4);
    }
}
