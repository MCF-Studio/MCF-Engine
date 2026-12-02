//! Voiles : force du vent selon l'angle d'incidence (portance + traînée), réglage automatique de l'écoute, gonflement
//! et faseyement pour le rendu.
//!
//! Le modèle se veut **logique** plus que réaliste à la décimale : une voile bien bordée au vent de travers pousse
//! fort, vent arrière elle pousse par traînée, bout au vent (zone morte) elle fasèye et ne pousse plus. Les voiles
//! carrées tournent peu (vergues bloquées par les haubans) : elles remontent mal au vent, comme sur un vrai trois-mâts ;
//! les voiles longitudinales (focs, brigantines) remontent bien plus près.

use bevy::prelude::*;

/// Masse volumique de l'air (kg/m³).
pub const RHO_AIR: f32 = 1.225;

/// Type de voile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Reflect)]
pub enum TypeVoile {
    /// Voile carrée, sur vergue, en travers du navire : tourne de ±[`ROTATION_CARREE_DEG`] autour du mât.
    Carree,
    /// Voile longitudinale (foc, trinquette, brigantine) : dans l'axe, bordée d'un bord ou de l'autre jusqu'à
    /// ±[`ROTATION_LONGITUDINALE_DEG`].
    Longitudinale,
}

/// Rotation maximale d'une vergue (degrés, depuis le travers).
pub const ROTATION_CARREE_DEG: f32 = 45.0;
/// Ouverture maximale d'une voile longitudinale (degrés, depuis l'axe).
pub const ROTATION_LONGITUDINALE_DEG: f32 = 85.0;
/// En dessous de cette incidence (degrés), la voile fasèye.
pub const INCIDENCE_FASEYEMENT_DEG: f32 = 10.0;

/// Une voile du gréement.
#[derive(Debug, Clone, PartialEq, Reflect)]
pub struct Voile {
    /// Nom du nœud du modèle (pour le rendu).
    pub nom: String,
    /// Type.
    pub type_voile: TypeVoile,
    /// Centre de poussée (repère du navire).
    pub centre: Vec3,
    /// Axe de rotation (repère du navire, sur l'axe vertical) : mât pour une voile carrée, étai pour un foc.
    pub pivot: Vec3,
    /// Surface toutes voiles dehors (m²).
    pub surface_m2: f32,
    /// Réglage courant (degrés) : rotation de la vergue / ouverture de l'écoute.
    pub reglage_deg: f32,
    /// Sortie : gonflement, 0 (molle) à 1 (pleine et tendue), pour le rendu.
    pub gonflement: f32,
    /// Sortie : faseyement, 0 (portante) à 1 (bat au vent).
    pub faseyement: f32,
    /// Sortie : la voile est gonflée vers +normale (1) ou −normale (−1) dans son repère au repos.
    pub cote: f32,
    /// Sortie : force du vent sur la voile (N, monde).
    pub force: Vec3,
}

impl Voile {
    /// Normale horizontale de la voile au réglage `reglage_deg` (repère du navire).
    pub fn normale(&self, reglage_deg: f32) -> Vec3 {
        let base = match self.type_voile {
            TypeVoile::Carree => Vec3::X,
            TypeVoile::Longitudinale => Vec3::Z,
        };
        Quat::from_rotation_y(reglage_deg.to_radians()) * base
    }

    /// Bornes du réglage (degrés).
    pub fn bornes(&self) -> f32 {
        match self.type_voile {
            TypeVoile::Carree => ROTATION_CARREE_DEG,
            TypeVoile::Longitudinale => ROTATION_LONGITUDINALE_DEG,
        }
    }
}

/// Coefficients de portance et de traînée pour une incidence `alpha` (rad, 0 à π/2) : portance maximale vers 25°
/// puis décrochage doux, traînée croissante jusqu'à la voile en travers du vent (plaque plane).
pub fn coefficients(alpha: f32) -> (f32, f32) {
    let a = alpha.clamp(0.0, std::f32::consts::FRAC_PI_2);
    let portance = 1.5 * bevy::math::ops::sin(2.0 * a) * (1.0 - 0.35 * (a / std::f32::consts::FRAC_PI_2));
    let s = bevy::math::ops::sin(a);
    let trainee = 0.08 + 1.25 * s * s;
    (portance, trainee)
}

/// Force du vent apparent `vent` (m/s, plan horizontal du navire) sur une voile de normale `normale` (horizontale,
/// repère du navire) et de surface `surface` : `(force, incidence en rad, côté gonflé)`.
pub fn force_voile(vent: Vec3, normale: Vec3, surface: f32) -> (Vec3, f32, f32) {
    let v2 = vent.length_squared();
    if v2 < 1e-6 || surface <= 0.0 {
        return (Vec3::ZERO, 0.0, 1.0);
    }
    let w = vent / v2.sqrt();
    // Normale orientée sous le vent : c'est de ce côté que la voile se gonfle.
    let cote = if normale.dot(w) >= 0.0 { 1.0 } else { -1.0 };
    let n = normale * cote;
    // Incidence : angle entre le vent et le plan de la voile.
    let alpha = bevy::math::ops::asin(n.dot(w).clamp(0.0, 1.0));
    let (cl, cd) = coefficients(alpha);
    // Portance : perpendiculaire au vent, du côté de la normale sous le vent.
    let lateral = n - w * n.dot(w);
    let l = if lateral.length_squared() > 1e-8 {
        lateral.normalize()
    } else {
        Vec3::ZERO
    };
    let q = 0.5 * RHO_AIR * v2 * surface;
    (q * (cl * l + cd * w), alpha, cote)
}

