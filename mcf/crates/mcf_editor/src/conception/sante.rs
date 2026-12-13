//! Journal de santé de l'éditeur (enquête « lag après 1 h à 1 h 30 d'éditeur », consigne C-2026-12-12-E4).
//!
//! Toutes les [`PERIODE_S`] secondes, une ligne dans `%LOCALAPPDATA%\MCF-Engine\sante-editeur-AAAA-MM-JJ-HHMMSS.csv`
//! (un fichier par session, date et heure UTC du lancement, séparateur `;`) et la même mesure dans le journal
//! (`info`). Seuls les [`FICHIERS_GARDES`] fichiers les plus récents restent : les plus anciens sont supprimés à la
//! création d'un nouveau fichier. L'ancien `sante-editeur.csv` (sans date) n'est pas touché.
//!
//! Chaque ligne contient :
//! - temps d'image sur la période : moyen, maximal, nombre d'images de plus de [`IMAGE_LENTE_S`] ;
//! - entités vivantes ;
//! - assets en mémoire par type (maillages, matériaux, images, glTF, scènes, clips, graphes d'animation) ;
//! - mémoire du processus (greffon `sysinfo` de Bevy, mémoire résidente) et du système (%) ;
//! - historique d'annulation de la carte : étapes, octets mesurés, copies entières du réseau, de la végétation, du
//!   manifeste et des calques ;
//! - historique d'annulation de l'onglet Scènes : instantanés et octets estimés.
//!
//! But : voir ce qui croît avec le temps. Une valeur qui monte sans redescendre pendant que le temps d'image monte
//! désigne la cause. Coût : une lecture des compteurs par minute.

use std::io::Write;

use bevy::{
    diagnostic::{DiagnosticPath, DiagnosticsStore, SystemInformationDiagnosticsPlugin},
    ecs::entity::Entities,
    gltf::Gltf,
    prelude::*,
    world_serialization::WorldAsset,
};
use mcf_carte::BilanHistorique;

use super::Projet;

/// Période du journal (s).
pub const PERIODE_S: f64 = 60.0;
/// Une image plus longue que ce temps (s) est comptée comme lente (moins de 20 images par seconde).
pub const IMAGE_LENTE_S: f32 = 0.050;
/// Début du nom des fichiers, dans `%LOCALAPPDATA%\MCF-Engine` : `sante-editeur-AAAA-MM-JJ-HHMMSS.csv`.
const PREFIXE: &str = "sante-editeur-";
/// Fin du nom des fichiers.
const SUFFIXE: &str = ".csv";
/// Nombre de fichiers gardés (le fichier de la session en cours compris).
pub const FICHIERS_GARDES: usize = 10;

/// En-tête du fichier : une colonne par champ de [`Mesure`], dans l'ordre de [`Mesure::ligne`].
const EN_TETE: &str = "minutes;images;image_moy_ms;image_max_ms;images_lentes;entites;maillages;materiaux;\
images_gpu;gltf;scenes;clips;graphes;memoire_processus_gio;memoire_systeme_pct;hist_passe;hist_futur;hist_mio;\
hist_copies_reseau;hist_copies_vegetation;hist_copies_manifeste;hist_copies_calques;scenes_hist_etapes;\
scenes_hist_mio";

pub struct SantePlugin;

impl Plugin for SantePlugin {
    fn build(&self, app: &mut App) {
        // Mémoire du processus : rien sans la fonctionnalité `sysinfo_plugin` de Bevy (colonnes vides).
        if !app.is_plugin_added::<SystemInformationDiagnosticsPlugin>() {
            app.add_plugins(SystemInformationDiagnosticsPlugin);
        }
        app.init_resource::<Sante>().add_systems(Last, journaliser);
    }
}

