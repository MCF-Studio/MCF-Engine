//! Discord Rich Presence de l'éditeur (E6 point 6) : Discord montre « MCF Engine », le nom de la carte ouverte et le
//! temps passé depuis le lancement.
//!
//! Protocole IPC local de Discord, écrit ici (aucune dépendance de plus ; la crate `discord-rich-presence` tire
//! `uuid` 0.8 en doublon de `uuid` 1) : tuyau nommé `\\.\pipe\discord-ipc-N` sous Windows (socket Unix
//! `$XDG_RUNTIME_DIR/discord-ipc-N` ailleurs), N de 0 à 9. Trame = code (u32 LE), longueur (u32 LE), JSON. Poignée de
//! main (code 0 : `{"v":1,"client_id":…}`), puis `SET_ACTIVITY` (code 1). Fermer le tuyau efface la présence.
//!
//! Données envoyées : le nom de la carte (identifiant sûr du manifeste, `nom_sur`), l'heure de lancement et le PID
//! (demandé par Discord pour lier la présence au processus). Aucun chemin, aucun nom de fichier, aucune autre donnée
//! du PC. Tout l'échange vit dans un fil à part : Discord fermé, absent ou bloqué ne ralentit jamais l'éditeur ;
//! nouvelle tentative toutes les [`ATTENTE_RECONNEXION`]. Réglage : case « Discord » des options d'affichage
//! (activé par défaut). Sans [`ID_APPLICATION`], le module ne démarre pas.

use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy::prelude::*;

use super::Projet;
use super::affichage::Affichage;

/// Identifiant public de l'application Discord « MCF Engine » (portail des développeurs Discord). Pas un secret.
/// `None` tant qu'Aroun ne l'a pas créée : le module reste éteint.
pub const ID_APPLICATION: Option<&str> = None;
/// Attente entre deux tentatives de connexion à Discord.
const ATTENTE_RECONNEXION: Duration = Duration::from_secs(15);
/// Taille maximale d'une réponse de Discord lue (octets) : au-delà, connexion fermée.
const REPONSE_MAX: u32 = 64 * 1024;

/// Présence voulue : `None` = rien (réglage coupé).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Voulu {
    carte: String,
}

/// Canal vers le fil Discord.
#[derive(Resource)]
struct Lien {
    envoi: Sender<Option<Voulu>>,
}

pub struct DiscordPlugin;

impl Plugin for DiscordPlugin {
    fn build(&self, app: &mut App) {
        let Some(id) = ID_APPLICATION else {
            return;
        };
        let (envoi, reception) = channel();
        let debut = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let lance = std::thread::Builder::new()
            .name("discord".into())
            .spawn(move || fil(id, debut, &reception));
        if let Err(e) = lance {
            warn!("Discord : fil non lancé ({e})");
            return;
        }
        app.insert_resource(Lien { envoi }).add_systems(Update, suivre);
    }
}

/// Envoie au fil la présence voulue, seulement quand elle change.
fn suivre(
    lien: Res<Lien>,
    projet: Res<Projet>,
    affichage: Res<Affichage>,
    mut avant: Local<Option<Option<Voulu>>>,
) {
    let voulu = affichage.discord.then(|| Voulu {
        carte: projet.carte.manifeste.nom.clone(),
    });
    if avant.as_ref() != Some(&voulu) {
        // Fil arrêté : rien à faire (l'éditeur continue).
        let _ = lien.envoi.send(voulu.clone());
        *avant = Some(voulu);
    }
}

/// Boucle du fil : garde la connexion, la refait après un échec, envoie la présence voulue.
fn fil(id: &str, debut: u64, reception: &Receiver<Option<Voulu>>) {
    let mut voulu: Option<Voulu> = None;
    let mut connexion: Option<Box<dyn Flux>> = None;
    let mut envoye: Option<Voulu> = None;
    let mut essai: Option<Instant> = None;
    let mut nonce: u64 = 0;
    loop {
        match reception.recv_timeout(Duration::from_secs(1)) {
            Ok(v) => voulu = v,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let Some(v) = &voulu else {
            // Réglage coupé : fermer le tuyau efface la présence.
            connexion = None;
            envoye = None;
            continue;
        };
        if connexion.is_none() {
            if essai.is_some_and(|t| t.elapsed() < ATTENTE_RECONNEXION) {
                continue;
            }
            essai = Some(Instant::now());
            connexion = connecter(id);
            envoye = None;
        }
        if let Some(c) = connexion.as_mut()
            && envoye.as_ref() != Some(v)
        {
            nonce += 1;
            match envoyer_activite(c, &v.carte, debut, std::process::id(), nonce) {
                Ok(()) => envoye = Some(v.clone()),
                Err(_) => {
                    // Discord fermé entre-temps : nouvelle tentative plus tard.
                    connexion = None;
                    envoye = None;
                }
            }
        }
    }
}

trait Flux: Read + Write + Send {}
impl<T: Read + Write + Send> Flux for T {}

/// Première instance de Discord qui accepte la poignée de main, sinon `None` (Discord fermé ou absent).
fn connecter(id: &str) -> Option<Box<dyn Flux>> {
    (0..10).find_map(|n| {
        let mut f = ouvrir(n)?;
        poignee_de_main(&mut f, id).ok()?;
        Some(f)
    })
}

#[cfg(windows)]
fn ouvrir(n: u32) -> Option<Box<dyn Flux>> {
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!(r"\\?\pipe\discord-ipc-{n}"))
        .ok()?;
    Some(Box::new(f))
}

#[cfg(unix)]
fn ouvrir(n: u32) -> Option<Box<dyn Flux>> {
    let base = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .find_map(std::env::var_os)
        .map_or_else(|| std::path::PathBuf::from("/tmp"), std::path::PathBuf::from);
    let s = std::os::unix::net::UnixStream::connect(base.join(format!("discord-ipc-{n}"))).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    Some(Box::new(s))
}

