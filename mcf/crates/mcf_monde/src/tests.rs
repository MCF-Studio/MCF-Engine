//! Tests de l'étape 1 contre `carte_de_test` et de petites cartes construites ici.

use std::fs;
use std::path::PathBuf;

use mcf_carte::peinture::Surface;
use mcf_carte::relief::Pinceau;
use mcf_carte::{Carte, Id, Manifeste, carte_de_test};

use crate::*;

fn monde(c: &mut Carte) -> Monde {
    Monde::depuis_carte(c, &Options::default()).expect("monde")
}

fn dossier_test(nom: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mcf_monde_test_{nom}_{}", Id::nouveau()));
    let _ = fs::remove_dir_all(&d);
    d
}

#[test]
fn monde_partageable_entre_threads() {
    fn verifier<T: Send + Sync>() {}
    verifier::<Monde>();
}

#[test]
fn terrain_partage_sans_copie_puis_copie_a_l_ecriture() {
    let mut c = carte_de_test::construire().expect("carte");
    let m = monde(&mut c);
    assert!(
        std::ptr::eq(m.terrain(), &*c.derive().terrain),
        "le monde garde le terrain de la carte, sans copie"
    );
    let avant = m.hauteur([100.0, 100.0]);
    c.pinceau(Pinceau::Lever, [100.0, 100.0], 20.0, 5.0, 0.0);
    c.fin_trait();
    assert!(c.derive().terrain.hauteur_maillage([100.0, 100.0]) > avant + 1.0);
    assert_eq!(
        m.hauteur([100.0, 100.0]),
        avant,
        "le monde construit reste immuable"
    );
    assert_ne!(monde(&mut c).revision(), m.revision());
}

#[test]
fn hauteur_et_normale_du_maillage_affiche() {
    let mut c = Carte::nouvelle(Manifeste::nouveau("pente", 256.0)).expect("carte");
    c.pinceau(Pinceau::Lever, [0.0, 0.0], 60.0, 15.0, 0.0);
    c.fin_trait();
    let m = monde(&mut c);
    for p in [[3.3, 7.1], [-20.4, 11.9], [17.3, -25.2], [40.1, 0.6]] {
        assert_eq!(m.hauteur(p), c.derive().terrain.hauteur_maillage(p));
        let n = m.normale(p);
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!((l - 1.0).abs() < 1e-9);
        // Pente du triangle sous p : différences finies sur 1 cm, sans sortir du triangle.
        let e = 0.01;
        let dx = (m.hauteur([p[0] + e, p[1]]) - m.hauteur([p[0] - e, p[1]])) / (2.0 * e);
        let dz = (m.hauteur([p[0], p[1] + e]) - m.hauteur([p[0], p[1] - e])) / (2.0 * e);
        let lf = (dx * dx + 1.0 + dz * dz).sqrt();
        let attendu = [-dx / lf, 1.0 / lf, -dz / lf];
        for k in 0..3 {
            assert!((n[k] - attendu[k]).abs() < 1e-6, "{p:?} {n:?} {attendu:?}");
        }
    }
}

#[test]
fn nature_du_sol_dans_l_ordre_du_rendu() {
    let mut c = carte_de_test::construire().expect("carte");
    let route = [0.0, -59.0];
    let herbe = [100.0, -100.0];
    {
        let m = monde(&mut c);
        assert!(m.nb_triangles_routes() > 0);
        assert_eq!(m.nature_sol(route), NatureSol::Asphalte);
        assert_eq!(m.nature_sol(herbe), NatureSol::Herbe);
        assert_eq!(m.nature_sol([1000.0, 0.0]), NatureSol::Inconnu);
        assert_eq!(m.adherence(route, 0.0), 1.0);
        assert_eq!(m.adherence(herbe, 0.0), NatureSol::Herbe.adherence_a(0.0));
    }
    // La peinture manuelle passe devant la route et l'herbe.
    assert!(c.peindre_sol(Some(Surface::Paves), route, 3.0, 1.0, 1.0));
    c.fin_trait();
    assert!(c.peindre_sol(Some(Surface::Sable), herbe, 3.0, 1.0, 1.0));
    c.fin_trait();
    let m = monde(&mut c);
    assert_eq!(m.nature_sol(route), NatureSol::Paves);
    assert_eq!(m.nature_sol(herbe), NatureSol::Sable);
    assert_eq!(m.adherence(herbe, 0.0), Surface::Sable.adherence());
    assert!(m.adherence(route, 1.0) < m.adherence(route, 0.0));
}

#[test]
fn mer_et_riviere() {
    let mut c = Carte::nouvelle(Manifeste::nouveau("eau", 512.0)).expect("carte");
    let riviere = c
        .tracer_riviere(&[[-200.0, 0.0], [200.0, 10.0]], 6.0, 1.0)
        .expect("rivière");
    let m = monde(&mut c);
    let e = m.eau_en([0.0, 5.0]).expect("eau de la rivière");
    assert_eq!(e.genre, GenreEau::Riviere(riviere));
    assert!((e.profondeur - 1.0).abs() < 0.05, "{e:?}");
    assert!(m.eau_en([0.0, 100.0]).is_none());
    assert_eq!(m.nature_sol([0.0, 5.0]), NatureSol::Herbe, "fond à 1 m");

    // Mer peu profonde sur un terrain plat à 0 m, puis profonde.
    c.manifeste.niveau_eau_m = Some(0.3);
    let m = monde(&mut c);
    let e = m.eau_en([0.0, 100.0]).expect("mer");
    assert_eq!(e.genre, GenreEau::Mer);
    assert!((e.profondeur - 0.3).abs() < 1e-6);
    assert_eq!(m.nature_sol([0.0, 100.0]), NatureSol::EauPeuProfonde);
    // Dans la rivière, la surface la plus haute l'emporte (rivière à 0 m sous une mer à 0,3 m : la mer).
    assert_eq!(m.eau_en([0.0, 5.0]).map(|e| e.genre), Some(GenreEau::Mer));
    c.manifeste.niveau_eau_m = Some(2.0);
    assert_eq!(monde(&mut c).nature_sol([0.0, 100.0]), NatureSol::Herbe);
    assert!(monde(&mut c).eau_en([10_000.0, 0.0]).is_none(), "hors carte");
}

#[test]
fn identifiants_uniques_entre_collections() {
    let mut c = carte_de_test::construire().expect("carte");
    let m = monde(&mut c);
    let attendu = c.reseau.noeuds.len()
        + c.reseau.troncons.len()
        + c.quartiers.zones.len()
        + c.quartiers.affectations.len()
        + c.contours.contours.len()
        + c.batiments.len();
    assert_eq!(m.nb_ids(), attendu);
    let (troncon, _) = c.reseau.troncons.iter().next().expect("tronçon");
    let troncon = *troncon;
    assert_eq!(m.genre_id(troncon), Some(GenreId::Troncon));

    let noeud = c.reseau.noeuds.values().next().expect("nœud").clone();
    let mut doublon = c.clone();
    doublon.reseau.noeuds.insert(troncon, noeud.clone());
    assert_eq!(
        Monde::depuis_carte(&mut doublon, &Options::default()).map(|_| ()),
        Err(ErreurMonde::IdEnDouble {
            id: troncon,
            premier: GenreId::Noeud,
            second: GenreId::Troncon,
        })
    );
    let mut nul = c.clone();
    nul.reseau.noeuds.insert(Id(0), noeud);
    assert_eq!(
        Monde::depuis_carte(&mut nul, &Options::default()).map(|_| ()),
        Err(ErreurMonde::IdNul(GenreId::Noeud))
    );
}

#[test]
fn bati_et_decor_gardes_pour_le_rendu() {
    let mut c = carte_de_test::construire().expect("carte");
    let (a, b) = c.manifeste.bornes();
    let centre = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let (chene, inconnu) = (Id::nouveau(), Id::nouveau());
    c.decor
        .insert(chene, mcf_carte::ObjetDecor::nouveau("chene", centre, 30.0));
    c.decor
        .insert(inconnu, mcf_carte::ObjetDecor::nouveau("inconnu", centre, 0.0));
    // Sans racines : bâti et décor gardés tels quels, aucun modèle connu.
    let m = monde(&mut c);
    assert_eq!(m.batiments(), &c.batiments);
    assert_eq!(m.decor(), &c.decor);
    assert_eq!(m.fichier_decor("chene"), None);
    assert!(m.modeles_decor_absents().is_empty());
    assert!(m.fiche("maison_a").is_none());
    // Avec la bibliothèque du décor : le modèle présent est trouvé, l'inconnu est listé sans refuser le monde.
    let d = dossier_test("decor");
    fs::create_dir_all(d.join(DOSSIER_BIBLIOTHEQUE).join("arbres")).expect("dossier");
    fs::write(
        d.join(FICHIER_BIBLIOTHEQUE),
        r#"{"format":"mcfbibliotheque","version":1,"sections":[{"id":"nature","nom":"Nature","icone":"",
        "familles":[{"id":"arbres","nom":"Arbres","objets":[{"id":"chene","nom":"Chêne",
        "fichier":"arbres/chene.glb","mots":[]}]}]}]}"#,
    )
    .expect("catalogue");
    fs::write(
        d.join(DOSSIER_BIBLIOTHEQUE).join("arbres").join("chene.glb"),
        b"x",
    )
    .expect("modèle");
    let options = Options {
        racine_decor: Some(d.clone()),
        ..Options::default()
    };
    let m = Monde::depuis_carte(&mut c, &options).expect("monde avec décor");
    assert_eq!(m.fichier_decor("chene"), Some("arbres/chene.glb"));
    assert_eq!(m.fichier_decor("inconnu"), None);
    assert!(m.modeles_decor_absents().contains("inconnu"));
    // Catalogue illisible : refus explicite.
    fs::write(d.join(FICHIER_BIBLIOTHEQUE), "{").expect("catalogue");
    assert!(matches!(
        Monde::depuis_carte(&mut c, &options),
        Err(ErreurMonde::Decor(_))
    ));
    let _ = fs::remove_dir_all(&d);
}

/// Triangles de collision d'un monde, dans l'ordre des blocs, puis les grands triangles.
fn triangles_collision(m: &Monde) -> Vec<TriangleCollision> {
    let (a, b) = m.manifeste().bornes();
    m.blocs_dans(a, b)
        .filter_map(|bloc| m.collisions_bloc(bloc))
        .flat_map(|bloc| bloc.triangles().iter().cloned())
        .chain(m.grands_triangles().iter().cloned())
        .collect()
}

