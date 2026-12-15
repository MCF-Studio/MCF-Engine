//! Végétation de l'éditeur en streaming (étape N3-2, `mcf/docs/streaming-bati.md`, section « Clients du streaming :
//! végétation ») : remplace l'aperçu N1 (liste bornée autour du point visé).
//!
//! - Un client de [`mcf_monde::flux`] par couche ([`CoucheFlux`] : arbres, buissons, herbe), clé = chunk de 128 m.
//!   L'index d'une couche contient les chunks qui ont au moins une cellule de génération (64 m) peinte ou voisine
//!   d'une cellule peinte. Pas de second index ni de second ordonnanceur.
//! - Entrée d'un chunk : tâche de fond qui tire ses plantes (même tirage que l'aperçu N1 : densité peinte, biomes,
//!   neige, routes et bâtiments écartés), bornée par [`Reglage::plafond`]. Puis, sur le fil principal et dans le
//!   budget de l'image : une entité parent par chunk, une entité par plante et par niveau de détail présent
//!   (`<nom>_LOD1.glb`, `<nom>_LOD2.glb`), chacune avec sa `VisibilityRange` (fondu croisé, pas de saut).
//! - Sortie : `despawn` du parent. Pinceau : les chunks touchés sont refaits (le nouveau contenu remplace l'ancien
//!   quand il est prêt : pas de trou). Autre changement (relief, routes, bâtiments, annulation) : tous les chunks
//!   vivants sont refaits.
//! - L'herbe passe ici à courte portée en attendant l'herbe GPU (V5, étape N3-4).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use bevy::{
    camera::visibility::{RenderLayers, VisibilityRange},
    light::NotShadowCaster,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
    world_serialization::WorldInstanceReady,
};
use mcf_carte::relief::Relief;
use mcf_geo::P2;
use mcf_monde::flux::{COTE_CHUNK_M, Chunk, Flux, Index};
use mcf_vegetation::{Cellule, Couche, Generateur, Instance, Obstacles, Plante, TAILLE_CELLULE_M, VegetationCarte};

use super::{
    COUCHE_3D, Edition, Projet,
    bibliotheque::{self, Catalogue as Bibliotheque},
    calques::{Calque, Categorie},
    camera::{self, Orbite},
    decor::Modeles,
    nature::{TerrainCarte, obstacles},
};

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
    /// Bandes `[début, fin[` des niveaux de détail 0, 1, 2 (m).
    pub bandes: &'static [(f32, f32)],
    /// Fondu de sortie à la fin de la dernière bande (m).
    pub fondu_m: f32,
    /// Plantes par chunk au plus.
    pub plafond: usize,
    /// Les plantes projettent une ombre.
    pub ombre: bool,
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

    /// Réglage de la couche. Arbres : 1 000 m tant que les imposteurs (N3-3, portée 2 000 m) ne sont pas faits.
    pub fn reglage(self) -> Reglage {
        match self {
            Self::Arbres => Reglage {
                portee_m: 1_000.0,
                marge_m: COTE_CHUNK_M,
                bandes: &[(0.0, 60.0), (60.0, 150.0), (150.0, 1_000.0)],
                fondu_m: 100.0,
                plafond: 2_000,
                ombre: true,
            },
            Self::Buissons => Reglage {
                portee_m: 300.0,
                marge_m: 40.0,
                bandes: &[(0.0, 50.0), (50.0, 120.0), (120.0, 300.0)],
                fondu_m: 40.0,
                plafond: 8_000,
                ombre: true,
            },
            Self::Herbe => Reglage {
                portee_m: 80.0,
                marge_m: 16.0,
                bandes: &[(0.0, 80.0)],
                fondu_m: 20.0,
                plafond: 8_000,
                ombre: false,
            },
        }
    }
}

/// Cellules de génération par côté de chunk (128 / 64 = 2).
const CELLULES_PAR_CHUNK: i32 = (COTE_CHUNK_M / TAILLE_CELLULE_M as f64) as i32;

