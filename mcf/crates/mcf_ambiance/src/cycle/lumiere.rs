//! Lumière du cycle jour / nuit, lot 3b (`mcf/docs/ambiance.md` § Étape 3) : calcul pur, sans rendu ni GPU.
//!
//! [`eclairer`] donne, pour un [`EtatCycle`], l'éclairement et la couleur du soleil et de la lune, quelle lumière
//! porte les ombres, et l'exposition de la caméra. Le système de [`super::rendu`] l'applique aux entités.
//!
//! Deux modes, selon [`ReglagesLumiereCycle::couleur_par_le_ciel`] :
//! - **avec le ciel de Bevy** (`Atmosphere`, cas de l'éditeur et des scènes de jour) : Bevy filtre déjà chaque
//!   lumière directionnelle par la transmittance de l'air et l'efface quand le disque passe sous l'horizon. Le
//!   soleil garde donc son éclairement hors atmosphère à toute heure : sous l'horizon, il éclaire encore le haut de
//!   l'air, c'est le ciel du crépuscule. Filtrer ici aussi donnerait une couleur filtrée deux fois ;
//! - **sans ciel** : la courbe [`ReglagesLumiereCycle::courbe_sans_ciel`] donne la part d'éclairement et le filtre
//!   de couleur selon la hauteur de l'astre (même courbe pour la lune : même air traversé).
//!
//! Ombres : **une seule lumière à ombres à la fois** (deux jeux de cascades coûtent deux fois). Le soleil les porte
//! tant qu'il est au-dessus de [`ReglagesLumiereCycle::hauteur_ombres_soleil_deg`] ; ensuite la lune, si elle est
//! levée et assez pleine. L'échange se fait au crépuscule, quand les deux lumières sont faibles.
//!
//! Exposition : courbe de l'EV100 selon la hauteur du soleil (déterministe, aucun coût GPU, pas d'histogramme).
//! Valeurs de référence de la démo : plein midi 15, soleil bas 12, rue éclairée la nuit 4.

use bevy::math::ops::{self, FloatPow};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::{EtatCycle, finie_ou};

/// Nombre maximal de points d'une courbe (vérifié par le fichier d'ambiance).
pub const POINTS_MAX: usize = 32;
/// Bornes de l'EV100 (mêmes bornes que l'option `--ev` de la démo).
pub const EV100_MIN: f32 = -6.0;
/// Borne haute de l'EV100.
pub const EV100_MAX: f32 = 20.0;
/// Exposition quand la courbe d'exposition est vide (soleil bas des scènes de jour de la démo).
const EV100_SANS_COURBE: f32 = 12.0;

/// Point de la courbe sans ciel : part de l'éclairement et filtre de couleur pour un astre à `hauteur_deg`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointLumiere {
    /// Hauteur de l'astre en degrés, dans [−90, 90]. Les points sont triés par hauteur strictement croissante.
    pub hauteur_deg: f32,
    /// Part de l'éclairement hors atmosphère qui arrive au sol, dans [0, 1].
    pub facteur: f32,
    /// Filtre de couleur sRGB (chaque composante dans [0, 1]), multiplié par la couleur de l'astre.
    pub couleur_srgb: [f32; 3],
}

/// Point de la courbe d'exposition.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointExposition {
    /// Hauteur du soleil en degrés, dans [−90, 90]. Points triés par hauteur strictement croissante.
    pub hauteur_soleil_deg: f32,
    /// Exposition de la caméra (EV100), dans [[`EV100_MIN`], [`EV100_MAX`]].
    pub ev100: f32,
}

