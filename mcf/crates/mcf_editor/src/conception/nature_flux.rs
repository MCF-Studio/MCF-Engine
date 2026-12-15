//! Végétation de l'éditeur en streaming (étape N3-2, `mcf/docs/streaming-bati.md`, section « Clients du streaming :
//! végétation ») : remplace l'aperçu N1 (liste bornée autour du point visé).
//!
//! - Un client de [`mcf_monde::flux`] par couche ([`CoucheFlux`] : arbres, buissons, herbe), clé = chunk de 128 m.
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
//!     ([`mcf_monde::rendu::instances`] : une entité par chunk et par (maillage, matériau, bande), sans ombre) ;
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
    world_serialization::{WorldAsset, WorldInstanceReady},
};
use mcf_carte::relief::Relief;
use mcf_geo::P2;
use mcf_meteo::MateriauMeteo;
use mcf_monde::flux::{COTE_CHUNK_M, Chunk, Flux, Index};
use mcf_monde::rendu::feuillage;
use mcf_monde::rendu::imposteurs::{
    self, CuissonImposteur, MateriauNormales, McfImposteursPlugin, PieceCuisson,
};
use mcf_monde::rendu::instances::{
    InstanceLointaine, LotInstances, MateriauLointain, McfInstancesPlugin, bande_de, bande_englobante,
    portee_lot, pose_et_boite,
};
use mcf_vegetation::{
    Boite, Cellule, Couche, Generateur, Instance, Obstacles, PAS_GRILLE_MAX_M, Plante, TAILLE_CELLULE_M,
    VegetationCarte,
    hachage::{combiner, unite},
};

use super::{
    COUCHE_3D, Edition, Projet,
    bibliotheque::{self, Catalogue as Bibliotheque},
    calques::{Calque, Categorie},
    camera::{self, Orbite},
    decor::Modeles,
    nature::{TRANSMISSION_FEUILLAGE, TerrainCarte, est_feuillage, obstacles},
};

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

/// Bandes des arbres, 4e bande (imposteurs) comprise.
const BANDES_ARBRES: &[(f32, f32)] = &[(0.0, 60.0), (60.0, 150.0), (150.0, 1_000.0), (1_000.0, 2_000.0)];

