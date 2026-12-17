//! Tests d'intégration sous `MinimalPlugins` (sans rendu) : IK sur un squelette simple, visée de colonne,
//! masques d'animation sur des os nommés comme un glTF Mixamo, coût mesuré.
#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use bevy::animation::graph::{AnimationGraph, AnimationGraphHandle};
use bevy::animation::{
    AnimatedBy, AnimationClip, AnimationPlayer, AnimationPlugin, AnimationTargetId, animated_field,
    animation_curves::AnimatableCurve,
};
use bevy::asset::AssetPlugin;
use bevy::curve::{FunctionCurve, Interval};
use bevy::ecs::system::RunSystemOnce;
use bevy::math::ops;
use bevy::prelude::*;
use bevy::transform::TransformPlugin;
use mcf_anim::masque::{bit_masque, masque_depuis_os, trouver_os};
use mcf_anim::{CibleIk, IkDeuxOs, McfAnimPlugin, ViseeColonne};

struct Squelette {
    racine: Entity,
    epaule: Entity,
    bras: Entity,
    avant_bras: Entity,
    main: Entity,
    cible: Entity,
}

/// Personnage tourné et décalé ; bras droit le long de +X, os avec des rotations propres non nulles.
fn squelette(world: &mut World) -> Squelette {
    let racine = world
        .spawn(Transform::from_xyz(3.0, 0.0, -2.0).with_rotation(Quat::from_rotation_y(0.7)))
        .id();
    let epaule = world
        .spawn((
            Transform::from_xyz(0.2, 1.4, 0.0).with_rotation(Quat::from_rotation_z(-0.3)),
            ChildOf(racine),
        ))
        .id();
    let bras = world
        .spawn((
            Transform::from_xyz(0.1, 0.0, 0.0).with_rotation(Quat::from_rotation_x(0.4)),
            ChildOf(epaule),
        ))
        .id();
    let avant_bras = world
        .spawn((
            Transform::from_xyz(0.28, 0.0, -0.02).with_rotation(Quat::from_rotation_y(0.2)),
            ChildOf(bras),
        ))
        .id();
    let main = world
        .spawn((Transform::from_xyz(0.25, 0.0, 0.0), ChildOf(avant_bras)))
        .id();
    let cible = world
        .spawn((Transform::from_xyz(0.45, 1.1, -0.3), ChildOf(racine)))
        .id();
    Squelette {
        racine,
        epaule,
        bras,
        avant_bras,
        main,
        cible,
    }
}

fn app_ik() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin, McfAnimPlugin));
    app
}

fn global(app: &App, e: Entity) -> GlobalTransform {
    *app.world().get::<GlobalTransform>(e).unwrap()
}

#[test]
fn main_sur_cible_qui_bouge() {
    let mut app = app_ik();
    let s = squelette(app.world_mut());
    app.world_mut().spawn(IkDeuxOs {
        racine: s.bras,
        milieu: s.avant_bras,
        bout: s.main,
        repere: s.racine,
        cible: CibleIk::Entite(s.cible),
        pole: Vec3::new(0.0, -1.0, 1.0),
        poids: 1.0,
        orienter_bout: true,
        ordre: 0,
    });
    let l1 = ops::hypot(0.28f32, 0.02);
    let l2 = 0.25;
    let mut pire = 0.0f32;
    for i in 0..120 {
        let t = i as f32 / 20.0;
        // Cible qui tourne devant l'épaule, toujours à portée.
        let p = Vec3::new(
            0.35 + 0.1 * ops::cos(t),
            1.2 + 0.15 * ops::sin(t),
            -0.25 + 0.05 * ops::sin(2.0 * t),
        );
        app.world_mut().get_mut::<Transform>(s.cible).unwrap().translation = p;
        app.update();
        let main = global(&app, s.main);
        let cible = global(&app, s.cible);
        pire = pire.max(main.translation().distance(cible.translation()));
        assert!(main.rotation().angle_between(cible.rotation()) < 1e-3);
        let b = global(&app, s.bras).translation();
        let m = global(&app, s.avant_bras).translation();
        assert!((b.distance(m) - l1).abs() < 1e-4 && (m.distance(main.translation()) - l2).abs() < 1e-4);
    }
    println!(
        "écart main / cible, pire sur 120 images : {:.4} mm",
        pire * 1000.0
    );
    assert!(pire < 1e-3, "écart {pire} m");
}

