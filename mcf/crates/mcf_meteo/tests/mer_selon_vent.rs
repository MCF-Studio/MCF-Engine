//! La mer dépend du vent (vitesse, fetch), jamais de la pluie ; par petits fonds, la tempête reste plus forte que
//! la pluie (chaque composante de la houle a sa propre limite de déferlement).

use bevy::prelude::*;
use mcf_meteo::rivage::{ParamsBord, hauteur_eau};
use mcf_meteo::{
    CarteRivage, EtatMeteo, MerDuVent, Ocean, ParametresRivage, PresetMeteo, ReglagesFft, SourceFond,
};

/// Hauteur significative mesurée (4 σ) sur `duree` secondes, en 16 points, au large (`profondeur` = `None`) ou
/// sur un fond plat.
fn hs_mesuree(etat: &EtatMeteo, profondeur: Option<f32>, duree: f32) -> f32 {
    let reglages = ReglagesFft::default();
    let mut ocean = Ocean::default();
    let mut mer = MerDuVent::default();
    for _ in 0..2 {
        ocean.avancer(etat, 0.0);
        mer.avancer(etat, &ocean, &reglages);
        ocean.variance_mer_du_vent = mer.variance_attendue();
    }
    let mut carte = CarteRivage::default();
    if let Some(h) = profondeur {
        let source = SourceFond::new(move |_, _| -h);
        carte.mettre_a_jour(Some(&source), Vec2::ZERO, 0.0, &ParametresRivage::default(), true);
    }
    let bord = ParamsBord::default();
    let mut valeurs = Vec::new();
    let pas = 0.25;
    for _ in 0..(duree / pas) as usize {
        ocean.avancer(etat, pas);
        mer.avancer(etat, &ocean, &reglages);
        ocean.variance_mer_du_vent = mer.variance_attendue();
        for i in 0..16 {
            let a = i as f32 * 2.399_963;
            let r = 20.0 + 8.0 * i as f32;
            let (s, c) = bevy::math::ops::sin_cos(a);
            valeurs.push(hauteur_eau(&ocean, Some(&mer), &carte, &bord, r * c, r * s));
        }
    }
    let n = valeurs.len() as f32;
    let m = valeurs.iter().sum::<f32>() / n;
    4.0 * (valeurs.iter().map(|v| (v - m) * (v - m)).sum::<f32>() / n).sqrt()
}

#[test]
fn la_pluie_ne_leve_pas_la_mer() {
    // Même vent, avec ou sans pluie : exactement la même surface.
    let sec = PresetMeteo::Pluie.etat();
    let sec = EtatMeteo {
        precipitations: 0.0,
        ..sec
    };
    let mouille = EtatMeteo {
        precipitations: 1.0,
        ..sec
    };
    for prof in [None, Some(8.0)] {
        let a = hs_mesuree(&sec, prof, 20.0);
        let b = hs_mesuree(&mouille, prof, 20.0);
        assert!(b <= a + 1e-4, "fond {prof:?} : pluie {b} m, sans pluie {a} m");
    }
}

#[test]
fn tempete_plus_forte_que_la_pluie_meme_par_petits_fonds() {
    let pluie = PresetMeteo::Pluie.etat();
    let tempete = PresetMeteo::Tempete.etat();
    for prof in [None, Some(15.0), Some(8.0)] {
        let hp = hs_mesuree(&pluie, prof, 40.0);
        let ht = hs_mesuree(&tempete, prof, 40.0);
        println!("fond {prof:?} : pluie Hs {hp:.2} m, tempête Hs {ht:.2} m");
        assert!(ht > hp * 1.2, "fond {prof:?} : tempête {ht} m, pluie {hp} m");
    }
}
