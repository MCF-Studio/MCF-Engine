//! Végétation par zones et par règles (chantier E-23, spec `mcf/docs/vegetation.md`).
//!
//! La carte garde des **règles** (zones, préréglages, graines), jamais la liste des plantes. Ce crate calcule les
//! instances de façon **déterministe** : l'éditeur, le client et le serveur obtiennent les mêmes plantes sans rien
//! échanger.
//! - Cellules de [`TAILLE_CELLULE_M`] m : la graine d'une cellule = hachage (graine de la zone, cellule).
//! - Disque de Poisson sans ordre de calcul (priorités par hachage), bosquets et clairières, bande de lisière.
//! - Exclusions automatiques : routes, bâtiments, eau, mer, sol dur, pente et altitudes par espèce.
//! - Positions entières au centimètre, hachage entier, pas de trigonométrie : même résultat sur toute machine.
//!
//! Aucune dépendance de rendu : le serveur dédié l'utilise pour les collisions des troncs.

pub mod biome;
mod bruit;
pub mod densite;
pub mod fichier;
mod generation;
pub mod geometrie;
pub mod hachage;
pub mod neige;
pub mod obstacles;
pub mod pinceau;
pub mod prereglage;
pub mod retouche;
pub mod zone;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_biomes;
#[cfg(test)]
mod tests_v2;

pub use biome::{Biome, Collision, Palettes, Plante, Strate};
pub use densite::CoucheDensite;
pub use fichier::{BiomeCarte, VegetationCarte, ZoneCarte};
pub use generation::{Bilan, Generateur, IdInstance, Instance, PAS_GRILLE_MAX_M, PAS_GRILLE_MIN_M};
pub use geometrie::{Boite, Polygone};
pub use neige::NeigeAltitude;
pub use obstacles::{Obstacles, Terrain, TerrainPlat, Troncon};
pub use pinceau::{PinceauDensite, Pinceaux};
pub use prereglage::{Bosquets, Couche, Espece, Prereglage, Sorte};
pub use retouche::{CiblePlante, CleTiree, PlantePosee, Retouches};
pub use zone::{Cellule, Zone, verifier_zones};

/// Version de l'algorithme de placement, écrite dans la carte (`vegetation.json`). Toute modification qui change une seule
/// instance (ordre des tirages, bruit, règle d'espacement) change ce numéro.
pub const VERSION_ALGORITHME: u32 = 1;
/// Côté d'une cellule de calcul, en mètres.
pub const TAILLE_CELLULE_M: f32 = 64.0;
/// Côté d'une cellule, en centimètres.
pub const CM_PAR_CELLULE: i32 = 6_400;
/// Surface d'une cellule, en hectares.
pub const SURFACE_CELLULE_HA: f32 = 0.4096;
/// Nombre maximal de zones dans une carte.
pub const MAX_ZONES: usize = 4_096;
/// Nombre maximal de points d'un polygone.
pub const MAX_POINTS_POLYGONE: usize = 1_024;
/// Nombre maximal de tirages (donc d'instances) par cellule et par zone.
pub const MAX_INSTANCES_CELLULE: usize = 2_048;
/// Nombre maximal d'espèces dans un préréglage.
pub const MAX_ESPECES: usize = 64;
/// Borne des coordonnées, en mètres (± 100 km : positions en centimètres exactes en `f32` et en `i32`).
pub const BORNE_COORDONNEE_M: f32 = 100_000.0;

/// Motif de refus d'un tirage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Motif {
    /// Hors du polygone de la zone.
    HorsZone,
    /// Retiré par la densité (clairière, lisière, facteur de zone).
    Densite,
    /// Sur une route ou un chemin, marge comprise.
    Route,
    /// Sur un bâtiment ou une parcelle, marge comprise.
    Batiment,
    /// Dans l'eau.
    Eau,
    /// Sous le niveau de la mer.
    Mer,
    /// Sol peint dur.
    SolDur,
    /// Pente trop forte pour l'espèce.
    Pente,
    /// Altitude hors des bornes de l'espèce.
    Altitude,
    /// Sous la neige d'altitude (biome réglé « s'arrête sous la neige »).
    Neige,
}

impl Motif {
    /// Nombre de motifs.
    pub const NOMBRE: usize = 10;
}