#[test]
fn poids_zero_et_chaine_invalide_sans_panique() {
    let mut app = app_ik();
    let s = squelette(app.world_mut());
    let avant = *app.world().get::<Transform>(s.bras).unwrap();
    app.world_mut().spawn(IkDeuxOs {
        racine: s.bras,
        milieu: s.avant_bras,
        bout: s.main,
        repere: s.racine,
        cible: CibleIk::Locale(Transform::from_xyz(0.0, 0.0, 0.0)),
        pole: Vec3::Z,
        poids: 0.0,
        orienter_bout: false,
        ordre: 0,
    });
    // Chaîne invalide (os pas enfants directs) et cible détruite : ignorées sans panique.
    app.world_mut().spawn(IkDeuxOs {
        racine: s.epaule,
        milieu: s.avant_bras,
        bout: s.main,
        repere: s.racine,
        cible: CibleIk::Entite(Entity::PLACEHOLDER),
        pole: Vec3::Z,
        poids: 1.0,
        orienter_bout: false,
        ordre: 1,
    });
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(*app.world().get::<Transform>(s.bras).unwrap(), avant);
}

#[test]
fn visee_colonne_repartie() {
    let mut app = app_ik();
    let w = app.world_mut();
    let racine = w.spawn(Transform::from_rotation(Quat::from_rotation_y(1.0))).id();
    let hanches = w
        .spawn((Transform::from_xyz(0.0, 1.0, 0.0), ChildOf(racine)))
        .id();
    let s0 = w
        .spawn((
            Transform::from_xyz(0.0, 0.1, 0.0).with_rotation(Quat::from_rotation_z(0.2)),
            ChildOf(hanches),
        ))
        .id();
    let s1 = w
        .spawn((
            Transform::from_xyz(0.0, 0.1, 0.0).with_rotation(Quat::from_rotation_x(-0.1)),
            ChildOf(s0),
        ))
        .id();
    let s2 = w.spawn((Transform::from_xyz(0.0, 0.1, 0.0), ChildOf(s1))).id();
    let tete = w.spawn((Transform::from_xyz(0.0, 0.2, 0.0), ChildOf(s2))).id();
    app.update();
    let avant = global(&app, tete).rotation();
    app.world_mut().spawn(ViseeColonne {
        repere: Some(racine),
        os: vec![(s0, 0.3), (s1, 0.3), (s2, 0.4)],
        tangage: 0.5,
        lacet: 0.0,
        poids: 1.0,
    });
    app.update();
    let apres = global(&app, tete).rotation();
    // La tête a tourné de 0,5 rad autour de l'axe X du repère (pas de l'axe X du monde).
    let rep = global(&app, racine).rotation();
    let delta = apres * avant.inverse();
    let (axe, angle) = delta.to_axis_angle();
    assert!((angle - 0.5).abs() < 1e-4, "angle {angle}");
    assert!(axe.dot(rep * Vec3::X) > 0.9999, "axe {axe:?}");
}

