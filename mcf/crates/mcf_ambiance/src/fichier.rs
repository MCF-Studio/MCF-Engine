//! Fichier d'ambiance (`<nom>.ambiance.json`) : réglages de l'ambiance, lecture et **validation stricte**.
//!
//! Le fichier est une donnée de contenu, donc non fiable : taille bornée, champs inconnus refusés, chaque nombre
//! fini et dans ses bornes, courbes triées. Un fichier refusé l'est avec le champ et la raison ; jamais de valeur
//! par défaut silencieuse (tous les champs sont obligatoires).
//!
//! Exemple complet, égal aux valeurs par défaut (un test le vérifie) :
//! `mcf/crates/mcf_ambiance/ambiance/defaut.ambiance.json`.
//!
//! Sections (version 1) : `cycle` ([`ReglagesCycle`]) et `lumiere_cycle` ([`ReglagesLumiereCycle`]). Le lot 3c
//! ajoutera les seuils des lampadaires et la brume du matin.

use std::io::Read;
use std::path::Path;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::cycle::ReglagesCycle;
use crate::cycle::lumiere::{EV100_MAX, EV100_MIN, POINTS_MAX, ReglagesLumiereCycle};

/// Taille maximale d'un fichier d'ambiance (octets).
pub const TAILLE_MAX: usize = 64 * 1024;
/// Version du format lue par ce code.
pub const VERSION: u32 = 1;

/// Fichier d'ambiance refusé.
#[derive(Debug, Error, PartialEq)]
pub enum ErreurFichier {
    /// Fichier absent ou illisible sur le disque.
    #[error("fichier d'ambiance inaccessible : {0}")]
    Disque(String),
    /// Fichier trop gros.
    #[error("fichier d'ambiance trop gros : plus de {TAILLE_MAX} octets")]
    TropGros,
    /// JSON invalide, champ manquant ou champ inconnu.
    #[error("fichier d'ambiance illisible : {0}")]
    Illisible(String),
    /// Valeur hors bornes ou incohérente.
    #[error("fichier d'ambiance invalide, {champ} : {raison}")]
    Invalide {
        /// Chemin du champ (ex. `lumiere_cycle.exposition[2].ev100`).
        champ: String,
        /// Ce qui ne va pas.
        raison: String,
    },
}

/// Contenu d'un fichier d'ambiance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FichierAmbiance {
    /// Version du format ([`VERSION`]).
    pub version: u32,
    /// Cycle jour / nuit : latitude, saisons, lune.
    pub cycle: ReglagesCycle,
    /// Lumière du cycle : soleil, lune, ombres, exposition.
    pub lumiere_cycle: ReglagesLumiereCycle,
}

impl Default for FichierAmbiance {
    fn default() -> Self {
        Self {
            version: VERSION,
            cycle: ReglagesCycle::default(),
            lumiere_cycle: ReglagesLumiereCycle::default(),
        }
    }
}

impl FichierAmbiance {
    /// Lit et valide un fichier d'ambiance (JSON).
    pub fn lire(octets: &[u8]) -> Result<Self, ErreurFichier> {
        if octets.len() > TAILLE_MAX {
            return Err(ErreurFichier::TropGros);
        }
        let fichier: Self =
            serde_json::from_slice(octets).map_err(|e| ErreurFichier::Illisible(e.to_string()))?;
        fichier.valider()?;
        Ok(fichier)
    }

    /// Lit et valide le fichier `chemin`. Lit au plus [`TAILLE_MAX`] + 1 octets : un fichier énorme est refusé
    /// sans être chargé en mémoire.
    pub fn lire_chemin(chemin: &Path) -> Result<Self, ErreurFichier> {
        let disque = |e: std::io::Error| ErreurFichier::Disque(format!("{} : {e}", chemin.display()));
        let fichier = std::fs::File::open(chemin).map_err(disque)?;
        let mut octets = Vec::new();
        fichier
            .take(TAILLE_MAX as u64 + 1)
            .read_to_end(&mut octets)
            .map_err(disque)?;
        Self::lire(&octets)
    }

