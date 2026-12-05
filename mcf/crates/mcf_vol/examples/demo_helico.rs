//! Démo du vol en hélicoptère : Aurex H-5 Sparrow, physique de `mcf_vol`, en blocs ou avec son modèle.
//!
//! `cargo run -p mcf_vol --features rendu --example demo_helico --release [-- --modele aurex_h5_sparrow.glb]`
//!
//! Commandes : celles de `mcf_vol::entree` (clavier ou manette : Maj / Ctrl collectif, Z / S tangage, Q / D
//! roulis, A / E palonnier, Tab aide, T turbine, L phare, K feux) ; R : retour au point de départ.
//!
//! `--modele fichier.glb` : modèle de l'appareil (rotors nets / flous et feux par `mcf_vol::rendu`), fiche
//! `<modèle>.vol.json` voisine si elle existe, sinon celle du H-5. `--auto` : vol automatique (décollage,
//! stationnaire, palier, virage). `--capture fichier.png --a 12` : capture à 12 s puis quitte.
//! `MCF_HORS_ECRAN=1` : fenêtre hors de l'écran, sans prendre le focus.

use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::asset::io::{AssetSourceBuilder, file::FileAssetReader};
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::CascadeShadowConfigBuilder;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::WindowResolution;
use mcf_vol::entree::{McfVolEntreesPlugin, PiloteLocalVol};
use mcf_vol::rendu::{AppareilAuto, McfVolRenduPlugin};
use mcf_vol::{AppareilVol, CommandesVol, FeuxVol, FicheVol, McfVolPlugin, NiveauAide};

#[derive(Resource, Clone, Debug, Default)]
struct Args {
    auto: bool,
    capture: Option<String>,
    a: f32,
    modele: Option<std::path::PathBuf>,
}

impl Args {
    fn lire() -> Result<Self, String> {
        let mut a = Self { a: 12.0, ..default() };
        let mut it = std::env::args().skip(1);
        while let Some(x) = it.next() {
            match x.as_str() {
                "--auto" => a.auto = true,
                "--capture" => a.capture = Some(it.next().ok_or("valeur manquante après --capture")?),
                "--modele" => a.modele = Some(it.next().ok_or("valeur manquante après --modele")?.into()),
                "--a" => {
                    a.a = it
                        .next()
                        .ok_or("valeur manquante après --a")?
                        .parse()
                        .map_err(|e| format!("--a : {e}"))?;
                }
                autre => return Err(format!("argument inconnu : {autre}")),
            }
        }
        Ok(a)
    }
}

#[derive(Resource)]
struct FicheDemo(Arc<FicheVol>);

/// Rotor principal (+1) ou de queue (rapport de régime), tourné selon le régime simulé.
#[derive(Component)]
struct Rotor {
    rapport: f32,
    axe: Vec3,
}

#[derive(Component)]
struct Texte;

fn main() {
    let args = match Args::lire() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let hors_ecran = std::env::var_os("MCF_HORS_ECRAN").is_some();
    let fiche = match &args.modele {
        Some(m) => match mcf_vol::fiche::fiche_du_modele(m) {
            Ok(f) => f.unwrap_or_else(FicheVol::h5_sparrow),
            Err(e) => {
                eprintln!("fiche de {} : {e}", m.display());
                std::process::exit(2);
            }
        },
        None => FicheVol::h5_sparrow(),
    };
    let mut app = App::new();
    // Source `modele://` (dossier du modèle), avant `AssetPlugin`.
    if let Some(m) = &args.modele {
        let dossier = m
            .parent()
            .map_or_else(|| std::path::PathBuf::from("."), std::path::PathBuf::from);
        let dossier = std::path::absolute(&dossier).unwrap_or(dossier);
        app.register_asset_source(
            "modele",
            AssetSourceBuilder::new(move || Box::new(FileAssetReader::new(dossier.clone()))),
        );
    }
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "MCF Engine — vol en hélicoptère (H-5 Sparrow en blocs)".into(),
                resolution: WindowResolution::new(1600, 900).with_scale_factor_override(1.0),
                position: if hors_ecran {
                    WindowPosition::At(IVec2::new(-4000, 0))
                } else {
                    WindowPosition::Automatic
                },
                focused: !hors_ecran,
                ..default()
            }),
            ..default()
        }),
        McfVolPlugin,
        McfVolRenduPlugin,
        McfVolEntreesPlugin,
    ))
    .insert_resource(Time::<Fixed>::from_hz(120.0))
    .insert_resource(ClearColor(Color::srgb(0.53, 0.70, 0.88)))
    .insert_resource(FicheDemo(Arc::new(fiche)))
    .insert_resource(args)
    .add_systems(Startup, scene)
    .add_systems(Update, (piloter, tourner_rotors, camera, texte, capture))
    .run();
}

