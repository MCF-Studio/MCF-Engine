//! Affichage de la peinture du sol (`mcf_carte::peinture`) : bitume, gravier, dalles… peints sur le terrain.
//!
//! - Les huit revêtements (Poly Haven, CC0, `assets/textures/sol/`) sont assemblés en trois tableaux de textures
//!   (couleur, normales, ARM), une couche par code de surface.
//! - Chaque morceau de terrain (même découpage en tuiles de `terrain_fin::TUILE` échantillons pour le terrain fin, le
//!   terrain grossier et le Plan) qui contient de la peinture reçoit une petite image de peinture (2 octets par texel
//!   de 0,5 m, 2 Mio pour une tuile de 512 m) et ses propres matériaux : en 3D le matériau météo du terrain avec la
//!   peinture active (l'eau et la neige se posent ensuite sur le revêtement), dans le Plan un aplat de couleur par
//!   revêtement. Les morceaux sans peinture gardent les matériaux partagés : aucun coût hors des zones peintes.
//! - Les routes sont des couvertures vectorielles indexées par tuile, lues par les mêmes matériaux. Une tuile
//!   routière sans peinture manuelle utilise un masque vide de 1 × 1. Les changements de peinture n'invalident
//!   que les tuiles touchées ; ceux du réseau reprennent les anciennes et nouvelles tuiles routières.

use std::collections::{HashMap, HashSet};

