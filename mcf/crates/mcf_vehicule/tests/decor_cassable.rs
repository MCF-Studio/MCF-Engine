//! Obstacle cassable du décor : [`Sol::impulsion_max_ns`] (spec : `mcf/docs/destruction.md`, § 4.2).
//! Le décor est un sol plan et un poteau en boîte, devant la berline de référence ramenée à 1 400 kg.
//!
//! Mesure brute : `cargo test -p mcf_vehicule --test decor_cassable -- --nocapture`.

use std::sync::Arc;

use bevy::prelude::*;
use mcf_vehicule::fiche::BERLINE;
use mcf_vehicule::{
    AutreChoc, Boite, ChocVehicule, Commandes, Contact, EtatDynamique, Fiche, PlanDecor, Preferences, Sol,
    SolAvecBoites, Vehicule,
};

/// Pas fixe du serveur (30 par seconde).
const DT: f32 = 1.0 / 30.0;
const MASSE_KG: f32 = 1_400.0;
const SEUIL_NS: f32 = 6_000.0;
/// Écart entre l'avant de la caisse et le poteau au départ (m).
const ECART_M: f32 = 1.0;

fn vehicule(vitesse: f32) -> Vehicule {
    let mut fiche = Fiche::lire(BERLINE.as_bytes()).expect("la berline de référence est valide");
    fiche.masse_kg = MASSE_KG;
    let mut v = Vehicule::nouveau(Arc::new(fiche), Vec3::ZERO, Quat::IDENTITY);
    v.vitesse = v.avant() * vitesse;
    v
}

/// Avant de la caisse sur l'axe Z (avant = −Z : le plus petit z des coins).
fn avant_z(v: &Vehicule) -> f32 {
    v.boite_caisse()
        .coins()
        .iter()
        .map(|c| c.z)
        .fold(f32::MAX, f32::min)
}

/// Sol plan et un poteau (boîte de 20 cm de côté, 3 m de haut), d'impulsion maximale `max_ns`.
struct SolPoteau {
    decor: SolAvecBoites,
    max_ns: f32,
}

impl SolPoteau {
    /// Poteau à [`ECART_M`] devant la caisse de `v`.
    fn devant(v: &Vehicule, max_ns: f32) -> Self {
        let poteau = Boite {
            centre: Vec3::new(0.0, 1.5, avant_z(v) - ECART_M - 0.1),
            rotation: Quat::IDENTITY,
            demi: Vec3::new(0.1, 1.5, 0.1),
        };
        Self {
            decor: SolAvecBoites {
                boites: vec![poteau],
                ..default()
            },
            max_ns,
        }
    }

    /// Face du poteau tournée vers le véhicule (z).
    fn face_z(&self) -> f32 {
        self.decor.boites[0].centre.z + self.decor.boites[0].demi.z
    }
}

impl Sol for SolPoteau {
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
        self.decor.lancer(origine, direction, longueur)
    }

    fn plans_contre_boite(&self, boite: &Boite, sortie: &mut Vec<PlanDecor>) {
        self.decor.plans_contre_boite(boite, sortie);
    }

    fn impulsion_max_ns(&self, _id: u64) -> f32 {
        self.max_ns
    }
}

/// Bilan d'un essai contre le poteau.
#[derive(Debug, Clone, PartialEq)]
struct Bilan {
    /// Pas fixe de la rupture, vitesse avant ce pas, vitesse après ce pas (m/s), choc de la rupture.
    rupture: Option<(u32, f32, f32, ChocVehicule)>,
    /// Somme des impulsions des chocs des pas d'avant la rupture (N·s).
    impulsion_avant_ns: f32,
    /// Plus forte impulsion d'un pas fixe (N·s).
    plus_fort_ns: f32,
    /// Pas fixes avec un choc.
    pas_avec_choc: u32,
    /// Avancée maximale de l'avant de la caisse derrière la face du poteau (m).
    enfoncement_max: f32,
    /// Vitesse à la fin (m/s).
    vitesse_fin: f32,
    /// État à la fin.
    etat: EtatDynamique,
}

