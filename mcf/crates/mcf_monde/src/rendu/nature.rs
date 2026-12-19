//! Végétation de la carte en streaming, pour l'éditeur ET le jeu ([`McfNaturePlugin`], consigne N5 ; étape N3-2,
//! `mcf/docs/streaming-bati.md`, section « Clients du streaming : végétation »).
//!
//! Interface avec l'hôte (éditeur ou jeu) :
//! - [`SourceNature`] : la carte à afficher ([`Instantane`] : végétation, relief, obstacles routes / bâti) ;
//!   [`SourceNature::remplacer`] refait tout, [`SourceNature::retoucher`] seulement les disques d'un pinceau ;
//! - [`OeilNature`] : composant posé sur la caméra ; sa `Transform` est le point de vue ;
//! - [`CatalogueNature`] : identifiant de modèle → chemin d'asset (`.glb`), racine des assets sur disque (LOD) ;
//! - [`ReglagesNature`] : imposteurs, herbe dense, portées et bandes par couche, budget, couches de rendu ;
//! - sortie : [`NatureFlux::bilan`], [`NatureFlux::manquants`] ; chaque entité posée porte [`PlanteNature`].
//!
//! Sans rendu (`MinimalPlugins` + `AssetPlugin`, pas de glTF) : le tirage et le streaming tournent, aucune entité
//! n'est posée (pas de panique).
//!
//! - Un client de [`crate::flux`] par couche ([`CoucheFlux`] : arbres, buissons, herbe), clé = chunk de 128 m.
//!   L'index d'une couche contient les chunks qui ont au moins une cellule de génération (64 m) peinte ou voisine
//!   d'une cellule peinte. Pas de second index ni de second ordonnanceur.
//! - Entrée d'un chunk : tâche de fond qui tire ses plantes (même tirage que l'aperçu N1 : densité peinte, biomes,
//!   neige, routes et bâtiments écartés), bornée par [`Reglage::plafond`].
//! - Rendu (décision de Boss du 15/12 : aucune scène glTF par plante) :
//!   - chaque fichier de modèle est aplati UNE fois ([`Aplatis`]) : scène chargée dans un gabarit caché, lue
//!     (maillage, matériau, pose de chaque primitive ; `-col` écartés), puis retirée ;
//!   - vue d'une plante découpée en [`morceaux`] : avant la fin de la première bande de la couche, niveau 0 en
//!     entités de Bevy (une par primitive, matériau météo partagé : lot automatique de Bevy, ombre selon la couche) ;
//!     au-delà, niveaux 1 / 2 (`<nom>_LOD1.glb`, `<nom>_LOD2.glb`, sinon le niveau précédent) en lots instanciés
//!     ([`super::instances`] : une entité par chunk et par (maillage, matériau, bande), sans ombre) ;
//!   - le niveau proche a son propre flux (portée [`Reglage::portee_pres`]) : ses entités n'existent que pour les
//!     chunks voisins de l'œil.
//! - Sortie : `despawn` des entités du chunk. Pinceau : les chunks touchés sont refaits (le nouveau contenu remplace
//!   l'ancien quand il est prêt : pas de trou). Autre changement (relief, routes, bâtiments, annulation) : tous les
//!   chunks vivants sont refaits.
//! - L'herbe passe ici à courte portée (tirage de Poisson, entités proches). Herbe dense (V5, étape N3-4, essai :
//!   [`herbe_dense_active`]) : clés = tuiles de [`COTE_TUILE_HERBE_M`] m dans un anneau autour de l'œil (index refait
//!   quand l'œil change de tuile, jamais sur toute la carte), touffes tirées en grille
//!   ([`mcf_vegetation::Generateur::generer_grille`]), tout en lots instanciés avec du vent, fin de vue tirée par
//!   touffe (la densité baisse avec la distance).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use bevy::{
    camera::{
        primitives::MeshAabb,
        visibility::{RenderLayers, VisibilityRange},
    },
    light::NotShadowCaster,
    math::Affine3A,
    mesh::VertexAttributeValues,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
    world_serialization::{WorldAsset, WorldAssetRoot, WorldInstanceReady},
};
use mcf_carte::Carte;
use mcf_carte::relief::Relief;
use mcf_geo::P2;
use mcf_meteo::MateriauMeteo;
use mcf_vegetation::{
    Boite, Cellule, CleTiree, Couche, Generateur, Instance, Obstacles, PAS_GRILLE_MAX_M, Plante, PlantePosee,
    Polygone, TAILLE_CELLULE_M, Terrain, Troncon, VegetationCarte,
    hachage::{combiner, unite},
    retouche::CiblePlante,
};

use super::imposteurs::{self, CuissonImposteur, MateriauNormales, McfImposteursPlugin, PieceCuisson};
use super::instances::{
    InstanceLointaine, LotInstances, MateriauLointain, McfInstancesPlugin, bande_de, bande_englobante,
    portee_lot, pose_et_boite,
};
use super::{feuillage, portees_bandes_croise_max};
use crate::flux::{COTE_CHUNK_M, Chunk, Flux, Index};

/// Part de la lumière diffuse qui traverse une feuille (`StandardMaterial::diffuse_transmission`). Une carte de
/// feuillage vue par en dessous (face arrière) reçoit sinon seulement la lumière ambiante : couronne presque noire
/// (mesure N1 : feuillage ≈ 3 fois moins éclairé que le sol, albédo compris). 0,4 : la face au soleil reste la plus
/// claire (au-delà de 0,5, c'est l'inverse, voir la doc de Bevy). Essai N2 du 15/12 (chêne de près, même vue) :
/// couronne RVB moyenne 30 / 37 / 13 à 0,4 ; 27 / 33 / 12 à 0,6 ; 28 / 35 / 14 à 0,4 sans ombre reçue → 0,4 avec ombres.
pub const TRANSMISSION_FEUILLAGE: f32 = 0.4;

/// Carte de feuillage (cartes de feuilles, brins d'herbe) : découpe alpha et double face. Elle reçoit
/// [`TRANSMISSION_FEUILLAGE`] à l'aplatissement du modèle.
pub fn est_feuillage(m: &StandardMaterial) -> bool {
    matches!(m.alpha_mode, AlphaMode::Mask(_)) && m.double_sided
}

/// Terrain final de la carte vu par le générateur (interpolation bilinéaire déterministe du relief).
pub struct TerrainCarte<'a>(pub &'a Relief);

impl Terrain for TerrainCarte<'_> {
    fn altitude(&self, x: f32, z: f32) -> f32 {
        self.0.hauteur([f64::from(x), f64::from(z)]) as f32
    }

    fn pente(&self, x: f32, z: f32) -> f32 {
        let n = self.0.normale([f64::from(x), f64::from(z)]);
        let ny = n[1].abs().max(1e-3);
        ((1.0 - ny * ny).max(0.0).sqrt() / ny) as f32
    }
}

/// Obstacles des plantes d'une carte : routes (emprise de leurs bandes) et empreintes des bâtiments. Un obstacle
/// refusé (trop grand, hors bornes) est ignoré.
pub fn obstacles_de_carte(carte: &mut Carte) -> Obstacles {
    let mer = carte.manifeste.niveau_eau_m.map_or(-1.0e4, |m| m as f32);
    let mut o = Obstacles::new(mer);
    let derive = carte.derive();
    for t in derive.geo.troncons.values() {
        let Some(&debut) = t.axe_rogne.first() else {
            continue;
        };
        let demi = t
            .bandes
            .iter()
            .flat_map(|b| b.gauche.first().into_iter().chain(b.droite.first()))
            .map(|q| mcf_geo::distance(*q, debut))
            .fold(0.0_f64, f64::max) as f32;
        for s in t.axe_rogne.windows(2) {
            let _ = o.ajouter_route(Troncon {
                a: [s[0][0] as f32, s[0][1] as f32],
                b: [s[1][0] as f32, s[1][1] as f32],
                demi_largeur_m: demi.min(100.0),
            });
        }
    }
    for b in carte.batiments.values() {
        let points = b.empreinte.iter().map(|q| [q[0] as f32, q[1] as f32]).collect();
        if let Ok(p) = Polygone::nouveau(points) {
            let _ = o.ajouter_batiment(p);
        }
    }
    o
}

/// Niveau de détail de l'imposteur (4e bande des arbres) : atlas cuit par `mcf_monde::rendu::imposteurs`.
pub const NIVEAU_IMPOSTEUR: usize = 3;

/// Imposteurs des arbres (N3-3) : coupés par défaut (décision de Boss, 2026-12-15) tant que leur cuisson donne des
/// carrés noirs à l'écran. Coupés : portée des arbres = fin de la 3e bande (1 000 m), comme avant N3-3.
pub const IMPOSTEURS: bool = false;

/// Imposteurs actifs : [`IMPOSTEURS`], ou variable d'essai `MCF_IMPOSTEURS=1` (lue une fois).
pub fn imposteurs_actifs() -> bool {
    static ACTIFS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ACTIFS.get_or_init(|| IMPOSTEURS || std::env::var("MCF_IMPOSTEURS").is_ok_and(|v| v == "1"))
}

/// Herbe dense (V5, N3-4) : active par défaut depuis l'essai à l'écran du 15/12 (prairie, 33 552 touffes ; coût
/// NON mesuré : les « +0,5 ms » de cet essai étaient sous le plafond vers 60 Hz). Coupée : l'herbe reste en tirage
/// de Poisson à 900 touffes/ha (entités proches).
pub const HERBE_DENSE: bool = true;

/// Herbe dense active : variable d'essai `MCF_HERBE_DENSE` (`1` active, `0` coupe : mesure avec / sans), sinon
/// [`HERBE_DENSE`]. Lue une fois.
pub fn herbe_dense_active() -> bool {
    static ACTIVE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ACTIVE.get_or_init(|| herbe_dense_selon(std::env::var("MCF_HERBE_DENSE").ok().as_deref()))
}

/// Herbe dense selon la valeur de `MCF_HERBE_DENSE` (calcul pur de [`herbe_dense_active`]).
fn herbe_dense_selon(variable: Option<&str>) -> bool {
    match variable {
        Some("1") => true,
        Some("0") => false,
        _ => HERBE_DENSE,
    }
}

/// Côté d'une tuile d'herbe dense (m). Divise la cellule de génération (64 m) : une tuile est dans une seule cellule.
pub const COTE_TUILE_HERBE_M: f64 = 16.0;
const _: () = assert!(mcf_vegetation::CM_PAR_CELLULE % 1_600 == 0);
/// Herbe dense : densité = ce multiple de la densité de la strate (`densite_ha`). Prairie (900/ha) : 10 800/ha,
/// pas de la grille ≈ 0,96 m, touffes de ~1 m : sol presque couvert.
const MULTIPLE_HERBE_DENSE: f32 = 12.0;
/// Herbe dense : vent (m à 1 m de hauteur du modèle, voir `MateriauLointain::vent`).
const VENT_HERBE_M: f32 = 0.4;
/// Herbe dense : fin de vue d'une touffe tirée entre cette part et la totalité de la distance de vue de la plante.
const PART_VUE_HERBE_MIN: f32 = 0.35;

/// Demi-largeur du fondu croisé entre deux bandes d'une plante (m) : bande tramée de 3 m au plus. Avant : 10 % de la
/// plus courte des deux bandes de part et d'autre (10 à 170 m de tramage visible, C-2026-12-16-R4).
pub const DEMI_FONDU_CROISE_NATURE_M: f32 = 1.5;
/// Fondu de sortie de l'herbe et des buissons (m) : 3 m (avant : 12 à 40 m de tramage).
const FONDU_SORTIE_NATURE_M: f32 = 3.0;

/// Portées de visibilité des bandes d'une plante : [`portees_bandes_croise_max`] avec
/// [`DEMI_FONDU_CROISE_NATURE_M`].
fn portees_nature(b: &[(f32, f32)], fondu: f32) -> Vec<VisibilityRange> {
    portees_bandes_croise_max(b, fondu, DEMI_FONDU_CROISE_NATURE_M)
}

/// Bandes des arbres, 4e bande (imposteurs) comprise.
const BANDES_ARBRES: &[(f32, f32)] = &[(0.0, 60.0), (60.0, 150.0), (150.0, 1_000.0), (1_000.0, 2_000.0)];

/// Tâches de génération en vol au plus, par défaut (le jeu ; l'éditeur en garde 2).
pub const TACHES_EN_VOL: usize = 4;
/// Budget de création par image : temps (ms) et entités (racines de plantes).
pub const BUDGET_MS: f32 = 1.0;
/// Budget de création par image : entités.
pub const BUDGET_ENTITES: usize = 2_000;
/// Marge autour d'un coup de pinceau (m) : la densité d'une cellule dépend de ses voisines.
const MARGE_PINCEAU_M: f64 = TAILLE_CELLULE_M as f64;

/// Couche de streaming d'une strate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CoucheFlux {
    /// Couche `Foret` : arbres, sous-bois, litière.
    Arbres,
    /// Couche `Maquis` : arbustes, ronces.
    Buissons,
    /// Couche `Herbe` (courte portée jusqu'à l'herbe GPU).
    Herbe,
}

/// Réglage d'une couche (valeurs de départ de la spec, fixées par la mesure).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reglage {
    /// Portée de création (m, distance au centre du chunk).
    pub portee_m: f64,
    /// Hystérésis du retrait (m).
    pub marge_m: f64,
    /// Bandes `[début, fin[` des niveaux de détail 0, 1, 2 et de l'imposteur (m).
    pub bandes: &'static [(f32, f32)],
    /// Fondu de sortie à la fin de la dernière bande (m).
    pub fondu_m: f32,
    /// Plantes par chunk au plus.
    pub plafond: usize,
    /// Les plantes projettent une ombre.
    pub ombre: bool,
    /// Tout en lots instanciés (aucune entité proche), un lot par (maillage, matériau) quelle que soit la bande de
    /// chaque instance (herbe dense).
    pub lots_seulement: bool,
    /// Vent des lots (m à 1 m de hauteur, 0 = aucun).
    pub vent_m: f32,
}

impl CoucheFlux {
    /// Les couches, dans l'ordre de création (arbres d'abord).
    pub const TOUTES: [Self; 3] = [Self::Arbres, Self::Buissons, Self::Herbe];

    /// Couche de streaming d'une couche de végétation.
    pub fn de(c: Couche) -> Self {
        match c {
            Couche::Foret => Self::Arbres,
            Couche::Maquis => Self::Buissons,
            Couche::Herbe => Self::Herbe,
        }
    }

    /// Rang dans [`Self::TOUTES`] (et dans [`ReglagesNature::couches`]).
    pub fn rang(self) -> usize {
        match self {
            Self::Arbres => 0,
            Self::Buissons => 1,
            Self::Herbe => 2,
        }
    }

