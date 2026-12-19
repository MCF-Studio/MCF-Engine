//! Retouches à la main des plantes d'une carte (consigne E6, point 3) : une plante tirée par un biome peut être
//! sélectionnée et déplacée au gizmo de l'éditeur.
//!
//! Décision (Engine, 2026-12-19) : les plantes restent dans le format de la nature, jamais en objets de décor. Une
//! plante déplacée devient deux données :
//! - une **plante retirée** : la clé stable du tirage (biome, strate, cellule, rang), que le générateur saute ;
//! - une **plante posée** : modèle, couche, position au centimètre, rotation, échelle et inclinaison, rendue par le
//!   chunk qui contient sa position, au sol du relief.
//!
//! La clé désigne le biome par son nom, pas par son rang : poser un autre biome ne change pas les plantes retirées.
//! Un tirage retiré qui n'existe plus (densité gommée, biome supprimé) ne fait rien. Une plante posée garde toutes ses
//! données : elle reste même si son biome change ou disparaît.
//!
//! Donnée **non fiable** : champs connus seulement, nombres bornés, identifiants validés par [`Retouches::valider`].

use std::collections::{BTreeSet, HashSet};

use serde::{Deserialize, Serialize};

use crate::biome::DISTANCE_MAX_M;
use crate::fichier::id_prereglage_valide;
use crate::generation::{IdInstance, Instance};
use crate::geometrie::verifier_point;
use crate::prereglage::Couche;
use crate::zone::Cellule;
use crate::{BORNE_COORDONNEE_M, ErreurVegetation};

/// Nombre maximal de plantes retirées dans une carte.
pub const MAX_RETIREES: usize = 65_536;
/// Nombre maximal de plantes posées à la main dans une carte.
pub const MAX_POSEES: usize = 16_384;
/// Échelle minimale d'une plante posée, en millièmes.
pub const ECHELLE_MIN_MILLIEMES: u32 = 10;
/// Échelle maximale d'une plante posée, en millièmes.
pub const ECHELLE_MAX_MILLIEMES: u32 = 20_000;
/// Inclinaison maximale d'une plante posée, en milliradians (un quart de tour).
pub const INCLINAISON_MAX_MRAD: u16 = 1_571;

/// Clé stable d'une plante tirée par une strate de biome.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CleTiree {
    /// Identifiant du biome (clé de [`crate::VegetationCarte::biomes`]).
    pub biome: String,
    /// Rang de la strate dans le biome.
    pub strate: u8,
    /// Cellule du tirage (X, Z).
    pub cellule: [i32; 2],
    /// Rang du tirage dans la cellule.
    pub rang: u16,
}

impl CleTiree {
    /// Clé d'une instance tirée par la strate `strate` du biome `biome`.
    pub fn de(biome: &str, strate: usize, id: &IdInstance) -> Option<Self> {
        Some(Self {
            biome: biome.to_owned(),
            strate: u8::try_from(strate).ok()?,
            cellule: [id.cellule.x, id.cellule.z],
            rang: id.rang,
        })
    }
}

/// Plante désignée dans l'éditeur : tirée par un biome, ou posée à la main.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CiblePlante {
    /// Plante tirée par une strate de biome.
    Tiree(CleTiree),
    /// Plante posée à la main (identifiant de [`PlantePosee`]).
    Posee(u32),
}

/// Une plante posée à la main (ou déplacée) : toutes ses données, sans lien avec un biome.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlantePosee {
    /// Identifiant, unique dans la carte.
    pub id: u32,
    /// Identifiant du modèle (bibliothèque).
    pub modele: String,
    /// Couche (portée d'affichage et flux des chunks).
    pub couche: Couche,
    /// Position X, en centimètres.
    pub x_cm: i32,
    /// Position Z, en centimètres.
    pub z_cm: i32,
    /// Rotation autour de Y (65 536 = un tour).
    pub rotation: u16,
    /// Échelle finale du modèle, en millièmes.
    pub echelle_milliemes: u32,
    /// Inclinaison, en milliradians.
    pub inclinaison_mrad: u16,
    /// Direction de l'inclinaison autour de Y (65 536 = un tour).
    pub inclinaison_direction: u16,
    /// Distance de vue, en mètres.
    pub distance_m: u32,
}

