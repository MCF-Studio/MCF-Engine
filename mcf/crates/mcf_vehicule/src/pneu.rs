//! Efforts du pneu au contact : courbes de glissement (Pacejka simplifié) combinées par une ellipse d'adhérence.
//!
//! Glissements normalisés par leur pic : `sx = κ / κ_pic` (longitudinal), `sy = tan α / tan α_pic` (latéral). Leur
//! norme `s` donne l'effort total `μ Fz g(s)`, porté par la direction du glissement : un pneu qui patine ou qui
//! freine fort tient moins en virage (et réciproquement), comme un vrai.
//!
//! `g(s) = sin(C atan(B s))` avec `B = tan(π / 2C)` : pic exactement en `s = 1` ; `C` est choisi pour que
//! la glissade franche (`s → ∞`) garde la part `adherence_glissade` du pic.

use bevy::math::ops;

use crate::fiche::Pneu;

/// Vitesse (m/s) sous laquelle les glissements sont calculés comme à cette vitesse : sans ce plancher, un véhicule
/// presque arrêté aurait des glissements infinis (et tremblerait).
pub const VITESSE_PLANCHER: f32 = 0.5;

/// Frottement statique (E7, 2026-12-19) : une roue tenue par son frein (rotation nulle) et presque arrêtée
/// (|vx| sous [`VITESSE_TENUE_FIN`]) donne l'effort longitudinal qui annule la vitesse de la caisse, borné par
/// l'adhérence `μ Fz` et par le couple du frein. Avant : effort de la courbe selon `vx / VITESSE_PLANCHER`, donc
/// visqueux, et une voiture au frein à main dérivait (6,2 cm en 60 s sur une pente de 5 %).
///
/// Sous [`VITESSE_TENUE_PLEINE`] : effort tenu seul. Entre les deux : passage progressif (smoothstep) vers l'effort
/// de la courbe, sans saut. Au-dessus : la courbe seule, comme avant (tenue en roulage inchangée).
pub const VITESSE_TENUE_PLEINE: f32 = 0.15;
/// Vitesse du contact (m/s) au-dessus de laquelle la roue tenue suit la courbe seule.
pub const VITESSE_TENUE_FIN: f32 = 0.3;

/// Effort longitudinal (N) d'une roue tenue par son frein : `besoin` (effort qui annule la vitesse de la caisse)
/// borné par `limite` (≥ 0 : min de `μ Fz` et du couple du frein ramené au contact), mêlé à l'effort de la courbe
/// `courbe_x` selon la vitesse du contact `vx`. Valeur non finie en entrée : effort de la courbe (comportement
/// d'avant).
pub fn effort_tenu(besoin: f32, limite: f32, vx: f32, courbe_x: f32) -> f32 {
    if !(besoin.is_finite() && limite.is_finite() && vx.is_finite()) {
        return courbe_x;
    }
    let tenu = besoin.clamp(-limite.max(0.0), limite.max(0.0));
    tenu + (courbe_x - tenu) * part_courbe(vx)
}

