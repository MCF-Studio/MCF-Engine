//! Tests de la partie CPU des nuages volumétriques : dérive bouclée, paramètres envoyés au GPU, soleil, taille de
//! la marche. Le rendu lui-même est vérifié par captures (voir `mcf/docs/meteo.md`).
// `perspective_infinite_reverse_rh` (glam, déprécié) : même matrice que la caméra de Bevy, gardée pour la référence f64.
#![allow(deprecated)]
#![cfg(feature = "rendu")]

use bevy::prelude::*;
use mcf_meteo::nuages::{
    BOUCLE_DECALAGE_M, BOUCLE_TEMPS_S, DeriveNuages, LUEUR_ZONES_MAX, LueurVilleNuages, PERIODE_CARTE_M,
    SoleilNuages, ZoneLueurNuages, appliquer_lueur, calculer_params, decalage_reprojection, facteur_horizon,
    taille_marche, teinte_soleil_bas,
};
use mcf_meteo::{EtatMeteo, PresetMeteo, ReglagesNuages};

fn entier(x: f32) -> bool {
    (x - x.round()).abs() < 1e-4
}

#[test]
fn boucles_invisibles() {
    let r = ReglagesNuages::default();
    // Le décalage boucle sur un multiple de toutes les périodes de motif : aucun saut au bouclage.
    assert!(entier(BOUCLE_DECALAGE_M / PERIODE_CARTE_M));
    assert!(entier(BOUCLE_DECALAGE_M / r.taille_forme));
    assert!(entier(BOUCLE_DECALAGE_M * 1.3 / r.taille_detail));
    // Le temps des volutes aussi (montée de 2 m/s × 1,3 dans le motif de détail).
    assert!(entier(BOUCLE_TEMPS_S * 2.0 * 1.3 / r.taille_detail));
}

#[test]
fn derive_suit_le_vent_et_reste_bornee() {
    let mut etat = PresetMeteo::Tempete.etat();
    etat.vent_angle_deg = 90.0; // vent vers +X
    let mut d = DeriveNuages::default();
    d.avancer(&etat, 1.0, 1.0);
    // Vent d'altitude = 2,5 × le vent au sol.
    assert!(
        (d.decalage().x - etat.vent_vitesse * 2.5).abs() < 1e-3,
        "{}",
        d.decalage()
    );
    assert!(d.decalage().y.abs() < 1e-2);
    // Des heures de jeu : tout reste dans les boucles (précision f32 conservée).
    for _ in 0..20_000 {
        d.avancer(&etat, 1.0, 0.25);
    }
    assert!((0.0..BOUCLE_DECALAGE_M).contains(&d.decalage().x));
    assert!((0.0..BOUCLE_DECALAGE_M).contains(&d.decalage().y));
    assert!((0.0..BOUCLE_TEMPS_S).contains(&d.temps()));
    // Pas de temps invalides ignorés.
    let avant = d;
    d.avancer(&etat, 1.0, f32::NAN);
    d.avancer(&etat, 1.0, -1.0);
    assert_eq!(d, avant);
}

#[test]
fn parametres_bornes() {
    let mut etat = EtatMeteo {
        couverture_nuageuse: 1.7,
        ..PresetMeteo::Nuageux.etat()
    };
    etat.intensite_soleil = 0.5;
    let reglages = ReglagesNuages {
        bas: 2000.0,
        haut: 1000.0, // incohérent : corrigé
        pas: 10_000,
        ..default()
    };
    let soleil = SoleilNuages {
        direction: Vec3::new(0.0, 2.0, 0.0),
        eclairement: 100_000.0,
        couleur: Vec3::ONE,
    };
    let p = calculer_params(&etat, &reglages, &DeriveNuages::default(), Some(soleil));
    assert!(p.haut >= p.bas + 100.0);
    assert_eq!(p.couverture, 1.0);
    assert!(p.pas <= 256);
    assert!((p.soleil_direction.length() - 1.0).abs() < 1e-5);
    // L'intensité du soleil de la météo atténue l'éclairement de la lumière.
    assert!((p.soleil_lux - 50_000.0).abs() < 1e-2);
    // Sans soleil : pas de lumière (et pas de NaN).
    let sans = calculer_params(&etat, &reglages, &DeriveNuages::default(), None);
    assert_eq!(sans.soleil_lux, 0.0);
    assert!(sans.soleil_direction.is_finite());
}

