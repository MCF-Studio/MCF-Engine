//! Jetons de connexion (E-25, spec `mcf/docs/reseau-jetons-connexion.md`).
//!
//! Le client ne reçoit **jamais** la clé privée du serveur. Il reçoit un [`JetonConnexion`] opaque
//! (2048 octets, format netcode.io 1.02) émis par un [`EmetteurJetons`] qui tient la clé, côté serveur :
//!
//! - la partie privée du jeton est chiffrée et authentifiée (XChaCha20-Poly1305) avec la clé du serveur :
//!   sans la clé, un jeton forgé ou modifié est refusé ;
//! - chaque jeton porte deux clés de session tirées au hasard : un joueur ne peut pas déchiffrer le trafic
//!   d'un autre ;
//! - le jeton expire vite ([`DUREE_JETON_PAR_DEFAUT_S`]) et désigne l'adresse publique du serveur : il est
//!   refusé par un autre serveur ;
//! - chaque jeton a son propre identifiant de connexion, tiré au hasard : le registre du serveur
//!   (`RegistreJetons`, feature `server`) refuse un jeton déjà utilisé une fois (rejeu).
//!
//! L'identité du joueur (p. ex. le `sub` du compte) voyage dans les données du jeton ([`EmetteurJetons::emettre`]),
//! lisibles seulement par le serveur ([`lire_donnees`] sur `TokenUserData`).

use core::fmt;
#[cfg(feature = "emetteur")]
use core::net::SocketAddr;

use lightyear::netcode::{CONNECT_TOKEN_BYTES, ConnectToken, USER_DATA_BYTES};

/// Durée de validité par défaut d'un jeton, en secondes : le temps de **commencer** la connexion. Une
/// partie en cours n'est pas limitée par cette durée.
pub const DUREE_JETON_PAR_DEFAUT_S: i32 = 30;

/// Durée de validité maximale acceptée par l'émetteur, en secondes. Le registre anti-rejeu garde chaque
/// identifiant au moins aussi longtemps.
pub const DUREE_JETON_MAX_S: i32 = 300;

/// Délai d'inactivité par défaut d'une connexion, en secondes : sans paquet reçu pendant ce délai, le client et
/// le serveur coupent la connexion. Écrit dans le jeton : netcode l'applique des deux côtés. 3 s comme avant
/// E-25 (`Authentication::Manual`) ; sans lui, netcode prend 15 s et un client expulsé garde sa place 15 s.
pub const DELAI_INACTIVITE_PAR_DEFAUT_S: i32 = 3;

/// Délai d'inactivité maximal accepté par l'émetteur, en secondes. « Aucun délai » (négatif) est refusé.
pub const DELAI_INACTIVITE_MAX_S: i32 = 60;

/// Octets de données du jeu au plus dans un jeton (256 octets netcode, moins 2 octets de longueur).
pub const DONNEES_MAX: usize = USER_DATA_BYTES - 2;

/// Erreur d'émission ou de lecture d'un jeton.
#[derive(Debug, thiserror::Error)]
pub enum ErreurJeton {
    /// Aucune adresse publique, ou plus de 32.
    #[error("adresses publiques du serveur : 1 à 32 attendues, {0} reçues")]
    Adresses(usize),
    /// Durée de validité hors de `1..=DUREE_JETON_MAX_S`.
    #[error("durée de validité invalide : {0} s (attendu 1 à {DUREE_JETON_MAX_S})")]
    Duree(i32),
    /// Délai d'inactivité hors de `1..=DELAI_INACTIVITE_MAX_S`.
    #[error("délai d'inactivité invalide : {0} s (attendu 1 à {DELAI_INACTIVITE_MAX_S})")]
    DelaiInactivite(i32),
    /// Données du jeu trop longues.
    #[error("données du jeton trop longues : {0} octets (au plus {DONNEES_MAX})")]
    DonneesTropLongues(usize),
    /// Clé nulle : refusée, c'est presque toujours une clé oubliée dans la configuration.
    #[error("clé du serveur nulle")]
    CleNulle,
    /// Clé du serveur mal écrite (64 chiffres hexadécimaux attendus).
    #[error("clé du serveur invalide : 64 chiffres hexadécimaux attendus")]
    CleInvalide,
    /// Octets reçus qui ne forment pas un jeton netcode.
    #[error("jeton illisible : {0}")]
    Illisible(String),
    /// Erreur de netcode à la création du jeton ou du client.
    #[error("netcode : {0}")]
    Netcode(String),
}

