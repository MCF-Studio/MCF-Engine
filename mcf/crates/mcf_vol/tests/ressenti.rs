//! Critères de ressenti de l'étape 2 (spec `mcf/docs/vol.md` § 8), sur le H-5 Sparrow. Chaque test imprime sa mesure
//! brute (`cargo test -p mcf_vol -- --nocapture`).

use std::sync::Arc;

use bevy::math::{Quat, Vec2, Vec3};
use mcf_vehicule::{SolHauteur, SolPlan};
use mcf_vol::atmosphere::densite;
use mcf_vol::{Appareil, CommandesVol, FicheVol, NiveauAide};

const DT: f32 = 1.0 / 120.0;

fn h5() -> Arc<FicheVol> {
    Arc::new(FicheVol::h5_sparrow())
}

fn en_vol(hauteur: f32) -> Appareil {
    Appareil::nouveau(h5(), Vec3::new(0.0, hauteur, 0.0), Quat::IDENTITY, true)
}

fn arret() -> CommandesVol {
    CommandesVol {
        collectif: 0.0,
        turbine: false,
        ..Default::default()
    }
}

/// 1. Posé au repos, plat et pente de 8° : immobile 10 s (après 3 s de mise en appui), aucune vibration.
#[test]
fn pose_immobile_sur_le_plat_et_en_pente() {
    let pente = bevy::math::ops::tan(8.0_f32.to_radians());
    for (nom, sol) in [
        ("plat", Box::new(SolPlan::default()) as Box<dyn mcf_vehicule::Sol>),
        (
            "pente 8° (avant vers le bas)",
            Box::new(SolHauteur {
                hauteur: move |_x: f32, z: f32| pente * z,
                adherence: 1.0,
            }),
        ),
        (
            "pente 8° (de côté)",
            Box::new(SolHauteur {
                hauteur: move |x: f32, _z: f32| pente * x,
                adherence: 1.0,
            }),
        ),
    ] {
        let mut a = Appareil::nouveau(h5(), Vec3::new(0.0, 0.25, 0.0), Quat::IDENTITY, false);
        for _ in 0..360 {
            a.avancer(DT, arret(), NiveauAide::Realiste, sol.as_ref());
        }
        let depart = a.corps.position;
        let mut v_max: f32 = 0.0;
        let mut w_max: f32 = 0.0;
        for _ in 0..1200 {
            a.avancer(DT, arret(), NiveauAide::Realiste, sol.as_ref());
            v_max = v_max.max(a.corps.vitesse.length());
            w_max = w_max.max(a.corps.omega.length());
        }
        let derive = (a.corps.position - depart).length();
        eprintln!(
            "MESURE posé {nom} : dérive {:.2} mm en 10 s, vitesse max {:.2} mm/s, rotation max {:.4} rad/s, contacts {}",
            derive * 1000.0,
            v_max * 1000.0,
            w_max,
            a.mesures.contacts
        );
        assert_eq!(a.mesures.contacts, 4, "{nom}");
        assert!(derive < 0.005, "{nom} : dérive {derive} m");
        assert!(v_max < 0.005 && w_max < 0.005, "{nom} : vibration");
        assert_eq!(a.incidents, 0);
    }
}

/// 2. Stationnaire assisté sans entrée, air calme : dérive < 1 m en 10 s.
#[test]
fn stationnaire_assiste_sans_derive() {
    let sol = SolPlan::default();
    let mut a = en_vol(30.0);
    let depart = a.corps.position;
    let mut ecart_max: f32 = 0.0;
    for _ in 0..1200 {
        a.avancer(DT, CommandesVol::default(), NiveauAide::Assiste, &sol);
        ecart_max = ecart_max.max((a.corps.position - depart).length());
    }
    let avant = a.corps.rotation * Vec3::NEG_Z;
    eprintln!(
        "MESURE stationnaire assisté : écart max {:.3} m, final {:.3} m, cap {:.2}°, collectif {:.3}, palonnier {:.3}, puissance {:.0} kW",
        ecart_max,
        (a.corps.position - depart).length(),
        bevy::math::ops::atan2(avant.x, -avant.z).to_degrees(),
        a.mesures.pilotage.collectif,
        a.mesures.pilotage.palonnier,
        a.mesures.puissance_turbine_w / 1000.0
    );
    assert!(ecart_max < 1.0, "écart {ecart_max} m");
}