#[test]
fn soleil_depuis_une_lumiere_directionnelle() {
    // Lumière posée au-dessus et qui éclaire vers l'origine : le soleil est en haut.
    let t = GlobalTransform::from(Transform::from_xyz(1.0, 2.0, -0.5).looking_at(Vec3::ZERO, Vec3::Y));
    let l = DirectionalLight {
        illuminance: 1234.0,
        ..default()
    };
    let s = SoleilNuages::depuis_lumiere(&l, &t);
    assert!(
        s.direction
            .abs_diff_eq(Vec3::new(1.0, 2.0, -0.5).normalize(), 1e-5),
        "{}",
        s.direction
    );
    assert_eq!(s.eclairement, 1234.0);
}

/// E6-3 : un soleil couché n'éclaire plus les nuages (avant : nuages blancs sur un ciel de nuit noir).
#[test]
fn soleil_couche_n_eclaire_plus_les_nuages() {
    let vers = |deg: f32| {
        let r = deg.to_radians();
        Vec3::new(bevy::math::ops::cos(r), bevy::math::ops::sin(r), 0.0)
    };
    assert_eq!(facteur_horizon(vers(1.0)), 1.0);
    assert_eq!(facteur_horizon(vers(45.0)), 1.0);
    assert_eq!(facteur_horizon(vers(-6.0)), 0.0);
    assert_eq!(facteur_horizon(vers(-30.0)), 0.0);
    // Décroissant et sans saut entre +1° et −6°.
    let mut avant = 1.0;
    for k in 0..=70 {
        let f = facteur_horizon(vers(1.0 - k as f32 * 0.1));
        assert!(f <= avant + 1e-6 && avant - f < 0.05, "{k} : {avant} → {f}");
        avant = f;
    }
    assert_eq!(facteur_horizon(Vec3::ZERO), 0.0);
    assert_eq!(facteur_horizon(Vec3::NAN), 0.0);
    // Par la lumière : soleil de 130 000 lux à −20°, éteint.
    let t = GlobalTransform::from(Transform::IDENTITY.looking_to(-vers(-20.0), Vec3::Y));
    let l = DirectionalLight {
        illuminance: 130_000.0,
        ..default()
    };
    assert_eq!(SoleilNuages::depuis_lumiere(&l, &t).eclairement, 0.0);
}

/// N4 : nuages orangés au coucher (le ciel de Bevy ne filtre pas leur lumière), blancs en plein jour.
#[test]
fn nuages_dores_au_coucher() {
    let vers = |deg: f32| {
        let r = deg.to_radians();
        Vec3::new(bevy::math::ops::cos(r), bevy::math::ops::sin(r), 0.0)
    };
    assert!(teinte_soleil_bas(vers(45.0)).abs_diff_eq(Vec3::ONE, 1e-5));
    let bas = teinte_soleil_bas(vers(1.0));
    assert!(bas.x > 0.99 && bas.y < 0.3 && bas.z < bas.y, "{bas}");
    // Sans saut, de plus en plus blanc en montant.
    let mut avant = teinte_soleil_bas(vers(-5.0));
    for k in 0..=400 {
        let t = teinte_soleil_bas(vers(-5.0 + k as f32 * 0.1));
        assert!(
            t.y >= avant.y - 1e-6 && t.y - avant.y < 0.02,
            "{k} : {avant} → {t}"
        );
        avant = t;
    }
    assert_eq!(teinte_soleil_bas(Vec3::ZERO), Vec3::ONE);
    assert_eq!(teinte_soleil_bas(Vec3::NAN), Vec3::ONE);
    // Par la lumière : soleil blanc à 2°, couleur filtrée.
    let t = GlobalTransform::from(Transform::IDENTITY.looking_to(-vers(2.0), Vec3::Y));
    let s = SoleilNuages::depuis_lumiere(&DirectionalLight::default(), &t);
    assert!(s.couleur.z < 0.2 * s.couleur.x, "{}", s.couleur);
}