    /// Remplace les réglages de l'ambiance dans `monde` (ressources [`ReglagesCycle`] et
    /// [`ReglagesLumiereCycle`]) : le cycle les applique à l'image suivante.
    pub fn inserer(self, monde: &mut World) {
        monde.insert_resource(self.cycle);
        monde.insert_resource(self.lumiere_cycle);
    }

    /// Vérifie chaque valeur. Appelée par [`FichierAmbiance::lire`] ; utile aussi avant d'enregistrer un fichier
    /// modifié dans l'éditeur.
    pub fn valider(&self) -> Result<(), ErreurFichier> {
        if self.version != VERSION {
            return Err(invalide(
                "version",
                format!("{} non lue par ce moteur (attendu : {VERSION})", self.version),
            ));
        }
        valider_cycle(&self.cycle)?;
        valider_lumiere(&self.lumiere_cycle)
    }
}

fn invalide(champ: &str, raison: String) -> ErreurFichier {
    ErreurFichier::Invalide {
        champ: champ.to_owned(),
        raison,
    }
}

/// `v` fini et dans [`min`, `max`].
fn borne(champ: &str, v: f32, min: f32, max: f32) -> Result<(), ErreurFichier> {
    if v.is_finite() && (min..=max).contains(&v) {
        Ok(())
    } else {
        Err(invalide(champ, format!("{v} hors de [{min}, {max}]")))
    }
}

fn couleur(champ: &str, c: [f32; 3]) -> Result<(), ErreurFichier> {
    for (i, v) in c.into_iter().enumerate() {
        borne(&format!("{champ}[{i}]"), v, 0.0, 1.0)?;
    }
    Ok(())
}

/// Courbe de 1 à [`POINTS_MAX`] points, clés dans [−90, 90] strictement croissantes.
fn courbe<P>(champ: &str, points: &[P], cle: impl Fn(&P) -> f32) -> Result<(), ErreurFichier> {
    if points.is_empty() || points.len() > POINTS_MAX {
        return Err(invalide(
            champ,
            format!("{} points (de 1 à {POINTS_MAX})", points.len()),
        ));
    }
    let mut avant = f32::NEG_INFINITY;
    for (i, p) in points.iter().enumerate() {
        let h = cle(p);
        borne(&format!("{champ}[{i}] (hauteur)"), h, -90.0, 90.0)?;
        if h <= avant {
            return Err(invalide(
                &format!("{champ}[{i}]"),
                format!("hauteur {h} pas strictement plus grande que la précédente ({avant})"),
            ));
        }
        avant = h;
    }
    Ok(())
}

fn valider_cycle(c: &ReglagesCycle) -> Result<(), ErreurFichier> {
    borne("cycle.latitude_deg", c.latitude_deg, -89.0, 89.0)?;
    borne("cycle.inclinaison_axe_deg", c.inclinaison_axe_deg, 0.0, 89.0)?;
    if !(1..=100_000).contains(&c.jours_par_an) {
        return Err(invalide(
            "cycle.jours_par_an",
            format!("{} hors de [1, 100000]", c.jours_par_an),
        ));
    }
    let an = c.jours_par_an as f32;
    borne("cycle.jour_equinoxe", c.jour_equinoxe, 0.0, an)?;
    if c.jour_equinoxe >= an {
        return Err(invalide(
            "cycle.jour_equinoxe",
            format!(
                "{} : doit être avant la fin de l'année ({an} jours)",
                c.jour_equinoxe
            ),
        ));
    }
    borne("cycle.mois_lunaire_jours", c.mois_lunaire_jours, 1.0, 100_000.0)?;
    borne("cycle.phase_lune_origine", c.phase_lune_origine, 0.0, 1.0)?;
    if c.phase_lune_origine >= 1.0 {
        return Err(invalide(
            "cycle.phase_lune_origine",
            "1 : écrire 0 (même phase)".to_owned(),
        ));
    }
    Ok(())
}

