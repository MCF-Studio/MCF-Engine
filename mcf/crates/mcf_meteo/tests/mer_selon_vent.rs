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

#[test]
fn hs_selon_le_vent_pierson_moskowitz() {
    use mcf_meteo::houle::{periode_pic, pic_jonswap};
    // Mer pleinement levée (fetch très grand) : Hs = 0,21 U² / g, période du pic 2π U / (0,855 g).
    for u in [5.0f32, 10.0, 15.0, 20.0, 25.0] {
        let (_, hs) = pic_jonswap(u, 2000.0);
        let attendu = 0.21 * u * u / 9.81;
        assert!(hs <= attendu * 1.001, "U {u} : Hs {hs}, PM {attendu}");
        assert!(hs >= attendu * 0.75, "U {u} : Hs {hs}, PM {attendu}");
        let tp = periode_pic(u, 2000.0);
        assert!(
            tp <= std::f32::consts::TAU * u / (0.855 * 9.81) + 1e-3,
            "U {u} : Tp {tp}"
        );
    }
    // Plus de vent, plus de mer ; plus de fetch, plus de mer (jusqu'à la mer pleinement levée).
    let mut avant = 0.0;
    for u in [4.0f32, 8.0, 12.0, 16.0, 20.0, 24.0, 28.0] {
        let (_, hs) = pic_jonswap(u, 300.0);
        assert!(hs > avant, "U {u}");
        avant = hs;
    }
    assert!(pic_jonswap(15.0, 50.0).1 < pic_jonswap(15.0, 500.0).1);
}

#[test]
fn force_de_la_tempete_pilote_vent_hs_et_periode() {
    use mcf_meteo::houle::{periode_pic, pic_jonswap};
    let mut avant = (0.0, 0.0, 0.0);
    for f in [0.0f32, 0.3, 0.6, 1.0] {
        let e = EtatMeteo::tempete(f);
        let (_, hs) = pic_jonswap(e.vent_vitesse, e.fetch_km);
        let tp = periode_pic(e.vent_vitesse, e.fetch_km);
        println!(
            "force {f:.1} : U10 {:.1} m/s (Beaufort {:.1}), fetch {:.0} km, Hs {hs:.2} m, Tp {tp:.1} s",
            e.vent_vitesse,
            e.beaufort(),
            e.fetch_km
        );
        assert!(
            e.vent_vitesse > avant.0 && hs > avant.1 && tp > avant.2,
            "force {f}"
        );
        avant = (e.vent_vitesse, hs, tp);
        assert_eq!(e.force_tempete, f);
    }
    // Petite tempête : Hs 4 à 5 m, Beaufort 8 ; grosse : Hs ≥ 10 m, Beaufort ≥ 10,5.
    let petite = EtatMeteo::tempete(0.0);
    let (_, hs_petite) = pic_jonswap(petite.vent_vitesse, petite.fetch_km);
    assert!((4.0..=5.0).contains(&hs_petite), "{hs_petite}");
    assert!((17.2..20.7).contains(&petite.vent_vitesse), "classe Beaufort 8");
    assert!((7.5..8.5).contains(&petite.beaufort()), "{}", petite.beaufort());
    let grosse = EtatMeteo::tempete(1.0);
    let (_, hs_grosse) = pic_jonswap(grosse.vent_vitesse, grosse.fetch_km);
    assert!(hs_grosse >= 10.0, "{hs_grosse}");
    assert!((28.5..32.7).contains(&grosse.vent_vitesse), "classe Beaufort 11");
    assert!(grosse.beaufort() >= 10.5, "{}", grosse.beaufort());
    // Force hors bornes ou invalide : bornée.
    assert_eq!(EtatMeteo::tempete(3.0), grosse);
    assert_eq!(EtatMeteo::tempete(-1.0), petite);
    assert!(EtatMeteo::tempete(f32::NAN).vent_vitesse.is_finite());
    // Le préréglage est une tempête moyenne, et la force s'interpole avec le reste.
    assert_eq!(
        PresetMeteo::Tempete.etat().force_tempete,
        mcf_meteo::etat::FORCE_TEMPETE_DEFAUT
    );
    let mi = EtatMeteo::interpoler(&petite, &grosse, 0.5);
    assert!((mi.force_tempete - 0.5).abs() < 1e-6);
}

#[test]
fn hs_mesuree_suit_la_force_de_la_tempete() {
    // Surface complète (houle + mer du vent) : Hs mesurée à ±15 % de la cible JONSWAP, croissante avec la force.
    use mcf_meteo::houle::pic_jonswap;
    let mut avant = 0.0;
    for f in [0.0f32, 0.5, 1.0] {
        let e = EtatMeteo::tempete(f);
        let (_, cible) = pic_jonswap(e.vent_vitesse, e.fetch_km);
        let hs = hs_mesuree(&e, None, 60.0);
        println!("force {f:.1} : Hs mesurée {hs:.2} m, cible {cible:.2} m");
        assert!((hs / cible - 1.0).abs() < 0.15, "force {f} : {hs} pour {cible}");
        assert!(hs > avant);
        avant = hs;
    }
}

