//! Démo et mesure de l'apparence (C-2026-12-18-E3).
//!
//! `cargo run -p mcf_apparence --example demo_apparence --features rendu -- --glb <chemin.glb> [options]`
//!
//! Le GLB (hors git) est lu avec `apparence.json` posé à côté. Clip joué en boucle : `walk` (sinon le premier).
//!
//! Options :
//! - `--nombre <n>` (2 par défaut). À 2 : à gauche le corps de base, à droite le même GLB avec muscle 1, gras 0,8,
//!   proportions 1 et une taille qui va de 0,92 à 1,08 puis revient (transition de 0,08 /s). Au-delà : grille de
//!   personnages aux poids et tailles variés (suite pseudo-aléatoire fixe).
//! - `--sans-apparence` : pas de composant `Apparence` (poids du fichier, taille 1) : mesure « avant ».
//! - `--figee` : LOD, apparence figée (plus de transition).
//! - `--hors-ecran` : rendu dans une image, sans fenêtre (n'apparaît pas à l'écran d'Aroun).
//! - `--mesure <nom>` : mesure `mcf_bench` (5 s de chauffe, 20 s de mesure), boucle non cadencée, puis sortie.
//!
//! Captures : `MCF_CAPTURE=<préfixe>` et `MCF_IMAGES=<n1,n2,…>` (600 par défaut) : une image `<préfixe>-<n>.png`
//! par numéro d'image, puis fermeture. Journal : chaque seconde, hauteur du pied le plus bas de chaque personnage
//! au-dessus de son origine (sol), et taille ; résumé min/max à la sortie (preuve « pieds au sol »).

use bevy::camera::RenderTarget;
use bevy::gltf::Gltf;
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::world_serialization::{WorldAssetRoot, WorldInstanceReady};
use mcf_apparence::{Apparence, DefinitionApparence, McfApparencePlugin};
use mcf_bench::{BenchCamera, BenchPlugin, BenchSettings, CameraKey, CameraPath};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Resource, Clone, Debug)]
struct Args {
    glb: PathBuf,
    nombre: usize,
    sans_apparence: bool,
    figee: bool,
    hors_ecran: bool,
    mesure: Option<String>,
}

impl Args {
    fn lire() -> Result<Self, String> {
        let mut a = Self {
            glb: std::env::var_os("MCF_APPARENCE_GLB")
                .map(PathBuf::from)
                .unwrap_or_default(),
            nombre: 2,
            sans_apparence: false,
            figee: false,
            hors_ecran: false,
            mesure: None,
        };
        let mut it = std::env::args().skip(1);
        while let Some(x) = it.next() {
            match x.as_str() {
                "--glb" => a.glb = it.next().ok_or("--glb <chemin>")?.into(),
                "--nombre" => {
                    a.nombre = it
                        .next()
                        .and_then(|v| v.parse().ok())
                        .filter(|n| (1..=400).contains(n))
                        .ok_or("--nombre <1..400>")?;
                }
                "--sans-apparence" => a.sans_apparence = true,
                "--figee" => a.figee = true,
                "--hors-ecran" => a.hors_ecran = true,
                "--mesure" => a.mesure = Some(it.next().ok_or("--mesure <nom>")?),
                autre => return Err(format!("option inconnue : {autre}")),
            }
        }
        if a.glb.as_os_str().is_empty() {
            return Err("--glb <chemin> (ou MCF_APPARENCE_GLB) obligatoire".into());
        }
        Ok(a)
    }
}

#[derive(Resource)]
struct Modele {
    gltf: Handle<Gltf>,
    definition: Arc<DefinitionApparence>,
    pret: bool,
}

/// Personnage numéro n, avec le décalage de son animation.
#[derive(Component)]
struct Perso {
    n: usize,
    decalage_anim: f32,
    pieds: Option<[Entity; 2]>,
}

#[derive(Component)]
struct ALire(Handle<AnimationGraph>, AnimationNodeIndex);

#[derive(Resource)]
struct CibleHorsEcran(Handle<Image>);