/// Collectif du stationnaire assisté à `hauteur` m (patins), après 10 s.
fn collectif_stationnaire(hauteur: f32) -> f32 {
    let sol = SolPlan::default();
    let mut a = en_vol(hauteur);
    for _ in 0..1200 {
        a.avancer(DT, CommandesVol::default(), NiveauAide::Assiste, &sol);
    }
    a.mesures.pilotage.collectif
}

/// 3. Effet de sol : collectif du stationnaire à 1 m < collectif à 30 m.
#[test]
fn effet_de_sol_reduit_le_collectif() {
    let bas = collectif_stationnaire(1.0);
    let haut = collectif_stationnaire(30.0);
    eprintln!("MESURE effet de sol : collectif à 1 m {bas:.4}, à 30 m {haut:.4}");
    assert!(bas < haut - 0.01, "{bas} contre {haut}");
}

/// 4. Montée verticale à pleine puissance, masse maxi, niveau de la mer : 8 à 10 m/s (régime tenu ≥ 97,5 %).
#[test]
fn montee_a_pleine_puissance() {
    let sol = SolPlan::default();
    let mut a = en_vol(30.0);
    a.regler_masse(a.fiche.masse_max_kg);
    let mut collectif = 0.5;
    let mut debut = 0.0;
    let mut regime_min: f32 = 2.0;
    for i in 0..2400 {
        // Le « pilote » du test monte le collectif tant que la turbine tient le régime, le baisse sinon.
        if a.regime_relatif() > 0.975 {
            collectif += 0.3 * DT;
        } else {
            collectif -= 0.5 * DT;
        }
        collectif = f32::clamp(collectif, 0.0, 1.0);
        let c = CommandesVol {
            collectif,
            ..Default::default()
        };
        a.avancer(DT, c, NiveauAide::Intermediaire, &sol);
        if i == 1200 {
            debut = a.corps.position.y;
        }
        if i > 1200 {
            regime_min = regime_min.min(a.regime_relatif());
        }
    }
    let vz = (a.corps.position.y - debut) / 10.0;
    eprintln!(
        "MESURE montée masse maxi : {vz:.2} m/s (de 10 à 20 s), collectif {collectif:.3}, régime min {:.3}, puissance {:.0} kW",
        regime_min,
        a.mesures.puissance_turbine_w / 1000.0
    );
    assert!((8.0..=10.5).contains(&vz), "montée {vz} m/s");
}

/// 5. Vitesse max en palier : 260 à 290 km/h, plafonnée par la puissance et la traînée.
#[test]
fn vitesse_max_en_palier() {
    let sol = SolPlan::default();
    let mut a = en_vol(300.0);
    let mut manche: f32 = 0.2;
    let mut v_moy = 0.0;
    for i in 0..9600 {
        // Le « pilote » pousse le manche tant que le régime et l'altitude tiennent, le relâche sinon.
        let tient = a.regime_relatif() > 0.98 && a.corps.vitesse.y > -1.0 && a.corps.position.y > 280.0;
        manche = (manche + if tient { 0.05 } else { -0.15 } * DT).clamp(0.0, 1.0);
        let c = CommandesVol {
            cyclique: Vec2::new(0.0, manche),
            ..Default::default()
        };
        a.avancer(DT, c, NiveauAide::Assiste, &sol);
        if i >= 8400 {
            let v = a.corps.vitesse;
            v_moy += Vec3::new(v.x, 0.0, v.z).length() / 1200.0;
        }
    }
    let kmh = v_moy * 3.6;
    eprintln!(
        "MESURE vitesse max en palier : {kmh:.0} km/h (moyenne des 10 dernières s), manche {manche:.2}, altitude {:.0} m, régime {:.3}, turbine {:.0} kW, collectif {:.3}",
        a.corps.position.y,
        a.regime_relatif(),
        a.mesures.puissance_turbine_w / 1000.0,
        a.mesures.pilotage.collectif
    );
    assert!((260.0..=290.0).contains(&kmh), "{kmh} km/h");
}

