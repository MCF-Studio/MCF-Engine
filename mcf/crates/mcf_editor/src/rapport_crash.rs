//! Rapport de crash de l'éditeur (consigne C-2026-12-18-E6, point 1).
//!
//! Le 18/12, l'éditeur d'Aroun s'est fermé plusieurs fois sans aucune trace : Bevy 0.20 quitte l'application sur
//! toute erreur de rendu (mémoire GPU épuisée, périphérique perdu) par `AppExit::error()`, sans panique
//! (`bevy_render::error_handler`, `RenderErrorHandler` par défaut). Ce module écrit un rapport daté dans deux cas :
//! - une **panique** (crochet `std::panic::set_hook`, le crochet précédent est appelé ensuite) : message, lieu, fil
//!   d'exécution, pile (`Backtrace::force_capture`) ;
//! - une **erreur de rendu** ([`RenderErrorHandler`] propre) : type et description de l'erreur wgpu, puis le même
//!   comportement que Bevy (fermeture propre, rendu arrêté).
//!
//! Chaque rapport contient aussi la version et les [`LIGNES_GARDEES`] dernières lignes du journal (niveau `info` et
//! plus, couche [`couche_journal`] ajoutée au `LogPlugin`) : c'est la « dernière action » avant le crash.
//!
//! Fichier : `crash-editeur-AAAA-MM-JJ-HHMMSS.txt` (heure UTC) à côté de l'exe ; si ce dossier refuse l'écriture,
//! `%LOCALAPPDATA%\MCF-Engine`. Seuls les [`RAPPORTS_GARDES`] rapports les plus récents restent.

use std::{
    collections::VecDeque,
    fmt::Write as _,
    io::Write as _,
    path::{Path, PathBuf},
    sync::Mutex,
};

use bevy::{
    log::{
        BoxedLayer,
        tracing::{self, Subscriber, field::Field},
        tracing_subscriber::{Layer, field::Visit, layer::Context},
    },
    prelude::*,
    render::error_handler::{RenderError, RenderErrorHandler, RenderErrorPolicy},
};

/// Lignes du journal recopiées dans le rapport.
pub const LIGNES_GARDEES: usize = 200;
/// Rapports gardés dans un dossier (le nouveau compris).
pub const RAPPORTS_GARDES: usize = 20;
/// Longueur maximale d'une ligne du journal gardée (octets) : un message énorme ne remplit pas la mémoire.
const LONGUEUR_MAX_LIGNE: usize = 600;
const PREFIXE: &str = "crash-editeur-";
const SUFFIXE: &str = ".txt";

/// Dernières lignes du journal, toutes sources confondues (fils de rendu compris).
static JOURNAL: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// Ajoute une ligne au tampon borné du journal.
fn garder_ligne(journal: &mut VecDeque<String>, mut ligne: String) {
    if ligne.len() > LONGUEUR_MAX_LIGNE {
        let mut fin = LONGUEUR_MAX_LIGNE;
        while !ligne.is_char_boundary(fin) {
            fin -= 1;
        }
        ligne.truncate(fin);
        ligne.push('…');
    }
    if journal.len() >= LIGNES_GARDEES {
        journal.pop_front();
    }
    journal.push_back(ligne);
}

/// Copie des dernières lignes du journal (vide si le verrou est empoisonné : un rapport partiel vaut mieux qu'aucun).
fn lignes_du_journal() -> Vec<String> {
    match JOURNAL.lock() {
        Ok(j) => j.iter().cloned().collect(),
        Err(e) => e.into_inner().iter().cloned().collect(),
    }
}

/// Couche `tracing` qui garde les dernières lignes du journal en mémoire.
struct CoucheJournal;

/// Lit le message et les champs d'un événement.
#[derive(Default)]
struct Lecteur(String);

impl Visit for Lecteur {
    fn record_debug(&mut self, champ: &Field, valeur: &dyn std::fmt::Debug) {
        if champ.name() == "message" {
            let _ = write!(self.0, "{valeur:?}");
        } else {
            let _ = write!(self.0, " {}={valeur:?}", champ.name());
        }
    }
    fn record_str(&mut self, champ: &Field, valeur: &str) {
        if champ.name() == "message" {
            self.0.push_str(valeur);
        } else {
            let _ = write!(self.0, " {}={valeur}", champ.name());
        }
    }
}

impl<S: Subscriber> Layer<S> for CoucheJournal {
    fn on_event(&self, evenement: &tracing::Event<'_>, _: Context<'_, S>) {
        let meta = evenement.metadata();
        if *meta.level() > tracing::Level::INFO {
            return;
        }
        let mut lecteur = Lecteur::default();
        evenement.record(&mut lecteur);
        let secondes = maintenant_s();
        let ligne = format!(
            "{} {:5} {}: {}",
            heure(secondes),
            meta.level(),
            meta.target(),
            lecteur.0
        );
        let mut journal = JOURNAL.lock().unwrap_or_else(|e| e.into_inner());
        garder_ligne(&mut journal, ligne);
    }
}

