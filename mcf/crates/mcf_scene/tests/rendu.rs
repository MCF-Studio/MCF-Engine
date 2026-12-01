//! Instanciation dans Bevy (fonctionnalité `rendu`) : nœuds, contenus, prefabs dépliés.
#![cfg(feature = "rendu")]

use std::collections::BTreeMap;

use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use mcf_scene::rendu::{
    CatalogueModeles, ContenuScene, Contexte, DansPrefab, EntiteScene, ModeleManquant, instancier,
};
use mcf_scene::{Apparition, CameraScene, Entite, GenreLumiere, Lumiere, Scene};

#[test]
fn instancie_noeuds_contenus_et_prefabs() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()));

    let mut prefab = Scene::nouvelle("Caisse");
    let a = Entite::nouvelle("planche");
    let mut b = Entite::nouvelle("clou");
    b.parent = Some(a.id);
    prefab.entites = vec![a, b];

    let mut scene = Scene::nouvelle("Entrepôt");
    let mut racine = Entite::nouvelle("Racine");
    racine.position = [1.0, 2.0, 3.0];
    racine.modele = Some("absent_du_catalogue".into());
    let mut lampe = Entite::nouvelle("Lampe");
    lampe.parent = Some(racine.id);
    lampe.lumiere = Some(Lumiere::defaut(GenreLumiere::Point));
    let mut cam = Entite::nouvelle("Caméra");
    cam.camera = Some(CameraScene {
        principale: true,
        ..default()
    });
    let mut depart = Entite::nouvelle("Départ");
    depart.apparition = Some(Apparition::default());
    let mut caisse = Entite::nouvelle("Caisse");
    caisse.instance = Some("caisse".into());
    let (id_racine, id_lampe) = (racine.id, lampe.id);
    scene.entites = vec![racine, lampe, cam, depart, caisse];
    scene.valider().expect("scène valide");

    let assets = app.world().resource::<AssetServer>().clone();
    let catalogue = CatalogueModeles::default();
    let deps = BTreeMap::from([("caisse".to_string(), prefab)]);
    let ctx = Contexte {
        assets: &assets,
        catalogue: &catalogue,
        dependances: &deps,
        cameras_actives: false,
    };
    let mut file = CommandQueue::default();
    let noeuds = {
        let mut commands = Commands::new(&mut file, app.world());
        instancier(&mut commands, &scene, None, &ctx)
    };
    file.apply(app.world_mut());
    let monde = app.world_mut();

    assert_eq!(noeuds.len(), 5);
    let n_racine = noeuds[&id_racine];
    let n_lampe = noeuds[&id_lampe];
    assert_eq!(
        monde.get::<Transform>(n_racine).expect("transform").translation,
        Vec3::new(1.0, 2.0, 3.0)
    );
    assert_eq!(monde.get::<ChildOf>(n_lampe).expect("parent").parent(), n_racine);
    // 5 nœuds de la scène + 2 du prefab déplié.
    assert_eq!(monde.query::<&EntiteScene>().iter(monde).count(), 7);
    assert_eq!(monde.query::<&DansPrefab>().iter(monde).count(), 2);
    // Contenus : modèle manquant, lumière, caméra (inactive dans ce contexte), prefab.
    assert_eq!(monde.query::<&ContenuScene>().iter(monde).count(), 4);
    assert_eq!(monde.query::<&ModeleManquant>().iter(monde).count(), 1);
    assert_eq!(monde.query::<&PointLight>().iter(monde).count(), 1);
    let cameras: Vec<bool> = monde
        .query::<&Camera>()
        .iter(monde)
        .map(|c| c.is_active)
        .collect();
    assert_eq!(cameras, vec![false]);
    assert_eq!(monde.query::<&Apparition>().iter(monde).count(), 1);
}
