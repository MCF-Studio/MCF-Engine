//! Réglages d'un modèle de véhicule (`<modele>.vehicule.json`) : lecture et **validation stricte**.
//!
//! Une fiche est une donnée de contenu, donc non fiable : taille bornée, champs inconnus refusés, chaque nombre
//! fini et dans ses bornes. Une fiche refusée l'est avec un message qui dit quel champ et pourquoi ; jamais de
//! valeur par défaut silencieuse.
//!
//! Repère du véhicule : Y en haut, **avant = −Z**, droite = +X, origine au sol sous le milieu des essieux (libre :
//! le centre de gravité et les essieux sont donnés dans ce repère).

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Taille maximale d'une fiche (octets).
pub const TAILLE_MAX: usize = 64 * 1024;
/// Nombre maximal d'essieux (un semi-remorque routier en a 3, un convoi exceptionnel plus).
pub const ESSIEUX_MAX: usize = 8;
/// Nombre maximal de rapports avant.
pub const RAPPORTS_MAX: usize = 24;
/// Nombre maximal de points de la courbe de couple.
pub const POINTS_COUPLE_MAX: usize = 64;

/// Fiche refusée.
#[derive(Debug, Error, PartialEq)]
pub enum ErreurFiche {
    /// Fichier trop gros.
    #[error("fiche trop grosse : {0} octets (max {TAILLE_MAX})")]
    TropGrosse(usize),
    /// JSON invalide ou champ inconnu.
    #[error("fiche illisible : {0}")]
    Illisible(String),
    /// Valeur hors bornes ou incohérente.
    #[error("fiche invalide, {champ} : {raison}")]
    Invalide {
        /// Chemin du champ (ex. `essieux[1].raideur_n_m`).
        champ: String,
        /// Ce qui ne va pas.
        raison: String,
    },
}

/// Réglages complets d'un modèle de véhicule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fiche {
    /// Nom lisible du modèle.
    pub nom: String,
    /// Masse en ordre de marche (kg).
    pub masse_kg: f32,
    /// Centre de gravité dans le repère du véhicule (m).
    pub centre_gravite_m: [f32; 3],
    /// Dimensions de la caisse : largeur, hauteur, longueur (m). Servent à estimer l'inertie et aux contacts de
    /// la caisse avec le sol (retournement).
    pub dimensions_m: [f32; 3],
    /// Moments d'inertie autour de x, y, z (kg·m²) ; estimés depuis la caisse s'ils manquent.
    #[serde(default)]
    pub inertie_kg_m2: Option<[f32; 3]>,
    /// Essieux, de l'avant vers l'arrière.
    pub essieux: Vec<Essieu>,
    /// Pneus (communs à tous les essieux).
    pub pneu: Pneu,
    /// Moteur.
    pub moteur: Moteur,
    /// Boîte de vitesses et pont.
    pub boite: Boite,
    /// Freins.
    pub freins: Freins,
    /// Résistance de l'air.
    pub aero: Aero,
}

/// Un essieu : deux roues (gauche et droite), ou une seule roue centrale si la voie est nulle (moto).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Essieu {
    /// Position longitudinale de l'essieu (m, z du repère du véhicule : négatif = vers l'avant).
    pub z_m: f32,
    /// Hauteur du centre de roue suspension au repos complet (détendue), dans le repère du véhicule (m).
    pub hauteur_m: f32,
    /// Voie : écart entre les centres des roues gauche et droite (m) ; 0 = roue unique.
    pub voie_m: f32,
    /// Rayon de roue (m).
    pub rayon_roue_m: f32,
    /// Moment d'inertie d'une roue (kg·m²).
    pub inertie_roue_kg_m2: f32,
    /// Raideur du ressort, ramenée à la roue (N/m).
    pub raideur_n_m: f32,
    /// Amortissement en compression (N·s/m).
    pub amortissement_compression: f32,
    /// Amortissement en détente (N·s/m).
    pub amortissement_detente: f32,
    /// Course de la suspension (m).
    pub course_m: f32,
    /// Barre antiroulis : raideur entre les deux roues (N/m de différence de compression).
    pub antiroulis_n_m: f32,
    /// Braquage maximal de la roue extérieure (degrés) ; 0 = essieu non directeur.
    pub braquage_max_deg: f32,
    /// L'essieu reçoit le couple du moteur.
    pub moteur: bool,
    /// Part du couple moteur envoyée à cet essieu (différentiel central à répartition fixe) ; absente : parts
    /// égales entre les essieux moteurs. Si un essieu moteur la donne, tous la donnent et leur somme vaut 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_couple: Option<f32>,
    /// Part du couple de freinage total sur cet essieu (somme des essieux = 1).
    pub part_freinage: f32,
    /// Le frein à main agit sur cet essieu.
    pub frein_a_main: bool,
}