/// Lit une clé de serveur écrite en 64 chiffres hexadécimaux (fichier de secret, variable
/// d'environnement). Refuse une clé nulle. La clé ne va jamais dans le dépôt ni dans le client.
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

/// Jeton de connexion opaque, remis au client par un canal chiffré (HTTPS). Le client ne peut ni le lire
/// ni le modifier ; il le présente tel quel au serveur. `Debug` masque le contenu (il porte les clés de
/// session du client).
#[derive(Clone)]
pub struct JetonConnexion {
    octets: Box<[u8; CONNECT_TOKEN_BYTES]>,
    expiration: u64,
}

impl JetonConnexion {
    /// Les 2048 octets à transmettre au client.
    pub fn octets(&self) -> &[u8; CONNECT_TOKEN_BYTES] {
        &self.octets
    }

    /// Fin de validité, en secondes depuis l'époque Unix (horloge de l'émetteur).
    pub fn expiration(&self) -> u64 {
        self.expiration
    }

    /// Relit un jeton reçu (côté client). Vérifie seulement la forme : la validité (clé, expiration,
    /// adresse, rejeu) est jugée par le serveur.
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

    /// Le jeton au format de lightyear. Utilisé seulement par le client (`session::creer_client_jeton`) : absent
    /// d'une construction `server` seule (sinon avertissement « never used »).
    #[cfg(any(feature = "client", test))]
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

/// Lit les données du jeu placées dans le jeton par [`EmetteurJetons::emettre`] (côté serveur : contenu de
/// `TokenUserData`). `None` si l'en-tête de longueur est incohérent.
pub fn lire_donnees(donnees: &[u8; USER_DATA_BYTES]) -> Option<&[u8]> {
    let longueur = u16::from_le_bytes([donnees[0], donnees[1]]) as usize;
    donnees.get(2..2 + longueur).filter(|_| longueur <= DONNEES_MAX)
}

/// Émetteur de jetons : **côté serveur seulement** (serveur de jeu ou passerelle qui a vérifié l'identité
/// du joueur). Tient la clé privée ; `Debug` la masque. N'existe qu'avec la feature `emetteur`.
#[cfg(feature = "emetteur")]
pub struct EmetteurJetons {
    protocol_id: u64,
    cle: lightyear::netcode::Key,
    adresses_publiques: Vec<SocketAddr>,
    duree_s: i32,
    delai_inactivite_s: i32,
}

#[cfg(feature = "emetteur")]
impl fmt::Debug for EmetteurJetons {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EmetteurJetons")
            .field("protocol_id", &self.protocol_id)
            .field("adresses_publiques", &self.adresses_publiques)
            .field("duree_s", &self.duree_s)
            .field("delai_inactivite_s", &self.delai_inactivite_s)
            .finish_non_exhaustive()
    }
}

