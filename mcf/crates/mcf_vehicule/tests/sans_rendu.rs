//! E-11 : la simulation des véhicules tourne sans fenêtre ni rendu (serveur dédié) et donne toujours le même
//! résultat. Preuve demandée par le jeu pour le jalon B1 (« Conduire l'Aurex à deux »).
//!
//! - Deux exécutions de 600 pas fixes par l'ECS ([`McfVehiculePlugin`] seul, `MinimalPlugins`) : résultat identique
//!   au bit près.
//! - Le plugin ne change rien à la physique : même résultat, au bit près, qu'une boucle directe sur
//!   [`Vehicule::avancer`] avec le même pas et les mêmes commandes.
//!
//! Limite : même binaire et même plateforme seulement. Linux contre Windows au bit près n'est pas garanti.

use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use mcf_vehicule::fiche::BERLINE;
use mcf_vehicule::{
    Commandes, EtatDynamique, EtatInvalide, Fiche, McfVehiculePlugin, PiloteExterne, Preferences,
    SimulationVehicules, SolPlan, Vehicule, VehiculeSimule,
};

/// Pas fixe : 1/64 s, exact en `Duration` (15 625 000 ns) et en `f32`.
const PAS: Duration = Duration::from_nanos(15_625_000);
const DT: f32 = 1.0 / 64.0;
const PAS_TOTAL: u32 = 600;

/// Commandes du scénario au pas `n` : pose (1 s), pleine accélération (4 s), virage à droite en
/// accélérant (2 s), freinage fort en braquant à gauche (le reste).
fn commandes_au_pas(n: u32) -> Commandes {
    let mut c = Commandes::default();
    match n {
        0..64 => {}
        64..320 => c.accelerateur = 1.0,
        320..448 => {
            c.accelerateur = 0.6;
            c.direction = 0.5;
        }
        _ => {
            c.frein = 0.8;
            c.direction = -0.4;
        }
    }
    c
}

#[derive(Resource, Default)]
struct Compteur(u32);

fn piloter(mut compteur: ResMut<Compteur>, mut vehicules: Query<&mut Commandes>) {
    for mut c in &mut vehicules {
        *c = commandes_au_pas(compteur.0);
    }
    compteur.0 += 1;
}

fn fiche() -> Arc<Fiche> {
    Arc::new(Fiche::lire(BERLINE.as_bytes()).expect("la berline de référence est valide"))
}

/// État final comparé au bit près : origine, rotation, vitesse.
#[derive(Debug, PartialEq)]
struct Etat {
    origine: [u32; 3],
    rotation: [u32; 4],
    vitesse: [u32; 3],
    transform: [u32; 3],
}

fn bits3(v: Vec3) -> [u32; 3] {
    v.to_array().map(f32::to_bits)
}

fn etat(v: &Vehicule, transform: Vec3) -> Etat {
    Etat {
        origine: bits3(v.origine()),
        rotation: v.rotation.to_array().map(f32::to_bits),
        vitesse: bits3(v.vitesse),
        transform: bits3(transform),
    }
}

/// 600 pas fixes par l'ECS, sans fenêtre ni rendu.
fn par_l_ecs() -> (Etat, Vec3, f32) {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, McfVehiculePlugin))
        .insert_resource(Time::<Fixed>::from_duration(PAS))
        .insert_resource(TimeUpdateStrategy::ManualDuration(PAS))
        .init_resource::<Compteur>()
        .add_systems(FixedUpdate, piloter.before(SimulationVehicules));
    let entite = app
        .world_mut()
        .spawn(VehiculeSimule::nouveau(fiche(), Vec3::ZERO, Quat::IDENTITY))
        .id();
    // Chaque `update` avance le temps virtuel d'un pas ; on compte les pas réellement joués.
    let mut mises_a_jour = 0;
    while app.world().resource::<Compteur>().0 < PAS_TOTAL {
        app.update();
        mises_a_jour += 1;
        assert!(mises_a_jour < 4 * PAS_TOTAL, "le pas fixe ne tourne pas");
    }
    assert_eq!(app.world().resource::<Compteur>().0, PAS_TOTAL);
    let monde = app.world();
    let v = &monde.get::<VehiculeSimule>(entite).expect("véhicule").0;
    let t = monde.get::<Transform>(entite).expect("transform").translation;
    (etat(v, t), v.origine(), v.vitesse_avant())
}

/// Même scénario sans ECS : boucle directe sur `Vehicule::avancer`.
fn en_direct() -> Etat {
    let sol = SolPlan::default();
    let preferences = Preferences::default();
    let mut v = Vehicule::nouveau(fiche(), Vec3::ZERO, Quat::IDENTITY);
    for n in 0..PAS_TOTAL {
        v.avancer(DT, commandes_au_pas(n), &preferences, &sol);
    }
    let o = v.origine();
    etat(&v, o)
}

#[test]
fn six_cents_pas_sans_fenetre_identiques_et_egaux_a_la_boucle_directe() {
    let (a, origine, vitesse) = par_l_ecs();
    let (b, _, _) = par_l_ecs();
    assert_eq!(a, b, "deux exécutions de l'ECS diffèrent");
    assert_eq!(a, en_direct(), "l'ECS diffère de la boucle directe");
    // Le scénario a bien roulé (sinon le test ne prouve rien).
    let distance = Vec2::new(origine.x, origine.z).length();
    assert!(distance > 30.0, "le véhicule n'a roulé que {distance} m");
    println!(
        "600 pas de 1/64 s : origine finale {origine}, distance {distance:.2} m, vitesse avant {:.2} km/h",
        vitesse * 3.6
    );
}