/// Pneu : adhérence et forme des courbes de glissement (Pacejka simplifié, voir [`crate::pneu`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pneu {
    /// Coefficient d'adhérence au pic sur sol sec de référence.
    pub adherence: f32,
    /// Taux de glissement longitudinal au pic (≈ 0,08 à 0,15).
    pub glissement_pic: f32,
    /// Angle de dérive au pic (degrés, ≈ 6 à 10).
    pub derive_pic_deg: f32,
    /// Part de l'adhérence qui reste en glissade franche (0,5 à 0,9).
    pub adherence_glissade: f32,
    /// Coefficient de résistance au roulement (≈ 0,010 à 0,015).
    pub resistance_roulement: f32,
}

/// Moteur thermique : courbe de couple à pleine charge, ralenti, rupteur, inertie, pertes (frein moteur).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moteur {
    /// Couple à pleine charge : points (tr/min, N·m), régimes croissants.
    pub couple: Vec<[f32; 2]>,
    /// Régime de ralenti (tr/min).
    pub ralenti_tr_min: f32,
    /// Régime du rupteur (tr/min).
    pub rupteur_tr_min: f32,
    /// Inertie du moteur et du volant moteur (kg·m²).
    pub inertie_kg_m2: f32,
    /// Couple de pertes (frein moteur) : constante (N·m) et part par 1000 tr/min (N·m).
    pub pertes_n_m: [f32; 2],
}

/// Boîte de vitesses, embrayage et pont.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Boite {
    /// Rapports avant (démultiplication, la 1re la plus forte).
    pub rapports: Vec<f32>,
    /// Rapport de marche arrière (positif).
    pub marche_arriere: f32,
    /// Rapport du pont (différentiel).
    pub pont: f32,
    /// Durée d'un passage de rapport (s).
    pub passage_s: f32,
    /// Couple maximal transmis par l'embrayage (N·m).
    pub embrayage_n_m: f32,
}

/// Freins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Freins {
    /// Couple de freinage total à fond, toutes roues (N·m).
    pub couple_n_m: f32,
    /// Couple du frein à main total (N·m), réparti sur les essieux qui l'ont.
    pub frein_a_main_n_m: f32,
}

/// Résistance de l'air.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Aero {
    /// Coefficient de traînée × surface frontale (m²).
    pub scx_m2: f32,
}

impl Fiche {
    /// Lit et valide une fiche JSON.
    pub fn lire(octets: &[u8]) -> Result<Fiche, ErreurFiche> {
        if octets.len() > TAILLE_MAX {
            return Err(ErreurFiche::TropGrosse(octets.len()));
        }
        let fiche: Fiche =
            serde_json::from_slice(octets).map_err(|e| ErreurFiche::Illisible(e.to_string()))?;
        fiche.valider()?;
        Ok(fiche)
    }

