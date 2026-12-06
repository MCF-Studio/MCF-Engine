//! Vol MCF : hélicoptère d'abord, avions ensuite, sur un noyau commun réglé par données.
//!
//! Spec : `mcf/docs/vol.md` (chantier E-12). Repère de l'appareil : Y en haut, **avant = −Z**, droite = +X, mètres ;
//! origine du modèle sous le rotor, au niveau des patins.
//!
//! - Réglages d'un modèle : [`FicheVol`] (`<modele>.vol.json`, validation stricte).
//! - Noyau : [`corps`] (corps rigide 6 DDL), [`atmosphere`] (densité ISA), effecteurs : [`rotor`] ; cellule et
//!   patins dans [`appareil`].
//! - Simulation sans ECS : [`Appareil::avancer`] (sous-pas de 2 ms, rejeu identique, états non finis rattrapés).
//! - ECS ([`McfVolPlugin`], sans rendu, aussi pour le serveur) : composants [`AppareilVol`], [`CommandesVol`],
//!   [`NiveauAide`], [`FeuxVol`], intégrés en `FixedUpdate` sur le même sol que les voitures
//!   (`mcf_vehicule::SolVehicules`).
//! - Feature `rendu` : [`rendu`] (rotors nets / flous, feux, depuis le modèle glTF) et [`entree`] (clavier, manette).

pub mod aides;
pub mod appareil;
pub mod atmosphere;
pub mod corps;
#[cfg(feature = "rendu")]
pub mod entree;
pub mod fiche;
#[cfg(feature = "rendu")]
pub mod rendu;
pub mod rotor;

use std::sync::Arc;

use bevy::prelude::*;
use mcf_vehicule::SolVehicules;

pub use aides::NiveauAide;
pub use appareil::{Appareil, CommandesVol, Mesures, Pilotage};
pub use fiche::{ErreurFiche, FicheVol, Sens};

/// Appareil simulé par le plugin.
#[derive(Component, Debug, Clone)]
#[require(CommandesVol, NiveauAide, FeuxVol, Transform)]
pub struct AppareilVol(pub Appareil);

impl AppareilVol {
    /// Appareil d'une fiche, posé à `origine` avec l'orientation `rotation`.
    pub fn nouveau(fiche: Arc<FicheVol>, origine: Vec3, rotation: Quat, rotor_lance: bool) -> Self {
        Self(Appareil::nouveau(fiche, origine, rotation, rotor_lance))
    }
}

/// Feux de l'appareil, choisis par le pilote (état du jeu, partagé en réseau plus tard ; le rendu les montre).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeuxVol {
    /// Feux de navigation (position).
    pub navigation: bool,
    /// Feu à éclats anticollision.
    pub anticollision: bool,
    /// Phare d'atterrissage.
    pub phare: bool,
}

impl Default for FeuxVol {
    /// Navigation et anticollision allumés, phare éteint (usage courant de jour comme de nuit).
    fn default() -> Self {
        Self {
            navigation: true,
            anticollision: true,
            phare: false,
        }
    }
}

/// Systèmes de la simulation du vol (`FixedUpdate`).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SimulationVol;

/// Physique du vol (sans rendu : utilisable par le serveur dédié).
pub struct McfVolPlugin;

impl Plugin for McfVolPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SolVehicules>()
            .add_systems(FixedUpdate, simuler.in_set(SimulationVol));
    }
}

/// Avance chaque appareil d'un pas fixe et recopie son `Transform`.
fn simuler(
    temps: Res<Time>,
    sol: Res<SolVehicules>,
    mut appareils: Query<(&mut AppareilVol, &CommandesVol, &NiveauAide, &mut Transform)>,
) {
    let dt = temps.delta_secs();
    for (mut a, commandes, niveau, mut transform) in &mut appareils {
        a.0.avancer(dt, *commandes, *niveau, sol.0.as_ref());
        transform.translation = a.0.origine();
        transform.rotation = a.0.corps.rotation;
    }
}