/// Lance la berline à `vitesse` m/s contre le poteau, sans commande, pendant `duree_s`. À la rupture, le poteau
/// sort du décor avant le pas suivant, comme le fait la couche de destruction.
fn essai(vitesse: f32, max_ns: f32, duree_s: f32) -> Bilan {
    let mut v = vehicule(vitesse);
    let mut sol = SolPoteau::devant(&v, max_ns);
    let face = sol.face_z();
    let prefs = Preferences::default();
    let mut bilan = Bilan {
        rupture: None,
        impulsion_avant_ns: 0.0,
        plus_fort_ns: 0.0,
        pas_avec_choc: 0,
        enfoncement_max: f32::MIN,
        vitesse_fin: 0.0,
        etat: v.etat_dynamique(),
    };
    for pas in 0..(duree_s / DT) as u32 {
        let vitesse_avant = v.vitesse.length();
        v.avancer(DT, Commandes::default(), &prefs, &sol);
        if let Some(c) = v.choc {
            bilan.pas_avec_choc += 1;
            bilan.plus_fort_ns = bilan.plus_fort_ns.max(c.impulsion_ns);
            if bilan.rupture.is_none() && v.decor_cede.is_empty() {
                bilan.impulsion_avant_ns += c.impulsion_ns;
            }
        }
        if let Some(c) = v.decor_cede.first().copied() {
            assert!(bilan.rupture.is_none(), "une seule rupture : {bilan:?}");
            assert_eq!(v.decor_cede.len(), 1);
            assert_eq!(v.choc, Some(c), "le choc de la rupture est le choc du pas");
            bilan.rupture = Some((pas, vitesse_avant, v.vitesse.length(), c));
            sol.decor.boites.clear();
        }
        if bilan.rupture.is_none() {
            bilan.enfoncement_max = bilan.enfoncement_max.max(face - avant_z(&v));
        }
    }
    assert_eq!(v.incidents, 0, "divergence : {bilan:?}");
    assert_eq!(v.plans_ignores, 0, "plans refusés : {bilan:?}");
    bilan.vitesse_fin = v.vitesse.length();
    bilan.etat = v.etat_dynamique();
    bilan
}

#[test]
fn poteau_de_6000_ns_a_50_km_h_cede_sans_arreter_la_voiture() {
    let v0 = 50.0 / 3.6;
    let b = essai(v0, SEUIL_NS, 0.5);
    let (pas, avant, apres, choc) = b.rupture.expect("le poteau doit céder");
    let attendu = SEUIL_NS / MASSE_KG;
    println!(
        "poteau {SEUIL_NS} N·s, {MASSE_KG} kg à {:.2} km/h : rupture au pas {pas}, vitesse {:.3} → {:.3} m/s \
         ({:.2} km/h), perte du pas {:.3} m/s (seuil / masse = {attendu:.3}), perte depuis le départ {:.3} m/s, \
         impulsion du choc {:.1} N·s, impulsion des pas d'avant {:.1} N·s, vitesse 0,5 s après le départ {:.3} m/s",
        v0 * 3.6,
        avant,
        apres,
        apres * 3.6,
        avant - apres,
        v0 - apres,
        choc.impulsion_ns,
        b.impulsion_avant_ns,
        b.vitesse_fin,
    );
    assert_eq!(choc.autre, AutreChoc::Decor(0));
    assert!(choc.impulsion_ns >= SEUIL_NS, "signal de rupture : {choc:?}");
    assert!(choc.normale.z > 0.99, "{choc:?}");
    // Le poteau rend au plus son maximum pendant le pas de la rupture : la voiture ne s'arrête pas net.
    assert!(avant - apres <= 1.1 * attendu + 0.1, "{b:?}");
    assert!(avant - apres >= 0.5 * attendu, "{b:?}");
    assert!(apres > 0.5 * v0, "{b:?}");
    // Le poteau est sorti du décor : la voiture continue.
    assert!(b.vitesse_fin > 0.5 * v0, "{b:?}");
    assert!(
        b.etat.centre.z < -ECART_M - 1.0,
        "la voiture a passé le poteau : {b:?}"
    );
}

#[test]
fn sous_le_seuil_le_poteau_tient() {
    // 10 km/h : masse × vitesse = 3 889 N·s, sous les 6 000 N·s du poteau.
    let v0 = 10.0 / 3.6;
    let b = essai(v0, SEUIL_NS, 3.0);
    println!("poteau {SEUIL_NS} N·s à 10 km/h : {b:?}");
    assert!(b.pas_avec_choc > 0, "la caisse n'a pas atteint le poteau : {b:?}");
    assert!(b.rupture.is_none(), "{b:?}");
    assert!(b.plus_fort_ns < SEUIL_NS, "{b:?}");
    assert!(b.enfoncement_max <= 0.05, "{b:?}");
    assert!(b.vitesse_fin < 0.5, "{b:?}");
}

