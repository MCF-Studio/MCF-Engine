//! Mesure la hauteur de la mer pour chaque préréglage météo, sans rendu : surface complète du CPU (houle de
//! Gerstner + mer du vent, réplique exacte des cascades FFT du GPU, voir `mer_du_vent`), relevée sur 2 min en
//! 32 points, au large et sur des fonds plats de 15 m et 8 m (atténuation du rivage).
//!
//! `cargo run -p mcf_meteo --example mesurer_mer` (`MCF_DUREE_S` pour changer la durée, 120 s par défaut ;
//! `MCF_LIGNES=prereglages|forces` pour ne mesurer que les préréglages ou que les forces de tempête).
//!
//! Colonnes : Hs = 4 σ de la hauteur (hauteur significative), Tz = période moyenne entre deux passages à zéro
//! montants, creux = plus grande hauteur crête-creux d'une vague (entre deux passages à zéro montants) : le
//! maximum sur les 32 points, puis la moyenne des maximums de chaque point ; pente = pente RMS de la surface
//! (différence finie sur 1 m) : c'est elle que l'œil voit comme « des vagues », bien plus que Hs.

use bevy::math::Vec2;
use mcf_meteo::houle::pic_mer;
use mcf_meteo::rivage::{ParamsBord, hauteur_eau};
use mcf_meteo::{
    CarteRivage, EtatMeteo, MerDuVent, Ocean, ParametresRivage, PresetMeteo, ReglagesFft, SourceFond,
};

const POINTS: usize = 32;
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
        modes_flottaison: 1024,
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
    let mut series: Vec<Vec<f32>> = (0..POINTS).map(|_| Vec::with_capacity(pas)).collect();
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

/// Une ligne du tableau (texte), calculée dans son propre fil.
fn ligne(nom: &str, etat: &EtatMeteo, duree: f32) -> String {
    let pic = pic_mer(etat.vent_vitesse, etat.fetch_km);
    let (hs_theo, tp) = (pic.hs, pic.periode());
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
    format!(
        "{nom:<22} | {:4.1} {:5.0} {:4.2} | {:5.2} {:5.1}{cases} | {:4.2}",
        etat.vent_vitesse, etat.fetch_km, etat.precipitations, hs_theo, tp, energie
    )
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
    let lignes = std::env::var("MCF_LIGNES").unwrap_or_default();
    let mut a_mesurer: Vec<(String, EtatMeteo)> = Vec::new();
    if lignes != "prereglages" {
        for f in [0.0f32, 0.3, 0.6, 1.0] {
            a_mesurer.push((format!("Tempête force {f:.1}"), EtatMeteo::tempete(f)));
        }
    }
    if lignes != "forces" {
        for p in PresetMeteo::TOUS {
            a_mesurer.push((p.nom().to_string(), p.etat()));
        }
        // Pluie seule : temps clair (même vent) avec la pluie du préréglage « Pluie ».
        let clair = PresetMeteo::Clair.etat();
        a_mesurer.push((
            "Clair + pluie 0,6".into(),
            EtatMeteo {
                precipitations: 0.6,
                ..clair
            },
        ));
        a_mesurer.push((
            "Pluie sans pluie".into(),
            EtatMeteo {
                precipitations: 0.0,
                ..PresetMeteo::Pluie.etat()
            },
        ));
    }
    // Une ligne par fil (calculs indépendants), affichées dans l'ordre.
    let resultats: Vec<String> = std::thread::scope(|portee| {
        let fils: Vec<_> = a_mesurer
            .iter()
            .map(|(nom, etat)| portee.spawn(move || ligne(nom, etat, duree)))
            .collect();
        fils.into_iter()
            .map(|f| f.join().unwrap_or_else(|_| "(fil en échec)".into()))
            .collect()
    });
    for r in resultats {
        println!("{r}");
    }
    if lignes != "prereglages" {
        cout_cpu();
    }
}

/// Coût CPU par image des ajouts de la tempête réglable, à force 1 : paramètres du GPU (dont la borne du
/// déplacement horizontal, recalculée à chaque appel, puis gardée en mémoire tant que le vent ne change pas) et
/// semis des embruns du large (256 essais, le plafond par image).
fn cout_cpu() {
    use mcf_meteo::embruns::{Embruns, ReglagesEmbruns};
    use mcf_meteo::mer_du_vent::CacheBornes;
    use mcf_meteo::ocean_fft::{calculer_params, calculer_params_avec};
    let etat = EtatMeteo::tempete(1.0);
    let reglages = ReglagesFft::default();
    let mut ocean = Ocean::default();
    let mut mer = MerDuVent::default();
    ocean.avancer(&etat, 0.0);
    mer.avancer(&etat, &ocean, &reglages);
    ocean.variance_mer_du_vent = mer.variance_attendue();
    let n = 1250; // 20 s : la houle de tempête (période 12 à 16 s) passe sous le disque des essais
    let debut = std::time::Instant::now();
    for i in 0..n {
        std::hint::black_box(calculer_params(&etat, &ocean, &reglages, 0.016 + i as f32 * 1e-6));
    }
    let params = debut.elapsed().as_secs_f64() * 1e6 / n as f64;
    let mut cache = CacheBornes::default();
    let debut = std::time::Instant::now();
    for i in 0..n {
        std::hint::black_box(calculer_params_avec(
            &etat,
            &ocean,
            &reglages,
            0.016 + i as f32 * 1e-6,
            &mut cache,
        ));
    }
    let params_cache = debut.elapsed().as_secs_f64() * 1e6 / n as f64;
    let carte = CarteRivage::default();
    let bord = ParamsBord::default();
    let mut embruns = Embruns::default();
    let reglages_embruns = ReglagesEmbruns {
        essais_par_s: 256.0 / 0.016,
        ..Default::default()
    };
    let debut = std::time::Instant::now();
    for _ in 0..n {
        ocean.avancer(&etat, 0.016);
        embruns.semer(
            Vec2::ZERO,
            0.016,
            &ocean,
            Some(&mer),
            &carte,
            &bord,
            etat.vent(),
            &reglages_embruns,
        );
        embruns.avancer(0.016, etat.vent(), ocean.niveau);
    }
    let semis = debut.elapsed().as_secs_f64() * 1e6 / n as f64;
    println!(
        "Coût CPU par image (force 1, profil de ce binaire) : calculer_params {params:.1} µs sans mémoire, {params_cache:.1} µs avec ; embruns (semis du large          + avance) {semis:.1} µs, {} bouffées vivantes",
        embruns.bouffees().len()
    );
}