#[test]
fn taille_de_la_marche() {
    assert_eq!(taille_marche(UVec2::new(1280, 720), 0.5), UVec2::new(640, 360));
    assert_eq!(taille_marche(UVec2::new(1281, 721), 0.5), UVec2::new(641, 361));
    assert_eq!(taille_marche(UVec2::new(0, 0), 0.5), UVec2::ONE);
    assert_eq!(taille_marche(UVec2::new(100, 100), f32::NAN), UVec2::new(50, 50));
    assert_eq!(taille_marche(UVec2::new(100, 100), 4.0), UVec2::new(100, 100));
}

#[test]
fn reprojection_couvre_les_4_pixels_du_bloc() {
    // 4 images consécutives marchent chacune un pixel différent du bloc 2 × 2, puis le cycle recommence.
    let mut vus: Vec<UVec2> = (0..4).map(decalage_reprojection).collect();
    assert!(vus.iter().all(|d| d.x < 2 && d.y < 2));
    vus.sort_by_key(|d| (d.x, d.y));
    vus.dedup();
    assert_eq!(vus.len(), 4);
    for i in 0..8 {
        assert_eq!(decalage_reprojection(i), decalage_reprojection(i + 4));
    }
}

#[test]
fn ombre_calee_sur_la_projection_de_bevy() {
    use mcf_meteo::ReglagesOmbreNuages;
    use mcf_meteo::ombre_nuages::{TAILLE_OMBRE, centre_ombre, params_ombre, uv_ombre};
    let reglages = ReglagesOmbreNuages::default();
    let demi = reglages.demi_taille;
    let texel = 2.0 * demi / TAILLE_OMBRE as f32;
    let rotation = Transform::from_xyz(1.0, 0.35, -0.6)
        .looking_at(Vec3::ZERO, Vec3::Y)
        .rotation;
    let camera = Vec3::new(123.4, 6.0, -987.6);
    let centre = centre_ombre(rotation, camera, demi);
    // La caméra reste à moins d'un demi-texel du centre de la carte.
    let uv = uv_ombre(rotation, centre, demi, camera);
    assert!((uv - Vec2::splat(0.5)).abs().max_element() <= 0.5 / TAILLE_OMBRE as f32 + 1e-5);
    // Petit mouvement : le centre ne bouge pas (pas de scintillement) ou saute d'un texel entier.
    let autre = centre_ombre(rotation, camera + Vec3::new(3.0, 0.0, 2.0), demi);
    let saut = rotation.inverse() * (autre - centre);
    for c in [saut.x, saut.y] {
        assert!((c / texel - (c / texel).round()).abs() < 1e-3, "saut {c}");
    }
    // Un point du nuage et le point du sol qu'il ombre (même rayon vers le soleil) tombent sur le même texel.
    let p = params_ombre(rotation, centre, &reglages);
    let sol = Vec3::new(500.0, 0.0, 300.0);
    let nuage = sol + p.vers_soleil * (2000.0 / p.vers_soleil.y);
    assert!(
        (uv_ombre(rotation, centre, demi, sol) - uv_ombre(rotation, centre, demi, nuage)).length() < 1e-4
    );
    // Et le shader retrouve le rayon depuis l'uv (même formule que `nuages_ombre.wesl`).
    let uv = uv_ombre(rotation, centre, demi, sol);
    let local = Vec2::new(1.0 - 2.0 * uv.x, 2.0 * uv.y - 1.0) * demi;
    let origine = p.centre + p.droite * local.x + p.haut_lumiere * local.y;
    let ecart = (origine - sol) - p.vers_soleil * (origine - sol).dot(p.vers_soleil);
    assert!(ecart.length() < 0.05, "écart au rayon {ecart}");
}

#[test]
fn ombre_posee_sur_le_soleil() {
    use bevy::light::DirectionalLightTexture;
    use mcf_meteo::{NuagesVolumetriques, OmbreNuages, ReglagesOmbreNuages};
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
    ))
    .init_asset::<bevy::shader::Shader>()
    .add_plugins((mcf_meteo::McfMeteoPlugin, mcf_meteo::McfNuagesPlugin));
    let soleil = app
        .world_mut()
        .spawn((
            DirectionalLight::default(),
            Transform::from_xyz(1.0, 1.0, 0.0).looking_at(Vec3::ZERO, Vec3::Y),
        ))
        .id();
    app.world_mut().spawn((
        NuagesVolumetriques::default(),
        GlobalTransform::from_xyz(50.0, 2.0, 80.0),
    ));
    app.update();
    app.update();
    let image = app.world().resource::<OmbreNuages>().image.clone();
    let texture = app
        .world()
        .get::<DirectionalLightTexture>(soleil)
        .expect("texture posée");
    assert_eq!(texture.image, image);
    assert!(!texture.tiled);
    let t = app
        .world()
        .get::<Transform>(soleil)
        .expect("transformation du soleil");
    assert_eq!(t.scale, Vec3::splat(ReglagesOmbreNuages::default().demi_taille));
    // Coupée : la texture est retirée.
    app.world_mut().resource_mut::<ReglagesOmbreNuages>().active = false;
    app.update();
    assert!(app.world().get::<DirectionalLightTexture>(soleil).is_none());
}

