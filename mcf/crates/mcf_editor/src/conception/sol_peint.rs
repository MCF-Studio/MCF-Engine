//! Affichage de la peinture du sol (`mcf_carte::peinture`) : bitume, gravier, dalles… peints sur le terrain.
//!
//! Le calcul des données (tampon des routes, images de peinture, tableaux de textures) est partagé avec le jeu :
//! `mcf_monde::rendu::revetement`. Ce module garde la mise à jour incrémentale et le Plan, propres à l'éditeur.
//!
//! - Les huit revêtements (Poly Haven, CC0, `assets/textures/sol/`) sont assemblés en trois tableaux de textures
//!   (couleur, normales, ARM), une couche par code de surface.
//! - Chaque morceau de terrain (même découpage en tuiles de `mcf_monde::rendu::TUILE` échantillons pour le terrain fin, le
//!   terrain grossier et le Plan) qui contient de la peinture reçoit une petite image de peinture (2 octets par texel
//!   de 0,5 m, 2 Mio pour une tuile de 512 m) et ses propres matériaux : en 3D le matériau météo du terrain avec la
//!   peinture active (l'eau et la neige se posent ensuite sur le revêtement), dans le Plan un aplat de couleur par
//!   revêtement. Les morceaux sans peinture gardent les matériaux partagés : aucun coût hors des zones peintes.
//! - Les routes sont des couvertures vectorielles indexées par tuile, lues par les mêmes matériaux. Une tuile
//!   routière sans peinture manuelle utilise un masque vide de 1 × 1. Les changements de peinture n'invalident
//!   que les tuiles touchées ; ceux du réseau reprennent les anciennes et nouvelles tuiles routières.
//! - Calques (S1 b, `mcf/docs/calques-editeur.md`) : l'œil fermé des routes ou de la peinture met à 0 le drapeau
//!   d'activité déjà lu par les shaders (`routes_zone.w`, `peinture.w`) dans les matériaux de la vue concernée. Les
//!   vraies valeurs restent dans [`TuileSol`]. Aucun changement de shader, rien dans le jeu.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::{
    asset::{RenderAssetUsages, embedded_asset, embedded_path},
    camera::visibility::RenderLayers,
    image::ImageLoaderSettings,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat},
    render::storage::ShaderBuffer,
    shader::ShaderRef,
};
use mcf_carte::peinture::{NB_SURFACES, Surface};
use mcf_meteo::materiau_meteo::{COUCHES_SOL, MateriauMeteo};
use mcf_monde::rendu::revetement;

use super::calques::{Calques, Categorie};
use super::camera::Vue;
use super::sol_biome;
use super::{COUCHE_PLAN, Projet};

/// Morceau de terrain affiché (3D grossier, 3D fin ou Plan) : premier échantillon `(x0, z0)` de sa tuile.
pub use mcf_monde::rendu::EmpriseTerrain;

/// Matériau du Plan pour un morceau peint : le matériau du terrain du Plan (aplat, couleurs de sommet) et la peinture.
pub type MateriauPlanPeint = ExtendedMaterial<StandardMaterial, ExtensionPlanPeint>;

/// Uniformes de l'extension du Plan (même ordre que dans `plan_peint.wesl`).
#[derive(ShaderType, Reflect, Debug, Clone, Copy, PartialEq, Default)]
pub struct UniformesPlanPeint {
    /// Comme [`mcf_meteo::materiau_meteo::UniformesSol::peinture`].
    pub peinture: Vec4,
    /// Couleur (linéaire) de chaque couche.
    pub couleurs: [Vec4; COUCHES_SOL],
}

/// Extension du Plan : carte de peinture et couleurs des revêtements.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct ExtensionPlanPeint {
    /// Uniformes.
    #[uniform(100)]
    pub uniformes: UniformesPlanPeint,
    /// Carte de peinture (comme `ExtensionMeteo::carte_peinture`).
    #[texture(101, filterable = false)]
    pub carte_peinture: Handle<Image>,
    /// Même dessin et mêmes coordonnées que le matériau 3D.
    #[storage(111, read_only)]
    pub routes: Handle<ShaderBuffer>,
    /// Origine XZ, pas spatial et nombre de cellules par côté.
    #[uniform(112)]
    pub routes_zone: Vec4,
}

