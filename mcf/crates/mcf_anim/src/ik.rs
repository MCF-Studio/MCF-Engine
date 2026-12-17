//! Solveur IK à deux os, analytique, sans Bevy ECS (fonction pure, testable seule).
//!
//! Chaîne : racine → milieu → bout (bras → avant-bras → main, cuisse → jambe → pied). Le milieu est un enfant
//! direct de la racine, le bout un enfant direct du milieu. Toutes les entrées sont dans un **repère commun**
//! (en pratique : un ancêtre du squelette). Échelles : uniformes seulement (une échelle non uniforme entre le
//! repère et la chaîne fausse les rotations).
//!
//! Méthode : position du coude par la loi des cosinus, dans le plan qui contient la cible et le pôle. La racine
//! tourne pour amener à la fois l'os et le plan de pliage à leur nouvelle place (rotation « deux vecteurs ») :
//! le milieu plie donc autour de son axe de charnière d'origine, comme un coude ou un genou réel.

use bevy::math::{Mat3, Quat, Vec3};

/// Seuil sous lequel une longueur ou un vecteur est considéré nul (mètres).
const EPS: f32 = 1e-6;

/// Pose d'un os dans le repère commun.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseOs {
    /// Position de l'origine de l'os.
    pub position: Vec3,
    /// Rotation de l'os.
    pub rotation: Quat,
}

/// Entrées du solveur.
#[derive(Clone, Copy, Debug)]
pub struct EntreeIk {
    /// Rotation du parent de la racine, dans le repère commun (sert à rendre la rotation locale de la racine).
    pub rotation_parent: Quat,
    /// Racine de la chaîne (bras, cuisse).
    pub racine: PoseOs,
    /// Os du milieu (avant-bras, jambe).
    pub milieu: PoseOs,
    /// Bout de la chaîne (main, pied).
    pub bout: PoseOs,
    /// Position voulue pour le bout.
    pub cible: Vec3,
    /// Rotation voulue pour le bout (`None` : le bout garde sa rotation locale de l'animation).
    pub rotation_cible: Option<Quat>,
    /// Direction vers laquelle le milieu (coude, genou) doit plier, dans le repère commun. Seule sa partie
    /// perpendiculaire à l'axe racine → cible compte. Nulle ou parallèle : le plan de l'animation est gardé.
    pub pole: Vec3,
    /// Poids 0..1 : 0 = pose de l'animation, 1 = IK complète. Hors bornes : ramené dans 0..1 (NaN = 0).
    pub poids: f32,
}

/// Sortie du solveur : nouvelles rotations **locales** (par rapport au parent de chaque os).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SortieIk {
    /// Rotation locale de la racine.
    pub racine: Quat,
    /// Rotation locale du milieu.
    pub milieu: Quat,
    /// Rotation locale du bout.
    pub bout: Quat,
}

