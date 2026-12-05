//! Mesure la hauteur de la mer pour chaque préréglage météo, sans rendu : surface complète du CPU (houle de
//! Gerstner + mer du vent, réplique exacte des cascades FFT du GPU, voir `mer_du_vent`), relevée sur 2 min en
//! 64 points, au large et sur des fonds plats de 15 m et 8 m (atténuation du rivage).
//!
//! `cargo run -p mcf_meteo --example mesurer_mer` (`MCF_DUREE_S` pour changer la durée, 120 s par défaut).
//!
//! Colonnes : Hs = 4 σ de la hauteur (hauteur significative), Tz = période moyenne entre deux passages à zéro
//! montants, creux = plus grande hauteur crête-creux d'une vague (entre deux passages à zéro montants) : le
//! maximum sur les 64 points, puis la moyenne des maximums de chaque point ; pente = pente RMS de la surface
//! (différence finie sur 1 m) : c'est elle que l'œil voit comme « des vagues », bien plus que Hs.

use bevy::math::Vec2;
use mcf_meteo::houle::pic_jonswap;
use mcf_meteo::rivage::{ParamsBord, hauteur_eau};
use mcf_meteo::{
    CarteRivage, EtatMeteo, MerDuVent, Ocean, ParametresRivage, PresetMeteo, ReglagesFft, SourceFond,
};

const POINTS: usize = 64;
const DT: f32 = 0.1;

struct Mesure {
    hs: f32,
    tz: f32,
    creux_max: f32,
    creux_moyen: f32,
    pente: f32,
}

/// Relève la surface pendant `duree` secondes. `profondeur` : fond plat (m) sous la grille du rivage, `None` au
/// large.
fn mesurer(etat: &EtatMeteo, profondeur: Option<f32>, duree: f32) -> (Mesure, f32) {
    let reglages = ReglagesFft {
        modes_flottaison: 2048,
        ..Default::default()
    };
    let mut ocean = Ocean::default();
    let mut mer = MerDuVent::default();
    // Deux passes pour que la houle connaisse la variance de la mer du vent.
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
    // Pas de vagues de bord (fond plat, pas de rivage) : seule l'atténuation de la houle agit.
    let bord = ParamsBord::default();
    // Points sur un cercle de 150 m (dans la grille du rivage, 512 m de côté).
    let points: Vec<Vec2> = (0..POINTS)
        .map(|i| {
            let a = i as f32 * 2.399_963; // angle d'or
            let r = 150.0 * ((i as f32 + 0.5) / POINTS as f32).sqrt();
            Vec2::new(r * bevy::math::ops::cos(a), r * bevy::math::ops::sin(a))
        })
        .collect();
    let pas = (duree / DT) as usize;
    let mut series = (0..POINTS)
        .map(|_| Vec::with_capacity(pas))
        .collect::<Vec<Vec<f32>>>();
    let mut somme_pente2 = 0.0f64;
    for _ in 0..pas {
        ocean.avancer(etat, DT);
        mer.avancer(etat, &ocean, &reglages);
        ocean.variance_mer_du_vent = mer.variance_attendue();
        for (s, p) in series.iter_mut().zip(&points) {
            let h = hauteur_eau(&ocean, Some(&mer), &carte, &bord, p.x, p.y);
            let hx = hauteur_eau(&ocean, Some(&mer), &carte, &bord, p.x + 1.0, p.y);
            somme_pente2 += f64::from((hx - h) * (hx - h));
            s.push(h);
        }
    }
    let n_total = (POINTS * pas) as f32;
    let moyenne = series.iter().flatten().sum::<f32>() / n_total;
    let variance = series
        .iter()
        .flatten()
        .map(|h| (h - moyenne) * (h - moyenne))
        .sum::<f32>()
        / n_total;
    let (mut creux_max, mut somme_creux, mut passages) = (0.0f32, 0.0f32, 0usize);
    for s in &series {
        let mut max_point = 0.0f32;
        let mut dernier: Option<usize> = None;
        for i in 1..s.len() {
            if s[i - 1] < moyenne && s[i] >= moyenne {
                if let Some(d) = dernier {
                    let vague = &s[d..i];
                    let haut = vague.iter().copied().fold(f32::MIN, f32::max);
                    let bas = vague.iter().copied().fold(f32::MAX, f32::min);
                    max_point = max_point.max(haut - bas);
                    passages += 1;
                }
                dernier = Some(i);
            }
        }
        creux_max = creux_max.max(max_point);
        somme_creux += max_point;
    }
    let tz = if passages > 0 {
        // Vagues complètes comptées sur toutes les séries ; durée approchée par la durée de chaque série.
        POINTS as f32 * duree / (passages as f32 + POINTS as f32)
    } else {
        f32::NAN
    };
    (
        Mesure {
            hs: 4.0 * variance.sqrt(),
            tz,
            creux_max,
            creux_moyen: somme_creux / POINTS as f32,
            pente: (somme_pente2 / f64::from(n_total)).sqrt() as f32,
        },
        mer.energie_gardee(),
    )
}

fn ligne(nom: &str, etat: &EtatMeteo, duree: f32) {
    let (_, hs_theo) = pic_jonswap(etat.vent_vitesse, etat.fetch_km);
    let u = etat.vent_vitesse.max(0.5);
    let f = (etat.fetch_km * 1000.0).max(1000.0);
    let wp = (22.0 * bevy::math::ops::cbrt(9.81 * 9.81 / (u * f))).max(0.855 * 9.81 / u);
    let tp = std::f32::consts::TAU / wp;
    let mut cases = String::new();
    let mut energie = 1.0;
    for prof in [None, Some(15.0), Some(8.0)] {
        let (m, e) = mesurer(etat, prof, duree);
        energie = e;
        cases.push_str(&format!(
            " | {:5.2} {:5.1} {:5.2} {:5.2} {:5.3}",
            m.hs, m.tz, m.creux_max, m.creux_moyen, m.pente
        ));
    }
    println!(
        "{nom:<22} | {:4.1} {:5.0} {:4.2} | {:5.2} {:5.1} |{cases} | {:4.2}",
        etat.vent_vitesse, etat.fetch_km, etat.precipitations, hs_theo, tp, energie
    );
}

fn main() {
    let duree = std::env::var("MCF_DUREE_S")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite() && *v > 5.0)
        .unwrap_or(120.0);
    println!("Mer mesurée sur {duree:.0} s, {POINTS} points, pas {DT} s (surface CPU = GPU hors LOD).");
    println!(
        "{:<22} | U10  fetch pluie| Hs_th  Tp   | large : Hs  Tz  creux_max creux_moy pente | fond 15 m : idem | fond 8 m : idem | énergie gardée",
        "réglage"
    );
    for p in PresetMeteo::TOUS {
        ligne(p.nom(), &p.etat(), duree);
    }
    // Pluie seule : temps clair (même vent) avec la pluie du préréglage « Pluie ».
    let clair = PresetMeteo::Clair.etat();
    ligne(
        "Clair + pluie 0,6",
        &EtatMeteo {
            precipitations: 0.6,
            ..clair
        },
        duree,
    );
    ligne(
        "Pluie sans pluie",
        &EtatMeteo {
            precipitations: 0.0,
            ..PresetMeteo::Pluie.etat()
        },
        duree,
    );
}
