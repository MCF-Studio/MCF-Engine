//! Collisions de la caisse avec le décor solide (spec : `mcf/docs/vehicule-collisions.md`, étape 1).
//! Le décor est l'exemple [`SolAvecBoites`] : un sol plan et des murs en boîtes (modèle pour le jeu).
//!
//! Mesure brute : `cargo test -p mcf_vehicule --test collisions -- --nocapture`.

use std::f32::consts::PI;
use std::sync::Arc;
use std::time::Instant;

use bevy::prelude::*;
use mcf_vehicule::fiche::BERLINE;
use mcf_vehicule::{Boite, Commandes, Fiche, Preferences, SolAvecBoites, Vehicule};

const DT: f32 = 1.0 / 64.0;

fn fiche() -> Arc<Fiche> {
    Arc::new(Fiche::lire(BERLINE.as_bytes()).expect("la berline de référence est valide"))
}

/// Mur posé sur le sol : centre au sol en `pied`, tourné de `lacet` autour de Y ; sa face avant regarde +Z local.
fn mur(pied: Vec3, lacet: f32, longueur: f32, epaisseur: f32) -> Boite {
    Boite {
        centre: pied + Vec3::Y * 1.5,
        rotation: Quat::from_rotation_y(lacet),
        demi: Vec3::new(0.5 * longueur, 1.5, 0.5 * epaisseur),
    }
}

/// Bilan d'un essai contre un mur.
#[derive(Debug)]
struct Bilan {
    /// Enfoncement maximal d'un coin de la caisse derrière la face du mur (m).
    enfoncement_max: f32,
    /// Vitesse d'éloignement maximale du mur après le premier contact (m/s).
    rebond_max: f32,
    /// Le centre de la caisse est passé derrière la face du mur.
    traverse: bool,
    /// Vitesse 0,1 s après le premier contact (m/s).
    vitesse_apres_choc: f32,
    /// Vitesse à la fin (m/s).
    vitesse_fin: f32,
    /// Centre à la fin.
    centre_fin: Vec3,
    /// Temps moyen d'un pas fixe (µs, profil de la compilation).
    pas_us: f64,
}

/// Lance la berline (avant = −Z) à `vitesse` m/s depuis l'origine, sans commande, contre `m`.
fn essai(m: Boite, vitesse: f32, duree_s: f32) -> Bilan {
    let mut v = Vehicule::nouveau(fiche(), Vec3::ZERO, Quat::IDENTITY);
    v.vitesse = v.avant() * vitesse;
    let decor = SolAvecBoites {
        boites: vec![m],
        ..default()
    };
    let prefs = Preferences::default();
    let normale = m.rotation * Vec3::Z;
    let face = m.centre + normale * m.demi.z;
    let mut bilan = Bilan {
        enfoncement_max: 0.0,
        rebond_max: 0.0,
        traverse: false,
        vitesse_apres_choc: 0.0,
        vitesse_fin: 0.0,
        centre_fin: Vec3::ZERO,
        pas_us: 0.0,
    };
    let mut touche = false;
    let mut pas_depuis_contact = 0;
    let pas = (duree_s / DT) as u32;
    let debut = Instant::now();
    for _ in 0..pas {
        v.avancer(DT, Commandes::default(), &prefs, &decor);
        let enfoncement = v
            .boite_caisse()
            .coins()
            .iter()
            .map(|c| (face - *c).dot(normale))
            .fold(f32::MIN, f32::max);
        if enfoncement > -0.01 {
            touche = true;
        }
        bilan.enfoncement_max = bilan.enfoncement_max.max(enfoncement);
        if touche {
            pas_depuis_contact += 1;
            if pas_depuis_contact == (0.1 / DT) as u32 {
                bilan.vitesse_apres_choc = v.vitesse.length();
            }
            bilan.rebond_max = bilan.rebond_max.max(v.vitesse.dot(normale));
        }
        bilan.traverse |= (v.centre - face).dot(normale) < 0.0;
    }
    bilan.pas_us = debut.elapsed().as_secs_f64() * 1e6 / pas as f64;
    bilan.vitesse_fin = v.vitesse.length();
    bilan.centre_fin = v.centre;
    assert!(touche, "la caisse n'a pas atteint le mur : {bilan:?}");
    assert_eq!(v.incidents, 0, "divergence : {bilan:?}");
    assert_eq!(v.plans_ignores, 0, "plans refusés : {bilan:?}");
    bilan
}

