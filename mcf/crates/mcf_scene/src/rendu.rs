//! Instanciation d'une scène dans Bevy (fonctionnalité `rendu`).
//!
//! Chaque entité de scène devient un **nœud** : `Name`, `Transform`, `Visibility`, [`EntiteScene`] et les composants
//! de gameplay ([`Collision`], [`Apparition`], [`Comportements`]). Ce qui s'affiche (modèle glTF, lumière, caméra,
//! contenu d'un prefab) est porté par un enfant [`ContenuScene`] : l'éditeur peut ainsi changer un transform, un
//! nom ou un parent sans recharger le modèle.
//!
//! Les modèles sont résolus par [`CatalogueModeles`] (identifiant → chemin d'asset), rempli par l'hôte : jamais par
//! un chemin écrit dans la scène.

use std::collections::{BTreeMap, HashMap};

use bevy::prelude::*;

use crate::format::{Apparition, Collision, Comportement, Entite, GenreLumiere, IdEntite, Scene};
use crate::projet::MAX_PROFONDEUR_INSTANCES;

/// Plugin : enregistre le catalogue des modèles (vide ; l'hôte le remplit).
pub struct McfScenePlugin;

impl Plugin for McfScenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CatalogueModeles>();
    }
}

/// Identifiant de modèle (bibliothèque d'assets) → chemin d'asset glTF (`bibliotheque/props/…/Banc.glb`).
#[derive(Resource, Debug, Clone, Default)]
pub struct CatalogueModeles {
    /// Chemins par identifiant.
    pub chemins: HashMap<String, String>,
}

/// Nœud issu d'une entité de scène.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntiteScene {
    /// Identifiant de l'entité dans sa scène.
    pub id: IdEntite,
}

/// Nœud créé par le dépliage d'un prefab (pas une entité de la scène instanciée elle-même).
#[derive(Component, Debug, Clone, Copy)]
pub struct DansPrefab;

/// Enfant d'un nœud qui porte ce qui s'affiche (modèle, lumière, caméra, contenu d'un prefab).
#[derive(Component, Debug, Clone, Copy)]
pub struct ContenuScene;

/// Modèle demandé mais absent du catalogue (l'éditeur le signale).
#[derive(Component, Debug, Clone)]
pub struct ModeleManquant(pub String);

/// Comportements nommés d'un nœud (le jeu les associe à du code Rust).
#[derive(Component, Debug, Clone)]
pub struct Comportements(pub Vec<Comportement>);

/// Ce qu'il faut pour instancier.
pub struct Contexte<'a> {
    /// Serveur d'assets (modèles glTF).
    pub assets: &'a AssetServer,
    /// Catalogue des modèles.
    pub catalogue: &'a CatalogueModeles,
    /// Scènes instanciées (prefabs), lues et validées (`Projet::dependances`).
    pub dependances: &'a BTreeMap<String, Scene>,
    /// Caméras de scène actives (jeu) ou non (éditeur).
    pub cameras_actives: bool,
}

/// Les modèles de la bibliothèque portent leurs maillages de collision (nœuds `…-col`, convention Godot) : ils ne
/// s'affichent pas (sans matériau, ils couvraient les modèles de boîtes blanches).
pub fn est_collision(nom: &str) -> bool {
    nom.contains("-col")
}

fn masquer_collisions(
    pret: On<bevy::world_serialization::WorldInstanceReady>,
    mut commands: Commands,
    enfants: Query<&Children>,
    noms: Query<&Name>,
) {
    for e in enfants.iter_descendants(pret.event_target()) {
        if noms.get(e).is_ok_and(|n| est_collision(n.as_str())) {
            commands.entity(e).insert(Visibility::Hidden);
        }
    }
}

/// Transformation locale d'une entité (rotation renormalisée).
pub fn transform(e: &Entite) -> Transform {
    let [x, y, z, w] = e.rotation;
    Transform {
        translation: Vec3::from_array(e.position),
        rotation: Quat::from_xyzw(x, y, z, w).normalize(),
        scale: Vec3::from_array(e.echelle),
    }
}

/// Pose (ou remet à jour) les composants du nœud d'une entité. Les composants de gameplay absents sont retirés.
pub fn inserer_noeud(ec: &mut EntityCommands, e: &Entite) {
    ec.insert((
        Name::new(e.nom.clone()),
        transform(e),
        if e.visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        },
        EntiteScene { id: e.id },
    ));
    match &e.collision {
        Some(c) => ec.insert(c.clone()),
        None => ec.remove::<Collision>(),
    };
    match &e.apparition {
        Some(a) => ec.insert(a.clone()),
        None => ec.remove::<Apparition>(),
    };
    if e.comportements.is_empty() {
        ec.remove::<Comportements>();
    } else {
        ec.insert(Comportements(e.comportements.clone()));
    }
}

