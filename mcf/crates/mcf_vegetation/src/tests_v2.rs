//! Tests du critère de fin V2 : fichier de végétation de la carte (aller-retour sans perte, cartes piégées
//! refusées) et pinceaux de densité (effet local, couche, déterminisme, bornes).

use crate::fichier::{MAX_PREREGLAGES, VegetationCarte, ZoneCarte};
use crate::hachage::Alea;
use crate::pinceau::{MAX_PINCEAUX, MAX_PINCEAUX_CELLULE};
use crate::tests::{pinede, triees, zone_test};
use crate::*;

fn generer(zone: &Zone, pre: &Prereglage, pinceaux: Option<&Pinceaux>) -> Vec<Instance> {
    let obs = Obstacles::new(-100.0);
    let terrain = TerrainPlat { altitude_m: 10.0 };
    let g = Generateur::new(zone, pre, &obs, &terrain).expect("générateur");
    let g = match pinceaux {
        Some(p) => g.avec_pinceaux(p),
        None => g,
    };
    triees(g.generer_zone().0)
}

fn distance_m(i: &Instance, c: [f32; 2]) -> f32 {
    let p = i.position_m();
    let (dx, dz) = (p[0] - c[0], p[2] - c[1]);
    (dx * dx + dz * dz).sqrt()
}

#[test]
fn pinceau_vide_le_cercle_et_ne_touche_que_ses_abords() {
    let zone = zone_test(15.0);
    let pre = pinede();
    let centre = [140.0, 60.0];
    let rayon = 40.0;
    let sans = generer(&zone, &pre, None);
    let p = Pinceaux::nouveaux(vec![
        PinceauDensite::nouveau(Couche::Foret, centre, rayon, 0.0).expect("pinceau"),
    ])
    .expect("pinceaux");
    let avec = generer(&zone, &pre, Some(&p));
    let dedans = |v: &[Instance]| v.iter().filter(|i| distance_m(i, centre) < rayon * 0.75).count();
    assert!(
        dedans(&sans) > 20,
        "le cercle doit contenir des plantes sans pinceau"
    );
    assert_eq!(dedans(&avec), 0, "facteur 0 : rien au cœur du cercle");
    assert!(avec.len() < sans.len());
    // L'espacement compare des tirages valides : au-delà du rayon + l'espacement maximal, rien ne change.
    let loin = rayon + pre.espacement_max_m() + 0.01;
    let garder = |v: &[Instance]| -> Vec<Instance> {
        v.iter()
            .filter(|i| distance_m(i, centre) > loin)
            .copied()
            .collect()
    };
    assert_eq!(garder(&sans), garder(&avec));
}

#[test]
fn pinceau_d_une_autre_couche_ou_absent_sans_effet() {
    let zone = zone_test(15.0);
    let pre = pinede();
    let sans = generer(&zone, &pre, None);
    let herbe = Pinceaux::nouveaux(vec![
        PinceauDensite::nouveau(Couche::Herbe, [140.0, 60.0], 80.0, 0.0).expect("pinceau"),
    ])
    .expect("pinceaux");
    assert_eq!(generer(&zone, &pre, Some(&herbe)), sans);
    assert_eq!(generer(&zone, &pre, Some(&Pinceaux::default())), sans);
    // Un pinceau de facteur 1 ne change rien non plus (produit exact).
    let neutre = Pinceaux::nouveaux(vec![
        PinceauDensite::nouveau(Couche::Foret, [140.0, 60.0], 80.0, 1.0).expect("pinceau"),
    ])
    .expect("pinceaux");
    assert_eq!(generer(&zone, &pre, Some(&neutre)), sans);
}