/// Chunk qui contient la cellule (les deux grilles partent de l'origine).
pub fn chunk_de_cellule(c: Cellule) -> Chunk {
    (c.x.div_euclid(CELLULES_PAR_CHUNK), c.z.div_euclid(CELLULES_PAR_CHUNK))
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
    (0..CELLULES_PAR_CHUNK)
        .flat_map(move |dz| (0..CELLULES_PAR_CHUNK).map(move |dx| Cellule { x: x0 + dx, z: z0 + dz }))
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
pub fn bandes_niveaux(
    bandes: &[(f32, f32)],
    presents: &[bool],
    distance_m: f32,
) -> Vec<(usize, (f32, f32))> {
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

/// Racine d'une plante en streaming : portée de visibilité à poser sur ses maillages quand la scène est prête.
#[derive(Component, Clone)]
pub struct PlanteNature {
    portee: VisibilityRange,
    ombre: bool,
}

/// Parent des plantes d'un chunk.
#[derive(Component)]
struct ChunkNature;

/// Calcul en cours des plantes d'un chunk.
struct TacheChunk {
    couche: CoucheFlux,
    chunk: Chunk,
    calcul: Task<(Vec<PlanteTiree>, bool)>,
}

/// Une couche : flux, index des chunks peints, chunks vivants (parent, plantes).
struct EtatCouche {
    flux: Flux<Chunk>,
    index: Index<Chunk>,
    chunks: HashMap<Chunk, (Entity, usize)>,
}

impl EtatCouche {
    fn nouvelle(c: CoucheFlux) -> Self {
        let r = c.reglage();
        Self {
            flux: Flux::nouveau(r.portee_m).avec_marge(r.marge_m),
            index: Index::default(),
            chunks: HashMap::new(),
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
}

/// Bilan du streaming, par couche dans l'ordre de [`CoucheFlux::TOUTES`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BilanNature {
    /// Arbres, buissons, herbe.
    pub couches: [BilanCouche; 3],
    /// Tâches de génération en vol.
    pub taches: usize,
    /// Chunks calculés en attente du budget de création.
    pub prets: usize,
}

/// État du streaming de la végétation (diagnostic : [`NatureFlux::bilan`]).
#[derive(Resource)]
pub struct NatureFlux {
    couches: [EtatCouche; 3],
    instantane: Option<Arc<Instantane>>,
    taches: Vec<TacheChunk>,
    /// Résultats qui attendent le budget de création.
    prets: Vec<(CoucheFlux, Chunk, Vec<PlanteTiree>)>,
    /// Chunks vivants à refaire (pinceau, carte changée), avant les nouveaux.
    a_refaire: Vec<(CoucheFlux, Chunk)>,
    /// Coups de pinceau depuis le dernier instantané `(centre, rayon)` (noté par `nature::appliquer_coup`).
    pub(super) coups: Vec<(P2, f64)>,
    /// Niveaux de détail présents par chemin de modèle : `[LOD1, LOD2]`.
    niveaux: HashMap<String, [bool; 2]>,
    /// Chunks coupés par le plafond (avertissement donné une fois par chunk).
    coupes: HashSet<(CoucheFlux, Chunk)>,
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
        }
    }
}

impl NatureFlux {
    /// Plantes vivantes de la couche.
    pub fn instances(&self, c: CoucheFlux) -> usize {
        self.couches[c.rang()].chunks.values().map(|(_, n)| n).sum()
    }

    /// Bilan du streaming (panneau Nature, `etat` du pont distant).
    pub fn bilan(&self) -> BilanNature {
        BilanNature {
            couches: CoucheFlux::TOUTES.map(|c| {
                let f = &self.couches[c.rang()].flux;
                let (file, retraits) = f.en_attente();
                BilanCouche {
                    instances: self.instances(c),
                    chunks: f.vivants(),
                    file,
                    retraits,
                }
            }),
            taches: self.taches.len(),
            prets: self.prets.len(),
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
            .add_observer(preparer_plante)
            .add_systems(
                Update,
                suivre
                    .after(super::nature::appliquer_coup)
                    .in_set(crate::moteur::CARTE),
            );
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
        let chunks = chunks_peints(v, c);
        etat.couches[c.rang()].index = Index::construire(chunks.into_iter().map(|k| (k, centre_chunk(k))));
    }
    // Chunks vivants touchés : ceux des coups de pinceau, ou tous si autre chose a changé.
    let coups = std::mem::take(&mut etat.coups);
    let touches: Option<HashSet<Chunk>> = (seule_vegetation && !coups.is_empty())
        .then(|| coups.iter().flat_map(|&(p, r)| chunks_du_disque(p, r)).collect());
    let mut a_refaire = Vec::new();
    for c in CoucheFlux::TOUTES {
        for &k in etat.couches[c.rang()].chunks.keys() {
            if touches.as_ref().is_none_or(|t| t.contains(&k)) {
                a_refaire.push((c, k));
            }
        }
        // Tâches en vol sur un chunk touché : relancées avec le nouvel instantané.
        for t in &etat.taches {
            if t.couche == c && touches.as_ref().is_none_or(|s| s.contains(&t.chunk)) {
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
    if *vu != Some(cle)
        && !(boutons.pressed(MouseButton::Left) && maintenant - *dernier < PAUSE_GESTE_S)
    {
        let seule_vegetation = vu.is_some_and(|(_, autre)| autre == cle.1);
        *vu = Some(cle);
        *dernier = maintenant;
        rafraichir(&mut projet, etat, seule_vegetation);
    }

    // 2. Ensemble voulu autour de l'œil, retraits.
    let o = camera::oeil(&orbite);
    let oeil = Some([f64::from(o.x), f64::from(o.z)]);
    for c in CoucheFlux::TOUTES {
        let couche = &mut etat.couches[c.rang()];
        couche.flux.mettre_a_jour(&couche.index, oeil);
        let mut retraits = Vec::new();
        while let Some(k) = couche.flux.prochain_retrait() {
            if let Some((e, _)) = couche.chunks.remove(&k) {
                commands.entity(e).despawn();
            }
            retraits.push(k);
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
            let suivant = etat
                .a_refaire
                .pop()
                .or_else(|| {
                    CoucheFlux::TOUTES
                        .into_iter()
                        .find_map(|c| etat.couches[c.rang()].flux.prochain().map(|k| (c, k)))
                });
            let Some((c, k)) = suivant else {
                break;
            };
            let inst = inst.clone();
            let calcul = AsyncComputeTaskPool::get().spawn(async move { plantes_du_chunk(&inst, c, k) });
            etat.taches.push(TacheChunk {
                couche: c,
                chunk: k,
                calcul,
            });
        }
    }

    // 5. Création dans le budget de l'image.
    let debut = Instant::now();
    let mut crees = 0;
    let mut manquants = std::collections::BTreeMap::new();
    let mut sans_modele = 0;
    while crees < BUDGET_ENTITES && debut.elapsed().as_secs_f32() * 1000.0 < BUDGET_MS {
        let Some((c, k, plantes)) = etat.prets.pop() else {
            break;
        };
        let reglage = c.reglage();
        let parent = commands
            .spawn((ChunkNature, Transform::default(), Visibility::default()))
            .id();
        let mut n = 0;
        for p in plantes {
            let Some(chemin) = modeles.chemin(&biblio, &p.modele) else {
                sans_modele += 1;
                manquants
                    .entry(p.modele.clone())
                    .or_insert_with(|| Modeles::attendu(&biblio, &p.modele));
                continue;
            };
            let presents = etat.niveaux_presents(&chemin);
            let bandes = bandes_niveaux(reglage.bandes, &[true, presents[0], presents[1]], p.distance_m);
            let seules: Vec<(f32, f32)> = bandes.iter().map(|(_, b)| *b).collect();
            let portees = mcf_monde::rendu::portees_bandes(&seules, reglage.fondu_m);
            for ((niveau, _), portee) in bandes.iter().zip(portees) {
                let fichier = match niveau {
                    0 => chemin.clone(),
                    n => chemin_lod(&chemin, *n as u8).unwrap_or_else(|| chemin.clone()),
                };
                let scene = assets.load(GltfAssetLabel::Scene(0).from_asset(fichier));
                commands.spawn((
                    PlanteNature {
                        portee,
                        ombre: reglage.ombre,
                    },
                    WorldAssetRoot(scene),
                    mcf_meteo::ObjetMeteo,
                    p.transform,
                    RenderLayers::layer(COUCHE_3D),
                    ChildOf(parent),
                ));
                crees += 1;
            }
            n += 1;
        }
        let couche = &mut etat.couches[c.rang()];
        if let Some((ancien, _)) = couche.chunks.insert(k, (parent, n)) {
            // Chunk refait : l'ancien contenu part quand le nouveau est posé.
            commands.entity(ancien).despawn();
        }
    }
    let bilan = etat.bilan();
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

/// Scène d'une plante prête : couche 3D, calque Décor, portée de visibilité et ombre sur toute la hiérarchie,
/// maillages de collision `-col` cachés.
fn preparer_plante(
    pret: On<WorldInstanceReady>,
    mut commands: Commands,
    plantes: Query<&PlanteNature>,
    enfants: Query<&Children>,
    noms: Query<&Name>,
) {
    let racine = pret.event_target();
    let Ok(plante) = plantes.get(racine) else {
        return;
    };
    for e in enfants.iter_descendants(racine) {
        let mut ec = commands.entity(e);
        ec.insert((
            RenderLayers::layer(COUCHE_3D),
            Calque::new(Categorie::Decor, COUCHE_3D),
            plante.portee.clone(),
        ));
        if !plante.ombre {
            ec.insert(NotShadowCaster);
        }
        if noms.get(e).is_ok_and(|n| n.as_str().contains("-col")) {
            ec.insert(Visibility::Hidden);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let b = CoucheFlux::Arbres.reglage().bandes;
        assert_eq!(
            bandes_niveaux(b, &[true, false, false], 0.0),
            vec![(0, (0.0, 1_000.0))]
        );
        assert_eq!(
            bandes_niveaux(b, &[true, true, false], f32::NAN),
            vec![(0, (0.0, 60.0)), (1, (60.0, 1_000.0))]
        );
        assert_eq!(
            bandes_niveaux(b, &[true, false, true], f32::INFINITY),
            vec![(0, (0.0, 150.0)), (2, (150.0, 1_000.0))]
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
            assert!(r.bandes.windows(2).all(|w| w[0].1 == w[1].0), "{c:?} : bandes contiguës");
            let fin = r.bandes.last().expect("une bande").1;
            assert!(f64::from(fin) <= r.portee_m + COTE_CHUNK_M, "{c:?} : fin dans la portée");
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
}
