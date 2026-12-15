//! Ambiance marine locale : lumière filtrée, brume, herbiers et petits bancs de poissons.
//! Contenu déterministe dérivé du relief, limité au voisinage de l'œil ; aucun objet ajouté à la carte.

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::RenderLayers,
    mesh::{Indices, PrimitiveTopology},
    post_process::bloom::Bloom,
    prelude::*,
};

use bevy::math::ops;

use super::{COUCHE_3D, Projet, affichage::Affichage};

#[derive(Component)]
struct VieMarine;

#[derive(Component)]
struct Poisson {
    centre: Vec3,
    phase: f32,
}

#[derive(Component)]
struct Algue {
    phase: f32,
    cap: f32,
}

#[derive(Component)]
struct SousMarin {
    brouillard: Option<DistanceFog>,
    bloom: Option<Bloom>,
    /// La caméra avait le halo du soleil (`mcf_ambiance::soleil::HaloSoleil`, qui règle son `Bloom`) : retiré sous
    /// l'eau, rendu à la sortie.
    halo: bool,
    profondeur: i32,
}

#[derive(Resource, Default)]
struct Modeles {
    poisson: Handle<Mesh>,
    herbe: Handle<Mesh>,
    oeil: Handle<Mesh>,
    argent: Handle<StandardMaterial>,
    vert: Handle<StandardMaterial>,
    noir: Handle<StandardMaterial>,
}

pub struct FondsMarinsPlugin;

impl Plugin for FondsMarinsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Modeles>()
            .add_systems(
                OnEnter(crate::moteur::Module::Carte),
                preparer.in_set(crate::moteur::Preparation::Principale),
            )
            .add_systems(Update, (peupler, animer).chain().in_set(crate::moteur::CARTE))
            .add_systems(
                PostUpdate,
                ambiance
                    .after(TransformSystems::Propagate)
                    .in_set(crate::moteur::CARTE),
            );
    }
}

fn maillage(positions: Vec<[f32; 3]>, indices: Vec<u32>, couleurs: Option<Vec<[f32; 4]>>) -> Mesh {
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_indices(Indices::U32(indices));
    if let Some(c) = couleurs {
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, c);
    }
    m.compute_normals();
    m
}

fn poisson() -> Mesh {
    let mut p = Vec::new();
    let mut ind = Vec::new();
    for (z, r) in [
        (-0.34, 0.015),
        (-0.25, 0.055),
        (-0.1, 0.12),
        (0.06, 0.14),
        (0.22, 0.08),
        (0.33, 0.008),
    ] {
        for k in 0..12 {
            let a = k as f32 * std::f32::consts::TAU / 12.0;
            p.push([ops::cos(a) * r * 0.48, ops::sin(a) * r, z]);
        }
    }
    for j in 0..5 {
        for k in 0..12 {
            let a = j * 12 + k;
            let b = j * 12 + (k + 1) % 12;
            ind.extend([a, b, a + 12, b, b + 12, a + 12]);
        }
    }
    for tri in [
        [[0.0, 0.0, -0.30], [0.0, 0.16, -0.53], [0.0, -0.16, -0.53]],
        [[0.0, 0.10, -0.1], [0.0, 0.23, -0.08], [0.0, 0.11, 0.18]],
        [[0.0, -0.10, -0.1], [0.0, -0.19, -0.16], [0.0, -0.09, 0.10]],
    ] {
        let a = p.len() as u32;
        p.extend(tri);
        ind.extend([a, a + 1, a + 2]);
    }
    maillage(p, ind, None)
}

fn herbier() -> Mesh {
    let mut p = Vec::new();
    let mut ind = Vec::new();
    let mut couleurs = Vec::new();
    for feuille in 0..14 {
        let angle = feuille as f32 * 2.4;
        let hauteur = 0.6 + (feuille % 5) as f32 * 0.13;
        let base = p.len() as u32;
        for j in 0..=6 {
            let t = j as f32 / 6.0;
            let largeur = 0.035 * (1.0 - t).max(0.06);
            let centre = Vec3::new(
                ops::cos(angle) * (0.1 + t * t * 0.35),
                t * hauteur,
                ops::sin(angle) * (0.1 + t * t * 0.35),
            );
            let cote = Vec3::new(-ops::sin(angle), 0.0, ops::cos(angle)) * largeur;
            for v in [centre - cote, centre + cote] {
                p.push(v.to_array());
                couleurs.push(
                    Color::srgb(0.10 + t * 0.12, 0.25 + t * 0.16, 0.08 + t * 0.04)
                        .to_linear()
                        .to_f32_array(),
                );
            }
            if j < 6 {
                let a = base + j * 2;
                ind.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
            }
        }
    }
    maillage(p, ind, Some(couleurs))
}