#[test]
fn deterministe_avec_pinceaux_quel_que_soit_l_ordre_des_cellules() {
    let zone = zone_test(15.0);
    let pre = pinede();
    // Deux pinceaux qui se recouvrent et coupent des limites de cellules.
    let p = Pinceaux::nouveaux(vec![
        PinceauDensite::nouveau(Couche::Foret, [64.0, 64.0], 50.0, 0.3).expect("pinceau"),
        PinceauDensite::nouveau(Couche::Foret, [100.0, 40.0], 35.0, 0.5).expect("pinceau"),
    ])
    .expect("pinceaux");
    let obs = Obstacles::new(-100.0);
    let terrain = TerrainPlat { altitude_m: 10.0 };
    let g = Generateur::new(&zone, &pre, &obs, &terrain)
        .expect("générateur")
        .avec_pinceaux(&p);
    let a = triees(g.generer_zone().0);
    let mut cellules: Vec<Cellule> = g.cellules().collect();
    let mut alea = Alea::new(7);
    for i in (1..cellules.len()).rev() {
        let j = (alea.suivant() % (i as u64 + 1)) as usize;
        cellules.swap(i, j);
    }
    let mut b = Vec::new();
    for c in cellules {
        b.extend(g.generer_cellule(c).0);
    }
    assert!(a.len() > 300);
    assert_eq!(a, triees(b));
}

#[test]
fn pinceaux_pieges_refuses() {
    let ok = |c: [f32; 2], r: f32, f: f32| PinceauDensite::nouveau(Couche::Foret, c, r, f);
    assert!(ok([0.0, 0.0], 10.0, 0.5).is_ok());
    for (c, r, f) in [
        ([0.0, 0.0], f32::NAN, 0.5),
        ([0.0, 0.0], 0.5, 0.5),
        ([0.0, 0.0], 201.0, 0.5),
        ([0.0, 0.0], 10.0, -0.1),
        ([0.0, 0.0], 10.0, 1.1),
        ([0.0, 0.0], 10.0, f32::NAN),
        ([1.0e6, 0.0], 10.0, 0.5),
        ([f32::INFINITY, 0.0], 10.0, 0.5),
    ] {
        assert!(ok(c, r, f).is_err(), "accepté à tort : {c:?} {r} {f}");
    }
    let un = ok([10.0, 10.0], 5.0, 0.0).expect("pinceau");
    assert!(Pinceaux::nouveaux(vec![un; MAX_PINCEAUX_CELLULE]).is_ok());
    assert_eq!(
        Pinceaux::nouveaux(vec![un; MAX_PINCEAUX_CELLULE + 1]),
        Err(ErreurVegetation::PinceauxTropSerres { x: 0, z: 0 })
    );
    assert_eq!(
        Pinceaux::nouveaux(vec![un; MAX_PINCEAUX + 1]),
        Err(ErreurVegetation::TropDePinceaux {
            pinceaux: MAX_PINCEAUX + 1
        })
    );
    // Les champs sont publics : un pinceau construit à la main est revérifié par l'ensemble.
    let faux = PinceauDensite { rayon_m: 1.0e9, ..un };
    assert!(Pinceaux::nouveaux(vec![faux]).is_err());
}

fn carte_essai() -> VegetationCarte {
    let mut v = VegetationCarte::default();
    v.prereglages.insert("pinede".into(), pinede());
    let z = zone_test(15.0);
    v.zones.push(ZoneCarte {
        id: z.id,
        prereglage: "pinede".into(),
        polygone: z.polygone.clone(),
        graine: z.graine,
        lisiere_m: z.lisiere_m,
        densite: z.densite,
    });
    // Valeurs qui ne tombent pas juste en binaire, graine maximale.
    v.zones.push(ZoneCarte {
        id: 9,
        prereglage: "pinede".into(),
        polygone: Polygone::nouveau(vec![[0.1, -0.3], [1234.567, 2.0e-3], [500.25, 999.9]])
            .expect("polygone"),
        graine: u64::MAX,
        lisiere_m: 12.345,
        densite: 0.333,
    });
    v.pinceaux = Pinceaux::nouveaux(vec![
        PinceauDensite::nouveau(Couche::Foret, [64.0, 64.0], 50.0, 0.3).expect("pinceau"),
        PinceauDensite::nouveau(Couche::Herbe, [-10.7, 3.3], 7.77, 0.0).expect("pinceau"),
    ])
    .expect("pinceaux");
    v
}

fn lire(json: &str) -> Result<VegetationCarte, String> {
    let v: VegetationCarte = serde_json::from_str(json).map_err(|e| e.to_string())?;
    v.valider().map_err(|e| e.to_string())?;
    Ok(v)
}