/// Étape 8 de la destruction (C-2026-12-19-F1), par les options du monde et un modèle sur le disque.
/// Option fausse : l'extra `mcf_cassable` n'est pas lu, le monde est celui d'un modèle sans l'extra, au bit près.
/// Option vraie : les maillages du panneau valide sortent de l'index, le panneau refusé reste un mur.
#[test]
fn panneaux_cassables_selon_l_option() {
    use crate::glb::tests::{glb, json, tampon};
    let mut c = carte_de_test::construire().expect("carte");
    // Un seul bâtiment modélisé : la façade d'essai.
    let id = *c.batiments.keys().next().expect("bâtiment");
    for b in c.batiments.values_mut() {
        b.modele = None;
    }
    c.batiments.get_mut(&id).expect("bâtiment").modele = Some(mcf_carte::ModelePose {
        enseigne: None,
        fiche: "facade".into(),
        cap_deg: 0.0,
        tangage_deg: 0.0,
        roulis_deg: 0.0,
    });
    // Trois carrés horizontaux de 1 m : le sol (y = 0), une vitre valide (y = 1), une vitre à l'extra non valide
    // (y = 2).
    let (bin, lp, li) = tampon(
        &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, -1.0],
            [0.0, 0.0, -1.0],
        ],
        &[0, 1, 2, 0, 2, 3],
    );
    let modele = |extras: bool| {
        let extra = |texte: &str| {
            if extras {
                format!(r#""extras":{{"mcf_cassable":{texte}}},"#)
            } else {
                String::new()
            }
        };
        let noeuds = format!(
            r#"[{{"name":"Sol-col","mesh":0}},
                {{"name":"Vitre",{}"translation":[0,1,0],"children":[2]}},
                {{"name":"Vitre-col","mesh":0}},
                {{"name":"Fausse",{}"translation":[0,2,0],"children":[4]}},
                {{"name":"Fausse-col","mesh":0}}]"#,
            extra(r#"{"materiau":"verre","seuil_rupture_ns":800}"#),
            extra(r#"{"materiau":"bois","seuil_rupture_ns":800}"#),
        );
        glb(&json(&noeuds, 4, lp, 6, li), &bin)
    };
    let d = dossier_test("panneaux");
    fs::create_dir_all(&d).expect("dossier");
    fs::write(
        d.join(FICHIER_CATALOGUE),
        r#"{"format":"mcfcatalogue_batiments","version":1,"fiches":[{"id":"facade","nom":"Façade",
        "famille":"residentiel","fichier":"facade.glb","largeur_m":2.0,"profondeur_m":2.0,"hauteur_m":3.0,
        "centre_m":[0.0,0.0]}]}"#,
    )
    .expect("catalogue");
    let mut construire = |extras: bool, panneaux_cassables: bool| {
        fs::write(d.join("facade.glb"), modele(extras)).expect("modèle");
        let options = Options {
            racine_modeles: Some(d.clone()),
            panneaux_cassables,
            ..Options::default()
        };
        Monde::depuis_carte(&mut c, &options).expect("monde")
    };
    // Référence : le modèle sans aucun extra.
    let reference = construire(false, false);
    assert!(!Options::default().panneaux_cassables);
    assert!(reference.panneaux().is_empty() && reference.panneaux_refuses().is_empty());
    let triangles = triangles_collision(&reference);
    // Sans l'extra, l'option vraie ne change rien.
    let m = construire(false, true);
    assert!(m.panneaux().is_empty() && m.panneaux_refuses().is_empty());
    assert_eq!(triangles_collision(&m), triangles);
    // Avec les extras, option fausse : aucun panneau, aucun avis, mêmes triangles au bit près.
    let m = construire(true, false);
    assert!(m.panneaux().is_empty() && m.panneaux_refuses().is_empty());
    assert_eq!(triangles_collision(&m), triangles);
    assert_eq!(m.nb_triangles_collision(), reference.nb_triangles_collision());
    assert_eq!(m.portes(), reference.portes());
    // Avec les extras, option vraie : un panneau, deux triangles de moins, un refus qui reste un mur.
    let avec = construire(true, true);
    assert_eq!(
        avec.nb_triangles_collision() + 2,
        reference.nb_triangles_collision()
    );
    assert_eq!(avec.panneaux().len(), 1);
    let p = &avec.panneaux()[0];
    assert_eq!((p.batiment, p.indice_noeud, p.noeud.as_str()), (id, 1, "Vitre"));
    assert_eq!(p.seuil_rupture_ns, 800.0);
    let refus = avec.panneaux_refuses();
    assert_eq!(refus.len(), 1, "{refus:?}");
    assert!(
        refus[0].contains(r#"fiche "facade""#)
            && refus[0].contains("« Fausse »")
            && refus[0].contains("bois"),
        "{}",
        refus[0]
    );
    // Rayon vers le bas, de 0,5 m au-dessus de la vitre à 0,4 m dessous. Option fausse : la vitre est un mur.
    // Option vraie : rien dans l'index, la boîte du panneau est à cette place.
    let o = [p.obb.centre[0], p.obb.centre[1] + 0.5, p.obb.centre[2]];
    let bas = [0.0, -1.0, 0.0];
    let i = m.rayon(o, bas, 0.9, Roles::TOUS).expect("vitre");
    assert!(
        (i.t - 0.5).abs() < 1e-9 && i.source == SourceSol::Batiment(id),
        "{i:?}"
    );
    assert!(avec.rayon(o, bas, 0.9, Roles::TOUS).is_none());
    assert!(
        p.obb
            .rayon(o, bas, 0.9)
            .is_some_and(|(t, _)| (t - 0.49).abs() < 1e-9)
    );
    // La vitre refusée, 1 m plus haut, reste un mur dans les deux mondes.
    let haut = [o[0], o[1] + 1.0, o[2]];
    for monde in [&m, &avec] {
        let i = monde.rayon(haut, bas, 0.9, Roles::TOUS).expect("vitre refusée");
        assert!((i.t - 0.5).abs() < 1e-9, "{i:?}");
    }
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn correspondances_lues_et_suivies() {
    let mut c = carte_de_test::construire().expect("carte");
    let d = dossier_test("correspondances");
    c.enregistrer(Some(&d)).expect("enregistrer");
    let present = *c.reseau.noeuds.keys().next().expect("nœud");
    let ligne = |a: u64, n: Option<String>| {
        format!(
            r#"{{"ancien":"{:016x}","nouveau":{},"date":"2026-12-05T10:00:00Z"}}"#,
            a,
            n.map_or("null".into(), |s| format!("\"{s}\""))
        )
    };
    let entrees = [
        ligne(0xA, Some("000000000000000b".into())),
        ligne(0xB, Some(present.to_string())),
        ligne(0xC, None),
        ligne(0xD, Some("000000000000000e".into())),
        ligne(present.0, Some("0000000000000099".into())),
    ];
    fs::write(
        d.join(mcf_carte::correspondances::FICHIER),
        format!(
            r#"{{"format":"mcfcorrespondances","version":1,"entrees":[{}]}}"#,
            entrees.join(",")
        ),
    )
    .expect("écrire");
    let m = Monde::ouvrir(&d, &Options::default()).expect("monde");
    let genre = GenreId::Noeud;
    assert_eq!(
        m.correspondance(Id(0xA)),
        Correspondance::Remplace { par: present, genre }
    );
    assert_eq!(
        m.correspondance(Id(0xB)),
        Correspondance::Remplace { par: present, genre }
    );
    assert_eq!(m.correspondance(Id(0xC)), Correspondance::Supprime);
    assert_eq!(
        m.correspondance(Id(0xD)),
        Correspondance::Supprime,
        "remplaçant absent"
    );
    assert_eq!(m.correspondance(present), Correspondance::Present(genre));
    assert_eq!(m.correspondance(Id(0x77)), Correspondance::Inconnu);
    assert_eq!(
        m.correspondance(Id(0xE)),
        Correspondance::Inconnu,
        "jamais ancien"
    );

    // Table piégée (boucle) : le monde est refusé.
    fs::write(
        d.join(mcf_carte::correspondances::FICHIER),
        format!(
            r#"{{"format":"mcfcorrespondances","version":1,"entrees":[{},{}]}}"#,
            ligne(0x1, Some("0000000000000002".into())),
            ligne(0x2, Some("0000000000000001".into()))
        ),
    )
    .expect("écrire");
    assert!(matches!(
        Monde::ouvrir(&d, &Options::default()),
        Err(ErreurMonde::Correspondances(_))
    ));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn blocs_de_la_grille_fixe() {
    let mut c = carte_de_test::construire().expect("carte");
    let m = monde(&mut c);
    let [a, b] = m.bornes();
    let coin = m.bloc_de(a).expect("coin");
    assert_eq!(coin, BlocId { x: 0, z: 0 });
    let fin = m.bloc_de(b).expect("coin opposé");
    let tous: Vec<_> = m.blocs_dans(a, b).collect();
    assert_eq!(tous.len(), ((fin.x + 1) * (fin.z + 1)) as usize);
    assert!(m.bloc_de([b[0] + 1.0, 0.0]).is_none());
    assert_eq!(m.blocs_dans([1000.0, 1000.0], [2000.0, 2000.0]).count(), 0);
    for p in [[0.0, 0.0], [-100.3, 77.7], [127.9, -127.9]] {
        let bloc = m.bloc_de(p).expect("bloc");
        let [r0, r1] = m.rectangle_bloc(bloc);
        assert!(p[0] >= r0[0] && p[0] <= r1[0] && p[1] >= r0[1] && p[1] <= r1[1]);
        assert!(m.blocs_dans(p, p).eq([bloc]));
    }
}

#[cfg(feature = "vehicule")]
#[test]
fn sol_des_vehicules() {
    use bevy::math::Vec3;
    use mcf_vehicule::Sol;
    use std::sync::Arc;

    let mut c = carte_de_test::construire().expect("carte");
    c.pinceau(Pinceau::Lever, [100.0, 100.0], 20.0, 8.0, 0.0);
    c.fin_trait();
    let m = Arc::new(monde(&mut c));
    let sol = SolMonde::new(Arc::clone(&m));
    // Roue sur la route : contact au sol affiché, adhérence du bitume sec.
    let h = m.hauteur([0.0, -59.0]) as f32;
    let contact = sol
        .lancer(Vec3::new(0.0, h + 0.5, -59.0), Vec3::NEG_Y, 1.0)
        .expect("contact");
    assert!((contact.point.y - h).abs() < 1e-3);
    assert!((contact.distance - 0.5).abs() < 1e-3);
    assert_eq!(contact.adherence, 1.0);
    assert!(
        sol.lancer(Vec3::new(0.0, h + 2.0, -59.0), Vec3::NEG_Y, 1.0)
            .is_none(),
        "trop court"
    );
    assert!(
        sol.lancer(Vec3::new(0.0, h - 0.1, -59.0), Vec3::NEG_Y, 1.0)
            .is_none(),
        "sous le sol"
    );
    // Rayon horizontal qui traverse la butte et ressort au-dessus du sol : pas manqué.
    let contact = sol
        .lancer(Vec3::new(40.0, 2.0, 100.0), Vec3::X, 120.0)
        .expect("butte touchée");
    let p = [f64::from(contact.point.x), f64::from(contact.point.z)];
    assert!(contact.point.x < 100.0);
    assert!((f64::from(contact.point.y) - m.hauteur(p)).abs() < 1e-3);
    assert!(contact.normale.x < 0.0, "face tournée vers le rayon");
    assert_eq!(contact.adherence, NatureSol::Herbe.adherence_a(0.0));
    // Mouillé : moins d'adhérence.
    let mouille = SolMonde {
        monde: m,
        mouillage: 1.0,
    };
    let c2 = mouille
        .lancer(Vec3::new(0.0, h + 0.5, -59.0), Vec3::NEG_Y, 1.0)
        .expect("contact");
    assert!(c2.adherence < 1.0);
}

/// B-03, étape c : `SolMonde` passe par `rayon(…, Roles::ROUES)`. Une roue sur la dalle d'un bâtiment (toit du bloc)
/// est portée, avec l'adhérence du béton ; sous la dalle, elle ne la touche pas. Une roue dans un tunnel enterré
/// roule sur son sol : le terrain au-dessus (comme un tablier) n'est pas touché ; avant l'étape c, la roue sous le
/// terrain n'avait aucun contact. Une pente raide (paroi pour les piétons) porte toujours la roue.
#[cfg(feature = "vehicule")]
#[test]
fn roues_portees_par_les_sols_poses_jamais_par_un_tablier() {
    use bevy::math::Vec3;
    use mcf_carte::paysage::GenreSouterrain;
    use mcf_vehicule::Sol;
    use std::sync::Arc;

    let mut c = carte_de_test::construire().expect("carte");
    // Tunnel enterré sous l'herbe (voûte à 4 m sous le terrain) et butte très raide, loin du bâti et des rues.
    let tunnel = c
        .creuser_grotte(
            &[[60.0, 110.0], [120.0, 110.0]],
            GenreSouterrain::Tunnel,
            (8.0, 5.0),
            Some(4.0),
        )
        .expect("tunnel");
    c.pinceau(Pinceau::Lever, [80.0, -20.0], 6.0, 25.0, 0.0);
    c.fin_trait();
    let m = Arc::new(monde(&mut c));
    let sol = SolMonde::new(Arc::clone(&m));

    // Dalle : toit d'un bâtiment de la carte.
    let (&id, b) = c.batiments.iter().next().expect("bâtiment");
    let centre = b.centre();
    let toit = m
        .sol_sous([centre[0], 1_000.0, centre[1]], 2_000.0)
        .expect("toit");
    assert_eq!(toit.source, SourceSol::Batiment(id));
    let (x, y, z) = (centre[0] as f32, toit.y as f32, centre[1] as f32);
    let terrain = m.hauteur(centre) as f32;
    assert!(y - terrain > 2.0, "dalle au-dessus du terrain : {y} / {terrain}");
    let sur = sol
        .lancer(Vec3::new(x, y + 0.5, z), Vec3::NEG_Y, 1.0)
        .expect("roue portée par la dalle");
    assert!((sur.point.y - y).abs() < 1e-3, "{sur:?}");
    assert!((sur.distance - 0.5).abs() < 1e-3);
    assert_eq!(sur.normale, Vec3::Y);
    assert_eq!(sur.adherence, NatureSol::Beton.adherence_a(0.0));
    // Sous la dalle : le terrain, jamais la dalle.
    let sous = sol
        .lancer(Vec3::new(x, y - 0.5, z), Vec3::NEG_Y, y - terrain)
        .expect("terrain sous la dalle");
    assert!((sous.point.y - terrain).abs() < 1e-3, "{sous:?}");
    assert!(
        sol.lancer(Vec3::new(x, y - 0.5, z), Vec3::NEG_Y, 1.0).is_none(),
        "la dalle au-dessus de la roue n'est pas touchée"
    );

    // Tunnel : la roue roule sur le sol du tunnel, sous le terrain.
    let p = [90.0, 110.0];
    let h = m.hauteur(p);
    let fond = m.sol_sous([p[0], h - 5.0, p[1]], 10.0).expect("sol du tunnel");
    assert_eq!(fond.source, SourceSol::Grotte(tunnel));
    assert!(h - fond.y > 8.0, "terrain au-dessus du tunnel : {h} / {}", fond.y);
    let roue = Vec3::new(p[0] as f32, (fond.y + 0.5) as f32, p[1] as f32);
    let contact = sol
        .lancer(roue, Vec3::NEG_Y, 1.0)
        .expect("roue portée par le sol du tunnel");
    assert!((f64::from(contact.point.y) - fond.y).abs() < 1e-3, "{contact:?}");
    assert_eq!(contact.normale, Vec3::Y);

    // Pente raide : paroi pour un rayon `Roles::SOL`, mais la roue la touche (terrain toujours porteur).
    let mut parois = 0;
    for k in 0..48 {
        let q = [80.0 + 0.25 * f64::from(k), -20.0];
        let o = [q[0], m.hauteur(q) + 1.0, q[1]];
        let Some(i) = m.rayon(o, [0.0, -1.0, 0.0], 5.0, Roles::TOUS) else {
            continue;
        };
        if i.role != Role::Paroi || i.source != SourceSol::Terrain {
            continue;
        }
        parois += 1;
        assert!(
            m.rayon(o, [0.0, -1.0, 0.0], 5.0, Roles::SOL)
                .is_none_or(|s| s.t > i.t),
            "Roles::SOL ne voit pas la paroi"
        );
        let r = sol
            .lancer(Vec3::new(o[0] as f32, o[1] as f32, o[2] as f32), Vec3::NEG_Y, 5.0)
            .expect("roue sur la pente raide");
        assert!((f64::from(r.point.y) - i.point[1]).abs() < 1e-3, "{r:?} {i:?}");
    }
    assert!(parois > 0, "la butte a des pentes de plus de 50°");
}

/// Mesure sur la vraie carte du jeu (32 km) : `MCF_CARTE_JEU=<dossier> cargo test -p mcf_monde --lib -j 6 --
/// B-01 : la carte enregistrée puis rouverte pour le jeu porte l'empreinte du dossier ; les pièges posés dans
/// `references/` et `exports/` ne sont pas lus (l'ouverture de l'éditeur, elle, tombe dessus) et ne changent pas
/// l'empreinte ; un octet changé dans un fichier lu la change.
#[test]
fn empreinte_du_contenu_et_dossiers_exclus_jamais_lus() {
    let mut c = carte_de_test::construire().expect("carte");
    assert!(
        monde(&mut c).empreinte_contenu().is_none(),
        "carte en mémoire : pas d'empreinte"
    );
    let image = mcf_carte::ImageRgba {
        largeur: 4,
        hauteur: 4,
        rgba: std::sync::Arc::new(vec![200; 4 * 4 * 4]),
    };
    let png = mcf_carte::references::encoder_png(&image).expect("png");
    let calque = c.importer_reference("Calage", &png).expect("calque");
    let d = dossier_test("empreinte");
    c.enregistrer(Some(&d)).expect("enregistrer");
    let image_calque = d
        .join("references")
        .join(mcf_carte::references::nom_fichier(calque));
    assert!(image_calque.is_file());

    let m = Monde::ouvrir(&d, &Options::default()).expect("monde");
    let e0 = *m.empreinte_contenu().expect("empreinte");
    assert_eq!(e0, mcf_carte::empreinte_dossier(&d).expect("empreinte"));
    assert_eq!(e0.hex().len(), 64);
    assert!(e0.fichiers > 0);

    // Pièges : image de calque illisible, fichiers de carte factices dans les dossiers exclus.
    fs::write(&image_calque, b"pas un png").expect("piege");
    for exclu in ["references", "exports"] {
        for nom in ["carte.mcfcarte.json", "reseau.json", "correspondances.json"] {
            fs::create_dir_all(d.join(exclu)).expect("dossier");
            fs::write(d.join(exclu).join(nom), b"{ piege").expect("piege");
        }
    }
    assert!(
        Carte::ouvrir(&d).is_err(),
        "l'éditeur lit les images des calques : le piège est bien posé"
    );
    let m = Monde::ouvrir(&d, &Options::default()).expect("le jeu ne lit pas les dossiers exclus");
    assert_eq!(*m.empreinte_contenu().expect("empreinte"), e0);
    assert_eq!(
        Carte::ouvrir_pour_jeu(&d)
            .expect("carte")
            .references_absentes
            .keys()
            .copied()
            .collect::<Vec<_>>(),
        vec![calque]
    );

    // Un octet changé dans un fichier lu (espace ajoutée au réseau, JSON toujours valide).
    let reseau = d.join("reseau.json");
    let mut octets = fs::read(&reseau).expect("lire");
    octets.push(b' ');
    fs::write(&reseau, octets).expect("écrire");
    let m = Monde::ouvrir(&d, &Options::default()).expect("monde");
    assert_ne!(m.empreinte_contenu().expect("empreinte").sha256, e0.sha256);
    let _ = fs::remove_dir_all(&d);
}

/// B-02 : un marqueur `comptoir` posé, enregistré puis relu par le jeu avec ses propriétés, son lacet et l'altitude
/// du sol ; une propriété trop longue fait refuser la carte.
#[test]
fn marqueur_comptoir_relu_avec_ses_proprietes() {
    let mut c = carte_de_test::construire().expect("carte");
    let comptoir = c
        .poser_marqueur("Épicerie", ("carte_repere", [240, 200, 40]), [30.0, -20.0])
        .expect("marqueur");
    let apparition = c
        .poser_marqueur("Départ", ("carte_repere", [240, 200, 40]), [-40.0, 10.0])
        .expect("marqueur");
    c.modifier("Typer les marqueurs", |tx| {
        let p = tx.paysage();
        let x = p.marqueurs.get_mut(&comptoir).ok_or("absent")?;
        x.genre = "comptoir".into();
        x.lacet_deg = 270.0;
        x.proprietes = [
            ("magasin", "epicerie_kavala"),
            ("batiment", "c0ffee0123456789"),
            ("pnj", "vendeur_1"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        p.marqueurs.get_mut(&apparition).ok_or("absent")?.genre = "apparition_joueur".into();
        Ok(())
    })
    .expect("modifier");
    let d = dossier_test("marqueurs");
    c.enregistrer(Some(&d)).expect("enregistrer");

    let m = Monde::ouvrir(&d, &Options::default()).expect("monde");
    let x = m.marqueurs_de_type("comptoir").next().expect("comptoir relu");
    assert_eq!(x.id, comptoir);
    assert_eq!(x.propriete("magasin"), Some("epicerie_kavala"));
    assert_eq!(x.propriete("batiment"), Some("c0ffee0123456789"));
    assert_eq!(x.propriete("pnj"), Some("vendeur_1"));
    assert_eq!(x.propriete("absente"), None);
    assert_eq!(x.lacet_deg, 270.0);
    let dir = x.direction();
    assert!((dir[0] + 1.0).abs() < 1e-12 && dir[1].abs() < 1e-9, "{dir:?}");
    assert_eq!(x.altitude, m.hauteur([30.0, -20.0]));
    assert_eq!(m.marqueurs_de_type("apparition_joueur").count(), 1);
    assert_eq!(m.marqueurs_de_type("garage").count(), 0);
    let ids: Vec<Id> = m.marqueurs().iter().map(|x| x.id).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "ordre des identifiants");

    // Propriété trop longue écrite à la main dans le fichier : la carte est refusée, sans panique.
    let chemin = d.join("paysage.json");
    let texte = fs::read_to_string(&chemin).expect("lire");
    assert!(
        texte.contains("\"version\": 2") || texte.contains("\"version\":2"),
        "{texte}"
    );
    let piege = texte.replace("vendeur_1", &"v".repeat(mcf_carte::paysage::MAX_VALEUR + 1));
    assert_ne!(piege, texte);
    fs::write(&chemin, piege).expect("écrire");
    let e = Monde::ouvrir(&d, &Options::default()).expect_err("propriété trop longue");
    assert!(matches!(e, ErreurMonde::Carte(ref t) if t.contains("pnj")), "{e}");
    let _ = fs::remove_dir_all(&d);
}

/// B-08 : un point dans un îlot affecté ou dans une zone libre donne la famille et la densité du quartier ; la zone
/// dessinée dans l'îlot l'emporte ; les zones typées se trouvent par point et par rectangle, après enregistrement.
#[test]
fn quartier_en_et_zones_typees() {
    use mcf_geo::ClasseRoute;
    let mut c = Carte::nouvelle(Manifeste::nouveau("quartiers", 512.0)).expect("carte");
    for k in [-100.0, 0.0, 100.0] {
        c.tracer_route(ClasseRoute::Rue, &[[-100.0, k], [100.0, k]], 2.0)
            .expect("rue est-ouest");
        c.tracer_route(ClasseRoute::Rue, &[[k, -100.0], [k, 100.0]], 2.0)
            .expect("rue nord-sud");
    }
    let ilot = c
        .affecter([50.0, 50.0], Famille::Commerce, Densite::Forte)
        .expect("affecter");
    let zone = c
        .ajouter_zone(
            vec![[20.0, 20.0], [40.0, 20.0], [40.0, 40.0], [20.0, 40.0]],
            Famille::Activite,
            Densite::Faible,
        )
        .expect("zone");
    c.modifier("Typer la zone", |tx| {
        let q = tx.quartiers();
        q.affectations.get_mut(&ilot).ok_or("îlot")?.nom = "Centre".into();
        let z = q.zones.get_mut(&zone).ok_or("zone")?;
        z.nom = "Port".into();
        z.genre = "port".into();
        z.proprietes.insert("peche".into(), "oui".into());
        Ok(())
    })
    .expect("modifier");
    let d = dossier_test("quartiers");
    c.enregistrer(Some(&d)).expect("enregistrer");
    let m = Monde::ouvrir(&d, &Options::default()).expect("monde");

    let q = m.quartier_en([50.0, 50.0]).expect("îlot affecté");
    assert_eq!((q.id, q.origine), (ilot, OrigineQuartier::Ilot));
    assert_eq!((q.famille, q.densite), (Famille::Commerce, Densite::Forte));
    assert_eq!(q.nom, "Centre");
    let q = m.quartier_en([30.0, 30.0]).expect("zone dans l'îlot");
    assert_eq!((q.id, q.origine), (zone, OrigineQuartier::ZoneLibre));
    assert_eq!((q.famille, q.densite), (Famille::Activite, Densite::Faible));
    assert_eq!(q.propriete("peche"), Some("oui"));
    assert!(m.quartier_en([-50.0, -50.0]).is_none(), "îlot non affecté");
    assert!(m.quartier_en([200.0, 200.0]).is_none(), "hors du réseau");
    assert!(m.quartier_en([1e7, -1e7]).is_none(), "hors de la carte");

    let ids = |v: Vec<&QuartierMonde>| v.into_iter().map(|x| x.id).collect::<Vec<_>>();
    assert_eq!(ids(m.zones_en([30.0, 30.0])), vec![zone]);
    assert!(
        m.zones_en([50.0, 50.0]).is_empty(),
        "l'îlot n'est pas une zone typée"
    );
    assert_eq!(ids(m.zones_dans([0.0, 0.0], [25.0, 25.0]).collect()), vec![zone]);
    assert_eq!(m.zones_dans([60.0, 60.0], [90.0, 90.0]).count(), 0);
    assert_eq!(m.quartiers().len(), 2);
    let _ = fs::remove_dir_all(&d);
}

/// B-08, carte piégée : une zone qui couvre toute la carte n'est pas copiée dans chaque cellule (elle reste trouvée) ;
/// mille affectations dans le même îlot n'en donnent qu'un quartier, la première par `Id`.
#[test]
fn quartiers_pieges_memoire_bornee() {
    use mcf_carte::quartiers::{Affectation, ZoneLibre};
    use mcf_geo::ClasseRoute;
    let mut c = Carte::nouvelle(Manifeste::nouveau("pieges", 4096.0)).expect("carte");
    for k in [-100.0, 100.0] {
        c.tracer_route(ClasseRoute::Rue, &[[-100.0, k], [100.0, k]], 2.0)
            .expect("rue");
        c.tracer_route(ClasseRoute::Rue, &[[k, -100.0], [k, 100.0]], 2.0)
            .expect("rue");
    }
    c.modifier("Pièges", |tx| {
        let q = tx.quartiers();
        let h = 2040.0;
        q.zones.insert(
            Id::nouveau(),
            ZoneLibre {
                polygone: vec![[-h, -h], [h, -h], [h, h], [-h, h]],
                famille: Famille::Nature,
                densite: Densite::Faible,
                nom: String::new(),
                genre: "partout".into(),
                proprietes: Default::default(),
            },
        );
        for i in 0..1000 {
            q.affectations.insert(
                Id::nouveau(),
                Affectation {
                    repere: [f64::from(i % 50) * 3.0 - 75.0, f64::from(i / 50) * 3.0 - 30.0],
                    famille: Famille::Residentiel,
                    densite: Densite::Moyenne,
                    nom: String::new(),
                },
            );
        }
        Ok(())
    })
    .expect("pièges");
    let premiere = *c.quartiers.affectations.keys().next().expect("affectation");
    let m = monde(&mut c);
    assert_eq!(m.quartiers().len(), 2, "1 îlot + 1 zone");
    assert_eq!(m.quartier_en([0.0, 0.0]).map(|q| q.id), Some(premiere));
    assert_eq!(
        m.zones_en([1500.0, -1500.0]).len(),
        1,
        "zone géante trouvée hors de la grille"
    );
}

/// Valeur de référence des hauteurs du terrain **dérivé** (suivi E-36, demande de Boss) : relief levé au pinceau,
/// deux rues qui se croisent (carrefour, terrain aplani sous la chaussée), puis toutes les altitudes de la grille,
/// 2 000 `hauteur` / `normale` / `nature_sol`. La dérivation de `mcf_carte` passe par `libm` (E-36 : cercles des
/// nœuds, angles des îlots et des carrefours) : Windows et Linux doivent donner le même terrain. Si la valeur change,
/// vérifier pourquoi avant de la remplacer.
#[test]
fn valeur_de_reference_hauteurs_terrain() {
    use mcf_geo::ClasseRoute;
    let mut c = Carte::nouvelle(Manifeste::nouveau("reference", 512.0)).expect("carte");
    c.pinceau(Pinceau::Lever, [-60.0, 40.0], 80.0, 12.0, 0.0);
    c.fin_trait();
    c.pinceau(Pinceau::Lever, [90.0, -70.0], 50.0, 6.0, 0.0);
    c.fin_trait();
    c.tracer_route(
        ClasseRoute::Rue,
        &[[-200.0, -150.0], [0.0, 10.0], [180.0, 120.0]],
        2.0,
    )
    .expect("rue");
    c.tracer_route(
        ClasseRoute::Rue,
        &[[-150.0, 150.0], [10.0, 0.0], [150.0, -150.0]],
        2.0,
    )
    .expect("rue");
    let m = monde(&mut c);
    let mut e: u64 = 0xcbf2_9ce4_8422_2325;
    let mut octets = |o: &[u8]| {
        for b in o {
            e ^= u64::from(*b);
            e = e.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for h in &m.terrain().h {
        octets(&h.to_bits().to_le_bytes());
    }
    for k in 0..2_000u32 {
        let p = [f64::from(k % 50) * 9.75 - 240.0, f64::from(k / 50) * 11.5 - 230.0];
        octets(&m.hauteur(p).to_bits().to_le_bytes());
        for v in m.normale(p) {
            octets(&v.to_bits().to_le_bytes());
        }
        octets(&[m.nature_sol(p) as u8]);
    }
    assert!(m.nb_triangles_routes() > 0, "les rues sont dans le monde");
    // Prise sur le PC Windows (2026-12-09) ; la CI Linux doit donner la même.
    const REFERENCE: u64 = 0xfa04_319a_bcc1_c95a;
    assert_eq!(e, REFERENCE, "valeur de référence du terrain : 0x{e:016x}");
}

/// Mesure sur la vraie carte du jeu : `MCF_CARTE_JEU=<dossier de la carte>` (et `MCF_MODELES_JEU=<racine du catalogue
/// des bâtiments>` pour l'étape b de B-03) `cargo test -p mcf_monde --lib -j 2 -- --ignored --nocapture
/// carte_du_jeu`. Résultats bruts dans la sortie.
#[test]
#[ignore = "lit la carte du jeu (hors dépôt), mesure manuelle"]
fn carte_du_jeu() {
    let Some(dossier) = std::env::var_os("MCF_CARTE_JEU") else {
        eprintln!("MCF_CARTE_JEU absent : rien à mesurer");
        return;
    };
    let t = std::time::Instant::now();
    let empreinte = mcf_carte::empreinte_dossier(std::path::Path::new(&dossier)).expect("empreinte");
    let duree_empreinte = t.elapsed();
    eprintln!(
        "empreinte {empreinte} : {} fichiers, {} octets, {duree_empreinte:?}",
        empreinte.fichiers, empreinte.octets
    );
    let t = std::time::Instant::now();
    let pour_jeu = Monde::ouvrir(std::path::Path::new(&dossier), &Options::default()).expect("monde");
    eprintln!("Monde::ouvrir (2 empreintes comprises) {:?}", t.elapsed());
    assert_eq!(pour_jeu.empreinte_contenu(), Some(&empreinte));
    drop(pour_jeu);
    let t = std::time::Instant::now();
    let mut carte = Carte::ouvrir(std::path::Path::new(&dossier)).expect("carte");
    let ouverture = t.elapsed();
    let t = std::time::Instant::now();
    let _ = carte.derive();
    let derives = t.elapsed();
    let t = std::time::Instant::now();
    let m = Monde::depuis_carte(&mut carte, &Options::default()).expect("monde");
    let construction = t.elapsed();
    let [a, b] = m.bornes();
    let t = std::time::Instant::now();
    let mut natures = std::collections::BTreeMap::<&str, usize>::new();
    let n = 400;
    let mut somme = 0.0;
    for i in 0..n {
        for k in 0..n {
            let p = [
                a[0] + (b[0] - a[0]) * (i as f64 + 0.5) / n as f64,
                a[1] + (b[1] - a[1]) * (k as f64 + 0.5) / n as f64,
            ];
            somme += m.hauteur(p);
            *natures.entry(m.nature_sol(p).cle()).or_default() += 1;
        }
    }
    let requetes = t.elapsed();
    eprintln!(
        "ouverture {ouverture:?}, dérivés {derives:?}, monde {construction:?} ; {} ids, {} triangles de route ; \
         {} requêtes hauteur + nature en {requetes:?} ({:.2} µs / point) ; somme {somme:.0} ; natures {natures:?}",
        m.nb_ids(),
        m.nb_triangles_routes(),
        n * n,
        requetes.as_secs_f64() * 1e6 / (n * n) as f64
    );
    // B-03 étape a : index des collisions (triangles copiés par bloc ; les entrées des cellules ne sont pas comptées).
    let (mut copies, mut blocs) = (0usize, 0usize);
    for bloc in m.blocs_dans(a, b) {
        if let Some(c) = m.collisions_bloc(bloc) {
            copies += c.triangles().len();
            blocs += 1;
        }
    }
    let t = std::time::Instant::now();
    let (mut trouves, mut sous_batiment) = (0usize, 0usize);
    for i in 0..n {
        for k in 0..n {
            let p = [
                a[0] + (b[0] - a[0]) * (i as f64 + 0.5) / n as f64,
                a[1] + (b[1] - a[1]) * (k as f64 + 0.5) / n as f64,
            ];
            if let Some(c) = m.sol_sous([p[0], m.hauteur(p) + 60.0, p[1]], 200.0) {
                trouves += 1;
                sous_batiment += usize::from(matches!(c.source, SourceSol::Batiment(_)));
            }
        }
    }
    let duree_sol = t.elapsed();
    let t = std::time::Instant::now();
    let mut touches = 0usize;
    let nr = 20_000;
    for i in 0..nr {
        let u = i as f64 / nr as f64;
        let p = [
            a[0] + (b[0] - a[0]) * u,
            a[1] + (b[1] - a[1]) * ((u * 7.31) % 1.0),
        ];
        let (dx, dz) = ((u * 61.7) % 2.0 - 1.0, (u * 13.3) % 2.0 - 1.0);
        let l = (dx * dx + 0.04 + dz * dz).sqrt();
        let o = [p[0], m.hauteur(p) + 1.7, p[1]];
        touches += usize::from(
            m.rayon(o, [dx / l, -0.2 / l, dz / l], 100.0, Roles::TOUS)
                .is_some(),
        );
    }
    let duree_rayon = t.elapsed();
    eprintln!(
        "collisions : {} triangles ({copies} copies dans {blocs} blocs, {} grands), triangles ≈ {:.1} Mo ; {} sol_sous en {duree_sol:?} ({:.2} µs, {trouves} trouvés, {sous_batiment} toits) ; {nr} rayons de 100 m en {duree_rayon:?} ({:.2} µs, {touches} touchés)",
        m.nb_triangles_collision(),
        m.grands_triangles().len(),
        (copies * std::mem::size_of::<TriangleCollision>()) as f64 / 1e6,
        n * n,
        duree_sol.as_secs_f64() * 1e6 / (n * n) as f64,
        duree_rayon.as_secs_f64() * 1e6 / nr as f64,
    );
    drop(m);
    // B-03 étape b : bâtiments modélisés (maillages `-col` des `.glb`).
    let Some(racine) = std::env::var_os("MCF_MODELES_JEU") else {
        eprintln!("MCF_MODELES_JEU absent : étape b non mesurée");
        return;
    };
    let options = Options {
        racine_modeles: Some(PathBuf::from(racine)),
        ..Options::default()
    };
    let t = std::time::Instant::now();
    let m = Monde::depuis_carte(&mut carte, &options).expect("monde avec modèles");
    let construction = t.elapsed();
    eprintln!(
        "étape b : monde {construction:?} ; {} triangles fixes, {} grands, {} portes (une boîte chacune), \
         modèles en bloc {:?} ; index ≈ {:.2} Mo",
        m.nb_triangles_collision(),
        m.grands_triangles().len(),
        m.portes().len(),
        m.modeles_en_bloc(),
        m.octets_collisions() as f64 / 1e6,
    );
    let modelises: Vec<(Id, mcf_geo::P2)> = carte
        .batiments
        .iter()
        .filter(|(_, b)| b.modele.is_some())
        .map(|(id, b)| (*id, b.centre()))
        .collect();
    for (id, c) in &modelises {
        let sol = m.hauteur(*c);
        let dessous = m.sol_sous([c[0], sol + 1.5, c[1]], 4.0);
        let murs: Vec<String> = (0..8)
            .map(|k| {
                let a = k as f64 * std::f64::consts::FRAC_PI_4;
                let d = [a.cos(), 0.0, a.sin()];
                match m.rayon([c[0], sol + 1.0, c[1]], d, 30.0, Roles::PAROI) {
                    Some(i) if i.source == SourceSol::Batiment(*id) => format!("{:.1}", i.t),
                    Some(i) => format!("{:.1}?", i.t),
                    None => "-".into(),
                }
            })
            .collect();
        eprintln!(
            "  bâtiment {id} ({:.0}, {:.0}) : sol sous le centre {:?}, terrain troué {}, murs (m, 8 directions) {}",
            c[0],
            c[1],
            dessous.map(|s| (format!("{:.2}", s.y - sol), s.source)),
            m.terrain_troue(*c),
            murs.join(" "),
        );
    }
    // Temps des requêtes autour des bâtiments modélisés (là où sont les triangles).
    let par = 2_000usize;
    let t = std::time::Instant::now();
    let mut trouves = 0usize;
    for (_, c) in &modelises {
        for i in 0..par {
            let p = [
                c[0] - 15.0 + (i % 50) as f64 * 0.6,
                c[1] - 15.0 + (i / 50) as f64 * 0.75,
            ];
            trouves += usize::from(m.sol_sous([p[0], m.hauteur(p) + 8.0, p[1]], 20.0).is_some());
        }
    }
    let duree_sol = t.elapsed();
    let t = std::time::Instant::now();
    let mut touches = 0usize;
    for (_, c) in &modelises {
        for i in 0..par {
            let a = i as f64 * 0.618_033_988_75 * std::f64::consts::TAU;
            let o = [c[0] - 30.0 * a.cos(), m.hauteur(*c) + 1.7, c[1] - 30.0 * a.sin()];
            let d = [a.cos(), -0.02, a.sin()];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            touches += usize::from(
                m.rayon(o, [d[0] / l, d[1] / l, d[2] / l], 100.0, Roles::TOUS)
                    .is_some(),
            );
        }
    }
    let duree_rayon = t.elapsed();
    let nb = (modelises.len() * par).max(1);
    eprintln!(
        "étape b, autour de {} bâtiments modélisés : {nb} sol_sous en {duree_sol:?} ({:.2} µs, {trouves} trouvés) ; \
         {nb} rayons de 100 m vers le bâtiment en {duree_rayon:?} ({:.2} µs, {touches} touchés)",
        modelises.len(),
        duree_sol.as_secs_f64() * 1e6 / nb as f64,
        duree_rayon.as_secs_f64() * 1e6 / nb as f64,
    );
}

// --- B-07 : graphe des piétons

/// Nœud du graphe le plus proche de `p` dans le plan (parcours complet : tests seulement).
fn noeud_proche(g: &GraphePietons, p: mcf_geo::P2) -> u32 {
    let mut meilleur = (f64::INFINITY, 0u32);
    for (i, n) in g.noeuds().iter().enumerate() {
        let d = mcf_geo::distance([n[0], n[2]], p);
        if d < meilleur.0 {
            meilleur = (d, i as u32);
        }
    }
    meilleur.1
}

/// Points de l'arête dans le plan, tous les `pas` mètres au plus, bouts compris.
fn echantillons(g: &GraphePietons, a: &AretePieton, pas: f64) -> Vec<mcf_geo::P2> {
    let (pa, pb) = (g.noeuds()[a.a as usize], g.noeuds()[a.b as usize]);
    let (pa, pb) = ([pa[0], pa[2]], [pb[0], pb[2]]);
    let n = ((mcf_geo::distance(pa, pb) / pas).ceil() as usize).max(1);
    (0..=n)
        .map(|k| {
            let t = k as f64 / n as f64;
            [pa[0] + (pb[0] - pa[0]) * t, pa[1] + (pb[1] - pa[1]) * t]
        })
        .collect()
}

/// Forme canonique du graphe (arêtes triées par les bits de leurs bouts) : indépendante des `Id` et des numéros.
fn empreinte_pietons(g: &GraphePietons) -> u64 {
    let bits = |n: u32| g.noeuds()[n as usize].map(f64::to_bits);
    let mut aretes: Vec<([u64; 3], [u64; 3], u8, u64)> = g
        .aretes()
        .iter()
        .map(|a| {
            let (pa, pb) = (bits(a.a), bits(a.b));
            let (pa, pb) = if pa <= pb { (pa, pb) } else { (pb, pa) };
            (pa, pb, a.genre as u8, a.longueur_m.to_bits())
        })
        .collect();
    aretes.sort_unstable();
    let mut e: u64 = 0xcbf2_9ce4_8422_2325;
    let mut octets = |o: &[u8]| {
        for b in o {
            e ^= u64::from(*b);
            e = e.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for (pa, pb, genre, l) in &aretes {
        for v in pa.iter().chain(pb) {
            octets(&v.to_le_bytes());
        }
        octets(&[*genre]);
        octets(&l.to_le_bytes());
    }
    e
}

#[test]
fn pietons_chemin_entre_trottoirs_opposes_par_un_passage() {
    let mut c = carte_de_test::construire().expect("carte");
    let m = monde(&mut c);
    let g = m.pietons();
    let b = g.bilan();
    assert!(b.trottoirs >= 3 && b.passages > 0 && b.coins > 0, "{b:?}");
    // Avenue : axe z = 20, chaussée de 19 m, trottoirs de 2,5 m → milieux des trottoirs en z = 9,25 et z = 30,75.
    let nord = noeud_proche(g, [-60.0, 9.25]);
    let sud = noeud_proche(g, [-60.0, 30.75]);
    for (n, z) in [(nord, 9.25), (sud, 30.75)] {
        let p = g.noeuds()[n as usize];
        assert!(
            (p[2] - z).abs() < 0.01 && (p[0] + 60.0).abs() <= PAS_TROTTOIR_M,
            "nœud {p:?}"
        );
    }
    let ch = g
        .chemin(nord, sud, 2_000.0)
        .expect("chemin entre les deux trottoirs");
    assert_eq!(ch.noeuds.first(), Some(&nord));
    assert_eq!(ch.noeuds.last(), Some(&sud));
    assert_eq!(ch.aretes.len() + 1, ch.noeuds.len());
    assert!(
        ch.aretes
            .iter()
            .any(|&i| g.aretes()[i as usize].genre == GenreArete::Passage),
        "le chemin prend un passage"
    );
    assert!(ch.longueur_m >= 21.5 - 1e-9, "{}", ch.longueur_m);
    let somme: f64 = ch.aretes.iter().map(|&i| g.aretes()[i as usize].longueur_m).sum();
    assert!((somme - ch.longueur_m).abs() < 1e-6);
    // Chaque arête du chemin relie bien les nœuds successifs.
    for (k, &i) in ch.aretes.iter().enumerate() {
        assert_eq!(g.aretes()[i as usize].autre(ch.noeuds[k]), Some(ch.noeuds[k + 1]));
    }
    // Bornes : longueur trop courte, numéro hors du graphe, départ = arrivée.
    assert!(g.chemin(nord, sud, ch.longueur_m * 0.5).is_none());
    assert!(g.chemin(nord, u32::MAX, 1e9).is_none());
    assert!(g.chemin(nord, sud, f64::NAN).is_none());
    assert_eq!(g.chemin(nord, nord, 0.0).map(|c| c.noeuds), Some(vec![nord]));
}

#[test]
fn pietons_aucune_arete_ne_traverse_un_batiment() {
    let mut c = carte_de_test::construire().expect("carte");
    let m = monde(&mut c);
    let g = m.pietons();
    assert!(g.aretes().len() > 50, "{} arêtes", g.aretes().len());
    assert!(!c.batiments.is_empty());
    for a in g.aretes() {
        for p in echantillons(g, a, 0.1) {
            for (id, b) in &c.batiments {
                assert!(
                    !mcf_geo::polygone::contient(&b.empreinte, p),
                    "arête {a:?} dans le bâtiment {id}"
                );
            }
        }
    }
    assert_eq!(g.bilan().retirees_bati, 0, "{:?}", g.bilan());
}

#[test]
fn pietons_aucun_segment_sur_la_chaussee_hors_passage() {
    let mut c = carte_de_test::construire().expect("carte");
    let m = monde(&mut c);
    let g = m.pietons();
    let mut passages = 0;
    // Oracle indépendant de la construction : la nature du sol (dessin des routes), `Asphalte` sur la chaussée.
    for a in g.aretes() {
        let sur_chaussee = echantillons(g, a, 0.25)
            .into_iter()
            .filter(|&p| m.nature_sol(p) == NatureSol::Asphalte)
            .count();
        if a.genre == GenreArete::Passage {
            passages += 1;
            assert!(sur_chaussee > 0, "un passage traverse la chaussée : {a:?}");
        } else {
            assert_eq!(sur_chaussee, 0, "arête {a:?} sur la chaussée");
        }
    }
    assert!(passages > 0);
}

#[test]
fn pietons_deterministes_valeur_de_reference() {
    let g1 = monde(&mut carte_de_test::construire().expect("carte"));
    let g2 = monde(&mut carte_de_test::construire().expect("carte"));
    let e1 = empreinte_pietons(g1.pietons());
    assert_eq!(
        e1,
        empreinte_pietons(g2.pietons()),
        "même carte, identifiants neufs : même graphe"
    );
    // Comptes égaux (la longueur totale est une somme dans l'ordre des `Id` : arrondi différent permis).
    let comptes = |m: &Monde| {
        let b = m.pietons().bilan();
        (
            b.trottoirs,
            b.coins,
            b.coins_en_arc,
            b.passages,
            b.retirees_bati,
            b.retirees_chaussee,
        )
    };
    assert_eq!(comptes(&g1), comptes(&g2));
    // Prise sur la CI Linux (2026-12-09, aucun créneau de compilation sur le PC) ; le PC Windows doit donner la même.
    const REFERENCE: u64 = 0x9439_47b4_5b0e_c7e3;
    assert_eq!(
        e1, REFERENCE,
        "valeur de référence du graphe des piétons : {e1:#018x}"
    );
}

#[test]
fn pietons_destination_tiree_d_une_graine() {
    let mut c = carte_de_test::construire().expect("carte");
    let m = monde(&mut c);
    let g = m.pietons();
    let depart = noeud_proche(g, [-60.0, 9.25]);
    let mut vues = std::collections::BTreeSet::new();
    for graine in 0..16u64 {
        let d = g.destination(depart, graine, 120.0).expect("destination");
        assert_eq!(
            g.destination(depart, graine, 120.0),
            Some(d),
            "même graine, même destination"
        );
        assert_ne!(d, depart);
        let ch = g
            .chemin(depart, d, 120.0 + 1e-6)
            .expect("destination dans le rayon");
        assert!(ch.longueur_m <= 120.0 + 1e-6, "{}", ch.longueur_m);
        vues.insert(d);
    }
    assert!(vues.len() > 4, "{vues:?}");
    assert_eq!(g.destination(u32::MAX, 1, 120.0), None);
    assert_eq!(g.destination(depart, 1, -1.0), None);
}

#[test]
fn pietons_plafonds_refus_explicite() {
    for (regler, mot) in [
        (
            (|o: &mut Options| o.pietons.noeuds = 10) as fn(&mut Options),
            "nœuds",
        ),
        (|o: &mut Options| o.pietons.aretes = 10, "arêtes"),
        (|o: &mut Options| o.pietons.longueur_totale_m = 10.0, "longueur"),
        (|o: &mut Options| o.pietons.entrees_index = 10, "entrées"),
    ] {
        let mut c = carte_de_test::construire().expect("carte");
        let mut o = Options::default();
        regler(&mut o);
        match Monde::depuis_carte(&mut c, &o) {
            Err(ErreurMonde::Pietons(e)) => assert!(e.contains(mot), "{e}"),
            Err(e) => panic!("refus attendu pour les piétons ({mot}), pas : {e}"),
            Ok(_) => panic!("refus attendu pour les piétons ({mot})"),
        }
    }
}

#[test]
fn pietons_suivent_le_profil_en_long() {
    use mcf_geo::ClasseRoute;
    let mut c = Carte::nouvelle(Manifeste::nouveau("pente", 512.0)).expect("carte");
    c.pinceau(Pinceau::Lever, [0.0, 0.0], 120.0, 20.0, 0.0);
    c.fin_trait();
    c.tracer_route(ClasseRoute::Rue, &[[-200.0, 0.0], [200.0, 0.0]], 2.0)
        .expect("rue");
    let m = monde(&mut c);
    let g = m.pietons();
    assert!(g.noeuds().len() >= 80, "{} nœuds", g.noeuds().len());
    let (mut bas, mut haut) = (f64::INFINITY, f64::NEG_INFINITY);
    for n in g.noeuds() {
        let ecart = (n[1] - m.hauteur([n[0], n[2]])).abs();
        assert!(ecart < 0.75, "nœud {n:?} : {ecart} m du sol affiché");
        bas = bas.min(n[1]);
        haut = haut.max(n[1]);
    }
    assert!(haut - bas > 2.0, "le trottoir suit la bosse ({bas} → {haut})");
    for a in g.aretes() {
        if a.genre == GenreArete::Trottoir {
            assert!(a.longueur_m <= PAS_TROTTOIR_M * 1.1, "{a:?}");
        }
    }
    // Deux impasses : un passage à chaque bout, aucun ailleurs.
    assert_eq!(g.bilan().passages, 2, "{:?}", g.bilan());
}

/// Mesure du graphe des piétons sur la carte du jeu : `MCF_CARTE_JEU=<dossier de la carte>`
/// `cargo test -p mcf_monde --lib -j 2 -- --ignored --nocapture carte_du_jeu_pietons`. Résultats bruts.
#[test]
#[ignore = "lit la carte du jeu (hors dépôt), mesure manuelle"]
fn carte_du_jeu_pietons() {
    let Some(dossier) = std::env::var_os("MCF_CARTE_JEU") else {
        eprintln!("MCF_CARTE_JEU absent : rien à mesurer");
        return;
    };
    let mut carte = Carte::ouvrir(std::path::Path::new(&dossier)).expect("carte");
    let _ = carte.derive();
    let t = std::time::Instant::now();
    let m = Monde::depuis_carte(&mut carte, &Options::default()).expect("monde");
    let construction = t.elapsed();
    let g = m.pietons();
    let octets = std::mem::size_of_val(g.noeuds()) + std::mem::size_of_val(g.aretes()) + 8 * g.noeuds().len();
    eprintln!(
        "monde (graphe des piétons compris) en {construction:?} ; {} nœuds, {} arêtes, ≈ {} Kio ; {:?}",
        g.noeuds().len(),
        g.aretes().len(),
        octets / 1024,
        g.bilan()
    );
    let n = g.noeuds().len() as u32;
    if n < 2 {
        return;
    }
    let t = std::time::Instant::now();
    let (mut trouves, mut total) = (0usize, 0.0);
    for graine in 0..200u64 {
        let depart = (graine.wrapping_mul(0x9e37_79b9_7f4a_7c15) % u64::from(n)) as u32;
        if let Some(d) = g.destination(depart, graine, 300.0)
            && let Some(ch) = g.chemin(depart, d, 300.0)
        {
            trouves += 1;
            total += ch.longueur_m;
        }
    }
    eprintln!(
        "200 destinations (rayon 300 m) + chemins en {:?} : {trouves} trouvés, {total:.0} m au total",
        t.elapsed()
    );
}

// --- B-06 : graphe de circulation

/// Cap d'une voie près du carrefour (fin de la voie entrante, début de la voie sortante) : E, O, N (−Z) ou S (+Z).
fn cap(v: &Voie, fin: bool) -> char {
    let n = v.points.len();
    let (a, b) = if fin {
        (v.points[n - 2], v.points[n - 1])
    } else {
        (v.points[0], v.points[1])
    };
    let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
    if dx.abs() >= dz.abs() {
        if dx > 0.0 { 'E' } else { 'O' }
    } else if dz > 0.0 {
        'S'
    } else {
        'N'
    }
}

/// Mouvements du nœud : (cap d'arrivée, cap de sortie, nature), triés.
fn mouvements_du_noeud(g: &GrapheCirculation, noeud: Id) -> Vec<(char, char, GenreMouvement)> {
    let mut v: Vec<_> = g
        .mouvements()
        .iter()
        .filter(|m| m.noeud == noeud)
        .map(|m| {
            (
                cap(&g.voies()[m.de as usize], true),
                cap(&g.voies()[m.vers as usize], false),
                m.genre,
            )
        })
        .collect();
    v.sort_unstable();
    v
}

fn attendus(mut v: Vec<(char, char, GenreMouvement)>) -> Vec<(char, char, GenreMouvement)> {
    v.sort_unstable();
    v
}

/// Priorité de chaque bras du carrefour, par classe du tronçon.
fn priorites_par_classe(c: &Carte, car: &CarrefourCirculation) -> Vec<(mcf_geo::ClasseRoute, Priorite)> {
    let mut v: Vec<_> = car
        .bras
        .iter()
        .map(|b| (c.reseau.troncons[&b.troncon].classe, b.priorite))
        .collect();
    v.sort_unstable();
    v
}

/// Petite carte en X : rue est-ouest, avenue nord-sud, un carrefour en (0, 0).
fn carte_en_x() -> Carte {
    use mcf_geo::ClasseRoute;
    let mut c = Carte::nouvelle(Manifeste::nouveau("croix", 512.0)).expect("carte");
    c.tracer_route(ClasseRoute::Rue, &[[-200.0, 0.0], [200.0, 0.0]], 2.0)
        .expect("rue");
    c.tracer_route(ClasseRoute::Avenue, &[[0.0, -200.0], [0.0, 200.0]], 2.0)
        .expect("avenue");
    c
}

#[test]
fn circulation_carrefour_en_t() {
    use GenreMouvement::*;
    use mcf_geo::ClasseRoute;
    let mut c = carte_de_test::construire().expect("carte");
    let m = monde(&mut c);
    let g = m.circulation();
    let t = c.reseau.noeud_proche([50.0, 20.0], 3.0).expect("nœud du T");
    let car = g.carrefour(t).expect("carrefour du T");
    assert_eq!(car.bras.len(), 3);
    // L'avenue, seule de sa classe, est prioritaire ; les deux bras de la rue cèdent.
    assert_eq!(
        priorites_par_classe(&c, car),
        vec![
            (ClasseRoute::Rue, Priorite::Cede),
            (ClasseRoute::Rue, Priorite::Cede),
            (ClasseRoute::Avenue, Priorite::Prioritaire),
        ]
    );
    // Avenue vers l'est (2 voies) ; rue : N = vers le coin du L, S = vers le bout sud.
    assert_eq!(
        mouvements_du_noeud(g, t),
        attendus(vec![
            ('E', 'N', Gauche),
            ('E', 'S', Droite),
            ('S', 'S', ToutDroit),
            ('S', 'O', Droite),
            ('N', 'N', ToutDroit),
            ('N', 'O', Gauche),
        ])
    );
    for mv in g.mouvements().iter().filter(|mv| mv.noeud == t) {
        let (de, vers) = (&g.voies()[mv.de as usize], &g.voies()[mv.vers as usize]);
        assert_eq!(mv.points.first(), de.points.last());
        assert_eq!(mv.points.first().copied(), Some(de.point_a(de.longueur_m)));
        assert_eq!(mv.points.last(), vers.points.first());
        assert!((4..=32).contains(&mv.points.len()), "{}", mv.points.len());
        assert!(mv.longueur_m > 0.0);
        let attendue = if de.classe == ClasseRoute::Avenue {
            Priorite::Prioritaire
        } else {
            Priorite::Cede
        };
        assert_eq!(mv.priorite, attendue);
        assert!(g.sortants(mv.de).any(|i| g.mouvements()[i as usize] == *mv));
    }
    // Bouts d'impasse : demi-tour ; aucune voie orpheline.
    let b = g.bilan();
    assert_eq!(b.voies_orphelines, 0, "{b:?}");
    assert!(g.mouvements().iter().any(|mv| mv.genre == DemiTour));
    assert_eq!(b.carrefours, 2, "{b:?}");
    assert_eq!(b.voies, g.voies().len());
    for (i, v) in g.voies().iter().enumerate() {
        assert_eq!(g.voie(v.id), Some(i as u32));
        assert!(v.points.len() >= 2 && v.longueur_m > 0.0);
        assert!(
            g.entrants(i as u32)
                .all(|k| g.mouvements()[k as usize].vers == i as u32)
        );
    }
    assert_eq!(g.sortants(u32::MAX).count(), 0);
}

#[test]
fn circulation_carrefour_en_x_regles_et_feux() {
    use GenreMouvement::*;
    use mcf_carte::ObjetDecor;
    use mcf_carte::reseau::RegleNoeud;
    use mcf_geo::ClasseRoute;
    let mut c = carte_en_x();
    let x = c.reseau.noeud_proche([0.0, 0.0], 3.0).expect("nœud du X");
    let m = monde(&mut c);
    let g = m.circulation();
    let car = g.carrefour(x).expect("carrefour du X");
    assert_eq!(car.bras.len(), 4);
    assert_eq!(
        priorites_par_classe(&c, car),
        vec![
            (ClasseRoute::Rue, Priorite::Cede),
            (ClasseRoute::Rue, Priorite::Cede),
            (ClasseRoute::Avenue, Priorite::Prioritaire),
            (ClasseRoute::Avenue, Priorite::Prioritaire),
        ]
    );
    assert_eq!(
        mouvements_du_noeud(g, x),
        attendus(vec![
            ('S', 'S', ToutDroit),
            ('S', 'S', ToutDroit),
            ('S', 'O', Droite),
            ('S', 'E', Gauche),
            ('N', 'N', ToutDroit),
            ('N', 'N', ToutDroit),
            ('N', 'E', Droite),
            ('N', 'O', Gauche),
            ('E', 'E', ToutDroit),
            ('E', 'S', Droite),
            ('E', 'N', Gauche),
            ('O', 'O', ToutDroit),
            ('O', 'N', Droite),
            ('O', 'S', Gauche),
        ])
    );
    // Tout droit sur l'avenue : rang k → rang k.
    for mv in g
        .mouvements()
        .iter()
        .filter(|mv| mv.noeud == x && mv.genre == ToutDroit)
    {
        let (de, vers) = (&g.voies()[mv.de as usize], &g.voies()[mv.vers as usize]);
        assert_eq!(de.id.rang, vers.id.rang);
    }
    // Avenue 2 × 2 voies, rue 2 × 1 voie, sur deux tronçons chacune ; 14 mouvements au X, 6 demi-tours (2 par bout
    // d'avenue : chaque rang a le sien).
    let b = *g.bilan();
    assert_eq!((b.voies, b.mouvements, b.voies_orphelines), (12, 20, 0), "{b:?}");
    let profil = c.manifeste.profils.avenue;
    let avenue = g
        .voies()
        .iter()
        .find(|v| v.classe == ClasseRoute::Avenue)
        .expect("voie");
    assert!((avenue.largeur_m - (profil.chaussee_m - profil.terre_plein_m) / 4.0).abs() < 1e-12);
    assert!((avenue.vitesse_m_s - 50.0 / 3.6).abs() < 1e-12);

    // Règles posées sur le nœud.
    for (regle, attendue) in [
        (RegleNoeud::Stop, Priorite::Stop),
        (RegleNoeud::Cedez, Priorite::Cede),
    ] {
        let mut c2 = carte_en_x();
        let x2 = c2.reseau.noeud_proche([0.0, 0.0], 3.0).expect("nœud");
        c2.modifier("règle", |tx| {
            tx.reseau().noeuds.get_mut(&x2).expect("nœud").regle = Some(regle);
            Ok(())
        })
        .expect("règle");
        let m2 = monde(&mut c2);
        let car2 = m2.circulation().carrefour(x2).expect("carrefour");
        assert_eq!(car2.regle, Some(regle));
        assert_eq!(
            priorites_par_classe(&c2, car2),
            vec![
                (ClasseRoute::Rue, attendue),
                (ClasseRoute::Rue, attendue),
                (ClasseRoute::Avenue, Priorite::Prioritaire),
                (ClasseRoute::Avenue, Priorite::Prioritaire),
            ]
        );
    }

    // Feux : un rattaché au X, un orphelin (trop loin), un objet qui n'est pas un feu.
    let feu = Id::nouveau();
    c.modifier("feux", |tx| {
        tx.poser_objet(feu, ObjetDecor::nouveau(MODELE_FEU, [6.0, 6.0], 0.0));
        tx.poser_objet(
            Id::nouveau(),
            ObjetDecor::nouveau("feu_tricolore_haut", [120.0, 120.0], 0.0),
        );
        tx.poser_objet(
            Id::nouveau(),
            ObjetDecor::nouveau("feu_tricolorex", [2.0, 2.0], 0.0),
        );
        Ok(())
    })
    .expect("feux");
    let m = monde(&mut c);
    let g = m.circulation();
    let b = g.bilan();
    assert_eq!((b.feux_rattaches, b.feux_orphelins), (1, 1), "{b:?}");
    let car = g.carrefour(x).expect("carrefour");
    assert_eq!(car.feux, vec![feu]);
    assert_eq!(car.phases, 2);
    let phase = |classe: ClasseRoute| {
        let v: Vec<_> = priorites_par_classe(&c, car)
            .into_iter()
            .filter(|(k, _)| *k == classe)
            .map(|(_, p)| p)
            .collect();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], v[1], "bras opposés : même phase");
        v[0]
    };
    let (rue, avenue) = (phase(ClasseRoute::Rue), phase(ClasseRoute::Avenue));
    assert!(matches!(rue, Priorite::Feu { .. }) && matches!(avenue, Priorite::Feu { .. }));
    assert_ne!(rue, avenue);
}

#[test]
fn circulation_sens_unique_et_voies_lus_dans_la_carte() {
    let mut c = carte_en_x();
    let (est, _) = c.reseau.troncon_proche([100.0, 0.0], 5.0).expect("rue est");
    c.modifier("sens unique", |tx| {
        let t = tx.reseau().troncons.get_mut(&est).expect("tronçon");
        t.sens_unique = true;
        t.voies = Some(2);
        Ok(())
    })
    .expect("sens unique");
    let m = monde(&mut c);
    let g = m.circulation();
    let t = &c.reseau.troncons[&est];
    let voies: Vec<&Voie> = g.voies().iter().filter(|v| v.id.troncon == est).collect();
    assert_eq!(voies.len(), 2);
    let largeur = c.manifeste.profils.rue.chaussee_m / 2.0;
    for (k, v) in voies.iter().enumerate() {
        assert_eq!(v.id.sens, Sens::Direct);
        assert_eq!(usize::from(v.id.rang), k);
        assert_eq!((v.de, v.vers), (t.de, t.vers));
        assert!((v.largeur_m - largeur).abs() < 1e-12);
    }
    // Rang 0 à droite du sens de marche.
    let (p0, p1) = (voies[0].point_a(50.0), voies[1].point_a(50.0));
    let d = voies[0].point_a(51.0);
    let marche = [d[0] - p0[0], d[2] - p0[2]];
    let vers_1 = [p1[0] - p0[0], p1[2] - p0[2]];
    assert!(
        marche[0] * vers_1[1] - marche[1] * vers_1[0] < 0.0,
        "la voie 1 est à gauche de la voie 0"
    );
    // Le bout du sens unique n'a pas de sortie : ses deux voies sont orphelines (aucun demi-tour possible).
    assert_eq!(g.bilan().voies_orphelines, 2, "{:?}", g.bilan());
    // Une valeur hors bornes est refusée par la validation de la carte.
    let refus = c.modifier("voies", |tx| {
        tx.reseau().troncons.get_mut(&est).expect("tronçon").voies = Some(9);
        Ok(())
    });
    assert!(refus.is_err());
}

#[test]
fn circulation_voie_proche_et_voies_d_un_bloc() {
    use mcf_geo::ClasseRoute;
    let mut c = carte_en_x();
    let m = monde(&mut c);
    let g = m.circulation();
    let (i, v) = g
        .voies()
        .iter()
        .enumerate()
        .find(|(_, v)| v.classe == ClasseRoute::Avenue && v.id.rang == 1)
        .expect("voie de l'avenue");
    let s = v.longueur_m * 0.5;
    let p = v.point_a(s);
    let vp = g.voie_proche(p, 5.0).expect("voie proche");
    assert_eq!(vp.voie, i as u32);
    assert!(vp.distance_m < 1e-9 && (vp.abscisse_m - s).abs() < 1e-6, "{vp:?}");
    // Distance 3D : 10 m au-dessus, rien à 5 m.
    assert_eq!(g.voie_proche([p[0], p[1] + 10.0, p[2]], 5.0), None);
    assert!(
        g.voie_proche([p[0], p[1] + 10.0, p[2]], 1e9).is_some(),
        "rayon borné, pas refusé"
    );
    assert_eq!(g.voie_proche(p, f64::NAN), None);
    assert_eq!(g.voie_proche(p, -1.0), None);
    assert_eq!(g.voie_proche([f64::NAN, 0.0, 0.0], 5.0), None);
    // Bornes de `point_a`.
    assert_eq!(v.point_a(-5.0), v.points[0]);
    assert_eq!(v.point_a(f64::INFINITY), *v.points.last().expect("point"));
    // Voies d'un bloc.
    let bloc = m.bloc_de([p[0], p[2]]).expect("bloc");
    let liste = g.voies_du_bloc(bloc);
    assert!(liste.contains(&(i as u32)), "{liste:?}");
    assert!(liste.windows(2).all(|w| w[0] < w[1]), "numéros croissants");
    assert!(g.voies_du_bloc(BlocId { x: 100_000, z: 0 }).is_empty());
}

/// Forme canonique du graphe (voies et mouvements triés par les bits de leurs points) : indépendante des `Id`.
fn empreinte_circulation(g: &GrapheCirculation) -> u64 {
    let bits = |p: &[[f64; 3]]| -> Vec<u64> { p.iter().flatten().map(|v| v.to_bits()).collect() };
    let code = |p: Priorite| -> u16 {
        match p {
            Priorite::Prioritaire => 0,
            Priorite::PrioriteADroite => 1,
            Priorite::Cede => 2,
            Priorite::Stop => 3,
            Priorite::Feu { phase } => 16 + u16::from(phase),
        }
    };
    let mut voies: Vec<(Vec<u64>, u64, u64)> = g
        .voies()
        .iter()
        .map(|v| (bits(&v.points), v.largeur_m.to_bits(), v.vitesse_m_s.to_bits()))
        .collect();
    voies.sort_unstable();
    let mut mouvements: Vec<(Vec<u64>, u8, u16)> = g
        .mouvements()
        .iter()
        .map(|m| (bits(&m.points), m.genre as u8, code(m.priorite)))
        .collect();
    mouvements.sort_unstable();
    let mut e: u64 = 0xcbf2_9ce4_8422_2325;
    let mut octets = |o: &[u8]| {
        for b in o {
            e ^= u64::from(*b);
            e = e.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for (p, l, s) in &voies {
        for v in p.iter().chain([l, s]) {
            octets(&v.to_le_bytes());
        }
    }
    for (p, genre, priorite) in &mouvements {
        for v in p {
            octets(&v.to_le_bytes());
        }
        octets(&[*genre]);
        octets(&priorite.to_le_bytes());
    }
    e
}

#[test]
fn circulation_deterministe_valeur_de_reference() {
    let g1 = monde(&mut carte_de_test::construire().expect("carte"));
    let g2 = monde(&mut carte_de_test::construire().expect("carte"));
    let e1 = empreinte_circulation(g1.circulation());
    assert_eq!(
        e1,
        empreinte_circulation(g2.circulation()),
        "même carte, identifiants neufs : même graphe"
    );
    let comptes = |m: &Monde| {
        let b = m.circulation().bilan();
        (
            b.voies,
            b.mouvements,
            b.carrefours,
            b.feux_rattaches,
            b.feux_orphelins,
            b.voies_orphelines,
            b.points,
        )
    };
    assert_eq!(comptes(&g1), comptes(&g2));
    // Prise sur la CI Linux (2026-12-09, run 48359341002, aucun créneau de compilation sur le PC) ; le PC Windows
    // doit donner la même.
    const REFERENCE: u64 = 0x379b_ad4f_59c2_058f;
    assert_eq!(
        e1, REFERENCE,
        "valeur de référence du graphe de circulation : {e1:#018x}"
    );
}

#[test]
fn circulation_plafonds_et_regles_refus_explicite() {
    for (regler, mot) in [
        (
            (|o: &mut Options| o.circulation.limites.voies = 1) as fn(&mut Options),
            "voies",
        ),
        (
            |o: &mut Options| o.circulation.limites.mouvements = 1,
            "mouvements",
        ),
        (|o: &mut Options| o.circulation.limites.points = 10, "points"),
        (
            |o: &mut Options| o.circulation.limites.longueur_totale_m = 10.0,
            "longueur",
        ),
        (
            |o: &mut Options| o.circulation.limites.entrees_index = 1,
            "entrées",
        ),
        (
            |o: &mut Options| o.circulation.regles.rue.voies_par_sens = 9,
            "voies par sens",
        ),
        (
            |o: &mut Options| o.circulation.regles.avenue.vitesse_kmh = f64::NAN,
            "vitesse",
        ),
    ] {
        let mut c = carte_de_test::construire().expect("carte");
        let mut o = Options::default();
        regler(&mut o);
        match Monde::depuis_carte(&mut c, &o) {
            Err(ErreurMonde::Circulation(e)) => assert!(e.contains(mot), "{e}"),
            Err(e) => panic!("refus attendu pour la circulation ({mot}), pas : {e}"),
            Ok(_) => panic!("refus attendu pour la circulation ({mot})"),
        }
    }
}

/// Mesure du graphe de circulation sur la carte du jeu : `MCF_CARTE_JEU=<dossier de la carte>`
/// `cargo test -p mcf_monde --lib -j 2 -- --ignored --nocapture carte_du_jeu_circulation`. Résultats bruts ; critère :
/// 0 voie orpheline.
#[test]
#[ignore = "lit la carte du jeu (hors dépôt), mesure manuelle"]
fn carte_du_jeu_circulation() {
    let Some(dossier) = std::env::var_os("MCF_CARTE_JEU") else {
        eprintln!("MCF_CARTE_JEU absent : rien à mesurer");
        return;
    };
    let mut carte = Carte::ouvrir(std::path::Path::new(&dossier)).expect("carte");
    let _ = carte.derive();
    let t = std::time::Instant::now();
    let m = Monde::depuis_carte(&mut carte, &Options::default()).expect("monde");
    let construction = t.elapsed();
    let g = m.circulation();
    let points: usize = g.voies().iter().map(|v| v.points.len()).sum::<usize>()
        + g.mouvements().iter().map(|mv| mv.points.len()).sum::<usize>();
    eprintln!(
        "monde (graphe de circulation compris) en {construction:?} ; {} voies, {} mouvements, {points} points \
         (≈ {} Kio) ; {:?}",
        g.voies().len(),
        g.mouvements().len(),
        points * 24 / 1024,
        g.bilan()
    );
    let t = std::time::Instant::now();
    let mut trouvees = 0usize;
    for (k, v) in g.voies().iter().enumerate().step_by(97).take(1000) {
        let p = v.point_a(v.longueur_m * 0.5);
        if g.voie_proche([p[0] + 1.0, p[1], p[2]], 50.0)
            .is_some_and(|vp| vp.voie == k as u32)
        {
            trouvees += 1;
        }
    }
    eprintln!("voie_proche : {trouvees} retrouvées en {:?}", t.elapsed());
    assert_eq!(g.bilan().voies_orphelines, 0, "{:?}", g.bilan());
}

/// Essai C-2026-12-10-FENETRES (vitres = murs) sur le vrai modèle de la supérette (hors dépôt) :
/// `MCF_MODELES_JEU=<racine du catalogue des bâtiments>` `cargo test -p mcf_monde --lib -- --ignored --nocapture
/// vitrines_de_la_superette`. Un piéton à 1,4 m de haut marche vers chaque vitrine depuis la rue : premier mur touché
/// sans les vitres (`-col` du fichier seulement) puis avec. Avant la règle, le rayon passait la vitrine (trou du
/// `-col`) et touchait le fond du magasin.
#[test]
#[ignore = "lit un modèle du jeu (hors dépôt), essai manuel"]
fn vitrines_de_la_superette() {
    let Some(racine) = std::env::var_os("MCF_MODELES_JEU") else {
        eprintln!("MCF_MODELES_JEU absent : rien à essayer");
        return;
    };
    let chemin = PathBuf::from(racine).join("11_Batiments/Superette/Superette.glb");
    let octets = std::fs::read(&chemin).expect("Superette.glb");
    let cols = crate::glb::lire_collisions_octets(&octets, &crate::glb::LimitesGlb::default()).expect("lu");
    for c in &cols {
        eprintln!(
            "  {} : {} triangles, ouvrant {}",
            c.nom,
            c.triangles.len(),
            c.ouvrant
        );
    }
    // Möller–Trumbore, deux faces.
    fn impact(o: [f64; 3], d: [f64; 3], s: &[[f64; 3]; 3]) -> Option<f64> {
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let croix = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (e1, e2) = (sub(s[1], s[0]), sub(s[2], s[0]));
        let h = croix(d, e2);
        let a = dot(e1, h);
        if a.abs() < 1e-12 {
            return None;
        }
        let q = sub(o, s[0]);
        let u = dot(q, h) / a;
        let r = croix(q, e1);
        let v = dot(d, r) / a;
        let t = dot(e2, r) / a;
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.0).then_some(t)
    }
    let premier = |o: [f64; 3], d: [f64; 3], avec_vitres: bool| {
        cols.iter()
            .filter(|c| !c.ouvrant && (avec_vitres || !c.nom.ends_with(" #vitres")))
            .flat_map(|c| c.triangles.iter())
            .filter_map(|s| impact(o, d, s))
            .fold(f64::INFINITY, f64::min)
    };
    // Vitrines relevées dans le modèle (centre de la vitre, normale vers la rue) : façade z = 5,35, côté x = −7,85.
    let vitrines = [
        ("façade gauche", [-5.0, 1.4, 5.35], [0.0, 0.0, 1.0]),
        ("façade droite", [5.0, 1.4, 5.35], [0.0, 0.0, 1.0]),
        ("côté ouest", [-7.85, 1.8, 2.0], [-1.0, 0.0, 0.0]),
    ];
    let mut toutes = true;
    for (nom, v, n) in vitrines {
        let depart = [v[0] + 2.0 * n[0], v[1], v[2] + 2.0 * n[2]];
        let d = [-n[0], -n[1], -n[2]];
        let (sans, avec) = (premier(depart, d, false), premier(depart, d, true));
        eprintln!(
            "vitrine {nom} : premier mur à {sans:.2} m sans les vitres, {avec:.2} m avec (vitre à 2,00 m)"
        );
        toutes &= (avec - 2.0).abs() < 0.2;
    }
    assert!(toutes, "le piéton doit buter sur chaque vitrine (≈ 2 m)");
}

/// Essai plafond des `-col` (2026-12-10) sur les deux plus gros modèles du catalogue (hors dépôt) :
/// `MCF_MODELES_JEU=<racine du catalogue des bâtiments>` `cargo test -p mcf_monde --lib -- --ignored --nocapture
/// grandes_tours`. Ancien plafond (60 000 sommets, 20 000 triangles) : refus. Plafond actuel : lu ; un piéton à 3 m de
/// chaque façade (milieu, 1,5 m au-dessus du bas du modèle) marche vers le centre et doit buter sur un mur.
#[test]
#[ignore = "lit des modèles du jeu (hors dépôt), essai manuel"]
fn grandes_tours() {
    let Some(racine) = std::env::var_os("MCF_MODELES_JEU") else {
        eprintln!("MCF_MODELES_JEU absent : rien à essayer");
        return;
    };
    let ancien = crate::glb::LimitesGlb {
        sommets: 60_000,
        triangles: 20_000,
        ..crate::glb::LimitesGlb::default()
    };
    fn impact(o: [f64; 3], d: [f64; 3], s: &[[f64; 3]; 3]) -> Option<f64> {
        let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let croix = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (e1, e2) = (sub(s[1], s[0]), sub(s[2], s[0]));
        let h = croix(d, e2);
        let a = dot(e1, h);
        if a.abs() < 1e-12 {
            return None;
        }
        let q = sub(o, s[0]);
        let u = dot(q, h) / a;
        let r = croix(q, e1);
        let v = dot(d, r) / a;
        let t = dot(e2, r) / a;
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.0).then_some(t)
    }
    let mut toutes = true;
    for fichier in ["buildings/Tour_Appartements.glb", "buildings/Hotel_Affaires.glb"] {
        let octets = std::fs::read(PathBuf::from(&racine).join(fichier)).expect(fichier);
        let avant = crate::glb::lire_collisions_octets(&octets, &ancien);
        eprintln!(
            "{fichier} : ancien plafond → {:?}",
            avant.as_ref().map(|c| c.len())
        );
        let t = std::time::Instant::now();
        let cols =
            crate::glb::lire_collisions_octets(&octets, &crate::glb::LimitesGlb::default()).expect("lu");
        let duree = t.elapsed();
        let fixes: Vec<&[[f64; 3]; 3]> = cols
            .iter()
            .filter(|c| !c.ouvrant)
            .flat_map(|c| c.triangles.iter())
            .collect();
        let total: usize = cols.iter().map(|c| c.triangles.len()).sum();
        let (mut min, mut max) = ([f64::MAX; 3], [f64::MIN; 3]);
        for s in &fixes {
            for p in s.iter() {
                for k in 0..3 {
                    min[k] = min[k].min(p[k]);
                    max[k] = max[k].max(p[k]);
                }
            }
        }
        let c = [(min[0] + max[0]) / 2.0, min[1] + 1.5, (min[2] + max[2]) / 2.0];
        let faces: [(&str, [f64; 3], [f64; 3], f64); 4] = [
            ("+X", [max[0] + 3.0, c[1], c[2]], [-1.0, 0.0, 0.0], c[0]),
            ("−X", [min[0] - 3.0, c[1], c[2]], [1.0, 0.0, 0.0], c[0]),
            ("+Z", [c[0], c[1], max[2] + 3.0], [0.0, 0.0, -1.0], c[2]),
            ("−Z", [c[0], c[1], min[2] - 3.0], [0.0, 0.0, 1.0], c[2]),
        ];
        let mesures: Vec<String> = faces
            .iter()
            .map(|(nom, o, d, centre)| {
                let jusqu_au_centre =
                    (o[0] - centre).abs().max((o[2] - centre).abs()) * (d[0].abs() + d[2].abs());
                let premier = fixes
                    .iter()
                    .filter_map(|s| impact(*o, *d, s))
                    .fold(f64::INFINITY, f64::min);
                toutes &= premier < jusqu_au_centre;
                format!("{nom} {premier:.2} m")
            })
            .collect();
        eprintln!(
            "{fichier} : plafond actuel → {} maillages, {total} triangles ({} fixes), lu en {duree:?} ; \
             premier mur depuis 3 m de chaque façade : {}",
            cols.len(),
            fixes.len(),
            mesures.join(", ")
        );
    }
    assert!(toutes, "le piéton doit buter sur chaque façade avant le centre");
}

/// Essai C-2026-12-10-OUVRANTS sur deux vrais modèles (hors dépôt) : `MCF_MODELES_JEU=<racine du catalogue des
/// bâtiments>` `cargo test -p mcf_monde --lib -- --ignored --nocapture portes_reelles`. Une porte de maison du kit
/// `11_Batiments` (`House_A_Door_02_L` : `-col` + `hinge_axis`) et une porte Panics (`Door_16` de `maison_surelevee` :
/// enfant `Door_16-col`, alias du Studio `type: rotation` + `axe`). Affiche, par porte, la boîte (repère du modèle), la
/// charnière, l'angle et le temps de lecture (mesure brute).
#[test]
#[ignore = "lit des modèles du jeu (hors dépôt), essai manuel"]
fn portes_reelles() {
    use crate::glb::{LimitesGlb, MouvementGlb, lire_modele_octets};
    let Some(racine) = std::env::var_os("MCF_MODELES_JEU") else {
        eprintln!("MCF_MODELES_JEU absent : rien à essayer");
        return;
    };
    let proche = |a: [f64; 3], b: [f64; 3], e: f64| (0..3).all(|k| (a[k] - b[k]).abs() < e);
    let cas = [
        ("11_Batiments/Houses/House_A.glb", "House_A_Door_02_L"),
        (
            "buildings/Panics/maison_surelevee/maison_surelevee.glb",
            "Door_16",
        ),
    ];
    for (fichier, voulue) in cas {
        let octets = std::fs::read(PathBuf::from(&racine).join(fichier)).expect(fichier);
        let t = std::time::Instant::now();
        let m = lire_modele_octets(&octets, &LimitesGlb::default()).expect("lu");
        let duree = t.elapsed();
        eprintln!(
            "{fichier} : {} octets lus en {duree:?} ; {} maillages -col, {} portes",
            octets.len(),
            m.cols.len(),
            m.portes.len()
        );
        for p in &m.portes {
            let [min, max] = p.boite;
            eprintln!(
                "  {} (nœud {}) : pivot {:?}, axes {:?}, boîte min {:?} max {:?} (taille {:.3} × {:.3} × {:.3} m), \
                 depuis -col {}, {:?}",
                p.noeud,
                p.indice,
                p.pivot,
                p.axes,
                min,
                max,
                max[0] - min[0],
                max[1] - min[1],
                max[2] - min[2],
                p.depuis_col,
                p.mouvement
            );
        }
        let p = m
            .portes
            .iter()
            .find(|p| p.noeud == voulue)
            .unwrap_or_else(|| panic!("{voulue} absente"));
        let MouvementGlb::Rotation { axe, angle_rad } = p.mouvement else {
            panic!("{voulue} : rotation attendue, {:?}", p.mouvement)
        };
        // Les deux portes : charnière verticale (Z de Blender = Y du modèle).
        assert!(proche(axe, [0.0, 1.0, 0.0], 1e-9), "{voulue} : axe {axe:?}");
        let [min, max] = p.boite;
        let taille = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
        // Une porte : au moins 1,8 m de haut, 0,5 à 2 m de large, moins de 0,3 m d'épaisseur.
        let (largeur, epaisseur) = (taille[0].max(taille[2]), taille[0].min(taille[2]));
        assert!(
            taille[1] >= 1.8 && (0.5..=2.0).contains(&largeur) && epaisseur < 0.3,
            "{voulue} : taille {taille:?}"
        );
        // La charnière est sur un bord vertical de la boîte (la porte tourne autour de son bord).
        let bord = min[0].abs().min(max[0].abs()).min(min[2].abs()).min(max[2].abs());
        assert!(
            bord < 0.1,
            "{voulue} : charnière à {bord} m du bord le plus proche"
        );
        if voulue == "House_A_Door_02_L" {
            assert!(p.depuis_col && (angle_rad - 95f64.to_radians()).abs() < 1e-12);
            assert!(proche(p.pivot, [3.895, 0.35, -3.875], 1e-6), "{:?}", p.pivot);
        } else {
            // Le modèle du 11 décembre contient désormais un panneau de collision par battant.
            assert!(p.depuis_col && (angle_rad - 90f64.to_radians()).abs() < 1e-12);
            assert!(proche(taille, [0.665, 2.115, 0.06], 1e-6), "{taille:?}");
            assert!(proche(p.pivot, [-4.865, 0.15, 4.3], 1e-6), "{:?}", p.pivot);
        }
    }
}
