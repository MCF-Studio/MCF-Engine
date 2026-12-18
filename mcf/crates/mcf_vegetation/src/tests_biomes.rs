//! Tests des biomes peints (consigne N1) : palettes, image de densité, génération, neige, fichiers piégés.

use std::collections::BTreeMap;
use std::time::Instant;

use crate::biome::{ID_BIOMES, Palettes};
use crate::densite::{CoucheDensite, MAGIE, MAX_TUILES, TEXELS_TUILE, Tuile};
use crate::fichier::{BiomeCarte, VegetationCarte};
use crate::geometrie::Polygone;
use crate::hachage::combiner;
use crate::neige::NeigeAltitude;
use crate::obstacles::{Obstacles, Terrain, TerrainPlat};
use crate::tests::triees;
use crate::zone::Cellule;
use crate::{ErreurVegetation, Generateur, Instance, Motif};

const PALETTES: &str = include_str!("../../mcf_editor/assets/nature/biomes.json");

fn palettes() -> Palettes {
    let p: Palettes = serde_json::from_str(PALETTES).expect("palettes lisibles");
    p.valider().expect("palettes valides");
    p
}

fn carre(x0: f32, z0: f32, x1: f32, z1: f32) -> Polygone {
    Polygone::nouveau(vec![[x0, z0], [x1, z0], [x1, z1], [x0, z1]]).expect("carré")
}

/// Toutes les instances d'une strate peinte, cellule par cellule.
fn generer(g: &Generateur<'_>, ordre_inverse: bool) -> Vec<Instance> {
    let mut cellules: Vec<Cellule> = g.cellules().collect();
    if ordre_inverse {
        cellules.reverse();
    }
    let mut v = Vec::new();
    for c in cellules {
        v.extend(g.generer_cellule(c).0);
    }
    triees(v)
}

#[test]
fn palettes_livrees_valides_et_cinq_biomes() {
    let p = palettes();
    for id in ["campagne", "prairie", "bord_de_route", "desert", "montagne"] {
        assert!(p.biomes.contains_key(id), "biome {id} absent");
    }
    assert!(p.biomes["campagne"].arret_neige);
    assert!(!p.biomes["montagne"].arret_neige);
}

#[test]
fn palette_piegee_refusee() {
    let mut p = palettes();
    // Chemin de fichier à la place d'un identifiant de modèle.
    p.biomes.get_mut("prairie").expect("prairie").strates[0].plantes[0].modele = "../../secret.glb".into();
    assert_eq!(
        p.valider(),
        Err(dans_biome("prairie", ErreurVegetation::IdentifiantInvalide))
    );
    let mut p = palettes();
    p.biomes.get_mut("desert").expect("désert").strates[0].densite_ha = 1.0e9;
    assert!(p.valider().is_err());
    let mut p = palettes();
    p.biomes.get_mut("desert").expect("désert").strates[0].plantes[0].distance_m = f32::NAN;
    assert!(p.valider().is_err());
    let mut p = palettes();
    p.biomes.insert("Majuscules".into(), p.biomes["desert"].clone());
    assert_eq!(p.valider(), Err(ErreurVegetation::IdentifiantInvalide));
    // Champ inconnu.
    let texte = PALETTES.replacen("\"arret_neige\"", "\"script\": 1, \"arret_neige\"", 1);
    assert!(serde_json::from_str::<Palettes>(&texte).is_err());
}

fn dans_biome(id: &str, e: ErreurVegetation) -> ErreurVegetation {
    ErreurVegetation::Dans {
        ou: format!("biome {id}"),
        erreur: Box::new(e),
    }
}

