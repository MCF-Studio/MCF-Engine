//! Temps locaux cumulés, indépendants du rendu et des fichiers de projet.
//! Les écritures sont faites par un seul worker avec une file bornée.

use std::{
    fs::{self, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Catégorie comptabilisée pour cette application (jamais le serveur).
#[derive(Clone, Copy)]
pub enum Usage {
    /// Application d'édition ouverte, aperçu compris.
    Editeur,
    /// Client du jeu ouvert.
    Jeu,
}

/// Durées cumulées du profil local, en secondes.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Totaux {
    version: u32,
    /// Temps d'utilisation de l'éditeur.
    pub editeur_secondes: u64,
    /// Temps d'utilisation du client du jeu.
    pub jeu_secondes: u64,
}

impl Default for Totaux {
    fn default() -> Self {
        Self {
            version: 1,
            editeur_secondes: 0,
            jeu_secondes: 0,
        }
    }
}

impl Totaux {
    fn ajouter(&mut self, usage: Usage, secondes: u64) {
        let compteur = match usage {
            Usage::Editeur => &mut self.editeur_secondes,
            Usage::Jeu => &mut self.jeu_secondes,
        };
        *compteur = compteur.saturating_add(secondes);
    }
}

fn lire(chemin: &Path) -> io::Result<Totaux> {
    let lecture = fs::File::open(chemin).and_then(|f| {
        let mut octets = Vec::new();
        f.take(4097).read_to_end(&mut octets)?;
        Ok(octets)
    });
    match lecture {
        Ok(octets) if octets.len() <= 4096 => {
            let totaux: Totaux = serde_json::from_slice(&octets).map_err(io::Error::other)?;
            if totaux.version != 1 {
                return Err(io::Error::other("version du compteur inconnue"));
            }
            Ok(totaux)
        }
        Ok(_) => Err(io::Error::other("fichier de compteur trop volumineux")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Totaux::default()),
        Err(e) => Err(e),
    }
}

// Le verrou porte sur un fichier distinct : le JSON est remplacé atomiquement.
// try_lock évite toute attente non bornée si une autre instance sauvegarde.
fn enregistrer(chemin: &Path, usage: Usage, secondes: u64) -> io::Result<Totaux> {
    let parent = chemin
        .parent()
        .ok_or_else(|| io::Error::other("dossier absent"))?;
    fs::create_dir_all(parent)?;
    let verrou = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(chemin.with_extension("lock"))?;
    for essai in 0..4 {
        match verrou.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) if essai < 3 => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(io::Error::other(e)),
        }
    }
    let mut totaux = lire(chemin)?;
    totaux.ajouter(usage, secondes);
    let octets = serde_json::to_vec_pretty(&totaux).map_err(io::Error::other)?;
    mcf_map::write_atomic(chemin, &octets)?;
    Ok(totaux)
}

/// Dossier utilisateur commun à l'éditeur et au client, hors du dépôt.
pub fn chemin_compteur() -> Option<PathBuf> {
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        return Some(PathBuf::from(base).join("MCF-Engine/utilisation.json"));
    }
    if let Some(base) = std::env::var_os("XDG_DATA_HOME") {
        return Some(PathBuf::from(base).join("MCF-Engine/utilisation.json"));
    }
    std::env::var_os("HOME").map(|base| PathBuf::from(base).join(".local/share/MCF-Engine/utilisation.json"))
}

struct EtatDisque {
    totaux: Totaux,
    session_sauvee: u64,
    erreur: Option<String>,
}

/// Variable consultable via `Res<TempsUtilisation>` dans les systèmes Bevy.
#[derive(Resource)]
pub struct TempsUtilisation {
    usage: Usage,
    debut: Instant,
    dernier_envoi: u64,
    disque: Arc<Mutex<EtatDisque>>,
    envoi: Option<mpsc::SyncSender<u64>>,
    worker: Option<JoinHandle<()>>,
}

impl TempsUtilisation {
    fn ouvrir(usage: Usage, chemin: Option<PathBuf>) -> Self {
        let initial = chemin
            .as_deref()
            .map(lire)
            .unwrap_or_else(|| Err(io::Error::other("dossier utilisateur introuvable")));
        let disque = Arc::new(Mutex::new(EtatDisque {
            totaux: initial.as_ref().copied().unwrap_or_default(),
            session_sauvee: 0,
            erreur: initial.err().map(|e| e.to_string()),
        }));
        let (envoi, reception) = mpsc::sync_channel::<u64>(1);
        let partage = Arc::clone(&disque);
        let worker = thread::spawn(move || {
            let mut sauve = 0;
            while let Ok(session) = reception.recv() {
                let resultat = chemin
                    .as_deref()
                    .ok_or_else(|| io::Error::other("dossier utilisateur introuvable"))
                    .and_then(|p| enregistrer(p, usage, session.saturating_sub(sauve)));
                if let Err(e) = &resultat {
                    eprintln!("Compteur d’utilisation non enregistré : {e}");
                }
                if let Ok(mut etat) = partage.lock() {
                    match resultat {
                        Ok(totaux) => {
                            sauve = session;
                            etat.totaux = totaux;
                            etat.session_sauvee = session;
                            etat.erreur = None;
                        }
                        Err(e) => {
                            etat.erreur = Some(e.to_string());
                        }
                    }
                }
            }
        });
        Self {
            usage,
            debut: Instant::now(),
            dernier_envoi: 0,
            disque,
            envoi: Some(envoi),
            worker: Some(worker),
        }
    }

