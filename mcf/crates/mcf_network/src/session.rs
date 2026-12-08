//! Assemblage des rôles dans une `App` Bevy.
//!
//! Chaque fonction vérifie d'abord que la [`ConfigReseau`] du projet autorise le rôle, et n'existe
//! que si la feature correspondante est compilée :
//!
//! - **Invité** (`client`) : plugins client seulement, aucune simulation qui fait autorité.
//! - **Serveur dédié** (`server`) : plugins serveur seulement, aucun rendu.
//! - **Hôte joueur** (`listen_host`) : plugins serveur **et** client dans la même `App`. Le monde est
//!   unique : pas de copie répliquée chez l'hôte, donc pas de double simulation. Jamais compilé pour MCF RP.
//!
//! Le moteur ne connaît **aucun type de jeu** : chaque projet passe son protocole (et, côté autorité, sa
//! simulation) dans l'argument `jeu`, installé **après** les plugins de lightyear comme celui-ci l'exige.
//! La scène de validation des cubes ([`crate::protocole`], [`crate::cubes`]) est un jeu parmi d'autres.

use core::time::Duration;

#[cfg(any(feature = "client", feature = "server"))]
use bevy::prelude::*;
use lightyear::netcode::Key;

#[cfg(any(feature = "client", feature = "server"))]
use crate::config::{ConfigReseau, ErreurConfig, Role};

/// Fréquence de simulation par défaut (spec §8 : proposition, pas une obligation).
pub const TICK_PAR_DEFAUT_HZ: f64 = 30.0;

/// Durée d'un tick à `hz` ticks par seconde.
pub fn duree_tick(hz: f64) -> Duration {
    Duration::from_secs_f64(1.0 / hz)
}

/// lightyear (via bevy_replicon) s'appuie sur les états Bevy : `StatesPlugin` est ajouté s'il manque
/// (`MinimalPlugins` ne le contient pas).
#[cfg(any(feature = "client", feature = "server"))]
fn assurer_etats(app: &mut App) {
    if !app.is_plugin_added::<bevy::state::app::StatesPlugin>() {
        app.add_plugins(bevy::state::app::StatesPlugin);
    }
}

/// Paramètres netcode du serveur (et de l'émetteur de jetons, [`crate::jeton::EmetteurJetons`]).
///
/// La clé privée reste **côté serveur** : le client reçoit un jeton de connexion
/// ([`crate::jeton::JetonConnexion`]), jamais la clé. Seul le mode de développement `insecure_dev`
/// la donne encore au client (interdit hors profil de développement, voir `lib.rs`). `Debug` masque la clé.
#[derive(Clone, Copy)]
pub struct ParametresNetcode {
    /// Identifiant du protocole : deux jeux ou deux versions différentes ne se connectent pas.
    pub protocol_id: u64,
    /// Clé privée du serveur.
    pub cle: Key,
}

impl core::fmt::Debug for ParametresNetcode {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ParametresNetcode")
            .field("protocol_id", &self.protocol_id)
            .finish_non_exhaustive()
    }
}

/// Plugins d'un hôte joueur : autorité + client local, puis `jeu` (protocole et simulation du projet).
/// Refusé si le projet n'autorise pas l'hébergement par un joueur ; rien n'est installé dans ce cas.
#[cfg(feature = "listen_host")]
pub fn ajouter_plugins_hote<M>(
    app: &mut App,
    config: &ConfigReseau,
    tick: Duration,
    jeu: impl bevy::app::Plugins<M>,
) -> Result<(), ErreurConfig> {
    config.autoriser(Role::HoteJoueur)?;
    assurer_etats(app);
    app.add_plugins((
        lightyear::prelude::server::ServerPlugins { tick_duration: tick },
        lightyear::prelude::client::ClientPlugins { tick_duration: tick },
    ));
    autorite::ajouter(app);
    app.add_plugins(jeu);
    Ok(())
}

/// Plugins d'un serveur dédié : autorité seule, puis `jeu`.
#[cfg(feature = "server")]
pub fn ajouter_plugins_dedie<M>(
    app: &mut App,
    config: &ConfigReseau,
    tick: Duration,
    jeu: impl bevy::app::Plugins<M>,
) -> Result<(), ErreurConfig> {
    config.autoriser(Role::ServeurDedie)?;
    assurer_etats(app);
    app.add_plugins(lightyear::prelude::server::ServerPlugins { tick_duration: tick });
    autorite::ajouter(app);
    app.add_plugins(jeu);
    Ok(())
}

/// Plugins d'un invité : client seul, puis `jeu` (le protocole du projet, identique à celui de l'autorité).
#[cfg(feature = "client")]
pub fn ajouter_plugins_invite<M>(
    app: &mut App,
    config: &ConfigReseau,
    tick: Duration,
    jeu: impl bevy::app::Plugins<M>,
) -> Result<(), ErreurConfig> {
    config.autoriser(Role::Client)?;
    assurer_etats(app);
    app.add_plugins(lightyear::prelude::client::ClientPlugins { tick_duration: tick });
    app.add_plugins(jeu);
    Ok(())
}