#[test]
fn pinceau_gomme_et_annulation() {
    let mut c = CoucheDensite::default();
    let avant = c.peindre([100.0, 100.0], 20.0, 1.0, false).expect("peindre");
    assert!(!c.is_empty());
    assert!((c.facteur_m(100.0, 100.0) - 1.0).abs() < 1e-6, "plein au centre");
    assert_eq!(c.facteur_m(100.0, 140.0), 0.0, "rien hors du cercle");
    let copie = c.clone();
    // Force faible : la densité monte un peu, sans atteindre le plein.
    let mut d = CoucheDensite::default();
    d.peindre([0.0, 0.0], 10.0, 0.3, false).expect("peindre");
    let f = d.facteur_m(0.0, 0.0);
    assert!(f > 0.25 && f < 0.35, "force 0,3 : {f}");
    // Gomme pleine : tout disparaît, les tuiles vides aussi.
    let gomme = c.peindre([100.0, 100.0], 40.0, 1.0, true).expect("gomme");
    assert!(c.is_empty());
    // Annuler la gomme rend exactement l'image d'avant ; annuler le premier geste rend la couche vide.
    c.restaurer(gomme);
    assert_eq!(c, copie);
    c.restaurer(avant);
    assert!(c.is_empty());
    // Bornes du pinceau.
    assert!(c.peindre([0.0, 0.0], 0.0, 1.0, false).is_err());
    assert!(c.peindre([0.0, 0.0], 10.0, 2.0, false).is_err());
    assert!(c.peindre([f32::NAN, 0.0], 10.0, 1.0, false).is_err());
}

#[test]
fn zone_polygone_remplit_et_vide() {
    let mut c = CoucheDensite::default();
    let p = carre(0.0, 0.0, 200.0, 120.0);
    c.remplir(&p, 255).expect("remplir");
    assert_eq!(c.facteur_m(100.0, 60.0), 1.0);
    assert_eq!(c.facteur_m(300.0, 60.0), 0.0);
    // Surface : 200 × 120 m = 2,4 ha (à un texel de bord près).
    let s = c.surface_ha();
    assert!((s - 2.4).abs() < 0.15, "surface {s}");
    c.vider(&p).expect("vider");
    assert!(c.is_empty());
}

#[test]
fn foret_peinte_deterministe_dans_l_image_et_identifiants_reserves() {
    let p = palettes();
    let biome = &p.biomes["campagne"];
    let pre = biome.strates[0].prereglage(&biome.nom);
    let mut couche = CoucheDensite::default();
    couche
        .remplir(&carre(0.0, 0.0, 300.0, 300.0), 255)
        .expect("remplir");
    couche.peindre([300.0, 150.0], 60.0, 1.0, true).expect("gomme");
    let obs = Obstacles::default();
    let terrain = TerrainPlat { altitude_m: 50.0 };
    let id = crate::biome::id_strate(0, 0);
    let g = Generateur::peint(id, 7, 1.0, &couche, &pre, &obs, &terrain).expect("générateur");
    let a = generer(&g, false);
    let b = generer(&g, true);
    assert_eq!(a, b, "même résultat quel que soit l'ordre des cellules");
    assert!(a.len() > 500, "forêt de 9 ha : {} arbres", a.len());
    for i in &a {
        assert!(i.id.zone >= ID_BIOMES);
        assert!(
            couche.facteur_cm(i.x_cm, i.z_cm) > 0.0,
            "arbre hors de la peinture"
        );
    }
    // La gomme a creusé une clairière : rien au cœur du cercle gommé.
    assert!(a.iter().all(|i| {
        let dx = i.x_cm as f32 / 100.0 - 300.0;
        let dz = i.z_cm as f32 / 100.0 - 150.0;
        dx * dx + dz * dz > 25.0 * 25.0
    }));
    // Densité globale à 0,5 : environ deux fois moins d'arbres.
    let g2 = Generateur::peint(id, 7, 0.5, &couche, &pre, &obs, &terrain).expect("générateur");
    let n2 = generer(&g2, false).len();
    assert!(n2 < a.len() * 3 / 4, "densité 0,5 : {n2} contre {}", a.len());
}

