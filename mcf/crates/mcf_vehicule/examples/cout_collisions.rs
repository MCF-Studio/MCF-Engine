//! Coût des collisions des véhicules (spec : `mcf/docs/vehicule-collisions.md`, § 6 et § 9) : temps moyen d'un
//! pas fixe (1/64 s, sous-pas compris), un seul cœur, sans rendu. Chiffres bruts, à recopier dans la spec.
//!
//! `cargo run -p mcf_vehicule --example cout_collisions --profile <profil>` (le profil est écrit dans la sortie
//! par l'appelant : dev de `mcf/` = dépendances optimisées, notre code en opt-level 1).

use std::f32::consts::PI;
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

use bevy::math::{Quat, Vec3};
use mcf_vehicule::fiche::BERLINE;
use mcf_vehicule::{
    Aides, Boite, Commandes, EntreeVehicule, Fiche, Preferences, Sol, SolAvecBoites, SolPlan, Vehicule,
    avancer_monde,
};

const DT: f32 = 1.0 / 64.0;
const CHAUFFE: u32 = 64;
const PAS: u32 = 1_280;

fn fiche() -> Arc<Fiche> {
    Arc::new(Fiche::lire(BERLINE.as_bytes()).expect("la berline de référence est valide"))
}

/// Un véhicule de la scène et ses commandes.
struct Acteur {
    id: u64,
    vehicule: Vehicule,
    commandes: Commandes,
}

/// Temps moyen d'un pas fixe (µs) pour toute la scène, après une chauffe. Vérifie l'absence d'incident.
fn mesurer(nom: &str, acteurs: &mut [Acteur], preferences: &Preferences, sol: &dyn Sol) -> f64 {
    let avancer = |acteurs: &mut [Acteur]| {
        let mut entrees: Vec<EntreeVehicule> = acteurs
            .iter_mut()
            .map(|a| EntreeVehicule {
                id: a.id,
                vehicule: &mut a.vehicule,
                commandes: a.commandes,
                preferences,
            })
            .collect();
        avancer_monde(DT, &mut entrees, sol);
    };
    for _ in 0..CHAUFFE {
        avancer(acteurs);
    }
    let debut = Instant::now();
    for _ in 0..PAS {
        avancer(black_box(&mut *acteurs));
    }
    let us = debut.elapsed().as_secs_f64() * 1e6 / f64::from(PAS);
    let chocs = acteurs.iter().filter(|a| a.vehicule.choc.is_some()).count();
    let incidents: u32 = acteurs.iter().map(|a| a.vehicule.incidents).sum();
    println!(
        "| {nom} | {} | {us:.1} | {:.1} | {chocs} | {incidents} |",
        acteurs.len(),
        us / acteurs.len() as f64
    );
    us
}

fn acteur(id: u64, origine: Vec3, lacet: f32, commandes: Commandes) -> Acteur {
    Acteur {
        id,
        vehicule: Vehicule::nouveau(fiche(), origine, Quat::from_rotation_y(lacet)),
        commandes,
    }
}

/// Mur posé sur le sol, face avant vers +Z local.
fn mur(pied: Vec3, longueur: f32) -> Boite {
    Boite {
        centre: pied + Vec3::Y * 1.5,
        rotation: Quat::IDENTITY,
        demi: Vec3::new(0.5 * longueur, 1.5, 0.2),
    }
}