/// Réglage (degrés) qui pousse le plus vers l'avant (+X) avec ce vent apparent, en pénalisant un peu la force
/// latérale (qui fait gîter et dériver) : ce que ferait un bon équipage.
pub fn reglage_optimal(voile: &Voile, vent: Vec3) -> f32 {
    let borne = voile.bornes();
    let mut meilleur = (f32::MIN, voile.reglage_deg);
    let mut r = -borne;
    while r <= borne + 1e-3 {
        let (f, _, _) = force_voile(vent, voile.normale(r), 1.0);
        let score = f.x - 0.15 * f.z.abs();
        if score > meilleur.0 {
            meilleur = (score, r);
        }
        r += 2.5;
    }
    meilleur.1
}

/// Qualité du réglage courant de `voile` pour le vent apparent `vent` (repère du navire) : poussée vers l'avant
/// obtenue rapportée à celle du réglage optimal, de 0 (rien, ou à contre) à 1 (bien réglée). Pour le mode expert :
/// le joueur règle lui-même, le jeu lui montre ce qu'il en tire.
pub fn qualite_reglage(voile: &Voile, vent: Vec3) -> f32 {
    let score = |r: f32| {
        let (f, _, _) = force_voile(vent, voile.normale(r), 1.0);
        f.x - 0.15 * f.z.abs()
    };
    let meilleur = score(reglage_optimal(voile, vent));
    if meilleur <= 1e-6 {
        return 0.0;
    }
    (score(voile.reglage_deg) / meilleur).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_reglage_optimal_vaut_un_et_le_contre_reglage_moins() {
        let mut v = foc();
        let vent = Vec3::new(-4.0, 0.0, 8.0);
        v.reglage_deg = reglage_optimal(&v, vent);
        assert!((qualite_reglage(&v, vent) - 1.0).abs() < 1e-4);
        v.reglage_deg = -v.reglage_deg;
        assert!(qualite_reglage(&v, vent) < 0.9, "{}", qualite_reglage(&v, vent));
    }

    fn foc() -> Voile {
        Voile {
            nom: "foc".into(),
            type_voile: TypeVoile::Longitudinale,
            centre: Vec3::new(5.0, 8.0, 0.0),
            pivot: Vec3::new(5.0, 8.0, 0.0),
            surface_m2: 20.0,
            reglage_deg: 0.0,
            gonflement: 0.0,
            faseyement: 0.0,
            cote: 1.0,
            force: Vec3::ZERO,
        }
    }

    fn carree() -> Voile {
        Voile {
            type_voile: TypeVoile::Carree,
            ..foc()
        }
    }

    /// Vent apparent venant de l'angle `deg` (0 = de face, 90 = du travers tribord), 10 m/s.
    fn vent_de(deg: f32) -> Vec3 {
        let a = deg.to_radians();
        // Le vent souffle VERS l'arrière quand il vient de face.
        -Vec3::new(bevy::math::ops::cos(a), 0.0, bevy::math::ops::sin(a)) * 10.0
    }

    fn poussee(v: &Voile, deg: f32) -> f32 {
        let w = vent_de(deg);
        let r = reglage_optimal(v, w);
        force_voile(w, v.normale(r), v.surface_m2).0.x
    }

    #[test]
    fn zone_morte_face_au_vent() {
        // Bout au vent : aucune voile ne fait avancer.
        assert!(poussee(&foc(), 0.0) <= 1.0, "{}", poussee(&foc(), 0.0));
        assert!(poussee(&carree(), 0.0) <= 1.0);
        // Au près (45°), le foc avance, la voile carrée beaucoup moins.
        assert!(poussee(&foc(), 45.0) > 300.0, "{}", poussee(&foc(), 45.0));
        assert!(poussee(&carree(), 45.0) < 0.5 * poussee(&foc(), 45.0));
    }

    #[test]
    fn allures_portantes_et_travers() {
        for v in [foc(), carree()] {
            let (travers, largue, arriere) = (poussee(&v, 90.0), poussee(&v, 135.0), poussee(&v, 180.0));
            assert!(
                travers > 0.0 && largue > 0.0 && arriere > 0.0,
                "{travers} {largue} {arriere}"
            );
        }
        // La voile carrée excelle vent arrière.
        assert!(poussee(&carree(), 180.0) > poussee(&carree(), 60.0));
    }

    #[test]
    fn force_croit_avec_le_carre_du_vent() {
        let v = carree();
        let a = force_voile(vent_de(150.0), v.normale(0.0), 10.0).0.length();
        let b = force_voile(vent_de(150.0) * 2.0, v.normale(0.0), 10.0).0.length();
        assert!((b / a - 4.0).abs() < 1e-3);
    }
}