/// Résout la chaîne à deux os. Jamais de NaN si les entrées sont finies ; cible hors de portée = chaîne tendue
/// vers la cible. Les longueurs des os ne changent pas (seules des rotations sont rendues).
pub fn resoudre_deux_os(e: &EntreeIk) -> SortieIk {
    let ancien = locales(
        e.rotation_parent,
        e.racine.rotation,
        e.milieu.rotation,
        e.bout.rotation,
    );
    let poids = if e.poids.is_nan() {
        0.0
    } else {
        e.poids.clamp(0.0, 1.0)
    };
    if poids <= 0.0 {
        return ancien;
    }

    let a = e.racine.position;
    let b = e.milieu.position;
    let c = e.bout.position;
    let l_ab = (b - a).length();
    let l_bc = (c - b).length();
    if l_ab < EPS || l_bc < EPS || !e.cible.is_finite() {
        return ancien;
    }

    // Direction racine → cible (cible confondue avec la racine : direction actuelle du bout).
    let vers_cible = e.cible - a;
    let dir = vers_cible
        .try_normalize()
        .or_else(|| (c - a).try_normalize())
        .or_else(|| (b - a).try_normalize())
        .unwrap_or(Vec3::NEG_Y);

    // Distance utile bornée : ni plus que la chaîne tendue, ni moins que l'écart des deux longueurs.
    let l_max = (l_ab + l_bc) * (1.0 - 1e-6);
    let l_min = ((l_ab - l_bc).abs() * (1.0 + 1e-6)).max(EPS);
    let l_at = vers_cible.length().clamp(l_min.min(l_max), l_max);

    // Direction du pliage : pôle, sinon coude actuel, sinon une perpendiculaire quelconque.
    let perp = |v: Vec3| (v - dir * v.dot(dir)).try_normalize();
    let pli = perp(e.pole)
        .or_else(|| perp(b - a))
        .unwrap_or_else(|| dir.any_orthonormal_vector());

    // Loi des cosinus : angle à la racine entre (racine → cible) et (racine → milieu).
    let cos_a = ((l_ab * l_ab + l_at * l_at - l_bc * l_bc) / (2.0 * l_ab * l_at)).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();
    let b_nv = a + (dir * cos_a + pli * sin_a) * l_ab;
    let c_nv = a + dir * l_at;

    // Racine : amène l'os ET le plan de pliage (normale) à leur nouvelle place.
    let n_ancien = (b - a).cross(c - b);
    let n_nouveau = (b_nv - a).cross(c_nv - b_nv);
    let rot_a = rotation_deux_vecteurs(b - a, n_ancien, b_nv - a, n_nouveau);

    // Milieu : après la rotation de la racine, le bout est en `c1` ; on le plie vers `c_nv`.
    let c1 = a + rot_a * (c - a);
    let rot_b = Quat::from_rotation_arc(norm_ou(c1 - b_nv, dir), norm_ou(c_nv - b_nv, dir));

    let g_racine = (rot_a * e.racine.rotation).normalize();
    let g_milieu = (rot_b * rot_a * e.milieu.rotation).normalize();
    let g_bout = match e.rotation_cible {
        Some(r) if r.is_finite() => r.normalize(),
        _ => (rot_b * rot_a * e.bout.rotation).normalize(),
    };
    let nouveau = locales(e.rotation_parent, g_racine, g_milieu, g_bout);

    if poids >= 1.0 {
        return nouveau;
    }
    SortieIk {
        racine: ancien.racine.slerp(nouveau.racine, poids),
        milieu: ancien.milieu.slerp(nouveau.milieu, poids),
        bout: ancien.bout.slerp(nouveau.bout, poids),
    }
}

/// Rotations locales depuis les rotations dans le repère commun.
fn locales(parent: Quat, racine: Quat, milieu: Quat, bout: Quat) -> SortieIk {
    SortieIk {
        racine: (parent.inverse() * racine).normalize(),
        milieu: (racine.inverse() * milieu).normalize(),
        bout: (milieu.inverse() * bout).normalize(),
    }
}

fn norm_ou(v: Vec3, repli: Vec3) -> Vec3 {
    v.try_normalize().unwrap_or(repli)
}

