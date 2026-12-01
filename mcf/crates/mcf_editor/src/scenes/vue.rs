//! Vue 3D de l'éditeur de scènes : synchronisation document → monde Bevy (via `mcf_scene::rendu`, comme le jeu),
//! caméra libre, sélection au clic, gizmos (sélection, collisions, apparitions, lumières, caméras), aperçu (Ctrl+P).

use std::collections::{BTreeMap, HashMap};

use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings},
    prelude::*,
    window::PrimaryWindow,
};
use mcf_scene::rendu::{
    CatalogueModeles, ContenuScene, Contexte, DansPrefab, EntiteScene, ModeleManquant, a_contenu,
    creer_contenu, inserer_noeud,
};
use mcf_scene::{CameraScene, Collision, Forme, GenreCollision, GenreLumiere, IdEntite, Lumiere};

use super::{CameraEditeur, Editeur, ZoneVue};

/// Ce qui, dans une entité, demande de recréer son contenu quand ça change.
#[derive(PartialEq)]
struct SignatureContenu {
    modele: Option<String>,
    lumiere: Option<Lumiere>,
    camera: Option<CameraScene>,
    instance: Option<String>,
    generation_dependances: u64,
}

struct Noeud {
    entite: Entity,
    contenu: Option<Entity>,
    signature: SignatureContenu,
}

/// Monde Bevy de la scène ouverte.
#[derive(Resource)]
pub struct Monde {
    racine: Entity,
    noeuds: HashMap<IdEntite, Noeud>,
    generation: u64,
}

pub fn preparer_monde(mut commands: Commands) {
    let racine = commands
        .spawn((
            Name::new("scène éditée"),
            Transform::IDENTITY,
            Visibility::Inherited,
        ))
        .id();
    commands.insert_resource(Monde {
        racine,
        noeuds: HashMap::new(),
        generation: 0,
    });
}

