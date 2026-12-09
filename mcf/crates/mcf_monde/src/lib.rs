//! Monde jouable construit depuis un projet de carte `mcf_carte` (`mcf/docs/mcf-monde.md`). Une seule façon de
//! passer d'une carte à un monde, partagée par l'éditeur, le client et le serveur dédié.
//!
//! Étape 1 (cette version, sans rendu) : hauteur et normale du sol affiché, eau (mer, rivières), nature du sol,
//! adhérence, blocs de la grille fixe, identifiants stables (unicité entre collections vérifiée au chargement, table
//! des correspondances lue), sol des véhicules (feature `vehicule`, par défaut). Ensuite : empreinte du contenu
//! (B-01), marqueurs de jeu (B-02), quartiers et zones typées (B-08).
//!
//! Modèle de permissions : `mcf_monde` lit une carte (et son dossier) ; il n'écrit rien, n'ouvre aucune connexion et
//! ne garde aucune donnée de joueur. Menaces : voir la spec (fichiers piégés : validation de `mcf_carte` reprise
//! telle quelle, clés JSON en double refusées, plafonds de la table des correspondances).

mod eau;
mod marqueurs;
mod monde;
mod nature;
mod quartiers;
#[cfg(feature = "rendu")]
pub mod rendu;
mod routes;
#[cfg(feature = "vehicule")]
mod vehicule;

pub use eau::{Eau, GenreEau};
pub use marqueurs::MarqueurMonde;
pub use mcf_carte::EmpreinteContenu;
pub use mcf_carte::{Densite, Famille};
pub use monde::{
    BlocId, COUVERTURE_DOMINANTE, Correspondance, ErreurMonde, GenreId, Monde, Options,
    PROFONDEUR_PEU_PROFONDE_M,
};
pub use nature::NatureSol;
pub use quartiers::{CELLULE_QUARTIERS_M, OrigineQuartier, QuartierMonde};
pub use routes::CELLULE_M;
#[cfg(feature = "vehicule")]
pub use vehicule::SolMonde;

#[cfg(test)]
mod tests;