    /// Réglage de départ de la couche. Arbres : 4e bande = imposteurs ([`NIVEAU_IMPOSTEUR`], N3-3), de 1 000 à
    /// 2 000 m, seulement si `imposteurs`. Herbe : herbe dense (lots seulement, tuiles de 16 m) si `herbe_dense`.
    pub fn reglage_selon(self, imposteurs: bool, herbe_dense: bool) -> Reglage {
        match self {
            Self::Arbres => Reglage {
                portee_m: if imposteurs { 2_000.0 } else { 1_000.0 },
                marge_m: COTE_CHUNK_M,
                bandes: if imposteurs {
                    BANDES_ARBRES
                } else {
                    &BANDES_ARBRES[..3]
                },
                fondu_m: 100.0,
                plafond: 2_000,
                ombre: true,
                lots_seulement: false,
                vent_m: 0.0,
            },
            Self::Buissons => Reglage {
                portee_m: 300.0,
                marge_m: 40.0,
                bandes: &[(0.0, 50.0), (50.0, 120.0), (120.0, 300.0)],
                fondu_m: FONDU_SORTIE_NATURE_M,
                plafond: 8_000,
                ombre: true,
                lots_seulement: false,
                vent_m: 0.0,
            },
            // Herbe dense : clé = tuile de 16 m ; plafond par tuile (pas de 0,5 m au plus fin : 1 024 cases).
            Self::Herbe if herbe_dense => Reglage {
                portee_m: 80.0,
                marge_m: 8.0,
                bandes: &[(0.0, 80.0)],
                fondu_m: FONDU_SORTIE_NATURE_M,
                plafond: 4_000,
                ombre: false,
                lots_seulement: true,
                vent_m: VENT_HERBE_M,
            },
            Self::Herbe => Reglage {
                portee_m: 80.0,
                marge_m: 16.0,
                bandes: &[(0.0, 80.0)],
                fondu_m: FONDU_SORTIE_NATURE_M,
                plafond: 8_000,
                ombre: false,
                lots_seulement: false,
                vent_m: 0.0,
            },
        }
    }
}

/// Réglages du streaming de la végétation (ressource de l'hôte). Changer ces réglages refait tout.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct ReglagesNature {
    /// Imposteurs des arbres (4e bande). Doit suivre `couches` (voir [`Self::selon`]).
    pub imposteurs: bool,
    /// Herbe dense (V5) : clés = tuiles de [`COTE_TUILE_HERBE_M`] m autour de l'œil, tout en lots.
    pub herbe_dense: bool,
    /// Réglage de chaque couche, dans l'ordre de [`CoucheFlux::TOUTES`] (portées, bandes, plafonds, ombres).
    pub couches: [Reglage; 3],
    /// Tâches de génération en vol au plus.
    pub taches_en_vol: usize,
    /// Budget de création par image (ms).
    pub budget_ms: f32,
    /// Budget de création par image (entités).
    pub budget_entites: usize,
    /// Couches de rendu des entités posées (l'éditeur : sa couche 3D).
    pub couches_rendu: RenderLayers,
}

impl ReglagesNature {
    /// Réglages de départ pour ces deux choix.
    pub fn selon(imposteurs: bool, herbe_dense: bool) -> Self {
        Self {
            imposteurs,
            herbe_dense,
            couches: CoucheFlux::TOUTES.map(|c| c.reglage_selon(imposteurs, herbe_dense)),
            taches_en_vol: TACHES_EN_VOL,
            budget_ms: BUDGET_MS,
            budget_entites: BUDGET_ENTITES,
            couches_rendu: RenderLayers::default(),
        }
    }

    /// Réglage de la couche.
    pub fn couche(&self, c: CoucheFlux) -> &Reglage {
        &self.couches[c.rang()]
    }
}

impl Default for ReglagesNature {
    /// [`imposteurs_actifs`] et [`herbe_dense_active`] (constantes et variables d'essai).
    fn default() -> Self {
        Self::selon(imposteurs_actifs(), herbe_dense_active())
    }
}

/// Cellules de génération par côté de chunk (128 / 64 = 2).
const CELLULES_PAR_CHUNK: i32 = (COTE_CHUNK_M / TAILLE_CELLULE_M as f64) as i32;

/// Chunk qui contient la cellule (les deux grilles partent de l'origine).
pub fn chunk_de_cellule(c: Cellule) -> Chunk {
    (
        c.x.div_euclid(CELLULES_PAR_CHUNK),
        c.z.div_euclid(CELLULES_PAR_CHUNK),
    )
}

/// Centre d'un chunk (m).
pub fn centre_chunk(k: Chunk) -> P2 {
    [
        (f64::from(k.0) + 0.5) * COTE_CHUNK_M,
        (f64::from(k.1) + 0.5) * COTE_CHUNK_M,
    ]
}

/// Cellules de génération d'un chunk.
fn cellules_du_chunk(k: Chunk) -> impl Iterator<Item = Cellule> {
    let (x0, z0) = (k.0 * CELLULES_PAR_CHUNK, k.1 * CELLULES_PAR_CHUNK);
    (0..CELLULES_PAR_CHUNK).flat_map(move |dz| {
        (0..CELLULES_PAR_CHUNK).map(move |dx| Cellule {
            x: x0 + dx,
            z: z0 + dz,
        })
    })
}

/// Chunks de la couche où une plante peut pousser (cellules peintes et voisines, plantes posées à la main).
pub fn chunks_peints(v: &VegetationCarte, couche: CoucheFlux) -> HashSet<Chunk> {
    let posees = v
        .retouches
        .posees
        .iter()
        .filter(|p| CoucheFlux::de(p.couche) == couche)
        .map(PlantePosee::cellule);
    v.strates()
        .iter()
        .filter(|s| CoucheFlux::de(s.prereglage.couche) == couche)
        .flat_map(|s| s.densite.cellules())
        .chain(posees)
        .map(chunk_de_cellule)
        .collect()
}

/// Tuile d'herbe dense qui contient le point.
pub fn tuile_herbe(p: P2) -> Chunk {
    let c = |v: f64| (v / COTE_TUILE_HERBE_M).floor() as i32;
    (c(p[0]), c(p[1]))
}

/// Centre d'une tuile d'herbe dense (m).
pub fn centre_tuile_herbe(k: Chunk) -> P2 {
    [
        (f64::from(k.0) + 0.5) * COTE_TUILE_HERBE_M,
        (f64::from(k.1) + 0.5) * COTE_TUILE_HERBE_M,
    ]
}

/// Boîte d'une tuile d'herbe dense (m).
fn boite_tuile_herbe(k: Chunk) -> Boite {
    let x = (f64::from(k.0) * COTE_TUILE_HERBE_M) as f32;
    let z = (f64::from(k.1) * COTE_TUILE_HERBE_M) as f32;
    let cote = COTE_TUILE_HERBE_M as f32;
    Boite {
        min: [x, z],
        max: [x + cote, z + cote],
    }
}

/// Cellule de génération (64 m) qui contient la tuile d'herbe dense.
pub fn cellule_de_tuile_herbe(k: Chunk) -> Cellule {
    let n = (f64::from(TAILLE_CELLULE_M) / COTE_TUILE_HERBE_M) as i32;
    Cellule {
        x: k.0.div_euclid(n),
        z: k.1.div_euclid(n),
    }
}

/// Chunk de 128 m qui contient la tuile d'herbe dense (coups de pinceau : `chunks_du_disque`).
pub fn chunk_de_tuile_herbe(k: Chunk) -> Chunk {
    crate::flux::chunk_de(centre_tuile_herbe(k))
}

/// Tuiles d'herbe dense du disque `(oeil, rayon)` dont la cellule de génération est peinte (`cellules`).
pub fn tuiles_herbe_autour(cellules: &HashSet<Cellule>, oeil: P2, rayon: f64) -> Vec<Chunk> {
    if cellules.is_empty() || !(rayon.is_finite() && rayon > 0.0) {
        return Vec::new();
    }
    let a = tuile_herbe([oeil[0] - rayon, oeil[1] - rayon]);
    let b = tuile_herbe([oeil[0] + rayon, oeil[1] + rayon]);
    let mut v = Vec::new();
    for z in a.1..=b.1 {
        for x in a.0..=b.0 {
            let c = centre_tuile_herbe((x, z));
            if (c[0] - oeil[0]).hypot(c[1] - oeil[1]) <= rayon
                && cellules.contains(&cellule_de_tuile_herbe((x, z)))
            {
                v.push((x, z));
            }
        }
    }
    v
}

/// Cellules de génération peintes de la couche herbe (index de l'herbe dense).
fn cellules_herbe(v: &VegetationCarte) -> HashSet<Cellule> {
    v.strates()
        .iter()
        .filter(|s| CoucheFlux::de(s.prereglage.couche) == CoucheFlux::Herbe)
        .flat_map(|s| s.densite.cellules())
        .collect()
}

/// Pas de la grille de l'herbe dense pour une strate de `densite_ha` touffes/ha (borné par `generer_grille`).
pub fn pas_herbe_dense(densite_ha: f32) -> f32 {
    let d = densite_ha * MULTIPLE_HERBE_DENSE;
    if d.is_finite() && d > 0.0 {
        (10_000.0 / d).sqrt()
    } else {
        PAS_GRILLE_MAX_M
    }
}

/// Distance de vue d'une touffe d'herbe dense : entre [`PART_VUE_HERBE_MIN`] et 1 fois celle de la plante, tirée de
/// l'identifiant de la touffe (stable). La densité baisse donc avec la distance, sans saut.
pub fn distance_touffe(distance_m: f32, i: &Instance) -> f32 {
    let cellule = (u64::from(i.id.cellule.x as u32) << 32) | u64::from(i.id.cellule.z as u32);
    let u = unite(combiner(
        combiner(combiner(u64::from(i.id.zone), cellule), u64::from(i.id.rang)),
        0x7E55_E5A1,
    ));
    distance_m * (PART_VUE_HERBE_MIN + (1.0 - PART_VUE_HERBE_MIN) * u)
}

/// Touffes d'herbe dense d'une tuile, bornées par `plafond` ; `true` si la tuile est coupée.
pub fn herbe_de_tuile(inst: &Instantane, k: Chunk, plafond: usize) -> (Vec<PlanteTiree>, bool) {
    let v = &inst.vegetation;
    let terrain = TerrainCarte(&inst.relief);
    let boite = boite_tuile_herbe(k);
    let cellule = cellule_de_tuile_herbe(k);
    let mut plantes = Vec::new();
    for s in v.strates() {
        if CoucheFlux::de(s.prereglage.couche) != CoucheFlux::Herbe || !s.densite.touche(cellule) {
            continue;
        }
        let Some(strate) = v
            .biomes
            .get(s.biome)
            .and_then(|b| b.biome.strates.get(s.rang_strate))
        else {
            continue;
        };
        let Ok(g) = Generateur::peint(
            s.id_zone,
            s.graine,
            v.densite_globale,
            s.densite,
            &s.prereglage,
            &inst.obstacles,
            &terrain,
        ) else {
            continue;
        };
        let g = g.avec_neige(s.neige);
        for i in g
            .generer_grille(boite, pas_herbe_dense(s.prereglage.densite_ha))
            .0
        {
            let Some(plante) = strate.plantes.get(i.catalogue as usize) else {
                continue;
            };
            if plantes.len() >= plafond {
                return (plantes, true);
            }
            plantes.push(PlanteTiree {
                modele: plante.modele.clone(),
                transform: transform_instance(&i, plante),
                distance_m: distance_touffe(plante.distance_m, &i),
            });
        }
    }
    (plantes, false)
}

/// Clé d'une couche → centre (m) : chunk de 128 m, ou tuile de 16 m pour l'herbe dense.
fn centre_cle(c: CoucheFlux, k: Chunk, herbe_dense: bool) -> P2 {
    if c == CoucheFlux::Herbe && herbe_dense {
        centre_tuile_herbe(k)
    } else {
        centre_chunk(k)
    }
}

/// Chunks qui touchent le disque `(centre, rayon)` élargi de [`MARGE_PINCEAU_M`].
pub fn chunks_du_disque(centre: P2, rayon: f64) -> impl Iterator<Item = Chunk> {
    let r = rayon.max(0.0) + MARGE_PINCEAU_M;
    let a = crate::flux::chunk_de([centre[0] - r, centre[1] - r]);
    let b = crate::flux::chunk_de([centre[0] + r, centre[1] + r]);
    (a.0..=b.0).flat_map(move |x| (a.1..=b.1).map(move |z| (x, z)))
}

/// Chemin du niveau de détail `n` (1, 2) d'un modèle `.glb` : `arbres/chene.glb` → `arbres/chene_LOD1.glb`.
pub fn chemin_lod(chemin: &str, n: u8) -> Option<String> {
    let base = chemin
        .len()
        .checked_sub(4)
        .filter(|&i| chemin.is_char_boundary(i) && chemin[i..].eq_ignore_ascii_case(".glb"))
        .map(|i| &chemin[..i])?;
    Some(format!("{base}_LOD{n}.glb"))
}

/// Bandes des niveaux présents (`presents[k]` : fichier du niveau `k` trouvé ; le niveau 0 l'est toujours) : un
/// niveau absent laisse sa bande au précédent. Fin bornée par la distance de vue de la plante (`distance_m`, ignorée
/// si non finie ou nulle). Rend `(niveau, (début, fin))`.
pub fn bandes_niveaux(bandes: &[(f32, f32)], presents: &[bool], distance_m: f32) -> Vec<(usize, (f32, f32))> {
    let mut v: Vec<(usize, (f32, f32))> = Vec::new();
    for (k, &b) in bandes.iter().enumerate() {
        let present = k == 0 || presents.get(k).copied().unwrap_or(false);
        match v.last_mut() {
            Some(dernier) if !present => dernier.1.1 = b.1,
            _ => v.push((k, b)),
        }
    }
    if distance_m.is_finite() && distance_m > 0.0 {
        v.retain(|(_, (debut, _))| *debut < distance_m);
        if let Some(dernier) = v.last_mut() {
            dernier.1.1 = dernier.1.1.min(distance_m);
        }
    }
    v
}

/// Transform d'une instance tirée (position, lacet, inclinaison, échelle de la plante).
pub fn transform_instance(i: &Instance, plante: &Plante) -> Transform {
    let [px, py, pz] = i.position_m();
    let tour = std::f32::consts::TAU / 65_536.0;
    let lacet = Quat::from_rotation_y(i.rotation_rad());
    let direction = f32::from(i.inclinaison_direction) * tour;
    let (sin, cos) = bevy::math::ops::sin_cos(direction);
    let axe = Vec3::new(cos, 0.0, sin);
    let penche = Quat::from_axis_angle(axe, f32::from(i.inclinaison_mrad) / 1000.0);
    Transform::from_xyz(px, py, pz)
        .with_rotation(penche * lacet)
        .with_scale(Vec3::splat(plante.echelle_base() * i.echelle()))
}