/// Met le monde Bevy à jour quand la scène a changé : nœuds créés, mis à jour ou supprimés ; contenu (modèle,
/// lumière, caméra, prefab) recréé seulement s'il a changé.
pub fn synchroniser(
    mut commands: Commands,
    mut ed: ResMut<Editeur>,
    mut monde: ResMut<Monde>,
    assets: Res<AssetServer>,
    catalogue: Res<CatalogueModeles>,
) {
    let doc = &mut ed.doc;
    if monde.generation == doc.generation {
        return;
    }
    monde.generation = doc.generation;
    let Some(ordre) = doc.scene.ordre_parents_dabord() else {
        doc.echec("Hiérarchie invalide (boucle) : vue non mise à jour.");
        return;
    };
    let vides = BTreeMap::new();
    let ctx = Contexte {
        assets: &assets,
        catalogue: &catalogue,
        dependances: if doc.erreur_dependances.is_none() {
            &doc.dependances
        } else {
            &vides
        },
        cameras_actives: false,
    };
    let racine = monde.racine;
    // 1. Création et mise à jour, parents d'abord (un nœud quitte son ancien parent avant que celui-ci ne soit
    //    supprimé à l'étape 2).
    for i in ordre {
        let e = &doc.scene.entites[i];
        let pere = e
            .parent
            .and_then(|p| monde.noeuds.get(&p))
            .map_or(racine, |n| n.entite);
        let signature = SignatureContenu {
            modele: e.modele.clone(),
            lumiere: e.lumiere.clone(),
            camera: e.camera.clone(),
            instance: e.instance.clone(),
            generation_dependances: if e.instance.is_some() {
                doc.generation_dependances
            } else {
                0
            },
        };
        let entite = match monde.noeuds.get(&e.id) {
            Some(n) => n.entite,
            None => commands.spawn_empty().id(),
        };
        let mut ec = commands.entity(entite);
        inserer_noeud(&mut ec, e);
        ec.insert(ChildOf(pere));
        let a_jour = monde.noeuds.get(&e.id).is_some_and(|n| n.signature == signature);
        if !a_jour {
            if let Some(ancien) = monde.noeuds.get(&e.id).and_then(|n| n.contenu) {
                commands.entity(ancien).despawn();
            }
            let contenu = if a_contenu(e) {
                creer_contenu(&mut commands, entite, e, &ctx)
            } else {
                None
            };
            monde.noeuds.insert(
                e.id,
                Noeud {
                    entite,
                    contenu,
                    signature,
                },
            );
        }
    }
    // 2. Suppression des nœuds disparus (leurs enfants encore présents ont été déplacés à l'étape 1).
    let presents: std::collections::HashSet<IdEntite> = doc.scene.entites.iter().map(|e| e.id).collect();
    let partis: Vec<IdEntite> = monde
        .noeuds
        .keys()
        .filter(|id| !presents.contains(id))
        .copied()
        .collect();
    for id in partis {
        if let Some(n) = monde.noeuds.remove(&id) {
            commands.entity(n.entite).despawn();
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Caméra
// ---------------------------------------------------------------------------------------------------------------

/// Applique la zone libre (hors panneaux) comme viewport de la caméra d'édition.
pub fn ajuster_viewport(
    zone: Res<ZoneVue>,
    fenetres: Query<&Window, With<PrimaryWindow>>,
    mut cameras: Query<&mut Camera, With<CameraEditeur>>,
    ed: Res<Editeur>,
) {
    let Ok(fenetre) = fenetres.single() else { return };
    let Ok(mut camera) = cameras.single_mut() else {
        return;
    };
    let f = fenetre.scale_factor();
    let taille = fenetre.physical_size();
    let viewport = if ed.apercu.actif || zone.rect.width() < 32.0 || zone.rect.height() < 32.0 {
        None
    } else {
        let min = (zone.rect.min * f)
            .as_uvec2()
            .min(taille.saturating_sub(UVec2::ONE));
        let max = (zone.rect.max * f).as_uvec2().min(taille);
        (max.x > min.x + 8 && max.y > min.y + 8).then(|| bevy::camera::Viewport {
            physical_position: min,
            physical_size: max - min,
            ..default()
        })
    };
    let cle = |v: &Option<bevy::camera::Viewport>| v.as_ref().map(|v| (v.physical_position, v.physical_size));
    if cle(&camera.viewport) != cle(&viewport) {
        camera.viewport = viewport;
    }
}

/// Caméra libre : clic droit maintenu pour regarder, ZQSD / WASD pour avancer, A / E (ou Q / E) pour monter /
/// descendre, Maj pour accélérer, molette pour avancer / reculer, F pour cadrer la sélection.
pub fn piloter_camera(
    clavier: Res<ButtonInput<KeyCode>>,
    souris: Res<ButtonInput<MouseButton>>,
    mouvement: Res<AccumulatedMouseMotion>,
    molette: Res<AccumulatedMouseScroll>,
    temps: Res<Time>,
    zone: Res<ZoneVue>,
    ed: Res<Editeur>,
    noeuds: Query<(&EntiteScene, &GlobalTransform)>,
    mut camera: Query<&mut Transform, With<CameraEditeur>>,
) {
    let Ok(mut t) = camera.single_mut() else { return };
    if souris.pressed(MouseButton::Right) && (!zone.souris_sur_ui || ed.apercu.actif) {
        let d = mouvement.delta * 0.003;
        let (mut lacet, mut tangage, _) = t.rotation.to_euler(EulerRot::YXZ);
        lacet -= d.x;
        tangage = (tangage - d.y).clamp(-1.54, 1.54);
        t.rotation = Quat::from_euler(EulerRot::YXZ, lacet, tangage, 0.0);
    }
    if zone.clavier_ui {
        return;
    }
    let ctrl = clavier.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let mut v = Vec3::ZERO;
    if !ctrl {
        // Positions physiques des touches : ZQSD sur AZERTY = WASD sur QWERTY.
        if clavier.pressed(KeyCode::KeyW) {
            v += *t.forward();
        }
        if clavier.pressed(KeyCode::KeyS) {
            v -= *t.forward();
        }
        if clavier.pressed(KeyCode::KeyA) {
            v -= *t.right();
        }
        if clavier.pressed(KeyCode::KeyD) {
            v += *t.right();
        }
        if clavier.pressed(KeyCode::KeyE) {
            v += Vec3::Y;
        }
        if clavier.pressed(KeyCode::KeyQ) {
            v -= Vec3::Y;
        }
    }
    let vitesse = if clavier.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        25.0
    } else {
        6.0
    };
    let avance = *t.forward();
    t.translation += v.normalize_or_zero() * vitesse * temps.delta_secs();
    if !zone.souris_sur_ui && molette.delta.y != 0.0 {
        t.translation += avance * molette.delta.y.clamp(-5.0, 5.0) * 1.5;
    }
    if !ctrl
        && clavier.just_pressed(KeyCode::KeyF)
        && let Some(sel) = ed.doc.selection
        && let Some((_, g)) = noeuds.iter().find(|(e, _)| e.id == sel)
    {
        let cible = g.translation();
        t.translation = cible - avance * 6.0;
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Sélection au clic
// ---------------------------------------------------------------------------------------------------------------

/// Clic gauche dans la vue : sélectionne l'entité de la scène touchée (maillage, sinon repère le plus proche à
/// l'écran). Une pièce d'un prefab sélectionne l'instance.
pub fn selectionner_au_clic(
    souris: Res<ButtonInput<MouseButton>>,
    zone: Res<ZoneVue>,
    fenetres: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<CameraEditeur>>,
    mut rayons: MeshRayCast,
    parents: Query<&ChildOf>,
    noeuds: Query<(&EntiteScene, &GlobalTransform, Has<DansPrefab>)>,
    mut ed: ResMut<Editeur>,
) {
    if ed.apercu.actif || !souris.just_pressed(MouseButton::Left) || zone.souris_sur_ui {
        return;
    }
    let (Ok(fenetre), Ok((camera, gt))) = (fenetres.single(), cameras.single()) else {
        return;
    };
    let Some(curseur) = fenetre.cursor_position() else {
        return;
    };
    if !zone.rect.contains(curseur) {
        return;
    }
    let local = curseur - zone.rect.min;
    // Remonte d'une entité touchée jusqu'au premier nœud qui n'est pas dans un prefab.
    let noeud_de = |mut e: Entity| -> Option<IdEntite> {
        for _ in 0..256 {
            if let Ok((n, _, dans)) = noeuds.get(e)
                && !dans
            {
                return Some(n.id);
            }
            e = parents.get(e).ok()?.parent();
        }
        None
    };
    let mut choisi = None;
    if let Ok(rayon) = camera.viewport_to_world(gt, local) {
        choisi = rayons
            .cast_ray(rayon, &MeshRayCastSettings::default())
            .iter()
            .find_map(|(e, _)| noeud_de(*e));
    }
    if choisi.is_none() {
        let mut meilleur = 18.0_f32;
        for (n, g, dans) in &noeuds {
            if dans {
                continue;
            }
            if let Ok(p) = camera.world_to_viewport(gt, g.translation()) {
                let d = p.distance(local);
                if d < meilleur {
                    meilleur = d;
                    choisi = Some(n.id);
                }
            }
        }
    }
    ed.doc.selection = choisi;
}

// ---------------------------------------------------------------------------------------------------------------
// Gizmos
// ---------------------------------------------------------------------------------------------------------------

/// Grille au sol, repères des entités sans maillage, formes de collision, sélection.
pub fn dessiner(
    mut gizmos: Gizmos,
    ed: Res<Editeur>,
    noeuds: Query<(
        &EntiteScene,
        &GlobalTransform,
        Option<&Collision>,
        Option<&mcf_scene::Apparition>,
        Has<DansPrefab>,
    )>,
    contenus: Query<(&GlobalTransform, Option<&ModeleManquant>, Option<&CameraScene>), With<ContenuScene>>,
    lumieres: Query<&GlobalTransform, Or<(With<PointLight>, With<SpotLight>, With<DirectionalLight>)>>,
) {
    if ed.apercu.actif {
        return;
    }
    gizmos
        .grid(
            Isometry3d::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            UVec2::splat(40),
            Vec2::ONE,
            Color::srgba(1.0, 1.0, 1.0, 0.08),
        )
        .outer_edges();
    gizmos.axes(Transform::IDENTITY, 1.0);

    for (n, g, collision, apparition, dans) in &noeuds {
        let t = g.compute_transform();
        if let Some(c) = collision {
            let couleur = match c.genre {
                GenreCollision::Statique => Color::srgb(0.3, 0.9, 0.4),
                GenreCollision::Declencheur => Color::srgb(0.95, 0.8, 0.2),
            };
            let iso = Isometry3d::new(t.translation, t.rotation);
            match &c.forme {
                Forme::Boite { taille } => {
                    gizmos.cube(t.with_scale(t.scale * Vec3::from_array(*taille)), couleur);
                }
                Forme::Sphere { rayon } => {
                    gizmos.sphere(iso, rayon * t.scale.max_element(), couleur);
                }
                Forme::Capsule { rayon, hauteur } => {
                    let r = rayon * t.scale.max_element();
                    let h = hauteur * t.scale.y * 0.5;
                    let haut = t.translation + t.rotation * Vec3::Y * h;
                    let bas = t.translation - t.rotation * Vec3::Y * h;
                    gizmos.sphere(Isometry3d::new(haut, t.rotation), r, couleur);
                    gizmos.sphere(Isometry3d::new(bas, t.rotation), r, couleur);
                    for d in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
                        let o = t.rotation * d * r;
                        gizmos.line(haut + o, bas + o, couleur);
                    }
                }
            }
        }
        if apparition.is_some() {
            let bleu = Color::srgb(0.3, 0.6, 1.0);
            gizmos.circle(
                Isometry3d::new(t.translation, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                0.4,
                bleu,
            );
            gizmos.line(t.translation, t.translation + Vec3::Y * 1.8, bleu);
            let avant = (t.rotation * Vec3::NEG_Z).with_y(0.0).normalize_or_zero();
            gizmos.arrow(t.translation + Vec3::Y * 0.05, t.translation + avant * 0.9, bleu);
        }
        if !dans && ed.doc.selection == Some(n.id) {
            gizmos.axes(t.with_scale(Vec3::ONE), 1.2);
            gizmos.sphere(
                Isometry3d::from_translation(t.translation),
                0.15,
                Color::srgb(1.0, 0.55, 0.2),
            );
        }
    }
    for (g, manquant, camera) in &contenus {
        let t = g.compute_transform();
        if manquant.is_some() {
            gizmos.cube(t.with_scale(Vec3::ONE), Color::srgb(1.0, 0.1, 0.9));
        }
        if let Some(c) = camera {
            // Pyramide de visée (2 m).
            let couleur = if c.principale {
                Color::WHITE
            } else {
                Color::srgb(0.7, 0.7, 0.7)
            };
            let demi = bevy::math::ops::tan(c.fov_deg.to_radians() * 0.5) * 2.0;
            let coins = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(x, y)| t.translation + t.rotation * Vec3::new(x * demi * 16.0 / 9.0, y * demi, -2.0));
            for i in 0..4 {
                gizmos.line(t.translation, coins[i], couleur);
                gizmos.line(coins[i], coins[(i + 1) % 4], couleur);
            }
        }
    }
    for g in &lumieres {
        gizmos.sphere(
            Isometry3d::from_translation(g.translation()),
            0.2,
            Color::srgb(1.0, 0.9, 0.3),
        );
    }
}

/// Lumière : petit libellé du genre (pour l'inspecteur).
pub fn libelle_lumiere(g: GenreLumiere) -> &'static str {
    match g {
        GenreLumiere::Point => "Ponctuelle",
        GenreLumiere::Spot => "Spot",
        GenreLumiere::Soleil => "Soleil",
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Aperçu (Ctrl+P)
// ---------------------------------------------------------------------------------------------------------------

/// État de l'aperçu.
#[derive(Default)]
pub struct Apercu {
    /// Aperçu en cours.
    pub actif: bool,
    /// Demande de bascule (bouton ou Ctrl+P).
    pub basculer: bool,
    camera_sauvee: Option<Transform>,
    camera_scene: Option<Entity>,
}

/// Entre / sort de l'aperçu : caméra principale de la scène si elle existe, sinon la caméra d'édition au premier
/// point d'apparition (à hauteur d'yeux). Rien n'est simulé : le document n'est pas touché, le retour est exact.
pub fn apercu(
    clavier: Res<ButtonInput<KeyCode>>,
    zone: Res<ZoneVue>,
    mut ed: ResMut<Editeur>,
    mut cam_editeur: Query<(&mut Transform, &mut Camera), With<CameraEditeur>>,
    mut cams_scene: Query<(Entity, &CameraScene, &mut Camera), Without<CameraEditeur>>,
    apparitions: Query<(&GlobalTransform, &EntiteScene), With<mcf_scene::Apparition>>,
) {
    let ctrl = clavier.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if ctrl && clavier.just_pressed(KeyCode::KeyP) && !zone.clavier_ui {
        ed.apercu.basculer = true;
    }
    if ed.apercu.actif && clavier.just_pressed(KeyCode::Escape) {
        ed.apercu.basculer = true;
    }
    if !std::mem::take(&mut ed.apercu.basculer) {
        return;
    }
    let Ok((mut t, mut cam)) = cam_editeur.single_mut() else {
        return;
    };
    if ed.apercu.actif {
        // Retour à l'édition.
        if let Some(e) = ed.apercu.camera_scene.take()
            && let Ok((_, _, mut c)) = cams_scene.get_mut(e)
        {
            c.is_active = false;
        }
        cam.is_active = true;
        if let Some(s) = ed.apercu.camera_sauvee.take() {
            *t = s;
        }
        ed.apercu.actif = false;
        ed.doc.info("Retour à l'édition.");
        return;
    }
    ed.apercu.camera_sauvee = Some(*t);
    ed.apercu.actif = true;
    if let Some((e, _, mut c)) = cams_scene.iter_mut().find(|(_, s, _)| s.principale) {
        c.is_active = true;
        cam.is_active = false;
        ed.apercu.camera_scene = Some(e);
        ed.doc
            .info("Aperçu : caméra principale de la scène. Échap ou Ctrl+P pour revenir.");
    } else if let Some((g, _)) = apparitions.iter().next() {
        let p = g.compute_transform();
        let avant = (p.rotation * Vec3::NEG_Z).with_y(0.0).normalize_or(Vec3::NEG_Z);
        let oeil = p.translation + Vec3::Y * 1.7;
        *t = Transform::from_translation(oeil).looking_to(avant, Vec3::Y);
        ed.doc.info(
            "Aperçu depuis le point d'apparition (yeux à 1,70 m). ZQSD + clic droit ; Échap ou Ctrl+P pour revenir.",
        );
    } else {
        ed.doc
            .info("Aperçu sans caméra principale ni point d'apparition : vue actuelle. Échap pour revenir.");
    }
}
