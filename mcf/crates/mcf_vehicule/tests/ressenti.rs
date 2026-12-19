//! Critères de ressenti de l'étape 1 (`docs/vehicule.md`), sur la berline de référence. Cibles provisoires : les
//! fiches du jeu ne sont pas encore validées par Aroun.

use std::sync::Arc;

use bevy::math::{Quat, Vec3, ops};
use mcf_vehicule::fiche::BERLINE;
use mcf_vehicule::{Commandes, Fiche, ModeBoite, Preferences, SolHauteur, SolPlan, Vehicule};

const DT: f32 = 1.0 / 64.0;

fn berline() -> Vehicule {
    let fiche = Arc::new(Fiche::lire(BERLINE.as_bytes()).expect("fiche"));
    Vehicule::nouveau(fiche, Vec3::ZERO, Quat::IDENTITY)
}

/// Laisse le véhicule se poser sur ses suspensions.
fn poser(v: &mut Vehicule, sol: &dyn mcf_vehicule::Sol) {
    for _ in 0..(3.0 / DT) as usize {
        v.avancer(DT, Commandes::default(), &Preferences::default(), sol);
    }
}

fn kmh(v: &Vehicule) -> f32 {
    v.vitesse_avant() * 3.6
}

#[test]
fn posee_au_repos_sur_ses_suspensions() {
    let sol = SolPlan::default();
    let mut v = berline();
    poser(&mut v, &sol);
    let o = v.origine();
    assert!(o.y.abs() < 0.05, "origine à {o} (attendu ≈ au sol)");
    assert!(v.roues.iter().all(|r| r.contact), "quatre roues au sol");
    let total: f32 = v.roues.iter().map(|r| r.charge).sum();
    let poids = v.fiche.masse_kg * 9.81;
    assert!(
        (total - poids).abs() / poids < 0.02,
        "charges {total} N pour un poids de {poids} N"
    );
    let avant: f32 = v.roues.iter().filter(|r| r.essieu == 0).map(|r| r.charge).sum();
    assert!(
        (avant / total - 0.6).abs() < 0.03,
        "répartition avant {:.2}",
        avant / total
    );
}

#[test]
fn zero_a_cent_en_boite_auto() {
    let sol = SolPlan::default();
    let mut v = berline();
    poser(&mut v, &sol);
    let c = Commandes {
        accelerateur: 1.0,
        ..Default::default()
    };
    let mut t = 0.0;
    while kmh(&v) < 100.0 && t < 30.0 {
        v.avancer(DT, c, &Preferences::default(), &sol);
        t += DT;
    }
    println!("0 → 100 km/h : {t:.2} s, rapport {}", v.transmission.rapport);
    assert!(
        (8.0..=10.0).contains(&t),
        "0 → 100 km/h en {t:.2} s (attendu 9 ± 1)"
    );
    assert!(v.transmission.rapport >= 3, "la boîte auto est montée");
}

#[test]
fn freinage_cent_a_zero() {
    let sol = SolPlan::default();
    let mut v = berline();
    poser(&mut v, &sol);
    let lance = Commandes {
        accelerateur: 1.0,
        ..Default::default()
    };
    while kmh(&v) < 100.0 {
        v.avancer(DT, lance, &Preferences::default(), &sol);
    }
    let depart = v.centre;
    let frein = Commandes {
        frein: 1.0,
        ..Default::default()
    };
    let mut t = 0.0;
    while v.vitesse_avant() > 0.05 && t < 20.0 {
        v.avancer(DT, frein, &Preferences::default(), &sol);
        t += DT;
    }
    let d = (v.centre - depart).length();
    println!("100 → 0 km/h : {d:.1} m en {t:.2} s");
    assert!(
        (36.0..=40.0).contains(&d),
        "freinage 100 → 0 en {d:.1} m (attendu 36 à 40)"
    );
    assert!(v.avant().dot(Vec3::NEG_Z) > 0.99, "freinage en ligne droite");
}

