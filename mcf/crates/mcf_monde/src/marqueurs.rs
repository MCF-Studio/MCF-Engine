//! Marqueurs de jeu (besoin B-02 du jeu) : points d'apparition, comptoirs, garages… posés dans l'éditeur
//! (`paysage.json`, version 2). Le moteur valide les bornes (`mcf_carte::paysage`) ; le jeu décide du sens des types
//! et des propriétés.

use std::collections::BTreeMap;

use mcf_carte::Id;
use mcf_carte::paysage::Marqueur;
use mcf_carte::relief::Relief;
use mcf_geo::P2;

/// Un marqueur du monde, avec l'altitude du sol affiché sous lui.
#[derive(Debug, Clone, PartialEq)]
pub struct MarqueurMonde {
    /// Identifiant stable (le même d'une révision à l'autre de la carte).
    pub id: Id,
    /// Type de jeu (`apparition_joueur`, `comptoir`, `garage`…) ; vide : simple repère de l'éditeur.
    pub genre: String,
    /// Nom affiché dans l'éditeur.
    pub nom: String,
    /// Position au sol `(x, z)` (m).
    pub position: P2,
    /// Altitude du sol affiché en `position` (m), comme [`crate::Monde::hauteur`].
    pub altitude: f64,
    /// Lacet (degrés, [0 ; 360[), rotation autour de +Y ; à 0, l'avant regarde vers +Z (convention du décor).
    pub lacet_deg: f64,
    /// Propriétés clé → valeur, bornées par `mcf_carte::paysage` (32 au plus, clé ≤ 64 octets, valeur ≤ 256).
    pub proprietes: BTreeMap<String, String>,
}

impl MarqueurMonde {
    pub(crate) fn depuis(id: Id, m: &Marqueur, terrain: &Relief) -> Self {
        Self {
            id,
            genre: m.genre.clone(),
            nom: m.nom.clone(),
            position: m.position,
            altitude: terrain.hauteur_maillage(m.position),
            lacet_deg: m.lacet_deg,
            proprietes: m.proprietes.clone(),
        }
    }

    /// Valeur d'une propriété.
    pub fn propriete(&self, cle: &str) -> Option<&str> {
        self.proprietes.get(cle).map(String::as_str)
    }

    /// Avant du marqueur dans le plan `(x, z)` (vecteur unitaire), pour l'affichage et les outils.
    ///
    /// **Pas pour une décision du serveur** : `sin` et `cos` de std viennent de la bibliothèque C du système et
    /// peuvent différer au dernier bit entre Windows et Linux. Le serveur garde `lacet_deg` (valeur de la carte,
    /// identique partout) ou calcule avec une fonction déterministe (`libm`).
    pub fn direction(&self) -> P2 {
        let a = self.lacet_deg.to_radians();
        [a.sin(), a.cos()]
    }
}
