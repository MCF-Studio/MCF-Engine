//! Rendu des véhicules (feature `rendu`) : roues qui tournent, braquent et suivent leur suspension.
//!
//! Une roue visible est un enfant direct de l'entité du véhicule portant [`RoueVisuelle`] (index de la roue dans
//! [`crate::Vehicule::roues`]) ; son modèle est orienté comme une roue au repos (axe le long de X).

use bevy::prelude::*;

use crate::VehiculeSimule;

/// Roue visible : index de la roue simulée.
#[derive(Component, Debug, Clone, Copy)]
pub struct RoueVisuelle(pub usize);

/// Rendu des véhicules.
pub struct McfVehiculeRenduPlugin;

impl Plugin for McfVehiculeRenduPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, placer_roues.before(TransformSystems::Propagate));
    }
}

/// Place chaque roue visible : centre (suspension comprise), braquage, rotation.
fn placer_roues(
    vehicules: Query<(&VehiculeSimule, &Children)>,
    mut roues: Query<(&RoueVisuelle, &mut Transform)>,
) {
    for (v, enfants) in &vehicules {
        for enfant in enfants {
            let Ok((roue, mut t)) = roues.get_mut(*enfant) else {
                continue;
            };
            let Some(r) = v.0.roues.get(roue.0) else {
                continue;
            };
            t.translation = v.0.centre_roue(roue.0);
            t.rotation = Quat::from_rotation_y(-r.braquage) * Quat::from_rotation_x(-r.angle);
        }
    }
}