/// À donner à `LogPlugin::custom_layer`.
pub fn couche_journal(_: &mut App) -> Option<BoxedLayer> {
    Some(Box::new(CoucheJournal))
}

/// Pose le crochet de panique (avant la création de l'application). Le crochet précédent (message dans la
/// console) est appelé après l'écriture du rapport.
pub fn installer_crochet() {
    let precedent = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let lieu = info.location().map_or_else(
            || "inconnu".to_owned(),
            |l| format!("{}:{}:{}", l.file(), l.line(), l.column()),
        );
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(message non textuel)".to_owned());
        let fil = std::thread::current().name().unwrap_or("sans nom").to_owned();
        let pile = std::backtrace::Backtrace::force_capture();
        let corps = format!("Panique\nMessage : {message}\nLieu : {lieu}\nFil : {fil}\n\nPile :\n{pile}");
        ecrire_rapport(&corps);
        precedent(info);
    }));
}

/// Gestionnaire des erreurs de rendu : rapport, puis comportement de Bevy (fermeture, rendu arrêté). Ignorer
/// l'erreur ferait clignoter l'écran sans fin (mémoire GPU toujours pleine).
pub fn gestionnaire_rendu() -> RenderErrorHandler {
    RenderErrorHandler(|erreur, monde, _| {
        ecrire_rapport(&corps_erreur_rendu(erreur));
        error!(
            "Fermeture de l'éditeur : erreur de rendu {:?} (rapport de crash écrit).",
            erreur.ty
        );
        monde.write_message(AppExit::error());
        RenderErrorPolicy::StopRendering
    })
}

fn corps_erreur_rendu(erreur: &RenderError) -> String {
    let aide = match erreur.ty {
        bevy::render::error_handler::ErrorType::OutOfMemory => {
            "\nCause probable : mémoire de la carte graphique pleine (textures, vignettes, maillages).\n"
        }
        bevy::render::error_handler::ErrorType::DeviceLost => {
            "\nCause probable : pilote graphique réinitialisé (mémoire GPU pleine, plantage du pilote ou de dwm.exe).\n"
        }
        _ => "",
    };
    format!(
        "Erreur de rendu (wgpu)\nType : {:?}\nDescription : {}\n{aide}",
        erreur.ty,
        if erreur.description.is_empty() {
            "(vide)"
        } else {
            &erreur.description
        }
    )
}

/// Écrit un rapport ; ne panique jamais (appelé depuis le crochet de panique).
fn ecrire_rapport(corps: &str) {
    let secondes = maintenant_s();
    let texte = texte_rapport(corps, secondes, &lignes_du_journal());
    let nom = nom_fichier(secondes);
    let dossiers = [
        std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(Path::to_path_buf)),
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("MCF-Engine")),
    ];
    for dossier in dossiers.into_iter().flatten() {
        if let Some(chemin) = ecrire_dans(&dossier, &nom, &texte) {
            eprintln!("Rapport de crash : {}", chemin.display());
            return;
        }
    }
    eprintln!("Rapport de crash non écrit (aucun dossier accessible) :\n{texte}");
}

fn ecrire_dans(dossier: &Path, nom: &str, texte: &str) -> Option<PathBuf> {
    std::fs::create_dir_all(dossier).ok()?;
    let chemin = dossier.join(nom);
    // `create_new` : deux crashs dans la même seconde ne s'écrasent pas (le second va dans le dossier suivant).
    let mut f = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(&chemin)
        .ok()?;
    f.write_all(texte.as_bytes()).ok()?;
    f.sync_all().ok()?;
    tourner(dossier);
    Some(chemin)
}

/// Supprime les rapports les plus anciens au-delà de [`RAPPORTS_GARDES`].
fn tourner(dossier: &Path) {
    let Ok(lecture) = std::fs::read_dir(dossier) else {
        return;
    };
    let noms: Vec<String> = lecture
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    for nom in a_supprimer(&noms, RAPPORTS_GARDES) {
        let _ = std::fs::remove_file(dossier.join(nom));
    }
}

/// Rapports à supprimer pour qu'il en reste `garder` : les plus anciens (le nom daté se trie comme la date).
fn a_supprimer(noms: &[String], garder: usize) -> Vec<String> {
    let mut rapports: Vec<&String> = noms.iter().filter(|n| est_rapport(n)).collect();
    rapports.sort();
    let trop = rapports.len().saturating_sub(garder);
    rapports.into_iter().take(trop).cloned().collect()
}