fn preparer(
    mut modeles: ResMut<Modeles>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
) {
    modeles.poisson = meshes.add(poisson());
    modeles.herbe = meshes.add(herbier());
    modeles.oeil = meshes.add(Sphere::new(0.017).mesh().uv(8, 6));
    modeles.argent = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.48, 0.60, 0.64),
        metallic: 0.35,
        perceptual_roughness: 0.3,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    modeles.vert = materiaux.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.92,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    modeles.noir = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.008, 0.012, 0.014),
        perceptual_roughness: 0.2,
        ..default()
    });
}

fn bruit(x: i32, z: i32, k: u64, graine: u64) -> f32 {
    let mut n = (x as u64).wrapping_mul(0x9e3779b97f4a7c15)
        ^ (z as u64).wrapping_mul(0xbf58476d1ce4e5b9)
        ^ k.wrapping_mul(0x94d049bb133111eb)
        ^ graine;
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    n ^= n >> 27;
    (n >> 40) as f32 / (1u32 << 24) as f32
}

/// Côté d'une cellule de vie marine (m).
const COTE_CELLULE_M: f32 = 32.0;
/// Demi-côté de la fenêtre autour de l'œil (cellules).
const RAYON_FENETRE: i32 = 2;
/// Part des herbiers qui portent un banc de poissons.
const PART_BANCS: f32 = 0.125;

/// Herbiers d'une cellule : position, cap, banc de poissons. Le banc dépend de la cellule et de l'herbier seulement
/// (pas du rang dans la fenêtre) : un poisson ne change pas d'herbier quand l'œil change de cellule (pop-in, N4).
fn positions_cellule(
    terrain: &mcf_carte::Relief,
    niveau: f64,
    graine: u64,
    (x, z): (i32, i32),
) -> Vec<(Vec3, f32, bool)> {
    let mut r = Vec::new();
    let cote = f64::from(COTE_CELLULE_M);
    let max = terrain.position(terrain.nx - 1, terrain.nz - 1);
    for k in 0..6 {
        let p = [
            (x as f64 + f64::from(bruit(x, z, k * 2, graine))) * cote,
            (z as f64 + f64::from(bruit(x, z, k * 2 + 1, graine))) * cote,
        ];
        if p[0] < terrain.origine[0] || p[1] < terrain.origine[1] || p[0] > max[0] || p[1] > max[1] {
            continue;
        }
        let h = terrain.hauteur(p);
        if !(1.5..=35.0).contains(&(niveau - h)) {
            continue;
        }
        r.push((
            Vec3::new(p[0] as f32, h as f32 + 0.02, p[1] as f32),
            bruit(x, z, k + 100, graine) * std::f32::consts::TAU,
            bruit(x, z, k + 200, graine) < PART_BANCS,
        ));
    }
    r
}

/// Cellules de la fenêtre autour de la cellule de l'œil.
fn fenetre(centre: (i32, i32)) -> impl Iterator<Item = (i32, i32)> {
    (centre.1 - RAYON_FENETRE..=centre.1 + RAYON_FENETRE)
        .flat_map(move |z| (centre.0 - RAYON_FENETRE..=centre.0 + RAYON_FENETRE).map(move |x| (x, z)))
}

/// Herbiers de la fenêtre (essais).
#[cfg(test)]
fn positions(
    terrain: &mcf_carte::Relief,
    niveau: f64,
    graine: u64,
    centre: (i32, i32),
) -> Vec<(Vec3, f32, bool)> {
    fenetre(centre)
        .flat_map(|c| positions_cellule(terrain, niveau, graine, c))
        .collect()
}

