//! Tests du critère de fin V1 : déterminisme, espacement, exclusions, lisière, identifiants stables, bornes, temps.

use std::time::Instant;

use crate::hachage::{Alea, combiner, melanger};
use crate::obstacles::{MARGE_BATIMENT_M, Terrain};
use crate::*;

fn espece(catalogue: u32, sorte: Sorte, espacement_m: f32, poids_coeur: f32, poids_lisiere: f32) -> Espece {
    Espece {
        catalogue,
        sorte,
        espacement_m,
        poids_coeur,
        poids_lisiere,
        pente_max: if sorte == Sorte::Arbre { 0.8 } else { 1.2 },
        altitude_min_m: -5.0,
        altitude_max_m: 500.0,
        variation_echelle: 0.2,
        inclinaison_max_mrad: 120,
    }
}

pub(crate) fn pinede() -> Prereglage {
    Prereglage {
        nom: "Pinède".into(),
        couche: Couche::Foret,
        densite_ha: 600.0,
        especes: vec![
            espece(1, Sorte::Arbre, 7.0, 1.0, 0.2),
            espece(2, Sorte::Arbre, 5.5, 0.8, 0.3),
            espece(3, Sorte::Arbuste, 2.0, 0.4, 1.5),
            espece(4, Sorte::Arbuste, 1.6, 0.2, 1.0),
        ],
        bosquets: Bosquets {
            echelle_m: 45.0,
            clairieres: 0.3,
            densite_clairiere: 0.1,
        },
    }
}

fn carre(x0: f32, z0: f32, x1: f32, z1: f32) -> Polygone {
    Polygone::nouveau(vec![[x0, z0], [x1, z0], [x1, z1], [x0, z1]]).expect("carré valide")
}

/// Zone concave (en L avec une pointe), coordonnées négatives comprises.
pub(crate) fn zone_test(lisiere_m: f32) -> Zone {
    let p = Polygone::nouveau(vec![
        [-40.0, -30.0],
        [320.0, -30.0],
        [320.0, 120.0],
        [140.0, 140.0],
        [130.0, 256.0],
        [-40.0, 256.0],
    ])
    .expect("polygone valide");
    Zone::nouvelle(7, p, 0x00C0_FFEE, lisiere_m, 1.0).expect("zone valide")
}

pub(crate) fn triees(mut v: Vec<Instance>) -> Vec<Instance> {
    v.sort_by_key(|i| i.id);
    v
}

fn espacement_cm(p: &Prereglage, i: &Instance) -> i64 {
    (p.especes[i.espece as usize].espacement_m * 100.0).round() as i64
}

#[test]
fn hachage_de_reference() {
    // Valeur publiée de SplitMix64 (premier tirage depuis l'état 0).
    assert_eq!(melanger(0), 0xE220_A839_7B1D_CDAF);
    assert_eq!(Alea::new(0).suivant(), 0xE220_A839_7B1D_CDAF);
}

#[test]
fn deterministe_quel_que_soit_l_ordre_des_cellules() {
    let zone = zone_test(15.0);
    let pre = pinede();
    let obs = Obstacles::new(-100.0);
    let terrain = TerrainPlat { altitude_m: 10.0 };
    let g = Generateur::new(&zone, &pre, &obs, &terrain).expect("générateur");
    let (a, _) = g.generer_zone();
    let mut cellules: Vec<Cellule> = g.cellules().collect();
    let mut alea = Alea::new(42);
    for i in (1..cellules.len()).rev() {
        let j = (alea.suivant() % (i as u64 + 1)) as usize;
        cellules.swap(i, j);
    }
    let mut b = Vec::new();
    for c in cellules {
        b.extend(g.generer_cellule(c).0);
    }
    let a = triees(a);
    assert!(a.len() > 500, "trop peu d'instances : {}", a.len());
    assert_eq!(a, triees(b));
    // Un second générateur (autre exécution) donne la même chose.
    let g2 = Generateur::new(&zone, &pre, &obs, &terrain).expect("générateur");
    assert_eq!(a, triees(g2.generer_zone().0));
}