/// Gomme à bord net (E6, décision de Boss) : après un coup de gomme de 3 m ou de 30 m, la régénération ne remet
/// aucune plante dans le disque gommé (arbres tirés par cellule, herbe dense en grille), centres hors de la grille
/// des texels compris.
#[test]
fn gomme_aucune_plante_ne_revient_dans_le_disque() {
    use crate::geometrie::Boite;
    use crate::prereglage::Couche;
    let p = palettes();
    let obs = Obstacles::default();
    let terrain = TerrainPlat { altitude_m: 50.0 };
    let campagne = &p.biomes["campagne"];
    let arbres = campagne.strates[0].prereglage(&campagne.nom);
    let prairie = &p.biomes["prairie"];
    let (rang, herbe) = prairie
        .strates
        .iter()
        .enumerate()
        .find(|(_, s)| s.couche == Couche::Herbe)
        .expect("strate d'herbe de la prairie");
    let herbe = herbe.prereglage(&prairie.nom);
    for rayon in [3.0f32, 30.0] {
        for centre in [[150.0f32, 150.0], [101.37, 187.9], [62.0, 233.3]] {
            let mut couche = CoucheDensite::default();
            couche
                .remplir(&carre(0.0, 0.0, 300.0, 300.0), 255)
                .expect("remplir");
            couche.peindre(centre, rayon, 1.0, true).expect("gomme");
            let dans = |x_cm: i32, z_cm: i32| {
                let dx = x_cm as f32 / 100.0 - centre[0];
                let dz = z_cm as f32 / 100.0 - centre[1];
                dx * dx + dz * dz < rayon * rayon
            };
            let g = Generateur::peint(
                crate::biome::id_strate(0, 0),
                7,
                1.0,
                &couche,
                &arbres,
                &obs,
                &terrain,
            )
            .expect("générateur des arbres");
            let a = generer(&g, false);
            assert!(a.len() > 500, "forêt autour : {} arbres", a.len());
            let revenus = a.iter().filter(|i| dans(i.x_cm, i.z_cm)).count();
            assert_eq!(revenus, 0, "arbres revenus, gomme {rayon} m en {centre:?}");
            let g = Generateur::peint(
                crate::biome::id_strate(1, rang),
                11,
                1.0,
                &couche,
                &herbe,
                &obs,
                &terrain,
            )
            .expect("générateur de l'herbe");
            let m = rayon + 16.0;
            let boite = Boite {
                min: [centre[0] - m, centre[1] - m],
                max: [centre[0] + m, centre[1] + m],
            };
            let (touffes, _) = g.generer_grille(boite, 1.0);
            assert!(!touffes.is_empty(), "herbe autour du disque");
            let revenues = touffes.iter().filter(|i| dans(i.x_cm, i.z_cm)).count();
            assert_eq!(revenues, 0, "touffes revenues, gomme {rayon} m en {centre:?}");
        }
    }
}

