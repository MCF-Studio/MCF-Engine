//! Rendu du monde (feature `rendu`, Bevy) — étape 3 de `mcf/docs/mcf-monde.md`.
//!
//! Cette partie : le terrain 3D (morceaux grossiers sur toute la carte, tuiles fines autour de l'œil). Le revêtement
//! (routes, peinture du sol) reste pour l'instant un matériau de l'hôte, branché par l'emprise de chaque morceau
//! ([`EmpriseTerrain`]) ; le bâti et le décor viennent à l'étape 4.

mod maillage;
mod terrain;

use std::sync::Arc;

use bevy::prelude::*;

pub use maillage::{
    DecoupeMorceau, TUILE, echantillons, lin_f, maillage_morceau, maillage_morceau_3d, maillage_plan,
    morceaux_terrain, recentrer, rect_morceau, tangente, tangente_sol, teinte_terrain,
};
pub use terrain::{
    EmpriseTerrain, McfTerrainPlugin, MorceauGrossier, Oeil, PORTEE_FIN_M, SourceTerrain, TUILES_PAR_IMAGE,
    TerrainRendu, TerrainSet, TuileFine, VueTerrain, portee_grossier,
};

use crate::Monde;

/// Le monde affiché par le jeu (immuable : partagé sans copie avec la physique et le réseau).
#[derive(Resource, Clone)]
pub struct MondeCharge(pub Arc<Monde>);

impl SourceTerrain for MondeCharge {
    fn terrain(&self) -> Option<VueTerrain<'_>> {
        Some(VueTerrain {
            relief: self.0.terrain(),
            eau: self.0.niveau_eau(),
            // Les grottes ne sont pas encore dans `Monde` (étape 2) : terrain non percé.
            grottes: Vec::new(),
        })
    }
}