#[test]
fn diametre_de_braquage() {
    let sol = SolPlan::default();
    let mut v = berline();
    poser(&mut v, &sol);
    let c = Commandes {
        accelerateur: 0.15,
        direction: 1.0,
        ..Default::default()
    };
    // Lancé lentement, braqué à fond, puis on relève les positions sur un tour.
    for _ in 0..(8.0 / DT) as usize {
        v.avancer(DT, c, &Preferences::default(), &sol);
    }
    // Diamètre entre trottoirs : celui que décrit la roue avant extérieure (à gauche, en tournant à droite).
    let exterieure = v
        .roues
        .iter()
        .position(|r| r.essieu == 0 && r.cote < 0.0)
        .expect("roue avant gauche");
    let mut points = Vec::new();
    for _ in 0..(20.0 / DT) as usize {
        v.avancer(DT, c, &Preferences::default(), &sol);
        points.push(v.origine() + v.rotation * v.centre_roue(exterieure));
    }
    let (min, max) = points
        .iter()
        .fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
    let diametre = 0.5 * ((max.x - min.x) + (max.z - min.z));
    println!("diamètre de braquage {diametre:.2} m à {:.1} km/h", kmh(&v));
    assert!(
        (10.5..=12.5).contains(&diametre),
        "diamètre {diametre:.2} m (attendu 11 à 12)"
    );
}

#[test]
fn immobile_a_l_arret_sur_le_plat_et_en_pente() {
    let plat = SolPlan::default();
    let mut v = berline();
    poser(&mut v, &plat);
    for _ in 0..(10.0 / DT) as usize {
        v.avancer(DT, Commandes::default(), &Preferences::default(), &plat);
        assert!(
            v.vitesse.length() < 0.01,
            "vitesse {} m/s sur le plat",
            v.vitesse.length()
        );
    }
    // Pente de 10 % (le sol monte vers −Z), frein à main serré, sans aide de maintien.
    let pente = SolHauteur {
        hauteur: |_x: f32, z: f32| -0.1 * z,
        adherence: 1.0,
    };
    let mut prefs = Preferences::default();
    prefs.aides.maintien_arret = false;
    let mut v = berline();
    let c = Commandes {
        frein_a_main: 1.0,
        ..Default::default()
    };
    for _ in 0..(3.0 / DT) as usize {
        v.avancer(DT, c, &prefs, &pente);
    }
    let depart = v.centre;
    for _ in 0..(10.0 / DT) as usize {
        v.avancer(DT, c, &prefs, &pente);
        assert!(
            v.vitesse.length() < 0.01,
            "vitesse {} m/s en pente",
            v.vitesse.length()
        );
    }
    assert!(
        (v.centre - depart).length() < 0.05,
        "glissé de {} m",
        (v.centre - depart).length()
    );
}

#[test]
fn frein_moteur_plus_fort_en_rapport_court() {
    let sol = SolPlan::default();
    let ralentir = |rapport: i32| {
        let mut v = berline();
        poser(&mut v, &sol);
        let prefs = Preferences {
            boite: ModeBoite::Manuelle,
            ..Default::default()
        };
        // Lancé à 60 km/h dans le rapport voulu.
        let mut c = Commandes {
            accelerateur: 1.0,
            rapport: Some(1),
            ..Default::default()
        };
        while kmh(&v) < 60.0 {
            let r = if kmh(&v) > 35.0 { rapport.max(2) } else { 1 };
            c.rapport = Some(r.min(rapport.max(1)));
            v.avancer(DT, c, &prefs, &sol);
        }
        c.rapport = Some(rapport);
        c.accelerateur = 0.0;
        for _ in 0..(1.0 / DT) as usize {
            v.avancer(DT, c, &prefs, &sol);
        }
        let avant = v.vitesse_avant();
        for _ in 0..(3.0 / DT) as usize {
            v.avancer(DT, c, &prefs, &sol);
        }
        avant - v.vitesse_avant()
    };
    let court = ralentir(2);
    let long = ralentir(5);
    println!("perte de vitesse en 3 s pied levé : 2e {court:.2} m/s, 5e {long:.2} m/s");
    assert!(court > long * 1.5, "frein moteur 2e {court:.2} vs 5e {long:.2}");
}