#[test]
fn nuages_dans_le_ciel_par_defaut() {
    use mcf_meteo::NuagesVolumetriques;
    use mcf_meteo::nuages::TAILLE_CIEL;
    // Actif par défaut, et une face entière en groupes de 8 × 8.
    assert!(NuagesVolumetriques::default().ciel);
    assert_eq!(TAILLE_CIEL % 8, 0);
}

#[test]
fn msaa_garde_sur_la_camera_des_nuages() {
    use bevy::render::view::Msaa;
    use mcf_meteo::NuagesVolumetriques;
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
    ))
    .init_asset::<bevy::shader::Shader>()
    .add_plugins((mcf_meteo::McfMeteoPlugin, mcf_meteo::McfNuagesPlugin));
    let camera = app
        .world_mut()
        .spawn((Camera3d::default(), Msaa::Sample4, NuagesVolumetriques::default()))
        .id();
    app.update();
    // Le MSAA de la caméra n'est plus coupé ; la profondeur devient lisible par la marche.
    assert_eq!(app.world().get::<Msaa>(camera), Some(&Msaa::Sample4));
    let usages = bevy::render::render_resource::TextureUsages::from(
        app.world()
            .get::<Camera3d>(camera)
            .expect("caméra")
            .depth_texture_usages,
    );
    assert!(usages.contains(bevy::render::render_resource::TextureUsages::TEXTURE_BINDING));
}