impl MaterialExtension for ExtensionPlanPeint {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            bevy::asset::AssetPath::from_path_buf(embedded_path!("plan_peint.wesl")).with_source("embedded"),
        )
    }
}

/// Les trois tableaux de textures des revêtements, une fois assemblés.
#[derive(Resource, Default)]
struct TexturesSol {
    /// Images sources en cours de chargement : `[couleur, normale, arm]` par surface.
    sources: Vec<[Handle<Image>; 3]>,
    /// Tableaux assemblés `[couleur, normale, arm]`.
    tableaux: Option<[Handle<Image>; 3]>,
}

/// Une tuile peinte : son image de peinture et ses matériaux.
struct TuileSol {
    image: Handle<Image>,
    /// Matériau 3D (créé depuis le matériau météo du premier morceau rencontré).
    mat_3d: Option<Handle<MateriauMeteo>>,
    /// Matériau du Plan.
    mat_plan: Option<Handle<MateriauPlanPeint>>,
    /// Coin du premier texel (m) et texels par mètre.
    placement: Vec4,
    /// Génération (croît à chaque changement d'image).
    generation: u64,
    routes: Handle<ShaderBuffer>,
    routes_zone: Vec4,
    /// Image des sols de biome (`sol_biome`, 4 m par texel ; 1 × 1 vide sans biome).
    biomes: Handle<Image>,
    /// Placement de l'image des biomes (`w = 0` : inactive).
    placement_biomes: Vec4,
}

#[derive(Resource, Default)]
struct TuilesSol {
    tuiles: HashMap<(usize, usize), TuileSol>,
    /// Version de la peinture affichée, révision du manifeste et résolution du terrain.
    vu: Option<(u64, u64, u64)>,
    generation: u64,
    routes_vues: Option<(u64, u64, u64)>,
    routes_tuiles: HashSet<(usize, usize)>,
    /// Masque des calques déjà posé dans les matériaux.
    masque: Masque,
    dessin: mcf_carte::routes_peintes::DessinRoutes,
    index_routes: std::collections::BTreeMap<(usize, usize), Vec<usize>>,
    /// Révision de la végétation, révision du manifeste et résolution du terrain des sols de biome affichés.
    biomes_vus: Option<(u64, u64, u64)>,
    /// Signature de la densité des biomes par tuile (`sol_biome::signatures`).
    signatures_biomes: HashMap<(usize, usize), u64>,
}

/// Uniformes du sol d'une tuile en 3D : revêtements peints (selon le masque), sols de biome, neige PBR.
fn uniformes_3d(t: &TuileSol, masque: Masque) -> mcf_meteo::materiau_meteo::UniformesSol {
    let mut u = revetement::uniformes_sol(masque.trois_d.peinture(t.placement));
    sol_biome::completer(&mut u, t.placement_biomes);
    u
}

/// Remplace les données d'une image `Rg8Unorm` si elle a la même taille, sinon en crée une autre.
fn poser_image(images: &mut Assets<Image>, h: &mut Handle<Image>, l: usize, haut: usize, donnees: Vec<u8>) {
    // Jamais l'image par défaut de Bevy (1 × 1 RGBA8, partagée) : y écrire 2 octets fait paniquer wgpu au
    // téléversement (« range end index 4 out of range for slice of length 2 », essai N2 du 15/12).
    let meme_taille = *h != Handle::default()
        && images.get(&*h).is_some_and(|im| {
            im.width() == l as u32
                && im.height() == haut as u32
                && im.texture_descriptor.format == TextureFormat::Rg8Unorm
        });
    if meme_taille {
        if let Some(mut im) = images.get_mut(&*h) {
            im.data = Some(donnees);
        }
        return;
    }
    *h = images.add(Image::new(
        Extent3d {
            width: l as u32,
            height: haut as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        donnees,
        TextureFormat::Rg8Unorm,
        RenderAssetUsages::default(),
    ));
}

/// Ce qu'un morceau de terrain affiche : son matériau d'origine et la génération de peinture posée.
#[derive(Component)]
struct SolDuMorceau {
    base_3d: Option<Handle<MateriauMeteo>>,
    base_plan: Option<Handle<StandardMaterial>>,
    applique: Option<u64>,
}

/// Yeux des routes et de la peinture du sol, pour une vue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Yeux {
    routes: bool,
    peinture: bool,
}