impl PlantePosee {
    /// Plante posée à la place d'une instance tirée : même pose, même modèle. `echelle_base` et `distance_m` viennent
    /// de la plante de la palette.
    pub fn depuis_instance(
        id: u32,
        i: &Instance,
        modele: &str,
        couche: Couche,
        echelle_base: f32,
        distance_m: f32,
    ) -> Self {
        let echelle = (echelle_base * i.echelle() * 1000.0).round();
        Self {
            id,
            modele: modele.to_owned(),
            couche,
            x_cm: i.x_cm,
            z_cm: i.z_cm,
            rotation: i.rotation,
            echelle_milliemes: (echelle as u32).clamp(ECHELLE_MIN_MILLIEMES, ECHELLE_MAX_MILLIEMES),
            inclinaison_mrad: i.inclinaison_mrad.min(INCLINAISON_MAX_MRAD),
            inclinaison_direction: i.inclinaison_direction,
            distance_m: distance_m.round().clamp(10.0, DISTANCE_MAX_M) as u32,
        }
    }

    /// Position au sol (X, Z), en mètres.
    pub fn position_m(&self) -> [f32; 2] {
        [self.x_cm as f32 / 100.0, self.z_cm as f32 / 100.0]
    }

    /// Échelle finale (1,0 = taille du modèle).
    pub fn echelle(&self) -> f32 {
        self.echelle_milliemes as f32 / 1000.0
    }

    /// Rotation autour de Y, en radians.
    pub fn rotation_rad(&self) -> f32 {
        f32::from(self.rotation) * (std::f32::consts::TAU / 65_536.0)
    }

    /// Cellule qui contient la plante.
    pub fn cellule(&self) -> Cellule {
        Cellule {
            x: self.x_cm.div_euclid(crate::CM_PAR_CELLULE),
            z: self.z_cm.div_euclid(crate::CM_PAR_CELLULE),
        }
    }

    /// Place la plante en `p` (X, Z, en mètres) avec la rotation `rotation_rad`. Refuse un point hors des bornes.
    pub fn placer(&mut self, p: [f32; 2], rotation_rad: f32) -> Result<(), ErreurVegetation> {
        verifier_point(p)?;
        if !rotation_rad.is_finite() {
            return Err(ErreurVegetation::Parametre {
                champ: "rotation",
                valeur: rotation_rad,
            });
        }
        self.x_cm = (p[0] * 100.0).round() as i32;
        self.z_cm = (p[1] * 100.0).round() as i32;
        let tour = rotation_rad.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
        self.rotation = ((tour * 65_536.0).round() as u32 % 65_536) as u16;
        Ok(())
    }

    fn valider(&self) -> Result<(), ErreurVegetation> {
        if !id_prereglage_valide(&self.modele) {
            return Err(ErreurVegetation::IdentifiantInvalide);
        }
        let borne_cm = (BORNE_COORDONNEE_M * 100.0) as i32;
        if self.x_cm.abs() > borne_cm || self.z_cm.abs() > borne_cm {
            return Err(ErreurVegetation::CoordonneeInvalide);
        }
        let hors = |champ: &'static str, v: u32| ErreurVegetation::Parametre {
            champ,
            valeur: v as f32,
        };
        if !(ECHELLE_MIN_MILLIEMES..=ECHELLE_MAX_MILLIEMES).contains(&self.echelle_milliemes) {
            return Err(hors("echelle_milliemes", self.echelle_milliemes));
        }
        if self.inclinaison_mrad > INCLINAISON_MAX_MRAD {
            return Err(hors("inclinaison_mrad", u32::from(self.inclinaison_mrad)));
        }
        if !(10..=DISTANCE_MAX_M as u32).contains(&self.distance_m) {
            return Err(hors("distance_m", self.distance_m));
        }
        Ok(())
    }
}

/// Toutes les retouches à la main d'une carte.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Retouches {
    /// Plantes tirées que le générateur saute.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub retirees: BTreeSet<CleTiree>,
    /// Plantes posées à la main, dans l'ordre de pose.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub posees: Vec<PlantePosee>,
}

impl Retouches {
    /// Aucune retouche ?
    pub fn est_vide(&self) -> bool {
        self.retirees.is_empty() && self.posees.is_empty()
    }