/// Entités de vie marine posées, par cellule, et clé du contenu (graine, terrain, actif).
#[derive(Default)]
struct Peuple {
    cle: Option<(u64, u64, bool)>,
    cellules: std::collections::HashMap<(i32, i32), Vec<Entity>>,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn peupler(
    mut commands: Commands,
    affichage: Res<Affichage>,
    mut projet: ResMut<Projet>,
    modeles: Res<Modeles>,
    cameras: Query<&GlobalTransform, (With<mcf_meteo::CameraMeteo>, With<super::camera::Vue>)>,
    mut peuple: Local<Peuple>,
    mut precedent: Local<Option<(i32, i32)>>,
) {
    let Some(oeil) = cameras.iter().next().map(GlobalTransform::translation) else {
        return;
    };
    let niveau = projet.carte.manifeste.niveau_eau_m;
    let actif = affichage.vie_marine && niveau.is_some_and(|n| oeil.y < n as f32 + 80.0);
    let cle = (
        projet.carte.manifeste.graine ^ projet.carte.revisions.manifeste,
        projet.carte.version_terrain(),
        actif,
    );
    let centre = (
        (oeil.x / COTE_CELLULE_M).floor() as i32,
        (oeil.z / COTE_CELLULE_M).floor() as i32,
    );
    // Contenu changé (graine, relief, affichage) : tout est refait. Sinon, seules les cellules qui entrent dans la
    // fenêtre ou en sortent changent : rien ne disparaît devant la caméra.
    if peuple.cle != Some(cle) {
        peuple.cle = Some(cle);
        *precedent = None;
        for (_, es) in peuple.cellules.drain() {
            for e in es {
                commands.entity(e).despawn();
            }
        }
    }
    if *precedent == Some(centre) {
        return;
    }
    *precedent = Some(centre);
    debug!(
        "Biotope marin : œil {oeil:?}, actif={actif}, mer={niveau:?}, maillage={:?}",
        modeles.herbe.id()
    );
    if !actif {
        return;
    }
    let voulues: std::collections::HashSet<(i32, i32)> = fenetre(centre).collect();
    peuple.cellules.retain(|c, es| {
        let garder = voulues.contains(c);
        if !garder {
            for e in es.drain(..) {
                commands.entity(e).despawn();
            }
        }
        garder
    });
    let niveau = niveau.expect("niveau testé");
    let graine = projet.carte.manifeste.graine;
    let terrain = &projet.carte.derive().terrain;
    for c in voulues {
        if peuple.cellules.contains_key(&c) {
            continue;
        }
        let entites = peupler_cellule(&mut commands, &modeles, terrain, niveau, graine, c);
        peuple.cellules.insert(c, entites);
    }
}

/// Pose les herbiers et les bancs d'une cellule ; rend les entités racines.
fn peupler_cellule(
    commands: &mut Commands,
    modeles: &Modeles,
    terrain: &mcf_carte::Relief,
    niveau: f64,
    graine: u64,
    cellule: (i32, i32),
) -> Vec<Entity> {
    let mut entites = Vec::new();
    for (p, phase, banc) in positions_cellule(terrain, niveau, graine, cellule) {
        entites.push(
            commands
                .spawn((
                    VieMarine,
                    Algue { phase, cap: phase },
                    Mesh3d(modeles.herbe.clone()),
                    MeshMaterial3d(modeles.vert.clone()),
                    Transform::from_translation(p).with_rotation(Quat::from_rotation_y(phase)),
                    RenderLayers::layer(COUCHE_3D),
                ))
                .id(),
        );
        if !banc || f64::from(p.y) > niveau - 3.0 {
            continue;
        }
        for k in 0..4 {
            let position = (p + Vec3::new(k as f32 * 0.5, 2.0, k as f32 * 0.7))
                .with_y((p.y + 2.0).min(niveau as f32 - 0.8));
            let poisson = commands
                .spawn((
                    VieMarine,
                    Poisson {
                        centre: position,
                        phase: phase + k as f32 * 0.3,
                    },
                    Mesh3d(modeles.poisson.clone()),
                    MeshMaterial3d(modeles.argent.clone()),
                    Transform::from_translation(position).with_scale(Vec3::splat(0.75 + k as f32 * 0.12)),
                    RenderLayers::layer(COUCHE_3D),
                ))
                .with_children(|c| {
                    for cote in [-1.0, 1.0] {
                        c.spawn((
                            Mesh3d(modeles.oeil.clone()),
                            MeshMaterial3d(modeles.noir.clone()),
                            Transform::from_xyz(cote * 0.042, 0.032, 0.21),
                            RenderLayers::layer(COUCHE_3D),
                        ));
                    }
                })
                .id();
            entites.push(poisson);
        }
    }
    entites
}

fn animer(
    temps: Res<Time>,
    mut projet: ResMut<Projet>,
    mut plantes: Query<(&Algue, &mut Transform), Without<Poisson>>,
    mut poissons: Query<(&Poisson, &mut Transform, &mut Visibility), Without<Algue>>,
) {
    let t = temps.elapsed_secs();
    for (a, mut tr) in &mut plantes {
        tr.rotation = Quat::from_euler(
            EulerRot::YXZ,
            a.cap,
            ops::sin(t * 0.7 + a.phase) * 0.06,
            ops::cos(t * 0.6 + a.phase) * 0.04,
        );
    }
    if poissons.is_empty() {
        return;
    }
    let Some(niveau) = projet.carte.manifeste.niveau_eau_m else {
        return;
    };
    let terrain = &projet.carte.derive().terrain;
    for (p, mut tr, mut vis) in &mut poissons {
        let a = t * 0.15 + p.phase;
        let mut point = p.centre
            + Vec3::new(
                ops::sin(a) * 3.5,
                ops::sin(t * 0.8 + p.phase) * 0.2,
                ops::cos(a) * 3.5,
            );
        let fond = terrain.hauteur([f64::from(point.x), f64::from(point.z)]) as f32;
        if fond > niveau as f32 - 1.0 {
            *vis = Visibility::Hidden;
            continue;
        }
        *vis = Visibility::Inherited;
        point.y = point.y.max(fond + 0.5).min(niveau as f32 - 0.5);
        tr.translation = point;
        tr.rotation =
            Quat::from_rotation_y(a + std::f32::consts::FRAC_PI_2 + ops::sin(t * 5.0 + p.phase) * 0.05);
    }
}

#[allow(clippy::type_complexity)]
fn ambiance(
    mut commands: Commands,
    projet: Res<Projet>,
    cameras: Query<
        (
            Entity,
            &GlobalTransform,
            Option<&DistanceFog>,
            Option<&Bloom>,
            Option<&SousMarin>,
            Has<mcf_ambiance::soleil::HaloSoleil>,
        ),
        (With<mcf_meteo::CameraMeteo>, With<super::camera::Vue>),
    >,
) {
    for (e, tr, fog, bloom, ancien, halo) in &cameras {
        let mut profondeur = projet
            .carte
            .manifeste
            .niveau_eau_m
            .map_or(-1.0, |n| n as f32 - tr.translation().y);
        let p = tr.translation();
        if projet
            .carte
            .manifeste
            .niveau_eau_m
            .is_some_and(|n| projet.carte.relief.hauteur([f64::from(p.x), f64::from(p.z)]) > n)
        {
            // Une galerie sèche sous une colline n'est pas immergée simplement parce qu'elle est sous le niveau marin.
            profondeur = -1.0;
        }
        if profondeur > 0.15 {
            let pas = (profondeur * 4.0) as i32;
            if ancien.is_some_and(|a| a.profondeur == pas) {
                continue;
            }
            debug!(
                "Caméra immergée : {:.2} m, position {:?}",
                profondeur,
                tr.translation()
            );
            let sauvegarde = SousMarin {
                brouillard: ancien.map_or_else(|| fog.cloned(), |a| a.brouillard.clone()),
                bloom: ancien.map_or_else(|| bloom.cloned(), |a| a.bloom.clone()),
                halo: ancien.map_or(halo, |a| a.halo),
                profondeur: pas,
            };
            let facteur = ops::exp(-profondeur * 0.025).max(0.2);
            commands
                .entity(e)
                .remove::<mcf_ambiance::soleil::HaloSoleil>()
                .insert((
                    sauvegarde,
                    DistanceFog {
                        color: Color::srgb(0.025 * facteur, 0.22 * facteur, 0.24 * facteur),
                        falloff: FogFalloff::Exponential { density: 0.045 },
                        ..default()
                    },
                    Bloom {
                        intensity: 0.08,
                        ..Bloom::NATURAL
                    },
                ));
        } else if let Some(a) = ancien {
            let mut ec = commands.entity(e);
            ec.remove::<SousMarin>();
            if let Some(f) = &a.brouillard {
                ec.insert(f.clone());
            } else {
                ec.remove::<DistanceFog>();
            }
            if let Some(b) = &a.bloom {
                ec.insert(b.clone());
            } else {
                ec.remove::<Bloom>();
            }
            if a.halo {
                ec.insert(mcf_ambiance::soleil::HaloSoleil);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flore_sous_l_eau_et_repartition_reproductible() {
        let m = mcf_carte::Manifeste::nouveau("marin", 256.0);
        let mut t = mcf_carte::Relief::plat(&m, -8.0);
        for z in 0..t.nz {
            for x in 0..t.nx {
                if t.position(x, z)[0] > 0.0 {
                    t.h[z * t.nx + x] = 4.0;
                }
            }
        }
        let a = positions(&t, 0.0, 10, (0, 0));
        assert!(!a.is_empty());
        assert_eq!(a, positions(&t, 0.0, 10, (0, 0)));
        assert!(a.iter().all(|(p, _, _)| p.x < 1.0 && p.y < 0.0));
        assert_ne!(a, positions(&t, 0.0, 11, (0, 0)));
        // Pop-in (N4) : une cellule garde ses herbiers et ses bancs quand l'œil change de cellule.
        let avant: Vec<_> = fenetre((0, 0)).collect();
        let apres: Vec<_> = fenetre((1, 0)).collect();
        let communes: Vec<_> = avant.iter().filter(|c| apres.contains(c)).collect();
        assert_eq!(communes.len(), 20);
        for &&c in &communes {
            assert_eq!(
                positions_cellule(&t, 0.0, 10, c),
                positions_cellule(&t, 0.0, 10, c)
            );
        }
        let bancs = positions(&t, 0.0, 10, (0, 0)).iter().filter(|h| h.2).count();
        assert!(bancs <= a.len());
        for m in [poisson(), herbier()] {
            assert!(m.count_vertices() > 20);
        }
    }
}