    /// Vérifie toutes les bornes et la cohérence.
    pub fn valider(&self) -> Result<(), ErreurFiche> {
        let mut v = Verif::default();
        v.texte("nom", &self.nom, 1, 80);
        v.borne("masse_kg", self.masse_kg, 20.0, 80_000.0);
        for (i, (x, b)) in self.centre_gravite_m.iter().zip([5.0, 5.0, 15.0]).enumerate() {
            v.borne(&format!("centre_gravite_m[{i}]"), *x, -b, b);
        }
        for (i, x) in self.dimensions_m.iter().enumerate() {
            v.borne(&format!("dimensions_m[{i}]"), *x, 0.2, 30.0);
        }
        if let Some(inertie) = self.inertie_kg_m2 {
            for (i, x) in inertie.iter().enumerate() {
                v.borne(&format!("inertie_kg_m2[{i}]"), *x, 1.0, 5.0e6);
            }
        }
        if self.essieux.len() < 2 || self.essieux.len() > ESSIEUX_MAX {
            v.erreur(
                "essieux",
                format!("{} essieux (2 à {ESSIEUX_MAX})", self.essieux.len()),
            );
        }
        let mut part = 0.0;
        for (i, e) in self.essieux.iter().enumerate() {
            let c = |n: &str| format!("essieux[{i}].{n}");
            v.borne(&c("z_m"), e.z_m, -15.0, 15.0);
            v.borne(&c("hauteur_m"), e.hauteur_m, 0.05, 3.0);
            v.borne(&c("voie_m"), e.voie_m, 0.0, 3.5);
            if e.voie_m > 0.0 && e.voie_m < 0.3 {
                v.erreur(&c("voie_m"), "0 (roue unique) ou au moins 0,3 m".into());
            }
            v.borne(&c("rayon_roue_m"), e.rayon_roue_m, 0.1, 1.5);
            v.borne(&c("inertie_roue_kg_m2"), e.inertie_roue_kg_m2, 0.05, 200.0);
            v.borne(&c("raideur_n_m"), e.raideur_n_m, 1_000.0, 5.0e6);
            v.borne(
                &c("amortissement_compression"),
                e.amortissement_compression,
                0.0,
                5.0e5,
            );
            v.borne(&c("amortissement_detente"), e.amortissement_detente, 0.0, 5.0e5);
            v.borne(&c("course_m"), e.course_m, 0.02, 1.0);
            v.borne(&c("antiroulis_n_m"), e.antiroulis_n_m, 0.0, 5.0e6);
            v.borne(&c("braquage_max_deg"), e.braquage_max_deg, 0.0, 60.0);
            v.borne(&c("part_freinage"), e.part_freinage, 0.0, 1.0);
            part += e.part_freinage;
            if i > 0 && e.z_m <= self.essieux[i - 1].z_m {
                v.erreur(
                    &c("z_m"),
                    "les essieux vont de l'avant (−Z) vers l'arrière".into(),
                );
            }
            if e.hauteur_m <= e.rayon_roue_m * 0.5 {
                v.erreur(
                    &c("hauteur_m"),
                    "centre de roue plus bas que la moitié du rayon".into(),
                );
            }
        }
        if !self.essieux.is_empty() && (part - 1.0).abs() > 0.01 {
            v.erreur("essieux[].part_freinage", format!("somme {part:.3}, attendu 1"));
        }
        if !self.essieux.iter().any(|e| e.moteur) {
            v.erreur("essieux[].moteur", "aucun essieu moteur".into());
        }
        let moteurs: Vec<&Essieu> = self.essieux.iter().filter(|e| e.moteur).collect();
        if self.essieux.iter().any(|e| !e.moteur && e.part_couple.is_some()) {
            v.erreur("essieux[].part_couple", "donnée sur un essieu non moteur".into());
        }
        if moteurs.iter().any(|e| e.part_couple.is_some()) {
            if moteurs.iter().any(|e| e.part_couple.is_none()) {
                v.erreur(
                    "essieux[].part_couple",
                    "donnée pour certains essieux moteurs seulement".into(),
                );
            }
            let mut somme = 0.0;
            for (i, e) in self.essieux.iter().enumerate() {
                if let Some(p) = e.part_couple {
                    v.borne(&format!("essieux[{i}].part_couple"), p, 0.0, 1.0);
                    somme += p;
                }
            }
            if (somme - 1.0).abs() > 0.01 {
                v.erreur("essieux[].part_couple", format!("somme {somme:.3}, attendu 1"));
            }
        }
        if !self.essieux.iter().any(|e| e.braquage_max_deg > 0.0) {
            v.erreur("essieux[].braquage_max_deg", "aucun essieu directeur".into());
        }
        let p = &self.pneu;
        v.borne("pneu.adherence", p.adherence, 0.1, 2.0);
        v.borne("pneu.glissement_pic", p.glissement_pic, 0.02, 0.5);
        v.borne("pneu.derive_pic_deg", p.derive_pic_deg, 1.0, 25.0);
        v.borne("pneu.adherence_glissade", p.adherence_glissade, 0.3, 1.0);
        v.borne("pneu.resistance_roulement", p.resistance_roulement, 0.0, 0.1);
        let m = &self.moteur;
        v.borne("moteur.ralenti_tr_min", m.ralenti_tr_min, 200.0, 3_000.0);
        v.borne("moteur.rupteur_tr_min", m.rupteur_tr_min, 1_000.0, 20_000.0);
        if m.rupteur_tr_min <= m.ralenti_tr_min * 1.5 {
            v.erreur("moteur.rupteur_tr_min", "à peine au-dessus du ralenti".into());
        }
        v.borne("moteur.inertie_kg_m2", m.inertie_kg_m2, 0.01, 50.0);
        v.borne("moteur.pertes_n_m[0]", m.pertes_n_m[0], 0.0, 2_000.0);
        v.borne("moteur.pertes_n_m[1]", m.pertes_n_m[1], 0.0, 2_000.0);
        if m.couple.len() < 2 || m.couple.len() > POINTS_COUPLE_MAX {
            v.erreur(
                "moteur.couple",
                format!("{} points (2 à {POINTS_COUPLE_MAX})", m.couple.len()),
            );
        }
        for (i, [r, c]) in m.couple.iter().enumerate() {
            v.borne(&format!("moteur.couple[{i}][0]"), *r, 0.0, 20_000.0);
            v.borne(&format!("moteur.couple[{i}][1]"), *c, 0.0, 10_000.0);
            if i > 0 && *r <= m.couple[i - 1][0] {
                v.erreur(&format!("moteur.couple[{i}]"), "régimes non croissants".into());
            }
        }
        let b = &self.boite;
        if b.rapports.is_empty() || b.rapports.len() > RAPPORTS_MAX {
            v.erreur(
                "boite.rapports",
                format!("{} rapports (1 à {RAPPORTS_MAX})", b.rapports.len()),
            );
        }
        for (i, r) in b.rapports.iter().enumerate() {
            v.borne(&format!("boite.rapports[{i}]"), *r, 0.2, 30.0);
            if i > 0 && *r >= b.rapports[i - 1] {
                v.erreur(
                    &format!("boite.rapports[{i}]"),
                    "chaque rapport plus long que le précédent".into(),
                );
            }
        }
        v.borne("boite.marche_arriere", b.marche_arriere, 0.2, 30.0);
        v.borne("boite.pont", b.pont, 0.5, 15.0);
        v.borne("boite.passage_s", b.passage_s, 0.0, 3.0);
        v.borne("boite.embrayage_n_m", b.embrayage_n_m, 10.0, 20_000.0);
        v.borne("freins.couple_n_m", self.freins.couple_n_m, 100.0, 1.0e6);
        v.borne(
            "freins.frein_a_main_n_m",
            self.freins.frein_a_main_n_m,
            0.0,
            1.0e6,
        );
        v.borne("aero.scx_m2", self.aero.scx_m2, 0.0, 20.0);
        v.fin()
    }