/// C-2026-12-16-R3 : la direction d'un rayon des nuages se calcule dans le repère de la vue, jamais par
/// `world_from_clip` moins la position de la caméra. Le point du plan proche est à 0,1 m de la caméra : à 11 km de
/// l'origine du monde, un `f32` n'a plus la précision pour cette différence (nuages en pavés qui tremblaient dès que
/// la caméra bougeait). Mêmes formules que `direction_monde` de `nuages_marche.wesl` et de
/// `nuages_reconstruction.wesl`, comparées à une référence en `f64`.
#[test]
fn direction_des_rayons_precise_loin_de_l_origine() {
    use bevy::math::{DMat4, DQuat, DVec4};
    use std::f64::consts::FRAC_PI_4;

    // Garde sur les shaders eux-mêmes : plus aucun passage par la matrice monde ← clip.
    for (nom, source) in [
        ("nuages_marche.wesl", include_str!("../src/nuages_marche.wesl")),
        (
            "nuages_reconstruction.wesl",
            include_str!("../src/nuages_reconstruction.wesl"),
        ),
    ] {
        assert!(
            !source.contains("view.world_from_clip"),
            "{nom} : direction à calculer dans le repère de la vue (`direction_monde`)"
        );
        assert!(source.contains("fn direction_monde"), "{nom}");
    }

    // Caméra du jeu à l'endroit des captures : 11 km de l'origine, plan proche 0,1 m, focale par défaut, cible des
    // nuages en demi résolution.
    let position = Vec3::new(-11_110.0, 30.0, 8_349.0);
    let (lacet, tangage) = (20.0_f32.to_radians(), 12.0_f32.to_radians());
    let (largeur, hauteur) = (808.0_f32, 470.0_f32);
    let rotation = Quat::from_euler(EulerRot::YXZ, lacet, tangage, 0.0);
    let clip_from_view =
        Mat4::perspective_infinite_reverse_rh(std::f32::consts::FRAC_PI_4, largeur / hauteur, 0.1);
    let world_from_view = Mat4::from_rotation_translation(rotation, position);
    let view_from_clip = clip_from_view.inverse();
    let world_from_clip = world_from_view * view_from_clip;

    let rotation_f64 = DQuat::from_euler(EulerRot::YXZ, f64::from(lacet), f64::from(tangage), 0.0);
    let view_from_clip_f64 =
        DMat4::perspective_infinite_reverse_rh(FRAC_PI_4, f64::from(largeur) / f64::from(hauteur), 0.1)
            .inverse();
    let angle_pixel = FRAC_PI_4 / f64::from(hauteur);

    let (mut pire_ancien, mut pire_nouveau) = (0.0_f64, 0.0_f64);
    for x in (0..808).step_by(7) {
        for y in (0..470).step_by(11) {
            let ndc = Vec2::new(
                (x as f32 + 0.5) / largeur * 2.0 - 1.0,
                1.0 - (y as f32 + 0.5) / hauteur * 2.0,
            );
            let clip = Vec4::new(ndc.x, ndc.y, 1.0, 1.0);
            // Ancien calcul : point du plan proche dans le monde, moins la position de la caméra.
            let monde = world_from_clip * clip;
            let ancien = (monde.truncate() / monde.w - position).normalize();
            // Calcul des shaders : direction dans la vue, tournée par la rotation seule.
            let vue = view_from_clip * clip;
            let nouveau =
                (Mat3::from_mat4(world_from_view) * (vue.truncate() / vue.w).normalize()).normalize();

            let vue_f64 = view_from_clip_f64 * DVec4::new(f64::from(ndc.x), f64::from(ndc.y), 1.0, 1.0);
            let reference = (rotation_f64 * (vue_f64.truncate() / vue_f64.w)).normalize();
            pire_ancien = pire_ancien.max(reference.angle_between(ancien.as_dvec3()) / angle_pixel);
            pire_nouveau = pire_nouveau.max(reference.angle_between(nouveau.as_dvec3()) / angle_pixel);
        }
    }
    assert!(
        pire_nouveau < 0.01,
        "direction dans le repère de la vue : {pire_nouveau} pixel d'écart au pire"
    );
    // Le défaut corrigé, pour mémoire : plus d'un pixel d'écart avec l'ancien calcul à cet endroit de la carte.
    assert!(
        pire_ancien > 1.0,
        "ancien calcul : {pire_ancien} pixel d'écart au pire (attendu : plusieurs pixels)"
    );
}

#[test]
fn lueur_de_la_ville_bornee() {
    let etat = PresetMeteo::Nuageux.etat();
    let mut p = calculer_params(&etat, &ReglagesNuages::default(), &DeriveNuages::default(), None);
    // Sans lueur : rien.
    assert_eq!(p.lueur_nb, 0);
    assert_eq!(p.lueur_couleur, Vec3::ZERO);
    let zone = |x: f32, rayon: f32, force: f32| ZoneLueurNuages {
        centre: Vec2::new(x, 0.0),
        rayon,
        force,
    };
    let mut zones = vec![
        zone(f32::NAN, 300.0, 1.0),
        zone(0.0, 1e9, 7.0),
        zone(10.0, 300.0, 0.0),
    ];
    zones.extend((0..20).map(|i| zone(i as f32 * 100.0, 400.0, 0.5)));
    let lueur = LueurVilleNuages {
        couleur: Vec3::new(1.0, 0.42, 0.12) * 0.5,
        zones,
    };
    appliquer_lueur(&mut p, &lueur, 0.08);
    // NaN et force nulle ignorés ; 8 zones au plus ; rayon et force bornés.
    assert_eq!(p.lueur_nb as usize, LUEUR_ZONES_MAX);
    assert_eq!(p.lueur_zones[0], Vec4::new(0.0, 0.0, 5000.0, 1.0));
    assert_eq!(p.lueur_zones[1], Vec4::new(0.0, 0.0, 400.0, 0.5));
    assert!((p.lueur_couleur.x - 0.04).abs() < 1e-6);
    // Luminance folle ou ville éteinte : rien.
    appliquer_lueur(&mut p, &lueur, f32::INFINITY);
    assert_eq!((p.lueur_nb, p.lueur_couleur), (0, Vec3::ZERO));
    let eteinte = LueurVilleNuages {
        couleur: Vec3::ZERO,
        ..lueur
    };
    appliquer_lueur(&mut p, &eteinte, 0.08);
    assert_eq!(p.lueur_nb, 0);
}
