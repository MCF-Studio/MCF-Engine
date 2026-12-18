//! Normales « sphériques » du feuillage (consigne C-2026-12-15-N3, décision de Boss après la mesure N3) : la normale
//! de chaque sommet d'une carte de feuilles est mélangée avec la direction qui part du centre de la couronne. La
//! couronne s'éclaire alors comme un volume (côté soleil clair, côté opposé et dessous plus sombres) au lieu d'une
//! suite de cartes plates mal orientées. C'est la méthode standard des arbres en cartes. Les ombres de la canopée
//! restent (pas de lumière ajoutée).
//!
//! Calcul fait UNE fois, à l'aplatissement d'un modèle : les entités proches et les lots reçoivent le même maillage,
//! donc le même éclairage. Le matériau du feuillage doit alors être sans retournement de la normale sur la face
//! arrière (`double_sided = false`, `cull_mode = None`) : sinon une carte vue de dos aurait sa normale vers le centre.

use bevy::math::{Affine3A, Vec3};

/// Part de la direction sphérique dans la normale finale (Boss : ~70 %).
pub const PART_SPHERIQUE: f32 = 0.7;

/// Hauteur (m) sous laquelle un feuillage est traité comme de l'herbe : centre placé une hauteur sous la base,
/// normales surtout vers le haut (un brin d'herbe éclairé de côté serait trop sombre au sol).
pub const HAUTEUR_HERBE_M: f32 = 1.0;

/// Centre de la couronne : centre de la boîte des points (repère du modèle). Feuillage bas (herbe) : centre à une
/// hauteur sous la base de la boîte. `None` : aucun point fini.
pub fn centre_couronne(points: impl IntoIterator<Item = Vec3>) -> Option<Vec3> {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for p in points.into_iter().filter(|p| p.is_finite()) {
        min = min.min(p);
        max = max.max(p);
    }
    if !min.is_finite() || !max.is_finite() {
        return None;
    }
    let mut c = (min + max) * 0.5;
    let h = max.y - min.y;
    if h < HAUTEUR_HERBE_M {
        c.y = min.y - h.max(0.1);
    }
    Some(c)
}

/// Remplace les normales (repère du maillage) par le mélange normale / direction sphérique. `local` : pose du
/// maillage dans le repère du modèle ; `centre` : centre de la couronne dans ce repère ; `part` : part sphérique.
/// Les tableaux doivent avoir la même longueur (sinon rien ne change). Un sommet au centre garde sa normale.
pub fn normales_spheriques(
    positions: &[[f32; 3]],
    normales: &mut [[f32; 3]],
    local: Affine3A,
    centre: Vec3,
    part: f32,
) {
    if positions.len() != normales.len() {
        return;
    }
    let part = part.clamp(0.0, 1.0);
    // Une direction `d` du modèle vue comme normale du maillage : n = Mᵀ d (les normales du maillage passent au
    // modèle par l'inverse transposée de M).
    let mt = local.matrix3.transpose();
    for (p, n) in positions.iter().zip(normales.iter_mut()) {
        let dans_modele = local.transform_point3(Vec3::from(*p));
        let Some(d) = (dans_modele - centre).try_normalize() else {
            continue;
        };
        let Some(d) = (mt * d).try_normalize() else {
            continue;
        };
        let origine = Vec3::from(*n).try_normalize().unwrap_or(d);
        if let Some(m) = origine.lerp(d, part).try_normalize() {
            *n = m.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::{Quat, Vec3A};

    #[test]
    fn centre_de_la_boite_et_herbe() {
        let arbre = [Vec3::new(-2.0, 3.0, -2.0), Vec3::new(2.0, 9.0, 2.0)];
        assert_eq!(centre_couronne(arbre), Some(Vec3::new(0.0, 6.0, 0.0)));
        let herbe = [Vec3::new(-0.2, 0.0, -0.2), Vec3::new(0.2, 0.4, 0.2)];
        let c = centre_couronne(herbe).expect("herbe");
        assert!(c.y < 0.0, "herbe : centre sous la base ({c})");
        assert_eq!(centre_couronne([Vec3::NAN]), None);
        assert_eq!(centre_couronne(Vec::<Vec3>::new()), None);
    }

    #[test]
    fn normale_vers_l_exterieur_meme_si_la_carte_regarde_dedans() {
        // Sommet au sommet de la couronne, carte dont la normale pointe vers le bas (vers le centre).
        let pos = [[0.0, 2.0, 0.0]];
        let mut n = [[0.0, -1.0, 0.0]];
        normales_spheriques(&pos, &mut n, Affine3A::IDENTITY, Vec3::ZERO, PART_SPHERIQUE);
        assert!(n[0][1] > 0.9, "normale vers le haut : {:?}", n[0]);
        let l = Vec3::from(n[0]).length();
        assert!((l - 1.0).abs() < 1e-5);
    }

    #[test]
    fn melange_a_70_pour_cent() {
        let pos = [[1.0, 0.0, 0.0]];
        let mut n = [[0.0, 1.0, 0.0]];
        normales_spheriques(&pos, &mut n, Affine3A::IDENTITY, Vec3::ZERO, 0.7);
        let attendu = Vec3::new(0.7, 0.3, 0.0).normalize();
        assert!(Vec3::from(n[0]).abs_diff_eq(attendu, 1e-5), "{:?}", n[0]);
    }

    #[test]
    fn pose_du_maillage_prise_en_compte() {
        // Maillage tourné de 90° autour de Y et posé à x = 5 : son point (0, 0, 1) est en (6, 0, 0) dans le modèle.
        let local = Affine3A::from_rotation_translation(
            Quat::from_rotation_y(core::f32::consts::FRAC_PI_2),
            Vec3::new(5.0, 0.0, 0.0),
        );
        let pos = [[0.0, 0.0, 1.0]];
        let mut n = [[0.0, 0.0, 1.0]];
        normales_spheriques(&pos, &mut n, local, Vec3::ZERO, 1.0);
        // Normale du maillage repassée au modèle : direction +X (depuis le centre du modèle).
        let dans_modele = local.matrix3 * Vec3A::from(Vec3::from(n[0]));
        assert!(
            Vec3::from(dans_modele).abs_diff_eq(Vec3::X, 1e-5),
            "{dans_modele}"
        );
    }

    #[test]
    fn longueurs_differentes_rien_ne_change() {
        let mut n = [[0.0, 1.0, 0.0]];
        normales_spheriques(&[], &mut n, Affine3A::IDENTITY, Vec3::ZERO, 0.7);
        assert_eq!(n[0], [0.0, 1.0, 0.0]);
    }
}