impl Yeux {
    /// Placement de la peinture tel que le shader doit le lire : `w = 0` (peinture inactive) si l'œil est fermé.
    fn peinture(self, placement: Vec4) -> Vec4 {
        if self.peinture {
            placement
        } else {
            placement.with_w(0.0)
        }
    }

    /// Zone des routes telle que le shader doit la lire : `w = 0` (aucune cellule, routes ignorées) si l'œil est
    /// fermé.
    fn routes(self, zone: Vec4) -> Vec4 {
        if self.routes { zone } else { zone.with_w(0.0) }
    }
}

/// Yeux du Plan et de la 3D. Par défaut : tout visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Masque {
    plan: Yeux,
    trois_d: Yeux,
}

impl Default for Masque {
    fn default() -> Self {
        let tout = Yeux {
            routes: true,
            peinture: true,
        };
        Self {
            plan: tout,
            trois_d: tout,
        }
    }
}

impl Masque {
    fn de(calques: &Calques) -> Self {
        let yeux = |vue| Yeux {
            routes: calques.visible(Categorie::Routes, vue),
            peinture: calques.visible(Categorie::PeintureSol, vue),
        };
        Self {
            plan: yeux(Vue::Plan),
            trois_d: yeux(Vue::Perspective),
        }
    }
}

/// Pose dans les matériaux d'une tuile ses valeurs, masquées selon les calques.
fn ecrire_tuile(
    t: &TuileSol,
    masque: Masque,
    mats_3d: &mut Assets<MateriauMeteo>,
    mats_plan: &mut Assets<MateriauPlanPeint>,
) {
    if let Some(mut m) = t.mat_3d.as_ref().and_then(|h| mats_3d.get_mut(h)) {
        m.extension.sol = uniformes_3d(t, masque);
        m.extension.carte_biomes = t.biomes.clone();
        m.extension.routes = t.routes.clone();
        m.extension.routes_zone = masque.trois_d.routes(t.routes_zone);
    }
    if let Some(mut m) = t.mat_plan.as_ref().and_then(|h| mats_plan.get_mut(h)) {
        m.extension.uniformes = uniformes_plan(masque.plan.peinture(t.placement));
        m.extension.routes = t.routes.clone();
        m.extension.routes_zone = masque.plan.routes(t.routes_zone);
    }
}

pub struct SolPeintPlugin;

impl Plugin for SolPeintPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "plan_peint.wesl");
        app.add_plugins(MaterialPlugin::<MateriauPlanPeint>::default())
            .init_resource::<TexturesSol>()
            .init_resource::<TuilesSol>()
            .add_systems(
                OnEnter(crate::moteur::Module::Carte),
                charger.in_set(crate::moteur::Preparation::Avant),
            )
            .add_systems(
                Update,
                (
                    assembler,
                    tuiles,
                    poser_materiaux,
                    rafraichir_bases,
                    masquer,
                    portee_routes,
                )
                    .chain()
                    .in_set(crate::moteur::CARTE),
            );
    }
}

fn charger(assets: Res<AssetServer>, mut textures: ResMut<TexturesSol>) {
    if !textures.sources.is_empty() || textures.tableaux.is_some() {
        return;
    }
    let image = |chemin: String, srgb: bool| -> Handle<Image> {
        assets
            .load_builder()
            .with_settings(move |s: &mut ImageLoaderSettings| {
                s.is_srgb = srgb;
                // Gardées en mémoire principale : elles sont recopiées dans les tableaux.
                s.asset_usage = RenderAssetUsages::MAIN_WORLD;
            })
            .load(chemin)
    };
    // Revêtements peints (PNG), puis sols de la nature (`sol_biome`, JPEG) : rangs des couches des tableaux.
    let couches = Surface::TOUTES
        .iter()
        .map(|s| (s.cle(), "png"))
        .chain(sol_biome::COUCHES.iter().map(|c| (c.cle, "jpg")));
    textures.sources = couches
        .map(|(cle, ext)| {
            let d = format!("textures/sol/{cle}");
            [
                image(format!("{d}/diff.{ext}"), true),
                image(format!("{d}/nor_gl.{ext}"), false),
                image(format!("{d}/arm.{ext}"), false),
            ]
        })
        .collect();
}