#[test]
fn pas_de_divergence_en_conduite_aleatoire() {
    let sol = SolHauteur {
        hauteur: |x: f32, z: f32| 0.4 * ops::sin(x * 0.07) * ops::cos(z * 0.05) + 0.15 * ops::sin(z * 0.6),
        adherence: 1.0,
    };
    let mut v = berline();
    let mut etat = 12345_u32;
    let mut hasard = || {
        etat ^= etat << 13;
        etat ^= etat >> 17;
        etat ^= etat << 5;
        (etat >> 8) as f32 / 16_777_216.0
    };
    let mut c = Commandes::default();
    for i in 0..(600.0 / DT) as usize {
        if i % 64 == 0 {
            c = Commandes {
                accelerateur: hasard(),
                frein: if hasard() > 0.8 { hasard() } else { 0.0 },
                direction: hasard() * 2.0 - 1.0,
                frein_a_main: if hasard() > 0.95 { 1.0 } else { 0.0 },
                ..Default::default()
            };
        }
        v.avancer(DT, c, &Preferences::default(), &sol);
    }
    assert_eq!(v.incidents, 0, "divergences");
    assert!(v.centre.is_finite());
}

#[test]
fn traction_propulsion_et_quatre_roues_motrices() {
    let sol = SolPlan::default();
    let c = Commandes {
        accelerateur: 1.0,
        ..Default::default()
    };
    for (nom, parts) in [
        ("traction", [1.0, 0.0]),
        ("propulsion", [0.0, 1.0]),
        ("4×4", [0.4, 0.6]),
    ] {
        let mut v = berline();
        v.regler_transmission(&parts).expect("répartition valide");
        poser(&mut v, &sol);
        let mut t = 0.0;
        while kmh(&v) < 100.0 && t < 30.0 {
            v.avancer(DT, c, &Preferences::default(), &sol);
            t += DT;
        }
        println!("{nom} : 0 → 100 km/h en {t:.2} s");
        assert!((7.0..=10.5).contains(&t), "{nom} : 0 → 100 en {t:.2} s");
        assert!(
            v.avant().dot(Vec3::NEG_Z) > 0.99,
            "{nom} : accélère en ligne droite"
        );
    }
    // Changement en roulant : la vitesse est conservée, la nouvelle répartition est appliquée.
    let mut v = berline();
    poser(&mut v, &sol);
    while kmh(&v) < 50.0 {
        v.avancer(DT, c, &Preferences::default(), &sol);
    }
    let avant = kmh(&v);
    v.regler_transmission(&[0.0, 1.0]).expect("propulsion");
    assert_eq!(kmh(&v), avant);
    assert_eq!((v.fiche.part_couple(0), v.fiche.part_couple(1)), (0.0, 1.0));
    v.avancer(DT, c, &Preferences::default(), &sol);
    assert!(kmh(&v) > avant, "accélère toujours après le changement");
    assert!(
        v.regler_transmission(&[0.0, 0.0]).is_err(),
        "aucun essieu moteur : refusé"
    );
    assert!(
        v.regler_transmission(&[1.0]).is_err(),
        "mauvais nombre d'essieux : refusé"
    );
}

