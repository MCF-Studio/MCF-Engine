//! Simulation qui fait autorité pour la scène de cubes : n'existe que sur l'hôte ou le serveur dédié.
//!
//! Le joueur hôte n'a **aucun raccourci** : ses demandes arrivent par le même `MessageReceiver` que
//! celles des invités et passent par la même validation (spec §8).

use bevy::prelude::*;
use lightyear::prelude::*;

use crate::protocole::{CouleurCube, DemandeCouleur, IdCube, NOMBRE_COULEURS};

/// Nombre maximal de demandes traitées par lien et par image ; au-delà, elles sont rejetées.
pub const MAX_DEMANDES_PAR_LIEN: usize = 16;

/// Nombre de ticks de simulation appliqués à ce cube (côté autorité uniquement, non répliqué).
///
/// Sert à prouver l'absence de double simulation en mode hôte : il doit rester égal à
/// [`TicksServeur`].
#[derive(Component, Default, Debug)]
pub struct TicksSimules(pub u32);

/// Nombre de ticks à pas fixe exécutés par l'autorité.
#[derive(Resource, Default, Debug)]
pub struct TicksServeur(pub u32);

/// Bilan des demandes reçues par l'autorité.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatsDemandes {
    /// Demandes valides appliquées.
    pub acceptees: u32,
    /// Demandes rejetées (cube inconnu, couleur hors palette, quota dépassé).
    pub rejetees: u32,
}

/// Systèmes de l'autorité : simulation à pas fixe et application des demandes validées.
pub struct AutoriteCubesPlugin;

impl Plugin for AutoriteCubesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TicksServeur>()
            .init_resource::<StatsDemandes>()
            .add_systems(FixedUpdate, (compter_tick, simuler_cubes))
            .add_systems(Update, appliquer_demandes);
    }
}

/// Crée `nombre` cubes répliqués vers tous les clients, couleur 0, identifiants `0..nombre`.
pub fn creer_cubes(commands: &mut Commands, nombre: u16) {
    for i in 0..nombre {
        commands.spawn((
            IdCube(i),
            CouleurCube(0),
            TicksSimules::default(),
            Replicate::to_clients(NetworkTarget::All),
        ));
    }
}

fn compter_tick(mut ticks: ResMut<TicksServeur>) {
    ticks.0 += 1;
}

/// Simulation minimale : un tick par cube et par pas fixe.
fn simuler_cubes(mut cubes: Query<&mut TicksSimules, With<IdCube>>) {
    for mut ticks in &mut cubes {
        ticks.0 += 1;
    }
}

fn appliquer_demandes(
    mut liens: Query<(Entity, &mut MessageReceiver<DemandeCouleur>)>,
    mut cubes: Query<(&IdCube, &mut CouleurCube)>,
    mut stats: ResMut<StatsDemandes>,
) {
    for (lien, mut recepteur) in &mut liens {
        for (rang, demande) in recepteur.receive().enumerate() {
            if rang >= MAX_DEMANDES_PAR_LIEN {
                stats.rejetees += 1;
                continue;
            }
            if demande.couleur >= NOMBRE_COULEURS {
                debug!("lien {lien} : couleur hors palette ({})", demande.couleur);
                stats.rejetees += 1;
                continue;
            }
            match cubes.iter_mut().find(|(id, _)| **id == demande.cube) {
                Some((_, mut couleur)) => {
                    couleur.set_if_neq(CouleurCube(demande.couleur));
                    stats.acceptees += 1;
                }
                None => {
                    debug!("lien {lien} : cube inconnu ({:?})", demande.cube);
                    stats.rejetees += 1;
                }
            }
        }
    }
}
