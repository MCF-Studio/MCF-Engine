//! Jetons de connexion (E-25, spec `mcf/docs/reseau-jetons-connexion.md`).
//!
//! Le client ne reÃ§oit **jamais** la clÃ© privÃ©e du serveur. Il reÃ§oit un [`JetonConnexion`] opaque
//! (2048 octets, format netcode.io 1.02) Ã©mis par un [`EmetteurJetons`] qui tient la clÃ©, cÃ´tÃ© serveur :
//!
//! - la partie privÃ©e du jeton est chiffrÃ©e et authentifiÃ©e (XChaCha20-Poly1305) avec la clÃ© du serveur :
//!   sans la clÃ©, un jeton forgÃ© ou modifiÃ© est refusÃ© ;
//! - chaque jeton porte deux clÃ©s de session tirÃ©es au hasard : un joueur ne peut pas dÃ©chiffrer le trafic
//!   d'un autre ;
//! - le jeton expire vite ([`DUREE_JETON_PAR_DEFAUT_S`]) et dÃ©signe l'adresse publique du serveur : il est
//!   refusÃ© par un autre serveur ;
//! - chaque jeton a son propre identifiant de connexion, tirÃ© au hasard : le registre du serveur
//!   (`RegistreJetons`, feature `server`) refuse un jeton dÃ©jÃ  utilisÃ© une fois (rejeu).
//!
//! L'identitÃ© du joueur (p. ex. le `sub` du compte) voyage dans les donnÃ©es du jeton ([`EmetteurJetons::emettre`]),
//! lisibles seulement par le serveur ([`lire_donnees`] sur `TokenUserData`).

use core::fmt;
#[cfg(feature = "emetteur")]
use core::net::SocketAddr;

use lightyear::netcode::{CONNECT_TOKEN_BYTES, ConnectToken, USER_DATA_BYTES};

/// DurÃ©e de validitÃ© par dÃ©faut d'un jeton, en secondes : le temps de **commencer** la connexion. Une
/// partie en cours n'est pas limitÃ©e par cette durÃ©e.
pub const DUREE_JETON_PAR_DEFAUT_S: i32 = 30;

/// DurÃ©e de validitÃ© maximale acceptÃ©e par l'Ã©metteur, en secondes. Le registre anti-rejeu garde chaque
/// identifiant au moins aussi longtemps.
pub const DUREE_JETON_MAX_S: i32 = 300;

/// Octets de donnÃ©es du jeu au plus dans un jeton (256 octets netcode, moins 2 octets de longueur).
pub const DONNEES_MAX: usize = USER_DATA_BYTES - 2;

/// Erreur d'Ã©mission ou de lecture d'un jeton.
#[derive(Debug, thiserror::Error)]
pub enum ErreurJeton {
    /// Aucune adresse publique, ou plus de 32.
    #[error("adresses publiques du serveur : 1 Ã  32 attendues, {0} reÃ§ues")]
    Adresses(usize),
    /// DurÃ©e de validitÃ© hors de `1..=DUREE_JETON_MAX_S`.
    #[error("durÃ©e de validitÃ© invalide : {0} s (attendu 1 Ã  {DUREE_JETON_MAX_S})")]
    Duree(i32),
    /// DonnÃ©es du jeu trop longues.
    #[error("donnÃ©es du jeton trop longues : {0} octets (au plus {DONNEES_MAX})")]
    DonneesTropLongues(usize),
    /// ClÃ© nulle : refusÃ©e, c'est presque toujours une clÃ© oubliÃ©e dans la configuration.
    #[error("clÃ© du serveur nulle")]
    CleNulle,
    /// ClÃ© du serveur mal Ã©crite (64 chiffres hexadÃ©cimaux attendus).
    #[error("clÃ© du serveur invalide : 64 chiffres hexadÃ©cimaux attendus")]
    CleInvalide,
    /// Octets reÃ§us qui ne forment pas un jeton netcode.
    #[error("jeton illisible : {0}")]
    Illisible(String),
    /// Erreur de netcode Ã  la crÃ©ation du jeton ou du client.
    #[error("netcode : {0}")]
    Netcode(String),
}