    /// Vérifie les bornes, les identifiants de biome et de modèle, l'unicité des plantes posées.
    pub fn valider(&self) -> Result<(), ErreurVegetation> {
        if self.retirees.len() > MAX_RETIREES {
            return Err(ErreurVegetation::Parametre {
                champ: "nombre de plantes retirées",
                valeur: self.retirees.len() as f32,
            });
        }
        if self.posees.len() > MAX_POSEES {
            return Err(ErreurVegetation::Parametre {
                champ: "nombre de plantes posées",
                valeur: self.posees.len() as f32,
            });
        }
        if self.retirees.iter().any(|c| !id_prereglage_valide(&c.biome)) {
            return Err(ErreurVegetation::IdentifiantInvalide);
        }
        let mut vus = HashSet::with_capacity(self.posees.len());
        for p in &self.posees {
            if !vus.insert(p.id) {
                return Err(ErreurVegetation::Parametre {
                    champ: "plante posée en double",
                    valeur: p.id as f32,
                });
            }
            p.valider().map_err(|e| ErreurVegetation::Dans {
                ou: format!("plante posée {}", p.id),
                erreur: Box::new(e),
            })?;
        }
        Ok(())
    }

    /// Tirages retirés de la strate `strate` du biome `biome` : (cellule, rang).
    pub fn retirees_de(&self, biome: &str, strate: usize) -> HashSet<(Cellule, u16)> {
        self.retirees
            .iter()
            .filter(|c| c.biome == biome && usize::from(c.strate) == strate)
            .map(|c| {
                (
                    Cellule {
                        x: c.cellule[0],
                        z: c.cellule[1],
                    },
                    c.rang,
                )
            })
            .collect()
    }

    /// Plante posée d'identifiant `id`.
    pub fn posee(&self, id: u32) -> Option<&PlantePosee> {
        self.posees.iter().find(|p| p.id == id)
    }

    /// Plante posée d'identifiant `id`, modifiable.
    pub fn posee_mut(&mut self, id: u32) -> Option<&mut PlantePosee> {
        self.posees.iter_mut().find(|p| p.id == id)
    }

    /// Déplace la plante `cible` en `p` (X, Z, en mètres) avec la rotation `rotation_rad`. Une plante tirée devient
    /// une plante retirée plus une plante posée (`donnees` : sa pose d'origine). Rend l'identifiant de la plante
    /// posée, ou une erreur (plante absente, point hors bornes, trop de retouches).
    pub fn deplacer(
        &mut self,
        cible: &CiblePlante,
        donnees: &PlantePosee,
        p: [f32; 2],
        rotation_rad: f32,
    ) -> Result<u32, ErreurVegetation> {
        match cible {
            CiblePlante::Posee(id) => {
                let plante = self.posee_mut(*id).ok_or(ErreurVegetation::Parametre {
                    champ: "plante posée absente",
                    valeur: *id as f32,
                })?;
                plante.placer(p, rotation_rad)?;
                Ok(*id)
            }
            CiblePlante::Tiree(cle) => {
                if self.posees.len() >= MAX_POSEES || self.retirees.len() >= MAX_RETIREES {
                    return Err(ErreurVegetation::Parametre {
                        champ: "nombre de retouches",
                        valeur: self.posees.len() as f32,
                    });
                }
                let mut plante = donnees.clone();
                plante.id = self.prochain_id();
                plante.placer(p, rotation_rad)?;
                plante.valider()?;
                let id = plante.id;
                self.retirees.insert(cle.clone());
                self.posees.push(plante);
                Ok(id)
            }
        }
    }