#[test]
fn obstacle_fixe_par_defaut_et_valeur_non_finie() {
    // Maximum infini (corps par défaut du trait) ou pas un nombre : obstacle fixe, la voiture s'arrête.
    let v0 = 50.0 / 3.6;
    let infini = essai(v0, f32::INFINITY, 2.0);
    println!("poteau fixe à 50 km/h : {infini:?}");
    assert!(infini.rupture.is_none(), "{infini:?}");
    assert!(
        infini.plus_fort_ns > SEUIL_NS,
        "le même choc casse un poteau de 6 000 N·s : {infini:?}"
    );
    assert!(infini.enfoncement_max <= 0.05, "{infini:?}");
    assert!(infini.vitesse_fin < 0.5, "{infini:?}");
    // Pas un nombre : le même calcul, au bit près.
    assert_eq!(essai(v0, f32::NAN, 2.0), infini);

    // Le corps par défaut du trait donne le même résultat que la valeur infinie écrite à la main.
    let mut v = vehicule(v0);
    let decor = SolPoteau::devant(&v, f32::INFINITY).decor;
    let prefs = Preferences::default();
    for _ in 0..(2.0 / DT) as u32 {
        v.avancer(DT, Commandes::default(), &prefs, &decor);
        assert!(v.decor_cede.is_empty());
    }
    assert_eq!(v.etat_dynamique(), infini.etat);
}

#[test]
fn maximum_nul_ou_negatif_pas_d_obstacle() {
    // L'obstacle ne retient rien : son plan est retiré. Même résultat, au bit près, que sans poteau.
    let v0 = 50.0 / 3.6;
    let mut sans = vehicule(v0);
    let vide = SolAvecBoites::default();
    let prefs = Preferences::default();
    for _ in 0..(0.5 / DT) as u32 {
        sans.avancer(DT, Commandes::default(), &prefs, &vide);
    }
    for max in [0.0, -1.0, f32::NEG_INFINITY] {
        let b = essai(v0, max, 0.5);
        assert_eq!(b.pas_avec_choc, 0, "{b:?}");
        assert!(b.rupture.is_none(), "{b:?}");
        assert_eq!(b.etat, sans.etat_dynamique(), "maximum {max}");
    }
}

#[test]
fn rupture_deux_fois_bit_a_bit() {
    let v0 = 50.0 / 3.6;
    let a = essai(v0, SEUIL_NS, 1.0);
    assert!(a.rupture.is_some());
    assert_eq!(a, essai(v0, SEUIL_NS, 1.0));
}

#[test]
fn neuf_poteaux_cedent_au_meme_pas_huit_chocs_gardes() {
    // Neuf poteaux faibles (10 N·s) côte à côte : ils cèdent au même pas fixe. Le véhicule garde 8 chocs et
    // compte le neuvième.
    let mut v = vehicule(50.0 / 3.6);
    let mut sol = SolPoteau::devant(&v, 10.0);
    let poteau = sol.decor.boites[0];
    sol.decor.boites = (0..9)
        .map(|i| Boite {
            centre: poteau.centre + Vec3::X * (0.2 * (i as f32 - 4.0)),
            ..poteau
        })
        .collect();
    let prefs = Preferences::default();
    let mut rupture = false;
    for _ in 0..15 {
        v.avancer(DT, Commandes::default(), &prefs, &sol);
        if v.decor_cede.is_empty() {
            assert_eq!(v.decor_cede_ignores, 0);
            continue;
        }
        rupture = true;
        println!(
            "neuf poteaux de 10 N·s : {} chocs gardés, {} ignoré(s), capacité du tampon {}",
            v.decor_cede.len(),
            v.decor_cede_ignores,
            v.decor_cede.capacity()
        );
        assert_eq!(v.decor_cede.len(), 8);
        assert_eq!(v.decor_cede_ignores, 1);
        // Tampon réutilisé : sa capacité de départ suffit, aucune allocation de plus.
        assert_eq!(v.decor_cede.capacity(), 8);
        for (i, c) in v.decor_cede.iter().enumerate() {
            assert_eq!(c.autre, AutreChoc::Decor(i as u64));
            assert!(c.impulsion_ns >= 10.0, "{c:?}");
        }
        break;
    }
    assert!(rupture, "les poteaux doivent céder");
}

/// Sol plan, un mur fixe le long de la voiture (boîte 0) et un poteau cassable devant elle (boîte 1).
struct SolMurPoteau {
    decor: SolAvecBoites,
    /// Impulsion maximale du poteau (N·s). Le mur est fixe.
    max_poteau_ns: f32,
}

impl Sol for SolMurPoteau {
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact> {
        self.decor.lancer(origine, direction, longueur)
    }

    fn plans_contre_boite(&self, boite: &Boite, sortie: &mut Vec<PlanDecor>) {
        self.decor.plans_contre_boite(boite, sortie);
    }

    fn impulsion_max_ns(&self, id: u64) -> f32 {
        if id == 1 {
            self.max_poteau_ns
        } else {
            f32::INFINITY
        }
    }
}

