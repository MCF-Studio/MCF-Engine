//! Véhicules terrestres MCF : voitures, camions et remorques, motos, sur une base commune réglée par données.
//!
//! Spec : `mcf/docs/vehicule.md`. Repère du véhicule : Y en haut, **avant = −Z**, droite = +X, mètres.
//!
//! - Réglages d'un modèle : [`Fiche`] (`<modele>.vehicule.json`, validation stricte).
//! - Simulation sans ECS : [`Vehicule::avancer`] (sous-pas, implicite pour les roues et l'embrayage).
//! - ECS ([`McfVehiculePlugin`], sans rendu, aussi pour le serveur) : composants [`VehiculeSimule`],
//!   [`Commandes`], [`Preferences`], [`Feux`], intégrés en `FixedUpdate`, `Transform` recopié.
//! - Effets ([`effets`]) : fumée de burn, moteur chaud (air qui tremble au-dessus du capot), poussière et eau des
//!   roues ; `McfVehiculeEffetsPlugin` avec la feature `rendu`.

pub mod effets;
#[cfg(feature = "rendu")]
pub mod entree;
pub mod feux;
pub mod fiche;
#[cfg(feature = "rendu")]
pub mod manette;
pub mod physique;
pub mod pneu;
#[cfg(feature = "rendu")]
pub mod rendu;
pub mod sol;
pub mod surface;
pub mod transmission;

use std::sync::Arc;

use bevy::prelude::*;

pub use feux::{Clignotant, Feux, Phares, RoleFeu};
pub use fiche::{ErreurFiche, Fiche, identifiants_des_sockets};
pub use physique::{Aides, Commandes, EtatDynamique, EtatInvalide, EtatRoue, Preferences, Roue, Vehicule};
pub use sol::{Boite, Contact, PlanDecor, Sol, SolAvecBoites, SolHauteur, SolPlan, plan_boite_contre_boite};
pub use surface::EtatSurface;
pub use transmission::{ModeBoite, Transmission};

pub use effets::SurfaceEffets;
#[cfg(feature = "rendu")]
pub use effets::{EffetsVehicule, McfVehiculeEffetsPlugin, ReglagesEffetsVehicule, SolEffets};
#[cfg(feature = "rendu")]
pub use entree::{EntreesConduite, McfVehiculeEntreesPlugin, PiloteLocal, ReglagesEntree};
#[cfg(feature = "rendu")]
pub use manette::{ChoixManette, ManetteActive, ManetteActivePlugin};
#[cfg(feature = "rendu")]
pub use rendu::{
    FeuxModeleConstruits, McfVehiculeFeuxPlugin, McfVehiculeRenduPlugin, ModeleFeux, RoueVisuelle,
    VehiculeAuto, VehiculeConstruit,
};

/// Véhicule simulé par le plugin.
#[derive(Component, Debug, Clone)]
#[require(Commandes, Preferences, Feux, Transform)]
pub struct VehiculeSimule(pub Vehicule);

impl VehiculeSimule {
    /// Véhicule d'une fiche, posé à `origine` (au sol) avec l'orientation `rotation`.
    pub fn nouveau(fiche: Arc<Fiche>, origine: Vec3, rotation: Quat) -> Self {
        Self(Vehicule::nouveau(fiche, origine, rotation))
    }
}

impl Component for Commandes {
    const STORAGE_TYPE: bevy::ecs::component::StorageType = bevy::ecs::component::StorageType::Table;
    type Mutability = bevy::ecs::component::Mutable;
}

impl Component for Preferences {
    const STORAGE_TYPE: bevy::ecs::component::StorageType = bevy::ecs::component::StorageType::Table;
    type Mutability = bevy::ecs::component::Mutable;
}

/// Sol vu par les véhicules du plugin. Par défaut un plan à 0 m ; le jeu le remplace (terrain, collisions).
#[derive(Resource)]
pub struct SolVehicules(pub Box<dyn Sol + Send + Sync>);

impl Default for SolVehicules {
    fn default() -> Self {
        Self(Box::new(SolPlan::default()))
    }
}

/// Véhicule avancé par le jeu lui-même, pas par le plugin : par exemple un pas de [`Vehicule::avancer`] par entrée
/// réseau (serveur), ou le rejeu de la prédiction (client). Le plugin ne l'intègre pas et ne recopie pas son
/// `Transform` (le jeu le fait), mais il tient toujours ses feux.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PiloteExterne;

/// Systèmes de la simulation des véhicules (`FixedUpdate`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SimulationVehicules;

/// Physique des véhicules (sans rendu : utilisable par le serveur dédié).
pub struct McfVehiculePlugin;

impl Plugin for McfVehiculePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SolVehicules>().add_systems(
            FixedUpdate,
            (simuler, feux::mettre_a_jour_feux)
                .chain()
                .in_set(SimulationVehicules),
        );
    }
}

/// Avance chaque véhicule d'un pas fixe et recopie son `Transform` (sauf les véhicules [`PiloteExterne`]).
fn simuler(
    temps: Res<Time>,
    sol: Res<SolVehicules>,
    mut vehicules: Query<
        (&mut VehiculeSimule, &Commandes, &Preferences, &mut Transform),
        Without<PiloteExterne>,
    >,
) {
    let dt = temps.delta_secs();
    for (mut v, commandes, preferences, mut transform) in &mut vehicules {
        v.0.avancer(dt, *commandes, preferences, sol.0.as_ref());
        transform.translation = v.0.origine();
        transform.rotation = v.0.rotation;
    }
}