/// Pose d'une plante posée à la main : au sol du relief, rotation puis inclinaison, échelle finale.
pub fn transform_posee(p: &PlantePosee, terrain: &dyn Terrain) -> Transform {
    let [x, z] = p.position_m();
    let tour = std::f32::consts::TAU / 65_536.0;
    let lacet = Quat::from_rotation_y(p.rotation_rad());
    let direction = f32::from(p.inclinaison_direction) * tour;
    let (sin, cos) = bevy::math::ops::sin_cos(direction);
    let penche = Quat::from_axis_angle(Vec3::new(cos, 0.0, sin), f32::from(p.inclinaison_mrad) / 1000.0);
    Transform::from_xyz(x, terrain.altitude(x, z), z)
        .with_rotation(penche * lacet)
        .with_scale(Vec3::splat(p.echelle()))
}

/// Données de la carte lues par les tâches de génération (copie : la carte change pendant le calcul).
pub struct Instantane {
    /// Végétation peinte (biomes, densités, neige).
    pub vegetation: VegetationCarte,
    /// Routes et bâtiments écartés ([`obstacles_de_carte`]).
    pub obstacles: Obstacles,
    /// Relief final (altitude et pente des plantes).
    pub relief: Arc<Relief>,
}

/// Une plante tirée dans un chunk.
#[derive(Debug, Clone)]
pub struct PlanteTiree {
    /// Identifiant du modèle (bibliothèque).
    pub modele: String,
    /// Pose.
    pub transform: Transform,
    /// Distance de vue de l'espèce (m).
    pub distance_m: f32,
}

/// Plantes de la couche dans le chunk, bornées par `plafond` ; `true` si le chunk est coupé.
pub fn plantes_du_chunk(
    inst: &Instantane,
    couche: CoucheFlux,
    k: Chunk,
    plafond: usize,
) -> (Vec<PlanteTiree>, bool) {
    let v = &inst.vegetation;
    let terrain = TerrainCarte(&inst.relief);
    let mut plantes = Vec::new();
    for s in v.strates() {
        if CoucheFlux::de(s.prereglage.couche) != couche {
            continue;
        }
        let Some(strate) = v
            .biomes
            .get(s.biome)
            .and_then(|b| b.biome.strates.get(s.rang_strate))
        else {
            continue;
        };
        let Ok(g) = Generateur::peint(
            s.id_zone,
            s.graine,
            v.densite_globale,
            s.densite,
            &s.prereglage,
            &inst.obstacles,
            &terrain,
        ) else {
            continue;
        };
        let g = g.avec_neige(s.neige);
        let retirees = v.retouches.retirees_de(s.biome, s.rang_strate);
        for c in cellules_du_chunk(k) {
            if !s.densite.touche(c) {
                continue;
            }
            for i in g.generer_cellule(c).0 {
                if retirees.contains(&(i.id.cellule, i.id.rang)) {
                    continue;
                }
                let Some(plante) = strate.plantes.get(i.catalogue as usize) else {
                    continue;
                };
                if plantes.len() >= plafond {
                    return (plantes, true);
                }
                plantes.push(PlanteTiree {
                    modele: plante.modele.clone(),
                    transform: transform_instance(&i, plante),
                    distance_m: plante.distance_m,
                });
            }
        }
    }
    for p in &v.retouches.posees {
        if CoucheFlux::de(p.couche) != couche || chunk_de_cellule(p.cellule()) != k {
            continue;
        }
        if plantes.len() >= plafond {
            return (plantes, true);
        }
        plantes.push(PlanteTiree {
            modele: p.modele.clone(),
            transform: transform_posee(p, &terrain),
            distance_m: p.distance_m as f32,
        });
    }
    (plantes, false)
}

/// Plante visée par un clic : sa cible (tirée ou posée) et ses données de plante posée (identifiant 0 pour une plante
/// tirée : la retouche lui en donne un).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanteVisee {
    /// Plante tirée ou posée.
    pub cible: CiblePlante,
    /// Données (pose, modèle, échelle).
    pub plante: PlantePosee,
}

/// Arbre ou buisson (tiré par un biome ou posé à la main) dont le pied est le plus près de `p`, à moins de `rayon`
/// mètres. L'herbe ne se sélectionne pas (touffes trop petites et trop nombreuses).
pub fn plante_proche(inst: &Instantane, p: P2, rayon: f64) -> Option<PlanteVisee> {
    if !(rayon.is_finite() && rayon > 0.0 && p.iter().all(|v| v.is_finite())) {
        return None;
    }
    let v = &inst.vegetation;
    let terrain = TerrainCarte(&inst.relief);
    let r2 = rayon * rayon;
    let ecart2 = |x: f32, z: f32| (f64::from(x) - p[0]).powi(2) + (f64::from(z) - p[1]).powi(2);
    let mut meilleure: Option<(f64, PlanteVisee)> = None;
    let mut garder = |d2: f64, visee: PlanteVisee| {
        if d2 <= r2 && meilleure.as_ref().is_none_or(|(m, _)| d2 < *m) {
            meilleure = Some((d2, visee));
        }
    };
    let boite = Boite {
        min: [(p[0] - rayon) as f32, (p[1] - rayon) as f32],
        max: [(p[0] + rayon) as f32, (p[1] + rayon) as f32],
    };
    for s in v.strates() {
        if s.prereglage.couche == Couche::Herbe {
            continue;
        }
        let Some(strate) = v
            .biomes
            .get(s.biome)
            .and_then(|b| b.biome.strates.get(s.rang_strate))
        else {
            continue;
        };
        let Ok(g) = Generateur::peint(
            s.id_zone,
            s.graine,
            v.densite_globale,
            s.densite,
            &s.prereglage,
            &inst.obstacles,
            &terrain,
        ) else {
            continue;
        };
        let g = g.avec_neige(s.neige);
        let retirees = v.retouches.retirees_de(s.biome, s.rang_strate);
        for c in mcf_vegetation::zone::cellules_de(boite) {
            if !s.densite.touche(c) {
                continue;
            }
            for i in g.generer_cellule(c).0 {
                if retirees.contains(&(i.id.cellule, i.id.rang)) {
                    continue;
                }
                let (Some(plante), Some(cle)) = (
                    strate.plantes.get(i.catalogue as usize),
                    CleTiree::de(s.biome, s.rang_strate, &i.id),
                ) else {
                    continue;
                };
                let [x, _, z] = i.position_m();
                let posee = PlantePosee::depuis_instance(
                    0,
                    &i,
                    &plante.modele,
                    s.prereglage.couche,
                    plante.echelle_base(),
                    plante.distance_m,
                );
                garder(
                    ecart2(x, z),
                    PlanteVisee {
                        cible: CiblePlante::Tiree(cle),
                        plante: posee,
                    },
                );
            }
        }
    }
    for q in &v.retouches.posees {
        if q.couche == Couche::Herbe {
            continue;
        }
        let [x, z] = q.position_m();
        garder(
            ecart2(x, z),
            PlanteVisee {
                cible: CiblePlante::Posee(q.id),
                plante: q.clone(),
            },
        );
    }
    meilleure.map(|(_, visee)| visee)
}

/// Demi-diagonale d'un chunk (m) : écart le plus grand, au sol, d'une plante au centre de son chunk.
const DEMI_DIAGONALE_M: f64 = COTE_CHUNK_M * std::f64::consts::FRAC_1_SQRT_2;
/// Rayon d'un maillage dont la boîte n'est pas lisible (m).
const RAYON_PAR_DEFAUT_M: f32 = 10.0;
/// Avance du niveau proche (m). Sans elle, un chunk entre dans le flux proche au moment exact où sa plante la plus
/// proche passe sous la fin de la première bande : le lot la cache déjà, l'entité n'existe pas encore (tâche, budget
/// de l'image) et l'arbre disparaît devant la caméra puis revient d'un coup (retour d'Aroun du 15/12, N4).
/// 64 m = 2 s à 32 m/s (caméra libre rapide).
const AVANCE_PRES_M: f64 = 64.0;

impl Reglage {
    /// Portée du niveau proche (entités de Bevy), distance au centre du chunk : fin de la première bande avec son
    /// fondu (celui de [`portees_nature`]), plus la demi-diagonale du chunk et
    /// [`AVANCE_PRES_M`].
    pub fn portee_pres(&self) -> f64 {
        if self.lots_seulement {
            return 0.0;
        }
        let fin = portees_nature(self.bandes, self.fondu_m)
            .first()
            .map_or(0.0, |r| r.end_margin.end);
        f64::from(fin) + DEMI_DIAGONALE_M + AVANCE_PRES_M
    }
}

/// Morceau de la vue d'une plante : niveau de détail et bande `[début, fin[` (m). `proche` : entités de Bevy, sinon
/// lot instancié.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Morceau {
    /// Niveau de détail (0, 1, 2).
    pub niveau: usize,
    /// Bande de distance.
    pub bande: (f32, f32),
    /// Dessiné par des entités de Bevy (niveau proche).
    pub proche: bool,
}

/// Morceaux d'une plante : bandes des niveaux présents ([`bandes_niveaux`]), coupées à la fin de la première bande de
/// la couche. Avant la coupe : entités de Bevy (niveau 0) ; après : lots. Un modèle sans LOD donne donc un morceau
/// proche et un lot du niveau 0.
pub fn morceaux(bandes: &[(f32, f32)], presents: &[bool], distance_m: f32) -> Vec<Morceau> {
    let coupe = bandes.first().map_or(0.0, |b| b.1);
    let mut v = Vec::new();
    for (niveau, (debut, fin)) in bandes_niveaux(bandes, presents, distance_m) {
        if debut < coupe && fin > coupe {
            v.push(Morceau {
                niveau,
                bande: (debut, coupe),
                proche: true,
            });
            v.push(Morceau {
                niveau,
                bande: (coupe, fin),
                proche: false,
            });
        } else {
            v.push(Morceau {
                niveau,
                bande: (debut, fin),
                proche: debut < coupe,
            });
        }
    }
    v
}

/// Une partie d'un modèle aplati (une primitive glTF).
struct Partie {
    maillage: Handle<Mesh>,
    /// Matériau des entités proches (météo, comme le reste du décor ; feuillage : transmission posée).
    meteo: Handle<MateriauMeteo>,
    /// Matériau des lots.
    lointain: MateriauLointain,
    /// Matériau source préparé (cuisson de l'imposteur).
    standard: StandardMaterial,
    /// Pose dans le repère du modèle.
    local: Affine3A,
}

/// Modèle aplati : (maillage, matériau, pose) de chaque primitive visible, lus une fois.
struct ModeleAplati {
    parties: Vec<Partie>,
    /// Rayon autour de l'origine du modèle (m, échelle 1).
    rayon: f32,
}

enum EtatModele {
    /// Scène en chargement dans un gabarit caché.
    Charge(Handle<WorldAsset>, Entity),
    Pret(Arc<ModeleAplati>),
    Echec,
}

/// Réponse d'une demande de modèle.
enum Dispo {
    Pret(Arc<ModeleAplati>),
    Attente,
    Echec,
}

/// Modèles aplatis, par chemin de fichier.
#[derive(Resource, Default)]
struct Aplatis {
    modeles: HashMap<String, EtatModele>,
    /// Matériau météo de chaque `StandardMaterial` source (clé : source, feuillage préparé ou non).
    meteo: HashMap<(AssetId<StandardMaterial>, bool), Handle<MateriauMeteo>>,
    /// Imposteurs, par chemin du modèle de base.
    imposteurs: HashMap<String, EtatImposteur>,
    /// Numéro de la prochaine cuisson.
    rang: u32,
    /// Carré des imposteurs (partagé).
    carre: Option<Handle<Mesh>>,
}

/// Imposteur d'une espèce.
enum EtatImposteur {
    /// À cuire depuis ce modèle (le plus lointain disponible).
    Demande(Arc<ModeleAplati>),
    /// Cuisson lancée ; `vue` : racine déjà vue vivante.
    Cuisson {
        racine: Entity,
        vue: bool,
        modele: Arc<ModeleAplati>,
    },
    Pret(Arc<ModeleAplati>),
    Echec,
}

/// Racine d'une scène chargée pour être aplatie (cachée, retirée après lecture).
#[derive(Component)]
struct Gabarit(String);

impl Aplatis {
    /// Modèle du fichier ; lance son chargement au premier appel.
    fn demander(&mut self, commands: &mut Commands, assets: &AssetServer, fichier: &str) -> Dispo {
        match self.modeles.get(fichier) {
            Some(EtatModele::Pret(m)) => return Dispo::Pret(m.clone()),
            Some(EtatModele::Charge(..)) => return Dispo::Attente,
            Some(EtatModele::Echec) => return Dispo::Echec,
            None => {}
        }
        let scene = assets.load(GltfAssetLabel::Scene(0).from_asset(fichier.to_owned()));
        let gabarit = commands
            .spawn((
                Gabarit(fichier.to_owned()),
                WorldAssetRoot(scene.clone()),
                Transform::default(),
                Visibility::Hidden,
            ))
            .id();
        self.modeles
            .insert(fichier.to_owned(), EtatModele::Charge(scene, gabarit));
        Dispo::Attente
    }

    /// Chargements échoués : passés en échec, gabarit retiré.
    fn surveiller(&mut self, commands: &mut Commands, assets: &AssetServer) {
        for (fichier, etat) in &mut self.modeles {
            if let EtatModele::Charge(scene, gabarit) = etat
                && assets.load_state(scene.id()).is_failed()
            {
                warn!("nature : modèle illisible {fichier}");
                commands.entity(*gabarit).try_despawn();
                *etat = EtatModele::Echec;
            }
        }
    }

    /// Imposteur de l'espèce `cle` (chemin du modèle de base), cuit depuis `loin` au premier appel.
    fn demander_imposteur(&mut self, cle: &str, loin: &Arc<ModeleAplati>) -> Dispo {
        match self.imposteurs.get(cle) {
            Some(EtatImposteur::Pret(m)) => Dispo::Pret(m.clone()),
            Some(EtatImposteur::Echec) => Dispo::Echec,
            Some(_) => Dispo::Attente,
            None => {
                self.imposteurs
                    .insert(cle.to_owned(), EtatImposteur::Demande(loin.clone()));
                Dispo::Attente
            }
        }
    }

    /// Imposteurs cuits et cuissons en cours.
    fn bilan_imposteurs(&self) -> (usize, usize) {
        let v = self.imposteurs.values();
        (
            v.clone().filter(|e| matches!(e, EtatImposteur::Pret(_))).count(),
            v.filter(|e| matches!(e, EtatImposteur::Demande(_) | EtatImposteur::Cuisson { .. }))
                .count(),
        )
    }

    /// Modèles aplatis.
    fn prets(&self) -> usize {
        self.modeles
            .values()
            .filter(|e| matches!(e, EtatModele::Pret(_)))
            .count()
    }
}