#[test]
fn espacement_respecte_entre_cellules() {
    let zone = zone_test(15.0);
    let pre = pinede();
    let obs = Obstacles::new(-100.0);
    let terrain = TerrainPlat { altitude_m: 10.0 };
    let (v, _) = Generateur::new(&zone, &pre, &obs, &terrain)
        .expect("générateur")
        .generer_zone();
    let mut entre_cellules = 0;
    for (k, a) in v.iter().enumerate() {
        for b in &v[k + 1..] {
            let dx = i64::from(a.x_cm - b.x_cm);
            let dz = i64::from(a.z_cm - b.z_cm);
            let s = espacement_cm(&pre, a) + espacement_cm(&pre, b);
            assert!(
                4 * (dx * dx + dz * dz) >= s * s,
                "trop près : {:?} et {:?}",
                a.id,
                b.id
            );
            if a.id.cellule != b.id.cellule && 4 * (dx * dx + dz * dz) < 4 * s * s {
                entre_cellules += 1;
            }
        }
    }
    // Des paires proches de part et d'autre d'une limite de cellule existent : le test porte bien sur les bords.
    assert!(entre_cellules > 50, "paires entre cellules : {entre_cellules}");
}

#[test]
fn toutes_les_instances_dans_la_zone() {
    let zone = zone_test(0.0);
    let pre = pinede();
    let obs = Obstacles::new(-100.0);
    let terrain = TerrainPlat { altitude_m: 10.0 };
    let (v, bilan) = Generateur::new(&zone, &pre, &obs, &terrain)
        .expect("générateur")
        .generer_zone();
    for i in &v {
        let p = i.position_m();
        assert!(zone.polygone.contient([p[0], p[2]]), "{:?} hors zone", i.id);
    }
    assert!(bilan.refus(Motif::HorsZone) > 0);
    // Cellule loin de la zone : vide, sans tirage.
    let g = Generateur::new(&zone, &pre, &obs, &terrain).expect("générateur");
    let (loin, b) = g.generer_cellule(Cellule { x: 100, z: 100 });
    assert!(loin.is_empty());
    assert_eq!(b.tirages, 0);
}

/// Terrain des essais d'exclusion : mer à l'ouest, bande de sol dur, falaise, sommet trop haut.
struct TerrainEssai;

impl Terrain for TerrainEssai {
    fn altitude(&self, x: f32, z: f32) -> f32 {
        if x < 15.0 {
            -2.0
        } else if x > 260.0 && z < 40.0 {
            600.0
        } else {
            10.0
        }
    }
    fn pente(&self, x: f32, z: f32) -> f32 {
        if (150.0..190.0).contains(&x) && (-20.0..15.0).contains(&z) {
            2.0
        } else {
            0.1
        }
    }
    fn sol_dur(&self, x: f32, _z: f32) -> bool {
        (100.0..110.0).contains(&x)
    }
}

fn obstacles_essai() -> (Obstacles, Troncon, Polygone, Polygone) {
    let mut obs = Obstacles::new(0.0);
    let route = Troncon {
        a: [-50.0, 100.0],
        b: [330.0, 140.0],
        demi_largeur_m: 4.0,
    };
    let bat = carre(200.0, 20.0, 230.0, 50.0);
    let eau = carre(40.0, 180.0, 90.0, 230.0);
    obs.ajouter_route(route).expect("route");
    obs.ajouter_batiment(bat.clone()).expect("bâtiment");
    obs.ajouter_eau(eau.clone()).expect("eau");
    (obs, route, bat, eau)
}

