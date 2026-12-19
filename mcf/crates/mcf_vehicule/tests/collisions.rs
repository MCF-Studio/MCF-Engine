//! Collisions de la caisse avec le décor solide et entre véhicules (spec : `mcf/docs/vehicule-collisions.md`,
//! étapes 1 et 2).
//! Le décor est l'exemple [`SolAvecBoites`] : un sol plan et des murs en boîtes (modèle pour le jeu).
//!
//! Mesure brute : `cargo test -p mcf_vehicule --test collisions -- --nocapture`.

use std::f32::consts::PI;
use std::sync::Arc;
use std::time::Instant;

use bevy::prelude::*;
use mcf_vehicule::fiche::BERLINE;
use mcf_vehicule::{
    Aides, AutreChoc, Boite, Commandes, EntreeVehicule, Fiche, Preferences, SolAvecBoites, Vehicule,
    avancer_monde,
};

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

/// Recouvrement de deux boîtes (m) : la plus faible pénétration sur les 15 axes séparateurs ; 0 si séparées.
fn recouvrement(a: &Boite, b: &Boite) -> f32 {
    let ecart = b.centre - a.centre;
    let (ax, bx) = (a.axes(), b.axes());
    let mut axes: Vec<Vec3> = ax.iter().chain(bx.iter()).copied().collect();
    for x in ax {
        for y in bx {
            let c = x.cross(y);
            if c.length_squared() > 1e-6 {
                axes.push(c.normalize());
            }
        }
    }
    axes.iter()
        .map(|axe| a.rayon_sur(*axe) + b.rayon_sur(*axe) - ecart.dot(*axe).abs())
        .fold(f32::MAX, f32::min)
        .max(0.0)
}

#[test]
fn a_pousse_b_a_l_arret_sans_s_enfoncer() {
    // A roule (6 m/s, gaz à 60 %) vers B arrêté devant lui, boîte au point mort de fait (aucune pédale, sans
    // maintien à l'arrêt) : A rattrape B, le pousse, les caisses ne s'enfoncent pas.
    let f = fiche();
    let longueur = f.dimensions_m[2];
    let mut a = Vehicule::nouveau(f.clone(), Vec3::ZERO, Quat::IDENTITY);
    a.vitesse = a.avant() * 6.0;
    let depart_b = Vec3::new(0.0, 0.0, -(longueur + 4.0));
    let mut b = Vehicule::nouveau(f, depart_b, Quat::IDENTITY);
    let prefs_a = Preferences::default();
    let prefs_b = Preferences {
        aides: Aides {
            maintien_arret: false,
            ..default()
        },
        ..default()
    };
    let gaz = Commandes {
        accelerateur: 0.6,
        ..default()
    };
    let sol = SolAvecBoites::default();
    let mut recouvrement_max = 0.0_f32;
    let mut pas_en_contact = 0;
    let mut vitesse_b_max = 0.0_f32;
    let (mut chocs_a, mut chocs_b) = (0, 0);
    let debut = Instant::now();
    let pas = (4.0 / DT) as u32;
    for _ in 0..pas {
        let mut entrees = [
            EntreeVehicule {
                id: 1,
                vehicule: &mut a,
                commandes: gaz,
                preferences: &prefs_a,
            },
            EntreeVehicule {
                id: 2,
                vehicule: &mut b,
                commandes: Commandes::default(),
                preferences: &prefs_b,
            },
        ];
        avancer_monde(DT, &mut entrees, &sol);
        let r = recouvrement(&a.boite_caisse(), &b.boite_caisse());
        recouvrement_max = recouvrement_max.max(r);
        if r > 0.0 || (a.boite_caisse().centre - b.boite_caisse().centre).length() < longueur + 0.05 {
            pas_en_contact += 1;
        }
        vitesse_b_max = vitesse_b_max.max(b.vitesse.length());
        // A est derrière B (+Z) : A reçoit le choc de B vers +Z, B le reçoit vers −Z.
        if let Some(c) = a.choc {
            assert_eq!(c.autre, AutreChoc::Vehicule(2));
            assert!(c.normale.z > 0.9 && c.impulsion_ns > 0.0, "{c:?}");
            chocs_a += 1;
        }
        if let Some(c) = b.choc {
            assert_eq!(c.autre, AutreChoc::Vehicule(1));
            assert!(c.normale.z < -0.9 && c.impulsion_ns > 0.0, "{c:?}");
            chocs_b += 1;
        }
    }
    assert!(chocs_a > 0 && chocs_a == chocs_b, "chocs {chocs_a} / {chocs_b}");
    let pas_us = debut.elapsed().as_secs_f64() * 1e6 / pas as f64;
    let avance_b = depart_b.z - b.origine().z;
    println!(
        "A pousse B : recouvrement max {recouvrement_max:.4} m, pas en contact {pas_en_contact}, B avance de \
         {avance_b:.2} m, vitesse de B max {vitesse_b_max:.2} m/s, A fin {:.2} m/s, B fin {:.2} m/s, \
         {pas_us:.1} µs par pas (2 véhicules)",
        a.vitesse.length(),
        b.vitesse.length()
    );
    assert_eq!(a.incidents + b.incidents, 0);
    assert!(pas_en_contact > 0, "A n'a pas rattrapé B");
    assert!(recouvrement_max <= 0.02, "recouvrement {recouvrement_max}");
    assert!(avance_b > 2.0, "B doit avancer : {avance_b}");
    // A ne passe pas à travers B : il reste derrière.
    assert!(a.origine().z > b.origine().z + longueur * 0.9);
}