/// Scène d'un gabarit prête : lit chaque primitive (maillage, matériau, pose dans le modèle), écarte les `-col`, crée
/// les matériaux (météo pour le proche, simplifié pour les lots), puis retire le gabarit. Feuillage : normales
/// sphériques autour du centre de la couronne du modèle (copie du maillage) et matériau commun aux entités et aux lots
/// ([`preparer_materiau_feuillage`]).
#[allow(clippy::too_many_arguments)]
fn aplatir(
    pret: On<WorldInstanceReady>,
    mut commands: Commands,
    gabarits: Query<&Gabarit>,
    enfants: Query<&Children>,
    parents: Query<&ChildOf>,
    poses: Query<&Transform>,
    noms: Query<&Name>,
    pieces: Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    mut maillages: ResMut<Assets<Mesh>>,
    standards: Res<Assets<StandardMaterial>>,
    mut meteos: ResMut<Assets<MateriauMeteo>>,
    carte: Option<Res<mcf_meteo::CarteAbris>>,
    mut aplatis: ResMut<Aplatis>,
) {
    let racine = pret.event_target();
    let Ok(Gabarit(fichier)) = gabarits.get(racine) else {
        return;
    };
    // L'entité et ses ancêtres sous la racine.
    let lignee = |e: Entity| -> Vec<Entity> {
        std::iter::once(e)
            .chain(parents.iter_ancestors(e))
            .take_while(|&a| a != racine)
            .collect()
    };
    // 1. Primitives visibles : maillage, matériau source, pose dans le modèle.
    let mut pieces_vues = Vec::new();
    for e in enfants.iter_descendants(racine) {
        let Ok((maillage, materiau)) = pieces.get(e) else {
            continue;
        };
        if lignee(e)
            .into_iter()
            .any(|a| noms.get(a).is_ok_and(|n| n.as_str().contains("-col")))
        {
            continue;
        }
        // Pose dans le modèle : composée de l'entité vers la racine (exclue).
        let mut local = Affine3A::IDENTITY;
        for a in lignee(e) {
            if let Ok(t) = poses.get(a) {
                local = t.compute_affine() * local;
            }
        }
        let base = standards.get(&materiau.0).cloned().unwrap_or_default();
        pieces_vues.push((maillage.0.clone(), materiau.0.id(), base, local));
    }
    // 2. Centre de la couronne : boîte de tous les sommets du feuillage, dans le repère du modèle.
    let centre = feuillage::centre_couronne(
        pieces_vues
            .iter()
            .filter(|(_, _, base, _)| est_feuillage(base))
            .filter_map(|(m, _, _, local)| Some((positions(maillages.get(m)?)?, *local)))
            .flat_map(|(ps, local)| {
                ps.iter()
                    .map(move |p| local.transform_point3(Vec3::from(*p)))
                    .collect::<Vec<_>>()
            }),
    );
    // 3. Parties : feuillage = normales sphériques (copie du maillage), même matériau pour les entités et les lots.
    let mut parties = Vec::new();
    let mut rayon = 0.0f32;
    for (mut maillage, id_source, mut base, local) in pieces_vues {
        let feuille = est_feuillage(&base);
        if feuille {
            preparer_materiau_feuillage(&mut base);
            if let Some(c) = centre
                && let Some(copie) = maillage_spherique(maillages.get(&maillage), local, c)
            {
                maillage = maillages.add(copie);
            }
        }
        let meteo = aplatis
            .meteo
            .entry((id_source, feuille))
            .or_insert_with(|| meteos.add(mcf_meteo::materiau_objet(base.clone(), carte.as_deref())))
            .clone();
        let r = match maillages.get(&maillage).and_then(MeshAabb::get_aabb) {
            Some(b) => {
                let m = local.matrix3;
                let echelle = m.x_axis.length().max(m.y_axis.length()).max(m.z_axis.length());
                local.transform_point3(Vec3::from(b.center)).length()
                    + Vec3::from(b.half_extents).length() * echelle
            }
            None => RAYON_PAR_DEFAUT_M,
        };
        rayon = rayon.max(r);
        parties.push(Partie {
            maillage,
            meteo,
            lointain: MateriauLointain::depuis(&base, base.diffuse_transmission),
            standard: base,
            local,
        });
    }
    if parties.is_empty() {
        warn!("nature : aucun maillage visible dans {fichier}");
    }
    aplatis.modeles.insert(
        fichier.clone(),
        EtatModele::Pret(Arc::new(ModeleAplati { parties, rayon })),
    );
    commands.entity(racine).despawn();
}

/// Positions d'un maillage (`Float32x3`) ; `None` : absentes, autre format ou données déjà parties au GPU.
fn positions(m: &Mesh) -> Option<&Vec<[f32; 3]>> {
    match m.try_attribute_option(Mesh::ATTRIBUTE_POSITION).ok()?? {
        VertexAttributeValues::Float32x3(v) => Some(v),
        _ => None,
    }
}

/// Copie du maillage avec les normales sphériques (`mcf_monde::rendu::feuillage`) ; `None` : pas de normales lisibles.
fn maillage_spherique(source: Option<&Mesh>, local: Affine3A, centre: Vec3) -> Option<Mesh> {
    let source = source?;
    let ps = positions(source)?.clone();
    let mut copie = source.clone();
    let Ok(Some(VertexAttributeValues::Float32x3(normales))) =
        copie.try_attribute_mut_option(Mesh::ATTRIBUTE_NORMAL)
    else {
        return None;
    };
    feuillage::normales_spheriques(&ps, normales, local, centre, feuillage::PART_SPHERIQUE);
    Some(copie)
}

/// Matériau du feuillage, identique pour les entités proches et les lots (même éclairage des deux côtés de la
/// frontière) : transmission diffuse [`TRANSMISSION_FEUILLAGE`] ; deux faces SANS retournement de la normale (normales
/// sphériques) ; pas de carte de normales, d'occlusion ni de métal / rugosité en texture (le shader des lots ne les lit
/// pas). Ombres de la canopée gardées : aucune lumière ajoutée.
fn preparer_materiau_feuillage(m: &mut StandardMaterial) {
    m.diffuse_transmission = TRANSMISSION_FEUILLAGE;
    m.double_sided = false;
    m.cull_mode = None;
    m.normal_map_texture = None;
    m.occlusion_texture = None;
    m.metallic_roughness_texture = None;
}

/// Plante du niveau proche : pose, modèle, portée.
#[derive(Clone)]
struct PlanteProche {
    pose: Affine3A,
    modele: Arc<ModeleAplati>,
    portee: VisibilityRange,
}

/// Lot prévu : une partie d'un modèle, ses instances, l'échelle la plus grande.
struct LotPrevu {
    modele: Arc<ModeleAplati>,
    partie: usize,
    instances: Vec<InstanceLointaine>,
    echelle: f32,
    /// Vent du matériau du lot (m à 1 m de hauteur).
    vent: f32,
}

/// Vue d'un chunk, faite quand tous ses modèles sont aplatis.
struct PlanChunk {
    lots: Vec<LotPrevu>,
    proches: Vec<PlanteProche>,
    plantes: usize,
    sans_modele: usize,
}

/// Plan d'un chunk ; `None` tant qu'un de ses modèles est en chargement (le chunk attend, son chargement est lancé).
#[allow(clippy::too_many_arguments)]
fn planifier(
    reglage: &Reglage,
    plantes: &[PlanteTiree],
    commands: &mut Commands,
    assets: &AssetServer,
    catalogue: &CatalogueNature,
    etat: &mut NatureFlux,
    aplatis: &mut Aplatis,
    manquants: &mut BTreeMap<String, String>,
) -> Option<PlanChunk> {
    let mut lots: HashMap<(usize, usize, [u32; 4]), LotPrevu> = HashMap::new();
    let mut proches = Vec::new();
    let (mut attente, mut sans_modele, mut n) = (false, 0, 0);
    for p in plantes {
        let chemin = match catalogue.modeles.get(&p.modele) {
            Some(Ok(c)) => c.clone(),
            raison => {
                sans_modele += 1;
                manquants.entry(p.modele.clone()).or_insert_with(|| match raison {
                    Some(Err(r)) => r.clone(),
                    _ => "absent du catalogue de la nature".to_owned(),
                });
                continue;
            }
        };
        let base = match aplatis.demander(commands, assets, &chemin) {
            Dispo::Pret(m) => m,
            Dispo::Attente => {
                attente = true;
                continue;
            }
            Dispo::Echec => {
                sans_modele += 1;
                continue;
            }
        };
        let presents = etat.niveaux_presents(&catalogue.racine_assets, &chemin);
        let morceaux = morceaux(
            reglage.bandes,
            &[true, presents[0], presents[1], true],
            p.distance_m,
        );
        let seules: Vec<(f32, f32)> = morceaux.iter().map(|m| m.bande).collect();
        let portees = portees_nature(&seules, reglage.fondu_m);
        let pose = p.transform.compute_affine();
        let echelle = p.transform.scale.max_element();
        for (m, portee) in morceaux.iter().zip(portees) {
            // Imposteur : cuit depuis le modèle le plus lointain disponible ; échec = lot de ce modèle.
            let modele = if m.niveau == NIVEAU_IMPOSTEUR {
                let fichier_loin = [2u8, 1]
                    .into_iter()
                    .filter(|&n| presents[usize::from(n) - 1])
                    .find_map(|n| chemin_lod(&chemin, n));
                let loin = match fichier_loin {
                    None => base.clone(),
                    Some(f) => match aplatis.demander(commands, assets, &f) {
                        Dispo::Pret(x) => x,
                        Dispo::Attente => {
                            attente = true;
                            continue;
                        }
                        Dispo::Echec => base.clone(),
                    },
                };
                match aplatis.demander_imposteur(&chemin, &loin) {
                    Dispo::Pret(x) => x,
                    Dispo::Attente => {
                        attente = true;
                        continue;
                    }
                    Dispo::Echec => loin,
                }
            } else {
                // Niveau illisible : rabattu sur le niveau 0.
                match chemin_lod(&chemin, m.niveau as u8).filter(|_| m.niveau > 0) {
                    None => base.clone(),
                    Some(fichier) => match aplatis.demander(commands, assets, &fichier) {
                        Dispo::Pret(x) => x,
                        Dispo::Attente => {
                            attente = true;
                            continue;
                        }
                        Dispo::Echec => base.clone(),
                    },
                }
            };
            if m.proche && !reglage.lots_seulement {
                proches.push(PlanteProche { pose, modele, portee });
                continue;
            }
            // Lots seulement (herbe dense) : un lot par (maillage, matériau), chaque instance garde sa bande.
            let bande = if reglage.lots_seulement {
                [0.0; 4]
            } else {
                bande_de(&portee)
            };
            for (k, partie) in modele.parties.iter().enumerate() {
                let lot = lots
                    .entry((Arc::as_ptr(&modele) as usize, k, bande.map(f32::to_bits)))
                    .or_insert_with(|| LotPrevu {
                        modele: modele.clone(),
                        partie: k,
                        instances: Vec::new(),
                        echelle: 0.0,
                        vent: reglage.vent_m,
                    });
                lot.instances
                    .push(InstanceLointaine::new(&(pose * partie.local), &portee));
                lot.echelle = lot.echelle.max(echelle);
            }
        }
        n += 1;
    }
    (!attente).then(|| PlanChunk {
        lots: lots.into_values().collect(),
        proches,
        plantes: n,
        sans_modele,
    })
}

/// Lots d'un chunk sous un parent : une entité par (maillage, matériau, bande).
fn poser_lots(commands: &mut Commands, lots: Vec<LotPrevu>, couches: &RenderLayers) -> Entity {
    let parent = commands
        .spawn((ChunkNature, Transform::default(), Visibility::default()))
        .id();
    for lot in lots {
        let partie = &lot.modele.parties[lot.partie];
        let Some((centre, boite, ecart)) = pose_et_boite(&lot.instances, lot.modele.rayon * lot.echelle)
        else {
            continue;
        };
        let Some(bande) = bande_englobante(&lot.instances) else {
            continue;
        };
        let mut materiau = partie.lointain.clone();
        materiau.vent = lot.vent;
        commands.spawn((
            LotInstances::new(partie.maillage.clone(), materiau, &lot.instances),
            Transform::from_translation(centre),
            boite,
            portee_lot(bande, ecart),
            couches.clone(),
            PlanteNature,
            ChildOf(parent),
        ));
    }
    parent
}

/// Niveau proche d'un chunk sous un parent : une entité par plante et par primitive. Rend `(parent, entités)`.
fn poser_proches(
    commands: &mut Commands,
    proches: &[PlanteProche],
    ombre: bool,
    couches: &RenderLayers,
) -> (Entity, usize) {
    let parent = commands
        .spawn((ChunkNature, Transform::default(), Visibility::default()))
        .id();
    let mut n = 0;
    for p in proches {
        for partie in &p.modele.parties {
            let mut ec = commands.spawn((
                Mesh3d(partie.maillage.clone()),
                MeshMaterial3d(partie.meteo.clone()),
                Transform::from_matrix(Mat4::from(p.pose * partie.local)),
                p.portee.clone(),
                couches.clone(),
                PlanteNature,
                ChildOf(parent),
            ));
            if !ombre {
                ec.insert(NotShadowCaster);
            }
            n += 1;
        }
    }
    (parent, n)
}

/// Parent des entités d'un chunk (lots ou niveau proche).
#[derive(Component)]
pub struct ChunkNature;

/// Entité maillée posée par la nature (lot instancié ou primitive d'une plante proche). L'éditeur y ajoute son
/// calque par un observateur.
#[derive(Component, Debug, Clone, Copy)]
pub struct PlanteNature;

/// Calcul en cours des plantes d'un chunk.
struct TacheChunk {
    couche: CoucheFlux,
    chunk: Chunk,
    calcul: Task<(Vec<PlanteTiree>, bool)>,
}

/// Un chunk vivant : lots, plantes du niveau proche, entités proches si le chunk est près de l'œil.
struct ChunkVivant {
    /// Parent des lots (`None` sans rendu).
    lots: Option<Entity>,
    nb_lots: usize,
    instances_lots: usize,
    plantes: usize,
    proches: Arc<Vec<PlanteProche>>,
    /// Parent et nombre des entités du niveau proche.
    pres: Option<(Entity, usize)>,
}

/// Une couche : flux (lots) et flux proche (entités), index des chunks peints, chunks vivants.
struct EtatCouche {
    flux: Flux<Chunk>,
    pres: Flux<Chunk>,
    index: Index<Chunk>,
    chunks: HashMap<Chunk, ChunkVivant>,
    /// Chunks du flux proche dont les entités sont à (re)faire.
    pres_attente: HashSet<Chunk>,
}

impl EtatCouche {
    fn nouvelle(r: &Reglage) -> Self {
        Self {
            flux: Flux::nouveau(r.portee_m).avec_marge(r.marge_m),
            pres: Flux::nouveau(r.portee_pres()).avec_marge(r.marge_m),
            index: Index::default(),
            chunks: HashMap::new(),
            pres_attente: HashSet::new(),
        }
    }