/// Hauteur min/max du pied le plus bas, par personnage, après la chauffe.
#[derive(Resource, Default)]
struct JournalPieds {
    min_max: Vec<(f32, f32)>,
    tailles: Vec<(f32, f32)>,
}

fn main() -> AppExit {
    let args = match Args::lire() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return AppExit::error();
        }
    };
    let glb = match args.glb.canonicalize() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("GLB introuvable {} : {e}", args.glb.display());
            return AppExit::error();
        }
    };
    let dossier = glb.parent().map(PathBuf::from).unwrap_or_default();
    let json = match std::fs::read(dossier.join("apparence.json")) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("apparence.json absent à côté du GLB : {e}");
            return AppExit::error();
        }
    };
    let definition = match DefinitionApparence::lire(&json) {
        Ok(d) => Arc::new(d),
        Err(e) => {
            eprintln!("{e}");
            return AppExit::error();
        }
    };
    let actifs = AssetPlugin {
        file_path: dossier.to_string_lossy().into_owned(),
        ..default()
    };
    let mut app = App::new();
    if args.hors_ecran || args.mesure.is_some() {
        app.add_plugins(
            DefaultPlugins
                .set(actifs)
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: bevy::window::ExitCondition::DontExit,
                    ..default()
                })
                .disable::<bevy::winit::WinitPlugin>(),
        )
        .add_plugins(bevy::app::ScheduleRunnerPlugin::run_loop(
            if args.mesure.is_some() {
                Duration::ZERO
            } else {
                Duration::from_secs_f64(1.0 / 60.0)
            },
        ));
    } else {
        app.add_plugins(DefaultPlugins.set(actifs));
    }
    if let Some(nom) = &args.mesure {
        let mut s = BenchSettings::new(nom)
            .note("nombre", args.nombre)
            .note("sans_apparence", args.sans_apparence)
            .note("figee", args.figee)
            .note(
                "glb",
                glb.file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            );
        s.warmup_secs = 5.0;
        s.duration_secs = 20.0;
        app.add_plugins(BenchPlugin(s));
    }
    let nom_fichier = glb
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let gltf = app.world().resource::<AssetServer>().load::<Gltf>(nom_fichier);
    app.insert_resource(Modele {
        gltf,
        definition,
        pret: false,
    })
    .insert_resource(args)
    .init_resource::<JournalPieds>()
    .insert_resource(GlobalAmbientLight {
        color: Color::WHITE,
        brightness: 400.0,
        ..default()
    })
    .add_plugins(McfApparencePlugin)
    .add_systems(Startup, decor)
    .add_systems(Update, (apparaitre, varier_taille, journal_pieds, capture));
    app.run()
}

fn decor(
    mut commandes: Commands,
    args: Res<Args>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    commandes.spawn((
        Mesh3d(maillages.add(Plane3d::default().mesh().size(200.0, 200.0))),
        MeshMaterial3d(materiaux.add(Color::srgb(0.42, 0.42, 0.4))),
    ));
    commandes.spawn((
        Transform::from_rotation(Quat::from_euler(EulerRot::YXZ, 0.6, -0.8, 0.0)),
        DirectionalLight {
            illuminance: 9000.0,
            shadow_maps_enabled: true,
            ..default()
        },
    ));
    let (position, vise) = if args.nombre <= 2 {
        (Vec3::new(0.6, 1.3, 3.6), Vec3::new(0.0, 0.95, 0.0))
    } else {
        (Vec3::new(0.0, 6.0, 14.0), Vec3::new(0.0, 0.8, -2.0))
    };
    let camera = commandes
        .spawn((
            Camera3d::default(),
            Transform::from_translation(position).looking_at(vise, Vec3::Y),
            Msaa::Sample4,
        ))
        .id();
    if args.mesure.is_some() {
        let cles = vec![
            CameraKey {
                time: 0.0,
                position,
                look_at: vise,
            },
            CameraKey {
                // Le parcours fixe la durée de la mesure (20 s).
                time: 20.0,
                position,
                look_at: vise,
            },
        ];
        if let Some(p) = CameraPath::new(cles) {
            commandes.entity(camera).insert(BenchCamera(p));
        }
    }
    if args.hors_ecran || args.mesure.is_some() {
        let mut image = Image::new_target_texture(1600, 900, TextureFormat::Rgba8UnormSrgb, None);
        image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let cible = images.add(image);
        commandes.insert_resource(CibleHorsEcran(cible.clone()));
        commandes.entity(camera).insert(RenderTarget::Image(cible.into()));
    }
}