/// Assemble les tableaux (avec mipmaps) dès que toutes les images sources sont chargées.
fn assembler(mut textures: ResMut<TexturesSol>, mut images: ResMut<Assets<Image>>) {
    if textures.tableaux.is_some() || textures.sources.is_empty() {
        return;
    }
    if textures.sources.iter().flatten().any(|h| images.get(h).is_none()) {
        return;
    }
    let mut tableaux = Vec::new();
    for carte in 0..3 {
        let couches: Vec<&Image> = textures
            .sources
            .iter()
            .filter_map(|s| images.get(&s[carte]))
            .collect();
        match revetement::tableau_textures(&couches, carte == 0) {
            Ok(t) => tableaux.push(images.add(t)),
            Err(e) => {
                error!("peinture du sol : textures refusées ({e}), revêtements non affichés");
                textures.sources.clear();
                return;
            }
        }
    }
    textures.sources.clear();
    textures.tableaux = tableaux.try_into().ok();
}

/// Tuiles de terrain (premier échantillon) qui touchent un bloc de peinture.
fn tuiles_du_bloc(projet: &mut Projet, k: (usize, usize)) -> Vec<(usize, usize)> {
    let m = projet.carte.manifeste.clone();
    revetement::tuiles_du_bloc(&m, &projet.carte.derive().terrain, k)
}