fn scene(
    mut commandes: Commands,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    fiche: Res<FicheDemo>,
    args: Res<Args>,
    assets: Res<AssetServer>,
) {
    commandes.spawn((
        DirectionalLight {
            illuminance: 12_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder {
            maximum_distance: 300.0,
            ..default()
        }
        .build(),
        Transform::from_xyz(0.4, 0.8, 0.3).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commandes.insert_resource(GlobalAmbientLight {
        brightness: 800.0,
        ..default()
    });
    commandes.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 4.0, 14.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    // Sol : damier de 10 m sur 4 km (repère de vitesse et de hauteur).
    let damier = images.add(damier());
    let mut sol = Plane3d::default().mesh().size(4000.0, 4000.0).build();
    if let Some(bevy::mesh::VertexAttributeValues::Float32x2(uv)) = sol.attribute_mut(Mesh::ATTRIBUTE_UV_0) {
        for c in uv.iter_mut() {
            c[0] *= 200.0;
            c[1] *= 200.0;
        }
    }
    commandes.spawn((
        Mesh3d(maillages.add(sol)),
        MeshMaterial3d(materiaux.add(StandardMaterial {
            base_color_texture: Some(damier),
            perceptual_roughness: 0.95,
            ..default()
        })),
    ));
    // Pylônes tous les 100 m.
    let pylone = maillages.add(Cuboid::new(2.0, 20.0, 2.0));
    let orange = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.9, 0.35, 0.05),
        ..default()
    });
    for i in -10..=10 {
        for j in -10..=10 {
            if (i + j) % 3 == 0 && (i, j) != (0, 0) {
                commandes.spawn((
                    Mesh3d(pylone.clone()),
                    MeshMaterial3d(orange.clone()),
                    Transform::from_xyz(i as f32 * 100.0, 10.0, j as f32 * 100.0),
                ));
            }
        }
    }
    let f = &fiche.0;
    // Hélicoptère avec son modèle : rotors et feux construits par `mcf_vol::rendu`.
    if let Some(m) = &args.modele {
        let fichier = m
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let e = commandes
            .spawn((
                AppareilVol::nouveau(Arc::clone(f), Vec3::ZERO, Quat::IDENTITY, false),
                AppareilAuto,
                WorldAssetRoot(
                    assets.load(GltfAssetLabel::Scene(0).from_asset(format!("modele://{fichier}"))),
                ),
                Visibility::default(),
            ))
            .id();
        if !args.auto {
            commandes.entity(e).insert(PiloteLocalVol);
        }
        texte_hud(&mut commandes);
        return;
    }
    // Hélicoptère en blocs (repère du modèle : patins à y = 0, avant = −Z).
    let caisse = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.82, 0.2),
        perceptual_roughness: 0.4,
        ..default()
    });
    let sombre = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.08, 0.08, 0.09),
        perceptual_roughness: 0.6,
        ..default()
    });
    let moyeu = Vec3::from(f.rotor.centre_m);
    let queue = Vec3::from(f.rotor_queue.centre_m);
    let r = f.rotor.rayon_m;
    let rq = f.rotor_queue.rayon_m;
    let s = f.rotor.sens.signe();
    commandes
        .spawn((
            AppareilVol::nouveau(Arc::clone(f), Vec3::ZERO, Quat::IDENTITY, false),
            Visibility::default(),
            PiloteLocalVol,
        ))
        .with_children(|h| {
            h.spawn((
                Mesh3d(maillages.add(Sphere::new(1.0))),
                MeshMaterial3d(caisse.clone()),
                Transform::from_xyz(0.0, 1.45, -0.3).with_scale(Vec3::new(0.85, 0.85, 1.5)),
            ));
            h.spawn((
                Mesh3d(maillages.add(Cuboid::new(0.25, 0.3, 4.2))),
                MeshMaterial3d(caisse.clone()),
                Transform::from_xyz(0.0, 1.75, 2.8),
            ));
            h.spawn((
                Mesh3d(maillages.add(Cuboid::new(0.08, 1.1, 0.6))),
                MeshMaterial3d(caisse.clone()),
                Transform::from_xyz(0.0, 2.0, 4.7),
            ));
            for x in [-0.95, 0.95] {
                h.spawn((
                    Mesh3d(maillages.add(Cuboid::new(0.08, 0.08, 2.5))),
                    MeshMaterial3d(sombre.clone()),
                    Transform::from_xyz(x, 0.04, -0.4),
                ));
            }
            h.spawn((
                Rotor {
                    rapport: 1.0,
                    axe: Vec3::Y * s,
                },
                Transform::from_translation(moyeu),
                Visibility::default(),
            ))
            .with_children(|rotor| {
                let pale = maillages.add(Cuboid::new(r, 0.04, 0.17));
                for i in 0..f.rotor.pales {
                    let angle = i as f32 * std::f32::consts::TAU / f.rotor.pales as f32;
                    let rot = Quat::from_rotation_y(angle);
                    rotor.spawn((
                        Mesh3d(pale.clone()),
                        MeshMaterial3d(sombre.clone()),
                        Transform::from_translation(rot * Vec3::X * (r * 0.5)).with_rotation(rot),
                    ));
                }
            });
            h.spawn((
                Rotor {
                    rapport: f.rotor_queue.rapport_regime,
                    axe: Vec3::X,
                },
                Transform::from_translation(queue),
                Visibility::default(),
            ))
            .with_children(|rotor| {
                let pale = maillages.add(Cuboid::new(0.03, 2.0 * rq, 0.1));
                rotor.spawn((Mesh3d(pale), MeshMaterial3d(sombre.clone()), Transform::default()));
            });
        });
    texte_hud(&mut commandes);
}

