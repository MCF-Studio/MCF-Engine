//! Véhicules terrestres MCF : voitures, camions et remorques, motos, sur une base commune réglée par données.
//!
//! Spec : `mcf/docs/vehicule.md`. Repère du véhicule : Y en haut, **avant = −Z**, droite = +X, mètres.
//!
//! - Réglages d'un modèle : [`Fiche`] (`<modele>.vehicule.json`, validation stricte).
//! - Simulation sans ECS : [`avancer_monde`] (tous les véhicules au même sous-pas, contacts entre caisses) ou
//!   [`Vehicule::avancer`] (un seul) ; sous-pas, implicite pour les roues et l'embrayage.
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
pub use physique::{
    Aides, AutreChoc, ChocVehicule, Commandes, EntreeVehicule, EtatDynamique, EtatInvalide, EtatRoue,
    Preferences, Roue, Vehicule, avancer_monde,
};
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

/// Véhicule avancé par le jeu lui-même, pas par le plugin : par exemple un pas de [`avancer_monde`] par entrée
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
        app.init_resource::<SolVehicules>()
            .add_message::<ChocSimule>()
            .add_systems(
                FixedUpdate,
                (simuler, feux::mettre_a_jour_feux)
                    .chain()
                    .in_set(SimulationVehicules),
            );
    }
}

/// Identifiant réseau stable d'un véhicule : ordre de la résolution des contacts dans [`avancer_monde`], le même
/// sur le serveur et sur le client. À mettre sur tous les véhicules ou sur aucun : sans lui, le plugin prend les
/// bits de l'`Entity` (ordre stable sur une seule machine seulement).
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IdVehicule(pub u64);

/// Choc d'un véhicule du plugin pendant un pas fixe ([`ChocVehicule`] : le plus fort du pas). Sans
/// [`IdVehicule`], `AutreChoc::Vehicule(id)` contient les bits de l'`Entity` de l'autre véhicule
/// (`Entity::from_bits`).
#[derive(Message, Debug, Clone, Copy)]
pub struct ChocSimule {
    /// Véhicule qui reçoit le choc.
    pub vehicule: Entity,
    /// Le choc.
    pub choc: ChocVehicule,
}

/// Avance tous les véhicules d'un pas fixe, ensemble ([`avancer_monde`] : contacts entre caisses), et recopie leur
/// `Transform`, puis publie leurs chocs ([`ChocSimule`]). Les véhicules [`PiloteExterne`] n'y sont pas : le jeu
/// les avance lui-même.
fn simuler(
    temps: Res<Time>,
    sol: Res<SolVehicules>,
    mut chocs: MessageWriter<ChocSimule>,
    mut vehicules: Query<
        (
            Entity,
            Option<&IdVehicule>,
            &mut VehiculeSimule,
            &Commandes,
            &Preferences,
            &mut Transform,
        ),
        Without<PiloteExterne>,
    >,
) {
    let dt = temps.delta_secs();
    let mut liste: Vec<_> = vehicules.iter_mut().collect();
    let mut entrees: Vec<EntreeVehicule> = liste
        .iter_mut()
        .map(|(entite, id, v, commandes, preferences, _)| EntreeVehicule {
            id: id.map_or(entite.to_bits(), |i| i.0),
            vehicule: &mut v.0,
            commandes: **commandes,
            preferences,
        })
        .collect();
    avancer_monde(dt, &mut entrees, sol.0.as_ref());
    drop(entrees);
    for (entite, _, v, _, _, transform) in &mut liste {
        transform.translation = v.0.origine();
        transform.rotation = v.0.rotation;
        if let Some(choc) = v.0.choc {
            chocs.write(ChocSimule {
                vehicule: *entite,
                choc,
            });
        }
    }
}