#[test]
fn mur_de_face_a_15_m_s_arrete_sans_traverser() {
    let b = essai(mur(Vec3::new(0.0, 0.0, -12.0), 0.0, 20.0, 0.4), 15.0, 3.0);
    println!("mur de face, 15 m/s : {b:?}");
    assert!(!b.traverse, "{b:?}");
    assert!(b.enfoncement_max <= 0.05, "{b:?}");
    assert!(b.rebond_max <= 1.5, "{b:?}");
    assert!(b.vitesse_fin < 0.5, "{b:?}");
}

#[test]
fn mur_a_30_degres_glisse_sans_traverser() {
    // Face du mur tournée de 60° : la trajectoire fait 30° avec le mur. Le glissement part vers +X.
    let b = essai(mur(Vec3::new(0.0, 0.0, -12.0), PI / 3.0, 60.0, 0.4), 15.0, 2.0);
    println!("mur à 30°, 15 m/s : {b:?}");
    assert!(!b.traverse, "{b:?}");
    assert!(b.enfoncement_max <= 0.05, "{b:?}");
    // Après le choc, la caisse garde une bonne part de sa vitesse le long du mur (15 · cos 30° ≈ 13 m/s moins le
    // frottement) ; ensuite les pneus, en dérive de 30°, la freinent : la vitesse finale n'est pas un critère.
    assert!(
        b.vitesse_apres_choc > 5.0,
        "la caisse doit glisser le long du mur : {b:?}"
    );
    assert!(b.centre_fin.x > 2.0, "{b:?}");
}

#[test]
fn mur_de_20_cm_a_40_m_s_pas_de_traversee() {
    let b = essai(mur(Vec3::new(0.0, 0.0, -30.0), 0.0, 20.0, 0.2), 40.0, 2.0);
    println!("mur de 20 cm, 40 m/s : {b:?}");
    assert!(!b.traverse, "{b:?}");
    assert!(b.enfoncement_max <= 0.1, "{b:?}");
}

#[test]
fn vehicule_pose_dans_un_mur_en_sort_doucement() {
    // Avant de la caisse 30 cm dans un mur (apparition ratée) : sortie sans être lancée.
    let f = fiche();
    let demi_longueur = 0.5 * f.dimensions_m[2];
    let m = mur(Vec3::new(0.0, 0.0, -demi_longueur + 0.3 - 0.2), 0.0, 20.0, 0.4);
    let mut v = Vehicule::nouveau(f, Vec3::ZERO, Quat::IDENTITY);
    let decor = SolAvecBoites {
        boites: vec![m],
        ..default()
    };
    let prefs = Preferences::default();
    let face = m.centre.z + m.demi.z;
    let mut vitesse_max = 0.0_f32;
    for _ in 0..(2.0 / DT) as u32 {
        v.avancer(DT, Commandes::default(), &prefs, &decor);
        vitesse_max = vitesse_max.max(v.vitesse.length());
    }
    let enfoncement = v
        .boite_caisse()
        .coins()
        .iter()
        .map(|c| face - c.z)
        .fold(f32::MIN, f32::max);
    println!(
        "posé 30 cm dans un mur : enfoncement final {enfoncement:.4} m, vitesse max {vitesse_max:.3} m/s"
    );
    assert!(enfoncement <= 0.02, "{enfoncement}");
    assert!(vitesse_max <= 2.0, "{vitesse_max}");
}

#[test]
fn sans_decor_rien_ne_change() {
    // Le trait garde sa méthode par défaut : un sol sans obstacle donne le même résultat, bit à bit.
    let prefs = Preferences::default();
    let gaz = Commandes {
        accelerateur: 1.0,
        direction: 0.3,
        ..default()
    };
    let mut a = Vehicule::nouveau(fiche(), Vec3::ZERO, Quat::IDENTITY);
    let mut b = a.clone();
    let plan = mcf_vehicule::SolPlan::default();
    let decor = SolAvecBoites::default();
    for _ in 0..200 {
        a.avancer(DT, gaz, &prefs, &plan);
        b.avancer(DT, gaz, &prefs, &decor);
    }
    assert_eq!(a.etat_dynamique(), b.etat_dynamique());
}
