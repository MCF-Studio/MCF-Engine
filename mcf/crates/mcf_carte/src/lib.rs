//! Projet de carte MCF (ADR-0001, `docs/SPEC_CONCEPTION_CARTE_2D_3D.md`) : sources (manifeste, relief, réseau,
//! quartiers, bâti, calques d'objets), dérivés (géométrie, îlots, dessin routier, terrain), historique, fichiers validés
//! et exports. Sans Bevy : l'éditeur, le serveur et les outils en ligne de commande partagent ce crate.

pub mod batiments;
pub mod bibliotheque;
pub mod carte;
pub mod carte_de_test;
pub mod catalogue;
pub mod contours;
pub mod controle;
pub mod conversion;
pub mod correspondances;
pub mod decor;
pub mod empreinte;
pub mod export;
pub mod fondations;
pub mod gabarits;
pub mod geometrie;
pub mod graphe;
pub mod grille;
pub mod ids;
pub mod ilots;
pub mod io;
pub mod ligne_objets;
pub mod lotissement;
pub mod manifeste;
pub mod pack_marqueurs;
pub mod paysage;
pub mod peinture;
pub mod quartiers;
pub mod references;
pub mod releve;
pub mod relief;
pub mod relief_fichiers;
pub mod relief_image;
pub mod reseau;
pub mod routes_peintes;

pub use batiments::{Batiment, Fondation, GenreFondation, ModelePose, Origine, Transformation};
pub use bibliotheque::Bibliotheque;
pub use carte::{BilanHistorique, Carte, Derive, HISTORIQUE_OCTETS_MAX, Revisions, Sale, Transaction};
pub use catalogue::{CatalogueBatiments, Fiche};
pub use contours::{Contour, Contours, UsageContour};
pub use decor::ObjetDecor;
pub use empreinte::{EmpreinteContenu, empreinte_dossier};
pub use gabarits::{Densite, Famille, Gabarit, TableGabarits};
pub use geometrie::GeoReseau;
pub use graphe::{AreteGraphe, GrapheRoutier, Itineraire, NoeudGraphe};
pub use ids::Id;
pub use manifeste::Manifeste;
pub use paysage::Paysage;
pub use references::{ImageRgba, Reference, References};
pub use relief::{Pinceau, Relief};
pub use reseau::Reseau;