/// Rotation qui envoie `u0` sur `u1` et, autour de cet axe, la normale `n0` sur `n1`. Normales nulles (chaîne
/// tendue) : rotation d'arc la plus courte de `u0` vers `u1`.
fn rotation_deux_vecteurs(u0: Vec3, n0: Vec3, u1: Vec3, n1: Vec3) -> Quat {
    let (Some(u0), Some(u1)) = (u0.try_normalize(), u1.try_normalize()) else {
        return Quat::IDENTITY;
    };
    let w0 = (n0 - u0 * n0.dot(u0)).try_normalize();
    let w1 = (n1 - u1 * n1.dot(u1)).try_normalize();
    match (w0, w1) {
        (Some(w0), Some(w1)) => {
            // Bases orthonormées directes (u, w × u, w).
            let m0 = Mat3::from_cols(u0, w0.cross(u0), w0);
            let m1 = Mat3::from_cols(u1, w1.cross(u1), w1);
            Quat::from_mat3(&(m1 * m0.transpose())).normalize()
        }
        _ => Quat::from_rotation_arc(u0, u1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bras horizontal le long de +X, coude plié vers -Z (avant). Os orientés « identité » pour simplifier.
    fn bras() -> EntreeIk {
        EntreeIk {
            rotation_parent: Quat::IDENTITY,
            racine: PoseOs {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
            },
            milieu: PoseOs {
                position: Vec3::new(0.3, 0.0, -0.05),
                rotation: Quat::IDENTITY,
            },
            bout: PoseOs {
                position: Vec3::new(0.55, 0.0, 0.0),
                rotation: Quat::IDENTITY,
            },
            cible: Vec3::new(0.3, -0.2, 0.1),
            rotation_cible: None,
            pole: Vec3::new(0.0, 0.0, 1.0),
            poids: 1.0,
        }
    }

    /// Recompose les positions depuis les rotations locales rendues (cinématique directe), comme le ferait la
    /// propagation des transforms : décalages locaux constants, rotations nouvelles.
    fn fk(e: &EntreeIk, s: &SortieIk) -> (Vec3, Vec3, Quat) {
        // Décalages locaux d'origine (dans le repère du parent).
        let off_b = e.racine.rotation.inverse() * (e.milieu.position - e.racine.position);
        let off_c = e.milieu.rotation.inverse() * (e.bout.position - e.milieu.position);
        let g_a = e.rotation_parent * s.racine;
        let g_b = g_a * s.milieu;
        let g_c = g_b * s.bout;
        let b = e.racine.position + g_a * off_b;
        let c = b + g_b * off_c;
        (b, c, g_c)
    }

    #[test]
    fn cible_atteinte_sous_un_mm() {
        let mut e = bras();
        // Os tournés de façon quelconque : le résultat ne doit pas dépendre des axes propres des os.
        e.rotation_parent = Quat::from_euler(bevy::math::EulerRot::XYZ, 0.3, -0.7, 0.2);
        e.racine.rotation = Quat::from_euler(bevy::math::EulerRot::XYZ, 0.1, 0.4, -0.9);
        e.milieu.rotation = Quat::from_euler(bevy::math::EulerRot::XYZ, 1.1, 0.2, 0.3);
        e.bout.rotation = Quat::from_euler(bevy::math::EulerRot::XYZ, -0.5, 0.8, 0.0);
        for cible in [
            Vec3::new(0.3, -0.2, 0.1),
            Vec3::new(-0.1, 0.4, 0.2),
            Vec3::new(0.0, 0.0, -0.45),
        ] {
            e.cible = cible;
            let s = resoudre_deux_os(&e);
            let (b, c, _) = fk(&e, &s);
            assert!((c - cible).length() < 1e-3, "écart {} m", (c - cible).length());
            // Longueurs conservées.
            assert!(
                ((b - e.racine.position).length() - (e.milieu.position - e.racine.position).length()).abs()
                    < 1e-5
            );
            assert!(((c - b).length() - (e.bout.position - e.milieu.position).length()).abs() < 1e-5);
        }
    }

    #[test]
    fn hors_de_portee_bras_tendu_sans_nan() {
        let mut e = bras();
        e.cible = Vec3::new(0.0, -3.0, 2.0);
        let s = resoudre_deux_os(&e);
        assert!(s.racine.is_finite() && s.milieu.is_finite() && s.bout.is_finite());
        let (b, c, _) = fk(&e, &s);
        let dir = e.cible.normalize();
        let l = (e.milieu.position).length() + (e.bout.position - e.milieu.position).length();
        assert!((c - dir * l).length() < 1e-3, "bout {c:?}");
        // Bras tendu : le coude est sur le segment racine → bout.
        assert!(b.normalize().dot(dir) > 0.9999);
    }

    #[test]
    fn cas_degeneres_sans_nan() {
        let mut e = bras();
        for cible in [Vec3::ZERO, Vec3::new(1e-9, 0.0, 0.0), Vec3::new(0.0, 1e6, 0.0)] {
            for pole in [Vec3::ZERO, cible, Vec3::Y] {
                e.cible = cible;
                e.pole = pole;
                let s = resoudre_deux_os(&e);
                assert!(
                    s.racine.is_finite() && s.milieu.is_finite() && s.bout.is_finite(),
                    "{cible:?} {pole:?}"
                );
            }
        }
        // Bras tout droit au départ (aucun plan de pliage dans l'animation).
        let mut e = bras();
        e.milieu.position = Vec3::new(0.3, 0.0, 0.0);
        e.pole = Vec3::ZERO;
        e.cible = Vec3::new(0.2, 0.2, 0.0);
        let s = resoudre_deux_os(&e);
        let (_, c, _) = fk(&e, &s);
        assert!((c - e.cible).length() < 1e-3);
        // Cible non finie : pose inchangée.
        e.cible = Vec3::NAN;
        let s = resoudre_deux_os(&e);
        assert!(s.racine.is_finite());
    }

    #[test]
    fn pole_respecte() {
        for pole in [Vec3::Z, Vec3::NEG_Z, Vec3::Y, Vec3::new(0.0, -1.0, 1.0)] {
            let mut e = bras();
            e.pole = pole;
            let s = resoudre_deux_os(&e);
            let (b, c, _) = fk(&e, &s);
            assert!((c - e.cible).length() < 1e-3);
            let dir = e.cible.normalize();
            let p = (pole - dir * pole.dot(dir)).normalize();
            let coude = b - dir * b.dot(dir);
            assert!(coude.dot(p) > 0.0, "pôle {pole:?} : coude {b:?} du mauvais côté");
            assert!(coude.normalize().dot(p) > 0.999, "coude hors du plan du pôle");
        }
    }

    #[test]
    fn poids_zero_pose_inchangee() {
        let mut e = bras();
        e.racine.rotation = Quat::from_rotation_y(0.4);
        e.milieu.rotation = Quat::from_rotation_x(0.2);
        let ancien = locales(
            e.rotation_parent,
            e.racine.rotation,
            e.milieu.rotation,
            e.bout.rotation,
        );
        e.poids = 0.0;
        assert_eq!(resoudre_deux_os(&e), ancien);
        e.poids = f32::NAN;
        assert_eq!(resoudre_deux_os(&e), ancien);
        // Poids intermédiaire : entre les deux.
        e.poids = 0.5;
        let s = resoudre_deux_os(&e);
        e.poids = 1.0;
        let plein = resoudre_deux_os(&e);
        assert!(s.racine.angle_between(ancien.racine) > 1e-3);
        assert!(s.racine.angle_between(plein.racine) > 1e-3);
    }

    #[test]
    fn orientation_du_bout() {
        let mut e = bras();
        let voulue = Quat::from_euler(bevy::math::EulerRot::YXZ, 1.0, 0.3, -0.2);
        e.rotation_cible = Some(voulue);
        let s = resoudre_deux_os(&e);
        let (_, _, g_c) = fk(&e, &s);
        assert!(g_c.angle_between(voulue) < 1e-3);
    }

    #[test]
    fn charniere_du_milieu_conservee() {
        // Le milieu ne tourne qu'autour de son axe de charnière d'origine (normale du plan de pliage).
        let mut e = bras();
        e.cible = Vec3::new(0.1, -0.3, -0.2);
        e.pole = Vec3::new(0.0, 0.3, -1.0);
        let s = resoudre_deux_os(&e);
        let ancien = locales(
            e.rotation_parent,
            e.racine.rotation,
            e.milieu.rotation,
            e.bout.rotation,
        );
        let delta = ancien.milieu.inverse() * s.milieu;
        let (axe, angle) = delta.to_axis_angle();
        // Axe de charnière d'origine, dans le repère local du milieu.
        let n = e.milieu.rotation.inverse()
            * (e.milieu.position - e.racine.position)
                .cross(e.bout.position - e.milieu.position)
                .normalize();
        if angle > 1e-4 {
            assert!(axe.dot(n).abs() > 0.999, "axe {axe:?} ≠ charnière {n:?}");
        }
    }
}
