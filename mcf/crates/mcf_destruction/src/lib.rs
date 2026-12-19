//! Destruction du décor de MCF Engine (`mcf/docs/destruction.md`, `mcf/docs/objets-dynamiques.md`).
//!
//! Un objet du décor est `fixe`, `cassable` ou `mobile`. Sa classe et ses réglages viennent de la fiche
//! `<modele>.objet.json`, voisine du `.glb`. Le serveur décide la rupture ; le client affiche.
//!
//! Étapes du lot 1 (une par module) :
//! - [`fiche`] : lecture stricte de la fiche (fichier **non fiable**) ;
//! - [`definition`] : fiche et pièces du modèle `.glb` (`-col`, `MORCEAU_<n>`, `SOCLE`, `SOCK_LUMIERE`), vérifiées
//!   ensemble ; boîtes, masses, sockets ;
//! - [`fixture`] : modèles `.glb` d'essai écrits par le code (les assets de la bibliothèque n'ont pas encore les
//!   pièces du contrat) ;
//! - [`etat`] : état décidé par le serveur ; table bornée des objets modifiés, génération, révision, événements
//!   neutres, remise à l'état de la carte ;
//! - [`obstacles`] : décor cassable vu par les véhicules (enveloppe du trait `Sol` de `mcf_vehicule`), épisode de
//!   choc, rupture au même pas fixe ;
//! - [`corps`] : corps des pièces détachées ; chute, sommeil, budget, pièce endormie poussée par un véhicule ;
//! - [`reseau`] : trames d'octets bornées entre le serveur et les clients, versions, zones d'intérêt, lecteur
//!   strict (données **non fiables**) ; sans transport, le jeu porte les trames dans son protocole ;
//! - [`vitrine`] : panneaux cassables des bâtiments ; identité, obstacle des véhicules, passage du piéton ;
//! - `rendu` (feature `rendu`, fausse par défaut) : affichage de l'état chez le client ; pièces déplacées et
//!   lissées, lumière de la fiche, vitrines masquées, éclats. Il lit seulement le [`Recepteur`] du client.

pub mod corps;
pub mod definition;
pub mod etat;
pub mod fiche;
pub mod fixture;
pub mod obstacles;
#[cfg(feature = "rendu")]
pub mod rendu;
pub mod reseau;
pub mod vitrine;

pub use corps::{CompteursCorps, Corps, PasCorps, ReglagesCorps, identifiant_plan};

pub use definition::{
    CauseDefinition, Definition, ErreurDefinition, MorceauDefinition, Piece, SocketLumiere, SocleDefinition,
};

pub use etat::{
    Cause, ErreurEtat, EtatMorceau, EtatObjet, Evenement, Fonction, Ligne, PIECE_PANNEAU, PoseMorceau,
    Publication, Rupture, TableEtats, Version,
};

pub use vitrine::{ErreurVitrine, Panneau, Vitrines, id_panneau};

pub use obstacles::{
    ErreurObstacle, Obstacles, Placement, ReglagesDestruction, RuptureDuPas, SolDestruction, avertissement,
    publier,
};

#[cfg(feature = "rendu")]
pub use rendu::{
    ChocRecu, CompteursRendu, Eclat, EtatClient, LampeDeFiche, McfDestructionRenduPlugin, ModelesCassables,
    QualiteEclats, ReglagesRenduDestruction, RenduDestructionSet,
};

pub use reseau::{
    Cellule, CompteursDiffusion, CompteursRecepteur, Diffusion, EffetChoc, ErreurReseau, ErreurTrame,
    IdClient, LigneClient, Modifies, Recepteur, Recu, Trames, graine_effet,
};

pub use fiche::{
    Classe, Comportement, CorpsFiche, ErreurFiche, Fiche, LumiereFiche, Materiau, chemin_fiche, lire_voisine,
};
