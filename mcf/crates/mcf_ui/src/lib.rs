//! Interfaces MCF (spec `docs/SPEC_EDITEUR_INTERFACES.md`).
//!
//! - [`format`] : le format `*.mcfui.json` (v1), validation stricte, lecture / écriture texte ;
//! - [`projet`] : un dossier projet (`interfaces/`, `interfaces/images/`), liste, création, renommage, duplication,
//!   corbeille, images PNG contrôlées ;
//! - `rendu` (fonctionnalité `rendu`) : instanciation en `bevy_ui`, partagée par l'éditeur et le jeu.
//!
//! Sans la fonctionnalité `rendu`, ce crate ne dépend pas de Bevy.

pub mod format;
pub mod projet;
#[cfg(feature = "rendu")]
pub mod rendu;

pub use format::{
    Alignement, AlignementTexte, Barre, Bouton, Contenu, Couleur, Disposition, Element, IdEntite, ImageUi, Interface,
    Panneau, Sens, Texte, Vertical,
};
pub use projet::Projet;