/// Herbe dense (V5) : la grille couvre la boîte sans doublon entre deux boîtes voisines, suit la peinture et la gomme,
/// ne dépasse pas une touffe par case, et donne le même résultat à chaque appel.
#[test]
fn herbe_dense_en_grille() {
    use crate::geometrie::Boite;
    use crate::prereglage::Couche;
    let p = palettes();
    let biome = &p.biomes["prairie"];
    let (rang, strate) = biome
        .strates
        .iter()
        .enumerate()
        .find(|(_, s)| s.couche == Couche::Herbe)
        .expect("strate d'herbe de la prairie");
    let pre = strate.prereglage(&biome.nom);
    let mut couche = CoucheDensite::default();
    couche
        .remplir(&carre(0.0, 0.0, 128.0, 128.0), 255)
        .expect("remplir");
    couche.peindre([72.0, 72.0], 10.0, 1.0, true).expect("gomme");
    let obs = Obstacles::default();
    let terrain = TerrainPlat { altitude_m: 50.0 };
    let id = crate::biome::id_strate(1, rang);
    let g = Generateur::peint(id, 11, 1.0, &couche, &pre, &obs, &terrain).expect("générateur");
    let boite = |x0: f32, z0: f32, cote: f32| Boite {
        min: [x0, z0],
        max: [x0 + cote, z0 + cote],
    };
    // Une boîte de 32 m = deux boîtes de 16 m côte à côte (× 2) : mêmes touffes, aucun doublon.
    let pas = 1.0;
    let (tout, bilan) = g.generer_grille(boite(48.0, 48.0, 32.0), pas);
    let mut morceaux = Vec::new();
    for (x0, z0) in [(48.0, 48.0), (64.0, 48.0), (48.0, 64.0), (64.0, 64.0)] {
        morceaux.extend(g.generer_grille(boite(x0, z0, 16.0), pas).0);
    }
    let tout = triees(tout);
    assert_eq!(tout, triees(morceaux), "découpage en tuiles sans effet");
    assert_eq!(
        tout,
        triees(g.generer_grille(boite(48.0, 48.0, 32.0), pas).0),
        "déterministe"
    );
    // Au plus une touffe par case de 1 m (32 × 32 cases), et une prairie pleine en garde une bonne part.
    assert!(tout.len() <= 32 * 32, "{} touffes", tout.len());
    assert!(tout.len() > 100, "prairie pleine : {} touffes", tout.len());
    assert_eq!(bilan.gardees as usize, tout.len());
    for i in &tout {
        let (x, z) = (i.x_cm as f32 / 100.0, i.z_cm as f32 / 100.0);
        assert!(
            (48.0..80.0).contains(&x) && (48.0..80.0).contains(&z),
            "hors boîte : {x}, {z}"
        );
        // Gomme de 10 m : densité nulle sur 5 m (moitié intérieure), lue entre des texels de 4 m (demi-diagonale
        // 2,83 m) : seul le cœur de 2 m est vide à coup sûr.
        let dx = x - 72.0;
        let dz = z - 72.0;
        assert!(dx * dx + dz * dz > 2.0 * 2.0, "touffe dans la gomme : {x}, {z}");
    }
    // Hors peinture : rien. Pas absurde : borné, sans panique.
    assert!(g.generer_grille(boite(500.0, 500.0, 16.0), pas).0.is_empty());
    assert!(g.generer_grille(boite(0.0, 0.0, 16.0), f32::NAN).0.len() <= 4);
    assert!(g.generer_grille(boite(0.0, 0.0, 16.0), 0.01).0.len() <= 32 * 32);
}

struct Pente {
    /// Altitude = x (m) : 0 m à l'ouest, 2 000 m à l'est.
    pente: f32,
}

impl Terrain for Pente {
    fn altitude(&self, x: f32, _z: f32) -> f32 {
        x * self.pente
    }
    fn pente(&self, _x: f32, _z: f32) -> f32 {
        self.pente
    }
}

#[test]
fn biome_arrete_sous_la_neige_avec_fondu() {
    let p = palettes();
    let biome = &p.biomes["campagne"];
    let pre = biome.strates[2].prereglage(&biome.nom);
    let mut couche = CoucheDensite::default();
    couche
        .remplir(&carre(0.0, 0.0, 1_000.0, 64.0), 255)
        .expect("remplir");
    let obs = Obstacles::default();
    let terrain = Pente { pente: 1.0 / 1.0 };
    let neige = NeigeAltitude {
        altitude_debut_m: 400.0,
        fondu_m: 200.0,
        pente_max: 1.5,
    };
    let id = crate::biome::id_strate(0, 2);
    let g = Generateur::peint(id, 3, 1.0, &couche, &pre, &obs, &terrain)
        .expect("générateur")
        .avec_neige(Some(neige));
    let v = generer(&g, false);
    let compter = |a: f32, b: f32| v.iter().filter(|i| i.altitude_m >= a && i.altitude_m < b).count();
    let bas = compter(100.0, 300.0);
    let fondu = compter(450.0, 550.0) * 2;
    let haut = compter(620.0, 1_000.0);
    assert!(bas > 1_000, "herbe sous la neige : {bas}");
    assert!(fondu > 0 && fondu < bas, "fondu : {fondu} pour {bas}");
    assert_eq!(haut, 0, "rien sous la neige pleine");
    // Sans arrêt (biome de montagne) : l'herbe monte jusqu'au sommet.
    let g = Generateur::peint(id, 3, 1.0, &couche, &pre, &obs, &terrain).expect("générateur");
    let (_, bilan) = g.generer_cellule(Cellule { x: 12, z: 0 });
    assert_eq!(bilan.refus(Motif::Neige), 0);
    assert!(bilan.gardees > 0);
}