/// Empreinte de l'état (positions, orientations, vitesses) : FNV-1a sur les bits des `f32`.
fn empreinte(vehicules: &[&Vehicule]) -> u64 {
    let mut e: u64 = 0xcbf2_9ce4_8422_2325;
    for v in vehicules {
        let valeurs = [
            v.centre.to_array().as_slice(),
            v.rotation.to_array().as_slice(),
            v.vitesse.to_array().as_slice(),
            v.vitesse_angulaire.to_array().as_slice(),
        ]
        .concat();
        for x in valeurs {
            for octet in x.to_bits().to_le_bytes() {
                e ^= u64::from(octet);
                e = e.wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    e
}

/// Trois véhicules et un mur, 600 pas : A pousse B contre le mur, C arrive de côté. `inverse` : entrées données
/// dans l'ordre inverse (le tri par identifiant doit rendre le même résultat).
fn scene_de_chocs(inverse: bool) -> [Vehicule; 3] {
    let f = fiche();
    let mut a = Vehicule::nouveau(f.clone(), Vec3::ZERO, Quat::IDENTITY);
    a.vitesse = a.avant() * 12.0;
    let mut b = Vehicule::nouveau(f.clone(), Vec3::new(0.3, 0.0, -10.0), Quat::from_rotation_y(0.1));
    // C vient de la droite (avant = −X), vers le point où A rejoint B.
    let mut c = Vehicule::nouveau(f, Vec3::new(14.0, 0.0, -11.0), Quat::from_rotation_y(PI / 2.0));
    c.vitesse = c.avant() * 10.0;
    let sol = SolAvecBoites {
        boites: vec![mur(Vec3::new(0.0, 0.0, -22.0), 0.0, 30.0, 0.4)],
        ..default()
    };
    let prefs = Preferences::default();
    let ca = Commandes {
        accelerateur: 1.0,
        direction: 0.15,
        ..default()
    };
    let cc = Commandes {
        accelerateur: 0.5,
        direction: -0.2,
        ..default()
    };
    for _ in 0..600 {
        let mut entrees = vec![
            EntreeVehicule {
                id: 7,
                vehicule: &mut a,
                commandes: ca,
                preferences: &prefs,
            },
            EntreeVehicule {
                id: 3,
                vehicule: &mut b,
                commandes: Commandes::default(),
                preferences: &prefs,
            },
            EntreeVehicule {
                id: 11,
                vehicule: &mut c,
                commandes: cc,
                preferences: &prefs,
            },
        ];
        if inverse {
            entrees.reverse();
        }
        avancer_monde(DT, &mut entrees, &sol);
    }
    for v in [&a, &b, &c] {
        assert_eq!(v.incidents, 0);
        assert_eq!(v.plans_ignores, 0);
    }
    [a, b, c]
}

/// Empreinte attendue de [`scene_de_chocs`] (Windows, profil dev de `mcf/`). La CI de mise en prod (Linux) doit
/// trouver la même valeur ; sinon : feature `libm` de `bevy_math` (décision de Boss, spec § 4).
/// Changée par E7 (2026-12-19, frottement statique : B est arrêté au départ) ; avant : `0x681c_4d39_dcf5_56bc`.
const EMPREINTE_SCENE: u64 = 0xfaad_3498_460f_780b;

#[test]
fn six_cents_pas_avec_chocs_deux_fois_bit_a_bit() {
    let debut = Instant::now();
    let [a, b, c] = scene_de_chocs(false);
    let duree = debut.elapsed();
    let [a2, b2, c2] = scene_de_chocs(true);
    assert_eq!(a.etat_dynamique(), a2.etat_dynamique());
    assert_eq!(b.etat_dynamique(), b2.etat_dynamique());
    assert_eq!(c.etat_dynamique(), c2.etat_dynamique());
    let e = empreinte(&[&b, &a, &c]);
    println!(
        "scène de chocs : empreinte {e:#018x}, B déplacé de {:.2} m, C fin {:?}, {:.1} µs par pas (3 véhicules)",
        (b.origine() - Vec3::new(0.3, 0.0, -10.0)).length(),
        c.origine(),
        duree.as_secs_f64() * 1e6 / 600.0
    );
    // Il y a bien eu des chocs : B, arrêté au départ, a été poussé.
    assert!((b.origine() - Vec3::new(0.3, 0.0, -10.0)).length() > 1.0);
    assert_eq!(e, EMPREINTE_SCENE, "empreinte {e:#018x}");
}

#[test]
fn choc_contre_un_mur_de_face() {
    // 15 m/s contre un mur : la somme des impulsions reçues vaut à peu près masse × vitesse (arrêt, petit rebond).
    let f = fiche();
    let masse = f.masse_kg;
    let mut v = Vehicule::nouveau(f, Vec3::ZERO, Quat::IDENTITY);
    v.vitesse = v.avant() * 15.0;
    let decor = SolAvecBoites {
        boites: vec![mur(Vec3::new(0.0, 0.0, -12.0), 0.0, 20.0, 0.4)],
        ..default()
    };
    let prefs = Preferences::default();
    let (mut somme, mut plus_fort, mut pas_avec_choc) = (0.0_f32, 0.0_f32, 0);
    let mut premier = None;
    for pas in 0..(2.0 / DT) as u32 {
        v.avancer(DT, Commandes::default(), &prefs, &decor);
        if let Some(c) = v.choc {
            assert_eq!(c.autre, AutreChoc::Decor(0));
            assert!(c.normale.z > 0.99, "{c:?}");
            assert!(
                (c.point.z - (-12.0 + 0.2)).abs() < 0.1,
                "point sur la face du mur : {c:?}"
            );
            somme += c.impulsion_ns;
            plus_fort = plus_fort.max(c.impulsion_ns);
            pas_avec_choc += 1;
            premier.get_or_insert(pas);
        }
    }
    let rapport = somme / (masse * 15.0);
    println!(
        "choc mur de face : somme {somme:.0} N·s (masse × v = {:.0}, rapport {rapport:.3}), plus fort {plus_fort:.0} \
         N·s, {pas_avec_choc} pas avec choc à partir du pas {premier:?}",
        masse * 15.0
    );
    assert!((0.8..=1.3).contains(&rapport), "rapport {rapport}");
    assert!(
        plus_fort > 0.3 * masse * 15.0,
        "le choc doit tenir en peu de pas : {plus_fort}"
    );
}