/// 6. Réaliste, palonnier au neutre au décollage : le nez tourne dans le sens opposé au rotor.
///    Rotor anti-horaire : nez à droite.
#[test]
fn couple_du_rotor_tourne_le_nez() {
    let sol = SolPlan::default();
    let mut a = Appareil::nouveau(h5(), Vec3::ZERO, Quat::IDENTITY, true);
    for i in 0..360 {
        let c = CommandesVol {
            collectif: (i as f32 / 240.0).min(0.6),
            ..Default::default()
        };
        a.avancer(DT, c, NiveauAide::Realiste, &sol);
    }
    let avant = a.corps.rotation * Vec3::NEG_Z;
    let lacet_droite = -a.corps.omega.y;
    eprintln!(
        "MESURE couple au décollage (réaliste, palonnier neutre) : cap {:.1}° (droite +), lacet {:.2} rad/s, hauteur {:.2} m",
        bevy::math::ops::atan2(avant.x, -avant.z).to_degrees(),
        lacet_droite,
        a.origine().y
    );
    assert!(avant.x > 0.05 && lacet_droite > 0.0);
}

/// 7. Moins de poussée à 2 500 m qu'au niveau de la mer, à collectif égal.
#[test]
fn moins_de_poussee_en_altitude() {
    let sol = SolPlan::default();
    let poussee = |altitude: f32| {
        let mut a = en_vol(altitude);
        let c = CommandesVol {
            collectif: 0.6,
            ..Default::default()
        };
        a.avancer(DT, c, NiveauAide::Realiste, &sol);
        a.mesures.rotor.poussee
    };
    let (mer, haut) = (poussee(30.0), poussee(2_500.0));
    eprintln!(
        "MESURE poussée à collectif 0,6 : {mer:.0} N à 30 m, {haut:.0} N à 2 500 m (densité {:.3} contre {:.3})",
        densite(30.0),
        densite(2_500.0)
    );
    assert!(haut < mer * 0.9, "{haut} contre {mer}");
}

/// 8. 600 pas sans fenêtre : deux exécutions identiques au bit près.
#[test]
fn rejeu_identique_au_bit_pres() {
    let course = || {
        let sol = SolPlan::default();
        let mut a = Appareil::nouveau(h5(), Vec3::ZERO, Quat::IDENTITY, true);
        for i in 0..600 {
            let t = i as f32 * DT;
            let c = CommandesVol {
                collectif: 0.75,
                cyclique: Vec2::new(bevy::math::ops::sin(t) * 0.3, 0.2),
                palonnier: bevy::math::ops::cos(0.5 * t) * 0.4,
                ..Default::default()
            };
            a.avancer(DT, c, NiveauAide::Assiste, &sol);
        }
        let c = a.corps;
        [
            c.position.to_array(),
            c.vitesse.to_array(),
            c.omega.to_array(),
            [c.rotation.x, c.rotation.y, c.rotation.z],
            [a.omega_rotor, a.disque.x, a.disque.y],
        ]
        .map(|v| v.map(f32::to_bits))
    };
    let (premiere, seconde) = (course(), course());
    assert_eq!(premiere, seconde);
    eprintln!("MESURE rejeu : 600 pas, 15 valeurs identiques au bit près");
}

/// Commandes hostiles (non finies, hors bornes) : bornées, aucun incident.
#[test]
fn commandes_hostiles_bornees() {
    let sol = SolPlan::default();
    let mut a = en_vol(30.0);
    let c = CommandesVol {
        collectif: f32::NAN,
        cyclique: Vec2::new(f32::INFINITY, -1e30),
        palonnier: f32::NAN,
        turbine: true,
        frein_rotor: 7.0,
    };
    for _ in 0..240 {
        a.avancer(DT, c, NiveauAide::Realiste, &sol);
    }
    assert!(a.corps.est_fini());
    assert_eq!(a.incidents, 0);
    a.avancer(f32::NAN, c, NiveauAide::Realiste, &sol);
    a.avancer(-1.0, c, NiveauAide::Realiste, &sol);
    assert!(a.corps.est_fini());
}