fn est_rapport(nom: &str) -> bool {
    let Some(date) = nom.strip_prefix(PREFIXE).and_then(|n| n.strip_suffix(SUFFIXE)) else {
        return false;
    };
    let o = date.as_bytes();
    o.len() == "AAAA-MM-JJ-HHMMSS".len()
        && o.iter().enumerate().all(|(i, c)| match i {
            4 | 7 | 10 => *c == b'-',
            _ => c.is_ascii_digit(),
        })
}

fn nom_fichier(secondes: u64) -> String {
    let h = crate::conception::publication::horodatage(secondes);
    format!("{PREFIXE}{}-{}-{}{SUFFIXE}", &h[0..4], &h[4..6], &h[6..])
}

fn texte_rapport(corps: &str, secondes: u64, journal: &[String]) -> String {
    let mut t = String::with_capacity(4096 + journal.len() * 120);
    let _ = writeln!(t, "MCF Engine — rapport de crash de l'éditeur");
    let _ = writeln!(
        t,
        "Date (UTC) : {}",
        crate::conception::publication::horodatage(secondes)
    );
    let _ = writeln!(
        t,
        "Version : {} (profil {})",
        env!("CARGO_PKG_VERSION"),
        if cfg!(debug_assertions) { "dev" } else { "release" }
    );
    if let Some(commit) = option_env!("MCF_COMMIT") {
        let _ = writeln!(t, "Commit : {commit}");
    }
    let _ = writeln!(t, "Système : {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let _ = writeln!(t, "\n{corps}");
    let _ = writeln!(
        t,
        "\nDernières lignes du journal ({}, la plus récente en bas) :",
        journal.len()
    );
    for l in journal {
        let _ = writeln!(t, "{l}");
    }
    t
}

fn maintenant_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `HH:MM:SS` UTC.
fn heure(secondes: u64) -> String {
    let s = secondes % 86_400;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_borne_et_lignes_coupees() {
        let mut j = VecDeque::new();
        for i in 0..(LIGNES_GARDEES + 50) {
            garder_ligne(&mut j, format!("ligne {i}"));
        }
        assert_eq!(j.len(), LIGNES_GARDEES);
        assert_eq!(j.front().expect("tampon plein"), "ligne 50");
        garder_ligne(&mut j, "é".repeat(LONGUEUR_MAX_LIGNE));
        let derniere = j.back().expect("tampon plein");
        assert!(derniere.len() <= LONGUEUR_MAX_LIGNE + '…'.len_utf8());
        assert!(derniere.ends_with('…'));
    }

    #[test]
    fn nom_et_tri_des_rapports() {
        // 2026-12-18 21:15:17 UTC.
        let nom = nom_fichier(1_797_628_517);
        assert!(est_rapport(&nom), "{nom}");
        assert!(!est_rapport("crash-editeur-../x.txt"));
        assert!(!est_rapport("sante-editeur-2026-12-18-211517.csv"));
        let noms: Vec<String> = (0..25)
            .map(|i| format!("crash-editeur-2026-12-18-2100{i:02}.txt"))
            .chain(["autre.txt".to_owned()])
            .collect();
        let sup = a_supprimer(&noms, RAPPORTS_GARDES);
        assert_eq!(sup.len(), 5);
        assert_eq!(sup[0], "crash-editeur-2026-12-18-210000.txt");
        assert!(!sup.contains(&"autre.txt".to_owned()));
    }

    #[test]
    fn rapport_contient_corps_version_et_journal() {
        let journal = vec!["21:15:16 INFO  mcf_editor: recherche « arbre »".to_owned()];
        let t = texte_rapport("Panique\nMessage : essai", 1_797_628_517, &journal);
        assert!(t.contains("Message : essai"));
        assert!(t.contains(env!("CARGO_PKG_VERSION")));
        assert!(t.contains("recherche « arbre »"));
        assert_eq!(heure(1_797_628_517), "21:15:17");
    }

    #[test]
    fn ecriture_dans_un_dossier_temporaire() {
        let dossier = std::env::temp_dir().join(format!("mcf-crash-essai-{}", std::process::id()));
        let chemin = ecrire_dans(&dossier, "crash-editeur-2026-12-18-211517.txt", "contenu")
            .expect("dossier temporaire inscriptible");
        assert_eq!(std::fs::read_to_string(&chemin).expect("rapport relu"), "contenu");
        // Même nom : refus (pas d'écrasement).
        assert!(ecrire_dans(&dossier, "crash-editeur-2026-12-18-211517.txt", "x").is_none());
        let _ = std::fs::remove_dir_all(&dossier);
    }
}