#[test]
fn neige_bornes() {
    assert!(NeigeAltitude::default().valider().is_ok());
    for n in [
        NeigeAltitude {
            fondu_m: 0.0,
            ..NeigeAltitude::default()
        },
        NeigeAltitude {
            altitude_debut_m: f32::INFINITY,
            ..NeigeAltitude::default()
        },
        NeigeAltitude {
            pente_max: -1.0,
            ..NeigeAltitude::default()
        },
    ] {
        assert!(n.valider().is_err(), "{n:?}");
    }
    let n = NeigeAltitude::default();
    assert_eq!(n.couverture(0.0, 0.0), 0.0);
    assert_eq!(n.couverture(5_000.0, 0.0), 1.0);
    assert_eq!(n.couverture(5_000.0, 5.0), 0.0, "falaise : la neige ne tient pas");
}

#[test]
fn fichier_densite_aller_retour_et_pieges() {
    let mut c = CoucheDensite::default();
    c.peindre([10.0, -30.0], 50.0, 0.7, false).expect("peindre");
    c.remplir(&carre(500.0, 500.0, 700.0, 640.0), 200)
        .expect("remplir");
    let o = c.encoder();
    assert_eq!(CoucheDensite::decoder(&o).expect("relire"), c);
    // Une tuile pleine tient en quelques octets.
    let mut pleine = CoucheDensite::default();
    pleine
        .remplir(&carre(0.0, 0.0, 64.0, 64.0), 255)
        .expect("remplir");
    assert!(pleine.encoder().len() < 40, "{} octets", pleine.encoder().len());

    let refuse = |o: &[u8]| CoucheDensite::decoder(o).is_err();
    assert!(refuse(b""));
    assert!(refuse(b"MCFVDEN2\0\0\0\0"));
    assert!(refuse(&o[..o.len() - 1]), "tronqué");
    let mut plus = o.clone();
    plus.push(0);
    assert!(refuse(&plus), "octet en trop");
    // Nombre de tuiles absurde : refusé avant toute allocation.
    let mut n = MAGIE.to_vec();
    n.extend_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(
        CoucheDensite::decoder(&n),
        Err(ErreurVegetation::TropDeTuiles)
    ));
    // Plages qui débordent de la tuile.
    let mut d = MAGIE.to_vec();
    d.extend_from_slice(&1u32.to_le_bytes());
    d.extend_from_slice(&0i32.to_le_bytes());
    d.extend_from_slice(&0i32.to_le_bytes());
    d.extend_from_slice(&2u16.to_le_bytes());
    d.extend_from_slice(&[255, 9, 255, 9]);
    assert!(refuse(&d));
    // Tuile vide, tuile en double, tuile hors du monde.
    let vide: Tuile = [0; TEXELS_TUILE];
    let pleine_t: Tuile = [9; TEXELS_TUILE];
    let cel = |x, z| Cellule { x, z };
    assert!(CoucheDensite::depuis_tuiles([(cel(0, 0), vide)]).is_err());
    assert!(CoucheDensite::depuis_tuiles([(cel(0, 0), pleine_t), (cel(0, 0), pleine_t)]).is_err());
    assert!(CoucheDensite::depuis_tuiles([(cel(i32::MAX, 0), pleine_t)]).is_err());
    const { assert!(MAX_TUILES >= 250_000, "toute la carte de 32 km tient") };
}