    /// Part du couple moteur reçue par l'essieu `i` (0 s'il n'est pas moteur).
    pub fn part_couple(&self, i: usize) -> f32 {
        let Some(e) = self.essieux.get(i) else { return 0.0 };
        if !e.moteur {
            return 0.0;
        }
        let n = self.essieux.iter().filter(|e| e.moteur).count().max(1);
        e.part_couple.unwrap_or(1.0 / n as f32)
    }

    /// Moments d'inertie (kg·m²) : ceux de la fiche, sinon ceux d'une caisse pleine des dimensions données.
    pub fn inertie(&self) -> [f32; 3] {
        self.inertie_kg_m2.unwrap_or_else(|| {
            let [l, h, p] = self.dimensions_m;
            let m = self.masse_kg / 12.0;
            [m * (h * h + p * p), m * (l * l + p * p), m * (l * l + h * h)]
        })
    }
}

/// Accumule la première erreur rencontrée.
#[derive(Default)]
struct Verif {
    erreur: Option<ErreurFiche>,
}

impl Verif {
    fn erreur(&mut self, champ: &str, raison: String) {
        if self.erreur.is_none() {
            self.erreur = Some(ErreurFiche::Invalide {
                champ: champ.to_owned(),
                raison,
            });
        }
    }

    fn borne(&mut self, champ: &str, x: f32, min: f32, max: f32) {
        if !x.is_finite() || x < min || x > max {
            self.erreur(champ, format!("{x} hors de [{min}, {max}]"));
        }
    }

    fn texte(&mut self, champ: &str, s: &str, min: usize, max: usize) {
        let n = s.chars().count();
        if n < min || n > max || s.chars().any(char::is_control) {
            self.erreur(
                champ,
                format!("{n} caractères ({min} à {max}, sans caractère de contrôle)"),
            );
        }
    }

    fn fin(self) -> Result<(), ErreurFiche> {
        self.erreur.map_or(Ok(()), Err)
    }
}

/// Fiche de la berline de référence (traction, segment D), embarquée pour les tests et la démo.
pub const BERLINE: &str = include_str!("../fiches/berline.vehicule.json");