/// Réglages de la lumière du cycle : section `lumiere_cycle` du fichier d'ambiance ([`crate::fichier`]).
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReglagesLumiereCycle {
    /// Vrai si le ciel de Bevy (`Atmosphere`) filtre les astres : couleur et fondu à l'horizon viennent de lui, la
    /// courbe sans ciel est ignorée. Faux : la courbe sans ciel s'applique.
    pub couleur_par_le_ciel: bool,
    /// Éclairement du soleil hors atmosphère, en lux, dans [0, 200 000] (Terre : 130 000).
    pub soleil_lux: f32,
    /// Couleur du soleil hors atmosphère, sRGB, chaque composante dans [0, 1].
    pub soleil_couleur_srgb: [f32; 3],
    /// Le soleil porte les ombres au-dessus de cette hauteur (degrés, dans [−10, 10]). Dessous, ses cascades sont
    /// coupées.
    pub hauteur_ombres_soleil_deg: f32,
    /// Éclairement de la pleine lune hors atmosphère, en lux, dans [0, 1 000]. La vraie fait ≈ 0,3 lux, illisible
    /// à l'écran : la démo prend 3 lux (lune « de jeu »).
    pub lune_lux: f32,
    /// Couleur de la lumière de la lune, sRGB, chaque composante dans [0, 1] (bleutée : vision de nuit).
    pub lune_couleur_srgb: [f32; 3],
    /// Vrai si la lune porte les ombres la nuit (quand le soleil ne les porte pas).
    pub ombres_lune: bool,
    /// Éclat relatif minimal de la lune ([`eclat_relatif_lune`], dans [0, 1]) pour qu'elle porte les ombres. Sous
    /// ce seuil, une ombre de lune serait invisible : les cascades restent coupées.
    pub eclat_min_ombres_lune: f32,
    /// Sans ciel : part de l'éclairement et filtre de couleur selon la hauteur de l'astre (1 à [`POINTS_MAX`]
    /// points, triés). Valeur bornée aux extrémités.
    pub courbe_sans_ciel: Vec<PointLumiere>,
    /// Exposition selon la hauteur du soleil (1 à [`POINTS_MAX`] points, triés). Valeur bornée aux extrémités.
    pub exposition: Vec<PointExposition>,
}

impl Default for ReglagesLumiereCycle {
    /// Ciel de Bevy, soleil de la Terre, lune « de jeu » de la démo (3 lux, bleutée), exposition de la démo.
    fn default() -> Self {
        let lumiere = |hauteur_deg, facteur, couleur_srgb| PointLumiere {
            hauteur_deg,
            facteur,
            couleur_srgb,
        };
        let ev = |hauteur_soleil_deg, ev100| PointExposition {
            hauteur_soleil_deg,
            ev100,
        };
        Self {
            couleur_par_le_ciel: true,
            soleil_lux: 130_000.0,
            soleil_couleur_srgb: [1.0, 1.0, 1.0],
            hauteur_ombres_soleil_deg: -1.0,
            lune_lux: 3.0,
            lune_couleur_srgb: [0.72, 0.80, 1.0],
            ombres_lune: true,
            eclat_min_ombres_lune: 0.2,
            // Éclairement direct d'une surface face à l'astre, air de beau temps : ≈ 100 klx au zénith, ≈ 45 klx à
            // 10°, quelques klx à l'horizon, rougi par la longue traversée de l'air.
            courbe_sans_ciel: vec![
                lumiere(-4.0, 0.0, [1.0, 0.30, 0.12]),
                lumiere(-1.0, 0.0, [1.0, 0.36, 0.15]),
                lumiere(0.0, 0.02, [1.0, 0.42, 0.18]),
                lumiere(2.0, 0.06, [1.0, 0.52, 0.26]),
                lumiere(5.0, 0.16, [1.0, 0.66, 0.40]),
                lumiere(10.0, 0.33, [1.0, 0.80, 0.60]),
                lumiere(20.0, 0.55, [1.0, 0.90, 0.78]),
                lumiere(35.0, 0.70, [1.0, 0.95, 0.88]),
                lumiere(60.0, 0.77, [1.0, 0.97, 0.93]),
                lumiere(90.0, 0.80, [1.0, 0.98, 0.95]),
            ],
            // Nuit : rue éclairée (4). Crépuscule : remontée rapide. Soleil bas : 12. Plein midi : 15.
            exposition: vec![
                ev(-18.0, 4.0),
                ev(-8.0, 4.5),
                ev(-4.0, 6.0),
                ev(0.0, 9.0),
                ev(4.0, 11.5),
                ev(8.0, 12.5),
                ev(15.0, 13.5),
                ev(30.0, 14.5),
                ev(50.0, 15.0),
            ],
        }
    }
}

/// Lumière d'un astre, sortie de [`eclairer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LumiereAstre {
    /// Éclairement à donner à la `DirectionalLight` (lux), ≥ 0.
    pub lux: f32,
    /// Couleur de la lumière.
    pub couleur: Color,
    /// Vrai si cette lumière porte les ombres (jamais les deux astres à la fois).
    pub ombres: bool,
}

/// Lumière du cycle à un instant : sortie de [`eclairer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LumiereCycle {
    /// Soleil.
    pub soleil: LumiereAstre,
    /// Lune.
    pub lune: LumiereAstre,
    /// Exposition de la caméra (EV100), dans [[`EV100_MIN`], [`EV100_MAX`]].
    pub ev100: f32,
}

