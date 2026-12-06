//! E-14 : un choc ne fait pas rebondir le véhicule dans tous les sens (retour d'Aroun, 2026-12-05 : « quand on a un
//! accident, la physique est très bizarre, on rebondit dans tous les sens »).
//!
//! Mesure brute : `cargo test -p mcf_vehicule --test chocs -- --nocapture`.

use std::f32::consts::PI;
use std::sync::Arc;

use bevy::prelude::*;
use mcf_vehicule::fiche::BERLINE;
use mcf_vehicule::{Commandes, Fiche, Preferences, SolPlan, Vehicule};

const DT: f32 = 1.0 / 64.0;

fn fiche() -> Arc<Fiche> {
    Arc::new(Fiche::lire(BERLINE.as_bytes()).expect("la berline de référence est valide"))
}

/// Résultat d'une chute libre sur un sol plat, sans commande.
struct Chute {
    /// Plus forte vitesse verticale vers le haut après le premier contact (m/s).
    remontee_max: f32,
    /// Vitesse verticale juste avant le premier contact (m/s, négative).
    impact: f32,
    /// Rebonds francs : passages de la descente à la montée à plus de 0,3 m/s.
    rebonds: u32,
    /// Vitesse angulaire maximale après le premier contact (rad/s).
    rotation_max: f32,
    /// Vitesse et vitesse angulaire à la fin (m/s, rad/s).
    fin: (f32, f32),
}

fn chute(rotation: Quat, hauteur_chute: f32, vitesse: Vec3) -> Chute {
    let f = fiche();
    let hauteur = f.dimensions_m[1];
    // Point le plus bas de la caisse retournée : le toit ; sur les roues : le bas des pneus (origine ≈ sol).
    let y = if (rotation * Vec3::Y).y < 0.0 {
        hauteur + hauteur_chute
    } else {
        hauteur_chute
    };
    let mut v = Vehicule::nouveau(f, Vec3::new(0.0, y, 0.0), rotation);
    v.vitesse = vitesse;
    let sol = SolPlan::default();
    let prefs = Preferences::default();
    let (mut touche, mut impact, mut remontee_max, mut rebonds, mut rotation_max) =
        (false, 0.0_f32, 0.0_f32, 0, 0.0_f32);
    let mut vy_avant = v.vitesse.y;
    for _ in 0..(6.0 / DT) as u32 {
        v.avancer(DT, Commandes::default(), &prefs, &sol);
        let vy = v.vitesse.y;
        if !touche && vy > vy_avant + 0.05 {
            touche = true;
            impact = vy_avant;
        }
        if touche {
            remontee_max = remontee_max.max(vy);
            rotation_max = rotation_max.max(v.vitesse_angulaire.length());
            if vy_avant <= 0.0 && vy > 0.3 {
                rebonds += 1;
            }
        }
        vy_avant = vy;
    }
    Chute {
        remontee_max,
        impact,
        rebonds,
        rotation_max,
        fin: (v.vitesse.length(), v.vitesse_angulaire.length()),
    }
}

fn afficher(nom: &str, c: &Chute) {
    println!(
        "MESURE {nom} : impact {:.2} m/s, remontée max {:.2} m/s, rebonds {}, rotation max {:.2} rad/s, fin {:.3} m/s / {:.3} rad/s",
        c.impact, c.remontee_max, c.rebonds, c.rotation_max, c.fin.0, c.fin.1
    );
}

#[test]
fn chute_sur_le_toit_sans_rebond() {
    let c = chute(Quat::from_rotation_z(PI), 1.0, Vec3::ZERO);
    afficher("toit, chute de 1 m", &c);
    assert!(c.impact < -3.0, "la chute n'a pas eu lieu : {}", c.impact);
    assert!(
        c.remontee_max < 0.15 * -c.impact,
        "rebond : remontée {} pour un impact {}",
        c.remontee_max,
        c.impact
    );
    assert!(c.rebonds == 0, "{} rebonds", c.rebonds);
    assert!(c.fin.0 < 0.05 && c.fin.1 < 0.05, "pas immobile : {:?}", c.fin);
}

#[test]
fn chute_sur_le_flanc_sans_rebond() {
    let c = chute(Quat::from_rotation_z(PI * 0.5), 1.0, Vec3::ZERO);
    afficher("flanc, chute de 1 m", &c);
    assert!(
        c.remontee_max < 0.15 * -c.impact,
        "rebond : remontée {} pour un impact {}",
        c.remontee_max,
        c.impact
    );
    assert!(c.rebonds == 0, "{} rebonds", c.rebonds);
}

#[test]
fn chute_sur_les_roues_amortie() {
    let c = chute(Quat::IDENTITY, 1.5, Vec3::ZERO);
    afficher("roues, chute de 1,5 m", &c);
    assert!(
        c.remontee_max < 0.3 * -c.impact,
        "rebond : remontée {} pour un impact {}",
        c.remontee_max,
        c.impact
    );
    assert!(c.rebonds <= 1, "{} rebonds", c.rebonds);
}

#[test]
fn tonneau_qui_glisse_s_arrete() {
    // Caisse sur le toit qui arrive à 15 m/s : elle glisse et s'arrête, sans partir en toupie ni décoller.
    let c = chute(Quat::from_rotation_z(PI), 0.05, Vec3::new(0.0, 0.0, -15.0));
    afficher("toit qui glisse à 15 m/s", &c);
    assert!(c.remontee_max < 1.0, "décolle : {}", c.remontee_max);
    assert!(c.rotation_max < 3.0, "toupie : {} rad/s", c.rotation_max);
    assert!(c.fin.0 < 0.5, "glisse encore : {:?}", c.fin);
}