/// Pendant un geste, l'instantané de la carte est refait au plus une fois par cet intervalle (s).
const PAUSE_GESTE_S: f32 = 0.25;
/// Tâches de génération en vol au plus (éditeur ; le jeu : 4).
const TACHES_EN_VOL: usize = 2;
/// Budget de création par image : temps (ms) et entités (racines de plantes).
const BUDGET_MS: f32 = 1.0;
/// Budget de création par image : entités.
const BUDGET_ENTITES: usize = 2_000;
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

    /// Rang dans [`Self::TOUTES`].
    fn rang(self) -> usize {
        match self {
            Self::Arbres => 0,
            Self::Buissons => 1,
            Self::Herbe => 2,
        }
    }

    /// Réglage de la couche. Arbres : 4e bande = imposteurs ([`NIVEAU_IMPOSTEUR`], N3-3), de 1 000 à 2 000 m, seulement
    /// si [`IMPOSTEURS`].
    pub fn reglage(self) -> Reglage {
        match self {
            Self::Arbres => Reglage {
                portee_m: if imposteurs_actifs() { 2_000.0 } else { 1_000.0 },
                marge_m: COTE_CHUNK_M,
                bandes: if imposteurs_actifs() {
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
                fondu_m: 40.0,
                plafond: 8_000,
                ombre: true,
                lots_seulement: false,
                vent_m: 0.0,
            },
            // Herbe dense : clé = tuile de 16 m ; plafond par tuile (pas de 0,5 m au plus fin : 1 024 cases).
            Self::Herbe if herbe_dense_active() => Reglage {
                portee_m: 80.0,
                marge_m: 8.0,
                bandes: &[(0.0, 80.0)],
                fondu_m: 12.0,
                plafond: 4_000,
                ombre: false,
                lots_seulement: true,
                vent_m: VENT_HERBE_M,
            },
            Self::Herbe => Reglage {
                portee_m: 80.0,
                marge_m: 16.0,
                bandes: &[(0.0, 80.0)],
                fondu_m: 20.0,
                plafond: 8_000,
                ombre: false,
                lots_seulement: false,
                vent_m: 0.0,
            },
        }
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

/// Chunks de la couche où une plante peut pousser (cellules peintes et voisines).
pub fn chunks_peints(v: &VegetationCarte, couche: CoucheFlux) -> HashSet<Chunk> {
    v.strates()
        .iter()
        .filter(|s| CoucheFlux::de(s.prereglage.couche) == couche)
        .flat_map(|s| s.densite.cellules())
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
    mcf_monde::flux::chunk_de(centre_tuile_herbe(k))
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

/// Touffes d'herbe dense d'une tuile, bornées par le plafond de la couche ; `true` si la tuile est coupée.
pub fn herbe_de_tuile(inst: &Instantane, k: Chunk) -> (Vec<PlanteTiree>, bool) {
    let v = &inst.vegetation;
    let terrain = TerrainCarte(&inst.relief);
    let plafond = CoucheFlux::Herbe.reglage().plafond;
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
fn centre_cle(c: CoucheFlux, k: Chunk) -> P2 {
    if c == CoucheFlux::Herbe && herbe_dense_active() {
        centre_tuile_herbe(k)
    } else {
        centre_chunk(k)
    }
}

/// Chunks qui touchent le disque `(centre, rayon)` élargi de [`MARGE_PINCEAU_M`].
pub fn chunks_du_disque(centre: P2, rayon: f64) -> impl Iterator<Item = Chunk> {
    let r = rayon.max(0.0) + MARGE_PINCEAU_M;
    let a = mcf_monde::flux::chunk_de([centre[0] - r, centre[1] - r]);
    let b = mcf_monde::flux::chunk_de([centre[0] + r, centre[1] + r]);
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
pub(super) fn transform_instance(i: &Instance, plante: &Plante) -> Transform {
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

/// Données de la carte lues par les tâches de génération (copie : la carte change pendant le calcul).
pub struct Instantane {
    vegetation: VegetationCarte,
    obstacles: Obstacles,
    relief: Arc<Relief>,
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

/// Plantes de la couche dans le chunk, bornées par le plafond de la couche ; `true` si le chunk est coupé.
pub fn plantes_du_chunk(inst: &Instantane, couche: CoucheFlux, k: Chunk) -> (Vec<PlanteTiree>, bool) {
    let v = &inst.vegetation;
    let terrain = TerrainCarte(&inst.relief);
    let plafond = couche.reglage().plafond;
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
        for c in cellules_du_chunk(k) {
            if !s.densite.touche(c) {
                continue;
            }
            for i in g.generer_cellule(c).0 {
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
    (plantes, false)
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
    /// fondu (celui de [`mcf_monde::rendu::portees_bandes`]), plus la demi-diagonale du chunk et
    /// [`AVANCE_PRES_M`].
    pub fn portee_pres(&self) -> f64 {
        if self.lots_seulement {
            return 0.0;
        }
        let fin = mcf_monde::rendu::portees_bandes(self.bandes, self.fondu_m)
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
    biblio: &Bibliotheque,
    modeles: &mut Modeles,
    etat: &mut NatureFlux,
    aplatis: &mut Aplatis,
    manquants: &mut BTreeMap<String, String>,
) -> Option<PlanChunk> {
    let mut lots: HashMap<(usize, usize, [u32; 4]), LotPrevu> = HashMap::new();
    let mut proches = Vec::new();
    let (mut attente, mut sans_modele, mut n) = (false, 0, 0);
    for p in plantes {
        let Some(chemin) = modeles.chemin(biblio, &p.modele) else {
            sans_modele += 1;
            manquants
                .entry(p.modele.clone())
                .or_insert_with(|| Modeles::attendu(biblio, &p.modele));
            continue;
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
        let presents = etat.niveaux_presents(&chemin);
        let morceaux = morceaux(
            reglage.bandes,
            &[true, presents[0], presents[1], true],
            p.distance_m,
        );
        let seules: Vec<(f32, f32)> = morceaux.iter().map(|m| m.bande).collect();
        let portees = mcf_monde::rendu::portees_bandes(&seules, reglage.fondu_m);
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
fn poser_lots(commands: &mut Commands, lots: Vec<LotPrevu>) -> Entity {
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
            RenderLayers::layer(COUCHE_3D),
            Calque::new(Categorie::Decor, COUCHE_3D),
            ChildOf(parent),
        ));
    }
    parent
}

/// Niveau proche d'un chunk sous un parent : une entité par plante et par primitive. Rend `(parent, entités)`.
fn poser_proches(commands: &mut Commands, proches: &[PlanteProche], ombre: bool) -> (Entity, usize) {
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
                RenderLayers::layer(COUCHE_3D),
                Calque::new(Categorie::Decor, COUCHE_3D),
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
pub(super) struct ChunkNature;

/// Calcul en cours des plantes d'un chunk.
struct TacheChunk {
    couche: CoucheFlux,
    chunk: Chunk,
    calcul: Task<(Vec<PlanteTiree>, bool)>,
}

/// Un chunk vivant : lots, plantes du niveau proche, entités proches si le chunk est près de l'œil.
struct ChunkVivant {
    lots: Entity,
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
    fn nouvelle(c: CoucheFlux) -> Self {
        let r = c.reglage();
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
            commands.entity(v.lots).despawn();
            if let Some((e, _)) = v.pres {
                commands.entity(e).despawn();
            }
        }
        self.pres.oublier(k);
        self.pres_attente.remove(&k);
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
    /// Coups de pinceau depuis le dernier instantané `(centre, rayon)` (noté par `nature::appliquer_coup`).
    pub(super) coups: Vec<(P2, f64)>,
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
            couches: CoucheFlux::TOUTES.map(EtatCouche::nouvelle),
            instantane: None,
            taches: Vec::new(),
            prets: Vec::new(),
            a_refaire: Vec::new(),
            coups: Vec::new(),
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

    /// Bilan du streaming (panneau Nature, `etat` du pont distant).
    pub fn bilan(&self) -> BilanNature {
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
    fn niveaux_presents(&mut self, chemin: &str) -> [bool; 2] {
        if let Some(n) = self.niveaux.get(chemin) {
            return *n;
        }
        let racine = bibliotheque::racine_assets();
        let present = |n: u8| chemin_lod(chemin, n).is_some_and(|p| racine.join(p).is_file());
        let n = [present(1), present(2)];
        self.niveaux.insert(chemin.to_owned(), n);
        n
    }
}

/// Streaming de la végétation de l'éditeur.
pub struct NatureFluxPlugin;

impl Plugin for NatureFluxPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NatureFlux>()
            .init_resource::<Aplatis>()
            .add_observer(aplatir)
            .add_systems(
                Update,
                (cuire_imposteurs, suivre)
                    .chain()
                    .after(super::nature::appliquer_coup)
                    .in_set(crate::moteur::CARTE),
            );
        // Lots instanciés : seulement avec le rendu (pas dans une appli de test sans fenêtre).
        if app.get_sub_app(bevy::render::RenderApp).is_some() && !app.is_plugin_added::<McfInstancesPlugin>()
        {
            app.add_plugins(McfInstancesPlugin);
        }
        if app.get_sub_app(bevy::render::RenderApp).is_some() && !app.is_plugin_added::<McfImposteursPlugin>()
        {
            app.add_plugins(McfImposteursPlugin);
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

/// Instantané et index refaits si la carte a changé ; chunks touchés mis à refaire.
fn rafraichir(projet: &mut Projet, etat: &mut NatureFlux, seule_vegetation: bool) {
    etat.instantane = if projet.carte.vegetation.biomes.is_empty() {
        None
    } else {
        let obstacles = obstacles(projet);
        let relief = projet.carte.derive().terrain.clone();
        Some(Arc::new(Instantane {
            vegetation: projet.carte.vegetation.clone(),
            obstacles,
            relief,
        }))
    };
    let v = &projet.carte.vegetation;
    for c in CoucheFlux::TOUTES {
        if c == CoucheFlux::Herbe && herbe_dense_active() {
            // Herbe dense : index de l'anneau autour de l'œil, refait dans `suivre`.
            etat.cellules_herbe = cellules_herbe(v);
            etat.tuile_oeil_herbe = None;
            continue;
        }
        let chunks = chunks_peints(v, c);
        etat.couches[c.rang()].index = Index::construire(chunks.into_iter().map(|k| (k, centre_chunk(k))));
    }
    // Chunks vivants touchés : ceux des coups de pinceau, ou tous si autre chose a changé.
    let coups = std::mem::take(&mut etat.coups);
    let touches: Option<HashSet<Chunk>> = (seule_vegetation && !coups.is_empty())
        .then(|| coups.iter().flat_map(|&(p, r)| chunks_du_disque(p, r)).collect());
    let mut a_refaire = Vec::new();
    for c in CoucheFlux::TOUTES {
        // Herbe dense : la clé est une tuile de 16 m, touchée si son chunk de 128 m l'est.
        let chunk_de_cle = |k: Chunk| {
            if c == CoucheFlux::Herbe && herbe_dense_active() {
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

/// Streaming de la végétation autour de l'œil de la caméra 3D.
#[allow(clippy::too_many_arguments)]
fn suivre(
    mut commands: Commands,
    assets: Res<AssetServer>,
    biblio: Res<Bibliotheque>,
    orbite: Res<Orbite>,
    temps: Res<Time>,
    boutons: Res<ButtonInput<MouseButton>>,
    mut projet: ResMut<Projet>,
    mut edition: ResMut<Edition>,
    mut modeles: ResMut<Modeles>,
    mut aplatis: ResMut<Aplatis>,
    mut etat: ResMut<NatureFlux>,
    mut vu: Local<Option<(u64, u64)>>,
    mut dernier: Local<f32>,
) {
    let etat = &mut *etat;
    // 1. Carte changée : instantané, index, chunks à refaire (au plus toutes les PAUSE_GESTE_S pendant un geste).
    let r = projet.carte.revisions;
    let cle = (
        r.vegetation,
        r.relief.wrapping_add(r.reseau).wrapping_add(r.batiments),
    );
    let maintenant = temps.elapsed_secs();
    if *vu != Some(cle) && !(boutons.pressed(MouseButton::Left) && maintenant - *dernier < PAUSE_GESTE_S) {
        let seule_vegetation = vu.is_some_and(|(_, autre)| autre == cle.1);
        *vu = Some(cle);
        *dernier = maintenant;
        rafraichir(&mut projet, etat, seule_vegetation);
    }

    // 2. Ensembles voulus autour de l'œil (lots, niveau proche), retraits.
    let o = camera::oeil(&orbite);
    let oeil = [f64::from(o.x), f64::from(o.z)];
    // Herbe dense : index de l'anneau refait quand l'œil change de tuile (ou après un nouvel instantané).
    if herbe_dense_active() && etat.tuile_oeil_herbe != Some(tuile_herbe(oeil)) {
        etat.tuile_oeil_herbe = Some(tuile_herbe(oeil));
        let r = CoucheFlux::Herbe.reglage();
        let rayon = r.portee_m + r.marge_m + COTE_TUILE_HERBE_M;
        let tuiles = tuiles_herbe_autour(&etat.cellules_herbe, oeil, rayon);
        etat.couches[CoucheFlux::Herbe.rang()].index =
            Index::construire(tuiles.into_iter().map(|k| (k, centre_tuile_herbe(k))));
    }
    for c in CoucheFlux::TOUTES {
        let couche = &mut etat.couches[c.rang()];
        couche.flux.mettre_a_jour(&couche.index, Some(oeil));
        let mut retraits = Vec::new();
        while let Some(k) = couche.flux.prochain_retrait() {
            couche.retirer(&mut commands, k);
            retraits.push(k);
        }
        couche.pres.mettre_a_jour(&couche.index, Some(oeil));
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
        while etat.taches.len() < TACHES_EN_VOL {
            let suivant = etat.a_refaire.pop().or_else(|| {
                CoucheFlux::TOUTES
                    .into_iter()
                    .find_map(|c| etat.couches[c.rang()].flux.prochain().map(|k| (c, k)))
            });
            let Some((c, k)) = suivant else {
                break;
            };
            let inst = inst.clone();
            let calcul = AsyncComputeTaskPool::get().spawn(async move {
                if c == CoucheFlux::Herbe && herbe_dense_active() {
                    herbe_de_tuile(&inst, k)
                } else {
                    plantes_du_chunk(&inst, c, k)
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
    // devant la caméra passe en premier dans le budget de l'image (pop-in, N4).
    aplatis.surveiller(&mut commands, &assets);
    let debut = Instant::now();
    let dans_budget =
        |crees: usize| crees < BUDGET_ENTITES && debut.elapsed().as_secs_f32() * 1000.0 < BUDGET_MS;
    let mut crees = 0;
    for c in CoucheFlux::TOUTES {
        let ombre = c.reglage().ombre;
        let couche = &mut etat.couches[c.rang()];
        let mut a_faire: Vec<(f64, Chunk)> = couche
            .pres_attente
            .iter()
            .filter(|k| couche.chunks.contains_key(k))
            .map(|&k| {
                let p = centre_cle(c, k);
                ((p[0] - oeil[0]).hypot(p[1] - oeil[1]), k)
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
            let (parent, n) = poser_proches(&mut commands, &v.proches, ombre);
            if let Some((ancien, _)) = v.pres.replace((parent, n)) {
                commands.entity(ancien).despawn();
            }
            couche.pres_attente.remove(&k);
            crees += n + 1;
        }
    }

    // 6. Lots des chunks prêts, dans le reste du budget. Un chunk dont un modèle charge encore attend. Un chunk posé
    // ici reçoit son niveau proche à l'image suivante (étape 5).
    let mut manquants = BTreeMap::new();
    let mut sans_modele = 0;
    let mut reportes = Vec::new();
    while dans_budget(crees) {
        let Some((c, k, plantes)) = etat.prets.pop() else {
            break;
        };
        let reglage = c.reglage();
        let Some(plan) = planifier(
            &reglage,
            &plantes,
            &mut commands,
            &assets,
            &biblio,
            &mut modeles,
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
        let lots = poser_lots(&mut commands, plan.lots);
        crees += nb_lots + 1;
        let couche = &mut etat.couches[c.rang()];
        let ancien = couche.chunks.insert(
            k,
            ChunkVivant {
                lots,
                nb_lots,
                instances_lots,
                plantes: plan.plantes,
                proches: Arc::new(plan.proches),
                pres: None,
            },
        );
        if let Some(ancien) = ancien {
            // Chunk refait : les anciens lots partent quand les nouveaux sont posés ; les anciennes entités proches
            // restent jusqu'aux nouvelles (étape 5, image suivante).
            commands.entity(ancien.lots).despawn();
            if let Some(pres) = ancien.pres {
                if let Some(v) = couche.chunks.get_mut(&k) {
                    v.pres = Some(pres);
                }
                couche.pres_attente.insert(k);
            }
        }
    }
    etat.prets.extend(reportes);

    let mut bilan = etat.bilan();
    bilan.modeles = aplatis.prets();
    (bilan.imposteurs, bilan.cuissons) = aplatis.bilan_imposteurs();
    edition.nature_apercu = bilan.couches.iter().map(|c| c.instances).sum();
    edition.nature_flux = bilan;
    if sans_modele > 0 {
        let manquants: Vec<(String, String)> = manquants.into_iter().collect();
        if manquants != edition.nature_manquants {
            warn!("nature : {sans_modele} plantes sans modèle ; modèles manquants : {manquants:?}");
        }
        edition.nature_manquants = manquants;
        edition.nature_sans_modele = sans_modele;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            assert_eq!(mcf_monde::flux::chunk_de(centre_chunk(k)), k);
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
        for c in CoucheFlux::TOUTES {
            let r = c.reglage();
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
        let h = CoucheFlux::Herbe.reglage().bandes;
        assert_eq!(
            morceaux(h, &[true, false, false], 0.0),
            vec![m(0, 0.0, 80.0, true)]
        );
    }

    #[test]
    fn portee_du_niveau_proche() {
        for c in CoucheFlux::TOUTES {
            let r = c.reglage();
            let p = r.portee_pres();
            // Herbe dense : lots seulement, pas de niveau proche.
            if r.lots_seulement {
                assert_eq!(p, 0.0, "{c:?}");
                continue;
            }
            // Couvre la fin de la première bande et son fondu, pour toute plante du chunk.
            let fin = mcf_monde::rendu::portees_bandes(r.bandes, r.fondu_m)[0]
                .end_margin
                .end;
            assert!(fin >= r.bandes[0].1, "{c:?}");
            assert!(p >= f64::from(fin) + 90.0 + AVANCE_PRES_M, "{c:?} : {p}");
        }
        assert!(CoucheFlux::Arbres.reglage().portee_pres() < CoucheFlux::Arbres.reglage().portee_m);
    }
}
