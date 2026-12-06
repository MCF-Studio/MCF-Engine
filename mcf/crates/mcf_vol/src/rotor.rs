//! Rotor (principal ou de queue) : poussée par l'élément de pale, vitesse induite par la théorie de Froude
//! (forme de Glauert, qui donne aussi la portance de translation), effet de sol de Cheeseman-Bennett.
//!
//! Notations : `vt = Ω R` vitesse en bout de pale, `λ = (v_axe + v_i) / vt` rapport d'entrée, `μ = v_plan / vt`
//! rapport d'avancement, `C_T = σ a / 2 · (θ / 3 · (1 + 1,5 μ²) − λ / 2)`.

use std::f32::consts::PI;

/// Pente de portance du profil des pales (1/rad).
pub const PENTE_PORTANCE: f32 = 5.73;
/// Facteur de puissance induite (pertes du rotor réel par rapport au disque idéal).
pub const KAPPA: f32 = 1.15;
/// Coefficient de traînée moyen du profil des pales.
pub const CD0: f32 = 0.008;
/// Itérations de Newton sur la vitesse induite (nombre fixe : résultat identique d'une exécution à l'autre).
const ITERATIONS: usize = 10;

/// Géométrie et état d'un rotor pour un pas de calcul.
#[derive(Debug, Clone, Copy)]
pub struct EntreeRotor {
    /// Densité de l'air (kg/m³).
    pub rho: f32,
    /// Rayon (m).
    pub rayon: f32,
    /// Vitesse de rotation (rad/s).
    pub omega: f32,
    /// Solidité `σ = N c / (π R)`.
    pub solidite: f32,
    /// Pas collectif (rad).
    pub pas: f32,
    /// Vitesse du rotor le long de son axe de poussée (m/s) ; positive en montée (l'air entre par le dessus).
    pub v_axe: f32,
    /// Vitesse de l'air dans le plan du disque (m/s, ≥ 0).
    pub v_plan: f32,
    /// Gain de poussée de l'effet de sol (≥ 1, voir [`effet_de_sol`]).
    pub facteur_sol: f32,
}

/// Résultat du calcul d'un rotor.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SortieRotor {
    /// Poussée le long de l'axe (N), effet de sol compris.
    pub poussee: f32,
    /// Vitesse induite au disque (m/s).
    pub induite: f32,
    /// Puissance absorbée (W) : induite + profil. Négative en autorotation (le vent entraîne le rotor).
    pub puissance: f32,
}

impl EntreeRotor {
    fn aire(&self) -> f32 {
        PI * self.rayon * self.rayon
    }

    fn k(&self) -> f32 {
        self.solidite * PENTE_PORTANCE * 0.5
    }
}

/// Gain de poussée près du sol (Cheeseman-Bennett) pour un moyeu à `hauteur` m du sol : `1 / (1 − (R / 4z)²)`,
/// borné à 1,3 (z / R ≈ 0,55). Hauteur non finie ou ≥ 4 R : pas d'effet.
pub fn effet_de_sol(hauteur: f32, rayon: f32) -> f32 {
    if !hauteur.is_finite() || hauteur >= 4.0 * rayon {
        return 1.0;
    }
    let x = rayon / (4.0 * hauteur.max(0.01));
    if x >= 0.877 {
        return 1.3;
    }
    (1.0 / (1.0 - x * x)).clamp(1.0, 1.3)
}

/// Poussée, vitesse induite et puissance d'un rotor.
pub fn calculer(e: &EntreeRotor) -> SortieRotor {
    let vt = e.omega * e.rayon;
    if vt.is_nan() || vt <= 1.0 {
        return SortieRotor::default();
    }
    let aire = e.aire();
    let k = e.k();
    let mu = e.v_plan / vt;
    let q = e.rho * aire * vt * vt;
    let gain_pas = e.pas / 3.0 * (1.0 + 1.5 * mu * mu);
    let poussee_de = |vi: f32| k * (gain_pas - 0.5 * (e.v_axe + vi) / vt) * q;
    // Newton sur f(vi) = vi − T(vi) / (2 ρ A V(vi)), V = √(v_plan² + (v_axe + vi)²) ; dérivée bornée à ≥ 1
    // (amortissement : pas de divergence en descente rapide, où le modèle de Froude n'a plus de sens).
    let mut vi = (poussee_de(0.0).max(0.0) / (2.0 * e.rho * aire)).sqrt();
    for _ in 0..ITERATIONS {
        let t = poussee_de(vi);
        let w = e.v_axe + vi;
        let v = (e.v_plan * e.v_plan + w * w).sqrt().max(0.5);
        let f = vi - t / (2.0 * e.rho * aire * v);
        let dt_dvi = -0.5 * k * q / vt;
        let dv_dvi = w / v;
        let derivee = 1.0 - (dt_dvi * v - t * dv_dvi) / (2.0 * e.rho * aire * v * v);
        vi -= f / derivee.max(1.0);
    }
    let t = poussee_de(vi);
    // Travail de montée T · v_axe, plus la puissance induite majorée par κ (pertes du rotor réel).
    let p_induite = t * (e.v_axe + KAPPA * vi);
    let p_profil = q * vt * e.solidite * CD0 / 8.0 * (1.0 + 4.65 * mu * mu);
    SortieRotor {
        poussee: t * e.facteur_sol,
        induite: vi,
        puissance: p_induite + p_profil,
    }
}