/// L'entité a quelque chose à afficher (donc un enfant [`ContenuScene`]).
pub fn a_contenu(e: &Entite) -> bool {
    e.modele.is_some() || e.lumiere.is_some() || e.camera.is_some() || e.instance.is_some()
}

/// Crée l'enfant [`ContenuScene`] d'un nœud (rien si l'entité n'a rien à afficher).
pub fn creer_contenu(commands: &mut Commands, noeud: Entity, e: &Entite, ctx: &Contexte) -> Option<Entity> {
    creer_contenu_rec(commands, noeud, e, ctx, 0)
}

fn creer_contenu_rec(
    commands: &mut Commands,
    noeud: Entity,
    e: &Entite,
    ctx: &Contexte,
    profondeur: usize,
) -> Option<Entity> {
    if !a_contenu(e) {
        return None;
    }
    let mut ec = commands.spawn((
        Name::new("contenu"),
        ContenuScene,
        Transform::IDENTITY,
        Visibility::Inherited,
        ChildOf(noeud),
    ));
    if let Some(m) = &e.modele {
        match ctx.catalogue.chemins.get(m) {
            Some(chemin) => {
                ec.insert(WorldAssetRoot(
                    ctx.assets
                        .load(GltfAssetLabel::Scene(0).from_asset(chemin.clone())),
                ))
                .observe(masquer_collisions);
            }
            None => {
                ec.insert(ModeleManquant(m.clone()));
            }
        }
    }
    if let Some(l) = &e.lumiere {
        let couleur = Color::linear_rgb(l.couleur[0], l.couleur[1], l.couleur[2]);
        match l.genre {
            GenreLumiere::Point => ec.insert(PointLight {
                color: couleur,
                intensity: l.intensite,
                range: l.portee,
                shadow_maps_enabled: l.ombres,
                ..default()
            }),
            GenreLumiere::Spot => {
                let a = l.angle_deg.to_radians();
                ec.insert(SpotLight {
                    color: couleur,
                    intensity: l.intensite,
                    range: l.portee,
                    outer_angle: a,
                    inner_angle: a * 0.8,
                    shadow_maps_enabled: l.ombres,
                    ..default()
                })
            }
            GenreLumiere::Soleil => ec.insert(DirectionalLight {
                color: couleur,
                illuminance: l.intensite,
                shadow_maps_enabled: l.ombres,
                ..default()
            }),
        };
    }
    if let Some(c) = &e.camera {
        ec.insert((
            Camera3d::default(),
            Camera {
                is_active: ctx.cameras_actives && c.principale,
                ..default()
            },
            Projection::Perspective(PerspectiveProjection {
                fov: c.fov_deg.to_radians(),
                ..default()
            }),
            c.clone(),
        ));
    }
    let contenu = ec.id();
    if let Some(id) = &e.instance
        && let Some(sous) = ctx.dependances.get(id)
        && profondeur < MAX_PROFONDEUR_INSTANCES
    {
        instancier_rec(commands, sous, Some(contenu), ctx, profondeur + 1, true);
    }
    Some(contenu)
}

/// Instancie une scène entière (sous `parent` s'il est donné). Rend les nœuds créés par identifiant (entités de
/// `scene` seulement, pas celles des prefabs dépliés).
pub fn instancier(
    commands: &mut Commands,
    scene: &Scene,
    parent: Option<Entity>,
    ctx: &Contexte,
) -> HashMap<IdEntite, Entity> {
    instancier_rec(commands, scene, parent, ctx, 0, false)
}

fn instancier_rec(
    commands: &mut Commands,
    scene: &Scene,
    parent: Option<Entity>,
    ctx: &Contexte,
    profondeur: usize,
    dans_prefab: bool,
) -> HashMap<IdEntite, Entity> {
    let mut noeuds = HashMap::with_capacity(scene.entites.len());
    let Some(ordre) = scene.ordre_parents_dabord() else {
        return noeuds;
    };
    for i in ordre {
        let e = &scene.entites[i];
        let pere = e.parent.and_then(|p| noeuds.get(&p).copied()).or(parent);
        let mut ec = commands.spawn_empty();
        inserer_noeud(&mut ec, e);
        if let Some(p) = pere {
            ec.insert(ChildOf(p));
        }
        if dans_prefab {
            ec.insert(DansPrefab);
        }
        let noeud = ec.id();
        creer_contenu_rec(commands, noeud, e, ctx, profondeur);
        noeuds.insert(e.id, noeud);
    }
    noeuds
}