/// Lit une clÃ© de serveur Ã©crite en 64 chiffres hexadÃ©cimaux (fichier de secret, variable
/// d'environnement). Refuse une clÃ© nulle. La clÃ© ne va jamais dans le dÃ©pÃ´t ni dans le client.
pub fn lire_cle_hex(texte: &str) -> Result<lightyear::netcode::Key, ErreurJeton> {
    let texte = texte.trim();
    if texte.len() != 64 || !texte.is_ascii() {
        return Err(ErreurJeton::CleInvalide);
    }
    let mut cle = [0u8; 32];
    for (i, octet) in cle.iter_mut().enumerate() {
        *octet = u8::from_str_radix(&texte[2 * i..2 * i + 2], 16).map_err(|_| ErreurJeton::CleInvalide)?;
    }
    if cle == [0u8; 32] {
        return Err(ErreurJeton::CleNulle);
    }
    Ok(cle)
}

/// Jeton de connexion opaque, remis au client par un canal chiffrÃ© (HTTPS). Le client ne peut ni le lire
/// ni le modifier ; il le prÃ©sente tel quel au serveur. `Debug` masque le contenu (il porte les clÃ©s de
/// session du client).
#[derive(Clone)]
pub struct JetonConnexion {
    octets: Box<[u8; CONNECT_TOKEN_BYTES]>,
    expiration: u64,
}

impl JetonConnexion {
    /// Les 2048 octets Ã  transmettre au client.
    pub fn octets(&self) -> &[u8; CONNECT_TOKEN_BYTES] {
        &self.octets
    }

    /// Fin de validitÃ©, en secondes depuis l'Ã©poque Unix (horloge de l'Ã©metteur).
    pub fn expiration(&self) -> u64 {
        self.expiration
    }

    /// Relit un jeton reÃ§u (cÃ´tÃ© client). VÃ©rifie seulement la forme : la validitÃ© (clÃ©, expiration,
    /// adresse, rejeu) est jugÃ©e par le serveur.
    pub fn depuis_octets(octets: &[u8]) -> Result<Self, ErreurJeton> {
        if octets.len() != CONNECT_TOKEN_BYTES {
            return Err(ErreurJeton::Illisible(format!(
                "{} octets, {CONNECT_TOKEN_BYTES} attendus",
                octets.len()
            )));
        }
        let jeton =
            ConnectToken::try_from_bytes(octets).map_err(|e| ErreurJeton::Illisible(e.to_string()))?;
        let mut copie = Box::new([0u8; CONNECT_TOKEN_BYTES]);
        copie.copy_from_slice(octets);
        Ok(Self {
            octets: copie,
            expiration: jeton.expire_timestamp(),
        })
    }

    /// Le jeton au format de lightyear.
    pub(crate) fn vers_netcode(&self) -> Result<ConnectToken, ErreurJeton> {
        ConnectToken::try_from_bytes(&self.octets[..]).map_err(|e| ErreurJeton::Illisible(e.to_string()))
    }
}

impl fmt::Debug for JetonConnexion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JetonConnexion")
            .field("expiration", &self.expiration)
            .finish_non_exhaustive()
    }
}

/// Lit les donnÃ©es du jeu placÃ©es dans le jeton par [`EmetteurJetons::emettre`] (cÃ´tÃ© serveur : contenu de
/// `TokenUserData`). `None` si l'en-tÃªte de longueur est incohÃ©rent.
pub fn lire_donnees(donnees: &[u8; USER_DATA_BYTES]) -> Option<&[u8]> {
    let longueur = u16::from_le_bytes([donnees[0], donnees[1]]) as usize;
    donnees.get(2..2 + longueur).filter(|_| longueur <= DONNEES_MAX)
}

/// Ã‰metteur de jetons : **cÃ´tÃ© serveur seulement** (serveur de jeu ou passerelle qui a vÃ©rifiÃ© l'identitÃ©
/// du joueur). Tient la clÃ© privÃ©e ; `Debug` la masque. N'existe qu'avec la feature `emetteur`.
#[cfg(feature = "emetteur")]
pub struct EmetteurJetons {
    protocol_id: u64,
    cle: lightyear::netcode::Key,
    adresses_publiques: Vec<SocketAddr>,
    duree_s: i32,
}