fn texte_hud(commandes: &mut Commands) {
    commandes.spawn((
        Texte,
        Text::new(""),
        TextFont {
            font_size: bevy::text::FontSize::Px(18.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: px(16.0),
            top: px(14.0),
            ..default()
        },
        TextShadow::default(),
    ));
}

/// Vol automatique → commandes ; R : retour au point de départ (le reste du clavier : `mcf_vol::entree`).
fn piloter(
    mut commandes: Commands,
    temps: Res<Time>,
    args: Res<Args>,
    touches: Res<ButtonInput<KeyCode>>,
    fiche: Res<FicheDemo>,
    mut appareils: Query<(
        Entity,
        &mut AppareilVol,
        &mut CommandesVol,
        &mut NiveauAide,
        &mut FeuxVol,
    )>,
) {
    let Ok((e, mut a, mut c, mut niveau, mut feux)) = appareils.single_mut() else {
        return;
    };
    if args.auto {
        let t = temps.elapsed_secs();
        c.turbine = true;
        feux.phare = t > 2.0;
        // Rotor lancé dès le départ en vol automatique (la mise en route dure 20 s).
        if t < 0.5 {
            a.0.omega_rotor = a.0.fiche.omega_nominal();
        }
        let (collectif, manche, palonnier) = match t {
            t if t < 2.0 => (0.5, Vec2::ZERO, 0.0),
            t if t < 6.0 => (1.0, Vec2::ZERO, 0.0),
            t if t < 9.0 => (0.5, Vec2::ZERO, 0.0),
            t if t < 20.0 => (0.5, Vec2::new(0.0, 0.5), 0.0),
            t if t < 30.0 => (0.5, Vec2::new(0.45, 0.4), 0.3),
            _ => (0.5, Vec2::ZERO, 0.0),
        };
        *niveau = NiveauAide::Assiste;
        c.collectif = collectif;
        c.cyclique = manche;
        c.palonnier = palonnier;
        return;
    }
    if touches.just_pressed(KeyCode::KeyR) {
        a.0 = mcf_vol::Appareil::nouveau(Arc::clone(&fiche.0), Vec3::ZERO, Quat::IDENTITY, false);
        *c = CommandesVol::default();
        commandes.entity(e).insert(PiloteLocalVol);
    }
}

fn tourner_rotors(
    temps: Res<Time>,
    appareils: Query<&AppareilVol>,
    mut rotors: Query<(&Rotor, &mut Transform)>,
) {
    let Ok(a) = appareils.single() else {
        return;
    };
    for (r, mut t) in &mut rotors {
        t.rotate_local_axis(
            Dir3::new(r.axe).unwrap_or(Dir3::Y),
            a.0.omega_rotor * r.rapport * temps.delta_secs(),
        );
    }
}

/// Caméra de poursuite : derrière et au-dessus, selon le cap.
fn camera(
    temps: Res<Time>,
    appareils: Query<&AppareilVol>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
) {
    let (Ok(a), Ok(mut t)) = (appareils.single(), cameras.single_mut()) else {
        return;
    };
    let o = a.0.origine();
    let (avant, _) = mcf_vol::aides::repere_cap(a.0.corps.rotation);
    let voulu = o - avant * 16.0 + Vec3::Y * 5.0;
    let k = (3.0 * temps.delta_secs()).min(1.0);
    t.translation = t.translation.lerp(voulu, k);
    t.look_at(o + Vec3::Y * 1.5, Vec3::Y);
}

fn texte(
    appareils: Query<(&AppareilVol, &CommandesVol, &NiveauAide)>,
    mut textes: Query<&mut Text, With<Texte>>,
) {
    let (Ok((a, c, niveau)), Ok(mut texte)) = (appareils.single(), textes.single_mut()) else {
        return;
    };
    let a = &a.0;
    let v = a.corps.vitesse;
    let m = &a.mesures;
    texte.0 = format!(
        "aide {} | hauteur {:.1} m | {:.0} km/h | vario {:+.1} m/s | rotor {:.0} % | turbine {:.0} % {} | collectif {:.2} | contacts {}\n\
         Maj/Ctrl collectif, Z/S tangage, Q/D roulis, A/E palonnier, Tab aide, T turbine, L phare, K feux, R depart",
        match *niveau {
            NiveauAide::Assiste => "assiste",
            NiveauAide::Intermediaire => "intermediaire",
            NiveauAide::Realiste => "realiste",
        },
        a.origine().y,
        Vec3::new(v.x, 0.0, v.z).length() * 3.6,
        v.y,
        a.regime_relatif() * 100.0,
        m.puissance_turbine_w / (a.fiche.turbine.puissance_max_kw * 10.0),
        if c.turbine { "" } else { "(arrêt)" },
        m.pilotage.collectif,
        m.contacts,
    );
}

fn capture(
    mut commandes: Commands,
    temps: Res<Time>,
    args: Res<Args>,
    mut fait: Local<bool>,
    mut fin: Local<Option<f32>>,
    mut sortie: MessageWriter<AppExit>,
) {
    let t = temps.elapsed_secs();
    if let Some(f) = *fin {
        if t >= f {
            sortie.write(AppExit::Success);
        }
        return;
    }
    let Some(chemin) = &args.capture else {
        return;
    };
    if !*fait && t >= args.a {
        *fait = true;
        commandes
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(chemin.clone()));
        *fin = Some(t + 1.5);
    }
}

/// Damier gris de 2 × 2 cases (répété par les UV du sol).
fn damier() -> Image {
    let n = 64;
    let mut octets = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let v = if ((x * 2 / n) + (y * 2 / n)) % 2 == 0 {
                120
            } else {
                95
            };
            octets.extend_from_slice(&[v, v + 12, v - 10, 255]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        octets,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}
