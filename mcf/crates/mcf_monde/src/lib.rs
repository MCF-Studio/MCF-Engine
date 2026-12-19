//! Monde jouable construit depuis un projet de carte `mcf_carte` (`mcf/docs/mcf-monde.md`). Une seule façon de
//! passer d'une carte à un monde, partagée par l'éditeur, le client et le serveur dédié.
//!
//! Étape 1 (cette version, sans rendu) : hauteur et normale du sol affiché, eau (mer, rivières), nature du sol,
//! adhérence, blocs de la grille fixe, identifiants stables (unicité entre collections vérifiée au chargement, table
//! des correspondances lue), sol des véhicules (feature `vehicule`, par défaut). Ensuite : empreinte du contenu
//! (B-01), marqueurs de jeu (B-02), quartiers et zones typées (B-08), sol à plusieurs niveaux et collisions (B-03,
//! étape a : `sol_sous`, `rayon`, `terrain_troue`, `collisions_bloc` ; étape b : maillages `-col` des bâtiments modélisés,
//! lus par [`glb`], portes à part avec `portes` : une boîte orientée par porte), graphe des piétons (B-07 : trottoirs, coins, passages, plus court
//! chemin, destination tirée d'une graine), graphe de circulation (B-06 : voies par sens, mouvements aux carrefours,
//! priorités, feux, voie la plus proche, voies d'un bloc), bâti et décor pour le rendu (B-05 : `batiments`, `decor`,
//! `fiche`, `fichier_decor`).
//!
//! Modèle de permissions : `mcf_monde` lit une carte (et son dossier) ; il n'écrit rien, n'ouvre aucune connexion et
//! ne garde aucune donnée de joueur. Menaces : voir la spec (fichiers piégés : validation de `mcf_carte` reprise
//! telle quelle, clés JSON en double refusées, plafonds de la table des correspondances).

mod circulation;
mod collisions;
mod commun;
mod decor;
pub mod distances;
mod eau;
pub mod flux;
pub mod fondations;
pub mod glb;
mod marqueurs;
mod modeles;
mod monde;
mod nature;
mod panneaux;
mod pietons;
mod portes;
mod quartiers;
#[cfg(feature = "rendu")]
pub mod rendu;
mod routes;
#[cfg(feature = "vehicule")]
mod vehicule;

pub use circulation::{
    BilanCirculation, BrasCirculation, CarrefourCirculation, GenreMouvement, GrapheCirculation,
    LimitesCirculation, MODELE_FEU, Mouvement, OptionsCirculation, PAS_VOIE_M, Priorite, RAYON_FEU_M,
    RAYON_PROCHE_MAX_M, RegleClasse, ReglesClasse, Sens, Voie, VoieId, VoieProche,
};
pub use collisions::{
    CELLULE_COLLISION_M, COS_PENTE_SOL_MAX, CollisionsBloc, ContactSol, Impact, Limites, MARGE_PERCAGE_M,
    MAX_BLOCS_PAR_TRIANGLE, PROFONDEUR_CAVITE_M, Role, Roles, SourceSol, TriangleCollision, portes_posees,
};
pub use decor::{DOSSIER_BIBLIOTHEQUE, FICHIER_BIBLIOTHEQUE};
pub use eau::{Eau, GenreEau};
pub use glb::LimitesGlb;
pub use marqueurs::MarqueurMonde;
pub use mcf_carte::EmpreinteContenu;
pub use mcf_carte::{Densite, Famille};
pub use modeles::{FICHIER_CATALOGUE, lire_portes_modele};
pub use monde::{
    BlocId, COUVERTURE_DOMINANTE, Correspondance, ErreurMonde, GenreId, Monde, Options,
    PROFONDEUR_PEU_PROFONDE_M,
};
pub use nature::NatureSol;
pub use panneaux::{PANNEAUX_PAR_MONDE_MAX, PanneauCollision};
pub use pietons::{
    AretePieton, BilanPietons, Chemin, GenreArete, GraphePietons, LimitesPietons, MARGE_NIVEAU_M,
    PAS_TROTTOIR_M,
};
pub use portes::{ContactObb, MouvementPorte, Obb, PorteCollision};
pub use quartiers::{CELLULE_QUARTIERS_M, MAX_GRANDS_QUARTIERS, OrigineQuartier, QuartierMonde};
pub use routes::CELLULE_M;
#[cfg(feature = "vehicule")]
pub use vehicule::SolMonde;

#[cfg(test)]
mod tests;