/// Refait uniquement les tuiles touchées par la peinture ou le dessin routier.
fn tuiles(
    mut projet: ResMut<Projet>,
    mut etat: ResMut<TuilesSol>,
    mut images: ResMut<Assets<Image>>,
    mut tampons: ResMut<Assets<ShaderBuffer>>,
    mut mats_3d: ResMut<Assets<MateriauMeteo>>,
    mut mats_plan: ResMut<Assets<MateriauPlanPeint>>,
) {
    let version = projet.carte.peinture.version();
    let manifeste = projet.carte.revisions.manifeste;
    let resolution = projet.carte.derive().terrain.resolution.to_bits();
    let revision_routes = (projet.carte.revisions.reseau, manifeste, resolution);
    let routes_change = etat.routes_vues != Some(revision_routes);
    let revision_biomes = (projet.carte.revisions.vegetation, manifeste, resolution);
    let biomes_change = etat.biomes_vus != Some(revision_biomes);
    let mut a_refaire: HashSet<(usize, usize)> = match etat.vu {
        Some((v, m, r)) if m == manifeste && r == resolution => {
            if v == version && !routes_change && !biomes_change {
                return;
            }
            let blocs: Vec<_> = projet.carte.peinture.blocs_changes_depuis(v).collect();
            blocs
                .into_iter()
                .flat_map(|b| tuiles_du_bloc(&mut projet, b))
                .collect()
        }
        _ => {
            // Terrain ou manifeste changé : toutes les tuiles de biome sont à refaire.
            etat.signatures_biomes.clear();
            let anciens: Vec<_> = etat.tuiles.keys().copied().collect();
            let blocs: Vec<_> = projet.carte.peinture.blocs().map(|(k, _)| *k).collect();
            anciens
                .into_iter()
                .chain(blocs.into_iter().flat_map(|b| tuiles_du_bloc(&mut projet, b)))
                .collect()
        }
    };
    let terrain = Arc::clone(&projet.carte.derive().terrain);
    let cote = revetement::cote_tuile(&terrain);
    if routes_change {
        a_refaire.extend(etat.routes_tuiles.iter().copied());
        let geo = projet.carte.derive().geo.clone();
        etat.dessin = mcf_carte::routes_peintes::DessinRoutes::construire(
            &projet.carte.reseau,
            &geo,
            &projet.carte.manifeste.profils,
        );
        etat.index_routes = revetement::routes_par_tuile(&etat.dessin, &terrain);
        etat.routes_tuiles = etat.index_routes.keys().copied().collect();
        a_refaire.extend(etat.routes_tuiles.iter().copied());
        etat.routes_vues = Some(revision_routes);
    }
    if biomes_change {
        // Seules les tuiles dont la densité peinte a changé (ou qui n'en ont plus) sont refaites.
        let signatures = sol_biome::signatures(&projet.carte.vegetation, &terrain);
        for (k, h) in &signatures {
            if etat.signatures_biomes.get(k) != Some(h) {
                a_refaire.insert(*k);
            }
        }
        a_refaire.extend(
            etat.signatures_biomes
                .keys()
                .filter(|k| !signatures.contains_key(*k))
                .copied(),
        );
        etat.signatures_biomes = signatures;
        etat.biomes_vus = Some(revision_biomes);
    }
    etat.vu = Some((version, manifeste, resolution));
    let masque = etat.masque;
    for k in a_refaire {
        let im = revetement::image_peinture(&projet.carte.peinture, &projet.carte.manifeste, &terrain, k);
        let ids = etat.index_routes.get(&k);
        let biomes = sol_biome::image(&projet.carte.vegetation, &terrain, k);
        if !im.peint && ids.is_none() && biomes.is_none() {
            etat.tuiles.remove(&k);
            continue;
        }
        let (bl, bh, placement_biomes, donnees_biomes) = match biomes {
            Some(b) => (
                b.largeur,
                b.hauteur,
                b.placement,
                b.texels.as_flattened().to_vec(),
            ),
            None => (1, 1, Vec4::ZERO, vec![0, 0]),
        };
        let (l, h, placement) = (im.largeur, im.hauteur, im.placement);
        let coin_routes = revetement::coin_tuile(&terrain, k);
        let (routes, routes_zone) = if !routes_change && etat.tuiles.contains_key(&k) {
            let t = &etat.tuiles[&k];
            (t.routes.clone(), t.routes_zone)
        } else if let Some(ids) = ids {
            match revetement::tampon_routes(&etat.dessin, ids, coin_routes, cote) {
                Ok(data) => (
                    tampons.add(ShaderBuffer::from(data)),
                    revetement::zone_routes(coin_routes, cote),
                ),
                Err(e) => {
                    projet.echec(e);
                    (Handle::default(), Vec4::ZERO)
                }
            }
        } else {
            (Handle::default(), Vec4::ZERO)
        };
        etat.generation += 1;
        let generation = etat.generation;
        let donnees = im.texels.as_flattened().to_vec();
        let compatible = etat
            .tuiles
            .get(&k)
            .and_then(|t| images.get(&t.image))
            .is_some_and(|im| im.width() == l as u32 && im.height() == h as u32);
        if compatible {
            let t = etat.tuiles.get_mut(&k).expect("tuile présente");
            if let Some(mut im) = images.get_mut(&t.image) {
                im.data = Some(donnees);
            }
            t.placement = placement;
            t.routes = routes;
            t.routes_zone = routes_zone;
            t.generation = generation;
            poser_image(&mut images, &mut t.biomes, bl, bh, donnees_biomes);
            t.placement_biomes = placement_biomes;
            ecrire_tuile(t, masque, &mut mats_3d, &mut mats_plan);
        } else {
            let image = images.add(Image::new(
                Extent3d {
                    width: l as u32,
                    height: h as u32,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                donnees,
                TextureFormat::Rg8Unorm,
                RenderAssetUsages::default(),
            ));
            let mut image_biomes = Handle::default();
            poser_image(&mut images, &mut image_biomes, bl, bh, donnees_biomes);
            etat.tuiles.insert(
                k,
                TuileSol {
                    image,
                    mat_3d: None,
                    mat_plan: None,
                    placement,
                    generation,
                    routes,
                    routes_zone,
                    biomes: image_biomes,
                    placement_biomes,
                },
            );
        }
    }
}

fn uniformes_plan(placement: Vec4) -> UniformesPlanPeint {
    let mut u = UniformesPlanPeint {
        peinture: placement,
        ..default()
    };
    for (i, s) in Surface::TOUTES
        .into_iter()
        .enumerate()
        .take(COUCHES_SOL.min(NB_SURFACES))
    {
        let [r, g, b] = s.couleur_plan();
        u.couleurs[i] = Color::srgb_u8(r, g, b).to_linear().to_vec4();
    }
    u
}

/// Pose sur chaque morceau de terrain le matériau peint de sa tuile, ou lui rend son matériau d'origine.
#[allow(clippy::type_complexity)]
fn poser_materiaux(
    mut commands: Commands,
    textures: Res<TexturesSol>,
    mut etat: ResMut<TuilesSol>,
    mut mats_3d: ResMut<Assets<MateriauMeteo>>,
    mut mats_plan: ResMut<Assets<MateriauPlanPeint>>,
    standards: Res<Assets<StandardMaterial>>,
    mut morceaux: Query<(
        Entity,
        &EmpriseTerrain,
        &RenderLayers,
        Option<&mut MeshMaterial3d<MateriauMeteo>>,
        Option<&MeshMaterial3d<StandardMaterial>>,
        Option<&MeshMaterial3d<MateriauPlanPeint>>,
        Option<&mut SolDuMorceau>,
    )>,
) {
    let Some([couleur, normale, arm]) = textures.tableaux.clone() else {
        return;
    };
    let masque = etat.masque;
    for (e, emprise, couches, meteo, standard, plan_peint, sol) in &mut morceaux {
        let plan = couches.intersects(&RenderLayers::layer(COUCHE_PLAN));
        let tuile = etat.tuiles.get_mut(&(emprise.0, emprise.1));
        let voulu = tuile.as_ref().map(|t| t.generation);
        if let Some(sol) = &sol
            && sol.applique == voulu
        {
            continue;
        }
        if plan {
            // Plan : StandardMaterial d'origine ↔ matériau du Plan peint.
            let base = match (&sol, standard) {
                (Some(s), _) => s.base_plan.clone(),
                (None, Some(m)) => Some(m.0.clone()),
                (None, None) => None,
            };
            let Some(base) = base else {
                continue;
            };
            match tuile {
                Some(t) => {
                    let mat = match &t.mat_plan {
                        Some(m) => m.clone(),
                        None => {
                            let Some(b) = standards.get(&base) else {
                                continue;
                            };
                            let m = mats_plan.add(MateriauPlanPeint {
                                base: b.clone(),
                                extension: ExtensionPlanPeint {
                                    uniformes: uniformes_plan(masque.plan.peinture(t.placement)),
                                    carte_peinture: t.image.clone(),
                                    routes: t.routes.clone(),
                                    routes_zone: masque.plan.routes(t.routes_zone),
                                },
                            });
                            t.mat_plan = Some(m.clone());
                            m
                        }
                    };
                    commands
                        .entity(e)
                        .try_remove::<MeshMaterial3d<StandardMaterial>>()
                        .try_insert(MeshMaterial3d(mat));
                }
                None => {
                    if plan_peint.is_some() {
                        commands
                            .entity(e)
                            .try_remove::<MeshMaterial3d<MateriauPlanPeint>>()
                            .try_insert(MeshMaterial3d(base.clone()));
                    }
                }
            }
            commands.entity(e).try_insert(SolDuMorceau {
                base_3d: None,
                base_plan: Some(base),
                applique: voulu,
            });
            continue;
        }
        // 3D : attendre que le terrain ait reçu son matériau météo (module `meteo`).
        let Some(mut meteo) = meteo else {
            continue;
        };
        let base = sol
            .as_ref()
            .and_then(|s| s.base_3d.clone())
            .unwrap_or_else(|| meteo.0.clone());
        let voulu_mat = match tuile {
            Some(t) => match &t.mat_3d {
                Some(m) => m.clone(),
                None => {
                    let Some(b) = mats_3d.get(&base).cloned() else {
                        continue;
                    };
                    let mut m = b;
                    m.extension.carte_peinture = t.image.clone();
                    m.extension.sol_couleur = Some(couleur.clone());
                    m.extension.sol_normale = Some(normale.clone());
                    m.extension.sol_arm = Some(arm.clone());
                    m.extension.sol = uniformes_3d(t, masque);
                    m.extension.carte_biomes = t.biomes.clone();
                    m.extension.routes = t.routes.clone();
                    m.extension.routes_zone = masque.trois_d.routes(t.routes_zone);
                    let h = mats_3d.add(m);
                    t.mat_3d = Some(h.clone());
                    h
                }
            },
            None => {
                // Terrain sans peinture ni biome : la neige PBR seulement (mêmes tableaux, partagés).
                if mats_3d.get(&base).is_some_and(|m| m.extension.sol.neige.w < 0.5)
                    && let Some(mut m) = mats_3d.get_mut(&base)
                {
                    m.extension.sol_couleur = Some(couleur.clone());
                    m.extension.sol_normale = Some(normale.clone());
                    m.extension.sol_arm = Some(arm.clone());
                    sol_biome::completer(&mut m.extension.sol, Vec4::ZERO);
                }
                base.clone()
            }
        };
        if meteo.0 != voulu_mat {
            meteo.0 = voulu_mat;
        }
        match sol {
            Some(mut s) => s.applique = voulu,
            None => {
                commands.entity(e).try_insert(SolDuMorceau {
                    base_3d: Some(base),
                    base_plan: None,
                    applique: voulu,
                });
            }
        }
    }
}

/// Le matériau météo d'origine d'un morceau a changé (mipmaps de l'herbe calculées après coup, voir `textures` et
/// `meteo`) : les matériaux peints qui en dérivent reprennent son `StandardMaterial`.
fn rafraichir_bases(
    mut evenements: MessageReader<AssetEvent<MateriauMeteo>>,
    etat: Res<TuilesSol>,
    morceaux: Query<&SolDuMorceau>,
    mut mats_3d: ResMut<Assets<MateriauMeteo>>,
) {
    let modifies: HashSet<AssetId<MateriauMeteo>> = evenements
        .read()
        .filter_map(|ev| match ev {
            AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect();
    if modifies.is_empty() || etat.tuiles.is_empty() {
        return;
    }
    let Some(base) = morceaux
        .iter()
        .filter_map(|s| s.base_3d.as_ref())
        .find(|b| modifies.contains(&b.id()))
        .cloned()
    else {
        return;
    };
    let Some(standard) = mats_3d.get(&base).map(|m| m.base.clone()) else {
        return;
    };
    for t in etat.tuiles.values() {
        if let Some(h) = &t.mat_3d
            && let Some(mut m) = mats_3d.get_mut(h)
        {
            m.base = standard.clone();
        }
    }
}

/// Œil des routes ou de la peinture changé : reprend les matériaux de toutes les tuiles peintes. Les autres
/// catégories des calques ne touchent pas ces matériaux (aucun envoi au GPU pour rien).
fn masquer(
    calques: Res<Calques>,
    mut etat: ResMut<TuilesSol>,
    mut mats_3d: ResMut<Assets<MateriauMeteo>>,
    mut mats_plan: ResMut<Assets<MateriauPlanPeint>>,
) {
    let masque = Masque::de(&calques);
    if masque == etat.masque {
        return;
    }
    etat.masque = masque;
    for t in etat.tuiles.values() {
        ecrire_tuile(t, masque, &mut mats_3d, &mut mats_plan);
    }
}

/// Mise à jour des seules portées modifiées ; le dessin et les tampons ne sont pas reconstruits.
fn portee_routes(
    affichage: Res<super::affichage::Affichage>,
    projet: Res<Projet>,
    mut materiaux: ResMut<Assets<MateriauMeteo>>,
) {
    let marin = Vec4::new(
        projet.carte.manifeste.niveau_eau_m.unwrap_or(-100_000.0) as f32,
        f32::from(projet.carte.manifeste.niveau_eau_m.is_some()),
        0.5,
        0.0,
    );
    let modifies: Vec<_> = materiaux
        .iter()
        .filter(|(_, m)| {
            (m.extension.routes_zone.w > 0.0 && m.extension.distance_routes != affichage.routes_m)
                || m.extension.marin != marin.with_w(m.extension.marin.w)
        })
        .map(|(id, _)| id)
        .collect();
    for id in modifies {
        if let Some(mut m) = materiaux.get_mut(id) {
            m.extension.distance_routes = affichage.routes_m;
            // Conserve l'autorisation propre au matériau : aucun fond marin sur une coque.
            m.extension.marin = marin.with_w(m.extension.marin.w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tuile(mat_plan: Handle<MateriauPlanPeint>) -> TuileSol {
        TuileSol {
            image: Handle::default(),
            mat_3d: None,
            mat_plan: Some(mat_plan),
            placement: Vec4::new(10.0, 20.0, 2.0, 1.0),
            generation: 1,
            routes: Handle::default(),
            routes_zone: Vec4::new(0.0, 512.0, 8.0, 64.0),
            biomes: Handle::default(),
            placement_biomes: Vec4::ZERO,
        }
    }

    #[test]
    fn poser_image_ne_touche_pas_l_image_par_defaut() {
        let mut images = Assets::<Image>::default();
        let defaut = Handle::<Image>::default();
        let _ = images.insert(defaut.id(), Image::default());
        let avant = images.get(&defaut).and_then(|im| im.data.clone());
        let mut h = Handle::default();
        poser_image(&mut images, &mut h, 1, 1, vec![0, 0]);
        assert_ne!(h, defaut);
        assert_eq!(images.get(&defaut).and_then(|im| im.data.clone()), avant);
        let im = images.get(&h).expect("image neuve");
        assert_eq!(im.texture_descriptor.format, TextureFormat::Rg8Unorm);
        // Même taille et même format : les données sont remplacées sur place.
        let neuve = h.clone();
        poser_image(&mut images, &mut h, 1, 1, vec![7, 9]);
        assert_eq!(h, neuve);
        assert_eq!(images.get(&h).and_then(|im| im.data.clone()), Some(vec![7, 9]));
    }

    #[test]
    fn masque_par_defaut_tout_visible() {
        assert_eq!(Masque::de(&Calques::default()), Masque::default());
        let m = Masque::default();
        let p = Vec4::new(1.0, 2.0, 2.0, 1.0);
        let z = Vec4::new(0.0, 0.0, 8.0, 64.0);
        assert_eq!(m.plan.peinture(p), p);
        assert_eq!(m.plan.routes(z), z);
        assert_eq!(m.trois_d.peinture(p), p);
        assert_eq!(m.trois_d.routes(z), z);
    }

    #[test]
    fn oeil_ferme_coupe_seulement_sa_couche_et_sa_vue() {
        let mut c = Calques::default();
        c.cacher(Categorie::Routes, Vue::Plan);
        c.cacher(Categorie::PeintureSol, Vue::Perspective);
        let m = Masque::de(&c);
        let p = Vec4::new(1.0, 2.0, 2.0, 1.0);
        let z = Vec4::new(3.0, 4.0, 8.0, 64.0);
        // Plan : routes coupées (w = 0, xyz gardés), peinture gardée.
        assert_eq!(m.plan.routes(z), Vec4::new(3.0, 4.0, 8.0, 0.0));
        assert_eq!(m.plan.peinture(p), p);
        // 3D : peinture coupée, routes gardées.
        assert_eq!(m.trois_d.peinture(p), Vec4::new(1.0, 2.0, 2.0, 0.0));
        assert_eq!(m.trois_d.routes(z), z);
    }

    #[test]
    fn autres_categories_ne_changent_pas_le_masque() {
        let mut c = Calques::default();
        c.cacher(Categorie::Bati, Vue::Plan);
        c.cacher(Categorie::Decor, Vue::Perspective);
        c.verrouiller(Categorie::Routes);
        assert_eq!(Masque::de(&c), Masque::default());
    }

    #[test]
    fn uniformes_du_plan_suivent_le_masque_et_reviennent() {
        let mut mats_3d = Assets::<MateriauMeteo>::default();
        let mut mats_plan = Assets::<MateriauPlanPeint>::default();
        let h = mats_plan.add(MateriauPlanPeint {
            base: StandardMaterial::default(),
            extension: ExtensionPlanPeint::default(),
        });
        let t = tuile(h.clone());
        let mut c = Calques::default();
        c.cacher(Categorie::Routes, Vue::Plan);
        c.cacher(Categorie::PeintureSol, Vue::Plan);
        ecrire_tuile(&t, Masque::de(&c), &mut mats_3d, &mut mats_plan);
        let e = &mats_plan.get(&h).expect("matériau").extension;
        assert_eq!(e.routes_zone.w, 0.0);
        assert_eq!(e.uniformes.peinture.w, 0.0);
        assert_eq!(e.uniformes.peinture.truncate(), t.placement.truncate());
        // Yeux rouverts : les vraies valeurs de la tuile reviennent.
        ecrire_tuile(&t, Masque::default(), &mut mats_3d, &mut mats_plan);
        let e = &mats_plan.get(&h).expect("matériau").extension;
        assert_eq!(e.routes_zone, t.routes_zone);
        assert_eq!(e.uniformes.peinture, t.placement);
    }
}
