//! Tests de la carte des abris (pas de pluie sous les toits).
#![cfg(feature = "rendu")]

use bevy::camera::primitives::Aabb;
use bevy::prelude::*;
use mcf_meteo::abris::{GrilleAbris, SANS_ABRI, boite_monde};

#[test]
fn grille_vide_sans_abri() {
    let g = GrilleAbris::nouvelle(16, 1.0);
    assert_eq!(g.hauteur(3.0, 3.0), SANS_ABRI);
}

#[test]
fn toit_rasterise_avec_la_plus_haute_hauteur() {
    let mut g = GrilleAbris::nouvelle(32, 1.0);
    let origine = g.origine_pour(Vec2::ZERO);
    assert_eq!(origine, Vec2::splat(-16.0));
    g.remplir(
        origine,
        [
            (Vec3::new(-2.0, 0.0, -2.0), Vec3::new(2.0, 3.0, 2.0)),
            // Un second toit plus haut qui chevauche le premier.
            (Vec3::new(1.0, 4.0, 1.0), Vec3::new(3.0, 5.0, 3.0)),
        ],
    );
    assert_eq!(g.hauteur(0.0, 0.0), 3.0);
    assert_eq!(g.hauteur(1.5, 1.5), 5.0);
    assert_eq!(g.hauteur(10.0, 10.0), SANS_ABRI);
    // Hors de la grille.
    assert_eq!(g.hauteur(100.0, 0.0), SANS_ABRI);
}

#[test]
fn boites_non_finies_ignorees() {
    let mut g = GrilleAbris::nouvelle(8, 1.0);
    g.remplir(Vec2::ZERO, [(Vec3::splat(f32::NAN), Vec3::ONE)]);
    assert!(g.hauteurs.iter().all(|&h| h == SANS_ABRI));
}

#[test]
fn origine_alignee_sur_les_cases() {
    let g = GrilleAbris::nouvelle(128, 0.75);
    let a = g.origine_pour(Vec2::new(10.3, -7.9));
    let b = g.origine_pour(Vec2::new(10.4, -7.85));
    // Un petit déplacement dans la même case ne change pas l'origine (pas de reconstruction inutile).
    assert_eq!(a, b);
    assert!(((a.x / 0.75) - (a.x / 0.75).round()).abs() < 1e-4);
}

#[test]
fn boite_monde_tournee() {
    // Boîte 2 × 1 × 1 tournée de 90° autour de Y : elle devient 1 × 1 × 2.
    let aabb = Aabb::from_min_max(Vec3::new(-1.0, -0.5, -0.5), Vec3::new(1.0, 0.5, 0.5));
    let t = GlobalTransform::from(
        Transform::from_xyz(5.0, 2.0, 0.0).with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
    );
    let (min, max) = boite_monde(&aabb, &t);
    assert!(min.abs_diff_eq(Vec3::new(4.5, 1.5, -1.0), 1e-4), "{min}");
    assert!(max.abs_diff_eq(Vec3::new(5.5, 2.5, 1.0), 1e-4), "{max}");
}

#[test]
fn image_au_bon_format() {
    let mut g = GrilleAbris::nouvelle(64, 1.0);
    g.remplir(Vec2::new(-12.0, 37.0), []);
    let img = g.image();
    // 64 lignes de hauteurs + 1 ligne pour l'origine.
    assert_eq!((img.width(), img.height()), (64, 65));
    let data = img.data.as_ref().expect("données");
    assert_eq!(data.len(), 64 * 65 * 4);
    let f = |i: usize| f32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().expect("4 octets"));
    assert_eq!(
        (f(64 * 64), f(64 * 64 + 1)),
        (-12.0, 37.0),
        "origine dans la dernière ligne"
    );
}