use bevy::{
    asset::{RenderAssetUsages, embedded_asset, embedded_path},
    camera::visibility::RenderLayers,
    image::{ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::{
        AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat, TextureViewDescriptor,
        TextureViewDimension,
    },
    render::storage::ShaderBuffer,
    shader::ShaderRef,
};
use mcf_carte::peinture::{self, NB_SURFACES, Surface};
use mcf_meteo::materiau_meteo::{COUCHES_SOL, MateriauMeteo, UniformesSol};

use super::{COUCHE_PLAN, Projet, terrain_fin::TUILE};

/// Morceau de terrain affiché (3D grossier, 3D fin ou Plan) : premier échantillon `(x0, z0)` de sa tuile.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EmpriseTerrain(pub usize, pub usize);

/// Réglages de rendu d'un revêtement : répétition de la texture (m), porosité (mouillé, 0 à 1) et relief (mélange
/// par hauteur, 0 à 1 : à la jonction de deux revêtements, le plus en relief passe devant ; au bord de la peinture,
/// ses reliefs débordent sur le terrain) et absence de motif (texture relue tournée par plaques contre la répétition
/// visible ; pas pour les pavés, dalles, plaques de béton ni pierres de quai, dont les joints doivent rester alignés).
fn reglage(s: Surface) -> (f32, f32, f32, bool) {
    match s {
        Surface::Bitume => (3.0, 0.6, 0.1, true),
        Surface::Gravier => (2.0, 1.0, 0.5, true),
        Surface::Dalles => (2.5, 0.35, 0.4, false),
        Surface::Paves => (2.0, 0.45, 0.6, false),
        Surface::Beton => (3.0, 0.5, 0.15, false),
        Surface::Terre => (3.0, 1.0, 0.3, true),
        Surface::Sable => (3.0, 1.0, 0.25, true),
        Surface::Quai => (3.0, 0.4, 0.4, false),
    }
}

/// Matériau du Plan pour un morceau peint : le matériau du terrain du Plan (aplat, couleurs de sommet) et la peinture.
pub type MateriauPlanPeint = ExtendedMaterial<StandardMaterial, ExtensionPlanPeint>;

/// Uniformes de l'extension du Plan (même ordre que dans `plan_peint.wesl`).
#[derive(ShaderType, Reflect, Debug, Clone, Copy, PartialEq, Default)]
pub struct UniformesPlanPeint {
    /// Comme [`UniformesSol::peinture`].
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
}

#[derive(Resource, Default)]
struct TuilesSol {
    tuiles: HashMap<(usize, usize), TuileSol>,
    /// Version de la peinture affichée, révision du manifeste et résolution du terrain.
    vu: Option<(u64, u64, u64)>,
    generation: u64,
    routes_vues: Option<(u64, u64, u64)>,
    routes_tuiles: HashSet<(usize, usize)>,
    dessin: mcf_carte::routes_peintes::DessinRoutes,
    index_routes: std::collections::BTreeMap<(usize, usize), Vec<usize>>,
}

/// Ce qu'un morceau de terrain affiche : son matériau d'origine et la génération de peinture posée.
#[derive(Component)]
struct SolDuMorceau {
    base_3d: Option<Handle<MateriauMeteo>>,
    base_plan: Option<Handle<StandardMaterial>>,
    applique: Option<u64>,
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
    textures.sources = Surface::TOUTES
        .iter()
        .map(|s| {
            let d = format!("textures/sol/{}", s.cle());
            [
                image(format!("{d}/diff.png"), true),
                image(format!("{d}/nor_gl.png"), false),
                image(format!("{d}/arm.png"), false),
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
        match tableau(&couches, carte == 0) {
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

/// Tableau de textures (couches de même taille, RGBA 8 bits), mipmaps comprises.
fn tableau(couches: &[&Image], srgb: bool) -> Result<Image, String> {
    let premiere = couches.first().ok_or("aucune couche")?;
    let (l, h) = (premiere.width(), premiere.height());
    let format = if srgb {
        TextureFormat::Rgba8UnormSrgb
    } else {
        TextureFormat::Rgba8Unorm
    };
    let mut donnees = Vec::new();
    let mut niveaux = 1;
    for c in couches {
        if c.width() != l || c.height() != h || c.texture_descriptor.format != format {
            return Err(format!(
                "couches de tailles ou formats différents ({}×{} {:?})",
                c.width(),
                c.height(),
                c.texture_descriptor.format
            ));
        }
        let data = c.data.as_ref().ok_or("image sans données")?;
        let (chaine, n) = super::textures::mipmaps(data, l, h, srgb).ok_or("taille incohérente")?;
        donnees.extend_from_slice(&chaine);
        niveaux = n;
    }
    // `Image::new` vérifie la taille du seul niveau 0 : l'image est créée vide, puis reçoit la chaîne complète.
    let mut image = Image::new_uninit(
        Extent3d {
            width: l,
            height: h,
            depth_or_array_layers: couches.len() as u32,
        },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(donnees);
    image.texture_descriptor.mip_level_count = niveaux;
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    Ok(image)
}

/// Rectangle de texels globaux couvert par l'image d'une tuile : premier texel, largeur, hauteur (un texel de marge
/// tout autour, pour l'interpolation au bord).
fn texels_tuile(projet: &mut Projet, k: (usize, usize)) -> ((i64, i64), usize, usize) {
    let m = projet.carte.manifeste.clone();
    let t = &projet.carte.derive().terrain;
    let a = t.position(k.0, k.1);
    let b = t.position((k.0 + TUILE).min(t.nx - 1), (k.1 + TUILE).min(t.nz - 1));
    let (ta, tb) = (peinture::texel_de(&m, a), peinture::texel_de(&m, b));
    let premier = (ta.0 - 1, ta.1 - 1);
    (
        premier,
        (tb.0 - premier.0 + 2) as usize,
        (tb.1 - premier.1 + 2) as usize,
    )
}

/// Tuiles de terrain (premier échantillon) qui touchent un bloc de peinture.
fn tuiles_du_bloc(projet: &mut Projet, k: (usize, usize)) -> Vec<(usize, usize)> {
    let m = projet.carte.manifeste.clone();
    let t = &projet.carte.derive().terrain;
    if t.nx < 2 || t.nz < 2 {
        return Vec::new();
    }
    let a = peinture::position_texel(
        &m,
        (
            (k.0 * peinture::COTE_BLOC) as i64,
            (k.1 * peinture::COTE_BLOC) as i64,
        ),
    );
    let cote_tuile = TUILE as f64 * t.resolution;
    // Une marge d'un texel : l'image d'une tuile déborde d'un texel sur ses voisines.
    let marge = peinture::RESOLUTION_M;
    let i =
        |v: f64, o: f64, n: usize| (((v - o) / cote_tuile).floor().max(0.0) as usize).min((n - 2) / TUILE);
    let (i0, i1) = (
        i(a[0] - marge, t.origine[0], t.nx),
        i(a[0] + peinture::COTE_BLOC_M + marge, t.origine[0], t.nx),
    );
    let (j0, j1) = (
        i(a[1] - marge, t.origine[1], t.nz),
        i(a[1] + peinture::COTE_BLOC_M + marge, t.origine[1], t.nz),
    );
    (j0..=j1)
        .flat_map(|j| (i0..=i1).map(move |i| (i * TUILE, j * TUILE)))
        .collect()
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
    let mut a_refaire: HashSet<(usize, usize)> = match etat.vu {
        Some((v, m, r)) if m == manifeste && r == resolution => {
            if v == version && !routes_change {
                return;
            }
            let blocs: Vec<_> = projet.carte.peinture.blocs_changes_depuis(v).collect();
            blocs
                .into_iter()
                .flat_map(|b| tuiles_du_bloc(&mut projet, b))
                .collect()
        }
        _ => {
            let anciens: Vec<_> = etat.tuiles.keys().copied().collect();
            let blocs: Vec<_> = projet.carte.peinture.blocs().map(|(k, _)| *k).collect();
            anciens
                .into_iter()
                .chain(blocs.into_iter().flat_map(|b| tuiles_du_bloc(&mut projet, b)))
                .collect()
        }
    };
    let terrain = &projet.carte.derive().terrain;
    let origine = terrain.origine;
    let cote = TUILE as f64 * terrain.resolution;
    let dimensions = ((terrain.nx - 1).div_ceil(TUILE), (terrain.nz - 1).div_ceil(TUILE));
    if routes_change {
        a_refaire.extend(etat.routes_tuiles.iter().copied());
        let geo = projet.carte.derive().geo.clone();
        etat.dessin = mcf_carte::routes_peintes::DessinRoutes::construire(
            &projet.carte.reseau,
            &geo,
            &projet.carte.manifeste.profils,
        );
        etat.index_routes = etat
            .dessin
            .tuiles(origine, cote, dimensions)
            .into_iter()
            .map(|((x, z), ids)| ((x * TUILE, z * TUILE), ids))
            .collect();
        etat.routes_tuiles = etat.index_routes.keys().copied().collect();
        a_refaire.extend(etat.routes_tuiles.iter().copied());
        etat.routes_vues = Some(revision_routes);
    }
    etat.vu = Some((version, manifeste, resolution));
    for k in a_refaire {
        let (premier, mut l, mut h) = texels_tuile(&mut projet, k);
        let mut texels = vec![[0u8; 2]; l * h];
        projet.carte.peinture.remplir(premier, l, h, &mut texels);
        let peint = texels.iter().any(|t| t[1] != 0);
        let ids = etat.index_routes.get(&k);
        if !peint && ids.is_none() {
            etat.tuiles.remove(&k);
            continue;
        }
        let coin = peinture::position_texel(&projet.carte.manifeste, premier);
        let placement = if peint {
            Vec4::new(
                coin[0] as f32,
                coin[1] as f32,
                (1.0 / peinture::RESOLUTION_M) as f32,
                1.0,
            )
        } else {
            l = 1;
            h = 1;
            texels = vec![[0, 0]];
            Vec4::ZERO
        };
        let coin_routes = [
            origine[0] + k.0 as f64 / TUILE as f64 * cote,
            origine[1] + k.1 as f64 / TUILE as f64 * cote,
        ];
        let (routes, routes_zone) = if !routes_change && etat.tuiles.contains_key(&k) {
            let t = &etat.tuiles[&k];
            (t.routes.clone(), t.routes_zone)
        } else if let Some(ids) = ids {
            match super::routes_peintes::tampon(&etat.dessin, ids, coin_routes, cote) {
                Ok(data) => (
                    tampons.add(ShaderBuffer::from(data)),
                    Vec4::new(
                        coin_routes[0] as f32,
                        coin_routes[1] as f32,
                        (cote / super::routes_peintes::CELLULES as f64) as f32,
                        super::routes_peintes::CELLULES as f32,
                    ),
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
        let donnees = texels.as_flattened().to_vec();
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
            if let Some(mut m) = t.mat_3d.as_ref().and_then(|h| mats_3d.get_mut(h)) {
                m.extension.sol = uniformes_sol(placement);
                m.extension.routes = t.routes.clone();
                m.extension.routes_zone = routes_zone;
            }
            if let Some(mut m) = t.mat_plan.as_ref().and_then(|h| mats_plan.get_mut(h)) {
                m.extension.uniformes = uniformes_plan(placement);
                m.extension.routes = t.routes.clone();
                m.extension.routes_zone = routes_zone;
            }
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
                },
            );
        }
    }
}

/// Uniformes des couches (répétition, porosité, relief, absence de motif).
fn uniformes_sol(placement: Vec4) -> UniformesSol {
    let mut u = UniformesSol {
        peinture: placement,
        ..default()
    };
    for (i, s) in Surface::TOUTES
        .into_iter()
        .enumerate()
        .take(COUCHES_SOL.min(NB_SURFACES))
    {
        let (repetition, porosite, relief, sans_motif) = reglage(s);
        u.couches[i] = Vec4::new(
            1.0 / repetition,
            porosite,
            relief,
            f32::from(u8::from(sans_motif)),
        );
    }
    u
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
                                    uniformes: uniformes_plan(t.placement),
                                    carte_peinture: t.image.clone(),
                                    routes: t.routes.clone(),
                                    routes_zone: t.routes_zone,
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
                    m.extension.sol = uniformes_sol(t.placement);
                    m.extension.routes = t.routes.clone();
                    m.extension.routes_zone = t.routes_zone;
                    let h = mats_3d.add(m);
                    t.mat_3d = Some(h.clone());
                    h
                }
            },
            None => base.clone(),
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