/// Erreur de validation : donnée de carte ou de préréglage refusée.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ErreurVegetation {
    /// Polygone de moins de 3 points ou de plus de [`MAX_POINTS_POLYGONE`] points.
    #[error("polygone de {points} points (attendu : 3 à {MAX_POINTS_POLYGONE})")]
    PolygoneTaille {
        /// Nombre de points lus.
        points: usize,
    },
    /// Coordonnée non finie ou hors de ± [`BORNE_COORDONNEE_M`].
    #[error("coordonnée non finie ou hors des bornes du monde")]
    CoordonneeInvalide,
    /// Polygone d'aire nulle.
    #[error("polygone d'aire nulle")]
    PolygoneDegenere,
    /// Plus de [`MAX_ZONES`] zones.
    #[error("{zones} zones (maximum : {MAX_ZONES})")]
    TropDeZones {
        /// Nombre de zones lues.
        zones: usize,
    },
    /// Deux zones ont le même identifiant.
    #[error("zone {id} en double")]
    ZoneEnDouble {
        /// Identifiant en double.
        id: u32,
    },
    /// Paramètre non fini ou hors bornes.
    #[error("paramètre {champ} hors bornes : {valeur}")]
    Parametre {
        /// Nom du champ.
        champ: &'static str,
        /// Valeur lue.
        valeur: f32,
    },
    /// Préréglage sans espèce ou avec plus de [`MAX_ESPECES`] espèces.
    #[error("{especes} espèces (attendu : 1 à {MAX_ESPECES})")]
    NombreEspeces {
        /// Nombre d'espèces lues.
        especes: usize,
    },
    /// Densité nulle, non finie ou au-dessus du maximum du préréglage.
    #[error("densité {densite_ha} par ha (maximum : {maximum_ha})")]
    DensiteTropForte {
        /// Densité lue.
        densite_ha: f32,
        /// Maximum admis.
        maximum_ha: f32,
    },
    /// Trop d'obstacles ou index trop gros.
    #[error("trop d'obstacles")]
    TropDObstacles,
    /// Obstacle qui couvre trop de cellules.
    #[error("obstacle trop grand")]
    ObstacleTropGrand,
    /// Plus de [`pinceau::MAX_PINCEAUX`] pinceaux.
    #[error("{pinceaux} pinceaux (maximum : {max})", max = pinceau::MAX_PINCEAUX)]
    TropDePinceaux {
        /// Nombre de pinceaux lus.
        pinceaux: usize,
    },
    /// Plus de [`pinceau::MAX_PINCEAUX_CELLULE`] pinceaux sur une même cellule.
    #[error("trop de pinceaux sur la cellule ({x}, {z})")]
    PinceauxTropSerres {
        /// Indice X de la cellule.
        x: i32,
        /// Indice Z de la cellule.
        z: i32,
    },
    /// Champ `format` ou `version` du fichier non géré.
    #[error("format de fichier de végétation non géré")]
    Format,
    /// Carte réglée avec une version de l'algorithme que ce code ne reproduit pas.
    #[error("version {version} de l'algorithme non gérée (gérées : {gerees:?})", gerees = fichier::VERSIONS_ALGORITHME_LUES)]
    VersionAlgorithme {
        /// Version lue.
        version: u32,
    },
    /// Plus de [`fichier::MAX_PREREGLAGES`] préréglages.
    #[error("{prereglages} préréglages (maximum : {max})", max = fichier::MAX_PREREGLAGES)]
    TropDePrereglages {
        /// Nombre de préréglages lus.
        prereglages: usize,
    },
    /// Nom de préréglage hors de `[a-z0-9_]`, vide ou trop long.
    #[error("nom de préréglage invalide (1 à 64 caractères parmi a-z, 0-9, _)")]
    IdentifiantInvalide,
    /// Zone qui désigne un préréglage absent.
    #[error("zone {zone} : préréglage inconnu")]
    PrereglageInconnu {
        /// Zone fautive.
        zone: u32,
    },
    /// Plus de [`densite::MAX_TUILES`] tuiles de densité.
    #[error("trop de tuiles de densité (maximum : {max})", max = densite::MAX_TUILES)]
    TropDeTuiles,
    /// Tuile de densité entièrement vide (un fichier écrit par l'éditeur n'en contient jamais).
    #[error("tuile de densité vide ({x}, {z})")]
    TuileVide {
        /// Indice X de la cellule.
        x: i32,
        /// Indice Z de la cellule.
        z: i32,
    },
    /// Deux tuiles de densité pour la même cellule.
    #[error("tuile de densité en double ({x}, {z})")]
    TuileEnDouble {
        /// Indice X de la cellule.
        x: i32,
        /// Indice Z de la cellule.
        z: i32,
    },
    /// Zone polygonale dont l'identifiant est dans la plage réservée aux biomes.
    #[error("zone {id} : identifiant réservé aux biomes")]
    IdentifiantReserve {
        /// Identifiant lu.
        id: u32,
    },
    /// Erreur située (préréglage ou zone nommé).
    #[error("{ou} : {erreur}")]
    Dans {
        /// Élément fautif.
        ou: String,
        /// Erreur.
        erreur: Box<ErreurVegetation>,
    },
}
