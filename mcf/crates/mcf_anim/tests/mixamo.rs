//! Recette facultative sur le GLB du joueur (les modèles du jeu restent hors du dépôt).
#![cfg(feature = "essai-glb")]

use bevy::{
    animation::{AnimationPlugin, AnimationTargetId, graph::AnimationGraph},
    asset::{AssetPlugin, LoadState, RenderAssetUsages},
    ecs::system::RunSystemOnce,
    gltf::{Gltf, GltfLoaderSettings, GltfPlugin},
    mesh::MeshPlugin,
    prelude::*,
    world_serialization::{WorldAsset, WorldSerializationPlugin},
};
use mcf_anim::masque::{masque_depuis_os, trouver_os};
use std::time::{Duration, Instant};

#[test]
#[ignore = "MCF_MIXAMO_GLB doit désigner le personnage du jeu"]
fn masque_du_joueur_sur_le_clip_running() {
    let fichier = std::path::PathBuf::from(std::env::var_os("MCF_MIXAMO_GLB").expect("MCF_MIXAMO_GLB"))
        .canonicalize()
        .expect("GLB du joueur");
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: fichier.parent().expect("dossier").to_string_lossy().into_owned(),
            ..default()
        },
        WorldSerializationPlugin,
        MeshPlugin,
        GltfPlugin::default(),
        AnimationPlugin,
    ))
    .init_asset::<Image>();
    app.finish();
    app.cleanup();
    let serveur = app.world().resource::<AssetServer>().clone();
    let modele: Handle<Gltf> = serveur
        .load_builder()
        .with_settings(|r: &mut GltfLoaderSettings| {
            r.load_meshes = RenderAssetUsages::empty();
            r.load_materials = RenderAssetUsages::empty();
        })
        .load(
            fichier
                .file_name()
                .expect("nom du GLB")
                .to_string_lossy()
                .into_owned(),
        );
    let debut = Instant::now();
    loop {
        app.update();
        match serveur.load_state(modele.id()) {
            LoadState::Loaded => break,
            LoadState::Failed(e) => panic!("GLB refusé : {e}"),
            _ => assert!(debut.elapsed() < Duration::from_secs(30), "chargement trop long"),
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let glb = app
        .world()
        .resource::<Assets<Gltf>>()
        .get(&modele)
        .expect("modèle");
    let scene = glb.default_scene.clone().expect("scène par défaut");
    let clip = glb.named_animations.get("running").expect("course").clone();
    let graphe = {
        let mut scenes = app.world_mut().resource_mut::<Assets<WorldAsset>>();
        let monde = &mut scenes.get_mut(&scene).expect("scène chargée").world;
        monde
            .run_system_once(
                |enfants: Query<&Children>,
                 cibles: Query<&AnimationTargetId>,
                 noms: Query<&Name>,
                 joueurs: Query<Entity, With<AnimationPlayer>>| {
                    let joueur = joueurs.single().expect("un joueur d'animation");
                    let os = |nom| trouver_os(joueur, nom, &enfants, &noms).expect("os Mixamo");
                    let colonne = os("mixamorig:Spine");
                    let hanches = os("mixamorig:Hips");
                    let mut g = AnimationGraph::new();
                    let haut = masque_depuis_os(&mut g, colonne, &[], 0, &enfants, &cibles);
                    let bas = masque_depuis_os(&mut g, hanches, &[colonne], 1, &enfants, &cibles);
                    assert_eq!((haut, bas), (Some(43), Some(9)));
                    for (nom, bit) in [
                        ("mixamorig:LeftHand", 1),
                        ("mixamorig:RightArm", 1),
                        ("mixamorig:Hips", 2),
                        ("mixamorig:RightUpLeg", 2),
                        ("mixamorig:LeftFoot", 2),
                    ] {
                        assert_eq!(g.mask_groups[cibles.get(os(nom)).expect("cible")], bit, "{nom}");
                    }
                    g
                },
            )
            .expect("masques sur la scène")
    };
    let course = app
        .world()
        .resource::<Assets<AnimationClip>>()
        .get(&clip)
        .expect("clip");
    assert_eq!(graphe.mask_groups.len(), 52);
    for (cible, groupe) in &graphe.mask_groups {
        assert!(matches!(*groupe, 1 | 2));
        assert!(
            course.curves_for_target(*cible).is_some(),
            "os sans piste de course"
        );
    }
}