#[cfg(feature = "server")]
pub use autorite::{
    config_netcode_jetons, creer_serveur, creer_serveur_jetons, demarrer_serveur_udp,
    demarrer_serveur_udp_jetons,
};

#[cfg(feature = "server")]
mod autorite {
    use core::net::SocketAddr;

    use bevy::prelude::*;
    use lightyear::prelude::server::*;
    use lightyear::prelude::*;

    use super::ParametresNetcode;

    pub(super) fn ajouter(app: &mut App) {
        app.add_observer(configurer_lien_entrant);
    }

    /// Chaque lien entrant d'un invité reçoit l'état du monde. Le client local de l'hôte porte
    /// aussi un `LinkOf`, mais il partage le monde du serveur : il est ignoré ici.
    fn configurer_lien_entrant(
        trigger: On<Add<LinkOf>>,
        clients: Query<(), With<Client>>,
        mut commands: Commands,
    ) {
        if clients.contains(trigger.entity) {
            return;
        }
        commands.entity(trigger.entity).insert(ReplicationSender);
    }

    /// Crée l'entité serveur netcode (sans transport) ; à démarrer avec `Start` une fois le
    /// transport ajouté. `verifier_adresse` doit valoir `false` pour un transport sans adresse
    /// (crossbeam).
    pub fn creer_serveur(world: &mut World, params: ParametresNetcode, verifier_adresse: bool) -> Entity {
        world
            .spawn(NetcodeServer::new(NetcodeConfig {
                protocol_id: params.protocol_id,
                private_key: params.cle,
                server_addr_check: verifier_adresse,
                ..default()
            }))
            .id()
    }

    /// Crée et démarre un serveur netcode sur UDP, à l'écoute de `adresse` (p. ex. `0.0.0.0:7777`).
    /// La socket est ouverte au démarrage (`Start`) ; une erreur d'ouverture (port occupé) est signalée
    /// par lightyear dans le journal et le serveur reste non lié.
    ///
    /// ⚠️ Mode de développement : ni l'adresse du jeton ni le rejeu ne sont contrôlés. Pour des joueurs
    /// réels : [`demarrer_serveur_udp_jetons`].
    pub fn demarrer_serveur_udp(world: &mut World, params: ParametresNetcode, adresse: SocketAddr) -> Entity {
        let serveur = creer_serveur(world, params, false);
        world
            .entity_mut(serveur)
            .insert((LocalAddr(adresse), ServerUdpIo));
        world.trigger(Start { entity: serveur });
        world.flush();
        serveur
    }

    /// Crée l'entité serveur netcode du mode « jetons » (E-25), sans transport ; à démarrer avec `Start`.
    ///
    /// - `adresses_publiques` : adresses que les jetons désignent (celles que le client compose). Si elles
    ///   sont données, un jeton émis pour une autre adresse est ignoré ; l'entité doit alors porter une
    ///   `LocalAddr`. Liste vide = pas de contrôle d'adresse (transport sans adresse : crossbeam, tests).
    /// - un identifiant de jeton qui a déjà donné une connexion est refusé (registre anti-rejeu,
    ///   [`crate::jeton::RegistreJetons`], une ressource par `App`).
    pub fn creer_serveur_jetons(
        world: &mut World,
        params: ParametresNetcode,
        adresses_publiques: &[SocketAddr],
    ) -> Entity {
        let config = config_netcode_jetons(world, params, adresses_publiques);
        world.spawn(NetcodeServer::new(config)).id()
    }

    /// Configuration netcode du mode « jetons », pour un projet qui crée lui-même son `NetcodeServer`
    /// (réglages en plus : `max_clients`, délais…). Installe le registre anti-rejeu dans `world`, active le
    /// contrôle d'adresse si `adresses_publiques` n'est pas vide (l'entité serveur doit alors porter une
    /// `LocalAddr`). Ne pas remplacer ensuite `connection_request_handler` : ce serait retirer l'anti-rejeu.
    pub fn config_netcode_jetons(
        world: &mut World,
        params: ParametresNetcode,
        adresses_publiques: &[SocketAddr],
    ) -> NetcodeConfig {
        let registre = crate::jeton::registre::installer(world);
        NetcodeConfig {
            protocol_id: params.protocol_id,
            private_key: params.cle,
            server_addr_check: !adresses_publiques.is_empty(),
            ..default()
        }
        .with_additional_expected_addresses(adresses_publiques.iter().copied())
        .with_connection_request_handler(alloc::sync::Arc::new(registre))
    }

