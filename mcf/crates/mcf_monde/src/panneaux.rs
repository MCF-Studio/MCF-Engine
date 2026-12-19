//! Panneaux cassables des bâtiments modélisés (vitrines ; C-2026-12-19-F1, étape 8 ; `mcf/docs/destruction.md`
//! § 4.4) : UNE boîte orientée ([`Obb`]) par panneau, en coordonnées du monde, et son seuil de rupture.
//!
//! - Un panneau = un nœud du modèle qui porte l'extra `mcf_cassable` valide ([`crate::glb::PanneauGlb`]).
//! - Le monde liste les panneaux seulement s'il est construit avec [`crate::Options::panneaux_cassables`]. Leurs
//!   maillages sortent alors de l'index fixe : l'appelant (la couche de destruction, `mcf_destruction::vitrine`)
//!   tient l'état de chaque panneau et ajoute sa boîte à ses collisions tant qu'il est intact. Sans l'option, les
//!   mêmes maillages restent des murs fixes : un serveur ou un outil sans la couche n'a jamais de trou.
//! - L'état (intact, ouvert) appartient au jeu : le serveur décide et le réplique.
//! - Ordre de [`crate::Monde::panneaux`] : trié par (bâtiment, indice du nœud), le même chez le serveur et le client.

use mcf_carte::Id;

use crate::portes::Obb;

/// Panneaux cassables d'un monde. Au-delà, les panneaux en trop sont refusés : ils restent des murs fixes.
pub const PANNEAUX_PAR_MONDE_MAX: usize = 100_000;

/// Avis de refus gardés pour un monde, modèles compris par bâtiment (une carte piégée ne remplit pas la mémoire).
pub(crate) const AVIS_PANNEAUX_MONDE_MAX: usize = 256;

/// Panneau cassable d'un bâtiment modélisé : boîte du panneau intact, seuil, et de quoi retrouver le nœud visuel.
/// Identité : (`batiment`, `indice_noeud`).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PanneauCollision {
    /// Bâtiment.
    pub batiment: Id,
    /// Indice du nœud dans le `.glb` du modèle (`nodes[k]`).
    pub indice_noeud: usize,
    /// Nom du nœud dans le modèle (128 caractères au plus) : le nœud que le rendu masque quand le panneau est ouvert.
    pub noeud: String,
    /// Boîte de collision du panneau intact.
    pub obb: Obb,
    /// Impulsion qui casse le panneau (N·s), dans [`crate::glb::BORNES_SEUIL_PANNEAU_NS`].
    pub seuil_rupture_ns: f64,
}

impl PanneauCollision {
    /// Panneau donné par l'appelant (outil, test). Un monde construit les siens : [`crate::Monde::panneaux`].
    pub fn nouveau(
        batiment: Id,
        indice_noeud: usize,
        noeud: impl Into<String>,
        obb: Obb,
        seuil_rupture_ns: f64,
    ) -> Self {
        PanneauCollision {
            batiment,
            indice_noeud,
            noeud: noeud.into(),
            obb,
            seuil_rupture_ns,
        }
    }
}