#[test]
fn fichier_aller_retour_sans_perte() {
    let v = carte_essai();
    v.valider().expect("carte d'essai valide");
    let texte = serde_json::to_string_pretty(&v).expect("écriture");
    let relu = lire(&texte).expect("relecture");
    assert_eq!(relu, v);
    assert_eq!(serde_json::to_string_pretty(&relu).expect("réécriture"), texte);
    // Les zones relues génèrent exactement les mêmes plantes que les zones d'origine.
    let pretes = relu.zones_pretes().expect("zones prêtes");
    let (zone, pre) = &pretes[0];
    assert_eq!(
        generer(zone, pre, Some(&relu.pinceaux)),
        generer(&zone_test(15.0), &pinede(), Some(&v.pinceaux))
    );
}

#[test]
fn fichier_vide_par_defaut() {
    let v = VegetationCarte::default();
    assert!(v.est_vide());
    v.valider().expect("vide valide");
    let texte = serde_json::to_string(&v).expect("écriture");
    assert_eq!(
        texte,
        r#"{"format":"mcfvegetation","version":1,"version_algorithme":1}"#
    );
    assert_eq!(lire(&texte).expect("relecture"), v);
}

const BASE: &str = r#"{"format":"mcfvegetation","version":1,"version_algorithme":1,
 "prereglages":{"pinede":{"nom":"Pinède","couche":"foret","densite_ha":200.0,
   "especes":[{"catalogue":1,"sorte":"arbre","espacement_m":7.0,"poids_coeur":1.0,"poids_lisiere":0.2,
     "pente_max":0.8,"altitude_min_m":-5.0,"altitude_max_m":500.0,"variation_echelle":0.2,"inclinaison_max_mrad":120}],
   "bosquets":{"echelle_m":45.0,"clairieres":0.3,"densite_clairiere":0.1}}},
 "zones":[{"id":1,"prereglage":"pinede","polygone":[[0.0,0.0],[100.0,0.0],[100.0,100.0]],"graine":5,
   "lisiere_m":10.0,"densite":1.0}],
 "pinceaux":[{"couche":"foret","centre":[50.0,50.0],"rayon_m":10.0,"facteur":0.0}]}"#;

