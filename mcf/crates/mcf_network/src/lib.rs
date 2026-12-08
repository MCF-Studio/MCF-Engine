//! **MCF Network** — module réseau du moteur (spec : `docs/MCF_Network_Specification_v0.2.md`).
//!
//! État : **P0, preuve de concept**. Ce qui existe ici sert à valider le backend retenu
//! (`lightyear` 0.31, voir `docs/adr/ADR-0002-reseau-backend-mcf-network.md`) sur une session minimale avant de figer l'API
//! publique de la spec (façade `McfNetworkPlugin`, commandes, événements, lobbies) :
//!
//! - [`config`] : configuration réseau du projet ; **désactivé par défaut**, l'hébergement par un
//!   joueur est un opt-in séparé (spec v0.2, §1.1 : MCF RP reste exclusivement sur serveur dédié) ;
//! - [`protocole`] : le protocole de la scène de validation (cubes colorés), enregistré
//!   explicitement : seuls ces types circulent ;
//! - `cubes` (feature `server`) : la simulation qui fait autorité (hôte ou serveur dédié), avec validation des
//!   demandes des clients ;
//! - `pertinence` (feature `server`) : pertinence par client (grille spatiale, paliers de distance) ;
//! - [`quantification`] : données répliquées en moins d'octets (position au centimètre) ;
//! - [`session`] : assemblage des rôles (hôte joueur, invité, serveur dédié) dans une `App` Bevy ; chaque
//!   projet y passe **son** protocole (le moteur ne connaît aucun type de jeu) ; transport UDP (hôte / invité).
//!
//! Features : `client` (invité), `server` (serveur dédié), `listen_host` (hébergement par un joueur,
//! implique les deux autres). Aucune par défaut.
//!
//! Aucune dépendance au rendu : la crate est utilisable telle quelle par un serveur headless.
//! Les noms et signatures pourront changer en P1 ; rien ici n'est encore une API stable.

pub mod config;
#[cfg(feature = "server")]
pub mod cubes;
#[cfg(feature = "server")]
pub mod pertinence;
pub mod protocole;
pub mod quantification;
pub mod session;

/// lightyear, réexporté : un jeu utilise la même version que le moteur sans la déclarer (protocole, canaux,
/// `MessageSender` / `MessageReceiver`).
pub use lightyear;