#[cfg(feature = "emetteur")]
impl EmetteurJetons {
    /// Émetteur pour le serveur joignable aux `adresses_publiques` (celles que le client compose ; 1 à 32).
    /// Refuse une clé nulle.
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
            delai_inactivite_s: DELAI_INACTIVITE_PAR_DEFAUT_S,
        })
    }

    /// Change le délai d'inactivité de la connexion (1 à [`DELAI_INACTIVITE_MAX_S`] secondes). Le client et le
    /// serveur coupent la connexion après ce délai sans paquet reçu.
    pub fn delai_inactivite(mut self, secondes: i32) -> Result<Self, ErreurJeton> {
        if !(1..=DELAI_INACTIVITE_MAX_S).contains(&secondes) {
            return Err(ErreurJeton::DelaiInactivite(secondes));
        }
        self.delai_inactivite_s = secondes;
        Ok(self)
    }

    /// Change la durée de validité (1 à [`DUREE_JETON_MAX_S`] secondes).
    pub fn duree(mut self, secondes: i32) -> Result<Self, ErreurJeton> {
        if !(1..=DUREE_JETON_MAX_S).contains(&secondes) {
            return Err(ErreurJeton::Duree(secondes));
        }
        self.duree_s = secondes;
        Ok(self)
    }

    /// Émet un jeton neuf. `donnees` (au plus [`DONNEES_MAX`] octets) = identité du joueur pour le jeu,
    /// chiffrée dans le jeton. Rend l'identifiant de connexion (tiré au hasard, à usage unique) et le jeton.
    pub fn emettre(&self, donnees: &[u8]) -> Result<(u64, JetonConnexion), ErreurJeton> {
        if donnees.len() > DONNEES_MAX {
            return Err(ErreurJeton::DonneesTropLongues(donnees.len()));
        }
        let mut user_data = [0u8; USER_DATA_BYTES];
        user_data[..2].copy_from_slice(&(donnees.len() as u16).to_le_bytes());
        user_data[2..2 + donnees.len()].copy_from_slice(donnees);
        // Identifiant à usage unique : 64 bits tirés du générateur du système (via netcode).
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
        .timeout_seconds(self.delai_inactivite_s)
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

    /// Durée de garde d'un identifiant consommé : durée maximale d'un jeton + 60 s d'écart d'horloge.
    const GARDE: Duration = Duration::from_secs(DUREE_JETON_MAX_S as u64 + 60);

    /// Registre anti-rejeu du serveur : un identifiant de jeton qui a donné **une** connexion est refusé
    /// ensuite (`DeniedReason::TokenAlreadyUsed`), pendant toute la durée de vie possible du jeton.
    ///
    /// Les renvois de la demande de connexion pendant la poignée de main restent acceptés : l'identifiant
    /// est consommé à la connexion établie (`Connected`), pas à la première demande. Deux connexions
    /// simultanées avec un même identifiant sont impossibles (netcode : une entrée par identifiant).
    #[derive(Resource, Clone, Debug, Default)]
    pub struct RegistreJetons(Arc<Mutex<HashMap<u64, Instant>>>);

    impl RegistreJetons {
        /// Marque `id` comme consommé. Rend `false` s'il l'était déjà.
        pub fn consommer(&self, id: u64) -> bool {
            let maintenant = Instant::now();
            let mut table = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            table.retain(|_, instant| maintenant.duration_since(*instant) < GARDE);
            table.insert(id, maintenant).is_none()
        }

        /// `id` a-t-il déjà donné une connexion (pendant la garde) ?
        pub fn est_consomme(&self, id: u64) -> bool {
            let table = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            table.get(&id).is_some_and(|instant| instant.elapsed() < GARDE)
        }

        /// Nombre d'identifiants gardés.
        pub fn len(&self) -> usize {
            self.0.lock().unwrap_or_else(PoisonError::into_inner).len()
        }

        /// Aucun identifiant gardé ?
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

    /// Installe le registre dans l'`App` (une fois) et l'observateur qui consomme l'identifiant à chaque
    /// connexion netcode établie. Rend le registre à donner à `NetcodeConfig::connection_request_handler`.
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
            // Un doublon ici est impossible (netcode refuse un identifiant déjà connecté, et la demande
            // d'un identifiant consommé) : on le journalise seulement.
            if !registre.consommer(*id) {
                error!(id, "identifiant de jeton consommé deux fois");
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

        /// Délai d'inactivité écrit dans le jeton (partie publique, après l'en-tête et la partie privée) :
        /// 13 (version) + 8 (protocole) + 8 + 8 (horodatages) + 24 (nonce) + 1024 (privée) = 1085.
        /// Ordre des octets : big-endian (`lightyear_serde::writer::write_u32`, et non le little-endian de la
        /// norme netcode.io ; constaté par la CI le 2026-12-09).
        fn delai_lu(jeton: &JetonConnexion) -> i32 {
            let o = jeton.octets();
            i32::from_be_bytes([o[1085], o[1086], o[1087], o[1088]])
        }

        #[test]
        fn delai_inactivite_dans_le_jeton() {
            let e = EmetteurJetons::new(params(), &[ADRESSE]).expect("émetteur");
            let (_, jeton) = e.emettre(b"a").expect("jeton");
            assert_eq!(
                delai_lu(&jeton),
                DELAI_INACTIVITE_PAR_DEFAUT_S,
                "défaut de netcode (15 s) ?"
            );
            let e = EmetteurJetons::new(params(), &[ADRESSE])
                .expect("émetteur")
                .delai_inactivite(7)
                .expect("délai");
            let (_, jeton) = e.emettre(b"a").expect("jeton");
            assert_eq!(delai_lu(&jeton), 7);
            for faux in [0, -1, DELAI_INACTIVITE_MAX_S + 1] {
                let e = EmetteurJetons::new(params(), &[ADRESSE]).expect("émetteur");
                assert!(matches!(
                    e.delai_inactivite(faux),
                    Err(ErreurJeton::DelaiInactivite(x)) if x == faux
                ));
            }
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