/// Virage serré au gaz (la conduite automatique de la démo) : aucune roue motrice ne patine et la boîte auto ne
/// « pompe » pas (elle rétrogradait en cascade jusqu'en 1re à 67 km/h, la roue intérieure partait en arrière).
#[test]
fn virage_au_gaz_sans_patinage() {
    let sol = SolPlan::default();
    let mut v = berline();
    poser(&mut v, &sol);
    let mut t = 0.0;
    let mut pire: f32 = 0.0;
    let mut passages = 0;
    let mut rapport = v.transmission.rapport_vise;
    while t < 16.0 {
        let c = Commandes {
            accelerateur: if t < 6.0 { 1.0 } else { 0.4 },
            direction: if t > 6.0 { 0.35 } else { 0.0 },
            ..Default::default()
        };
        v.avancer(DT, c, &Preferences::default(), &sol);
        t += DT;
        if t > 6.0 {
            if v.transmission.rapport_vise != rapport {
                passages += 1;
                rapport = v.transmission.rapport_vise;
            }
            assert!(
                !(kmh(&v) > 40.0 && rapport <= 1),
                "1re demandée à {:.0} km/h (t = {t:.1} s)",
                kmh(&v)
            );
        }
        if t > 9.0 {
            let sol_v = v.vitesse_avant().abs().max(1.0);
            for r in v.roues.iter().filter(|r| v.fiche.essieux[r.essieu].moteur) {
                let rr = v.fiche.essieux[r.essieu].rayon_roue_m;
                pire = pire.max(r.omega * rr / sol_v);
            }
        }
        if (t * 2.0).fract() < DT * 2.0 && t > 6.0 {
            let roues: Vec<String> = v
                .roues
                .iter()
                .map(|r| {
                    format!(
                        "[e{} {:+} {} ωr {:.1} fz {:.0} g {:.2}]",
                        r.essieu,
                        r.cote,
                        if r.contact { "sol" } else { "air" },
                        r.omega * v.fiche.essieux[r.essieu].rayon_roue_m,
                        r.charge,
                        r.glissement
                    )
                })
                .collect();
            println!(
                "t {t:5.1} {:5.1} km/h rapport {} {:4.0} tr/min {}",
                kmh(&v),
                v.transmission.rapport,
                v.transmission.tr_min(),
                roues.join(" ")
            );
        }
    }
    println!(
        "pire rapport vitesse de roue motrice / vitesse : {pire:.2}, {passages} passages dans le virage"
    );
    assert!(
        passages <= 3,
        "la boîte pompe : {passages} passages en 10 s de virage"
    );
    assert!(
        pire < 1.35,
        "roue motrice qui patine : {pire:.2} × la vitesse du véhicule"
    );
}

/// Frottement statique (C-2026-12-19-E7) : frein à main serré, sans aide de maintien, pentes de 5 % et 15 %, avant
/// vers le haut puis vers le bas. Après 3 s pour se poser : moins de 1 cm en 60 s, et aucune vibration (vitesse
/// de la caisse sous 1 mm/s et vitesse angulaire sous 0,01 rad/s pendant les 60 s). Avant E7 : 6,2 cm en 60 s à 5 %.
#[test]
fn frein_a_main_immobile_en_pente_5_et_15_pourcent() {
    let mut prefs = Preferences::default();
    prefs.aides.maintien_arret = false;
    let c = Commandes {
        frein_a_main: 1.0,
        ..Default::default()
    };
    for pente_pc in [5.0_f32, 15.0, -5.0, -15.0] {
        let k = pente_pc / 100.0;
        let sol = SolHauteur {
            hauteur: move |_x: f32, z: f32| -k * z,
            adherence: 1.0,
        };
        let mut v = berline();
        for _ in 0..(3.0 / DT) as usize {
            v.avancer(DT, c, &prefs, &sol);
        }
        let depart = v.centre;
        let (mut v_max, mut w_max) = (0.0_f32, 0.0_f32);
        for _ in 0..(60.0 / DT) as usize {
            v.avancer(DT, c, &prefs, &sol);
            v_max = v_max.max(v.vitesse.length());
            w_max = w_max.max(v.vitesse_angulaire.length());
        }
        let derive = (v.centre - depart).length();
        println!(
            "pente {pente_pc:+} % : dérive {:.3} mm en 60 s, vitesse max {:.4} mm/s, rotation max {:.5} rad/s",
            derive * 1000.0,
            v_max * 1000.0,
            w_max
        );
        assert!(derive < 0.01, "pente {pente_pc} % : glissé de {derive} m en 60 s");
        assert!(
            v_max < 0.001,
            "pente {pente_pc} % : vitesse {v_max} m/s (vibration ?)"
        );
        assert!(
            w_max < 0.01,
            "pente {pente_pc} % : rotation {w_max} rad/s (vibration ?)"
        );
    }
}