    /// Retire un chunk et toutes ses entités.
    fn retirer(&mut self, commands: &mut Commands, k: Chunk) {
        if let Some(v) = self.chunks.remove(&k) {
            if let Some(e) = v.lots {
                commands.entity(e).despawn();
            }
            if let Some((e, _)) = v.pres {
                commands.entity(e).despawn();
            }
        }
        self.pres.oublier(k);
        self.pres_attente.remove(&k);
    }
}

/// Le point `(x, z)` est dans un des disques.
fn dans_disques(disques: &[(P2, f64)], x: f64, z: f64) -> bool {
    disques
        .iter()
        .any(|(c, r)| (x - c[0]).powi(2) + (z - c[1]).powi(2) <= r * r)
}

/// Un disque touche le carré `(centre, demi-côté)`.
fn disque_touche_carre(disques: &[(P2, f64)], centre: P2, demi: f64) -> bool {
    disques.iter().any(|(c, r)| {
        let dx = ((c[0] - centre[0]).abs() - demi).max(0.0);
        let dz = ((c[1] - centre[1]).abs() - demi).max(0.0);
        dx * dx + dz * dz <= r * r
    })
}

/// Gomme : retire des chunks vivants les plantes dont le pied est dans un des `disques`, à l'image en cours. Lots :
/// copie sans ces instances (lot vide : entité retirée). Niveau proche : entités refaites sans ces plantes.
fn effacer_vues(
    etat: &mut NatureFlux,
    reglages: &ReglagesNature,
    disques: &[(P2, f64)],
    commands: &mut Commands,
    lots: &mut Query<&mut LotInstances>,
    enfants: &Query<&Children>,
) {
    let retirer = |o: Vec3| dans_disques(disques, f64::from(o.x), f64::from(o.z));
    for c in CoucheFlux::TOUTES {
        let herbe_tuiles = c == CoucheFlux::Herbe && reglages.herbe_dense;
        // Demi-côté de la clé, plus 1 m : un pied tiré au bord peut déborder un peu (pose arrondie).
        let demi = if herbe_tuiles {
            COTE_TUILE_HERBE_M
        } else {
            COTE_CHUNK_M
        } / 2.0
            + 1.0;
        let ombre = reglages.couche(c).ombre;
        let couche = &mut etat.couches[c.rang()];
        for (&k, v) in &mut couche.chunks {
            if !disque_touche_carre(disques, centre_cle(c, k, reglages.herbe_dense), demi) {
                continue;
            }
            if let Some(parent) = v.lots
                && let Ok(fils) = enfants.get(parent)
            {
                for e in fils.iter() {
                    let Ok(mut lot) = lots.get_mut(e) else {
                        continue;
                    };
                    let Some(reste) = lot.sans(retirer) else {
                        continue;
                    };
                    v.instances_lots = v.instances_lots.saturating_sub(lot.nombre() - reste.nombre());
                    if reste.nombre() == 0 {
                        commands.entity(e).despawn();
                    } else {
                        *lot = reste;
                    }
                }
            }
            let gardees: Vec<PlanteProche> = v
                .proches
                .iter()
                .filter(|p| !retirer(Vec3::from(p.pose.translation)))
                .cloned()
                .collect();
            if gardees.len() != v.proches.len() {
                v.plantes = v.plantes.saturating_sub(v.proches.len() - gardees.len());
                v.proches = Arc::new(gardees);
                if let Some((ancien, _)) = v.pres.take() {
                    commands.entity(ancien).despawn();
                    v.pres = Some(poser_proches(
                        commands,
                        &v.proches,
                        ombre,
                        &reglages.couches_rendu,
                    ));
                }
            }
        }
    }
}

/// Bilan d'une couche.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BilanCouche {
    /// Plantes vivantes.
    pub instances: usize,
    /// Chunks vivants.
    pub chunks: usize,
    /// Chunks en attente de création.
    pub file: usize,
    /// Chunks en attente de retrait.
    pub retraits: usize,
    /// Lots instanciés (entités non maillées).
    pub lots: usize,
    /// Instances dans les lots.
    pub instances_lots: usize,
    /// Entités maillées du niveau proche.
    pub entites_proches: usize,
}

/// Bilan du streaming, par couche dans l'ordre de [`CoucheFlux::TOUTES`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BilanNature {
    /// Arbres, buissons, herbe.
    pub couches: [BilanCouche; 3],
    /// Tâches de génération en vol.
    pub taches: usize,
    /// Chunks calculés en attente du budget de création (ou de leurs modèles).
    pub prets: usize,
    /// Modèles aplatis.
    pub modeles: usize,
    /// Imposteurs cuits.
    pub imposteurs: usize,
    /// Cuissons d'imposteurs en cours ou demandées.
    pub cuissons: usize,
}

/// État du streaming de la végétation (diagnostic : [`NatureFlux::bilan`]).
#[derive(Resource)]
pub struct NatureFlux {
    couches: [EtatCouche; 3],
    instantane: Option<Arc<Instantane>>,
    taches: Vec<TacheChunk>,
    /// Résultats qui attendent le budget de création ou leurs modèles.
    prets: Vec<(CoucheFlux, Chunk, Vec<PlanteTiree>)>,
    /// Chunks vivants à refaire (pinceau, carte changée), avant les nouveaux.
    a_refaire: Vec<(CoucheFlux, Chunk)>,
    /// Réglages des couches et de l'index ; `None` : rien n'est encore fait.
    reglages: Option<ReglagesNature>,
    /// Le rendu est là (maillages, matériaux, glTF) : les plantes sont posées. Sinon, tirage seulement.
    rendu: bool,
    /// Bilan de la dernière image.
    bilan: BilanNature,
    /// Modèles manquants `(identifiant, raison)` du dernier chunk qui en avait.
    manquants: Vec<(String, String)>,
    /// Plantes sans modèle à la dernière image qui en avait.
    sans_modele: usize,
    /// Niveaux de détail présents par chemin de modèle : `[LOD1, LOD2]`.
    niveaux: HashMap<String, [bool; 2]>,
    /// Chunks coupés par le plafond (avertissement donné une fois par chunk).
    coupes: HashSet<(CoucheFlux, Chunk)>,
    /// Herbe dense : cellules de génération peintes de la couche herbe (refaites avec l'instantané).
    cellules_herbe: HashSet<Cellule>,
    /// Herbe dense : tuile de l'œil au dernier index de l'anneau ; `None` = index à refaire.
    tuile_oeil_herbe: Option<Chunk>,
}

impl Default for NatureFlux {
    fn default() -> Self {
        Self {
            couches: ReglagesNature::default()
                .couches
                .map(|r| EtatCouche::nouvelle(&r)),
            instantane: None,
            taches: Vec::new(),
            prets: Vec::new(),
            a_refaire: Vec::new(),
            reglages: None,
            rendu: false,
            bilan: BilanNature::default(),
            manquants: Vec::new(),
            sans_modele: 0,
            niveaux: HashMap::new(),
            coupes: HashSet::new(),
            cellules_herbe: HashSet::new(),
            tuile_oeil_herbe: None,
        }
    }
}

impl NatureFlux {
    /// Plantes vivantes de la couche.
    pub fn instances(&self, c: CoucheFlux) -> usize {
        self.couches[c.rang()].chunks.values().map(|v| v.plantes).sum()
    }

    /// Bilan du streaming à la dernière image (panneau Nature, `etat` du pont distant).
    pub fn bilan(&self) -> BilanNature {
        self.bilan
    }

    /// Modèles manquants `(identifiant, raison)` et plantes sans modèle, notés à la dernière image qui en avait.
    pub fn manquants(&self) -> (&[(String, String)], usize) {
        (&self.manquants, self.sans_modele)
    }

    /// Les plantes sont posées en entités (rendu présent). Sinon, le tirage seul tourne.
    pub fn rendu(&self) -> bool {
        self.rendu
    }

    /// Bilan des couches et des tâches (sans les modèles ni les imposteurs).
    fn bilan_flux(&self) -> BilanNature {
        BilanNature {
            couches: CoucheFlux::TOUTES.map(|c| {
                let couche = &self.couches[c.rang()];
                let (file, retraits) = couche.flux.en_attente();
                let v = couche.chunks.values();
                BilanCouche {
                    instances: self.instances(c),
                    chunks: couche.flux.vivants(),
                    file,
                    retraits,
                    lots: v.clone().map(|v| v.nb_lots).sum(),
                    instances_lots: v.clone().map(|v| v.instances_lots).sum(),
                    entites_proches: v.filter_map(|v| v.pres.map(|(_, n)| n)).sum(),
                }
            }),
            taches: self.taches.len(),
            prets: self.prets.len(),
            modeles: 0,
            imposteurs: 0,
            cuissons: 0,
        }
    }

    /// Oublie la tâche et le résultat en attente d'un chunk.
    fn abandonner(&mut self, c: CoucheFlux, k: Chunk) {
        self.taches.retain(|t| (t.couche, t.chunk) != (c, k));
        self.prets.retain(|(pc, pk, _)| (*pc, *pk) != (c, k));
        self.a_refaire.retain(|x| *x != (c, k));
    }

    /// Niveaux 1 et 2 présents sur le disque pour le modèle `chemin` (lu une fois).
    fn niveaux_presents(&mut self, racine: &std::path::Path, chemin: &str) -> [bool; 2] {
        if let Some(n) = self.niveaux.get(chemin) {
            return *n;
        }
        let present = |n: u8| chemin_lod(chemin, n).is_some_and(|p| racine.join(p).is_file());
        let n = [present(1), present(2)];
        self.niveaux.insert(chemin.to_owned(), n);
        n
    }
}

/// Systèmes de la nature. L'hôte place cet ensemble (l'éditeur : après son pinceau, dans son module Carte).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct NatureSet;

/// Point de vue de la nature : la `Transform` de l'entité qui porte ce composant (une caméra racine). Aucune : rien
/// n'est voulu, tout se retire. Plusieurs : la première trouvée.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct OeilNature;

/// Ce qui a changé dans la carte depuis la dernière lecture.
#[derive(Debug, Clone, PartialEq)]
enum Changement {
    Tout,
    Zones(Vec<(P2, f64)>),
}

/// Carte à afficher, donnée par l'hôte. Lue par [`McfNaturePlugin`] à l'image qui suit un changement.
#[derive(Resource, Default)]
pub struct SourceNature {
    instantane: Option<Arc<Instantane>>,
    changement: Option<Changement>,
    /// Disques à vider de l'écran tout de suite (gomme), sans attendre la régénération des chunks.
    effacements: Vec<(P2, f64)>,
}

impl SourceNature {
    /// Nouvelle carte (ou relief, routes, bâti changés) : tous les chunks vivants sont refaits. `None` : aucune
    /// plante.
    pub fn remplacer(&mut self, instantane: Option<Instantane>) {
        self.instantane = instantane.map(Arc::new);
        self.changement = Some(Changement::Tout);
    }

    /// Végétation changée seulement dans ces disques `(centre, rayon)` (pinceau) : seuls les chunks touchés sont
    /// refaits. Sans disque : comme [`Self::remplacer`].
    pub fn retoucher(&mut self, instantane: Option<Instantane>, zones: Vec<(P2, f64)>) {
        self.instantane = instantane.map(Arc::new);
        self.changement = match (self.changement.take(), zones.is_empty()) {
            (_, true) | (Some(Changement::Tout), _) => Some(Changement::Tout),
            (Some(Changement::Zones(mut z)), false) => {
                z.extend(zones);
                Some(Changement::Zones(z))
            }
            (None, false) => Some(Changement::Zones(zones)),
        };
    }

    /// Gomme : retire de l'écran, à l'image en cours, les plantes vivantes dont le pied est dans le disque
    /// `(centre, rayon)` (lots instanciés et niveau proche, toutes les couches). Les chunks touchés restent à refaire
    /// par [`Self::retoucher`] : la régénération donne ensuite la densité exacte.
    pub fn effacer_tout_de_suite(&mut self, centre: P2, rayon: f64) {
        if rayon.is_finite() && rayon > 0.0 && centre.iter().all(|v| v.is_finite()) {
            self.effacements.push((centre, rayon));
        }
    }

    /// Dernier instantané donné.
    pub fn instantane(&self) -> Option<&Instantane> {
        self.instantane.as_deref()
    }
}

/// Modèles des plantes, donnés par l'hôte.
#[derive(Resource, Default, Debug, Clone)]
pub struct CatalogueNature {
    /// Identifiant de modèle (palettes des biomes) → chemin d'asset `.glb` lu par `AssetServer` (vérifié par
    /// l'hôte), ou raison du manque, montrée à l'utilisateur. Identifiant absent : « absent du catalogue de la
    /// nature ».
    pub modeles: HashMap<String, Result<String, String>>,
    /// Dossier des assets sur le disque : présence des fichiers `<nom>_LOD1.glb` et `<nom>_LOD2.glb`.
    pub racine_assets: PathBuf,
}

/// Végétation de la carte en streaming autour de [`OeilNature`] (voir la doc du module). L'hôte ajoute aussi
/// `mcf_meteo::McfMateriauMeteoPlugin` (matériau des plantes proches, comme le décor). Sans rendu ni glTF : tirage
/// et streaming seulement, aucune entité.
pub struct McfNaturePlugin;

impl Plugin for McfNaturePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NatureFlux>()
            .init_resource::<Aplatis>()
            .init_resource::<SourceNature>()
            .init_resource::<CatalogueNature>()
            .init_resource::<ReglagesNature>()
            .add_systems(Update, suivre.in_set(NatureSet));
        // Lots instanciés et imposteurs : seulement avec le rendu (pas dans une appli de test sans fenêtre).
        if app.get_sub_app(bevy::render::RenderApp).is_some() && !app.is_plugin_added::<McfInstancesPlugin>()
        {
            app.add_plugins(McfInstancesPlugin);
        }
        if app.get_sub_app(bevy::render::RenderApp).is_some() && !app.is_plugin_added::<McfImposteursPlugin>()
        {
            app.add_plugins(McfImposteursPlugin);
        }
    }

    /// Rendu présent (maillages, matériaux, matériau météo, scènes) : aplatissement des modèles et cuisson des
    /// imposteurs. Lu ici, quand tous les plugins de l'hôte sont construits.
    fn finish(&self, app: &mut App) {
        let w = app.world();
        let rendu = w.contains_resource::<Assets<Mesh>>()
            && w.contains_resource::<Assets<StandardMaterial>>()
            && w.contains_resource::<Assets<MateriauMeteo>>()
            && w.contains_resource::<Assets<WorldAsset>>();
        app.world_mut().resource_mut::<NatureFlux>().rendu = rendu;
        if rendu {
            app.add_observer(aplatir)
                .add_systems(Update, cuire_imposteurs.before(suivre).in_set(NatureSet));
        } else {
            info!("nature : pas de rendu, tirage seulement (aucune plante posée)");
        }
    }
}

/// Cuissons d'imposteurs en cours au plus. Une cuisson = 2 × `TUILES` caméras (16 vues de plus par image) :
/// 6 cuissons à la fois (96 vues) ont fait perdre le GPU (`DeviceLost`, essai du 2026-12-15).
const CUISSONS_SIMULTANEES: usize = 1;