/// Fiche d'un modèle de véhicule : `force` s'il est donné (ex. variable `MCF_FICHE`), sinon
/// `<modèle sans .glb>.vehicule.json` à côté du modèle s'il existe. `Ok(None)` : aucune fiche, à l'appelant de choisir
/// (la berline de référence en démo). Un fichier présent mais illisible ou invalide est une erreur, jamais un repli
/// silencieux.
pub fn fiche_du_modele(
    modele: &std::path::Path,
    force: Option<&std::path::Path>,
) -> Result<Option<(std::path::PathBuf, Fiche)>, String> {
    let chemin = match force {
        Some(f) => f.to_path_buf(),
        None => {
            let voisine = modele.with_extension("vehicule.json");
            if !voisine.is_file() {
                return Ok(None);
            }
            voisine
        }
    };
    let octets = std::fs::read(&chemin).map_err(|e| format!("fiche {} illisible : {e}", chemin.display()))?;
    let fiche = Fiche::lire(&octets).map_err(|e| format!("fiche {} : {e}", chemin.display()))?;
    Ok(Some((chemin, fiche)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fiche_voisine_du_modele() {
        let dossier = std::env::temp_dir().join(format!("mcf_fiche_voisine_{}", std::process::id()));
        std::fs::create_dir_all(&dossier).expect("dossier temporaire");
        let modele = dossier.join("essai.glb");
        // Pas de fiche à côté : rien.
        assert_eq!(fiche_du_modele(&modele, None), Ok(None));
        // Fiche voisine valide : lue.
        std::fs::write(dossier.join("essai.vehicule.json"), BERLINE).expect("écriture");
        let (chemin, fiche) = fiche_du_modele(&modele, None)
            .expect("lisible")
            .expect("présente");
        assert_eq!(chemin, dossier.join("essai.vehicule.json"));
        assert_eq!(fiche, berline());
        // Fiche voisine invalide : erreur, pas de repli.
        std::fs::write(dossier.join("essai.vehicule.json"), "{}").expect("écriture");
        assert!(fiche_du_modele(&modele, None).is_err());
        // Chemin forcé absent : erreur.
        assert!(fiche_du_modele(&modele, Some(&dossier.join("absente.json"))).is_err());
        let _ = std::fs::remove_dir_all(&dossier);
    }

    fn berline() -> Fiche {
        Fiche::lire(BERLINE.as_bytes()).expect("la berline de référence est valide")
    }

    #[test]
    fn la_berline_de_reference_est_valide() {
        let f = berline();
        assert_eq!(f.essieux.len(), 2);
        assert!(f.inertie().iter().all(|i| *i > 100.0));
    }

    #[test]
    fn un_champ_inconnu_est_refuse() {
        let texte = BERLINE.replacen("\"nom\"", "\"script\": \"rm -rf\", \"nom\"", 1);
        assert!(matches!(
            Fiche::lire(texte.as_bytes()),
            Err(ErreurFiche::Illisible(_))
        ));
    }

    #[test]
    fn une_valeur_hors_bornes_est_refusee_avec_son_champ() {
        let mut f = berline();
        f.essieux[1].raideur_n_m = f32::NAN;
        let Err(ErreurFiche::Invalide { champ, .. }) = f.valider() else {
            panic!("NaN accepté");
        };
        assert_eq!(champ, "essieux[1].raideur_n_m");
        let mut f = berline();
        f.masse_kg = 1.0e9;
        assert!(f.valider().is_err());
    }

    #[test]
    fn parts_du_couple_par_essieu() {
        let mut f = berline();
        assert_eq!((f.part_couple(0), f.part_couple(1)), (1.0, 0.0), "traction");
        f.essieux[1].moteur = true;
        assert_eq!(
            (f.part_couple(0), f.part_couple(1)),
            (0.5, 0.5),
            "parts égales par défaut"
        );
        f.essieux[0].part_couple = Some(0.4);
        assert!(
            f.valider().is_err(),
            "part donnée pour un seul des deux essieux moteurs"
        );
        f.essieux[1].part_couple = Some(0.6);
        assert!(f.valider().is_ok());
        assert_eq!(f.part_couple(1), 0.6);
        f.essieux[1].part_couple = Some(0.7);
        assert!(f.valider().is_err(), "somme 1,1");
    }

    #[test]
    fn une_fiche_trop_grosse_est_refusee() {
        let gros = vec![b' '; TAILLE_MAX + 1];
        assert_eq!(Fiche::lire(&gros), Err(ErreurFiche::TropGrosse(TAILLE_MAX + 1)));
    }

    #[test]
    fn les_incoherences_sont_refusees() {
        let mut f = berline();
        f.essieux[0].part_freinage = 0.9;
        assert!(
            f.valider().is_err(),
            "parts de freinage dont la somme n'est pas 1"
        );
        let mut f = berline();
        f.boite.rapports.swap(0, 1);
        assert!(f.valider().is_err(), "rapports dans le désordre");
        let mut f = berline();
        f.essieux.swap(0, 1);
        assert!(f.valider().is_err(), "essieux de l'arrière vers l'avant");
    }
}