/// Pas collectif (rad) qui donne la poussée `poussee` (effet de sol compris) dans les conditions de `e`
/// (son champ `pas` est ignoré). Sert aux aides (anticipation du collectif et du palonnier).
pub fn pas_pour_poussee(e: &EntreeRotor, poussee: f32) -> f32 {
    let vt = e.omega * e.rayon;
    if vt.is_nan() || vt <= 1.0 || !poussee.is_finite() {
        return 0.0;
    }
    let aire = e.aire();
    let t_base = poussee / e.facteur_sol.max(1.0);
    // Vitesse induite de Froude pour cette poussée : Newton sur g(vi) = 2 ρ A vi V(vi) − T.
    let mut vi = (t_base.max(0.0) / (2.0 * e.rho * aire)).sqrt();
    for _ in 0..ITERATIONS {
        let w = e.v_axe + vi;
        let v = (e.v_plan * e.v_plan + w * w).sqrt().max(0.5);
        let g = 2.0 * e.rho * aire * vi * v - t_base;
        let dg = 2.0 * e.rho * aire * (v + vi * w / v);
        vi -= g / dg.max(1e-3);
        vi = vi.max(0.0);
    }
    let mu = e.v_plan / vt;
    let ct = t_base / (e.rho * aire * vt * vt);
    let lambda = (e.v_axe + vi) / vt;
    3.0 * (ct / e.k() + 0.5 * lambda) / (1.0 + 1.5 * mu * mu)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rotor du H-5 (cotes MD 500E) au stationnaire.
    fn h5(pas_deg: f32) -> EntreeRotor {
        EntreeRotor {
            rho: 1.225,
            rayon: 4.025,
            omega: 492.0 * 2.0 * PI / 60.0,
            solidite: 5.0 * 0.171 / (PI * 4.025),
            pas: pas_deg.to_radians(),
            v_axe: 0.0,
            v_plan: 0.0,
            facteur_sol: 1.0,
        }
    }

    #[test]
    fn stationnaire_a_masse_maxi_vers_9_degres() {
        let poids = 1_360.0 * 9.81;
        let pas = pas_pour_poussee(&h5(0.0), poids);
        assert!((7.5..10.0).contains(&pas.to_degrees()), "{}", pas.to_degrees());
        let s = calculer(&EntreeRotor { pas, ..h5(0.0) });
        assert!((s.poussee - poids).abs() < 0.01 * poids, "{s:?}");
        // Vitesse induite idéale √(T / 2ρA) ≈ 10,3 m/s ; puissance ≈ 190 kW (induite × κ + profil).
        assert!((s.induite - 10.3).abs() < 0.3, "{s:?}");
        assert!((170e3..215e3).contains(&s.puissance), "{s:?}");
    }

    #[test]
    fn portance_de_translation_et_montee() {
        let pas = 8.0;
        let arret = calculer(&h5(pas));
        let vitesse = calculer(&EntreeRotor {
            v_plan: 15.0,
            ..h5(pas)
        });
        assert!(vitesse.poussee > arret.poussee * 1.15, "{arret:?} {vitesse:?}");
        let montee = calculer(&EntreeRotor {
            v_axe: 5.0,
            ..h5(pas)
        });
        assert!(montee.poussee < arret.poussee, "{arret:?} {montee:?}");
    }

    #[test]
    fn effet_de_sol_borne() {
        assert_eq!(effet_de_sol(100.0, 4.0), 1.0);
        assert!(effet_de_sol(4.0, 4.0) > 1.05);
        assert_eq!(effet_de_sol(0.0, 4.0), 1.3);
        assert_eq!(effet_de_sol(f32::NAN, 4.0), 1.0);
        assert!(effet_de_sol(3.6, 4.0) > effet_de_sol(30.0, 4.0));
    }

    #[test]
    fn rotor_arrete_ou_entree_absurde() {
        let s = calculer(&EntreeRotor {
            omega: 0.0,
            ..h5(8.0)
        });
        assert_eq!(s, SortieRotor::default());
        let s = calculer(&EntreeRotor {
            omega: f32::NAN,
            ..h5(8.0)
        });
        assert_eq!(s, SortieRotor::default());
    }
}
