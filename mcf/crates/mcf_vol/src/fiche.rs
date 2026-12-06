//! Fiche de vol d'un appareil (`<modele>.vol.json`) : données **non fiables**, validation stricte.
//!
//! Taille bornée, champs inconnus refusés, chaque valeur bornée (une valeur non finie échoue aux bornes), cohérences
//! vérifiées (masses, solidité, pas). Repère du modèle : Y en haut, avant = −Z, droite = +X, mètres ; patins à y = 0.

use std::f32::consts::PI;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use bevy::math::Vec3;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Taille maximale d'une fiche (octets).
pub const TAILLE_MAX: usize = 64 * 1024;
/// Nombre maximal de points de contact des patins (ou du train).
pub const POINTS_MAX: usize = 8;
/// Fiche de départ de l'Aurex H-5 Sparrow (cotes de référence MD 500E, à vérifier).
pub const H5_SPARROW: &str = include_str!("../fiches/h5_sparrow.vol.json");

/// Erreur de lecture d'une fiche.
#[derive(Debug, Error, PartialEq)]
pub enum ErreurFiche {
    /// Fichier trop gros.
    #[error("fiche de vol trop grosse : {0} octets (max {TAILLE_MAX})")]
    TropGrosse(usize),
    /// JSON invalide ou champ inconnu.
    #[error("fiche de vol illisible : {0}")]
    Illisible(String),
    /// Valeur hors bornes ou incohérente.
    #[error("fiche de vol invalide, {champ} : {raison}")]
    Invalide {
        /// Champ en cause.
        champ: &'static str,
        /// Raison.
        raison: String,
    },
}

/// Sens de rotation du rotor principal, vu de dessus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sens {
    /// Sens inverse des aiguilles d'une montre (rotors américains, H-5) : le couple tourne le nez vers la droite.
    AntiHoraire,
    /// Sens des aiguilles d'une montre (rotors européens) : le couple tourne le nez vers la gauche.
    Horaire,
}

impl Sens {
    /// +1 pour [`Sens::AntiHoraire`], −1 pour [`Sens::Horaire`].
    pub fn signe(self) -> f32 {
        match self {
            Self::AntiHoraire => 1.0,
            Self::Horaire => -1.0,
        }
    }
}

/// Rotor principal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RotorPrincipal {
    /// Centre du moyeu (repère du modèle, m).
    pub centre_m: [f32; 3],
    /// Rayon (m).
    pub rayon_m: f32,
    /// Nombre de pales.
    pub pales: u32,
    /// Corde moyenne des pales (m).
    pub corde_m: f32,
    /// Régime nominal (tr/min), tenu par le gouverneur.
    pub regime_tr_min: f32,
    /// Sens de rotation vu de dessus.
    pub sens: Sens,
    /// Pas collectif au collectif en bas (degrés).
    pub pas_min_deg: f32,
    /// Pas collectif au collectif en haut (degrés).
    pub pas_max_deg: f32,
    /// Inclinaison maximale du disque par le cyclique (degrés).
    pub cyclique_max_deg: f32,
    /// Retard du disque sur le cyclique (constante de temps, s).
    pub retard_cyclique_s: f32,
    /// Moment au moyeu par radian d'inclinaison du disque (N·m/rad ; articulations décalées).
    pub raideur_moyeu_n_m_rad: f32,
    /// Inertie du rotor autour du mât (kg·m²).
    pub inertie_kg_m2: f32,
    /// Amortissement angulaire de la cellule et du rotor autour de X (tangage), Y (lacet), Z (roulis) (N·m·s/rad).
    pub amortissement_n_m_s_rad: [f32; 3],
}

/// Rotor de queue (axe de poussée selon ±X du modèle).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RotorQueue {
    /// Centre du moyeu (repère du modèle, m).
    pub centre_m: [f32; 3],
    /// Rayon (m).
    pub rayon_m: f32,
    /// Nombre de pales.
    pub pales: u32,
    /// Corde moyenne des pales (m).
    pub corde_m: f32,
    /// Régime du rotor de queue / régime du rotor principal.
    pub rapport_regime: f32,
    /// Pas au palonnier neutre (degrés).
    pub pas_neutre_deg: f32,
    /// Variation de pas pour le palonnier à fond (degrés).
    pub pas_amplitude_deg: f32,
}