#[test]
fn aucune_instance_sur_route_batiment_eau_mer_sol_dur_pente_altitude() {
    let zone = zone_test(10.0);
    let pre = pinede();
    let (obs, route, bat, eau) = obstacles_essai();
    let terrain = TerrainEssai;
    let (v, bilan) = Generateur::new(&zone, &pre, &obs, &terrain)
        .expect("générateur")
        .generer_zone();
    assert!(!v.is_empty());
    for i in &v {
        let p3 = i.position_m();
        let p = [p3[0], p3[2]];
        let sorte = pre.especes[i.espece as usize].sorte;
        let d_route = geometrie::distance_segment(p, route.a, route.b);
        assert!(
            d_route >= route.demi_largeur_m + sorte.marge_route_m(),
            "{:?} sur la route ({d_route} m)",
            i.id
        );
        assert!(
            !bat.contient(p) && bat.distance_bord(p) >= MARGE_BATIMENT_M,
            "{:?} sur le bâtiment",
            i.id
        );
        assert!(!eau.contient(p), "{:?} dans l'eau", i.id);
        assert!(p[0] >= 15.0, "{:?} sous la mer", i.id);
        assert!(!(100.0..110.0).contains(&p[0]), "{:?} sur le sol dur", i.id);
        assert!(terrain.pente(p[0], p[1]) <= 1.2, "{:?} sur la falaise", i.id);
        assert!(!(p[0] > 260.0 && p[1] < 40.0), "{:?} au sommet", i.id);
    }
    for m in [
        Motif::Route,
        Motif::Batiment,
        Motif::Eau,
        Motif::Mer,
        Motif::SolDur,
        Motif::Pente,
        Motif::Altitude,
    ] {
        assert!(
            bilan.refus(m) > 0,
            "aucun refus pour {m:?} : l'essai ne couvre pas ce cas"
        );
    }
}

#[test]
fn lisiere_moins_dense_et_plus_d_arbustes() {
    let p = carre(0.0, 0.0, 512.0, 512.0);
    let zone = Zone::nouvelle(1, p.clone(), 99, 20.0, 1.0).expect("zone");
    let mut pre = pinede();
    pre.bosquets.clairieres = 0.0;
    let obs = Obstacles::new(-100.0);
    let terrain = TerrainPlat { altitude_m: 10.0 };
    let (v, _) = Generateur::new(&zone, &pre, &obs, &terrain)
        .expect("générateur")
        .generer_zone();
    // La lisière a moins d'arbres et plus d'arbustes. Le total d'instances y est souvent plus haut : un arbuste
    // (espacement 2 m) prend moins de place qu'un arbre (6 m).
    let (mut n_bord, mut arbres_bord, mut n_coeur, mut arbres_coeur) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for i in &v {
        let q = i.position_m();
        let arbre = f32::from(u8::from(pre.especes[i.espece as usize].sorte == Sorte::Arbre));
        if p.distance_bord([q[0], q[2]]) < 20.0 {
            n_bord += 1.0;
            arbres_bord += arbre;
        } else {
            n_coeur += 1.0;
            arbres_coeur += arbre;
        }
    }
    let surface_bord = 512.0 * 512.0 - 472.0 * 472.0;
    let surface_coeur = 472.0 * 472.0;
    let (a_bord, a_coeur) = (
        arbres_bord / surface_bord * 10_000.0,
        arbres_coeur / surface_coeur * 10_000.0,
    );
    println!(
        "arbres : bord {a_bord:.1} / ha, cœur {a_coeur:.1} / ha ; toutes plantes : bord {:.1} / ha, cœur {:.1} / ha",
        n_bord / surface_bord * 10_000.0,
        n_coeur / surface_coeur * 10_000.0
    );
    assert!(a_bord < 0.8 * a_coeur, "arbres : bord {a_bord}, cœur {a_coeur}");
    assert!((n_bord - arbres_bord) / n_bord > (n_coeur - arbres_coeur) / n_coeur + 0.1);
}