/// Berline qui glisse vers un mur à sa droite (8 m/s) et avance vers un poteau (3 m/s). Le poteau a un maximum
/// fini, trop grand pour céder. Rend, pour chaque pas fixe, le choc le plus fort et les obstacles touchés sans
/// céder.
fn essai_mur_poteau(ecart_poteau: f32) -> Vec<(Option<ChocVehicule>, Vec<ChocVehicule>)> {
    const MAX_POTEAU_NS: f32 = 1.0e6;
    let (avance, glisse) = (3.0, 8.0);
    let mut v = vehicule(avance);
    v.vitesse += Vec3::X * glisse;
    let droite = v
        .boite_caisse()
        .coins()
        .iter()
        .map(|c| c.x)
        .fold(f32::MIN, f32::max);
    // Le mur et le poteau sont atteints au même moment.
    let ecart_mur = ecart_poteau * glisse / avance;
    let mur = Boite {
        centre: Vec3::new(droite + ecart_mur + 0.25, 1.5, 0.0),
        rotation: Quat::IDENTITY,
        demi: Vec3::new(0.25, 1.5, 20.0),
    };
    let poteau = Boite {
        // Le poteau reste devant la caisse pendant toute la glissade : sa face tournée vers la voiture est choisie.
        centre: Vec3::new(0.5 * ecart_mur, 1.5, avant_z(&v) - ecart_poteau - 0.1),
        rotation: Quat::IDENTITY,
        demi: Vec3::new(0.1, 1.5, 0.1),
    };
    let sol = SolMurPoteau {
        decor: SolAvecBoites {
            boites: vec![mur, poteau],
            ..default()
        },
        max_poteau_ns: MAX_POTEAU_NS,
    };
    let prefs = Preferences::default();
    let mut sortie = Vec::new();
    for _ in 0..12 {
        v.avancer(DT, Commandes::default(), &prefs, &sol);
        // Le poteau ne cède pas : son choc est dans `decor_touche`, seul, avec la somme reçue pendant le pas.
        assert!(v.decor_cede.is_empty());
        assert_eq!(v.decor_cede_ignores, 0);
        assert_eq!(v.decor_touche_ignores, 0);
        assert!(v.decor_touche.len() <= 1, "{:?}", v.decor_touche);
        assert_eq!(v.decor_touche.capacity(), 8, "tampon réutilisé");
        for c in &v.decor_touche {
            assert_eq!(c.autre, AutreChoc::Decor(1));
            assert!(c.impulsion_ns > 0.0 && c.impulsion_ns < MAX_POTEAU_NS, "{c:?}");
        }
        // Le choc le plus fort du pas : celui du poteau est alors le même dans les deux sorties.
        if let Some(c) = v.choc
            && c.autre == AutreChoc::Decor(1)
        {
            assert_eq!(v.decor_touche.first(), Some(&c));
        }
        // Le mur est fixe : jamais dans la liste. Sans choc, la liste est vide.
        if v.choc.is_none() {
            assert!(v.decor_touche.is_empty());
        }
        sortie.push((v.choc, v.decor_touche.clone()));
    }
    assert_eq!(v.incidents, 0);
    assert_eq!(v.plans_ignores, 0);
    sortie
}

#[test]
fn mur_et_poteau_au_meme_pas_le_choc_du_poteau_est_donne() {
    // `Vehicule::choc` garde le choc le plus fort du pas. Quand le mur reçoit le choc le plus fort, le choc du
    // poteau cassable resté en place est donné dans `Vehicule::decor_touche` (décision B de Boss).
    let mut trouve = None;
    for i in 0..=20 {
        let ecart = 0.20 + 0.01 * i as f32;
        for (pas, (choc, touches)) in essai_mur_poteau(ecart).iter().enumerate() {
            let (Some(choc), Some(poteau)) = (choc, touches.first()) else {
                continue;
            };
            if choc.autre == AutreChoc::Decor(0) && trouve.is_none() {
                trouve = Some((ecart, pas, *choc, *poteau));
            }
        }
    }
    let (ecart, pas, mur, poteau) =
        trouve.expect("aucun pas avec le mur en choc le plus fort et le poteau touché, de 0,20 m à 0,40 m");
    println!(
        "mur et poteau au même pas : écart du poteau {ecart:.2} m, pas {pas}, mur {:.1} N·s (choc le plus fort), \
         poteau {:.1} N·s (decor_touche)",
        mur.impulsion_ns, poteau.impulsion_ns
    );
    assert!(mur.impulsion_ns > poteau.impulsion_ns);
    // Même état d'entrée : mêmes sorties, au bit près.
    assert_eq!(essai_mur_poteau(ecart), essai_mur_poteau(ecart));
}