/// Éclat de la lune par rapport à la pleine lune, dans [0, 1], pour un âge `phase` (0 = nouvelle, 0,5 = pleine).
/// Loi d'Allen (magnitude selon l'angle de phase φ : 0,026 φ + 4·10⁻⁹ φ⁴) : un quartier éclaire ≈ 9 % de la pleine
/// lune, pas 50 % (les ombres du relief lunaire). Entrée non finie → 0.
pub fn eclat_relatif_lune(phase: f32) -> f32 {
    if !phase.is_finite() {
        return 0.0;
    }
    // Angle de phase : 180° à la nouvelle lune, 0° à la pleine lune.
    let phi = 180.0 * (1.0 - 2.0 * phase.rem_euclid(1.0)).abs();
    let magnitude = 0.026 * phi + 4.0e-9 * phi.squared().squared();
    ops::powf(10.0, -0.4 * magnitude).clamp(0.0, 1.0)
}

/// Lumière du soleil et de la lune, ombres et exposition pour `etat`. Calcul pur, sans allocation : appelable à
/// chaque image. Réglages non finis : valeurs prudentes (éclairement nul, exposition bornée).
pub fn eclairer(etat: &EtatCycle, reglages: &ReglagesLumiereCycle) -> LumiereCycle {
    let hauteur_ombres = finie_ou(reglages.hauteur_ombres_soleil_deg, -1.0);
    let soleil_porte_les_ombres = etat.soleil.hauteur_deg > hauteur_ombres;

    let (lux, couleur) = astre(
        reglages,
        etat.soleil.hauteur_deg,
        reglages.soleil_lux,
        reglages.soleil_couleur_srgb,
    );
    let soleil = LumiereAstre {
        lux,
        couleur,
        ombres: soleil_porte_les_ombres && lux > 0.0,
    };

    let eclat = eclat_relatif_lune(etat.phase_lune);
    let (lux, couleur) = astre(
        reglages,
        etat.lune.hauteur_deg,
        finie_ou(reglages.lune_lux, 0.0).max(0.0) * eclat,
        reglages.lune_couleur_srgb,
    );
    let lune = LumiereAstre {
        lux,
        couleur,
        ombres: reglages.ombres_lune
            && !soleil_porte_les_ombres
            && etat.lune.est_leve()
            && eclat >= finie_ou(reglages.eclat_min_ombres_lune, 1.0)
            && lux > 0.0,
    };

    let ev100 = interpoler(
        &reglages.exposition,
        etat.soleil.hauteur_deg,
        |p| p.hauteur_soleil_deg,
        |p| [p.ev100],
    )
    .map_or(EV100_SANS_COURBE, |[ev]| ev);
    LumiereCycle {
        soleil,
        lune,
        ev100: finie_ou(ev100, EV100_SANS_COURBE).clamp(EV100_MIN, EV100_MAX),
    }
}

/// Éclairement et couleur d'un astre à `hauteur_deg`, d'éclairement `lux` et de couleur `couleur` hors atmosphère.
fn astre(reglages: &ReglagesLumiereCycle, hauteur_deg: f32, lux: f32, couleur: [f32; 3]) -> (f32, Color) {
    let lux = finie_ou(lux, 0.0).max(0.0);
    let (facteur, filtre) = if reglages.couleur_par_le_ciel {
        (1.0, [1.0; 3])
    } else {
        match interpoler(
            &reglages.courbe_sans_ciel,
            hauteur_deg,
            |p| p.hauteur_deg,
            |p| [p.facteur, p.couleur_srgb[0], p.couleur_srgb[1], p.couleur_srgb[2]],
        ) {
            Some([facteur, r, v, b]) => (facteur, [r, v, b]),
            // Courbe vide : pas de filtre, mais rien sous l'horizon.
            None => (if hauteur_deg > 0.0 { 1.0 } else { 0.0 }, [1.0; 3]),
        }
    };
    let composante = |i: usize| (finie_ou(couleur[i], 1.0) * finie_ou(filtre[i], 1.0)).clamp(0.0, 1.0);
    (
        lux * finie_ou(facteur, 0.0).clamp(0.0, 1.0),
        Color::srgb(composante(0), composante(1), composante(2)),
    )
}