/// Véhicule `PiloteExterne` : le plugin ne l'avance pas et ne touche pas son `Transform`, même pied au plancher ;
/// un véhicule ordinaire de la même scène roule.
#[test]
fn le_plugin_n_avance_pas_un_vehicule_pilote_par_le_jeu() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, McfVehiculePlugin))
        .insert_resource(Time::<Fixed>::from_duration(PAS))
        .insert_resource(TimeUpdateStrategy::ManualDuration(PAS));
    let gaz = Commandes {
        accelerateur: 1.0,
        ..Commandes::default()
    };
    let externe = app
        .world_mut()
        .spawn((
            VehiculeSimule::nouveau(fiche(), Vec3::ZERO, Quat::IDENTITY),
            gaz,
            PiloteExterne,
        ))
        .id();
    let ordinaire = app
        .world_mut()
        .spawn((
            VehiculeSimule::nouveau(fiche(), Vec3::new(10.0, 0.0, 0.0), Quat::IDENTITY),
            gaz,
        ))
        .id();
    let depart = app
        .world()
        .get::<VehiculeSimule>(externe)
        .expect("véhicule")
        .0
        .etat_dynamique();
    for _ in 0..200 {
        app.update();
    }
    let monde = app.world();
    let v = &monde.get::<VehiculeSimule>(externe).expect("véhicule").0;
    assert_eq!(
        v.etat_dynamique(),
        depart,
        "le plugin a avancé un véhicule PiloteExterne"
    );
    assert_eq!(
        monde.get::<Transform>(externe).expect("transform").translation,
        Vec3::ZERO
    );
    let roule = monde
        .get::<VehiculeSimule>(ordinaire)
        .expect("véhicule")
        .0
        .vitesse_avant();
    assert!(roule > 1.0, "le véhicule ordinaire ne roule pas ({roule} m/s)");
}

/// Réconciliation : un véhicule neuf qui reçoit l'instantané d'un autre (en JSON, comme par le réseau) puis rejoue
/// les mêmes commandes finit au bit près au même état, en plein passage de rapport et antipatinage compris.
#[test]
fn restaurer_puis_rejouer_donne_le_meme_etat_au_bit_pres() {
    let sol = SolPlan::default();
    let preferences = Preferences::default();
    let mut source = Vehicule::nouveau(fiche(), Vec3::ZERO, Quat::IDENTITY);
    // Arrêt au milieu de la pleine accélération : passages de rapport et antipatinage en cours.
    let coupure = 200;
    for n in 0..coupure {
        source.avancer(DT, commandes_au_pas(n), &preferences, &sol);
    }
    let instantane = source.etat_dynamique();
    let json = serde_json::to_string(&instantane).expect("instantané en JSON");
    let recu: EtatDynamique = serde_json::from_str(&json).expect("JSON relu");
    assert_eq!(recu, instantane);

    let mut copie = Vehicule::nouveau(fiche(), Vec3::new(50.0, 0.0, -20.0), Quat::from_rotation_y(1.0));
    copie.restaurer(&recu).expect("état valide");
    assert_eq!(copie.etat_dynamique(), instantane);
    for n in coupure..PAS_TOTAL {
        source.avancer(DT, commandes_au_pas(n), &preferences, &sol);
        copie.avancer(DT, commandes_au_pas(n), &preferences, &sol);
    }
    assert_eq!(etat(&copie, copie.origine()), etat(&source, source.origine()));
    assert_eq!(copie.etat_dynamique(), source.etat_dynamique());
}

/// Un état venu du réseau est validé avant toute écriture : refusé = véhicule inchangé.
#[test]
fn restaurer_refuse_un_etat_invalide_sans_rien_changer() {
    let mut v = Vehicule::nouveau(fiche(), Vec3::ZERO, Quat::IDENTITY);
    let bon = v.etat_dynamique();
    let refuse = |v: &mut Vehicule, e: &EtatDynamique| {
        let avant = v.etat_dynamique();
        let r = v.restaurer(e);
        assert_eq!(v.etat_dynamique(), avant, "un état refusé a changé le véhicule");
        r
    };

    let mut e = bon.clone();
    e.roues.pop();
    assert!(matches!(
        refuse(&mut v, &e),
        Err(EtatInvalide::NombreDeRoues { .. })
    ));
    let mut e = bon.clone();
    e.vitesse.x = f32::NAN;
    assert!(matches!(refuse(&mut v, &e), Err(EtatInvalide::NonFini(_))));
    let mut e = bon.clone();
    e.rotation = Quat::from_xyzw(0.0, 0.0, 0.0, 2.0);
    assert!(matches!(refuse(&mut v, &e), Err(EtatInvalide::NonFini(_))));
    let mut e = bon.clone();
    e.roues[0].omega = f32::INFINITY;
    assert!(matches!(refuse(&mut v, &e), Err(EtatInvalide::NonFini(_))));
    let mut e = bon.clone();
    e.antipatinage = 1.5;
    assert!(matches!(refuse(&mut v, &e), Err(EtatInvalide::NonFini(_))));
    let mut e = bon.clone();
    e.transmission.rapport = 99;
    assert!(matches!(refuse(&mut v, &e), Err(EtatInvalide::Transmission)));
    // Champs privés de la transmission : seulement par le JSON (comme un paquet piégé).
    let mut j: serde_json::Value = serde_json::to_value(&bon).expect("JSON");
    j["transmission"]["attente_sens"] = serde_json::json!(-1.0);
    let e: EtatDynamique = serde_json::from_value(j).expect("JSON relu");
    assert!(matches!(refuse(&mut v, &e), Err(EtatInvalide::Transmission)));

    assert_eq!(v.restaurer(&bon), Ok(()));
}