#[cfg(not(any(windows, unix)))]
fn ouvrir(_: u32) -> Option<Box<dyn Flux>> {
    None
}

/// Trame IPC : code, longueur, JSON.
fn trame(code: u32, json: &serde_json::Value) -> Vec<u8> {
    let corps = json.to_string().into_bytes();
    let mut t = Vec::with_capacity(8 + corps.len());
    t.extend_from_slice(&code.to_le_bytes());
    t.extend_from_slice(&(corps.len() as u32).to_le_bytes());
    t.extend_from_slice(&corps);
    t
}

/// Lit une trame de réponse et rend son code. Réponse plus grande que [`REPONSE_MAX`] ou code de fermeture (2) :
/// erreur.
fn lire_trame(f: &mut impl Read) -> std::io::Result<u32> {
    let mut entete = [0u8; 8];
    f.read_exact(&mut entete)?;
    let code = u32::from_le_bytes([entete[0], entete[1], entete[2], entete[3]]);
    let longueur = u32::from_le_bytes([entete[4], entete[5], entete[6], entete[7]]);
    if longueur > REPONSE_MAX {
        return Err(std::io::Error::other("réponse de Discord trop grande"));
    }
    std::io::copy(&mut f.take(u64::from(longueur)), &mut std::io::sink())?;
    if code == 2 {
        return Err(std::io::Error::other("Discord a fermé la connexion"));
    }
    Ok(code)
}

fn poignee_de_main(f: &mut impl Flux, id: &str) -> std::io::Result<()> {
    f.write_all(&trame(0, &serde_json::json!({ "v": 1, "client_id": id })))?;
    f.flush()?;
    lire_trame(f).map(|_| ())
}

/// Corps de `SET_ACTIVITY` : nom de la carte et heure de lancement, rien d'autre.
fn activite(carte: &str, debut: u64, pid: u32, nonce: u64) -> serde_json::Value {
    serde_json::json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": {
                "details": format!("Carte : {carte}"),
                "timestamps": { "start": debut },
            },
        },
        "nonce": nonce.to_string(),
    })
}

fn envoyer_activite(f: &mut impl Flux, carte: &str, debut: u64, pid: u32, nonce: u64) -> std::io::Result<()> {
    f.write_all(&trame(1, &activite(carte, debut, pid, nonce)))?;
    f.flush()?;
    lire_trame(f).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Faux Discord : réponses écrites d'avance, envois gardés.
    struct Faux {
        reponses: Cursor<Vec<u8>>,
        envois: Vec<u8>,
    }

    impl Read for Faux {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.reponses.read(b)
        }
    }

    impl Write for Faux {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.envois.write(b)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn faux(reponses: &[(u32, &str)]) -> Faux {
        let mut r = Vec::new();
        for (code, json) in reponses {
            r.extend_from_slice(&code.to_le_bytes());
            r.extend_from_slice(&(json.len() as u32).to_le_bytes());
            r.extend_from_slice(json.as_bytes());
        }
        Faux {
            reponses: Cursor::new(r),
            envois: Vec::new(),
        }
    }

    /// Trames envoyées, décodées.
    fn trames(mut o: &[u8]) -> Vec<(u32, serde_json::Value)> {
        let mut v = Vec::new();
        while o.len() >= 8 {
            let code = u32::from_le_bytes([o[0], o[1], o[2], o[3]]);
            let n = u32::from_le_bytes([o[4], o[5], o[6], o[7]]) as usize;
            let json = serde_json::from_slice(&o[8..8 + n]).expect("json");
            v.push((code, json));
            o = &o[8 + n..];
        }
        assert!(o.is_empty());
        v
    }

    #[test]
    fn poignee_de_main_puis_activite_sans_chemin() {
        let mut f = faux(&[(1, r#"{"evt":"READY"}"#), (1, r#"{"cmd":"SET_ACTIVITY"}"#)]);
        poignee_de_main(&mut f, "123").expect("poignée");
        envoyer_activite(&mut f, "ma_carte", 1_700_000_000, 42, 1).expect("activité");
        let t = trames(&f.envois);
        assert_eq!(t[0], (0, serde_json::json!({ "v": 1, "client_id": "123" })));
        assert_eq!(t[1].0, 1);
        assert_eq!(t[1].1["args"]["activity"]["details"], "Carte : ma_carte");
        assert_eq!(t[1].1["args"]["activity"]["timestamps"]["start"], 1_700_000_000);
        assert_eq!(t[1].1["args"]["pid"], 42);
        // Seuls champs de l'activité : le texte et l'heure de début (aucun chemin, aucune donnée du PC).
        let activite = t[1].1["args"]["activity"].as_object().expect("objet");
        assert_eq!(activite.len(), 2);
        let texte = t[1].1.to_string();
        assert!(!texte.contains('\\') && !texte.contains(":/"), "{texte}");
    }

    #[test]
    fn reponses_refusees_fermeture_et_trop_grande() {
        let mut f = faux(&[(2, r#"{"code":4000}"#)]);
        assert!(poignee_de_main(&mut f, "1").is_err());
        let mut r = Vec::new();
        r.extend_from_slice(&1u32.to_le_bytes());
        r.extend_from_slice(&(REPONSE_MAX + 1).to_le_bytes());
        let mut f = Faux {
            reponses: Cursor::new(r),
            envois: Vec::new(),
        };
        assert!(poignee_de_main(&mut f, "1").is_err());
        // Discord muet (fin du flux) : erreur, pas d'attente sans fin.
        let mut f = faux(&[]);
        assert!(poignee_de_main(&mut f, "1").is_err());
    }
}