/// Temps d'image accumulés sur la période en cours, fichier ouvert.
#[derive(Resource, Default)]
struct Sante {
    /// Temps réel (s) de la prochaine ligne ; `None` avant la première image.
    prochaine_s: Option<f64>,
    images: u32,
    somme_s: f64,
    max_s: f32,
    lentes: u32,
    /// Fichier du journal ; `None` si la création a échoué (le journal `info` reste).
    fichier: Option<std::fs::File>,
    /// La création du fichier a déjà été tentée.
    fichier_tente: bool,
}

/// Une ligne du journal.
#[derive(Debug, Clone, Default, PartialEq)]
struct Mesure {
    minutes: f64,
    images: u32,
    image_moy_ms: f64,
    image_max_ms: f64,
    images_lentes: u32,
    entites: u32,
    maillages: usize,
    materiaux: usize,
    images_gpu: usize,
    gltf: usize,
    scenes: usize,
    clips: usize,
    graphes: usize,
    memoire_processus_gio: Option<f64>,
    memoire_systeme_pct: Option<f64>,
    historique: BilanHistorique,
    /// Onglet Scènes : instantanés d'annulation (passés + futurs) et octets estimés.
    scenes_hist: (usize, usize),
}

impl Mesure {
    /// Ligne du fichier CSV (voir [`EN_TETE`]). Mémoire non mesurée : colonne vide.
    fn ligne(&self) -> String {
        let option = |v: Option<f64>, decimales: usize| match v {
            Some(v) if v.is_finite() => format!("{v:.decimales$}"),
            _ => String::new(),
        };
        let h = &self.historique;
        format!(
            "{:.1};{};{:.2};{:.1};{};{};{};{};{};{};{};{};{};{};{};{};{};{:.1};{};{};{};{};{};{:.1}",
            self.minutes,
            self.images,
            self.image_moy_ms,
            self.image_max_ms,
            self.images_lentes,
            self.entites,
            self.maillages,
            self.materiaux,
            self.images_gpu,
            self.gltf,
            self.scenes,
            self.clips,
            self.graphes,
            option(self.memoire_processus_gio, 3),
            option(self.memoire_systeme_pct, 1),
            h.passe,
            h.futur,
            h.octets as f64 / (1024.0 * 1024.0),
            h.copies_reseau,
            h.copies_vegetation,
            h.copies_manifeste,
            h.copies_calques,
            self.scenes_hist.0,
            self.scenes_hist.1 as f64 / (1024.0 * 1024.0),
        )
    }
}

/// Nom du fichier d'une session lancée à `secondes` (UTC, depuis 1970) : `sante-editeur-AAAA-MM-JJ-HHMMSS.csv`.
fn nom_fichier(secondes: u64) -> String {
    // `horodatage` donne `AAAAMMJJ-HHMMSS`.
    let h = super::publication::horodatage(secondes);
    format!("{PREFIXE}{}-{}-{}{SUFFIXE}", &h[0..4], &h[4..6], &h[6..])
}

/// Le nom est celui d'un fichier de session (`sante-editeur-AAAA-MM-JJ-HHMMSS.csv`, chiffres seulement).
fn est_fichier_de_session(nom: &str) -> bool {
    let Some(date) = nom.strip_prefix(PREFIXE).and_then(|n| n.strip_suffix(SUFFIXE)) else {
        return false;
    };
    let octets = date.as_bytes();
    octets.len() == "AAAA-MM-JJ-HHMMSS".len()
        && octets.iter().enumerate().all(|(i, c)| match i {
            4 | 7 | 10 => *c == b'-',
            _ => c.is_ascii_digit(),
        })
}

/// Fichiers de session à supprimer pour qu'il en reste `garder - 1` avant la création du nouveau : les plus
/// anciens (le nom daté se trie comme la date). Les autres noms sont ignorés.
fn a_supprimer(noms: &[String], garder: usize) -> Vec<String> {
    let mut sessions: Vec<&String> = noms.iter().filter(|n| est_fichier_de_session(n)).collect();
    sessions.sort();
    let trop = sessions.len().saturating_sub(garder.saturating_sub(1));
    sessions.into_iter().take(trop).cloned().collect()
}

