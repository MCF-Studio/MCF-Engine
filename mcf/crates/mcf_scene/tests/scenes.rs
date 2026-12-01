//! Tests du format de scène et du projet : aller-retour exact, fichiers piégés refusés, prefabs.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use mcf_scene::format::{MAX_OCTETS, id_scene_sur};
use mcf_scene::{
    Apparition, CameraScene, Collision, Comportement, Entite, Forme, GenreCollision, GenreLumiere, IdEntite,
    Lumiere, Projet, Scene, Valeur,
};

/// Dossier temporaire propre à un test (effacé au début, pas à la fin : utile pour regarder après un échec).
fn dossier(nom: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mcf_scene_test_{}_{nom}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).expect("dossier temporaire");
    d
}

fn scene_complete() -> Scene {
    let mut s = Scene::nouvelle("Station-service « test »");
    let mut racine = Entite::nouvelle("Pompe");
    racine.position = [1.5, 0.0, -3.25];
    racine.rotation = [0.0, 0.382_683_43, 0.0, 0.923_879_5];
    racine.echelle = [0.81, 0.81, 0.81];
    racine.modele = Some("pompe_essence".into());
    let mut lampe = Entite::nouvelle("Néon");
    lampe.parent = Some(racine.id);
    lampe.position = [0.0, 3.1, 0.0];
    lampe.lumiere = Some(Lumiere {
        couleur: [1.0, 0.9, 0.7],
        ..Lumiere::defaut(GenreLumiere::Spot)
    });
    let mut cam = Entite::nouvelle("Caméra");
    cam.camera = Some(CameraScene {
        fov_deg: 70.0,
        principale: true,
    });
    cam.visible = false;
    let mut zone = Entite::nouvelle("Zone de livraison");
    zone.collision = Some(Collision {
        forme: Forme::Boite {
            taille: [3.0, 2.0, 3.0],
        },
        genre: GenreCollision::Declencheur,
    });
    zone.comportements = vec![Comportement {
        nom: "mission_livraison".into(),
        parametres: BTreeMap::from([
            ("libelle".into(), Valeur::Texte("Livrer le colis".into())),
            ("recompense".into(), Valeur::Nombre(150.0)),
            ("unique".into(), Valeur::Booleen(true)),
            ("sortie".into(), Valeur::Vecteur([0.0, 0.0, -2.0])),
        ]),
    }];
    let mut depart = Entite::nouvelle("Départ");
    depart.apparition = Some(Apparition::default());
    let mut caisse = Entite::nouvelle("Caisse");
    caisse.instance = Some("props/caisse".into());
    caisse.parent = Some(zone.id);
    s.entites = vec![racine, lampe, cam, zone, depart, caisse];
    s
}

#[test]
fn aller_retour_texte_identique() {
    let s = scene_complete();
    let t1 = s.vers_json().expect("écriture");
    let relue = Scene::depuis_json(&t1).expect("relecture");
    assert_eq!(relue, s);
    let t2 = relue.vers_json().expect("réécriture");
    assert_eq!(t1, t2, "deux écritures doivent être identiques octet pour octet");
}

#[test]
fn aller_retour_disque_identique() {
    let d = dossier("disque");
    let p = Projet::ouvrir(&d).expect("projet");
    let s = scene_complete();
    p.ecrire("lieux/station", &s).expect("écriture");
    let octets1 = fs::read(p.chemin("lieux/station").expect("chemin")).expect("lecture");
    let relue = p.lire("lieux/station").expect("relecture");
    assert_eq!(relue, s);
    p.ecrire("lieux/station", &relue).expect("réécriture");
    let octets2 = fs::read(p.chemin("lieux/station").expect("chemin")).expect("lecture");
    assert_eq!(octets1, octets2);
    assert_eq!(p.lister().expect("liste"), vec!["lieux/station".to_string()]);
}