    /// Crée et démarre un serveur netcode sur UDP en mode « jetons » (E-25) : à l'écoute de `ecoute`
    /// (p. ex. `0.0.0.0:7777`), il accepte seulement les jetons émis pour une de ses `adresses_publiques`
    /// (au moins une), jamais deux fois le même. Voir [`creer_serveur_jetons`].
    pub fn demarrer_serveur_udp_jetons(
        world: &mut World,
        params: ParametresNetcode,
        ecoute: SocketAddr,
        adresses_publiques: &[SocketAddr],
    ) -> Entity {
        let publiques: &[SocketAddr] = if adresses_publiques.is_empty() {
            core::slice::from_ref(&ecoute)
        } else {
            adresses_publiques
        };
        let serveur = creer_serveur_jetons(world, params, publiques);
        world.entity_mut(serveur).insert((LocalAddr(ecoute), ServerUdpIo));
        world.trigger(Start { entity: serveur });
        world.flush();
        serveur
    }
}

/// Crée un client invité qui se connectera avec un jeton émis par le serveur (sans transport).
/// Le client ne connaît pas la clé du serveur. Un jeton sert **une seule fois** : pour se reconnecter,
/// demander un jeton neuf.
#[cfg(feature = "client")]
pub fn creer_client_jeton(
    world: &mut World,
    jeton: &crate::jeton::JetonConnexion,
) -> Result<Entity, crate::jeton::ErreurJeton> {
    use lightyear::prelude::client::*;
    use lightyear::prelude::*;
    let auth = Authentication::Token(jeton.vers_netcode()?);
    let netcode = NetcodeClient::new(auth, lightyear::netcode::client_plugin::NetcodeConfig::default())
        .map_err(|e| crate::jeton::ErreurJeton::Netcode(e.to_string()))?;
    Ok(world.spawn((Client, ReplicationReceiver, netcode)).id())
}

/// Crée un client invité sur UDP avec un jeton émis par le serveur, et lance la connexion vers
/// `adresse_serveur` (une des adresses publiques du jeton).
#[cfg(feature = "client")]
pub fn connecter_invite_udp_jeton(
    world: &mut World,
    jeton: &crate::jeton::JetonConnexion,
    adresse_serveur: core::net::SocketAddr,
) -> Result<Entity, crate::jeton::ErreurJeton> {
    let client = creer_client_jeton(world, jeton)?;
    lancer_udp(world, client, adresse_serveur);
    Ok(client)
}

/// Ajoute le transport UDP à un client et lance la connexion.
#[cfg(feature = "client")]
fn lancer_udp(world: &mut World, client: Entity, adresse_serveur: core::net::SocketAddr) {
    use core::net::{IpAddr, Ipv4Addr, SocketAddr};
    use lightyear::prelude::*;
    world.entity_mut(client).insert((
        LocalAddr(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)),
        PeerAddr(adresse_serveur),
        UdpIo::default(),
    ));
    world.trigger(Connect { entity: client });
    world.flush();
}

/// Crée le client local de l'hôte, relié au serveur de la même `App` (mode hôte de lightyear).
/// À connecter avec `Connect` **après** le démarrage du serveur.
#[cfg(feature = "listen_host")]
pub fn creer_client_hote(world: &mut World, serveur: Entity) -> Entity {
    use lightyear::prelude::*;
    world
        .spawn((Client, LinkOf { endpoint: serveur }, Link::default(), Linked))
        .id()
}

/// Crée un client invité netcode (sans transport). `id_client` doit être unique dans la session.
///
/// ⚠️ **Non sûr** : le client reçoit la clé privée du serveur, il peut donc se forger des jetons pour
/// n'importe quel `client_id`. Réservé aux tests et au dev local (feature `insecure_dev`, jamais dans
/// un build distribué) ; remplacé en P1 par des jetons de connexion émis par le serveur.
#[cfg(feature = "insecure_dev")]
pub fn creer_client_invite(
    world: &mut World,
    params: ParametresNetcode,
    adresse_serveur: core::net::SocketAddr,
    id_client: u64,
) -> Result<Entity, lightyear::netcode::Error> {
    use lightyear::prelude::client::*;
    use lightyear::prelude::*;
    let auth = Authentication::Manual {
        server_addr: adresse_serveur,
        client_id: id_client,
        private_key: params.cle,
        protocol_id: params.protocol_id,
    };
    let netcode = NetcodeClient::new(auth, lightyear::netcode::client_plugin::NetcodeConfig::default())?;
    Ok(world.spawn((Client, ReplicationReceiver, netcode)).id())
}

/// Crée un client invité sur UDP et lance la connexion vers `adresse_serveur`. Même avertissement que
/// [`creer_client_invite`] (clé partagée, `insecure_dev`).
#[cfg(feature = "insecure_dev")]
pub fn connecter_invite_udp(
    world: &mut World,
    params: ParametresNetcode,
    adresse_serveur: core::net::SocketAddr,
    id_client: u64,
) -> Result<Entity, lightyear::netcode::Error> {
    let client = creer_client_invite(world, params, adresse_serveur, id_client)?;
    lancer_udp(world, client, adresse_serveur);
    Ok(client)
}
