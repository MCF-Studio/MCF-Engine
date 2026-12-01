//! Scènes MCF (spec `docs/SPEC_GESTIONNAIRE_SCENES.md`).
//!
//! - [`format`] : le format `*.mcfscene.json` (v1), validation stricte, lecture / écriture texte ;
//! - [`projet`] : un dossier projet (`scenes/`), liste, création, renommage, duplication, corbeille, prefabs ;
//! - `rendu` (fonctionnalité `rendu`) : instanciation dans Bevy, partagée par l'éditeur et le jeu.
//!
//! Sans la fonctionnalité `rendu`, ce crate ne dépend pas de Bevy (serveur, outils en ligne de commande).

pub mod format;
pub mod projet;
#[cfg(feature = "rendu")]
pub mod rendu;

pub use format::{
    Apparition, CameraScene, Collision, Comportement, Entite, Forme, GenreCollision, GenreLumiere, IdEntite,
    Lumiere, Scene, Valeur,
};
pub use projet::{Projet, SceneResolue};