#[test]
fn valeurs_par_defaut_omises() {
    let mut s = Scene::nouvelle("Vide");
    s.entites.push(Entite::nouvelle("Racine"));
    let t = s.vers_json().expect("écriture");
    for absent in [
        "position",
        "rotation",
        "echelle",
        "visible",
        "parent",
        "modele",
        "comportements",
    ] {
        assert!(!t.contains(absent), "« {absent} » ne doit pas être écrit : {t}");
    }
}

fn refus(texte: &str) -> String {
    match Scene::depuis_json(texte) {
        Ok(_) => panic!("fichier piégé accepté : {texte}"),
        Err(e) => e,
    }
}

const ID: &str = "0123456789abcdef";
const ID2: &str = "fedcba9876543210";

fn une_entite(champs: &str) -> String {
    format!(r#"{{"format":"mcfscene","version":1,"nom":"S","entites":[{{"id":"{ID}","nom":"E"{champs}}}]}}"#)
}

#[test]
fn fichiers_pieges_refuses() {
    // Champs inconnus, partout.
    refus(r#"{"format":"mcfscene","version":1,"nom":"S","entites":[],"script":"rm -rf /"}"#);
    refus(&une_entite(r#","composant_bevy":{"bevy_ecs::Foo":{}}"#));
    refus(&une_entite(
        r#","lumiere":{"genre":"point","intensite":10,"code":"x"}"#,
    ));
    refus(&une_entite(
        r#","collision":{"forme":{"boite":{"taille":[1,1,1],"en_plus":1}}}"#,
    ));
    refus(&une_entite(r#","collision":{"forme":{"cone":{"rayon":1}}}"#));
    refus(&une_entite(
        r#","comportements":[{"nom":"porte","code":"print(1)"}]"#,
    ));
    // En-tête.
    refus(r#"{"format":"autre","version":1,"nom":"S"}"#);
    refus(r#"{"format":"mcfscene","version":2,"nom":"S"}"#);
    refus(r#"{"format":"mcfscene","version":1,"nom":""}"#);
    refus("{\"format\":\"mcfscene\",\"version\":1,\"nom\":\"a\\u0007b\"}");
    // Chemins déguisés en identifiants.
    for m in [
        "../x.glb",
        "C:/x.glb",
        "/etc/passwd",
        "props/banc",
        "Banc",
        "a b",
        "",
    ] {
        refus(&une_entite(&format!(r#","modele":"{m}""#)));
    }
    for s in [
        "../secret",
        "a/../b",
        "/abs",
        "C:/x",
        "a\\b",
        "a//b",
        "a/./b",
        "A",
        "a/b/c/d/e/f/g",
    ] {
        assert!(!id_scene_sur(s), "{s}");
        refus(&une_entite(&format!(
            r#","instance":"{}""#,
            s.replace('\\', "\\\\")
        )));
    }
    // Nombres.
    refus(&une_entite(r#","position":[1e39,0,0]"#));
    refus(&une_entite(r#","position":[2000000,0,0]"#));
    refus(&une_entite(r#","echelle":[0,1,1]"#));
    refus(&une_entite(r#","rotation":[0,0,0,2]"#));
    refus(&une_entite(r#","lumiere":{"genre":"point","intensite":-1}"#));
    refus(&une_entite(
        r#","lumiere":{"genre":"spot","intensite":10,"angle_deg":120}"#,
    ));
    refus(&une_entite(r#","camera":{"fov_deg":0}"#));
    refus(&une_entite(r#","collision":{"forme":{"sphere":{"rayon":0}}}"#));
    // Textes.
    let long = "x".repeat(300);
    refus(&une_entite(&format!(
        r#","comportements":[{{"nom":"porte","parametres":{{"texte":"{long}"}}}}]"#
    )));
    refus(&une_entite(r#","comportements":[{"nom":"Porte Coulissante"}]"#));
    refus(&une_entite(r#","apparition":{"groupe":"../joueurs"}"#));
    // Hiérarchie.
    refus(&une_entite(&format!(r#","parent":"{ID2}""#)));
    refus(&une_entite(&format!(r#","parent":"{ID}""#)));
    refus(&format!(
        r#"{{"format":"mcfscene","version":1,"nom":"S","entites":[{{"id":"{ID}","nom":"A","parent":"{ID2}"}},{{"id":"{ID2}","nom":"B","parent":"{ID}"}}]}}"#
    ));
    refus(&format!(
        r#"{{"format":"mcfscene","version":1,"nom":"S","entites":[{{"id":"{ID}","nom":"A"}},{{"id":"{ID}","nom":"B"}}]}}"#
    ));
    refus(r#"{"format":"mcfscene","version":1,"nom":"S","entites":[{"id":"0123456789ABCDEF","nom":"A"}]}"#);
    // Taille et imbrication.
    let profond = format!("{}{}", "[".repeat(5000), "]".repeat(5000));
    assert!(refus(&profond).contains("imbriqué"));
    let gros = format!(
        r#"{{"format":"mcfscene","version":1,"nom":"{}"}}"#,
        "x".repeat(MAX_OCTETS as usize)
    );
    assert!(refus(&gros).contains("trop gros"));
}

#[test]
fn projet_refuse_les_chemins_hors_du_projet() {
    let d = dossier("chemins");
    let p = Projet::ouvrir(&d).expect("projet");
    for id in [
        "../dehors",
        "..",
        "a/../../b",
        "C:/Windows/x",
        "\\\\serveur\\partage",
    ] {
        assert!(p.chemin(id).is_err(), "{id}");
        assert!(p.lire(id).is_err(), "{id}");
        assert!(p.ecrire(id, &Scene::nouvelle("x")).is_err(), "{id}");
    }
    // Rien n'a été écrit hors de scenes/.
    let mut noms: Vec<String> = fs::read_dir(&d)
        .expect("liste")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    noms.sort();
    assert_eq!(noms, vec!["scenes".to_string()]);
}

#[test]
fn fichier_trop_gros_refuse_avant_lecture() {
    let d = dossier("gros");
    let p = Projet::ouvrir(&d).expect("projet");
    let chemin = p.chemin("gros").expect("chemin");
    fs::write(&chemin, vec![b' '; MAX_OCTETS as usize + 10]).expect("écriture");
    assert!(p.lire("gros").expect_err("refus").contains("trop gros"));
}

fn scene_avec_instance(nom: &str, instance: Option<&str>) -> Scene {
    let mut s = Scene::nouvelle(nom);
    let mut e = Entite::nouvelle(format!("{nom}-contenu"));
    e.modele = Some("caisse_bois".into());
    s.entites.push(e);
    if let Some(i) = instance {
        let mut e = Entite::nouvelle(format!("instance de {i}"));
        e.instance = Some(i.into());
        s.entites.push(e);
    }
    s
}

#[test]
fn prefabs_resolus_et_cycles_refuses() {
    let d = dossier("prefabs");
    let p = Projet::ouvrir(&d).expect("projet");
    p.ecrire("c", &scene_avec_instance("C", None)).expect("c");
    p.ecrire("props/b", &scene_avec_instance("B", Some("c")))
        .expect("b");
    p.ecrire("a", &scene_avec_instance("A", Some("props/b")))
        .expect("a");
    let r = p.resoudre("a").expect("résolution");
    assert_eq!(
        r.dependances.keys().cloned().collect::<Vec<_>>(),
        vec!["c", "props/b"]
    );

    // Cycle : c instancie a.
    p.ecrire("c", &scene_avec_instance("C", Some("a"))).expect("c");
    assert!(p.resoudre("a").expect_err("cycle").contains("cycle"));
    // Instance de soi-même (scène en cours d'édition).
    let soi = scene_avec_instance("A", Some("a"));
    assert!(
        p.dependances(&soi, Some("a"))
            .expect_err("cycle")
            .contains("cycle")
    );
    // Prefab absent.
    let absent = scene_avec_instance("X", Some("nulle_part"));
    assert!(p.dependances(&absent, None).is_err());
}

#[test]
fn prefabs_trop_profonds_refuses() {
    let d = dossier("profondeur");
    let p = Projet::ouvrir(&d).expect("projet");
    p.ecrire("n0", &scene_avec_instance("N0", None)).expect("n0");
    for i in 1..=12 {
        p.ecrire(
            &format!("n{i}"),
            &scene_avec_instance("N", Some(&format!("n{}", i - 1))),
        )
        .expect("n");
    }
    assert!(p.resoudre("n5").is_ok());
    assert!(p.resoudre("n12").expect_err("profondeur").contains("profond"));
}

#[test]
fn renommer_dupliquer_supprimer() {
    let d = dossier("gestion");
    let p = Projet::ouvrir(&d).expect("projet");
    p.creer("caisse", "Caisse").expect("création");
    assert!(p.creer("caisse", "Encore").is_err(), "pas d'écrasement");
    p.ecrire("entrepot", &scene_avec_instance("Entrepôt", Some("caisse")))
        .expect("entrepôt");

    // Supprimer une scène utilisée : refusé.
    assert!(p.supprimer("caisse").expect_err("utilisée").contains("entrepot"));

    // Renommer met à jour l'instance de l'entrepôt.
    let maj = p.renommer("caisse", "props/caisse_bois").expect("renommage");
    assert_eq!(maj, vec!["entrepot".to_string()]);
    assert!(!p.existe("caisse"));
    let e = p.lire("entrepot").expect("entrepôt");
    assert_eq!(e.dependances(), vec!["props/caisse_bois".to_string()]);
    assert!(p.resoudre("entrepot").is_ok());

    // Dupliquer refuse d'écraser.
    p.dupliquer("entrepot", "entrepot_2").expect("duplication");
    assert!(p.dupliquer("entrepot", "entrepot_2").is_err());
    assert_eq!(p.lire("entrepot_2").expect("copie"), e);

    // Supprimer = corbeille.
    let dans_corbeille = p.supprimer("entrepot_2").expect("suppression");
    assert!(dans_corbeille.is_file());
    assert!(dans_corbeille.starts_with(d.join(".corbeille")));
    assert!(!p.existe("entrepot_2"));
    assert_eq!(
        p.lister().expect("liste"),
        vec!["entrepot".to_string(), "props/caisse_bois".to_string()]
    );
}

#[test]
fn identifiants_nouveaux_uniques() {
    let mut vus = std::collections::HashSet::new();
    for _ in 0..10_000 {
        assert!(vus.insert(IdEntite::nouveau()));
    }
}

/// Le projet du jeu versionné (`mcf/jeu`) : chaque scène se lit, se résout (prefabs) et se réécrit à l'identique.
#[test]
fn projet_du_jeu_valide() {
    let racine = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../jeu");
    if !racine.join("scenes").is_dir() {
        return;
    }
    let p = Projet::ouvrir(&racine).expect("projet du jeu");
    let ids = p.lister().expect("liste");
    assert!(!ids.is_empty());
    for id in ids {
        let r = p.resoudre(&id).unwrap_or_else(|e| panic!("{id} : {e}"));
        let octets = fs::read(p.chemin(&id).expect("chemin")).expect("lecture");
        let texte = String::from_utf8(octets).expect("utf-8").replace("\r\n", "\n");
        let canonique = r.scene.vers_json().expect("écriture");
        // MCF_NORMALISER=1 : réécrit les scènes écrites à la main sous leur forme canonique.
        if canonique != texte && std::env::var_os("MCF_NORMALISER").is_some() {
            p.ecrire(&id, &r.scene).expect("normalisation");
            continue;
        }
        assert_eq!(
            canonique, texte,
            "{id} : réécriture différente (MCF_NORMALISER=1 pour normaliser)"
        );
    }
}