#[test]
fn identifiants_stables_quand_un_batiment_apparait() {
    let p = carre(0.0, 0.0, 640.0, 640.0);
    let zone = Zone::nouvelle(3, p, 5, 15.0, 1.0).expect("zone");
    let pre = pinede();
    let terrain = TerrainPlat { altitude_m: 10.0 };
    let vide = Obstacles::new(-100.0);
    let avant = triees(
        Generateur::new(&zone, &pre, &vide, &terrain)
            .expect("générateur")
            .generer_zone()
            .0,
    );
    let mut avec = Obstacles::new(-100.0);
    let bat = carre(140.0, 140.0, 170.0, 160.0);
    avec.ajouter_batiment(bat.clone()).expect("bâtiment");
    let apres = triees(
        Generateur::new(&zone, &pre, &avec, &terrain)
            .expect("générateur")
            .generer_zone()
            .0,
    );
    assert_ne!(avant, apres);
    // Cellules touchées par l'index du bâtiment, puis leurs voisines (espacement) : le reste ne bouge pas.
    let touchees: Vec<Cellule> = zone::cellules_de(bat.boite().agrandie(MARGE_BATIMENT_M)).collect();
    let loin = |c: Cellule| {
        touchees
            .iter()
            .all(|t| (t.x - c.x).abs() >= 2 || (t.z - c.z).abs() >= 2)
    };
    let a: Vec<_> = avant.iter().filter(|i| loin(i.id.cellule)).collect();
    let b: Vec<_> = apres.iter().filter(|i| loin(i.id.cellule)).collect();
    assert!(a.len() > 1000);
    assert_eq!(a, b);
    // Près du bâtiment : une instance qui reste garde le même identifiant et les mêmes données.
    for i in &apres {
        if let Ok(k) = avant.binary_search_by_key(&i.id, |x| x.id) {
            assert_eq!(&avant[k], i);
        }
    }
}