/// Suite pseudo-aléatoire fixe (mêmes personnages d'une mesure à l'autre).
fn aleatoire(graine: &mut u32) -> f32 {
    *graine = graine.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*graine >> 8) as f32 / (1u32 << 24) as f32
}

fn apparaitre(
    mut commandes: Commands,
    mut modele: ResMut<Modele>,
    args: Res<Args>,
    gltfs: Res<Assets<Gltf>>,
    mut graphes: ResMut<Assets<AnimationGraph>>,
    mut journal: ResMut<JournalPieds>,
) {
    if modele.pret {
        return;
    }
    let Some(g) = gltfs.get(&modele.gltf) else {
        return;
    };
    let Some(scene) = g.default_scene.clone().or_else(|| g.scenes.first().cloned()) else {
        error!("GLB sans scène");
        modele.pret = true;
        return;
    };
    let clip = g
        .named_animations
        .get("walk")
        .cloned()
        .or_else(|| g.animations.first().cloned());
    let anim = clip.map(|c| {
        let (graphe, idx) = AnimationGraph::from_clip(c);
        (graphes.add(graphe), idx)
    });
    let mut graine = 12_345u32;
    let colonnes = (args.nombre as f32).sqrt().ceil().max(1.0) as usize;
    for n in 0..args.nombre {
        let position = if args.nombre <= 2 {
            Vec3::new(if n == 0 { -0.55 } else { 0.55 }, 0.0, 0.0)
        } else {
            let (c, l) = (n % colonnes, n / colonnes);
            Vec3::new(
                (c as f32 - (colonnes as f32 - 1.0) / 2.0) * 1.3,
                0.0,
                -(l as f32) * 1.6,
            )
        };
        // Entité de jeu (position), et entité visuelle enfant qui porte l'apparence et la scène.
        let jeu = commandes
            .spawn((Transform::from_translation(position), Visibility::default()))
            .id();
        let mut visuel = commandes.spawn((
            WorldAssetRoot(scene.clone()),
            Transform::default(),
            ChildOf(jeu),
            Perso {
                n,
                decalage_anim: if args.nombre <= 2 {
                    0.0
                } else {
                    aleatoire(&mut graine)
                },
                pieds: None,
            },
        ));
        if let Some((h, idx)) = &anim {
            visuel.insert(ALire(h.clone(), *idx));
        }
        visuel.observe(lancer_animation);
        if !args.sans_apparence {
            let mut a = Apparence::new(modele.definition.clone());
            a.figee = args.figee;
            if args.nombre <= 2 {
                if n == 1 {
                    let _ = a.poser_poids("muscle_plus", 1.0);
                    let _ = a.poser_poids("gras_plus", 0.8);
                    let _ = a.poser_poids("proportions_plus", 1.0);
                    a.poser_taille(0.92);
                }
            } else {
                for c in modele.definition.cibles.clone() {
                    let _ = a.poser_poids(&c.nom, aleatoire(&mut graine));
                }
                a.poser_taille(0.92 + 0.16 * aleatoire(&mut graine));
            }
            a.sans_transition();
            a.vitesse_taille = 0.08;
            visuel.insert(a);
        }
        journal.min_max.push((f32::INFINITY, f32::NEG_INFINITY));
        journal.tailles.push((f32::INFINITY, f32::NEG_INFINITY));
    }
    modele.pret = true;
}

