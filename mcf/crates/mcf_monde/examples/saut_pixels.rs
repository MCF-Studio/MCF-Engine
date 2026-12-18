//! Mesure du saut des sommets loin de l'origine du monde (étape 0 de `docs/origine-rendu.md`, [bevy-patch] R4).
//!
//! La même scène, posée RELATIVEMENT à une origine `MCF_ORIGINE=x,z` (0,0 par défaut), est vue par une caméra qui
//! tourne de 0,2° par image. Une capture par image dans `MCF_DOSSIER` (`f000.png`, `f001.png`…). Deux lancers, à
//! l'origine puis loin (ex. `MCF_ORIGINE=-11110,8349`), donnent deux suites d'images qui doivent être identiques :
//! l'écart du centre du repère blanc (carré éteint à 3 m, seuls pixels presque blancs de l'image) d'une suite à
//! l'autre = le saut dû à la précision `f32`. Le reste de la scène sert aux contrôles : cube et sol avec passe de
//! profondeur (`DepthPrepass` : trou de profondeur = pixels du fond ou scintillement), ombres d'une lumière ponctuelle
//! et d'un spot (vues en perspective, chemin modifié par le patch).
//!
//! `cargo run -p mcf_monde --features rendu --example saut_pixels`
//! - `MCF_ORIGINE=x,z` : origine de la scène (m).
//! - `MCF_DOSSIER=chemin` : dossier des captures (obligatoire pour capturer).
//! - `MCF_DISTANCE=m` : distance du repère blanc devant la caméra (m), 3 par défaut.
//! - `MCF_LOD=1` : carré vert à mi-fondu sur fond bleu et ombre du cube. La caméra du plan est à 5 km.
//!   Avec 2, elle est à l'origine (témoin). Avec 3, le cube ne projette plus d'ombre.
//! - `MCF_ATTENTE=n` : images d'attente avant la mesure (pipelines prêts), 600 par défaut.
//! - `MCF_IMAGES=n` : images mesurées, 60 par défaut.
//! - `MCF_CHARGE=n` : coût : n × n sphères fines (≈ 20 000 sommets chacune) devant la caméra, sans capture ; le temps
//!   moyen d'une image (ms) est écrit sur la sortie standard après la mesure.

use std::time::Instant;

use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::PresentMode;

/// Rotation de la caméra par image (degrés).
const PAS_DEG: f32 = 0.2;

#[derive(Resource)]
struct Mesure {
    origine: Vec3,
    dossier: Option<String>,
    attente: u32,
    images: u32,
    charge: bool,
    image: u32,
    debut: Option<Instant>,
}

#[derive(Component)]
struct CameraMesure;

fn variable<T: std::str::FromStr>(nom: &str, defaut: T) -> T {
    std::env::var(nom)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(defaut)
}

fn main() {
    let origine = std::env::var("MCF_ORIGINE")
        .ok()
        .and_then(|v| {
            let (x, z) = v.split_once(',')?;
            Some(Vec3::new(x.trim().parse().ok()?, 0.0, z.trim().parse().ok()?))
        })
        .unwrap_or(Vec3::ZERO);
    let charge: u32 = variable("MCF_CHARGE", 0);
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "saut_pixels".into(),
                resolution: (1280, 720).into(),
                present_mode: PresentMode::AutoNoVsync,
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::BLACK))
        .insert_resource(GlobalAmbientLight::NONE)
        .insert_resource(Mesure {
            origine,
            dossier: std::env::var("MCF_DOSSIER").ok(),
            attente: variable("MCF_ATTENTE", 600),
            images: variable("MCF_IMAGES", 60),
            charge: charge > 0,
            image: 0,
            debut: None,
        })
        .insert_resource(Charge(charge))
        .add_systems(Startup, scene)
        .add_systems(Update, tourner)
        .run();
}

#[derive(Resource)]
struct Charge(u32);