/// Turbine et gouverneur du régime rotor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turbine {
    /// Puissance maximale sur l'arbre de la turbine (kW).
    pub puissance_max_kw: f32,
    /// Rendement de la transmission (arbre de turbine → rotors).
    pub rendement: f32,
    /// Gain du gouverneur (1/s) : rattrapage de l'écart de régime.
    pub gain_gouverneur: f32,
    /// Durée de la mise en route, de l'arrêt au régime nominal (s).
    pub demarrage_s: f32,
}

/// Cellule : traînée par axe et centres de poussée (dérive et stabilisateur).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fuselage {
    /// Surface équivalente de traînée (S · Cx, m²) selon X (côté), Y (dessus), Z (face).
    pub surfaces_m2: [f32; 3],
    /// Point d'application de la traînée latérale (dérive ; en arrière du centre de gravité = stable en lacet).
    pub centre_lateral_m: [f32; 3],
    /// Point d'application de la traînée verticale (stabilisateur ; en arrière = stable en tangage).
    pub centre_vertical_m: [f32; 3],
}

/// Patins (ou train) : points de contact ressort-amortisseur, frottement avec adhérence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patins {
    /// Points de contact (repère du modèle, m).
    pub points_m: Vec<[f32; 3]>,
    /// Raideur par point (N/m).
    pub raideur_n_m: f32,
    /// Amortissement par point (N·s/m).
    pub amortissement_n_s_m: f32,
    /// Coefficient de frottement (statique et de glissement).
    pub frottement: f32,
}

/// Réglages des aides au pilotage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReglagesAides {
    /// Assiette maximale demandée au manche à fond (niveau assisté, degrés).
    pub assiette_max_deg: f32,
    /// Vitesse verticale au collectif à fond (niveau assisté, m/s).
    pub vz_max_m_s: f32,
    /// Vitesse de lacet au palonnier à fond (niveaux assisté et intermédiaire, degrés/s).
    pub lacet_max_deg_s: f32,
}

/// Fiche de vol complète.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FicheVol {
    /// Nom lisible.
    pub nom: String,
    /// Masse de vol par défaut (kg).
    pub masse_kg: f32,
    /// Masse maximale au décollage (kg).
    pub masse_max_kg: f32,
    /// Inertie autour de X (tangage), Y (lacet), Z (roulis), au centre de gravité (kg·m²).
    pub inertie_kg_m2: [f32; 3],
    /// Centre de gravité (repère du modèle, m).
    pub centre_gravite_m: [f32; 3],
    /// Rotor principal.
    pub rotor: RotorPrincipal,
    /// Rotor de queue.
    pub rotor_queue: RotorQueue,
    /// Turbine.
    pub turbine: Turbine,
    /// Cellule.
    pub fuselage: Fuselage,
    /// Patins.
    pub patins: Patins,
    /// Aides au pilotage.
    pub aides: ReglagesAides,
}

fn borne(champ: &'static str, v: f32, plage: RangeInclusive<f32>) -> Result<(), ErreurFiche> {
    if plage.contains(&v) {
        Ok(())
    } else {
        Err(ErreurFiche::Invalide {
            champ,
            raison: format!("{v} hors de [{}, {}]", plage.start(), plage.end()),
        })
    }
}

fn borne_point(champ: &'static str, p: [f32; 3], max: f32) -> Result<(), ErreurFiche> {
    for v in p {
        borne(champ, v, -max..=max)?;
    }
    Ok(())
}

fn solidite(pales: u32, corde: f32, rayon: f32) -> f32 {
    pales as f32 * corde / (PI * rayon)
}

impl FicheVol {
    /// Lit et valide une fiche (octets non fiables).
    pub fn lire(octets: &[u8]) -> Result<Self, ErreurFiche> {
        if octets.len() > TAILLE_MAX {
            return Err(ErreurFiche::TropGrosse(octets.len()));
        }
        let fiche: Self =
            serde_json::from_slice(octets).map_err(|e| ErreurFiche::Illisible(e.to_string()))?;
        fiche.valider()?;
        Ok(fiche)
    }

    /// Fiche de départ de l'Aurex H-5 Sparrow.
    pub fn h5_sparrow() -> Self {
        Self::lire(H5_SPARROW.as_bytes()).expect("la fiche du H-5 livrée avec la crate est valide")
    }