fn main() {
    let prefs = Preferences::default();
    let sans_maintien = Preferences {
        aides: Aides {
            maintien_arret: false,
            ..Aides::default()
        },
        ..Preferences::default()
    };
    let plan = SolPlan::default();
    let [largeur, _, longueur] = fiche().dimensions_m;
    let rouler = Commandes {
        accelerateur: 0.5,
        direction: 0.3,
        ..Commandes::default()
    };
    let pousser = Commandes {
        accelerateur: 0.4,
        ..Commandes::default()
    };
    let freiner = Commandes {
        frein: 1.0,
        ..Commandes::default()
    };

    println!(
        "| Scène | Véhicules | µs par pas fixe | µs par véhicule | Véhicules avec choc (dernier pas) | Incidents |"
    );
    println!("|---|---|---|---|---|---|");

    let seul = mesurer(
        "1 véhicule qui roule, sans décor",
        &mut [acteur(1, Vec3::ZERO, 0.0, rouler)],
        &prefs,
        &plan,
    );
    let decor_vide = SolAvecBoites {
        boites: vec![mur(Vec3::new(0.0, 0.0, -500.0), 20.0)],
        ..SolAvecBoites::default()
    };
    mesurer(
        "1 véhicule qui roule, décor sans obstacle proche",
        &mut [acteur(1, Vec3::ZERO, 0.0, rouler)],
        &prefs,
        &decor_vide,
    );
    // Avant de la caisse à 5 cm du mur, gaz : appuyé contre le mur pendant toute la mesure.
    let contre_mur = SolAvecBoites {
        boites: vec![mur(Vec3::new(0.0, 0.0, -0.5 * longueur - 0.25), 20.0)],
        ..SolAvecBoites::default()
    };
    let mur_us = mesurer(
        "1 véhicule appuyé contre un mur (gaz 40 %)",
        &mut [acteur(1, Vec3::ZERO, 0.0, pousser)],
        &prefs,
        &contre_mur,
    );
    let loin = mesurer(
        "2 véhicules arrêtés, à 50 m",
        &mut [
            acteur(1, Vec3::ZERO, 0.0, Commandes::default()),
            acteur(2, Vec3::new(50.0, 0.0, 0.0), 0.0, Commandes::default()),
        ],
        &prefs,
        &plan,
    );
    let proches = mesurer(
        "2 véhicules arrêtés, côte à côte à 0,5 m (paire testée, sans contact)",
        &mut [
            acteur(1, Vec3::ZERO, 0.0, Commandes::default()),
            acteur(2, Vec3::new(largeur + 0.5, 0.0, 0.0), 0.0, Commandes::default()),
        ],
        &prefs,
        &plan,
    );
    // A, gaz, appuie sur B freiné, juste devant lui.
    let contact = mesurer(
        "2 véhicules en contact (A pousse B freiné)",
        &mut [
            acteur(1, Vec3::ZERO, 0.0, pousser),
            acteur(2, Vec3::new(0.0, 0.0, -(longueur + 0.02)), 0.0, freiner),
        ],
        &sans_maintien,
        &plan,
    );

    // 100 véhicules sur une grille de 10 × 10 (20 m) dans 200 × 200 m, caps et volants variés (ordre fixe).
    let mut graine: u32 = 12_345;
    let mut hasard = || {
        graine = graine.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (graine >> 8) as f32 / (1u32 << 24) as f32
    };
    let mut cent: Vec<Acteur> = Vec::with_capacity(100);
    for i in 0..10 {
        for j in 0..10 {
            let origine = Vec3::new(-90.0 + 20.0 * i as f32, 0.0, -90.0 + 20.0 * j as f32);
            let commandes = Commandes {
                accelerateur: 0.2 + 0.5 * hasard(),
                direction: hasard() - 0.5,
                ..Commandes::default()
            };
            cent.push(acteur(
                (i * 10 + j) as u64,
                origine,
                2.0 * PI * hasard(),
                commandes,
            ));
        }
    }
    let cent_us = mesurer(
        "100 véhicules qui roulent dans 200 × 200 m, sans décor",
        &mut cent,
        &prefs,
        &plan,
    );

    println!();
    println!("Écarts (même profil, même passage) :");
    println!(
        "- contacts contre un mur, par véhicule : {:.1} µs par pas fixe",
        mur_us - seul
    );
    println!(
        "- paire proche sans contact : {:.2} µs par pas fixe ; paire en contact : {:.1} µs par pas fixe",
        proches - loin,
        contact - loin
    );
    println!("- 100 véhicules : {:.2} ms par pas fixe", cent_us / 1000.0);
}
