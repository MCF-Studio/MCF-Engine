//! Rendu du monde (feature `rendu`, Bevy) — étape 3 de `mcf/docs/mcf-monde.md`.
//!
//! - Le terrain 3D (morceaux grossiers sur toute la carte, tuiles fines autour de l'œil) : [`McfTerrainPlugin`].
//! - Son revêtement (routes et peinture du sol, B-04) : fonctions de [`revetement`], partagées avec l'éditeur, et
//!   [`McfRevetementPlugin`] pour le jeu. Les deux passent par le matériau météo de `mcf_meteo`, branché par
//!   l'emprise de chaque morceau ([`EmpriseTerrain`]).
//! - Le bâti et le décor (B-05) : pose et géométrie des blocs dans [`bati`], partagées avec l'éditeur, et
//!   [`McfBatiPlugin`] pour le jeu (blocs, modèles des bâtiments et du décor autour de l'œil du terrain).
//! - La lueur de la ville au-dessus des quartiers éclairés (E10, étape 2) : [`lueur`], zones tirées du bâti.
//! - La végétation peinte (N5) : [`McfNaturePlugin`], le même pour l'éditeur et le jeu ([`nature`]).

pub mod bati;
pub mod budget;
pub mod feuillage;
pub mod fusion;
pub mod imposteurs;
pub mod instances;
pub mod lod_auto;
pub mod lueur;
mod maillage;
pub mod mipmaps_modeles;
pub mod nature;
pub mod revetement;
mod terrain;
mod tunnel;

use std::sync::Arc;

use bevy::prelude::*;

pub use bati::{
    BatiJeu, FiltreBati, McfBatiPlugin, ModeleBatiment, ModeleDecor, NoeudModele, ReglagesBati,
    portees_bandes, portees_bandes_croise_max,
};
pub use fusion::{BilanFusion, McfFusionPlugin, ModeleAFusionner, ModeleSansScene, ReglagesFusion};
pub use lod_auto::{LodAuto, McfLodAutoPlugin, ReglagesLod};
pub use lueur::McfLueurPlugin;
pub use maillage::{
    DecoupeMorceau, PERIODE_UV_M, RepereMaillage, TUILE, echantillons, lin_f, maillage_morceau,
    maillage_morceau_3d, maillage_morceau_3d_local, maillage_plan, morceaux_terrain, recentrer, rect_morceau,
    repetition_valide, tangente, tangente_sol, tangentes_par_uv, teinte_terrain,
};
pub use mipmaps_modeles::{DossiersModeles, McfMipmapsModelesPlugin, MipmapsModeles};
pub use nature::{
    CatalogueNature, Instantane, McfNaturePlugin, NatureFlux, NatureSet, OeilNature, PlanteNature,
    ReglagesNature, SourceNature,
};
pub use revetement::{
    McfRevetementPlugin, ReglagesRevetement, RevetementJeu, mipmaps, mipmaps_decoupe, tampon_routes,
};
pub use terrain::{
    EmpriseTerrain, McfTerrainPlugin, MorceauGrossier, Oeil, PORTEE_FIN_M, SourceTerrain, TUILES_PAR_IMAGE,
    TerrainRendu, TerrainSet, TuileFine, VueTerrain, portee_grossier,
};
pub use tunnel::oeil_promenade;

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