/// Lance les cuissons demandées (au plus [`CUISSONS_SIMULTANEES`] en cours) et passe les cuissons finies (racine
/// vue vivante puis disparue) à « prêt ». Sans le rendu (appli de test), aucune cuisson ne se lance.
#[allow(clippy::too_many_arguments)]
fn cuire_imposteurs(
    mut commands: Commands,
    mut aplatis: ResMut<Aplatis>,
    images: Option<ResMut<Assets<Image>>>,
    standards: Option<ResMut<Assets<StandardMaterial>>>,
    normales: Option<ResMut<Assets<MateriauNormales>>>,
    mut maillages: ResMut<Assets<Mesh>>,
    cuissons: Query<(), With<CuissonImposteur>>,
) {
    let (Some(mut images), Some(mut standards), Some(mut normales)) = (images, standards, normales) else {
        return;
    };
    let aplatis = &mut *aplatis;
    if aplatis.imposteurs.is_empty() {
        return;
    }
    let carre = aplatis
        .carre
        .get_or_insert_with(|| maillages.add(imposteurs::carre()))
        .clone();
    let mut en_cours = aplatis
        .imposteurs
        .values()
        .filter(|e| matches!(e, EtatImposteur::Cuisson { .. }))
        .count();
    for etat in aplatis.imposteurs.values_mut() {
        let suivant = match etat {
            EtatImposteur::Demande(loin) if en_cours < CUISSONS_SIMULTANEES => {
                en_cours += 1;
                let pieces: Vec<PieceCuisson> = loin
                    .parties
                    .iter()
                    .map(|p| PieceCuisson {
                        maillage: p.maillage.clone(),
                        materiau: p.standard.clone(),
                        local: p.local,
                    })
                    .collect();
                let rang = aplatis.rang;
                aplatis.rang = aplatis.rang.wrapping_add(1);
                Some(
                    match imposteurs::cuire(
                        &mut commands,
                        &mut images,
                        &mut standards,
                        &mut normales,
                        &maillages,
                        &pieces,
                        rang,
                    ) {
                        Some((racine, imp)) => {
                            // Rugosité et transmission du feuillage du modèle (même éclairage que les lots).
                            let feuille = loin.parties.iter().find(|p| p.lointain.transmission > 0.0);
                            let lointain = MateriauLointain::imposteur(
                                &imp,
                                feuille.map_or(0.9, |p| p.lointain.rugosite),
                                feuille.map_or(TRANSMISSION_FEUILLAGE, |p| p.lointain.transmission),
                            );
                            let modele = Arc::new(ModeleAplati {
                                parties: vec![Partie {
                                    maillage: carre.clone(),
                                    meteo: Handle::default(),
                                    lointain,
                                    standard: StandardMaterial::default(),
                                    local: Affine3A::IDENTITY,
                                }],
                                rayon: imp.rayon(),
                            });
                            EtatImposteur::Cuisson {
                                racine,
                                vue: false,
                                modele,
                            }
                        }
                        None => {
                            warn!("nature : imposteur impossible (modèle sans boîte lisible)");
                            EtatImposteur::Echec
                        }
                    },
                )
            }
            EtatImposteur::Cuisson { racine, vue, modele } => {
                if cuissons.contains(*racine) {
                    *vue = true;
                    None
                } else if *vue {
                    Some(EtatImposteur::Pret(modele.clone()))
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(s) = suivant {
            *etat = s;
        }
    }
}

/// Index refaits depuis l'instantané ; chunks vivants touchés (tous, ou ceux des `zones`) mis à refaire.
fn rafraichir(etat: &mut NatureFlux, reglages: &ReglagesNature, zones: Option<&[(P2, f64)]>) {
    let dense = reglages.herbe_dense;
    let inst = etat.instantane.clone();
    for c in CoucheFlux::TOUTES {
        if c == CoucheFlux::Herbe && dense {
            // Herbe dense : index de l'anneau autour de l'œil, refait dans `suivre`.
            etat.cellules_herbe = inst
                .as_deref()
                .map(|i| cellules_herbe(&i.vegetation))
                .unwrap_or_default();
            etat.tuile_oeil_herbe = None;
            continue;
        }
        let chunks = inst
            .as_deref()
            .map(|i| chunks_peints(&i.vegetation, c))
            .unwrap_or_default();
        etat.couches[c.rang()].index = Index::construire(chunks.into_iter().map(|k| (k, centre_chunk(k))));
    }
    // Chunks vivants touchés : ceux des coups de pinceau, ou tous si autre chose a changé.
    let touches: Option<HashSet<Chunk>> =
        zones.map(|z| z.iter().flat_map(|&(p, r)| chunks_du_disque(p, r)).collect());
    let mut a_refaire = Vec::new();
    for c in CoucheFlux::TOUTES {
        // Herbe dense : la clé est une tuile de 16 m, touchée si son chunk de 128 m l'est.
        let chunk_de_cle = |k: Chunk| {
            if c == CoucheFlux::Herbe && dense {
                chunk_de_tuile_herbe(k)
            } else {
                k
            }
        };
        for &k in etat.couches[c.rang()].chunks.keys() {
            if touches.as_ref().is_none_or(|t| t.contains(&chunk_de_cle(k))) {
                a_refaire.push((c, k));
            }
        }
        // Tâches en vol sur un chunk touché : relancées avec le nouvel instantané.
        for t in &etat.taches {
            if t.couche == c
                && touches
                    .as_ref()
                    .is_none_or(|s| s.contains(&chunk_de_cle(t.chunk)))
            {
                a_refaire.push((c, t.chunk));
            }
        }
    }
    for (c, k) in a_refaire {
        etat.abandonner(c, k);
        etat.a_refaire.push((c, k));
    }
}

impl NatureFlux {
    /// Réglages changés (ou premier passage) : toutes les entités retirées, couches refaites, index refaits.
    fn reinitialiser(&mut self, commands: &mut Commands, reglages: &ReglagesNature) {
        for couche in &mut self.couches {
            let cles: Vec<Chunk> = couche.chunks.keys().copied().collect();
            for k in cles {
                couche.retirer(commands, k);
            }
        }
        self.couches = reglages.couches.map(|r| EtatCouche::nouvelle(&r));
        self.taches.clear();
        self.prets.clear();
        self.a_refaire.clear();
        self.coupes.clear();
        self.cellules_herbe.clear();
        self.tuile_oeil_herbe = None;
        self.reglages = Some(reglages.clone());
        rafraichir(self, reglages, None);
    }
}

/// Streaming de la végétation autour de [`OeilNature`].
#[allow(clippy::too_many_arguments)]
fn suivre(
    mut commands: Commands,
    assets: Res<AssetServer>,
    catalogue: Res<CatalogueNature>,
    reglages: Res<ReglagesNature>,
    oeils: Query<&Transform, With<OeilNature>>,
    mut source: ResMut<SourceNature>,
    mut aplatis: ResMut<Aplatis>,
    mut etat: ResMut<NatureFlux>,
    mut lots: Query<&mut LotInstances>,
    enfants: Query<&Children>,
) {
    let etat = &mut *etat;
    let reglages = &*reglages;
    // 0. Réglages changés (ou premier passage) : tout est refait.
    if etat.reglages.as_ref() != Some(reglages) {
        etat.reinitialiser(&mut commands, reglages);
    }

    // 0 bis. Gomme : plantes retirées de l'écran à cette image (la régénération suit, étape 1).
    let effacements = std::mem::take(&mut source.effacements);
    if !effacements.is_empty() && etat.rendu {
        effacer_vues(etat, reglages, &effacements, &mut commands, &mut lots, &enfants);
    }

    // 1. Carte changée : instantané, index, chunks à refaire.
    if source.changement.is_some() {
        let changement = source.changement.take();
        etat.instantane = source.instantane.clone();
        let zones = match &changement {
            Some(Changement::Zones(z)) => Some(z.as_slice()),
            _ => None,
        };
        rafraichir(etat, reglages, zones);
    }

    // 2. Ensembles voulus autour de l'œil (lots, niveau proche), retraits.
    let oeil: Option<P2> = oeils
        .iter()
        .next()
        .map(|t| [f64::from(t.translation.x), f64::from(t.translation.z)]);
    // Herbe dense : index de l'anneau refait quand l'œil change de tuile (ou après un nouvel instantané).
    if reglages.herbe_dense
        && let Some(oeil) = oeil
        && etat.tuile_oeil_herbe != Some(tuile_herbe(oeil))
    {
        etat.tuile_oeil_herbe = Some(tuile_herbe(oeil));
        let r = reglages.couche(CoucheFlux::Herbe);
        let rayon = r.portee_m + r.marge_m + COTE_TUILE_HERBE_M;
        let tuiles = tuiles_herbe_autour(&etat.cellules_herbe, oeil, rayon);
        etat.couches[CoucheFlux::Herbe.rang()].index =
            Index::construire(tuiles.into_iter().map(|k| (k, centre_tuile_herbe(k))));
    }
    for c in CoucheFlux::TOUTES {
        let couche = &mut etat.couches[c.rang()];
        couche.flux.mettre_a_jour(&couche.index, oeil);
        let mut retraits = Vec::new();
        while let Some(k) = couche.flux.prochain_retrait() {
            couche.retirer(&mut commands, k);
            retraits.push(k);
        }
        couche.pres.mettre_a_jour(&couche.index, oeil);
        while let Some(k) = couche.pres.prochain_retrait() {
            if let Some((e, _)) = couche.chunks.get_mut(&k).and_then(|v| v.pres.take()) {
                commands.entity(e).despawn();
            }
            couche.pres_attente.remove(&k);
        }
        while let Some(k) = couche.pres.prochain() {
            couche.pres_attente.insert(k);
        }
        for k in retraits {
            etat.abandonner(c, k);
            etat.coupes.remove(&(c, k));
        }
    }

    // 3. Résultats prêts.
    let mut finis = Vec::new();
    etat.taches.retain_mut(|t| match check_ready(&mut t.calcul) {
        Some((plantes, coupe)) => {
            finis.push((t.couche, t.chunk, plantes, coupe));
            false
        }
        None => true,
    });
    for (c, k, plantes, coupe) in finis {
        if coupe && etat.coupes.insert((c, k)) {
            warn!(
                "nature : chunk {k:?} ({c:?}) coupé à {} plantes (plafond)",
                plantes.len()
            );
        }
        etat.prets.push((c, k, plantes));
    }

    // 4. Lancements : chunks à refaire d'abord, puis nouveaux (arbres, buissons, herbe ; le plus proche d'abord).
    if let Some(inst) = etat.instantane.clone() {
        while etat.taches.len() < reglages.taches_en_vol {
            let suivant = etat.a_refaire.pop().or_else(|| {
                CoucheFlux::TOUTES
                    .into_iter()
                    .find_map(|c| etat.couches[c.rang()].flux.prochain().map(|k| (c, k)))
            });
            let Some((c, k)) = suivant else {
                break;
            };
            let inst = inst.clone();
            let dense = reglages.herbe_dense;
            let plafond = reglages.couche(c).plafond;
            let calcul = AsyncComputeTaskPool::get().spawn(async move {
                if c == CoucheFlux::Herbe && dense {
                    herbe_de_tuile(&inst, k, plafond)
                } else {
                    plantes_du_chunk(&inst, c, k, plafond)
                }
            });
            etat.taches.push(TacheChunk {
                couche: c,
                chunk: k,
                calcul,
            });
        }
    }

    // 5. Niveau proche des chunks près de l'œil (le plus proche d'abord), AVANT les lots lointains : ce qui est
    // devant la caméra passe en premier dans le budget de l'image (pop-in, N4). Sans rendu : rien à poser.
    let debut = Instant::now();
    let dans_budget = |crees: usize| {
        crees < reglages.budget_entites && debut.elapsed().as_secs_f32() * 1000.0 < reglages.budget_ms
    };
    let mut crees = 0;
    if etat.rendu {
        aplatis.surveiller(&mut commands, &assets);
        let o = oeil.unwrap_or_default();
        for c in CoucheFlux::TOUTES {
            let ombre = reglages.couche(c).ombre;
            let couche = &mut etat.couches[c.rang()];
            let mut a_faire: Vec<(f64, Chunk)> = couche
                .pres_attente
                .iter()
                .filter(|k| couche.chunks.contains_key(k))
                .map(|&k| {
                    let p = centre_cle(c, k, reglages.herbe_dense);
                    ((p[0] - o[0]).hypot(p[1] - o[1]), k)
                })
                .collect();
            a_faire.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, k) in a_faire {
                if !dans_budget(crees) {
                    break;
                }
                let Some(v) = couche.chunks.get_mut(&k) else {
                    continue;
                };
                let (parent, n) = poser_proches(&mut commands, &v.proches, ombre, &reglages.couches_rendu);
                if let Some((ancien, _)) = v.pres.replace((parent, n)) {
                    commands.entity(ancien).despawn();
                }
                couche.pres_attente.remove(&k);
                crees += n + 1;
            }
        }
    }

    // 6. Lots des chunks prêts, dans le reste du budget. Un chunk dont un modèle charge encore attend. Un chunk posé
    // ici reçoit son niveau proche à l'image suivante (étape 5). Sans rendu : le chunk est noté vivant, sans entité.
    let mut manquants = BTreeMap::new();
    let mut sans_modele = 0;
    let mut reportes = Vec::new();
    while dans_budget(crees) {
        let Some((c, k, plantes)) = etat.prets.pop() else {
            break;
        };
        let vivant = if etat.rendu {
            let reglage = *reglages.couche(c);
            let Some(plan) = planifier(
                &reglage,
                &plantes,
                &mut commands,
                &assets,
                &catalogue,
                etat,
                &mut aplatis,
                &mut manquants,
            ) else {
                reportes.push((c, k, plantes));
                continue;
            };
            sans_modele += plan.sans_modele;
            let nb_lots = plan.lots.len();
            let instances_lots = plan.lots.iter().map(|l| l.instances.len()).sum();
            let lots = poser_lots(&mut commands, plan.lots, &reglages.couches_rendu);
            crees += nb_lots + 1;
            ChunkVivant {
                lots: Some(lots),
                nb_lots,
                instances_lots,
                plantes: plan.plantes,
                proches: Arc::new(plan.proches),
                pres: None,
            }
        } else {
            crees += 1;
            ChunkVivant {
                lots: None,
                nb_lots: 0,
                instances_lots: 0,
                plantes: plantes.len(),
                proches: Arc::new(Vec::new()),
                pres: None,
            }
        };
        let couche = &mut etat.couches[c.rang()];
        let ancien = couche.chunks.insert(k, vivant);
        if let Some(ancien) = ancien {
            // Chunk refait : les anciens lots partent quand les nouveaux sont posés ; les anciennes entités proches
            // restent jusqu'aux nouvelles (étape 5, image suivante).
            if let Some(e) = ancien.lots {
                commands.entity(e).despawn();
            }
            if let Some(pres) = ancien.pres {
                if let Some(v) = couche.chunks.get_mut(&k) {
                    v.pres = Some(pres);
                }
                couche.pres_attente.insert(k);
            }
        }
    }
    etat.prets.extend(reportes);

    // 7. Bilan.
    let mut bilan = etat.bilan_flux();
    bilan.modeles = aplatis.prets();
    (bilan.imposteurs, bilan.cuissons) = aplatis.bilan_imposteurs();
    etat.bilan = bilan;
    if sans_modele > 0 {
        let manquants: Vec<(String, String)> = manquants.into_iter().collect();
        if manquants != etat.manquants {
            warn!("nature : {sans_modele} plantes sans modèle ; modèles manquants : {manquants:?}");
        }
        etat.manquants = manquants;
        etat.sans_modele = sans_modele;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gomme : disques et clés de chunk touchées.
    #[test]
    fn disques_de_la_gomme() {
        let d = [([2.0, 10.0], 5.0)];
        assert!(dans_disques(&d, 5.0, 14.0));
        assert!(!dans_disques(&d, 6.0, 14.0));
        // Chunk de 128 m centré en 64, 64 : le disque mord dedans ; un chunk loin, non.
        assert!(disque_touche_carre(&d, [64.0, 64.0], 64.0));
        assert!(
            disque_touche_carre(&d, [-64.0, 64.0], 64.0),
            "disque à cheval sur la limite x = 0"
        );
        assert!(!disque_touche_carre(&d, [-200.0, 64.0], 64.0));
        // Coin : distance au coin (0, 0) = 10,2 m > 5 m.
        assert!(!disque_touche_carre(&d, [-64.0, -64.0], 64.0));
    }

    /// Chaque couche avec chaque choix (imposteurs, herbe dense).
    fn tous_les_reglages() -> impl Iterator<Item = (CoucheFlux, bool, bool)> {
        CoucheFlux::TOUTES.into_iter().flat_map(|c| {
            [(false, false), (false, true), (true, false), (true, true)]
                .into_iter()
                .map(move |(i, d)| (c, i, d))
        })
    }

    #[test]
    fn herbe_dense_coupable_par_la_variable() {
        assert!(herbe_dense_selon(Some("1")));
        assert!(!herbe_dense_selon(Some("0")));
        assert_eq!(herbe_dense_selon(None), HERBE_DENSE);
        assert_eq!(herbe_dense_selon(Some("oui")), HERBE_DENSE);
    }

    #[test]
    fn tuiles_d_herbe_dense() {
        // Tuile ↔ cellule ↔ chunk, négatifs compris.
        assert_eq!(tuile_herbe([0.5, 15.9]), (0, 0));
        assert_eq!(tuile_herbe([-0.5, 16.0]), (-1, 1));
        assert_eq!(cellule_de_tuile_herbe((3, 4)), Cellule { x: 0, z: 1 });
        assert_eq!(cellule_de_tuile_herbe((-1, -4)), Cellule { x: -1, z: -1 });
        assert_eq!(chunk_de_tuile_herbe((7, 8)), (0, 1));
        assert_eq!(chunk_de_tuile_herbe((-1, 0)), (-1, 0));
        let b = boite_tuile_herbe((-1, 2));
        assert_eq!((b.min, b.max), ([-16.0, 32.0], [0.0, 48.0]));
        // Anneau : seulement les tuiles des cellules peintes, dans le disque.
        let peintes: HashSet<Cellule> = [Cellule { x: 0, z: 0 }].into_iter().collect();
        let v = tuiles_herbe_autour(&peintes, [32.0, 32.0], 104.0);
        assert_eq!(v.len(), 16, "les 16 tuiles de la cellule (0, 0)");
        assert!(
            v.iter()
                .all(|&k| cellule_de_tuile_herbe(k) == Cellule { x: 0, z: 0 })
        );
        let loin = tuiles_herbe_autour(&peintes, [1_000.0, 1_000.0], 104.0);
        assert!(loin.is_empty());
        assert!(tuiles_herbe_autour(&peintes, [0.0, 0.0], f64::NAN).is_empty());
        // Disque de 104 m sur une carte toute peinte : environ π × 104² / 16² ≈ 133 tuiles.
        let toutes: HashSet<Cellule> = (-3..=3)
            .flat_map(|x| (-3..=3).map(move |z| Cellule { x, z }))
            .collect();
        let n = tuiles_herbe_autour(&toutes, [0.0, 0.0], 104.0).len();
        assert!((110..=150).contains(&n), "{n} tuiles");
    }

    #[test]
    fn densite_et_vue_de_l_herbe_dense() {
        let pas = pas_herbe_dense(900.0);
        assert!((pas - 0.962).abs() < 0.01, "pas {pas}");
        assert_eq!(pas_herbe_dense(0.0), PAS_GRILLE_MAX_M);
        assert_eq!(pas_herbe_dense(f32::NAN), PAS_GRILLE_MAX_M);
        // Distance de vue tirée par touffe, stable, dans [0,35 ; 1] × la distance de la plante.
        let mut i = Instance {
            id: mcf_vegetation::IdInstance {
                zone: 7,
                cellule: Cellule { x: -2, z: 5 },
                rang: 0,
            },
            espece: 0,
            catalogue: 0,
            x_cm: 0,
            z_cm: 0,
            altitude_m: 0.0,
            echelle_milliemes: 1_000,
            rotation: 0,
            inclinaison_mrad: 0,
            inclinaison_direction: 0,
        };
        let mut vues = Vec::new();
        for rang in 0..200 {
            i.id.rang = rang;
            let d = distance_touffe(70.0, &i);
            assert!((PART_VUE_HERBE_MIN * 70.0..=70.0).contains(&d), "{d}");
            assert_eq!(d, distance_touffe(70.0, &i));
            vues.push(d);
        }
        let moyenne = vues.iter().sum::<f32>() / vues.len() as f32;
        assert!((40.0..52.0).contains(&moyenne), "moyenne {moyenne}");
    }

    #[test]
    fn cellules_et_chunks_alignes() {
        assert_eq!(CELLULES_PAR_CHUNK, 2);
        assert_eq!(chunk_de_cellule(Cellule { x: 0, z: 1 }), (0, 0));
        assert_eq!(chunk_de_cellule(Cellule { x: 2, z: -1 }), (1, -1));
        assert_eq!(chunk_de_cellule(Cellule { x: -2, z: -3 }), (-1, -2));
        let cellules: Vec<_> = cellules_du_chunk((-1, 3)).collect();
        assert_eq!(cellules.len(), 4);
        assert!(cellules.iter().all(|&c| chunk_de_cellule(c) == (-1, 3)));
        // Centre du chunk dans le chunk, pour l'index de `flux`.
        for k in [(0, 0), (-3, 7), (12, -5)] {
            assert_eq!(crate::flux::chunk_de(centre_chunk(k)), k);
        }
    }

    #[test]
    fn disque_du_pinceau_avec_marge() {
        let chunks: HashSet<Chunk> = chunks_du_disque([64.0, 64.0], 10.0).collect();
        // 64 ± 74 m : de −10 à 138 m → chunks −1 à 1 sur chaque axe.
        assert_eq!(chunks.len(), 9);
        assert!(chunks.contains(&(-1, -1)) && chunks.contains(&(1, 1)));
    }

    #[test]
    fn chemins_des_niveaux() {
        assert_eq!(
            chemin_lod("bibliotheque/arbres/chene.glb", 1).as_deref(),
            Some("bibliotheque/arbres/chene_LOD1.glb")
        );
        assert_eq!(chemin_lod("a/B.GLB", 2).as_deref(), Some("a/B_LOD2.glb"));
        assert_eq!(chemin_lod("a/b.gltf", 1), None);
        assert_eq!(chemin_lod("glb", 1), None);
        assert_eq!(chemin_lod("é.glb", 1).as_deref(), Some("é_LOD1.glb"));
    }

    #[test]
    fn niveau_absent_laisse_sa_bande_au_precedent() {
        let b = BANDES_ARBRES;
        assert_eq!(
            bandes_niveaux(b, &[true, false, false], 0.0),
            vec![(0, (0.0, 2_000.0))]
        );
        assert_eq!(
            bandes_niveaux(b, &[true, true, false], f32::NAN),
            vec![(0, (0.0, 60.0)), (1, (60.0, 2_000.0))]
        );
        assert_eq!(
            bandes_niveaux(b, &[true, false, true], f32::INFINITY),
            vec![(0, (0.0, 150.0)), (2, (150.0, 2_000.0))]
        );
        // Imposteur présent : 4e bande à lui.
        assert_eq!(
            bandes_niveaux(b, &[true, false, true, true], 1_500.0),
            vec![(0, (0.0, 150.0)), (2, (150.0, 1_000.0)), (3, (1_000.0, 1_500.0))]
        );
        // Distance de vue de l'espèce : bandes au-delà retirées, dernière bornée.
        assert_eq!(
            bandes_niveaux(b, &[true, true, true], 100.0),
            vec![(0, (0.0, 60.0)), (1, (60.0, 100.0))]
        );
    }

    #[test]
    fn reglages_coherents() {
        for (c, imp, dense) in tous_les_reglages() {
            let r = c.reglage_selon(imp, dense);
            assert_eq!(r.bandes[0].0, 0.0, "{c:?}");
            assert!(
                r.bandes.windows(2).all(|w| w[0].1 == w[1].0),
                "{c:?} : bandes contiguës"
            );
            let fin = r.bandes.last().expect("une bande").1;
            assert!(
                f64::from(fin) <= r.portee_m + COTE_CHUNK_M,
                "{c:?} : fin dans la portée"
            );
            assert!(r.fondu_m < fin - r.bandes.last().expect("une bande").0, "{c:?}");
            // Tramage visible : 3 m au plus entre deux bandes, et en sortie sauf les arbres (1 à 2 km, sous le pixel).
            let portees = portees_nature(r.bandes, r.fondu_m);
            for (k, p) in portees.iter().enumerate() {
                let entree = p.start_margin.end - p.start_margin.start;
                let sortie = p.end_margin.end - p.end_margin.start;
                assert!(entree <= 3.0 + 1e-4, "{c:?} bande {k} : entrée {entree} m");
                if k + 1 < portees.len() || c != CoucheFlux::Arbres {
                    assert!(sortie <= 3.0 + 1e-4, "{c:?} bande {k} : sortie {sortie} m");
                }
            }
            assert_eq!(CoucheFlux::TOUTES[c.rang()], c);
        }
        assert_eq!(CoucheFlux::de(Couche::Foret), CoucheFlux::Arbres);
        assert_eq!(CoucheFlux::de(Couche::Maquis), CoucheFlux::Buissons);
        assert_eq!(CoucheFlux::de(Couche::Herbe), CoucheFlux::Herbe);
    }

    #[test]
    fn carte_sans_vegetation_aucun_chunk() {
        let v = VegetationCarte::default();
        for c in CoucheFlux::TOUTES {
            assert!(chunks_peints(&v, c).is_empty());
        }
    }

    #[test]
    fn morceaux_proches_puis_lots() {
        let b = BANDES_ARBRES;
        let m = |niveau, debut, fin, proche| Morceau {
            niveau,
            bande: (debut, fin),
            proche,
        };
        assert_eq!(
            morceaux(b, &[true, true, true], 0.0),
            vec![
                m(0, 0.0, 60.0, true),
                m(1, 60.0, 150.0, false),
                m(2, 150.0, 2_000.0, false)
            ]
        );
        assert_eq!(
            morceaux(b, &[true, true, true, true], 0.0),
            vec![
                m(0, 0.0, 60.0, true),
                m(1, 60.0, 150.0, false),
                m(2, 150.0, 1_000.0, false),
                m(NIVEAU_IMPOSTEUR, 1_000.0, 2_000.0, false)
            ]
        );
        // Sans LOD : le niveau 0 est coupé à la fin de la première bande (entités, puis lot).
        assert_eq!(
            morceaux(b, &[true, false, false], 0.0),
            vec![m(0, 0.0, 60.0, true), m(0, 60.0, 2_000.0, false)]
        );
        // Plante vue à 40 m au plus : rien en lot.
        assert_eq!(
            morceaux(b, &[true, true, true], 40.0),
            vec![m(0, 0.0, 40.0, true)]
        );
        // Herbe : une seule bande, tout en entités proches.
        let h = CoucheFlux::Herbe.reglage_selon(false, false).bandes;
        assert_eq!(
            morceaux(h, &[true, false, false], 0.0),
            vec![m(0, 0.0, 80.0, true)]
        );
    }

    #[test]
    fn portee_du_niveau_proche() {
        for (c, imp, dense) in tous_les_reglages() {
            let r = c.reglage_selon(imp, dense);
            let p = r.portee_pres();
            // Herbe dense : lots seulement, pas de niveau proche.
            if r.lots_seulement {
                assert_eq!(p, 0.0, "{c:?}");
                continue;
            }
            // Couvre la fin de la première bande et son fondu, pour toute plante du chunk.
            let fin = portees_nature(r.bandes, r.fondu_m)[0].end_margin.end;
            assert!(fin >= r.bandes[0].1, "{c:?}");
            assert!(p >= f64::from(fin) + 90.0 + AVANCE_PRES_M, "{c:?} : {p}");
        }
        for imp in [false, true] {
            let r = CoucheFlux::Arbres.reglage_selon(imp, true);
            assert!(r.portee_pres() < r.portee_m);
        }
    }

    // --- Empreinte du tirage et plugin sans rendu (N5) ---

    const PALETTES: &str = include_str!("../../../mcf_editor/assets/nature/biomes.json");

    /// Carte d'essai : deux biomes peints (campagne, prairie) sur un relief en pente, une route, un bâtiment.
    fn instantane_essai() -> Instantane {
        let p: mcf_vegetation::Palettes = serde_json::from_str(PALETTES).expect("palettes lisibles");
        let mut v = VegetationCarte::default();
        for (id, centre, rayon, graine) in [
            ("campagne", [0.0, 0.0], 70.0, 11),
            ("prairie", [150.0, 40.0], 50.0, 12),
        ] {
            let mut densite = mcf_vegetation::CoucheDensite::default();
            densite.peindre(centre, rayon, 1.0, false).expect("peindre");
            v.biomes.insert(
                id.into(),
                mcf_vegetation::BiomeCarte {
                    biome: p.biomes[id].clone(),
                    graine,
                    densite,
                },
            );
        }
        v.neige = Some(mcf_vegetation::NeigeAltitude::default());
        v.valider().expect("végétation valide");
        let (nx, nz) = (129, 129);
        let mut h = Vec::with_capacity(nx * nz);
        for iz in 0..nz {
            for ix in 0..nx {
                h.push(0.05 * ix as f32 + 0.002 * (iz * iz) as f32);
            }
        }
        let relief = Relief {
            nx,
            nz,
            resolution: 4.0,
            origine: [-256.0, -256.0],
            h,
        };
        let mut obstacles = Obstacles::new(-1.0e4);
        obstacles
            .ajouter_route(Troncon {
                a: [-200.0, 10.0],
                b: [200.0, 30.0],
                demi_largeur_m: 4.0,
            })
            .expect("route");
        obstacles
            .ajouter_batiment(
                Polygone::nouveau(vec![[20.0, -40.0], [40.0, -40.0], [40.0, -20.0], [20.0, -20.0]])
                    .expect("carré"),
            )
            .expect("bâtiment");
        Instantane {
            vegetation: v,
            obstacles,
            relief: Arc::new(relief),
        }
    }

    /// Plafonds de l'éditeur avant N5 (herbe dense active par défaut) : arbres 2 000, buissons 8 000, herbe 4 000.
    fn plafond(c: CoucheFlux) -> usize {
        c.reglage_selon(false, true).plafond
    }

    /// Empreinte stable (pas `DefaultHasher`) de plantes tirées : modèle, pose, distance de vue, bit à bit.
    fn empreinte(e: u64, plantes: &[PlanteTiree]) -> u64 {
        let mut e = e;
        for p in plantes {
            for b in p.modele.bytes() {
                e = combiner(e, u64::from(b));
            }
            let t = &p.transform;
            for f in [
                t.translation.x,
                t.translation.y,
                t.translation.z,
                t.rotation.x,
                t.rotation.y,
                t.rotation.z,
                t.rotation.w,
                t.scale.x,
                t.scale.y,
                t.scale.z,
                p.distance_m,
            ] {
                e = combiner(e, u64::from(f.to_bits()));
            }
        }
        e
    }

    /// Empreinte de tout le tirage de la carte d'essai : chunks peints de chaque couche (dans l'ordre), puis tuiles
    /// d'herbe dense autour de deux points. Rend `(empreinte, plantes)`.
    fn empreinte_essai() -> (u64, usize) {
        let inst = instantane_essai();
        let (mut e, mut n) = (0u64, 0usize);
        for c in CoucheFlux::TOUTES {
            let mut chunks: Vec<Chunk> = chunks_peints(&inst.vegetation, c).into_iter().collect();
            chunks.sort_unstable();
            for k in chunks {
                let (plantes, _) = plantes_du_chunk(&inst, c, k, plafond(c));
                n += plantes.len();
                e = empreinte(e, &plantes);
            }
        }
        let cellules = cellules_herbe(&inst.vegetation);
        for oeil in [[0.0, 0.0], [150.0, 40.0]] {
            let mut tuiles = tuiles_herbe_autour(&cellules, oeil, 100.0);
            tuiles.sort_unstable();
            for k in tuiles {
                let (plantes, _) = herbe_de_tuile(&inst, k, plafond(CoucheFlux::Herbe));
                n += plantes.len();
                e = empreinte(e, &plantes);
            }
        }
        (e, n)
    }

    /// Empreinte du tirage de l'éditeur AVANT l'extraction (code de `mcf_editor/src/conception/nature_flux.rs` au
    /// commit `fe5daf39d`, même carte d'essai), mesurée au créneau N5.
    const EMPREINTE_AVANT_N5: (u64, usize) = (12_593_708_927_027_257_919, 15_839);

    #[test]
    fn empreinte_de_poisson_identique() {
        let e = empreinte_essai();
        println!("empreinte du tirage : {e:?}");
        assert!(e.1 > 1_000, "carte d'essai trop pauvre : {} plantes", e.1);
        assert_eq!(e, empreinte_essai(), "tirage non déterministe");
        assert_eq!(e, EMPREINTE_AVANT_N5, "le tirage a changé depuis l'éditeur");
    }

    /// Toutes les plantes d'une couche de la carte, chunk par chunk.
    fn plantes_couche(inst: &Instantane, c: CoucheFlux) -> Vec<(Chunk, PlanteTiree)> {
        let mut chunks: Vec<Chunk> = chunks_peints(&inst.vegetation, c).into_iter().collect();
        chunks.sort_unstable();
        chunks
            .into_iter()
            .flat_map(|k| {
                plantes_du_chunk(inst, c, k, usize::MAX)
                    .0
                    .into_iter()
                    .map(move |p| (k, p))
            })
            .collect()
    }

    /// E6 point 3 : un arbre tiré, visé au pied puis déplacé dans un autre chunk et tourné, quitte son chunk et
    /// apparaît dans l'autre, même modèle, même échelle, au sol ; aucune autre plante ne change ; la retouche
    /// survit à l'écriture JSON ; la plante posée se vise et se redéplace.
    #[test]
    fn arbre_tire_deplace_au_gizmo() {
        let mut inst = instantane_essai();
        let avant = plantes_couche(&inst, CoucheFlux::Arbres);
        assert!(avant.len() > 10, "pas assez d'arbres : {}", avant.len());
        let (k0, arbre) = avant[avant.len() / 2].clone();
        let pied = [
            f64::from(arbre.transform.translation.x),
            f64::from(arbre.transform.translation.z),
        ];
        let visee = plante_proche(&inst, pied, 0.05).expect("arbre visé au pied");
        assert!(matches!(visee.cible, CiblePlante::Tiree(_)), "{visee:?}");
        assert_eq!(visee.plante.modele, arbre.modele);
        assert!(plante_proche(&inst, [pied[0] + 0.5, pied[1]], 0.05).is_none_or(|v| v != visee));
        // Déplacé de 140 m vers +X (autre chunk de 128 m) et tourné d'un quart de tour.
        let cible = [pied[0] as f32 + 140.0, pied[1] as f32];
        let mut v = inst.vegetation.clone();
        let rotation = visee.plante.rotation_rad() + std::f32::consts::FRAC_PI_2;
        let id = v
            .retouches
            .deplacer(&visee.cible, &visee.plante, cible, rotation)
            .expect("déplacement");
        v.valider().expect("végétation valide après retouche");
        let json = serde_json::to_string(&v).expect("JSON");
        let relue: VegetationCarte = serde_json::from_str(&json).expect("relecture");
        assert_eq!(relue.retouches, v.retouches, "retouches perdues à l'écriture");
        inst.vegetation = v;
        let apres = plantes_couche(&inst, CoucheFlux::Arbres);
        assert_eq!(apres.len(), avant.len(), "une plante de trop ou de moins");
        let proche = |l: &[(Chunk, PlanteTiree)], x: f32, z: f32| {
            l.iter()
                .filter(|(_, p)| {
                    (p.transform.translation.x - x).abs() < 0.02
                        && (p.transform.translation.z - z).abs() < 0.02
                })
                .count()
        };
        let (ax, az) = (arbre.transform.translation.x, arbre.transform.translation.z);
        assert_eq!(
            proche(&apres, ax, az),
            proche(&avant, ax, az) - 1,
            "l'arbre reste à sa place"
        );
        let (k1, deplace) = apres
            .iter()
            .find(|(_, p)| {
                (p.transform.translation.x - cible[0]).abs() < 0.02
                    && (p.transform.translation.z - cible[1]).abs() < 0.02
            })
            .cloned()
            .expect("arbre à sa nouvelle place");
        assert_ne!(k1, k0, "le test doit changer de chunk");
        assert_eq!(
            k1,
            chunk_de_cellule(inst.vegetation.retouches.posee(id).expect("posée").cellule())
        );
        assert_eq!(deplace.modele, arbre.modele);
        assert!(
            (deplace.transform.scale.x - arbre.transform.scale.x).abs() < 1e-3,
            "échelle changée"
        );
        let sol = TerrainCarte(&inst.relief).altitude(cible[0], cible[1]);
        assert!((deplace.transform.translation.y - sol).abs() < 1e-4, "pas au sol");
        assert!(
            deplace.transform.rotation.angle_between(arbre.transform.rotation) > 1.0,
            "pas tourné"
        );
        // Toutes les autres plantes sont identiques.
        let autres = |l: &[(Chunk, PlanteTiree)], sauf: [f32; 2]| -> Vec<[u32; 3]> {
            let mut v: Vec<[u32; 3]> = l
                .iter()
                .map(|(_, p)| p.transform.translation)
                .filter(|t| (t.x - sauf[0]).abs() >= 0.02 || (t.z - sauf[1]).abs() >= 0.02)
                .map(|t| [t.x.to_bits(), t.y.to_bits(), t.z.to_bits()])
                .collect();
            v.sort_unstable();
            v
        };
        assert_eq!(
            autres(&avant, [ax, az]).len(),
            avant.len() - proche(&avant, ax, az)
        );
        assert_eq!(
            autres(&avant, [ax, az]),
            autres(&apres, [ax, az])
                .into_iter()
                .filter(|t| {
                    (f32::from_bits(t[0]) - cible[0]).abs() >= 0.02
                        || (f32::from_bits(t[2]) - cible[1]).abs() >= 0.02
                })
                .collect::<Vec<_>>()
        );
        // La plante posée se vise et se redéplace sans nouvelle retouche.
        let encore =
            plante_proche(&inst, [f64::from(cible[0]), f64::from(cible[1])], 0.05).expect("posée visée");
        assert_eq!(encore.cible, CiblePlante::Posee(id));
        let mut v = inst.vegetation.clone();
        let id2 = v
            .retouches
            .deplacer(&encore.cible, &encore.plante, [cible[0], cible[1] + 3.0], 0.0)
            .expect("second déplacement");
        assert_eq!(id2, id);
        assert_eq!((v.retouches.posees.len(), v.retouches.retirees.len()), (1, 1));
    }

    /// Le plugin démarre avec `MinimalPlugins` + `AssetPlugin` (sans glTF ni rendu) sans panique : tirage et
    /// streaming tournent, aucune entité n'est posée. Puis réglages changés, carte vidée, œil retiré.
    #[test]
    fn plugin_sans_rendu_sans_panique() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            McfNaturePlugin,
        ));
        app.finish();
        app.cleanup();
        app.world_mut()
            .resource_mut::<SourceNature>()
            .remplacer(Some(instantane_essai()));
        let oeil = app.world_mut().spawn((Transform::default(), OeilNature)).id();
        let attendre = |app: &mut App, fini: &dyn Fn(&BilanNature) -> bool| {
            for _ in 0..3_000 {
                app.update();
                if fini(&app.world().resource::<NatureFlux>().bilan()) {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            false
        };
        let calme = |b: &BilanNature| b.taches == 0 && b.prets == 0 && b.couches.iter().all(|c| c.file == 0);
        assert!(attendre(&mut app, &|b| calme(b)
            && b.couches.iter().map(|c| c.instances).sum::<usize>() > 0));
        let flux = app.world().resource::<NatureFlux>();
        assert!(!flux.rendu());
        let b = flux.bilan();
        assert!(b.couches[CoucheFlux::Arbres.rang()].chunks > 0, "{b:?}");
        assert_eq!(
            b.couches
                .iter()
                .map(|c| c.lots + c.entites_proches)
                .sum::<usize>(),
            0
        );
        assert_eq!(
            app.world_mut().query::<&PlanteNature>().iter(app.world()).count(),
            0
        );
        // Réglages changés : tout est refait, sans panique.
        app.world_mut().resource_mut::<ReglagesNature>().taches_en_vol = 1;
        assert!(attendre(&mut app, &|b| calme(b) && b.couches[0].instances > 0));
        // Pinceau, puis carte vide : plus rien.
        app.world_mut()
            .resource_mut::<SourceNature>()
            .retoucher(Some(instantane_essai()), vec![([0.0, 0.0], 20.0)]);
        app.update();
        app.world_mut().resource_mut::<SourceNature>().remplacer(None);
        assert!(attendre(&mut app, &|b| calme(b)
            && b.couches.iter().all(|c| c.instances == 0)));
        // Œil retiré : rien de voulu.
        app.world_mut()
            .resource_mut::<SourceNature>()
            .remplacer(Some(instantane_essai()));
        app.world_mut().despawn(oeil);
        assert!(attendre(&mut app, &|b| b.couches.iter().all(|c| c.chunks == 0)));
    }

    /// C-2026-12-18-E5 : un coup de gomme dans des chunks déjà affichés, l'œil immobile, se voit sans regarder
    /// ailleurs : après le coup, les plantes vivantes sont celles d'une carte chargée d'un coup avec la gomme.
    #[test]
    fn gomme_visible_sans_bouger_l_oeil() {
        let monter = |inst: Instantane| {
            let mut app = App::new();
            app.add_plugins((
                MinimalPlugins,
                bevy::asset::AssetPlugin::default(),
                McfNaturePlugin,
            ));
            app.finish();
            app.cleanup();
            app.world_mut()
                .resource_mut::<SourceNature>()
                .remplacer(Some(inst));
            app.world_mut().spawn((Transform::default(), OeilNature));
            app
        };
        let calme = |b: &BilanNature| b.taches == 0 && b.prets == 0 && b.couches.iter().all(|c| c.file == 0);
        let attendre_calme = |app: &mut App| -> [usize; 3] {
            // Deux images calmes de suite : un rafraîchissement peut relancer des tâches.
            let mut calmes = 0;
            for _ in 0..3_000 {
                app.update();
                let b = app.world().resource::<NatureFlux>().bilan();
                calmes = if calme(&b) { calmes + 1 } else { 0 };
                if calmes >= 3 {
                    return b.couches.map(|c| c.instances);
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            panic!("streaming jamais calme");
        };
        let gommee = || {
            let mut inst = instantane_essai();
            for b in inst.vegetation.biomes.values_mut() {
                let _ = b.densite.peindre([0.0, 0.0], 30.0, 1.0, true);
            }
            inst.vegetation.biomes.retain(|_, b| !b.densite.is_empty());
            inst
        };
        let mut app = monter(instantane_essai());
        let avant = attendre_calme(&mut app);
        assert!(avant.iter().sum::<usize>() > 0, "{avant:?}");
        app.world_mut()
            .resource_mut::<SourceNature>()
            .retoucher(Some(gommee()), vec![([0.0, 0.0], 30.0)]);
        let apres = attendre_calme(&mut app);
        let attendu = attendre_calme(&mut monter(gommee()));
        assert!(
            apres.iter().sum::<usize>() < avant.iter().sum::<usize>(),
            "{avant:?} → {apres:?}"
        );
        assert_eq!(apres, attendu, "la gomme ne se voit pas sans bouger l'œil");
    }

    #[test]
    fn retouches_cumulees() {
        let mut s = SourceNature::default();
        s.retoucher(None, vec![([0.0, 0.0], 1.0)]);
        s.retoucher(None, vec![([5.0, 0.0], 2.0)]);
        assert_eq!(
            s.changement,
            Some(Changement::Zones(vec![([0.0, 0.0], 1.0), ([5.0, 0.0], 2.0)]))
        );
        s.retoucher(None, Vec::new());
        assert_eq!(s.changement, Some(Changement::Tout));
        s.retoucher(None, vec![([0.0, 0.0], 1.0)]);
        assert_eq!(s.changement, Some(Changement::Tout), "« tout » l'emporte");
        s.changement = None;
        s.remplacer(None);
        assert_eq!(s.changement, Some(Changement::Tout));
    }
}