/// Interpolation linéaire par morceaux de `valeur` selon `cle`, bornée aux extrémités (`x` non fini : premier
/// point). Points supposés triés par clé croissante (le fichier d'ambiance le vérifie). `None` : courbe vide.
fn interpoler<P, const N: usize>(
    points: &[P],
    x: f32,
    cle: impl Fn(&P) -> f32,
    valeur: impl Fn(&P) -> [f32; N],
) -> Option<[f32; N]> {
    let premier = points.first()?;
    let dernier = points.last()?;
    if x.is_nan() || x <= cle(premier) {
        return Some(valeur(premier));
    }
    for paire in points.windows(2) {
        let (a, b) = (&paire[0], &paire[1]);
        let (xa, xb) = (cle(a), cle(b));
        if x <= xb {
            let t = if xb > xa {
                ((x - xa) / (xb - xa)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let (va, vb) = (valeur(a), valeur(b));
            return Some(core::array::from_fn(|i| va[i] + (vb[i] - va[i]) * t));
        }
    }
    Some(valeur(dernier))
}

#[cfg(test)]
mod tests {
    use super::super::{HeureDuMonde, PositionAstre, ReglagesCycle, calculer};
    use super::*;

    fn etat(soleil_deg: f32, lune_deg: f32, phase_lune: f32) -> EtatCycle {
        EtatCycle {
            soleil: PositionAstre {
                hauteur_deg: soleil_deg,
                azimut_deg: 180.0,
            },
            lune: PositionAstre {
                hauteur_deg: lune_deg,
                azimut_deg: 0.0,
            },
            phase_lune,
            eclairement_lune: 0.5,
        }
    }

    fn sans_ciel() -> ReglagesLumiereCycle {
        ReglagesLumiereCycle {
            couleur_par_le_ciel: false,
            ..default()
        }
    }

    #[test]
    fn eclat_de_la_lune_selon_la_phase() {
        assert!((eclat_relatif_lune(0.5) - 1.0).abs() < 1e-6);
        assert!(eclat_relatif_lune(0.0) < 1e-3);
        assert!(eclat_relatif_lune(0.999_9) < 1e-3);
        // Quartiers : ≈ 9 % de la pleine lune (loi d'Allen), et symétriques.
        let premier = eclat_relatif_lune(0.25);
        assert!((0.07..0.12).contains(&premier), "{premier}");
        assert!((premier - eclat_relatif_lune(0.75)).abs() < 1e-5);
        // Croît de la nouvelle à la pleine lune.
        let mut avant = 0.0;
        for i in 0..=50 {
            let e = eclat_relatif_lune(i as f32 / 100.0);
            assert!(e >= avant, "{i} : {e} < {avant}");
            avant = e;
        }
        assert_eq!(eclat_relatif_lune(f32::NAN), 0.0);
        assert!(
            (eclat_relatif_lune(2.5) - 1.0).abs() < 1e-6,
            "phase ramenée dans [0, 1)"
        );
    }

    #[test]
    fn avec_le_ciel_le_soleil_garde_son_eclairement() {
        let r = ReglagesLumiereCycle::default();
        // Le ciel de Bevy filtre : ni couleur ni fondu ici, même sous l'horizon (ciel du crépuscule).
        for hauteur in [-12.0, -0.5, 3.0, 60.0] {
            let l = eclairer(&etat(hauteur, -30.0, 0.5), &r);
            assert_eq!(l.soleil.lux, 130_000.0);
            assert_eq!(l.soleil.couleur, Color::srgb(1.0, 1.0, 1.0));
        }
        assert!(eclairer(&etat(-0.5, -30.0, 0.5), &r).soleil.ombres);
        assert!(!eclairer(&etat(-1.5, -30.0, 0.5), &r).soleil.ombres);
    }

    #[test]
    fn sans_ciel_la_courbe_rougit_et_eteint_le_soleil_bas() {
        let r = sans_ciel();
        let couche = eclairer(&etat(-2.0, -30.0, 0.5), &r).soleil;
        assert_eq!(couche.lux, 0.0);
        assert!(!couche.ombres, "pas d'ombres pour une lumière éteinte");
        let bas = eclairer(&etat(5.0, -30.0, 0.5), &r).soleil;
        assert!((bas.lux - 0.16 * 130_000.0).abs() < 1.0, "{bas:?}");
        let c = bas.couleur.to_srgba();
        assert!(c.red > c.green && c.green > c.blue, "soleil bas orangé : {c:?}");
        let haut = eclairer(&etat(50.0, -30.0, 0.5), &r).soleil;
        assert!(haut.lux > bas.lux * 4.0);
        let c = haut.couleur.to_srgba();
        assert!(c.blue > 0.85, "soleil haut presque blanc : {c:?}");
    }

    #[test]
    fn une_seule_lumiere_porte_les_ombres() {
        let r = ReglagesLumiereCycle::default();
        for soleil in [-30.0, -5.0, -1.2, -0.8, 10.0, 60.0] {
            for lune in [-20.0, 5.0, 40.0] {
                for phase in [0.0, 0.25, 0.5] {
                    let l = eclairer(&etat(soleil, lune, phase), &r);
                    assert!(!(l.soleil.ombres && l.lune.ombres), "{soleil} {lune} {phase}");
                }
            }
        }
        // Nuit, pleine lune levée : la lune porte les ombres.
        let nuit = eclairer(&etat(-30.0, 40.0, 0.5), &r);
        assert!(nuit.lune.ombres && !nuit.soleil.ombres);
        assert!((nuit.lune.lux - 3.0).abs() < 1e-4);
        // Lune couchée, mince croissant ou ombres de lune coupées : pas d'ombres.
        assert!(!eclairer(&etat(-30.0, -5.0, 0.5), &r).lune.ombres);
        assert!(!eclairer(&etat(-30.0, 40.0, 0.1), &r).lune.ombres);
        let sans_ombres = ReglagesLumiereCycle {
            ombres_lune: false,
            ..default()
        };
        assert!(!eclairer(&etat(-30.0, 40.0, 0.5), &sans_ombres).lune.ombres);
    }

    #[test]
    fn exposition_suit_le_soleil() {
        let r = ReglagesLumiereCycle::default();
        assert_eq!(eclairer(&etat(-50.0, 0.0, 0.0), &r).ev100, 4.0);
        assert_eq!(eclairer(&etat(80.0, 0.0, 0.0), &r).ev100, 15.0);
        // Interpolation : 2° est au milieu de 0° (9) et 4° (11,5).
        assert!((eclairer(&etat(2.0, 0.0, 0.0), &r).ev100 - 10.25).abs() < 1e-4);
        // Sur une journée d'équinoxe, l'exposition monte du matin à midi puis redescend, sans saut.
        let reglages = ReglagesCycle::default();
        let mut avant = None;
        for minute in (0..=12 * 60).step_by(2) {
            let h = HeureDuMonde {
                jour: 79,
                heure: minute as f32 / 60.0,
            };
            let ev = eclairer(&calculer(&h, &reglages), &r).ev100;
            if let Some(avant) = avant {
                assert!(ev >= avant - 1e-4, "{minute} : {ev} < {avant}");
                // Pente la plus forte : 0,75 EV par degré entre −4° et 0°, le soleil monte de ≈ 0,4° en 2 min.
                assert!(
                    ev - avant < 0.4,
                    "saut d'exposition à {minute} min : {avant} → {ev}"
                );
            }
            avant = Some(ev);
        }
    }

    #[test]
    fn courbes_vides_et_reglages_non_finis_sans_danger() {
        let vide = ReglagesLumiereCycle {
            courbe_sans_ciel: Vec::new(),
            exposition: Vec::new(),
            ..sans_ciel()
        };
        let l = eclairer(&etat(-3.0, 20.0, 0.5), &vide);
        assert_eq!(l.soleil.lux, 0.0);
        assert_eq!(l.ev100, EV100_SANS_COURBE);
        assert!(l.lune.lux > 0.0);

        let absurde = ReglagesLumiereCycle {
            soleil_lux: f32::NAN,
            soleil_couleur_srgb: [f32::INFINITY, -1.0, f32::NAN],
            hauteur_ombres_soleil_deg: f32::NAN,
            lune_lux: f32::INFINITY,
            eclat_min_ombres_lune: f32::NAN,
            exposition: vec![PointExposition {
                hauteur_soleil_deg: 0.0,
                ev100: f32::INFINITY,
            }],
            ..sans_ciel()
        };
        for hauteur in [-40.0, 0.0, 40.0] {
            let l = eclairer(&etat(hauteur, hauteur, 0.5), &absurde);
            for lux in [l.soleil.lux, l.lune.lux] {
                assert!(lux.is_finite() && lux >= 0.0, "{l:?}");
            }
            assert!((EV100_MIN..=EV100_MAX).contains(&l.ev100), "{l:?}");
            let c = l.soleil.couleur.to_srgba();
            assert!(
                [c.red, c.green, c.blue].iter().all(|x| (0.0..=1.0).contains(x)),
                "{c:?}"
            );
        }
    }
}