    /// Vérifie les bornes et les cohérences.
    pub fn valider(&self) -> Result<(), ErreurFiche> {
        if self.nom.is_empty() || self.nom.len() > 64 {
            return Err(ErreurFiche::Invalide {
                champ: "nom",
                raison: "1 à 64 octets".into(),
            });
        }
        borne("masse_kg", self.masse_kg, 50.0..=60_000.0)?;
        borne("masse_max_kg", self.masse_max_kg, self.masse_kg..=60_000.0)?;
        for v in self.inertie_kg_m2 {
            borne("inertie_kg_m2", v, 1.0..=1e7)?;
        }
        borne_point("centre_gravite_m", self.centre_gravite_m, 30.0)?;

        let r = &self.rotor;
        borne_point("rotor.centre_m", r.centre_m, 30.0)?;
        borne("rotor.rayon_m", r.rayon_m, 0.5..=20.0)?;
        borne("rotor.pales", r.pales as f32, 2.0..=8.0)?;
        borne("rotor.corde_m", r.corde_m, 0.02..=2.0)?;
        borne(
            "rotor.solidite",
            solidite(r.pales, r.corde_m, r.rayon_m),
            0.02..=0.2,
        )?;
        borne("rotor.regime_tr_min", r.regime_tr_min, 50.0..=2_000.0)?;
        borne("rotor.pas_min_deg", r.pas_min_deg, -10.0..=10.0)?;
        borne("rotor.pas_max_deg", r.pas_max_deg, (r.pas_min_deg + 1.0)..=25.0)?;
        borne("rotor.cyclique_max_deg", r.cyclique_max_deg, 1.0..=20.0)?;
        borne("rotor.retard_cyclique_s", r.retard_cyclique_s, 0.01..=1.0)?;
        borne("rotor.raideur_moyeu_n_m_rad", r.raideur_moyeu_n_m_rad, 0.0..=1e7)?;
        borne("rotor.inertie_kg_m2", r.inertie_kg_m2, 1.0..=1e6)?;
        for v in r.amortissement_n_m_s_rad {
            borne("rotor.amortissement_n_m_s_rad", v, 0.0..=1e7)?;
        }
        let vt = r.regime_tr_min * 2.0 * PI / 60.0 * r.rayon_m;
        borne("rotor (vitesse en bout de pale, m/s)", vt, 100.0..=260.0)?;

        let q = &self.rotor_queue;
        borne_point("rotor_queue.centre_m", q.centre_m, 30.0)?;
        borne("rotor_queue.rayon_m", q.rayon_m, 0.1..=5.0)?;
        borne("rotor_queue.pales", q.pales as f32, 2.0..=8.0)?;
        borne("rotor_queue.corde_m", q.corde_m, 0.02..=1.0)?;
        borne(
            "rotor_queue.solidite",
            solidite(q.pales, q.corde_m, q.rayon_m),
            0.02..=0.3,
        )?;
        borne("rotor_queue.rapport_regime", q.rapport_regime, 1.0..=10.0)?;
        borne("rotor_queue.pas_neutre_deg", q.pas_neutre_deg, -20.0..=25.0)?;
        borne("rotor_queue.pas_amplitude_deg", q.pas_amplitude_deg, 1.0..=25.0)?;
        let bras = Vec3::from(q.centre_m) - Vec3::from(self.centre_gravite_m);
        borne("rotor_queue (bras de levier, m)", bras.z, 0.5..=30.0)?;

        let t = &self.turbine;
        borne("turbine.puissance_max_kw", t.puissance_max_kw, 1.0..=20_000.0)?;
        borne("turbine.rendement", t.rendement, 0.5..=1.0)?;
        borne("turbine.gain_gouverneur", t.gain_gouverneur, 0.1..=50.0)?;
        borne("turbine.demarrage_s", t.demarrage_s, 1.0..=300.0)?;

        let f = &self.fuselage;
        for v in f.surfaces_m2 {
            borne("fuselage.surfaces_m2", v, 0.01..=200.0)?;
        }
        borne_point("fuselage.centre_lateral_m", f.centre_lateral_m, 30.0)?;
        borne_point("fuselage.centre_vertical_m", f.centre_vertical_m, 30.0)?;

        let p = &self.patins;
        if !(3..=POINTS_MAX).contains(&p.points_m.len()) {
            return Err(ErreurFiche::Invalide {
                champ: "patins.points_m",
                raison: format!("{} points (3 à {POINTS_MAX})", p.points_m.len()),
            });
        }
        for pt in &p.points_m {
            borne_point("patins.points_m", *pt, 30.0)?;
        }
        borne("patins.raideur_n_m", p.raideur_n_m, 1e3..=1e8)?;
        borne("patins.amortissement_n_s_m", p.amortissement_n_s_m, 0.0..=1e7)?;
        borne("patins.frottement", p.frottement, 0.05..=2.0)?;

        let a = &self.aides;
        borne("aides.assiette_max_deg", a.assiette_max_deg, 5.0..=45.0)?;
        borne("aides.vz_max_m_s", a.vz_max_m_s, 1.0..=30.0)?;
        borne("aides.lacet_max_deg_s", a.lacet_max_deg_s, 5.0..=180.0)?;
        Ok(())
    }