    /// Temps écoulé depuis le lancement, arrière-plan compris.
    pub fn session(&self) -> Duration {
        self.debut.elapsed()
    }

    /// Totaux persistants augmentés de la partie non encore sauvegardée de cette session.
    pub fn totaux(&self) -> Totaux {
        let Ok(etat) = self.disque.lock() else {
            return Totaux::default();
        };
        let mut totaux = etat.totaux;
        totaux.ajouter(
            self.usage,
            self.session().as_secs().saturating_sub(etat.session_sauvee),
        );
        totaux
    }

    /// Dernière erreur de sauvegarde ; le fichier invalide est conservé intact.
    pub fn erreur(&self) -> Option<String> {
        self.disque.lock().ok().and_then(|e| e.erreur.clone())
    }
}

impl Drop for TempsUtilisation {
    fn drop(&mut self) {
        if let Some(envoi) = self.envoi.take() {
            let _ = envoi.send(self.session().as_secs());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Installe explicitement le compteur dans l'éditeur ou le jeu ; aucun comptage serveur/benchmark.
pub struct TempsUtilisationPlugin(pub Usage);

impl Plugin for TempsUtilisationPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(TempsUtilisation::ouvrir(self.0, chemin_compteur()))
            .add_systems(Last, sauvegarder);
    }
}

fn sauvegarder(mut compteur: ResMut<TempsUtilisation>) {
    let secondes = compteur.session().as_secs();
    if secondes.saturating_sub(compteur.dernier_envoi) >= 30
        && compteur
            .envoi
            .as_ref()
            .is_some_and(|e| e.try_send(secondes).is_ok())
    {
        compteur.dernier_envoi = secondes;
    }
}

/// Format lisible, sans remise à zéro après 24 heures.
pub fn duree_lisible(secondes: u64) -> String {
    format!(
        "{} h {:02} min {:02} s",
        secondes / 3600,
        secondes / 60 % 60,
        secondes % 60
    )
}

/// Consultation rapide par `--temps`, sans ouvrir de fenêtre ni compter une session.
pub fn afficher_totaux() -> io::Result<()> {
    let chemin = chemin_compteur().ok_or_else(|| io::Error::other("dossier utilisateur introuvable"))?;
    let totaux = lire(&chemin)?;
    println!("Éditeur : {}", duree_lisible(totaux.editeur_secondes));
    println!("Jeu : {}", duree_lisible(totaux.jeu_secondes));
    println!("Compteurs locaux : {}", chemin.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistance_categories_et_corruption() {
        let dossier = std::env::temp_dir().join(format!("mcf-temps-{}", std::process::id()));
        fs::create_dir_all(&dossier).expect("dossier temporaire");
        let chemin = dossier.join("utilisation.json");
        let _ = fs::remove_file(&chemin);
        enregistrer(&chemin, Usage::Editeur, 65).expect("éditeur");
        enregistrer(&chemin, Usage::Jeu, 42).expect("jeu");
        let t = enregistrer(&chemin, Usage::Editeur, 10).expect("reprise");
        assert_eq!((t.editeur_secondes, t.jeu_secondes), (75, 42));
        let verrou = OpenOptions::new()
            .write(true)
            .open(chemin.with_extension("lock"))
            .expect("verrou");
        verrou.lock().expect("verrou exclusif");
        assert!(enregistrer(&chemin, Usage::Jeu, 50).is_err());
        drop(verrou);
        assert_eq!(lire(&chemin).expect("lecture après conflit").jeu_secondes, 42);
        fs::write(
            &chemin,
            br#"{"version":2,"editeur_secondes":75,"jeu_secondes":42}"#,
        )
        .expect("version future");
        assert!(enregistrer(&chemin, Usage::Jeu, 10).is_err());
        fs::write(&chemin, b"corrompu").expect("corruption");
        assert!(enregistrer(&chemin, Usage::Jeu, 10).is_err());
        assert_eq!(fs::read(&chemin).expect("lecture"), b"corrompu");
        fs::remove_dir_all(dossier).expect("nettoyage");
    }

    #[test]
    fn fermeture_sauvegarde_une_seule_fois_la_session() {
        let dossier = std::env::temp_dir().join(format!("mcf-session-{}", std::process::id()));
        let chemin = dossier.join("utilisation.json");
        let _ = fs::remove_file(&chemin);
        let mut compteur = TempsUtilisation::ouvrir(Usage::Jeu, Some(chemin.clone()));
        compteur.debut = Instant::now() - Duration::from_secs(125);
        compteur
            .envoi
            .as_ref()
            .expect("worker")
            .send(60)
            .expect("checkpoint");
        drop(compteur);
        assert_eq!(lire(&chemin).expect("lecture").jeu_secondes, 125);
        assert_eq!(duree_lisible(90061), "25 h 01 min 01 s");
        fs::remove_dir_all(dossier).expect("nettoyage");
    }
}