/// Au-delà de l'adhérence (pente de 15 %, sol presque sans adhérence), la voiture au frein à main glisse : le
/// frottement statique est borné par μ Fz, et le passage vers la glissade se fait sans à-coup.
#[test]
fn frein_a_main_glisse_au_dela_de_l_adherence() {
    let mut prefs = Preferences::default();
    prefs.aides.maintien_arret = false;
    let c = Commandes {
        frein_a_main: 1.0,
        ..Default::default()
    };
    let sol = SolHauteur {
        hauteur: |_x: f32, z: f32| -0.15 * z,
        adherence: 0.05,
    };
    let mut v = berline();
    let depart = v.centre;
    let mut avant = v.vitesse;
    let mut pire_saut: f32 = 0.0;
    for n in 0..(10.0 / DT) as usize {
        v.avancer(DT, c, &prefs, &sol);
        // Accélération horizontale de la caisse le long de la pente (après la pose : 1 s).
        if n as f32 * DT > 1.0 {
            pire_saut = pire_saut.max((v.vitesse.z - avant.z).abs() / DT);
        }
        avant = v.vitesse;
    }
    let parcouru = (v.centre - depart).length();
    println!("glissade : {parcouru:.2} m en 10 s, accélération max {pire_saut:.2} m/s²");
    assert!(
        parcouru > 1.0,
        "la voiture reste en place ({parcouru} m) sur un sol sans adhérence"
    );
    // Pente de 15 % : g sin θ ≈ 1,46 m/s² ; aucune pointe d'effort au-delà.
    assert!(
        pire_saut < 2.0,
        "accélération de {pire_saut} m/s² : saut d'effort"
    );
}

/// Mesure (pas de seuil) de la tenue en roulage, pour comparer avant / après E7 : virage au gaz de la démo
/// (16 s), puis freinage jusqu'à l'arrêt. Le frottement statique ne doit rien changer avant l'arrêt.
#[test]
fn mesure_virage_puis_arret() {
    let sol = SolPlan::default();
    let mut v = berline();
    poser(&mut v, &sol);
    let mut t = 0.0;
    while t < 16.0 {
        let c = Commandes {
            accelerateur: if t < 6.0 { 1.0 } else { 0.4 },
            direction: if t > 6.0 { 0.35 } else { 0.0 },
            ..Default::default()
        };
        v.avancer(DT, c, &Preferences::default(), &sol);
        t += DT;
    }
    println!(
        "virage 16 s : centre ({:.4}, {:.4}) m, {:.3} km/h, lacet {:.5} rad/s",
        v.centre.x,
        v.centre.z,
        kmh(&v),
        v.vitesse_angulaire.y
    );
    let mut arret = None;
    while t < 30.0 {
        // Pédale relâchée sous 1 km/h : en boîte auto, le frein à l'arrêt passe en marche arrière.
        let c = Commandes {
            frein: if arret.is_none() && kmh(&v).abs() > 1.0 {
                0.6
            } else {
                0.0
            },
            ..Default::default()
        };
        v.avancer(DT, c, &Preferences::default(), &sol);
        t += DT;
        if arret.is_none() && v.vitesse.length() < 0.01 {
            arret = Some(t);
        }
    }
    println!(
        "freinage : arrêt à {:?} s, centre ({:.4}, {:.4}) m, vitesse finale {:.5} m/s",
        arret,
        v.centre.x,
        v.centre.z,
        v.vitesse.length()
    );
}