    /// Régime nominal du rotor principal (rad/s).
    pub fn omega_nominal(&self) -> f32 {
        self.rotor.regime_tr_min * 2.0 * PI / 60.0
    }

    /// Solidité du rotor principal.
    pub fn solidite_rotor(&self) -> f32 {
        solidite(self.rotor.pales, self.rotor.corde_m, self.rotor.rayon_m)
    }

    /// Solidité du rotor de queue.
    pub fn solidite_queue(&self) -> f32 {
        solidite(
            self.rotor_queue.pales,
            self.rotor_queue.corde_m,
            self.rotor_queue.rayon_m,
        )
    }
}

/// Chemin de la fiche de vol d'un modèle : `<dossier>/<nom>.vol.json` à côté de `<nom>.glb`.
pub fn chemin_fiche(modele: &Path) -> PathBuf {
    modele.with_extension("vol.json")
}

/// Fiche de vol d'un modèle : lue à côté du `.glb` si elle existe (taille bornée avant lecture), `None` sinon.
pub fn fiche_du_modele(modele: &Path) -> Result<Option<FicheVol>, ErreurFiche> {
    let chemin = chemin_fiche(modele);
    let Ok(meta) = std::fs::metadata(&chemin) else {
        return Ok(None);
    };
    if !meta.is_file() {
        return Ok(None);
    }
    if meta.len() > TAILLE_MAX as u64 {
        return Err(ErreurFiche::TropGrosse(meta.len() as usize));
    }
    let octets = std::fs::read(&chemin).map_err(|e| ErreurFiche::Illisible(e.to_string()))?;
    FicheVol::lire(&octets).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fiche_du_h5_valide() {
        let f = FicheVol::h5_sparrow();
        assert_eq!(f.rotor.sens, Sens::AntiHoraire);
        assert!((f.solidite_rotor() - 0.0676).abs() < 0.001);
    }

    #[test]
    fn refus_champ_inconnu_nan_taille_et_incoherences() {
        let base: serde_json::Value = serde_json::from_str(H5_SPARROW).expect("fiche du H-5 en JSON");
        let essai = |modif: &dyn Fn(&mut serde_json::Value)| {
            let mut v = base.clone();
            modif(&mut v);
            FicheVol::lire(v.to_string().as_bytes())
        };
        assert!(matches!(
            essai(&|v| v["inconnu"] = 1.into()),
            Err(ErreurFiche::Illisible(_))
        ));
        assert!(matches!(
            essai(&|v| v["rotor"]["code"] = "x".into()),
            Err(ErreurFiche::Illisible(_))
        ));
        // NaN n'existe pas en JSON : un nombre énorme passe le JSON et échoue aux bornes.
        assert!(matches!(
            essai(&|v| v["masse_kg"] = 1e30.into()),
            Err(ErreurFiche::Invalide { .. })
        ));
        assert!(matches!(
            essai(&|v| v["masse_max_kg"] = 500.0.into()),
            Err(ErreurFiche::Invalide {
                champ: "masse_max_kg",
                ..
            })
        ));
        assert!(matches!(
            essai(&|v| v["rotor"]["pas_max_deg"] = (-1.0).into()),
            Err(ErreurFiche::Invalide { .. })
        ));
        assert!(matches!(
            essai(&|v| v["patins"]["points_m"] = serde_json::json!([[0, 0, 0]])),
            Err(ErreurFiche::Invalide {
                champ: "patins.points_m",
                ..
            })
        ));
        assert!(matches!(
            essai(&|v| v["rotor"]["regime_tr_min"] = 2000.0.into()),
            Err(ErreurFiche::Invalide { .. })
        ));
        let gros = vec![b' '; TAILLE_MAX + 1];
        assert_eq!(
            FicheVol::lire(&gros),
            Err(ErreurFiche::TropGrosse(TAILLE_MAX + 1))
        );
    }

    #[test]
    fn chemin_de_la_fiche_a_cote_du_modele() {
        assert_eq!(
            chemin_fiche(Path::new("a/aurex_h5_sparrow.glb")),
            PathBuf::from("a/aurex_h5_sparrow.vol.json")
        );
    }
}