#[test]
fn donnees_piegees_refusees() {
    assert!(matches!(
        Polygone::nouveau(vec![[0.0, 0.0], [1.0, 1.0]]),
        Err(ErreurVegetation::PolygoneTaille { .. })
    ));
    let trop: Vec<[f32; 2]> = (0..=MAX_POINTS_POLYGONE)
        .map(|i| [i as f32, (i % 2) as f32])
        .collect();
    assert!(matches!(
        Polygone::nouveau(trop),
        Err(ErreurVegetation::PolygoneTaille { .. })
    ));
    assert_eq!(
        Polygone::nouveau(vec![[0.0, 0.0], [f32::NAN, 1.0], [1.0, 0.0]]),
        Err(ErreurVegetation::CoordonneeInvalide)
    );
    assert_eq!(
        Polygone::nouveau(vec![[0.0, 0.0], [2e6, 1.0], [1.0, 0.0]]),
        Err(ErreurVegetation::CoordonneeInvalide)
    );
    assert_eq!(
        Polygone::nouveau(vec![[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]),
        Err(ErreurVegetation::PolygoneDegenere)
    );
    assert!(Zone::nouvelle(1, carre(0.0, 0.0, 1.0, 1.0), 0, 51.0, 1.0).is_err());
    assert!(Zone::nouvelle(1, carre(0.0, 0.0, 1.0, 1.0), 0, 10.0, f32::INFINITY).is_err());

    let mut pre = pinede();
    pre.densite_ha = 1e9;
    assert!(matches!(
        pre.valider(),
        Err(ErreurVegetation::DensiteTropForte { .. })
    ));
    let mut pre = pinede();
    pre.especes[0].espacement_m = 0.0;
    assert!(pre.valider().is_err());
    let mut pre = pinede();
    pre.especes.clear();
    assert!(pre.valider().is_err());
    let mut pre = pinede();
    pre.especes = vec![pre.especes[0].clone(); MAX_ESPECES + 1];
    assert!(pre.valider().is_err());
    let mut pre = pinede();
    pre.bosquets.echelle_m = f32::NAN;
    assert!(pre.valider().is_err());
    let mut pre = pinede();
    for e in &mut pre.especes {
        e.poids_coeur = 0.0;
    }
    assert!(pre.valider().is_err());

    let z = Zone::nouvelle(1, carre(0.0, 0.0, 1.0, 1.0), 0, 0.0, 1.0).expect("zone");
    assert!(verifier_zones(&[z.clone(), z.clone()]).is_err());
    let beaucoup: Vec<Zone> = (0..=MAX_ZONES as u32)
        .map(|id| Zone { id, ..z.clone() })
        .collect();
    assert!(matches!(
        verifier_zones(&beaucoup),
        Err(ErreurVegetation::TropDeZones { .. })
    ));
    assert!(verifier_zones(&beaucoup[..MAX_ZONES]).is_ok());

    let mut obs = Obstacles::new(0.0);
    assert!(
        obs.ajouter_route(Troncon {
            a: [0.0, 0.0],
            b: [1.0, 1.0],
            demi_largeur_m: -1.0
        })
        .is_err()
    );
    assert_eq!(
        obs.ajouter_eau(carre(-50_000.0, -50_000.0, 50_000.0, 50_000.0)),
        Err(ErreurVegetation::ObstacleTropGrand)
    );
}

#[test]
fn tirages_plafonnes_par_cellule() {
    let mut pre = pinede();
    pre.densite_ha = pre.densite_max_ha();
    assert!(pre.valider().is_ok());
    let zone = zone_test(0.0);
    let obs = Obstacles::new(-100.0);
    let terrain = TerrainPlat { altitude_m: 10.0 };
    let g = Generateur::new(&zone, &pre, &obs, &terrain).expect("générateur");
    assert!(g.tirages_par_cellule() as usize <= MAX_INSTANCES_CELLULE);
    let (v, _) = g.generer_cellule(Cellule { x: 1, z: 1 });
    assert!(v.len() <= MAX_INSTANCES_CELLULE);
}

#[test]
fn temps_par_cellule_mesure() {
    let p = carre(0.0, 0.0, 1024.0, 1024.0);
    let zone = Zone::nouvelle(9, p, 1234, 15.0, 1.0).expect("zone");
    let pre = pinede();
    let mut obs = Obstacles::new(0.0);
    for k in 0..16 {
        let z = 32.0 + 64.0 * k as f32;
        obs.ajouter_route(Troncon {
            a: [0.0, z],
            b: [1024.0, z + 20.0],
            demi_largeur_m: 3.5,
        })
        .expect("route");
        obs.ajouter_batiment(carre(
            64.0 * k as f32 + 10.0,
            300.0,
            64.0 * k as f32 + 30.0,
            320.0,
        ))
        .expect("bâtiment");
    }
    let terrain = TerrainPlat { altitude_m: 10.0 };
    let g = Generateur::new(&zone, &pre, &obs, &terrain).expect("générateur");
    let debut = Instant::now();
    let (v, bilan) = g.generer_zone();
    let ms = debut.elapsed().as_secs_f64() * 1000.0;
    let cellules = g.cellules().count();
    println!(
        "{cellules} cellules, {} instances, {} tirages par cellule : {:.3} ms par cellule ({:.1} ms en tout)",
        v.len(),
        g.tirages_par_cellule(),
        ms / cellules as f64,
        ms
    );
    println!("bilan : {bilan:?}");
    assert_eq!(bilan.gardees as usize, v.len());
    // Garde-fou large (profil dev, machine chargée) ; la cible de la spec (≤ 2 ms) se lit dans la sortie.
    assert!(ms / (cellules as f64) < 50.0);
}

/// Empreinte de la zone d'essai : verrouille l'algorithme. Si ce test casse, une instance a changé : changer
/// VERSION_ALGORITHME et la valeur ci-dessous ensemble, jamais l'une sans l'autre.
#[test]
fn empreinte_de_reference() {
    let zone = zone_test(15.0);
    let pre = pinede();
    let (obs, ..) = obstacles_essai();
    let (v, _) = Generateur::new(&zone, &pre, &obs, &TerrainEssai)
        .expect("générateur")
        .generer_zone();
    let mut h = u64::from(VERSION_ALGORITHME);
    for i in triees(v) {
        for x in [
            u64::from(i.id.rang),
            u64::from(i.id.cellule.x as u32),
            u64::from(i.id.cellule.z as u32),
            u64::from(i.espece),
            u64::from(i.x_cm as u32),
            u64::from(i.z_cm as u32),
            u64::from(i.altitude_m.to_bits()),
            u64::from(i.echelle_milliemes),
            u64::from(i.rotation),
            u64::from(i.inclinaison_mrad),
            u64::from(i.inclinaison_direction),
        ] {
            h = combiner(h, x);
        }
    }
    println!("empreinte : {h:#018X}");
    assert_eq!(h, EMPREINTE_V1);
}

const EMPREINTE_V1: u64 = 0x4A35_601F_B2F3_740E;

/// Empreinte d'une strate de biome PEINTE avec neige (chemin `Emprise::Peinte`, densité globale, tirage de la
/// neige). Condition de Boss pour V5 (15/12) : le découpage de `evaluer` en tirage + `retenir` (commit 11e6ef1cd)
/// doit donner EXACTEMENT la même sortie qu'avant. La valeur vient de l'ancien code (commit 7f6dd488d, ce test
/// copié tel quel) : procédure dans `mcf/docs/passation-nature.md`. Même règle que [`EMPREINTE_V1`] ensuite.
#[test]
fn empreinte_peinte_avec_neige() {
    let pre = pinede();
    let (obs, ..) = obstacles_essai();
    let mut couche = crate::densite::CoucheDensite::default();
    couche.remplir(&zone_test(0.0).polygone, 255).expect("remplir");
    couche.peindre([200.0, 40.0], 30.0, 1.0, true).expect("gomme");
    couche
        .peindre([120.0, 60.0], 25.0, 0.4, false)
        .expect("pinceau faible");
    // Terrain d'essai à 10 m : la neige commence à 6 m, fondu de 8 m (une partie des tirages refusés).
    let neige = NeigeAltitude {
        altitude_debut_m: 6.0,
        fondu_m: 8.0,
        ..NeigeAltitude::default()
    };
    let g = Generateur::peint(
        crate::biome::id_strate(3, 1),
        0x5EED,
        0.7,
        &couche,
        &pre,
        &obs,
        &TerrainEssai,
    )
    .expect("générateur")
    .avec_neige(Some(neige));
    let mut v = Vec::new();
    for c in g.cellules() {
        v.extend(g.generer_cellule(c).0);
    }
    assert!(!v.is_empty());
    let mut h = u64::from(VERSION_ALGORITHME);
    for i in triees(v) {
        for x in [
            u64::from(i.id.zone),
            u64::from(i.id.rang),
            u64::from(i.id.cellule.x as u32),
            u64::from(i.id.cellule.z as u32),
            u64::from(i.espece),
            u64::from(i.catalogue),
            u64::from(i.x_cm as u32),
            u64::from(i.z_cm as u32),
            u64::from(i.altitude_m.to_bits()),
            u64::from(i.echelle_milliemes),
            u64::from(i.rotation),
            u64::from(i.inclinaison_mrad),
            u64::from(i.inclinaison_direction),
        ] {
            h = combiner(h, x);
        }
    }
    println!("empreinte peinte : {h:#018X}");
    assert_eq!(h, EMPREINTE_PEINTE_V1);
}

/// À REMPLIR au créneau avec la valeur de l'ancien code (voir le test). 0 = pas encore mesurée : le test échoue.
/// 2026-12-19 (E6, gomme à bord net, décision de Boss) : la densité d'entrée change (le coup de gomme du test vide
/// tout son disque + 5,66 m), le tirage non. Ancienne valeur : 2_087_383_282_803_311_780.
const EMPREINTE_PEINTE_V1: u64 = 12_610_552_717_049_094_917;
