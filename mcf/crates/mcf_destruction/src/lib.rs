//! Destruction du décor de MCF Engine (`mcf/docs/destruction.md`, `mcf/docs/objets-dynamiques.md`).
//!
//! Un objet du décor est `fixe`, `cassable` ou `mobile`. Sa classe et ses réglages viennent de la fiche
//! `<modele>.objet.json`, voisine du `.glb`. Le serveur décide la rupture ; le client affiche.
//!
//! Étapes du lot 1 (une par module) :
//! - [`fiche`] : lecture stricte de la fiche (fichier **non fiable**) ;
//! - les modules suivants (`definition`, `etat`, `obstacles`, `corps`, `reseau`, `rendu`) arrivent avec leur étape.

pub mod fiche;

pub use fiche::{
    Classe, Comportement, CorpsFiche, ErreurFiche, Fiche, LumiereFiche, Materiau, chemin_fiche, lire_voisine,
};