fn lancer_animation(
    pret: On<WorldInstanceReady>,
    mut commandes: Commands,
    enfants: Query<&Children>,
    a_lire: Query<(&ALire, &Perso)>,
    mut joueurs: Query<&mut AnimationPlayer>,
) {
    let Ok((a, perso)) = a_lire.get(pret.entity) else {
        return;
    };
    for e in enfants.iter_descendants(pret.entity) {
        if let Ok(mut j) = joueurs.get_mut(e) {
            j.play(a.1).repeat().seek_to(perso.decalage_anim);
            commandes.entity(e).insert(AnimationGraphHandle(a.0.clone()));
        }
    }
}

/// À 2 personnages : la taille du second va de 0,92 à 1,08 et revient (cible changée toutes les 4 s).
fn varier_taille(time: Res<Time>, args: Res<Args>, mut persos: Query<(&Perso, &mut Apparence)>) {
    if args.nombre > 2 {
        return;
    }
    let haut = (time.elapsed_secs() / 4.0) as u32 % 2 == 1;
    for (p, mut a) in &mut persos {
        if p.n == 1 {
            a.poser_taille(if haut { 1.08 } else { 0.92 });
        }
    }
}

fn journal_pieds(
    time: Res<Time>,
    mut persos: Query<(Entity, &mut Perso, &GlobalTransform, Option<&Apparence>)>,
    enfants: Query<&Children>,
    noms: Query<&Name>,
    globaux: Query<&GlobalTransform>,
    mut journal: ResMut<JournalPieds>,
    mut prochain: Local<f32>,
) {
    let t = time.elapsed_secs();
    let ecrire = t >= *prochain;
    if ecrire {
        *prochain = t + 1.0;
    }
    let mut ligne = Vec::new();
    for (e, mut p, g, a) in &mut persos {
        if p.pieds.is_none() {
            let mut gd = [None, None];
            for d in enfants.iter_descendants(e) {
                match noms.get(d).map(Name::as_str) {
                    Ok("mixamorig:LeftFoot") => gd[0] = Some(d),
                    Ok("mixamorig:RightFoot") => gd[1] = Some(d),
                    _ => {}
                }
            }
            if let [Some(l), Some(r)] = gd {
                p.pieds = Some([l, r]);
            }
        }
        let Some([l, r]) = p.pieds else { continue };
        let (Ok(gl), Ok(gr)) = (globaux.get(l), globaux.get(r)) else {
            continue;
        };
        let bas = gl.translation().y.min(gr.translation().y) - g.translation().y;
        let taille = a.map_or(1.0, Apparence::taille);
        if t > 3.0 {
            let mm = &mut journal.min_max[p.n];
            *mm = (mm.0.min(bas), mm.1.max(bas));
            let tt = &mut journal.tailles[p.n];
            *tt = (tt.0.min(taille), tt.1.max(taille));
        }
        if ecrire && p.n < 4 {
            ligne.push(format!("#{} pied_bas={bas:.4} m taille={taille:.3}", p.n));
        }
    }
    if ecrire && !ligne.is_empty() {
        info!("t={t:.0} s {}", ligne.join(" | "));
    }
}

fn capture(
    mut commandes: Commands,
    cible: Option<Res<CibleHorsEcran>>,
    journal: Res<JournalPieds>,
    mut images: Local<u32>,
    mut sortie: MessageWriter<AppExit>,
) {
    let Ok(prefixe) = std::env::var("MCF_CAPTURE") else {
        return;
    };
    let liste: Vec<u32> = std::env::var("MCF_IMAGES")
        .unwrap_or_else(|_| "600".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    *images += 1;
    if liste.contains(&*images) {
        let c = match &cible {
            Some(c) => Screenshot::image(c.0.clone()),
            None => Screenshot::primary_window(),
        };
        commandes
            .spawn(c)
            .observe(save_to_disk(format!("{prefixe}-{}.png", *images)));
    }
    if liste.iter().max().is_some_and(|m| *images == m + 20) {
        for (n, ((a, b), (t0, t1))) in journal.min_max.iter().zip(&journal.tailles).enumerate().take(8) {
            info!("résumé #{n} : pied le plus bas de {a:.4} à {b:.4} m, taille de {t0:.3} à {t1:.3}");
        }
        sortie.write(AppExit::Success);
    }
}
