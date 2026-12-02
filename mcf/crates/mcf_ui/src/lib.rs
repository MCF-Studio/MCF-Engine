//! Interfaces MCF (spec `docs/SPEC_EDITEUR_INTERFACES.md`).
//!
//! - [`format`] : le format `*.mcfui.json` (v1), validation stricte, lecture / écriture texte ;
//! - [`projet`] : un dossier projet (`interfaces/`, `interfaces/images/`), liste, création, renommage, duplication,
//!   corbeille, images PNG contrôlées ;
//! - `rendu` (fonctionnalité `rendu`) : instanciation en `bevy_ui`, partagée par l'éditeur et le jeu.
//!
//! Sans la fonctionnalité `rendu`, ce crate ne dépend pas de Bevy.

#[cfg(feature = "rendu")]
pub mod controles;
pub mod format;
pub mod projet;
#[cfg(feature = "rendu")]
pub mod rendu;

pub use format::{
    Alignement, AlignementTexte, Barre, Bouton, Case, Choix, Contenu, Couleur, Curseur, Disposition, Element,
    Filtre, IdEntite, ImageUi, Interface, Onglets, Panneau, Saisie, Sens, Texte, Vertical,
};
pub use projet::Projet;