#[test]
fn carte_avec_biomes_aller_retour_et_bornes() {
    let p = palettes();
    let mut v = VegetationCarte::default();
    assert!(v.est_vide());
    let mut densite = CoucheDensite::default();
    densite.peindre([0.0, 0.0], 30.0, 1.0, false).expect("peindre");
    v.biomes.insert(
        "desert".into(),
        BiomeCarte {
            biome: p.biomes["desert"].clone(),
            graine: 11,
            densite,
        },
    );
    v.densite_globale = 0.8;
    v.neige = Some(NeigeAltitude::default());
    v.valider().expect("valide");
    assert!(!v.est_vide());
    assert_eq!(v.strates().len(), 3);
    let texte = serde_json::to_string(&v).expect("écrire");
    let relu: VegetationCarte = serde_json::from_str(&texte).expect("relire");
    // L'image de densité est enregistrée à part (fichier binaire) : le JSON n'en porte rien.
    assert!(relu.biomes["desert"].densite.is_empty());
    assert_eq!(relu.biomes["desert"].biome, v.biomes["desert"].biome);
    assert_eq!(relu.neige, v.neige);
    // Une carte sans biome écrit le même JSON qu'avant (V2).
    let sans = serde_json::to_string(&VegetationCarte::default()).expect("écrire");
    assert!(!sans.contains("biomes") && !sans.contains("neige") && !sans.contains("densite_globale"));

    let mut b = v.clone();
    b.densite_globale = 1.5;
    assert!(b.valider().is_err());
    let mut b = v.clone();
    b.neige = Some(NeigeAltitude {
        fondu_m: -3.0,
        ..NeigeAltitude::default()
    });
    assert!(b.valider().is_err());
    let mut b = v.clone();
    b.biomes.get_mut("desert").expect("désert").biome.strates.clear();
    assert!(b.valider().is_err());
}

#[test]
fn zone_polygonale_dans_la_plage_des_biomes_refusee() {
    let mut v = VegetationCarte::default();
    let mut pre = BTreeMap::new();
    pre.insert("pinede".to_string(), crate::tests::pinede());
    v.prereglages = pre;
    v.zones.push(crate::fichier::ZoneCarte {
        id: ID_BIOMES + 1,
        prereglage: "pinede".into(),
        polygone: carre(0.0, 0.0, 10.0, 10.0),
        graine: 1,
        lisiere_m: 0.0,
        densite: 1.0,
    });
    assert_eq!(
        v.valider(),
        Err(ErreurVegetation::IdentifiantReserve { id: ID_BIOMES + 1 })
    );
}

/// Critère N1 : une forêt de 1 km² se calcule vite (mesure brute, profil du test). Sert de garde-fou, pas de banc.
#[test]
fn foret_d_un_km2_temps_mesure() {
    let p = palettes();
    let biome = &p.biomes["campagne"];
    let mut couche = CoucheDensite::default();
    couche
        .remplir(&carre(0.0, 0.0, 1_000.0, 1_000.0), 255)
        .expect("remplir");
    let obs = Obstacles::default();
    let terrain = TerrainPlat { altitude_m: 80.0 };
    let debut = Instant::now();
    let mut total = 0usize;
    let mut h = 0u64;
    for (i, s) in biome.strates.iter().enumerate() {
        let pre = s.prereglage(&biome.nom);
        let g = Generateur::peint(
            crate::biome::id_strate(0, i),
            5,
            1.0,
            &couche,
            &pre,
            &obs,
            &terrain,
        )
        .expect("générateur");
        let v = generer(&g, false);
        total += v.len();
        h = combiner(h, v.len() as u64);
        println!("strate {i} ({:?}) : {} instances", s.couche, v.len());
    }
    let ms = debut.elapsed().as_secs_f64() * 1000.0;
    println!("forêt de 1 km² : {total} instances en {ms:.0} ms (empreinte des tailles {h:#X})");
    assert!(total > 20_000, "{total}");
    // Profil dev non optimisé sur le serveur : borne large. Le critère d'une minute vise l'éditeur (release).
    assert!(ms < 60_000.0, "{ms} ms");
}