#[test]
fn cartes_piegees_refusees() {
    lire(BASE).expect("la base des cas est valide");
    let cas: &[(&str, &str, &str)] = &[
        ("format", "mcfvegetation", "mcfpaysage"),
        ("version du fichier", r#""version":1,"#, r#""version":2,"#),
        (
            "algorithme plus récent",
            r#""version_algorithme":1"#,
            r#""version_algorithme":2"#,
        ),
        (
            "champ inconnu en tête",
            r#""zones":"#,
            r#""script":"rm -rf /","zones":"#,
        ),
        (
            "chemin dans une espèce",
            r#""catalogue":1,"#,
            r#""catalogue":1,"modele":"../../x.glb","#,
        ),
        ("sorte inconnue", r#""sorte":"arbre""#, r#""sorte":"cactus""#),
        (
            "couche inconnue",
            r#""couche":"foret","densite_ha""#,
            r#""couche":"lave","densite_ha""#,
        ),
        (
            "polygone de 2 points",
            "[[0.0,0.0],[100.0,0.0],[100.0,100.0]]",
            "[[0.0,0.0],[100.0,0.0]]",
        ),
        (
            "polygone plat",
            "[[0.0,0.0],[100.0,0.0],[100.0,100.0]]",
            "[[0.0,0.0],[50.0,0.0],[100.0,0.0]]",
        ),
        ("coordonnée hors du monde", "[100.0,100.0]]", "[1e9,100.0]]"),
        ("coordonnée infinie en f32", "[100.0,100.0]]", "[1e39,100.0]]"),
        (
            "préréglage inconnu",
            r#""prereglage":"pinede""#,
            r#""prereglage":"chene""#,
        ),
        ("graine négative", r#""graine":5"#, r#""graine":-1"#),
        ("densité de zone > 1", r#""densite":1.0"#, r#""densite":1.5"#),
        ("lisière > 50 m", r#""lisiere_m":10.0"#, r#""lisiere_m":60.0"#),
        ("densité absurde", r#""densite_ha":200.0"#, r#""densite_ha":1e9"#),
        ("espacement nul", r#""espacement_m":7.0"#, r#""espacement_m":0.0"#),
        (
            "inclinaison hors u16",
            r#""inclinaison_max_mrad":120"#,
            r#""inclinaison_max_mrad":70000"#,
        ),
        ("nom avec contrôle", r#""nom":"Pinède""#, r#""nom":"Pin\u0007de""#),
        ("pinceau facteur 2", r#""facteur":0.0"#, r#""facteur":2.0"#),
        ("pinceau rayon nul", r#""rayon_m":10.0"#, r#""rayon_m":0.0"#),
        ("pinceau rayon infini", r#""rayon_m":10.0"#, r#""rayon_m":1e39"#),
        (
            "champ inconnu de pinceau",
            r#""facteur":0.0"#,
            r#""facteur":0.0,"x":1"#,
        ),
        ("champ manquant", r#""lisiere_m":10.0,"#, ""),
    ];
    for (nom, de, vers) in cas {
        assert!(BASE.contains(de), "cas « {nom} » : motif absent de la base");
        let json = BASE.replacen(de, vers, 1);
        assert!(lire(&json).is_err(), "accepté à tort : {nom}");
    }
    // Nom de préréglage qui ressemble à un chemin.
    let json = BASE
        .replace(r#""pinede""#, r#""../pinede""#)
        .replace(r#""pinede":{"#, r#""../pinede":{"#);
    assert_eq!(
        lire(&json).expect_err("refus attendu"),
        ErreurVegetation::IdentifiantInvalide.to_string()
    );
    // Deux zones de même identifiant.
    let zone = r#"{"id":1,"prereglage":"pinede","polygone":[[0.0,0.0],[100.0,0.0],[100.0,100.0]],"graine":5,
   "lisiere_m":10.0,"densite":1.0}"#;
    let json = BASE.replacen(zone, &format!("{zone},{zone}"), 1);
    assert_ne!(json, BASE);
    assert!(lire(&json).is_err(), "zones en double");
    // Polygone de 1 025 points.
    let points: Vec<String> = (0..=MAX_POINTS_POLYGONE)
        .map(|i| {
            // Arc de parabole fermé par sa corde : polygone simple, aire non nulle.
            format!("[{i}.0,{}]", (i * i) as f32 / 1000.0)
        })
        .collect();
    let json = BASE.replacen(
        "[[0.0,0.0],[100.0,0.0],[100.0,100.0]]",
        &format!("[{}]", points.join(",")),
        1,
    );
    assert!(lire(&json).is_err(), "polygone trop long");
    // 4 097 zones.
    let zones: Vec<String> = (0..=MAX_ZONES)
        .map(|i| zone.replacen(r#""id":1"#, &format!(r#""id":{i}"#), 1))
        .collect();
    let json = BASE.replacen(zone, &zones.join(","), 1);
    assert_eq!(
        lire(&json).expect_err("refus attendu"),
        ErreurVegetation::TropDeZones { zones: MAX_ZONES + 1 }.to_string()
    );
    // 257 préréglages.
    let pre = &BASE[BASE.find(r#"{"nom""#).expect("préréglage")
        ..BASE
            .find(
                r#"},
 "zones""#,
            )
            .expect("fin des préréglages")];
    let pres: Vec<String> = (0..=MAX_PREREGLAGES)
        .map(|i| format!(r#""p{i}":{pre}"#))
        .collect();
    let json = BASE.replacen(
        &format!(r#""pinede":{pre}"#),
        &format!(r#""pinede":{pre},{}"#, pres.join(",")),
        1,
    );
    assert_ne!(json, BASE);
    assert!(
        matches!(lire(&json), Err(e) if e.contains("préréglages")),
        "trop de préréglages"
    );
    // 65 pinceaux sur la même cellule.
    let p = r#"{"couche":"foret","centre":[50.0,50.0],"rayon_m":10.0,"facteur":0.0}"#;
    let json = BASE.replacen(p, &vec![p; MAX_PINCEAUX_CELLULE + 1].join(","), 1);
    assert!(lire(&json).is_err(), "pinceaux trop serrés");
}