/// L'uniforme ne porte pas l'origine : il ne change pas quand la caméra passe une case (C-2026-12-15-E3).
#[test]
fn uniforme_sans_origine() {
    let mut g = GrilleAbris::nouvelle(128, 0.75);
    let avant = g.uniforme();
    g.remplir(g.origine_pour(Vec2::new(500.0, -300.0)), []);
    assert_eq!(g.uniforme(), avant);
    assert_eq!(avant, Vec4::new(0.0, 0.0, 0.75, 128.0));
}

#[test]
fn materiau_mis_a_jour_seulement_si_changement_visible() {
    use mcf_meteo::SurfacesMeteo;
    use mcf_meteo::materiau_meteo::{UniformesSurface, appliquer};
    let mut u = UniformesSurface::default();
    let abris = Vec4::new(0.0, 0.0, 0.75, 128.0);
    let mut s = SurfacesMeteo {
        mouillage: 0.5,
        ..Default::default()
    };
    assert!(appliquer(&mut u, &s, 0.0, abris, Default::default(), Vec4::ZERO));
    s.mouillage += 0.001;
    assert!(
        !appliquer(&mut u, &s, 0.0, abris, Default::default(), Vec4::ZERO),
        "écart invisible : pas de renvoi au GPU"
    );
    s.mouillage += 0.01;
    assert!(appliquer(&mut u, &s, 0.0, abris, Default::default(), Vec4::ZERO));
    assert_eq!(u.mouillage, s.mouillage);
}

#[test]
fn rive_mouillee_renvoyee_au_gpu() {
    use mcf_meteo::SurfacesMeteo;
    use mcf_meteo::materiau_meteo::{RiveMouillee, UniformesSurface, appliquer};
    let mut u = UniformesSurface::default();
    let s = SurfacesMeteo::default();
    let abris = Vec4::new(0.0, 0.0, 1.0, 0.0);
    let mut rive = RiveMouillee {
        grille: Vec4::new(-256.0, -256.0, 512.0, 1.0),
        niveau: 0.0,
        hauteur: 0.4,
    };
    assert!(appliquer(&mut u, &s, 0.0, abris, rive, Vec4::ZERO));
    assert_eq!(u.rivage, rive.grille);
    // Moins d'un centimètre : rien à renvoyer.
    rive.hauteur += 0.005;
    assert!(!appliquer(&mut u, &s, 0.0, abris, rive, Vec4::ZERO));
    rive.hauteur += 0.05;
    assert!(appliquer(&mut u, &s, 0.0, abris, rive, Vec4::ZERO));
}

#[test]
fn neige_altitude_renvoyee_au_gpu() {
    use mcf_meteo::SurfacesMeteo;
    use mcf_meteo::materiau_meteo::{NeigeAltitudeRendu, ReglageNeigeAltitude, UniformesSurface, appliquer};
    let mut u = UniformesSurface::default();
    let s = SurfacesMeteo::default();
    let abris = Vec4::new(0.0, 0.0, 1.0, 0.0);
    assert_eq!(
        NeigeAltitudeRendu::default().uniforme(),
        Vec4::ZERO,
        "pas de réglage : neige coupée"
    );
    let mut reglage = ReglageNeigeAltitude {
        altitude_debut_m: 900.0,
        fondu_m: 150.0,
        pente_max: 1.2,
    };
    let neige = NeigeAltitudeRendu(Some(reglage)).uniforme();
    assert_eq!(neige, Vec4::new(900.0, 150.0, 1.2, 1.0));
    assert!(appliquer(&mut u, &s, 0.0, abris, Default::default(), neige));
    assert_eq!(u.neige_altitude, neige);
    assert!(!appliquer(&mut u, &s, 0.0, abris, Default::default(), neige));
    // Fondu nul : division par zéro dans le shader, donc neige coupée.
    reglage.fondu_m = 0.0;
    assert_eq!(NeigeAltitudeRendu(Some(reglage)).uniforme(), Vec4::ZERO);
    reglage.fondu_m = f32::NAN;
    assert_eq!(NeigeAltitudeRendu(Some(reglage)).uniforme(), Vec4::ZERO);
}