#[test]
fn masque_haut_du_corps_os_mixamo() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin));
    // Hiérarchie nommée comme le chargeur glTF de Bevy : AnimationTargetId = hachage du chemin des noms.
    let w = app.world_mut();
    let joueur = w.spawn((Name::new("Armature"), Transform::default())).id();
    let chemin: Vec<Name> = vec![Name::new("Armature")];
    w.entity_mut(joueur)
        .insert((AnimationTargetId::from_names(chemin.iter()), AnimatedBy(joueur)));
    let cree = |w: &mut World, parent: Entity, chemin: &[Name], nom: &str| {
        let mut p = chemin.to_vec();
        p.push(Name::new(nom.to_string()));
        let e = w
            .spawn((
                Name::new(nom.to_string()),
                Transform::default(),
                ChildOf(parent),
                AnimationTargetId::from_names(p.iter()),
                AnimatedBy(joueur),
            ))
            .id();
        (e, p)
    };
    let (hanches, ch) = cree(w, joueur, &chemin, "mixamorig:Hips");
    let (colonne, cc) = cree(w, hanches, &ch, "mixamorig:Spine");
    let (bras, _) = cree(w, colonne, &cc, "mixamorig:RightArm");
    let (jambe, _) = cree(w, hanches, &ch, "mixamorig:RightUpLeg");

    // Clip qui déplace les quatre os.
    let mut clip = AnimationClip::default();
    for e in [hanches, colonne, bras, jambe] {
        let id = *app.world().get::<AnimationTargetId>(e).unwrap();
        clip.add_curve_to_target(
            id,
            AnimatableCurve::new(
                animated_field!(Transform::translation),
                FunctionCurve::new(Interval::UNIT, |_| Vec3::splat(5.0)),
            ),
        );
    }
    let clip = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);

    // Graphe : groupe 0 = haut du corps (Spine et descendants), clip masqué sur ce groupe (locomotion).
    let graphe = app
        .world_mut()
        .run_system_once(
            move |enfants: Query<&Children>, cibles: Query<&AnimationTargetId>, noms: Query<&Name>| {
                let mut g = AnimationGraph::new();
                let spine = trouver_os(joueur, "mixamorig:Spine", &enfants, &noms).unwrap();
                let n = masque_depuis_os(&mut g, spine, &[], 0, &enfants, &cibles).unwrap();
                let racine = g.root;
                let noeud = g.add_clip_with_mask(clip.clone(), bit_masque(0).unwrap(), 1.0, racine);
                (g, noeud, n)
            },
        )
        .unwrap();
    let (g, noeud, n) = graphe;
    assert_eq!(n, 2, "Spine + RightArm");
    let g = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(g);
    let mut joueur_anim = AnimationPlayer::default();
    joueur_anim.play(noeud).repeat();
    app.world_mut()
        .entity_mut(joueur)
        .insert((joueur_anim, AnimationGraphHandle(g)));
    for _ in 0..3 {
        app.update();
    }
    let t = |e| app.world().get::<Transform>(e).unwrap().translation;
    assert_eq!(t(hanches), Vec3::splat(5.0), "hanches animées");
    assert_eq!(t(jambe), Vec3::splat(5.0), "jambe animée");
    assert_eq!(t(colonne), Vec3::ZERO, "colonne masquée");
    assert_eq!(t(bras), Vec3::ZERO, "bras masqué");
}

/// Coût brut, profil de test (dev : notre code en opt-level 1, Bevy en opt-level 3). Affiché avec --nocapture.
#[test]
fn cout_mesure() {
    // Solveur seul.
    let e = mcf_anim::EntreeIk {
        rotation_parent: Quat::from_rotation_y(0.3),
        racine: mcf_anim::PoseOs {
            position: Vec3::ZERO,
            rotation: Quat::from_rotation_x(0.2),
        },
        milieu: mcf_anim::PoseOs {
            position: Vec3::new(0.3, 0.0, -0.05),
            rotation: Quat::IDENTITY,
        },
        bout: mcf_anim::PoseOs {
            position: Vec3::new(0.55, 0.0, 0.0),
            rotation: Quat::IDENTITY,
        },
        cible: Vec3::new(0.3, -0.2, 0.1),
        rotation_cible: Some(Quat::from_rotation_z(0.5)),
        pole: Vec3::Z,
        poids: 1.0,
    };
    let n = 200_000;
    let t0 = Instant::now();
    let mut acc = 0.0;
    for i in 0..n {
        let mut e = e;
        e.cible.x += (i % 100) as f32 * 1e-3;
        acc += std::hint::black_box(mcf_anim::resoudre_deux_os(std::hint::black_box(&e)))
            .racine
            .x;
    }
    let solveur = t0.elapsed().as_nanos() as f64 / n as f64;

    // Système ECS : 1 000 chaînes (remontée de hiérarchie comprise), hors propagation des transforms.
    let mut app = app_ik();
    for _ in 0..1000 {
        let s = squelette(app.world_mut());
        app.world_mut().spawn(IkDeuxOs {
            racine: s.bras,
            milieu: s.avant_bras,
            bout: s.main,
            repere: s.racine,
            cible: CibleIk::Entite(s.cible),
            pole: Vec3::NEG_Y,
            poids: 1.0,
            orienter_bout: true,
            ordre: 0,
        });
    }
    app.update();
    let mut sans = Duration::ZERO;
    let mut avec = Duration::ZERO;
    let mut vide = app_ik();
    for _ in 0..1000 {
        squelette(vide.world_mut());
    }
    vide.update();
    for _ in 0..50 {
        let t = Instant::now();
        app.update();
        avec += t.elapsed();
        let t = Instant::now();
        vide.update();
        sans += t.elapsed();
    }
    let par_chaine = (avec.as_nanos() as f64 - sans.as_nanos() as f64) / 50.0 / 1000.0;
    println!(
        "coût : solveur seul {solveur:.0} ns/chaîne ; système ECS {par_chaine:.0} ns/chaîne (1 000 chaînes, \
         différence avec/sans IK sur 50 images, profil dev) [{acc}]"
    );
}