/// Part (0 à 1) de l'effort de la courbe selon la vitesse `v` (m/s) : 0 sous [`VITESSE_TENUE_PLEINE`], 1 à partir
/// de [`VITESSE_TENUE_FIN`], smoothstep entre les deux. Non finie : 1 (courbe).
pub fn part_courbe(v: f32) -> f32 {
    if !v.is_finite() {
        return 1.0;
    }
    let t = ((v.abs() - VITESSE_TENUE_PLEINE) / (VITESSE_TENUE_FIN - VITESSE_TENUE_PLEINE)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Facteur (0 à 1) qui ramène l'effort `(x, y)` d'une roue tenue dans le cercle d'adhérence de rayon `limite`
/// (les deux composantes dans la même proportion), mêlé à 1 selon [`part_courbe`] : sans saut au seuil, où la
/// courbe reprend seule (elle a sa propre ellipse). Entrée non finie : 1.
pub fn reduction_combinee(x: f32, y: f32, limite: f32, v: f32) -> f32 {
    let norme = ops::hypot(x, y);
    if !(norme.is_finite() && limite.is_finite()) || norme <= limite.max(0.0) {
        return 1.0;
    }
    let reduit = limite.max(0.0) / norme;
    reduit + (1.0 - reduit) * part_courbe(v)
}

/// Adhérence latérale en plus à vitesse de ville (part du pic) : +20 % jusqu'à [`VILLE_PLEIN_M_S`], puis rien à
/// [`VILLE_FIN_M_S`]. Avant le 2026-12-15 : aucun bonus ; retour d'Aroun : la voiture décroche trop en ville.
pub const BONUS_LATERAL_VILLE: f32 = 0.2;
/// Vitesse jusqu'à laquelle le bonus latéral est plein : 50 km/h (m/s).
pub const VILLE_PLEIN_M_S: f32 = 50.0 / 3.6;
/// Vitesse à laquelle le bonus latéral est nul : 90 km/h (m/s).
pub const VILLE_FIN_M_S: f32 = 90.0 / 3.6;

/// Facteur de l'effort latéral selon la vitesse du contact `v` (m/s) : 1 + bonus de ville, décroissant linéaire.
pub fn facteur_lateral_ville(v: f32) -> f32 {
    if !v.is_finite() {
        return 1.0;
    }
    let part = ((VILLE_FIN_M_S - v.abs()) / (VILLE_FIN_M_S - VILLE_PLEIN_M_S)).clamp(0.0, 1.0);
    1.0 + BONUS_LATERAL_VILLE * part
}

/// Courbe de glissement d'un pneu, précalculée depuis la fiche.
#[derive(Debug, Clone, Copy)]
pub struct CourbePneu {
    /// Adhérence au pic.
    pub mu: f32,
    /// Glissement longitudinal au pic.
    pub kappa_pic: f32,
    /// tan de l'angle de dérive au pic.
    pub tan_alpha_pic: f32,
    b: f32,
    c: f32,
    /// Résistance au roulement.
    pub roulement: f32,
}

/// Efforts au contact (N), dans le repère du contact : `x` vers l'avant de la roue, `y` vers sa droite.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Efforts {
    /// Effort longitudinal (N).
    pub x: f32,
    /// Effort latéral (N).
    pub y: f32,
    /// Raideur longitudinale locale ∂Fx/∂(ω r) (N·s/m), toujours positive : sert à l'intégration implicite de la
    /// rotation de la roue.
    pub raideur_x: f32,
    /// Glissement total normalisé (1 = pic) : fumée, crissement.
    pub glissement: f32,
}

impl CourbePneu {
    /// Courbe d'un pneu de la fiche.
    pub fn nouvelle(p: &Pneu) -> Self {
        // sin(C π/2) = part qui reste en glissade, avec C dans ]1, 2[.
        let c = 2.0 - ops::asin(p.adherence_glissade.clamp(0.3, 0.99)) / std::f32::consts::FRAC_PI_2;
        let b = ops::tan(std::f32::consts::FRAC_PI_2 / c);
        Self {
            mu: p.adherence,
            kappa_pic: p.glissement_pic,
            tan_alpha_pic: ops::tan(p.derive_pic_deg.to_radians()),
            b,
            c,
            roulement: p.resistance_roulement,
        }
    }

    /// Forme normalisée `g(s)` et sa pente.
    fn forme(&self, s: f32) -> (f32, f32) {
        let a = ops::atan(self.b * s);
        let g = ops::sin(self.c * a);
        let pente = ops::cos(self.c * a) * self.c * self.b / (1.0 + self.b * self.b * s * s);
        (g, pente)
    }

    /// Efforts pour une charge `fz` (N), une vitesse du contact `vx`, `vy` (m/s, repère de la roue), une vitesse
    /// de la bande de roulement `omega_r` (m/s) et une adhérence relative du sol `sol` (1 = sec de référence).
    pub fn efforts(&self, fz: f32, vx: f32, vy: f32, omega_r: f32, sol: f32) -> Efforts {
        if fz <= 0.0 {
            return Efforts::default();
        }
        let v = vx.abs().max(VITESSE_PLANCHER);
        let kappa = (omega_r - vx) / v;
        let tan_alpha = vy / v;
        let sx = kappa / self.kappa_pic;
        let sy = tan_alpha / self.tan_alpha_pic;
        let s = (sx * sx + sy * sy).sqrt();
        let max = self.mu * sol * fz;
        // Près de s = 0, g(s) / s → B C : limite exacte, sans division par zéro.
        let (g, pente) = self.forme(s);
        let rapport = if s > 1e-6 { g / s } else { self.b * self.c };
        let x = max * rapport * sx;
        let y = -max * rapport * sy * facteur_lateral_ville(vx);
        // ∂Fx/∂(ω r) : à glissement purement longitudinal, max · g'(s) / (κ_pic v) ; la pente devient négative
        // après le pic, on garde un minimum (la roue reste couplée au sol, sans instabilité).
        let raideur_x = max * pente.max(0.05 * self.b * self.c) / (self.kappa_pic * v);
        Efforts {
            x,
            y,
            raideur_x,
            glissement: s,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fiche::{BERLINE, Fiche};

    fn courbe() -> CourbePneu {
        CourbePneu::nouvelle(&Fiche::lire(BERLINE.as_bytes()).expect("fiche").pneu)
    }

    #[test]
    fn le_pic_est_au_glissement_de_la_fiche() {
        let c = courbe();
        let fz = 4000.0;
        let au_pic = c.efforts(fz, 20.0, 0.0, 20.0 * (1.0 + c.kappa_pic), 1.0).x;
        assert!((au_pic - c.mu * fz).abs() < 1.0, "pic {au_pic}");
        let avant = c.efforts(fz, 20.0, 0.0, 20.0 * (1.0 + 0.5 * c.kappa_pic), 1.0).x;
        let apres = c.efforts(fz, 20.0, 0.0, 20.0 * (1.0 + 3.0 * c.kappa_pic), 1.0).x;
        assert!(avant < au_pic && apres < au_pic);
    }

    #[test]
    fn la_glissade_franche_garde_la_part_de_la_fiche() {
        let c = courbe();
        // Roue bloquée à 30 m/s.
        let f = c.efforts(4000.0, 30.0, 0.0, 0.0, 1.0);
        let part = -f.x / (c.mu * 4000.0);
        assert!((0.7..0.85).contains(&part), "part en glissade {part}");
    }

    #[test]
    fn l_ellipse_d_adherence_limite_l_effort_combine() {
        let c = courbe();
        let fz = 4000.0;
        // 30 m/s : hors du bonus latéral de ville.
        let f = c.efforts(fz, 30.0, 30.0 * c.tan_alpha_pic, 30.0 * (1.0 + c.kappa_pic), 1.0);
        let total = (f.x * f.x + f.y * f.y).sqrt();
        assert!(total <= c.mu * fz + 1.0, "effort combiné {total} > μ Fz");
        // Freiner fort fait perdre du latéral.
        let seul = c.efforts(fz, 30.0, 30.0 * c.tan_alpha_pic, 30.0, 1.0).y.abs();
        assert!(f.y.abs() < seul);
    }

    #[test]
    fn la_derive_donne_un_effort_qui_s_y_oppose() {
        let c = courbe();
        let f = c.efforts(4000.0, 20.0, 1.0, 20.0, 1.0);
        assert!(f.y < 0.0, "glisse vers la droite → effort vers la gauche");
        assert!(f.x.abs() < 1e-3);
    }

    #[test]
    fn bonus_lateral_en_ville_seulement() {
        let c = courbe();
        let fz = 4000.0;
        let lateral = |v: f32| c.efforts(fz, v, v * c.tan_alpha_pic, v, 1.0).y.abs();
        // Au pic de dérive, sans effort longitudinal : μ Fz × facteur.
        assert!(
            (lateral(10.0) - 1.2 * c.mu * fz).abs() < 2.0,
            "ville {}",
            lateral(10.0)
        );
        assert!((lateral(30.0) - c.mu * fz).abs() < 2.0, "route {}", lateral(30.0));
        assert!((facteur_lateral_ville(70.0 / 3.6) - 1.1).abs() < 1e-4);
        assert_eq!(facteur_lateral_ville(f32::NAN), 1.0);
    }

    #[test]
    fn effort_tenu_borne_et_sans_saut() {
        let c = courbe();
        let fz = 4000.0;
        let limite = c.mu * fz;
        // Sous le seuil plein : le besoin, borné par la limite.
        assert_eq!(effort_tenu(-1500.0, limite, 0.05, 0.0), -1500.0);
        assert_eq!(effort_tenu(-9000.0, limite, 0.05, 0.0), -limite);
        assert_eq!(effort_tenu(9000.0, limite, -0.1, 0.0), limite);
        // Au-dessus du seuil de fin : la courbe seule (roue bloquée).
        let courbe_x = |vx: f32| c.efforts(fz, vx, 0.0, 0.0, 1.0).x;
        assert_eq!(effort_tenu(-9000.0, limite, 0.3, courbe_x(0.3)), courbe_x(0.3));
        // Balayage de 0 à 0,5 m/s, besoin au-delà de l'adhérence (la roue glisse) : aucun saut d'effort.
        let mut avant = effort_tenu(-9000.0, limite, 0.0, courbe_x(0.0));
        for k in 1..=500 {
            let vx = k as f32 * 0.001;
            let f = effort_tenu(-9000.0, limite, vx, courbe_x(vx));
            assert!(f.abs() <= limite + 1.0, "{f} N à {vx} m/s");
            assert!(
                (f - avant).abs() < 0.02 * limite,
                "saut de {} N à {vx} m/s",
                f - avant
            );
            avant = f;
        }
        // Entrée non finie : courbe.
        assert_eq!(effort_tenu(f32::NAN, limite, 0.0, 12.0), 12.0);
        assert_eq!(effort_tenu(-100.0, f32::INFINITY, 0.0, 12.0), 12.0);
    }

    #[test]
    fn la_tenue_combinee_reste_dans_le_cercle_d_adherence() {
        // En diagonale : chaque composante sous la limite, la norme au-dessus (√2 · limite) → ramenée à la limite.
        let k = reduction_combinee(1000.0, 1000.0, 1000.0, 0.0);
        assert!(ops::hypot(1000.0 * k, 1000.0 * k) - 1000.0 < 0.01, "facteur {k}");
        // Dans le cercle : rien.
        assert_eq!(reduction_combinee(600.0, 700.0, 1000.0, 0.0), 1.0);
        // Au seuil de fin : la courbe seule, aucune réduction ; entre les deux : sans saut.
        assert_eq!(reduction_combinee(1000.0, 1000.0, 1000.0, VITESSE_TENUE_FIN), 1.0);
        let mut avant = reduction_combinee(1000.0, 1000.0, 1000.0, 0.0);
        for k in 1..=400 {
            let f = reduction_combinee(1000.0, 1000.0, 1000.0, k as f32 * 0.001);
            assert!(
                (f - avant).abs() < 0.01,
                "saut de {} à {} m/s",
                f - avant,
                k as f32 * 0.001
            );
            avant = f;
        }
        assert_eq!(reduction_combinee(f32::NAN, 0.0, 1000.0, 0.0), 1.0);
    }

    #[test]
    fn rien_sans_charge_et_rien_d_infini_a_l_arret() {
        let c = courbe();
        assert_eq!(c.efforts(0.0, 10.0, 3.0, 0.0, 1.0), Efforts::default());
        let f = c.efforts(4000.0, 0.0, 0.0, 0.0, 1.0);
        assert!(f.x.is_finite() && f.y.is_finite() && f.raideur_x.is_finite());
        assert_eq!((f.x, f.y), (0.0, 0.0));
    }
}
