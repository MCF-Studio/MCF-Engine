//! Assemblage des rôles dans une `App` Bevy (P0 : fonctions simples, la façade viendra en P1).
//!
//! Chaque fonction vérifie d'abord que la [`ConfigReseau`] du projet autorise le rôle, et n'existe
//! que si la feature correspondante est compilée :
//!
//! - **Invité** (`client`) : plugins client seulement, aucune simulation qui fait autorité.
//! - **Serveur dédié** (`server`) : plugins serveur seulement, aucun rendu.
//! - **Hôte joueur** (`listen_host`) : plugins serveur **et** client dans la même `App`, avec le mode
//!   hôte natif de lightyear (`Client` + `LinkOf` vers le serveur local). Le monde est unique : pas de
//!   copie répliquée chez l'hôte, donc pas de double simulation. Jamais compilé pour MCF RP.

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

/// Paramètres netcode partagés par le serveur et ses clients.
///
/// ⚠️ P0 : la clé privée est fournie directement aux deux côtés (`Authentication::Manual`), ce qui
/// n'est acceptable qu'en test. L'émission de jetons de connexion est un chantier P1 (ADR-0002,
/// « Points ouverts »).
#[derive(Clone, Copy)]
pub struct ParametresNetcode {
    /// Identifiant du protocole : deux jeux ou deux versions différentes ne se connectent pas.
    pub protocol_id: u64,
    /// Clé privée du serveur.
    pub cle: Key,
}

/// Plugins d'un hôte joueur : autorité + client local. Refusé si le projet n'autorise pas
/// l'hébergement par un joueur.
#[cfg(feature = "listen_host")]
pub fn ajouter_plugins_hote(
    app: &mut App,
    config: &ConfigReseau,
    tick: Duration,
) -> Result<(), ErreurConfig> {
    config.autoriser(Role::HoteJoueur)?;
    assurer_etats(app);
    app.add_plugins((
        lightyear::prelude::server::ServerPlugins { tick_duration: tick },
        lightyear::prelude::client::ClientPlugins { tick_duration: tick },
    ));
    autorite::ajouter(app);
    Ok(())
}

/// Plugins d'un serveur dédié : autorité seule.
#[cfg(feature = "server")]
pub fn ajouter_plugins_dedie(
    app: &mut App,
    config: &ConfigReseau,
    tick: Duration,
) -> Result<(), ErreurConfig> {
    config.autoriser(Role::ServeurDedie)?;
    assurer_etats(app);
    app.add_plugins(lightyear::prelude::server::ServerPlugins { tick_duration: tick });
    autorite::ajouter(app);
    Ok(())
}

/// Plugins d'un invité : client seul.
#[cfg(feature = "client")]
pub fn ajouter_plugins_invite(
    app: &mut App,
    config: &ConfigReseau,
    tick: Duration,
) -> Result<(), ErreurConfig> {
    config.autoriser(Role::Client)?;
    assurer_etats(app);
    app.add_plugins(lightyear::prelude::client::ClientPlugins { tick_duration: tick });
    app.add_plugins(crate::protocole::ProtocolePlugin);
    Ok(())
}

#[cfg(feature = "server")]
pub use autorite::creer_serveur;

#[cfg(feature = "server")]
mod autorite {
    use bevy::prelude::*;
    use lightyear::prelude::server::*;
    use lightyear::prelude::*;

    use super::ParametresNetcode;
    use crate::cubes::AutoriteCubesPlugin;
    use crate::protocole::ProtocolePlugin;

    pub(super) fn ajouter(app: &mut App) {
        // Le protocole doit être enregistré après les plugins de lightyear.
        app.add_plugins((ProtocolePlugin, AutoriteCubesPlugin));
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