#[test]
fn choppiness_bornee_en_tempete() {
    use mcf_meteo::mer_du_vent::{DIVERGENCE_MAX, ParamsSpectre, choppiness_bornee, ecart_type_divergence};
    let r = ReglagesFft::default();
    for (nom, e) in [
        ("clair", PresetMeteo::Clair.etat()),
        ("pluie", PresetMeteo::Pluie.etat()),
        ("tempête 0", EtatMeteo::tempete(0.0)),
        ("tempête 0,6", EtatMeteo::tempete(0.6)),
        ("tempête 1", EtatMeteo::tempete(1.0)),
    ] {
        let p = ParamsSpectre::depuis(&e, &r);
        let c = choppiness_bornee(&p, r.choppiness);
        let s: f32 = (0..3)
            .map(|i| {
                let s = ecart_type_divergence(&p, i, c);
                s * s
            })
            .sum::<f32>()
            .sqrt();
        println!(
            "{nom} : choppiness {c:.3} (réglage {}), écart type de la divergence {s:.3}",
            r.choppiness
        );
        assert!(c <= r.choppiness + 1e-6 && c > 0.0);
        assert!(s <= DIVERGENCE_MAX + 1e-3, "{nom} : {s}");
    }
}

#[test]
fn mer_de_tempete_jeune_courte_et_raide() {
    use mcf_meteo::houle::{cambrure_limite, pic_jonswap, pic_mer, vagues};
    // Vent modéré : la mer suit JONSWAP (aucun changement).
    for e in [PresetMeteo::Clair.etat(), PresetMeteo::Pluie.etat()] {
        let pic = pic_mer(e.vent_vitesse, e.fetch_km);
        let (l, hs) = pic_jonswap(e.vent_vitesse, e.fetch_km);
        assert_eq!(pic.jeunesse, 0.0);
        assert!((pic.longueur - l).abs() < 1e-3 * l && pic.hs == hs);
    }
    // Tempête moyenne et grosse : la mer du vent domine, période 9 à 12,5 s, longueur 120 à 230 m, même Hs.
    for f in [0.6f32, 1.0] {
        let e = EtatMeteo::tempete(f);
        let pic = pic_mer(e.vent_vitesse, e.fetch_km);
        let (l_fetch, hs) = pic_jonswap(e.vent_vitesse, e.fetch_km);
        let tp = pic.periode();
        let sp = std::f32::consts::TAU * pic.hs / (9.81 * tp * tp);
        println!(
            "force {f} : Hs {:.2} m, Tp {tp:.1} s, L {:.0} m (houle longue {l_fetch:.0} m), cambrure {sp:.3}",
            pic.hs, pic.longueur
        );
        assert_eq!(pic.hs, hs);
        assert!((9.0..12.5).contains(&tp), "Tp {tp}");
        assert!((120.0..230.0).contains(&pic.longueur), "L {}", pic.longueur);
        assert!(sp <= cambrure_limite(tp) * 1.01, "cambrure {sp}");
        assert!(pic.longueur_houle > 1.5 * pic.longueur);
        // Groupes : la vague dominante et sa voisine battent toutes les 6 à 11 vagues ; la houle longue est
        // dessous.
        let v = vagues(&e, 1.0, 0.0);
        let groupe = v[0].omega / (v[1].omega - v[0].omega);
        assert!((6.0..11.0).contains(&groupe), "groupe de {groupe} vagues");
        assert!(v[2].k < v[0].k / 1.5, "houle longue");
        assert!(v[1].amplitude > 0.6 * v[0].amplitude);
    }
    // Continu, et la période croît avec le vent (à 3 cm/s près) à tout fetch et avec la force de la tempête.
    for fetch in [100.0f32, 250.0, 400.0, 600.0, 1000.0] {
        let mut avant = 0.0;
        for i in 0..=80 {
            let u = 8.0 + i as f32 * 0.3;
            let tp = pic_mer(u, fetch).periode();
            assert!(
                tp >= avant - 0.03,
                "fetch {fetch} km, U {u} : Tp {tp} après {avant}"
            );
            avant = tp;
        }
    }
    let mut avant = 0.0;
    for i in 0..=10 {
        let e = EtatMeteo::tempete(i as f32 / 10.0);
        let tp = pic_mer(e.vent_vitesse, e.fetch_km).periode();
        assert!(tp > avant, "force {} : Tp {tp}", i as f32 / 10.0);
        avant = tp;
    }
}

#[test]
fn bornes_en_memoire_identiques() {
    use mcf_meteo::mer_du_vent::{CacheBornes, ParamsSpectre, choppiness_bornee, seuil_ecume};
    let r = ReglagesFft::default();
    let mut cache = CacheBornes::default();
    for e in [
        PresetMeteo::Pluie.etat(),
        EtatMeteo::tempete(1.0),
        EtatMeteo::tempete(1.0),
        EtatMeteo::tempete(0.3),
    ] {
        let p = ParamsSpectre::depuis(&e, &r);
        let c = choppiness_bornee(&p, r.choppiness);
        let s = seuil_ecume(&p, c, e.vent_vitesse);
        assert_eq!(cache.obtenir(&p, r.choppiness, e.vent_vitesse), (c, s));
    }
}