#[cfg(feature = "emetteur")]
impl fmt::Debug for EmetteurJetons {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EmetteurJetons")
            .field("protocol_id", &self.protocol_id)
            .field("adresses_publiques", &self.adresses_publiques)
            .field("duree_s", &self.duree_s)
            .finish_non_exhaustive()
    }
}

#[cfg(feature = "emetteur")]
impl EmetteurJetons {
    /// Ã‰metteur pour le serveur joignable aux `adresses_publiques` (celles que le client compose ; 1 Ã  32).
    /// Refuse une clÃ© nulle.
    pub fn new(
        params: crate::session::ParametresNetcode,
        adresses_publiques: &[SocketAddr],
    ) -> Result<Self, ErreurJeton> {
        if adresses_publiques.is_empty() || adresses_publiques.len() > 32 {
            return Err(ErreurJeton::Adresses(adresses_publiques.len()));
        }
        if params.cle == [0u8; 32] {
            return Err(ErreurJeton::CleNulle);
        }
        Ok(Self {
            protocol_id: params.protocol_id,
            cle: params.cle,
            adresses_publiques: adresses_publiques.to_vec(),
            duree_s: DUREE_JETON_PAR_DEFAUT_S,
        })
    }

    /// Change la durÃ©e de validitÃ© (1 Ã  [`DUREE_JETON_MAX_S`] secondes).
    pub fn duree(mut self, secondes: i32) -> Result<Self, ErreurJeton> {
        if !(1..=DUREE_JETON_MAX_S).contains(&secondes) {
            return Err(ErreurJeton::Duree(secondes));
        }
        self.duree_s = secondes;
        Ok(self)
    }

    /// Ã‰met un jeton neuf. `donnees` (au plus [`DONNEES_MAX`] octets) = identitÃ© du joueur pour le jeu,
    /// chiffrÃ©e dans le jeton. Rend l'identifiant de connexion (tirÃ© au hasard, Ã  usage unique) et le jeton.
    pub fn emettre(&self, donnees: &[u8]) -> Result<(u64, JetonConnexion), ErreurJeton> {
        if donnees.len() > DONNEES_MAX {
            return Err(ErreurJeton::DonneesTropLongues(donnees.len()));
        }
        let mut user_data = [0u8; USER_DATA_BYTES];
        user_data[..2].copy_from_slice(&(donnees.len() as u16).to_le_bytes());
        user_data[2..2 + donnees.len()].copy_from_slice(donnees);
        // Identifiant Ã  usage unique : 64 bits tirÃ©s du gÃ©nÃ©rateur du systÃ¨me (via netcode).
        let alea = lightyear::netcode::try_generate_key().map_err(|e| ErreurJeton::Netcode(e.to_string()))?;
        let mut id = [0u8; 8];
        id.copy_from_slice(&alea[..8]);
        let id_client = u64::from_le_bytes(id);
        let jeton = ConnectToken::build(
            &self.adresses_publiques[..],
            self.protocol_id,
            id_client,
            self.cle,
        )
        .expire_seconds(self.duree_s)
        .user_data(user_data)
        .generate()
        .map_err(|e| ErreurJeton::Netcode(e.to_string()))?;
        let expiration = jeton.expire_timestamp();
        let octets = jeton
            .try_into_bytes()
            .map_err(|e| ErreurJeton::Netcode(e.to_string()))?;
        Ok((
            id_client,
            JetonConnexion {
                octets: Box::new(octets),
                expiration,
            },
        ))
    }
}

#[cfg(feature = "server")]
pub use registre::RegistreJetons;