    /// Identifiant libre pour une nouvelle plante posée.
    pub fn prochain_id(&self) -> u32 {
        self.posees
            .iter()
            .map(|p| p.id)
            .max()
            .map_or(1, |m| m.saturating_add(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VegetationCarte;

    fn posee(id: u32) -> PlantePosee {
        PlantePosee {
            id,
            modele: "chene_pedoncule".into(),
            couche: Couche::Foret,
            x_cm: 1_234,
            z_cm: -5_678,
            rotation: 100,
            echelle_milliemes: 1_150,
            inclinaison_mrad: 20,
            inclinaison_direction: 9,
            distance_m: 800,
        }
    }

    fn cle(rang: u16) -> CleTiree {
        CleTiree {
            biome: "campagne".into(),
            strate: 0,
            cellule: [2, -3],
            rang,
        }
    }

    #[test]
    fn vide_absent_du_json_et_relu() {
        let v = VegetationCarte::default();
        let json = serde_json::to_string(&v).expect("JSON");
        assert!(!json.contains("retouches"), "{json}");
        let mut v = v;
        v.retouches.retirees.insert(cle(4));
        v.retouches.posees.push(posee(1));
        v.valider().expect("valide");
        let json = serde_json::to_string(&v).expect("JSON");
        let relue: VegetationCarte = serde_json::from_str(&json).expect("relue");
        assert_eq!(relue, v);
        assert!(!relue.est_vide());
    }

    #[test]
    fn donnees_hors_bornes_refusees() {
        let refuse = |p: PlantePosee| {
            let r = Retouches {
                retirees: BTreeSet::new(),
                posees: vec![p],
            };
            assert!(r.valider().is_err(), "{r:?}");
        };
        refuse(PlantePosee {
            modele: "../arbre".into(),
            ..posee(1)
        });
        refuse(PlantePosee {
            echelle_milliemes: 0,
            ..posee(1)
        });
        refuse(PlantePosee {
            echelle_milliemes: ECHELLE_MAX_MILLIEMES + 1,
            ..posee(1)
        });
        refuse(PlantePosee {
            x_cm: i32::MAX,
            ..posee(1)
        });
        refuse(PlantePosee {
            inclinaison_mrad: INCLINAISON_MAX_MRAD + 1,
            ..posee(1)
        });
        refuse(PlantePosee {
            distance_m: 0,
            ..posee(1)
        });
        let double = Retouches {
            retirees: BTreeSet::new(),
            posees: vec![posee(3), posee(3)],
        };
        assert!(double.valider().is_err(), "identifiant en double");
        let mut biome = Retouches::default();
        biome.retirees.insert(CleTiree {
            biome: "Campagne/..".into(),
            ..cle(0)
        });
        assert!(biome.valider().is_err(), "nom de biome invalide");
        let inconnu = r#"{"retirees":[],"posees":[],"code":"x"}"#;
        assert!(
            serde_json::from_str::<Retouches>(inconnu).is_err(),
            "champ inconnu"
        );
    }

    #[test]
    fn deplacer_tiree_puis_posee() {
        let mut r = Retouches::default();
        let modele = posee(0);
        let id = r
            .deplacer(
                &CiblePlante::Tiree(cle(7)),
                &modele,
                [10.004, -2.0],
                std::f32::consts::PI,
            )
            .expect("déplacée");
        assert_eq!(id, 1);
        assert!(r.retirees.contains(&cle(7)));
        let p = r.posee(id).expect("posée").clone();
        assert_eq!((p.x_cm, p.z_cm), (1_000, -200));
        assert_eq!(p.rotation, 32_768);
        assert_eq!(
            (p.modele.as_str(), p.echelle_milliemes),
            ("chene_pedoncule", 1_150)
        );
        // Redéplacée : même identifiant, aucune nouvelle retouche ; un tour entier revient à 0.
        let id2 = r
            .deplacer(&CiblePlante::Posee(id), &p, [-3.0, 4.0], -std::f32::consts::TAU)
            .expect("redéplacée");
        assert_eq!((id2, r.posees.len(), r.retirees.len()), (id, 1, 1));
        assert_eq!(r.posee(id).map(|p| p.rotation), Some(0));
        assert!(r.deplacer(&CiblePlante::Posee(99), &p, [0.0, 0.0], 0.0).is_err());
        assert!(
            r.deplacer(&CiblePlante::Posee(id), &p, [f32::NAN, 0.0], 0.0)
                .is_err()
        );
        assert!(
            r.deplacer(&CiblePlante::Posee(id), &p, [1.0e6, 0.0], 0.0)
                .is_err()
        );
        assert!(r.valider().is_ok());
        // Retirées d'une strate : (cellule, rang).
        let s = r.retirees_de("campagne", 0);
        assert!(s.contains(&(Cellule { x: 2, z: -3 }, 7)));
        assert!(r.retirees_de("campagne", 1).is_empty());
        assert!(r.retirees_de("prairie", 0).is_empty());
    }
}