fn scene(
    mut commandes: Commands,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    mesure: Res<Mesure>,
    charge: Res<Charge>,
) {
    let o = mesure.origine;
    // Repère blanc, éteint (couleur exacte), à `MCF_DISTANCE` m devant la caméra (3 par défaut ; la caméra est à
    // 1,6 m de haut). Côté = distance / 30 : même taille à l'écran quelle que soit la distance.
    let distance: f32 = variable("MCF_DISTANCE", 3.0);
    commandes.spawn((
        Mesh3d(maillages.add(Rectangle::new(distance / 30.0, distance / 30.0))),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            ..default()
        })),
        Transform::from_translation(o + Vec3::new(0.0, 1.6, -distance)),
    ));
    // Contrôles : sol, cube, colonne (ombres), éclairés en couleurs sombres (jamais blancs).
    let gris = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.25, 0.3, 0.45),
        perceptual_roughness: 0.9,
        ..default()
    });
    commandes.spawn((
        Mesh3d(maillages.add(Plane3d::default().mesh().size(40.0, 40.0))),
        MeshMaterial3d(gris.clone()),
        Transform::from_translation(o),
    ));
    let rouge = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.5, 0.15, 0.1),
        perceptual_roughness: 0.8,
        ..default()
    });
    let lod = variable("MCF_LOD", 0_u32);
    let mut cube = commandes.spawn((
        Mesh3d(maillages.add(Cuboid::new(1.0, 1.0, 1.0))),
        MeshMaterial3d(rouge.clone()),
        Transform::from_translation(o + Vec3::new(-1.4, 0.5, -3.5)),
    ));
    if lod != 0 {
        use bevy::camera::{ShadowLodOrigin, visibility::VisibilityRange};
        cube.insert(VisibilityRange {
            start_margin: 0.0..0.0,
            end_margin: 20.0..25.0,
            use_aabb: false,
        });
        if lod == 3 {
            cube.insert(bevy::light::NotShadowCaster);
        }
        commandes.spawn((
            Camera2d,
            Camera {
                order: -1,
                ..default()
            },
            ShadowLodOrigin,
            Transform::from_translation(o + Vec3::X * if lod == 2 { 0.0 } else { 5000.0 }),
        ));
        commandes.spawn((
            DirectionalLight {
                illuminance: 5000.,
                shadow_maps_enabled: true,
                ..default()
            },
            Transform::default().looking_to(Vec3::new(1., -1., 0.25), Vec3::Y),
        ));
        for (z, couleur) in [(-5., Color::srgb(0., 0., 1.)), (-4., Color::srgb(0., 1., 0.))] {
            let mut panneau = commandes.spawn((
                Mesh3d(maillages.add(Rectangle::new(1.5, 1.5))),
                MeshMaterial3d(materiaux.add(StandardMaterial {
                    base_color: couleur,
                    unlit: true,
                    ..default()
                })),
                Transform::from_translation(o + Vec3::new(0., 1.6, z)),
                bevy::light::NotShadowCaster,
            ));
            if z == -4. {
                panneau.insert(VisibilityRange {
                    start_margin: 0.0..0.0,
                    end_margin: 3.0..5.0,
                    use_aabb: false,
                });
            }
        }
    }
    commandes.spawn((
        Mesh3d(maillages.add(Cylinder::new(0.15, 2.0))),
        MeshMaterial3d(rouge),
        Transform::from_translation(o + Vec3::new(1.2, 1.0, -4.0)),
    ));
    if lod == 0 {
        commandes.spawn((
            PointLight {
                intensity: 60_000.0,
                range: 30.0,
                shadow_maps_enabled: true,
                ..default()
            },
            Transform::from_translation(o + Vec3::new(0.5, 3.0, -1.5)),
        ));
        commandes.spawn((
            SpotLight {
                intensity: 200_000.0,
                range: 30.0,
                outer_angle: 0.6,
                inner_angle: 0.4,
                shadow_maps_enabled: true,
                ..default()
            },
            Transform::from_translation(o + Vec3::new(-3.0, 4.0, -1.0))
                .looking_at(o + Vec3::new(-1.4, 0.0, -3.5), Vec3::Y),
        ));
    }
    // Coût : sphères fines devant la caméra (sommets transformés par le shader modifié).
    if charge.0 > 0 {
        let sphere = maillages.add(Sphere::new(0.2).mesh().uv(140, 70));
        let n = charge.0 as i32;
        for i in 0..n {
            for j in 0..n {
                let x = (i - n / 2) as f32 * 0.5;
                let y = 0.4 + j as f32 * 0.5;
                commandes.spawn((
                    Mesh3d(sphere.clone()),
                    MeshMaterial3d(gris.clone()),
                    Transform::from_translation(o + Vec3::new(x, y, -8.0)),
                ));
            }
        }
    }
    commandes.spawn((
        Camera3d::default(),
        Msaa::Off,
        DepthPrepass,
        Transform::from_translation(o + Vec3::new(0.0, 1.6, 0.0)),
        CameraMesure,
    ));
}

/// Lacet de la caméra pour l'image `k` de la mesure : de −6° à +6° pour 60 images (repère toujours visible).
fn lacet(k: u32, images: u32) -> f32 {
    (k as f32 - images as f32 * 0.5) * PAS_DEG
}

fn tourner(
    mut commandes: Commands,
    mut mesure: ResMut<Mesure>,
    mut cameras: Query<&mut Transform, With<CameraMesure>>,
    mut sortie: MessageWriter<AppExit>,
) {
    mesure.image += 1;
    let Some(k) = mesure.image.checked_sub(mesure.attente) else {
        // Attente : la caméra tourne déjà (mêmes pipelines), à l'angle de la 1re image.
        for mut t in &mut cameras {
            t.rotation = Quat::from_rotation_y(lacet(0, mesure.images).to_radians());
        }
        return;
    };
    if k == 0 {
        mesure.debut = Some(Instant::now());
    }
    if k < mesure.images {
        for mut t in &mut cameras {
            t.rotation = Quat::from_rotation_y(lacet(k, mesure.images).to_radians());
        }
        if !mesure.charge
            && let Some(dossier) = &mesure.dossier
        {
            commandes
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(format!("{dossier}/f{k:03}.png")));
        }
    } else if k == mesure.images {
        if let Some(debut) = mesure.debut {
            println!(
                "temps moyen d'une image : {:.3} ms ({} images, origine {})",
                debut.elapsed().as_secs_f64() * 1000.0 / f64::from(mesure.images),
                mesure.images,
                mesure.origine
            );
        }
    } else if k >= mesure.images + 30 {
        sortie.write(AppExit::Success);
    }
}
