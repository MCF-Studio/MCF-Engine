//! Mesure brute d'un départ pied au plancher (aides de série) : glissement des pneus vu par le son.
//! `cargo test -p mcf_vehicule --test depart -- --nocapture`

use std::sync::Arc;

use bevy::prelude::*;
use mcf_vehicule::fiche::BERLINE;
use mcf_vehicule::{Commandes, Fiche, Preferences, SolPlan, Vehicule};

#[test]
fn depart_pied_au_plancher() {
    let f = Arc::new(Fiche::lire(BERLINE.as_bytes()).expect("berline valide"));
    let mut v = Vehicule::nouveau(f, Vec3::ZERO, Quat::IDENTITY);
    let sol = SolPlan::default();
    let prefs = Preferences::default();
    let dt = 1.0 / 64.0;
    let c = Commandes {
        accelerateur: 1.0,
        ..default()
    };
    for i in 0..(10.0 / dt) as u32 {
        v.avancer(dt, c, &prefs, &sol);
        if i % 8 == 0 {
            let g = v.roues.iter().map(|r| r.glissement).fold(0.0_f32, f32::max);
            let vg = v
                .roues
                .iter()
                .map(|r| {
                    let rayon = v.fiche.essieux[r.essieu].rayon_roue_m;
                    (r.omega * rayon - v.vitesse_avant()).abs()
                })
                .fold(0.0_f32, f32::max);
            println!(
                "MESURE t {:.2} s : {:.0} km/h, {:.0} tr/min, glissement max {:.2}, vitesse de glissement {:.2} m/s",
                i as f32 * dt,
                v.vitesse_avant() * 3.6,
                v.transmission.tr_min(),
                g,
                vg
            );
        }
    }
}