#[cfg(feature = "server")]
pub(crate) mod registre {
    use alloc::sync::Arc;
    use std::collections::HashMap;
    use std::sync::{Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use bevy::prelude::*;
    use lightyear::connection::shared::{ConnectionRequestHandler, DeniedReason};
    use lightyear::prelude::*;

    use super::DUREE_JETON_MAX_S;

    /// DurÃ©e de garde d'un identifiant consommÃ© : durÃ©e maximale d'un jeton + 60 s d'Ã©cart d'horloge.
    const GARDE: Duration = Duration::from_secs(DUREE_JETON_MAX_S as u64 + 60);

    /// Registre anti-rejeu du serveur : un identifiant de jeton qui a donnÃ© **une** connexion est refusÃ©
    /// ensuite (`DeniedReason::TokenAlreadyUsed`), pendant toute la durÃ©e de vie possible du jeton.
    ///
    /// Les renvois de la demande de connexion pendant la poignÃ©e de main restent acceptÃ©s : l'identifiant
    /// est consommÃ© Ã  la connexion Ã©tablie (`Connected`), pas Ã  la premiÃ¨re demande. Deux connexions
    /// simultanÃ©es avec un mÃªme identifiant sont impossibles (netcode : une entrÃ©e par identifiant).
    #[derive(Resource, Clone, Debug, Default)]
    pub struct RegistreJetons(Arc<Mutex<HashMap<u64, Instant>>>);

    impl RegistreJetons {
        /// Marque `id` comme consommÃ©. Rend `false` s'il l'Ã©tait dÃ©jÃ .
        pub fn consommer(&self, id: u64) -> bool {
            let maintenant = Instant::now();
            let mut table = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            table.retain(|_, instant| maintenant.duration_since(*instant) < GARDE);
            table.insert(id, maintenant).is_none()
        }

        /// `id` a-t-il dÃ©jÃ  donnÃ© une connexion (pendant la garde) ?
        pub fn est_consomme(&self, id: u64) -> bool {
            let table = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            table.get(&id).is_some_and(|instant| instant.elapsed() < GARDE)
        }

        /// Nombre d'identifiants gardÃ©s.
        pub fn len(&self) -> usize {
            self.0.lock().unwrap_or_else(PoisonError::into_inner).len()
        }

        /// Aucun identifiant gardÃ© ?
        pub fn is_empty(&self) -> bool {
            self.len() == 0
        }
    }

    impl ConnectionRequestHandler for RegistreJetons {
        fn handle_request(&self, client_id: PeerId) -> Option<DeniedReason> {
            match client_id {
                PeerId::Netcode(id) if self.est_consomme(id) => Some(DeniedReason::TokenAlreadyUsed),
                _ => None,
            }
        }
    }

    /// Installe le registre dans l'`App` (une fois) et l'observateur qui consomme l'identifiant Ã  chaque
    /// connexion netcode Ã©tablie. Rend le registre Ã  donner Ã  `NetcodeConfig::connection_request_handler`.
    pub(crate) fn installer(world: &mut World) -> RegistreJetons {
        if let Some(registre) = world.get_resource::<RegistreJetons>() {
            return registre.clone();
        }
        let registre = RegistreJetons::default();
        world.insert_resource(registre.clone());
        world.add_observer(consommer_a_la_connexion);
        world.flush();
        registre
    }

    fn consommer_a_la_connexion(
        trigger: On<Add<Connected>>,
        liens: Query<&RemoteId, With<LinkOf>>,
        registre: Res<RegistreJetons>,
    ) {
        if let Ok(RemoteId(PeerId::Netcode(id))) = liens.get(trigger.entity) {
            // Un doublon ici est impossible (netcode refuse un identifiant dÃ©jÃ  connectÃ©, et la demande
            // d'un identifiant consommÃ©) : on le journalise seulement.
            if !registre.consommer(*id) {
                error!(id, "identifiant de jeton consommÃ© deux fois");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cle_hex() {
        // Aucune clé en dur : une clé tirée au hasard, écrite en hexadécimal (majuscules, fin de ligne).
        let cle = lightyear::netcode::generate_key();
        let texte: String = cle.iter().map(|o| format!("{o:02X}")).collect::<String>() + "\n";
        assert_eq!(lire_cle_hex(&texte).expect("clé"), cle);
        assert_eq!(lire_cle_hex(&texte.to_lowercase()).expect("clé"), cle);
        assert!(matches!(
            lire_cle_hex(&"0".repeat(64)),
            Err(ErreurJeton::CleNulle)
        ));
        assert!(matches!(lire_cle_hex("abc"), Err(ErreurJeton::CleInvalide)));
        assert!(matches!(
            lire_cle_hex(&"zz".repeat(32)),
            Err(ErreurJeton::CleInvalide)
        ));
        assert!(matches!(
            lire_cle_hex(&"é".repeat(32)),
            Err(ErreurJeton::CleInvalide)
        ));
    }

    #[test]
    fn donnees_bornees() {
        let mut brut = [0u8; USER_DATA_BYTES];
        brut[..2].copy_from_slice(&3u16.to_le_bytes());
        brut[2..5].copy_from_slice(b"abc");
        assert_eq!(lire_donnees(&brut), Some(&b"abc"[..]));
        brut[..2].copy_from_slice(&(DONNEES_MAX as u16 + 1).to_le_bytes());
        assert_eq!(lire_donnees(&brut), None);
    }

    #[test]
    fn jeton_illisible() {
        assert!(JetonConnexion::depuis_octets(&[0u8; 10]).is_err());
        assert!(JetonConnexion::depuis_octets(&[0u8; CONNECT_TOKEN_BYTES]).is_err());
    }

    #[cfg(feature = "emetteur")]
    mod emetteur {
        use core::net::{IpAddr, Ipv4Addr, SocketAddr};

        use super::super::*;
        use crate::session::ParametresNetcode;

        const ADRESSE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 7777);

        fn params() -> ParametresNetcode {
            ParametresNetcode {
                protocol_id: 1,
                cle: lightyear::netcode::generate_key(),
            }
        }

        #[test]
        fn bornes_de_l_emetteur() {
            assert!(matches!(
                EmetteurJetons::new(params(), &[]),
                Err(ErreurJeton::Adresses(0))
            ));
            let nulle = ParametresNetcode {
                protocol_id: 1,
                cle: [0; 32],
            };
            assert!(matches!(
                EmetteurJetons::new(nulle, &[ADRESSE]),
                Err(ErreurJeton::CleNulle)
            ));
            let e = EmetteurJetons::new(params(), &[ADRESSE]).expect("émetteur");
            assert!(matches!(e.duree(0), Err(ErreurJeton::Duree(0))));
            let e = EmetteurJetons::new(params(), &[ADRESSE]).expect("émetteur");
            assert!(matches!(
                e.duree(DUREE_JETON_MAX_S + 1),
                Err(ErreurJeton::Duree(_))
            ));
            let e = EmetteurJetons::new(params(), &[ADRESSE]).expect("émetteur");
            assert!(matches!(
                e.emettre(&[0; DONNEES_MAX + 1]),
                Err(ErreurJeton::DonneesTropLongues(_))
            ));
        }

        #[test]
        fn jeton_relu_et_identifiants_uniques() {
            let e = EmetteurJetons::new(params(), &[ADRESSE]).expect("émetteur");
            let (id_a, a) = e.emettre(b"a").expect("jeton");
            let (id_b, _) = e.emettre(b"b").expect("jeton");
            assert_ne!(id_a, id_b);
            let relu = JetonConnexion::depuis_octets(a.octets()).expect("relu");
            assert_eq!(relu.expiration(), a.expiration());
            assert!(relu.vers_netcode().is_ok());
        }

        #[test]
        fn debug_ne_montre_ni_cle_ni_jeton() {
            let p = params();
            let e = EmetteurJetons::new(p, &[ADRESSE]).expect("émetteur");
            let (_, jeton) = e.emettre(b"a").expect("jeton");
            let texte = format!("{e:?} {jeton:?} {p:?}");
            let debut_cle = format!("{:?}", &p.cle[..4]);
            let debut_cle = debut_cle.trim_matches(['[', ']']);
            assert!(!texte.contains(debut_cle), "clé visible : {texte}");
            assert!(texte.contains("JetonConnexion"));
            assert!(!texte.contains("octets"));
        }
    }

    #[cfg(feature = "server")]
    #[test]
    fn registre_refuse_un_identifiant_consomme() {
        use lightyear::connection::shared::{ConnectionRequestHandler, DeniedReason};
        use lightyear::prelude::PeerId;
        let registre = RegistreJetons::default();
        // Avant la connexion : les renvois de la demande sont acceptés.
        assert!(registre.handle_request(PeerId::Netcode(5)).is_none());
        assert!(registre.handle_request(PeerId::Netcode(5)).is_none());
        assert!(registre.consommer(5));
        assert!(!registre.consommer(5));
        assert!(matches!(
            registre.handle_request(PeerId::Netcode(5)),
            Some(DeniedReason::TokenAlreadyUsed)
        ));
        assert!(registre.handle_request(PeerId::Netcode(6)).is_none());
        assert_eq!(registre.len(), 1);
    }
}
