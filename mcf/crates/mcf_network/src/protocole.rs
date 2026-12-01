//! Protocole de la scène de validation : des cubes dont les clients demandent de changer la couleur.
//!
//! Règles appliquées dès P0 (spec §11 et §12) :
//! - seuls les types enregistrés ici circulent : aucun composant n'est répliqué « par défaut » ;
//! - l'identifiant réseau d'un cube ([`IdCube`]) est le nôtre, jamais un `Entity` brut ;
//! - les clients n'envoient que des **demandes** ([`DemandeCouleur`]), validées par l'autorité.

use bevy::prelude::*;
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};

/// Nombre de couleurs de la palette : une demande hors de `0..NOMBRE_COULEURS` est rejetée.
pub const NOMBRE_COULEURS: u8 = 8;

/// Canal des événements de jeu : fiable et ordonné (canal « Events » de la spec).
pub struct CanalEvenements;

/// Identifiant réseau stable d'un cube, attribué par l'autorité.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IdCube(pub u16);

/// Couleur d'un cube : indice dans la palette (`0..NOMBRE_COULEURS`).
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CouleurCube(pub u8);

/// Demande d'un client (invité ou hôte joueur) : changer la couleur d'un cube.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DemandeCouleur {
    /// Cube visé.
    pub cube: IdCube,
    /// Couleur voulue (validée par l'autorité).
    pub couleur: u8,
}

/// Enregistre le protocole. À ajouter **après** les plugins client / serveur de lightyear.
pub struct ProtocolePlugin;

impl Plugin for ProtocolePlugin {
    fn build(&self, app: &mut App) {
        app.add_channel::<CanalEvenements>(ChannelSettings {
            mode: ChannelMode::OrderedReliable(ReliableSettings::default()),
            ..default()
        })
        .add_direction(NetworkDirection::Bidirectional);

        app.register_message::<DemandeCouleur>()
            .add_direction(NetworkDirection::ClientToServer);

        app.component::<IdCube>().replicate();
        app.component::<CouleurCube>().replicate();
    }
}