/// Supprime les anciens fichiers de session du dossier (voir [`a_supprimer`]). Une erreur est seulement signalée.
fn tourner(dossier: &std::path::Path) {
    let Ok(lecture) = std::fs::read_dir(dossier) else {
        return;
    };
    let noms: Vec<String> = lecture
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    for nom in a_supprimer(&noms, FICHIERS_GARDES) {
        if let Err(e) = std::fs::remove_file(dossier.join(&nom)) {
            warn!("Journal de santé : {nom} non supprimé ({e}).");
        }
    }
}

/// Crée le fichier de la session et son en-tête, après suppression des fichiers les plus anciens.
fn ouvrir() -> Option<std::fs::File> {
    let dossier = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("MCF-Engine");
    std::fs::create_dir_all(&dossier).ok()?;
    tourner(&dossier);
    let secondes = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let chemin = dossier.join(nom_fichier(secondes));
    // `create_new` : deux éditeurs lancés dans la même seconde n'écrivent pas dans le même fichier.
    let mut f = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(&chemin)
        .ok()?;
    writeln!(f, "{EN_TETE}").ok()?;
    info!("Journal de santé : {} (une ligne par minute)", chemin.display());
    Some(f)
}

#[allow(clippy::too_many_arguments)]
fn journaliser(
    mut sante: ResMut<Sante>,
    temps: Res<Time<Real>>,
    entites: &Entities,
    maillages: Res<Assets<Mesh>>,
    materiaux: Res<Assets<StandardMaterial>>,
    images: Res<Assets<Image>>,
    gltfs: Res<Assets<Gltf>>,
    scenes: Res<Assets<WorldAsset>>,
    clips: Res<Assets<AnimationClip>>,
    graphes: Res<Assets<AnimationGraph>>,
    projet: Res<Projet>,
    scenes_editeur: Option<Res<crate::scenes::Editeur>>,
    diagnostics: Res<DiagnosticsStore>,
) {
    let maintenant = temps.elapsed_secs_f64();
    let Some(prochaine) = sante.prochaine_s else {
        sante.prochaine_s = Some(maintenant + PERIODE_S);
        return;
    };
    let dt = temps.delta_secs();
    sante.images += 1;
    sante.somme_s += f64::from(dt);
    sante.max_s = sante.max_s.max(dt);
    sante.lentes += u32::from(dt > IMAGE_LENTE_S);
    if maintenant < prochaine {
        return;
    }
    let valeur = |chemin: &DiagnosticPath| diagnostics.get(chemin).and_then(|d| d.value());
    let mesure = Mesure {
        minutes: maintenant / 60.0,
        images: sante.images,
        image_moy_ms: sante.somme_s * 1000.0 / f64::from(sante.images.max(1)),
        image_max_ms: f64::from(sante.max_s) * 1000.0,
        images_lentes: sante.lentes,
        entites: entites.count_spawned(),
        maillages: maillages.len(),
        materiaux: materiaux.len(),
        images_gpu: images.len(),
        gltf: gltfs.len(),
        scenes: scenes.len(),
        clips: clips.len(),
        graphes: graphes.len(),
        memoire_processus_gio: valeur(&SystemInformationDiagnosticsPlugin::PROCESS_MEM_USAGE),
        memoire_systeme_pct: valeur(&SystemInformationDiagnosticsPlugin::SYSTEM_MEM_USAGE),
        historique: projet.carte.bilan_historique(),
        scenes_hist: scenes_editeur.map_or((0, 0), |e| {
            let (passe, futur, octets) = e.doc.bilan_historique();
            (passe + futur, octets)
        }),
    };
    let ligne = mesure.ligne();
    info!("Santé : {ligne}");
    if !sante.fichier_tente {
        sante.fichier_tente = true;
        sante.fichier = ouvrir();
    }
    if let Some(f) = sante.fichier.as_mut()
        && writeln!(f, "{ligne}").and_then(|()| f.flush()).is_err()
    {
        warn!("Journal de santé : écriture impossible, fichier abandonné.");
        sante.fichier = None;
    }
    sante.prochaine_s = Some(maintenant + PERIODE_S);
    sante.images = 0;
    sante.somme_s = 0.0;
    sante.max_s = 0.0;
    sante.lentes = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_colonne_par_champ() {
        let m = Mesure {
            minutes: 61.04,
            images: 3600,
            image_moy_ms: 16.666,
            image_max_ms: 120.0,
            images_lentes: 2,
            entites: 12_000,
            memoire_processus_gio: Some(2.5),
            memoire_systeme_pct: None,
            historique: BilanHistorique {
                passe: 300,
                octets: 3 * 1024 * 1024,
                copies_reseau: 40,
                ..Default::default()
            },
            ..Default::default()
        };
        let ligne = m.ligne();
        assert_eq!(ligne.split(';').count(), EN_TETE.split(';').count(), "{ligne}");
        assert!(ligne.starts_with("61.0;3600;16.67;120.0;2;12000;"), "{ligne}");
        assert!(
            ligne.contains(";2.500;;300;0;3.0;40;"),
            "mémoire système vide : {ligne}"
        );
    }

    #[test]
    fn memoire_non_finie_vide() {
        let m = Mesure {
            memoire_processus_gio: Some(f64::NAN),
            ..Default::default()
        };
        let colonnes: Vec<_> = m.ligne().split(';').map(str::to_owned).collect();
        assert_eq!(colonnes[13], "");
    }

    #[test]
    fn nom_date_par_session() {
        // 2026-12-13 03:05:09 UTC.
        let nom = nom_fichier(1_797_131_109);
        assert_eq!(nom, "sante-editeur-2026-12-13-030509.csv");
        assert!(est_fichier_de_session(&nom));
    }

    #[test]
    fn noms_etrangers_ignores() {
        for nom in [
            "sante-editeur.csv",
            "sante-editeur-2026-12-13.csv",
            "sante-editeur-2026-12-13-03050x.csv",
            "sante-editeur-2026_12-13-030509.csv",
            "autre-2026-12-13-030509.csv",
            "sante-editeur-2026-12-13-030509.csv.bak",
        ] {
            assert!(!est_fichier_de_session(nom), "{nom}");
        }
    }

    #[test]
    fn garde_les_dix_derniers() {
        // 12 sessions dans le désordre + 2 fichiers étrangers.
        let mut noms: Vec<String> = (1..=12)
            .rev()
            .map(|j| format!("sante-editeur-2026-12-{j:02}-120000.csv"))
            .collect();
        noms.push("sante-editeur.csv".into());
        noms.push("notes.txt".into());
        let sup = a_supprimer(&noms, FICHIERS_GARDES);
        // 12 présents, 9 restent avant le nouveau : 3 supprimés, les plus anciens.
        assert_eq!(
            sup,
            [
                "sante-editeur-2026-12-01-120000.csv",
                "sante-editeur-2026-12-02-120000.csv",
                "sante-editeur-2026-12-03-120000.csv",
            ]
        );
        // Avec le nouveau fichier : 10 au total.
        assert_eq!(12 - sup.len() + 1, FICHIERS_GARDES);
    }

    #[test]
    fn rien_a_supprimer_sous_la_limite() {
        let noms: Vec<String> = (1..=9)
            .map(|j| format!("sante-editeur-2026-12-{j:02}-120000.csv"))
            .collect();
        assert!(a_supprimer(&noms, FICHIERS_GARDES).is_empty());
        assert!(a_supprimer(&[], FICHIERS_GARDES).is_empty());
    }
}