fn valider_lumiere(l: &ReglagesLumiereCycle) -> Result<(), ErreurFichier> {
    borne("lumiere_cycle.soleil_lux", l.soleil_lux, 0.0, 200_000.0)?;
    couleur("lumiere_cycle.soleil_couleur_srgb", l.soleil_couleur_srgb)?;
    borne(
        "lumiere_cycle.hauteur_ombres_soleil_deg",
        l.hauteur_ombres_soleil_deg,
        -10.0,
        10.0,
    )?;
    borne("lumiere_cycle.lune_lux", l.lune_lux, 0.0, 1_000.0)?;
    couleur("lumiere_cycle.lune_couleur_srgb", l.lune_couleur_srgb)?;
    borne(
        "lumiere_cycle.eclat_min_ombres_lune",
        l.eclat_min_ombres_lune,
        0.0,
        1.0,
    )?;
    courbe("lumiere_cycle.courbe_sans_ciel", &l.courbe_sans_ciel, |p| {
        p.hauteur_deg
    })?;
    for (i, p) in l.courbe_sans_ciel.iter().enumerate() {
        let champ = format!("lumiere_cycle.courbe_sans_ciel[{i}]");
        borne(&format!("{champ}.facteur"), p.facteur, 0.0, 1.0)?;
        couleur(&format!("{champ}.couleur_srgb"), p.couleur_srgb)?;
    }
    courbe("lumiere_cycle.exposition", &l.exposition, |p| {
        p.hauteur_soleil_deg
    })?;
    for (i, p) in l.exposition.iter().enumerate() {
        borne(
            &format!("lumiere_cycle.exposition[{i}].ev100"),
            p.ev100,
            EV100_MIN,
            EV100_MAX,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAUT: &[u8] = include_bytes!("../ambiance/defaut.ambiance.json");

    fn champ_refuse(json: &str) -> String {
        match FichierAmbiance::lire(json.as_bytes()) {
            Err(ErreurFichier::Invalide { champ, .. }) => champ,
            autre => panic!("refus attendu sur un champ, obtenu {autre:?}"),
        }
    }

    /// Fichier par défaut avec `ancien` remplacé par `nouveau` (une seule fois, sinon le test est faux).
    fn modifie(ancien: &str, nouveau: &str) -> String {
        let texte = core::str::from_utf8(DEFAUT).expect("UTF-8");
        assert_eq!(texte.matches(ancien).count(), 1, "motif ambigu : {ancien}");
        texte.replacen(ancien, nouveau, 1)
    }

    #[test]
    fn le_fichier_par_defaut_est_egal_aux_valeurs_par_defaut() {
        let lu = FichierAmbiance::lire(DEFAUT).expect("fichier par défaut valide");
        assert_eq!(lu, FichierAmbiance::default());
        // Les valeurs par défaut passent aussi la validation (le fichier et le code ne divergent pas).
        FichierAmbiance::default().valider().expect("défauts valides");
    }

    #[test]
    fn aller_retour_json() {
        let json = serde_json::to_vec(&FichierAmbiance::default()).expect("sérialisation");
        assert_eq!(
            FichierAmbiance::lire(&json).expect("relecture"),
            FichierAmbiance::default()
        );
    }

    #[test]
    fn taille_et_json_refuses() {
        let gros = vec![b' '; TAILLE_MAX + 1];
        assert_eq!(FichierAmbiance::lire(&gros), Err(ErreurFichier::TropGros));
        assert!(matches!(
            FichierAmbiance::lire(b"{"),
            Err(ErreurFichier::Illisible(_))
        ));
        // Champ inconnu (faute de frappe) : refusé, pas ignoré.
        let inconnu = modifie("\"latitude_deg\"", "\"latitude\"");
        assert!(matches!(
            FichierAmbiance::lire(inconnu.as_bytes()),
            Err(ErreurFichier::Illisible(_))
        ));
        // Nombre hors des f32 : refusé à la lecture.
        let enorme = modifie("\"soleil_lux\": 130000.0", "\"soleil_lux\": 1e300");
        assert!(FichierAmbiance::lire(enorme.as_bytes()).is_err());
    }

    #[test]
    fn valeurs_hors_bornes_refusees_avec_le_champ() {
        assert_eq!(
            champ_refuse(&modifie("\"version\": 1", "\"version\": 2")),
            "version"
        );
        assert_eq!(
            champ_refuse(&modifie("\"latitude_deg\": 43.6", "\"latitude_deg\": 95.0")),
            "cycle.latitude_deg"
        );
        assert_eq!(
            champ_refuse(&modifie("\"jours_par_an\": 365", "\"jours_par_an\": 0")),
            "cycle.jours_par_an"
        );
        assert_eq!(
            champ_refuse(&modifie("\"jour_equinoxe\": 79.5", "\"jour_equinoxe\": 365.0")),
            "cycle.jour_equinoxe"
        );
        assert_eq!(
            champ_refuse(&modifie(
                "\"phase_lune_origine\": 0.0",
                "\"phase_lune_origine\": 1.0"
            )),
            "cycle.phase_lune_origine"
        );
        assert_eq!(
            champ_refuse(&modifie("\"lune_lux\": 3.0", "\"lune_lux\": -1.0")),
            "lumiere_cycle.lune_lux"
        );
        assert_eq!(
            champ_refuse(&modifie(
                "\"soleil_couleur_srgb\": [1.0, 1.0, 1.0]",
                "\"soleil_couleur_srgb\": [1.0, 2.0, 1.0]"
            )),
            "lumiere_cycle.soleil_couleur_srgb[1]"
        );
        assert_eq!(
            champ_refuse(&modifie("\"ev100\": 15.0", "\"ev100\": 40.0")),
            "lumiere_cycle.exposition[8].ev100"
        );
    }

    #[test]
    fn courbes_vides_ou_mal_triees_refusees() {
        let mut f = FichierAmbiance::default();
        f.lumiere_cycle.exposition.clear();
        assert!(matches!(
            f.valider(),
            Err(ErreurFichier::Invalide { champ, .. }) if champ == "lumiere_cycle.exposition"
        ));

        let mut f = FichierAmbiance::default();
        f.lumiere_cycle.courbe_sans_ciel.swap(2, 3);
        assert!(matches!(
            f.valider(),
            Err(ErreurFichier::Invalide { champ, .. }) if champ == "lumiere_cycle.courbe_sans_ciel[3]"
        ));

        let mut f = FichierAmbiance::default();
        let point = f.lumiere_cycle.exposition[0];
        f.lumiere_cycle.exposition = vec![point; POINTS_MAX + 1];
        assert!(f.valider().is_err());

        let mut f = FichierAmbiance::default();
        f.lumiere_cycle.courbe_sans_ciel[0].facteur = f32::NAN;
        assert!(matches!(
            f.valider(),
            Err(ErreurFichier::Invalide { champ, .. })
                if champ == "lumiere_cycle.courbe_sans_ciel[0].facteur"
        ));
    }

    #[test]
    fn lecture_sur_le_disque() {
        let dossier = std::env::temp_dir().join(format!("mcf_ambiance_fichier_{}", std::process::id()));
        std::fs::create_dir_all(&dossier).expect("dossier temporaire");
        let chemin = dossier.join("essai.ambiance.json");
        std::fs::write(&chemin, DEFAUT).expect("écriture");
        assert_eq!(
            FichierAmbiance::lire_chemin(&chemin).expect("lecture"),
            FichierAmbiance::default()
        );
        std::fs::write(&chemin, vec![b' '; TAILLE_MAX + 10]).expect("écriture");
        assert_eq!(
            FichierAmbiance::lire_chemin(&chemin),
            Err(ErreurFichier::TropGros)
        );
        assert!(matches!(
            FichierAmbiance::lire_chemin(&dossier.join("absent.json")),
            Err(ErreurFichier::Disque(_))
        ));
        let _ = std::fs::remove_dir_all(&dossier);
    }

    #[test]
    fn inserer_remplace_les_reglages() {
        let mut monde = World::new();
        let mut f = FichierAmbiance::default();
        f.cycle.latitude_deg = -33.9;
        f.lumiere_cycle.lune_lux = 1.0;
        f.inserer(&mut monde);
        assert_eq!(monde.resource::<ReglagesCycle>().latitude_deg, -33.9);
        assert_eq!(monde.resource::<ReglagesLumiereCycle>().lune_lux, 1.0);
    }
}
