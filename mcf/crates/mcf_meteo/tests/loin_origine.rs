//! Précision du rendu loin de l'origine du monde (C-2026-12-16-R4).
//!
//! La carte du jeu est à 8-16 km de l'origine. À cette distance, un `f32` a un pas de 1 mm : toute position monde
//! multipliée par `clip_from_world` (termes de plusieurs dizaines de milliers) donne un point d'écran qui saute d'une
//! image à l'autre quand la caméra tourne. Les shaders de particules de `mcf_meteo` projettent donc la différence
//! « point − caméra » (exacte entre deux `f32` voisins), tournée par la rotation de la vue seule
//! (`vue_depuis_relatif`). Ces tests gardent ce choix et mesurent le gain, sans GPU.
// `perspective_infinite_reverse_rh` (glam, déprécié) : même matrice que la caméra de Bevy, gardée pour la référence f64.
#![allow(deprecated)]

use bevy::math::{DMat3, DVec3};
use bevy::prelude::*;

/// Les shaders de particules de `mcf_meteo` ne projettent plus une position monde par `clip_from_world`.
#[test]
fn particules_projetees_relativement_a_la_camera() {
    for (nom, source) in [
        ("precipitations.wesl", include_str!("../src/precipitations.wesl")),
        ("eclaboussures.wesl", include_str!("../src/eclaboussures.wesl")),
        ("embruns.wesl", include_str!("../src/embruns.wesl")),
    ] {
        // Lignes de code seulement : le commentaire de `vue_depuis_relatif` cite la forme interdite.
        let code = source
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !code.contains("view.clip_from_world *"),
            "{nom} : projeter la position relative à la caméra (`vue_depuis_relatif`), pas une position monde"
        );
        assert!(source.contains("fn vue_depuis_relatif"), "{nom}");
    }
}

/// Écart d'écran (pixels) entre deux images successives pour des points fixes à 3 m de la caméra, quand la caméra
/// tourne sur place de 0,2° par image à l'endroit des captures du jeu (11 km de l'origine).
///
/// - chaîne de Bevy : `clip_from_world × position monde`, tout en `f32` ;
/// - chaîne des shaders de particules : `clip_from_view × (rotation de la vue × (point − caméra))`, en `f32` ;
/// - référence : le même calcul en `f64`, à partir des mêmes entrées `f32`.
///
/// L'erreur de chaque chaîne est l'écart à la référence ; le « saut » est le changement de cette erreur d'une image à
/// la suivante (ce que l'œil voit comme un tremblement).
#[test]
fn projection_relative_a_la_camera_precise_loin_de_l_origine() {
    let (largeur, hauteur) = (1602.0_f32, 899.0_f32);
    let clip_from_view =
        Mat4::perspective_infinite_reverse_rh(std::f32::consts::FRAC_PI_4, largeur / hauteur, 0.1);
    let focale = 1.0 / (std::f64::consts::FRAC_PI_8).tan();
    let aspect = f64::from(largeur) / f64::from(hauteur);

    let position = Vec3::new(-11_110.3, 31.7, 8_349.2);
    let (lacet, tangage) = (20.0_f32.to_radians(), (-8.0_f32).to_radians());

    // Grille de points fixes à 3 m devant la caméra de départ (positions monde en `f32`, comme dans le moteur).
    let depart = Quat::from_euler(EulerRot::YXZ, lacet, tangage, 0.0);
    let mut points = Vec::new();
    for a in -4..=4 {
        for b in -2..=2 {
            points.push(position + depart * Vec3::new(a as f32 * 0.24, b as f32 * 0.24, -3.0));
        }
    }

    let ecran = |x: f64, y: f64| DVec3::new(x * f64::from(largeur) / 2.0, y * f64::from(hauteur) / 2.0, 0.0);
    let mut precedent: Vec<Option<(DVec3, DVec3)>> = vec![None; points.len()];
    let (mut saut_bevy, mut saut_relatif, mut pire_relatif, mut mesures) = (0.0_f64, 0.0_f64, 0.0_f64, 0u32);
    for image in 0..60 {
        let rotation = Quat::from_euler(
            EulerRot::YXZ,
            lacet + (0.2_f32 * image as f32).to_radians(),
            tangage,
            0.0,
        );
        let world_from_view = Mat4::from_rotation_translation(rotation, position);
        // Mêmes opérations que `prepare_view_uniforms` de Bevy.
        let view_from_world = world_from_view.inverse();
        let clip_from_world = clip_from_view * view_from_world;
        let rotation_vue = Mat3::from_mat4(view_from_world);
        let rotation_vue_f64 = DMat3::from_quat(rotation.as_dquat().normalize()).transpose();

        for (i, point) in points.iter().enumerate() {
            let vue = rotation_vue_f64 * (point.as_dvec3() - position.as_dvec3());
            let reference = ecran(focale / aspect * vue.x / -vue.z, focale * vue.y / -vue.z);
            if vue.z > -0.2
                || reference.x.abs() > f64::from(largeur) / 2.0
                || reference.y.abs() > f64::from(hauteur) / 2.0
            {
                precedent[i] = None;
                continue;
            }
            // Chaîne de Bevy.
            let clip = clip_from_world * point.extend(1.0);
            let erreur_bevy = ecran(f64::from(clip.x / clip.w), f64::from(clip.y / clip.w)) - reference;
            // Chaîne des shaders de particules.
            let clip = clip_from_view * (rotation_vue * (*point - position)).extend(1.0);
            let erreur_relatif = ecran(f64::from(clip.x / clip.w), f64::from(clip.y / clip.w)) - reference;

            pire_relatif = pire_relatif.max(erreur_relatif.length());
            if let Some((bevy_avant, relatif_avant)) = precedent[i] {
                saut_bevy += (erreur_bevy - bevy_avant).length();
                saut_relatif += (erreur_relatif - relatif_avant).length();
                mesures += 1;
            }
            precedent[i] = Some((erreur_bevy, erreur_relatif));
        }
    }
    assert!(mesures > 500, "trop peu de points à l'écran : {mesures}");
    let (saut_bevy, saut_relatif) = (saut_bevy / f64::from(mesures), saut_relatif / f64::from(mesures));

    assert!(
        pire_relatif < 0.02 && saut_relatif < 0.01,
        "projection relative à la caméra : erreur {pire_relatif} px au pire, saut moyen {saut_relatif} px"
    );
    // Le défaut, pour mémoire : la simulation de la consigne donne 0,45 px de saut moyen à 3 m (1,4 px à 1 m).
    assert!(
        saut_bevy > 0.1,
        "chaîne `clip_from_world` : saut moyen {saut_bevy} px (attendu : quelques dixièmes de pixel)"
    );
}
