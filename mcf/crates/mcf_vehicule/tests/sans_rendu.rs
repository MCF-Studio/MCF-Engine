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
    Commandes, Fiche, McfVehiculePlugin, Preferences, SimulationVehicules, SolPlan, Vehicule, VehiculeSimule,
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