/// Tenue latérale (E7, ajout de Boss) : voiture garée en travers d'une pente de 15 % (le sol monte vers +X puis
/// vers −X), frein à main serré : moins de 1 cm en 60 s, sans vibration. Puis, sol presque sans adhérence : elle
/// glisse de côté.
#[test]
fn en_travers_d_une_pente_de_15_pourcent() {
    let mut prefs = Preferences::default();
    prefs.aides.maintien_arret = false;
    let c = Commandes {
        frein_a_main: 1.0,
        ..Default::default()
    };
    for (k, adherence) in [(0.15_f32, 1.0_f32), (-0.15, 1.0), (0.15, 0.05)] {
        let sol = SolHauteur {
            hauteur: move |x: f32, _z: f32| k * x,
            adherence,
        };
        let mut v = berline();
        for _ in 0..(3.0 / DT) as usize {
            v.avancer(DT, c, &prefs, &sol);
        }
        let depart = v.centre;
        let (mut v_max, mut w_max) = (0.0_f32, 0.0_f32);
        for _ in 0..(60.0 / DT) as usize {
            v.avancer(DT, c, &prefs, &sol);
            v_max = v_max.max(v.vitesse.length());
            w_max = w_max.max(v.vitesse_angulaire.length());
        }
        let derive = (v.centre - depart).length();
        println!(
            "en travers {:+} %, adhérence {adherence} : dérive {:.3} mm en 60 s, vitesse max {:.4} mm/s, rotation max {:.5} rad/s",
            k * 100.0,
            derive * 1000.0,
            v_max * 1000.0,
            w_max
        );
        if adherence < 0.5 {
            assert!(
                derive > 1.0,
                "aucune glissade de côté ({derive} m) sur un sol sans adhérence"
            );
        } else {
            assert!(derive < 0.01, "en travers {k} : glissé de {derive} m en 60 s");
            assert!(
                v_max < 0.001,
                "en travers {k} : vitesse {v_max} m/s (vibration ?)"
            );
            assert!(
                w_max < 0.01,
                "en travers {k} : rotation {w_max} rad/s (vibration ?)"
            );
        }
    }
}

/// Borne combinée (E7, retour de Boss) : voiture en diagonale à 45° sur une pente de 15 %, quatre roues freinées
/// par l'aide de maintien (même rapport d'effort par roue ; la pédale de frein, en boîte auto à l'arrêt, passe en
/// marche arrière). Chaque roue doit tenir tan θ = 0,15 de sa charge, soit 0,106 par
/// composante. Adhérence μ · sol = 0,13 : des bornes séparées tiendraient (0,106 < 0,13), la borne de la norme
/// (0,15 > 0,13) fait glisser. À 0,20 : elle tient.
#[test]
fn en_diagonale_la_borne_porte_sur_la_norme() {
    let prefs = Preferences::default();
    let c = Commandes::default();
    let mu = berline().fiche.pneu.adherence;
    for (mu_sol, doit_glisser) in [(0.20_f32, false), (0.13, true)] {
        let sol = SolHauteur {
            hauteur: |x: f32, z: f32| 0.15 * (x + z) * std::f32::consts::FRAC_1_SQRT_2,
            adherence: mu_sol / mu,
        };
        let mut v = berline();
        for _ in 0..(3.0 / DT) as usize {
            v.avancer(DT, c, &prefs, &sol);
        }
        let depart = v.centre;
        for _ in 0..(20.0 / DT) as usize {
            v.avancer(DT, c, &prefs, &sol);
        }
        let derive = (v.centre - depart).length();
        println!("diagonale, μ · sol = {mu_sol} : {:.3} m en 20 s", derive);
        if doit_glisser {
            assert!(
                derive > 1.0,
                "μ · sol = {mu_sol} : tient ({derive} m) au-delà de l'adhérence combinée"
            );
        } else {
            assert!(derive < 0.01, "μ · sol = {mu_sol} : glissé de {derive} m");
        }
    }
}
