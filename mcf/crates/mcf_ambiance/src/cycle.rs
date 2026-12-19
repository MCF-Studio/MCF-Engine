//! Cycle jour / nuit, lot 3a (`mcf/docs/ambiance.md` § Étape 3) : calcul pur, sans rendu ni GPU.
//!
//! - [`HeureDuMonde`] : ressource d'entrée. **Le moteur ne possède pas l'horloge du jeu** : le jeu la remplit depuis
//!   l'heure du serveur (1 jour = 48 min réelles), l'éditeur et la démo depuis un curseur.
//! - [`ReglagesCycle`] : latitude, inclinaison de l'axe, mois lunaire. Lus dans le fichier d'ambiance
//!   ([`crate::fichier`], section `cycle`).
//! - [`calculer`] : position du soleil et de la lune, phase et éclairement de la lune.
//! - Lot 3b : [`lumiere`] (intensité, couleur, ombres et exposition selon la hauteur des astres, calcul pur) et
//!   [`rendu`] (feature `rendu` : soleil, lune et exposition appliqués aux entités marquées).
//! - Lot 3c : [`etoiles`] (ciel étoilé qui tourne autour du pôle céleste, visible la nuit) et [`brume_matin`]
//!   (brume qui se forme la nuit et se dissipe après le lever du soleil). L'allumage des lampadaires et des
//!   enseignes est dans [`crate::lumieres`] ([`crate::lumieres::AllumageDeNuit`]).
//!
//! Modèle (précision visée : environ 1°, assez pour une image, pas pour un éphéméride) :
//! - année de [`ReglagesCycle::jours_par_an`] jours, orbite circulaire : longitude écliptique du soleil
//!   proportionnelle au temps depuis l'équinoxe de printemps ;
//! - lune : avec [`ReglagesCycle::annee_reelle`] (défaut 2026), lune du vrai ciel à cette date ([`lune`], écart
//!   0,05° contre JPL Horizons) ; sans, lune de fiction dans le plan de l'écliptique (inclinaison de 5° négligée), à
//!   `phase × 360°` du soleil, une date ayant alors toujours la même phase ;
//! - heure solaire locale = heure du jeu (ni longitude, ni fuseau, ni équation du temps) : midi = soleil au sud
//!   (hémisphère nord).
//!
//! Repère MCF : Y en haut, nord = −Z, est = +X. Azimut depuis le nord, sens horaire vu du dessus (90 = est),
//! comme `brume::orientation_soleil` (feature `rendu`).

pub mod brume_matin;
pub mod etoiles;
pub mod lumiere;
pub mod lune;
#[cfg(feature = "rendu")]
pub mod rendu;

use bevy::math::ops;
use bevy::prelude::*;
use core::f64::consts::TAU;
use serde::{Deserialize, Serialize};

/// Heures dans une journée.
pub const HEURES_PAR_JOUR: f32 = 24.0;

/// Heure du monde : entrée du cycle, remplie par le jeu (le moteur ne la fait pas avancer seul).
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct HeureDuMonde {
    /// Jours écoulés depuis l'origine du monde (jour 0 = 1er janvier de l'an 0 du monde). Le jour de l'année est
    /// `jour % jours_par_an` ; le compteur continu garde la phase de la lune juste d'une année à l'autre.
    pub jour: u32,
    /// Heure solaire locale décimale dans [0, 24) (13,5 = 13 h 30). Une valeur hors bornes ou non finie est
    /// ramenée par [`HeureDuMonde::normalisee`] avant chaque calcul.
    pub heure: f32,
}

impl Default for HeureDuMonde {
    /// Équinoxe de printemps (jour 79, 21 mars), 10 h : soleil déjà haut, ombres lisibles.
    fn default() -> Self {
        Self {
            jour: 79,
            heure: 10.0,
        }
    }
}

impl HeureDuMonde {
    /// Heure ramenée dans [0, 24), le surplus passe au jour suivant (ou précédent). Heure non finie → midi.
    /// Le jour reste ≥ 0 : avant le jour 0, l'heure est bornée à 0 h du jour 0.
    pub fn normalisee(self) -> Self {
        let heure = if self.heure.is_finite() {
            f64::from(self.heure)
        } else {
            12.0
        };
        let jours_en_plus = (heure / f64::from(HEURES_PAR_JOUR)).floor();
        let jour = i64::from(self.jour) + jours_en_plus as i64;
        if jour < 0 {
            return Self { jour: 0, heure: 0.0 };
        }
        let jour = jour.min(i64::from(u32::MAX)) as u32;
        // `rem_euclid` en f64 puis passage en f32 : 23,999 999 9 peut arrondir à 24,0 en f32.
        let mut heure = heure.rem_euclid(f64::from(HEURES_PAR_JOUR)) as f32;
        if heure >= HEURES_PAR_JOUR {
            heure = 0.0;
        }
        Self { jour, heure }
    }

    /// Avance de `heures` (négatif : recule ; non fini : rien). Utile pour l'éditeur et la démo.
    pub fn avancer(&mut self, heures: f64) {
        if !heures.is_finite() {
            return;
        }
        let depart = self.normalisee();
        let total = f64::from(depart.heure) + heures;
        let jour = f64::from(depart.jour) + (total / f64::from(HEURES_PAR_JOUR)).floor();
        if jour < 0.0 {
            *self = Self { jour: 0, heure: 0.0 };
            return;
        }
        *self = Self {
            jour: jour.min(f64::from(u32::MAX)) as u32,
            heure: total.rem_euclid(f64::from(HEURES_PAR_JOUR)) as f32,
        }
        .normalisee();
    }

    /// Temps continu en jours depuis l'origine (jour + fraction de jour).
    pub fn jours_continus(&self) -> f64 {
        let n = self.normalisee();
        f64::from(n.jour) + f64::from(n.heure) / f64::from(HEURES_PAR_JOUR)
    }
}

/// Réglages du cycle. Valeurs par défaut : Terre, latitude de Toulouse (43,6° N). Section `cycle` du fichier
/// d'ambiance (bornes vérifiées par [`crate::fichier`]).
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReglagesCycle {
    /// Latitude du monde en degrés (positive au nord), bornée à [−89, 89].
    pub latitude_deg: f32,
    /// Inclinaison de l'axe de la planète en degrés (Terre : 23,44), bornée à [0, 89]. 0 = pas de saisons.
    pub inclinaison_axe_deg: f32,
    /// Jours dans une année (au moins 1).
    pub jours_par_an: u32,
    /// Instant de l'équinoxe de printemps, en jours depuis le début de l'année (0 = 1er janvier à 0 h ;
    /// 79,5 = 21 mars à midi).
    pub jour_equinoxe: f32,
    /// Durée d'un mois lunaire en jours (Terre : 29,530 59, mois synodique), au moins 1.
    pub mois_lunaire_jours: f32,
    /// Phase de la lune au jour 0 à 0 h, dans [0, 1) (0 = nouvelle lune, 0,5 = pleine lune). Lune de fiction
    /// seulement (sans `annee_reelle`).
    pub phase_lune_origine: f32,
    /// Année réelle du jour 0 (1er janvier à 0 h TU), dans [1800, 2200] : la lune suit le vrai ciel de cette année
    /// et des suivantes (phase, déclinaison, lever selon la date). Absente du fichier : lune de fiction
    /// (`mois_lunaire_jours`, `phase_lune_origine`). C-2026-12-19-E9.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annee_reelle: Option<i32>,
}

impl Default for ReglagesCycle {
    fn default() -> Self {
        Self {
            latitude_deg: 43.6,
            inclinaison_axe_deg: 23.44,
            jours_par_an: 365,
            jour_equinoxe: 79.5,
            mois_lunaire_jours: 29.530_59,
            phase_lune_origine: 0.0,
            annee_reelle: Some(2026),
        }
    }
}

impl ReglagesCycle {
    fn latitude(&self) -> f64 {
        f64::from(finie_ou(self.latitude_deg, 43.6).clamp(-89.0, 89.0)).to_radians()
    }

    fn inclinaison(&self) -> f64 {
        f64::from(finie_ou(self.inclinaison_axe_deg, 23.44).clamp(0.0, 89.0)).to_radians()
    }

    fn jours_par_an(&self) -> f64 {
        f64::from(self.jours_par_an.max(1))
    }

    /// Jour julien du jour 0 du monde, si la lune suit le vrai ciel.
    fn jour_julien_origine(&self) -> Option<f64> {
        self.annee_reelle
            .map(|a| lune::jour_julien_1er_janvier(a.clamp(1800, 2200)))
    }

    fn mois_lunaire(&self) -> f64 {
        f64::from(finie_ou(self.mois_lunaire_jours, 29.530_59).max(1.0))
    }
}

/// Position d'un astre dans le ciel local.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PositionAstre {
    /// Hauteur au-dessus de l'horizon en degrés, dans [−90, 90] (négative : sous l'horizon).
    pub hauteur_deg: f32,
    /// Azimut en degrés dans [0, 360), depuis le nord, sens horaire vu du dessus (90 = est, 180 = sud).
    pub azimut_deg: f32,
}

impl PositionAstre {
    /// Direction unitaire vers l'astre, repère MCF (Y en haut, nord = −Z, est = +X).
    pub fn direction(&self) -> Vec3 {
        direction(self.hauteur_deg, self.azimut_deg)
    }

    /// Vrai si l'astre est au-dessus de l'horizon géométrique.
    pub fn est_leve(&self) -> bool {
        self.hauteur_deg > 0.0
    }
}

/// Direction unitaire vers un astre à `hauteur_deg` et `azimut_deg` (convention de [`PositionAstre`]).
/// Entrées non finies → 0.
pub fn direction(hauteur_deg: f32, azimut_deg: f32) -> Vec3 {
    let h = finie_ou(hauteur_deg, 0.0).to_radians();
    let az = finie_ou(azimut_deg, 0.0).to_radians();
    Vec3::new(
        ops::sin(az) * ops::cos(h),
        ops::sin(h),
        -ops::cos(az) * ops::cos(h),
    )
}

/// État du ciel à une heure donnée : sortie de [`calculer`]. Avec la feature `rendu`, le système du cycle publie
/// aussi l'état courant en ressource (lot 3c : lampadaires, étoiles).
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct EtatCycle {
    /// Position du soleil (centre du disque, sans réfraction).
    pub soleil: PositionAstre,
    /// Position de la lune (centre du disque, sans réfraction ; parallaxe comprise avec `annee_reelle`).
    pub lune: PositionAstre,
    /// Âge de la lune dans [0, 1) : 0 = nouvelle lune, 0,25 = premier quartier, 0,5 = pleine lune.
    pub phase_lune: f32,
    /// Part éclairée du disque de la lune vue depuis le sol, dans [0, 1] (0 = nouvelle, 1 = pleine).
    pub eclairement_lune: f32,
}

/// Position du soleil et de la lune, phase de la lune, pour `heure` et `reglages`. Calcul pur, déterministe,
/// sans allocation : appelable à chaque image.
pub fn calculer(heure: &HeureDuMonde, reglages: &ReglagesCycle) -> EtatCycle {
    let t = heure.jours_continus();
    let latitude = reglages.latitude();
    let inclinaison = reglages.inclinaison();
    let Soleil {
        lambda: lambda_soleil,
        ascension_droite: ad_soleil,
        declinaison: dec_soleil,
        angle_horaire: ah_soleil,
    } = soleil_equatorial(t, reglages);

    let (lune, phase, eclairement) =
        if let Some(jj0) = reglages.jour_julien_origine() {
            // Vrai ciel : lune de la date, temps sidéral de Greenwich (heure du monde = TU au méridien 0).
            let jj = jj0 + t;
            let g = lune::lune_geocentrique(jj);
            let (ad, dec) = lune::ecliptique_vers_equatoriales(g.longitude, g.latitude, inclinaison);
            let mut position = horizontales(lune::temps_sideral_greenwich(jj) - ad, dec, latitude);
            position.hauteur_deg =
                lune::hauteur_topocentrique(f64::from(position.hauteur_deg).to_radians(), g.distance)
                    .to_degrees() as f32;
            let elongation = g.longitude - g.longitude_soleil;
            let phase = (elongation / TAU).rem_euclid(1.0);
            // Part éclairée : (1 − cos ψ) / 2, ψ = angle lune-soleil vu de la Terre (latitude de la lune comprise).
            let cos_psi = g.latitude.cos() * elongation.cos();
            (position, phase, (0.5 * (1.0 - cos_psi)) as f32)
        } else {
            let phase = (f64::from(finie_ou(reglages.phase_lune_origine, 0.0)) + t / reglages.mois_lunaire())
                .rem_euclid(1.0);
            let lambda_lune = lambda_soleil + TAU * phase;
            let (ad_lune, dec_lune) = equatoriales(lambda_lune, inclinaison);
            // Temps sidéral commun : angle horaire = temps sidéral − ascension droite.
            let ah_lune = ah_soleil + ad_soleil - ad_lune;
            let eclairement = 0.5 * (1.0 - ops::cos((TAU * phase) as f32));
            (horizontales(ah_lune, dec_lune, latitude), phase, eclairement)
        };
    EtatCycle {
        soleil: horizontales(ah_soleil, dec_soleil, latitude),
        lune,
        phase_lune: (phase as f32).clamp(0.0, 1.0 - f32::EPSILON),
        eclairement_lune: eclairement.clamp(0.0, 1.0),
    }
}

/// Heures (solaires locales) de lever et de coucher du soleil, centre du disque sur l'horizon géométrique (sans
/// réfraction). `None` : jour polaire ou nuit polaire ce jour-là.
pub fn lever_coucher(jour: u32, reglages: &ReglagesCycle) -> Option<(f32, f32)> {
    // Déclinaison prise à midi : elle change de moins de 0,5° par jour.
    let t = f64::from(jour) + 0.5;
    let depuis_equinoxe = t - f64::from(finie_ou(reglages.jour_equinoxe, 79.5));
    let lambda = TAU * (depuis_equinoxe / reglages.jours_par_an()).rem_euclid(1.0);
    let (_, dec) = equatoriales(lambda, reglages.inclinaison());
    let cos_h0 = -reglages.latitude().tan() * dec.tan();
    if !(-1.0..=1.0).contains(&cos_h0) {
        return None;
    }
    let demi_jour = cos_h0.acos() / TAU * f64::from(HEURES_PAR_JOUR);
    Some(((12.0 - demi_jour) as f32, (12.0 + demi_jour) as f32))
}

/// Soleil à l'instant `t` (jours continus), en radians.
struct Soleil {
    /// Longitude écliptique : 0 à l'équinoxe de printemps, π/2 au solstice d'été.
    lambda: f64,
    ascension_droite: f64,
    declinaison: f64,
    /// Angle horaire : 0 à midi solaire, négatif le matin.
    angle_horaire: f64,
}

fn soleil_equatorial(t: f64, reglages: &ReglagesCycle) -> Soleil {
    let depuis_equinoxe = t - f64::from(finie_ou(reglages.jour_equinoxe, 79.5));
    let lambda = TAU * (depuis_equinoxe / reglages.jours_par_an()).rem_euclid(1.0);
    let (ascension_droite, declinaison) = equatoriales(lambda, reglages.inclinaison());
    let heure_solaire = t.rem_euclid(1.0) * f64::from(HEURES_PAR_JOUR);
    Soleil {
        lambda,
        ascension_droite,
        declinaison,
        angle_horaire: (heure_solaire - 12.0) / f64::from(HEURES_PAR_JOUR) * TAU,
    }
}

/// Temps sidéral local en radians, dans [0, 2π) : angle horaire du point vernal. L'angle horaire d'un astre est
/// `temps sidéral − ascension droite`. Il fait un tour de plus par an que le soleil : les étoiles se lèvent
/// 24 h / jours_par_an plus tôt chaque jour.
///
/// Garde le temps sidéral du modèle même avec `annee_reelle` : le soleil (au sud à midi pile) reste un astre de
/// ce ciel. La lune du vrai ciel prend le temps sidéral de Greenwich ; écart lune / étoiles : 1° environ.
pub fn temps_sideral(heure: &HeureDuMonde, reglages: &ReglagesCycle) -> f64 {
    let s = soleil_equatorial(heure.jours_continus(), reglages);
    (s.angle_horaire + s.ascension_droite).rem_euclid(TAU)
}

/// Écliptique → équatoriales : (ascension droite, déclinaison) en radians pour une longitude `lambda`.
fn equatoriales(lambda: f64, inclinaison: f64) -> (f64, f64) {
    let ad = (inclinaison.cos() * lambda.sin()).atan2(lambda.cos());
    let dec = (inclinaison.sin() * lambda.sin()).clamp(-1.0, 1.0).asin();
    (ad, dec)
}

/// Équatoriales → horizontales : hauteur et azimut (depuis le nord, sens horaire) en degrés.
fn horizontales(angle_horaire: f64, declinaison: f64, latitude: f64) -> PositionAstre {
    let sin_h = latitude.sin() * declinaison.sin() + latitude.cos() * declinaison.cos() * angle_horaire.cos();
    let hauteur = sin_h.clamp(-1.0, 1.0).asin();
    // Azimut compté depuis le sud vers l'ouest, puis + 180° : depuis le nord, sens horaire.
    let depuis_sud = angle_horaire
        .sin()
        .atan2(angle_horaire.cos() * latitude.sin() - declinaison.tan() * latitude.cos());
    let mut azimut = (depuis_sud.to_degrees() + 180.0).rem_euclid(360.0) as f32;
    if azimut >= 360.0 {
        azimut = 0.0;
    }
    PositionAstre {
        hauteur_deg: hauteur.to_degrees() as f32,
        azimut_deg: azimut,
    }
}

fn finie_ou(x: f32, defaut: f32) -> f32 {
    if x.is_finite() { x } else { defaut }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EQUINOXE: u32 = 79; // 21 mars, équinoxe à midi
    const SOLSTICE_ETE: u32 = 79 + 91; // 20 juin : longitude à midi ≈ 89,75°
    const SOLSTICE_HIVER: u32 = 79 + 274; // 20 décembre : longitude à midi ≈ 270,25°

    fn soleil(jour: u32, heure: f32) -> PositionAstre {
        calculer(&HeureDuMonde { jour, heure }, &ReglagesCycle::default()).soleil
    }

    /// Lune de fiction (sans année réelle) : phase 0 au jour 0.
    fn fiction() -> ReglagesCycle {
        ReglagesCycle {
            annee_reelle: None,
            ..default()
        }
    }

    fn proche(a: f32, b: f32, tolerance: f32) -> bool {
        (a - b).abs() <= tolerance
    }

    #[test]
    fn equinoxe_midi_toulouse() {
        let s = soleil(EQUINOXE, 12.0);
        assert!(proche(s.hauteur_deg, 46.4, 0.05), "{s:?}");
        assert!(proche(s.azimut_deg, 180.0, 0.05), "{s:?}");
    }

    #[test]
    fn solstices_midi() {
        let ete = soleil(SOLSTICE_ETE, 12.0);
        assert!(proche(ete.hauteur_deg, 69.8, 0.1), "{ete:?}");
        let hiver = soleil(SOLSTICE_HIVER, 12.0);
        assert!(proche(hiver.hauteur_deg, 23.0, 0.1), "{hiver:?}");
    }

    #[test]
    fn equinoxe_lever_a_l_est_vers_6_h() {
        // La déclinaison bouge de ≈ 0,1° en 6 h autour de l'équinoxe : tolérance 0,15°.
        let s = soleil(EQUINOXE, 6.0);
        assert!(proche(s.hauteur_deg, 0.0, 0.15), "{s:?}");
        assert!(proche(s.azimut_deg, 90.0, 0.15), "{s:?}");
        let c = soleil(EQUINOXE, 18.0);
        assert!(proche(c.hauteur_deg, 0.0, 0.15), "{c:?}");
        assert!(proche(c.azimut_deg, 270.0, 0.15), "{c:?}");
        let (lever, coucher) =
            lever_coucher(EQUINOXE, &ReglagesCycle::default()).expect("lever à l'équinoxe");
        assert!(proche(lever, 6.0, 0.02) && proche(coucher, 18.0, 0.02));
    }

    #[test]
    fn journee_d_ete_plus_longue() {
        let (lever, coucher) = lever_coucher(SOLSTICE_ETE, &ReglagesCycle::default()).expect("lever en été");
        // Toulouse, solstice d'été, sans réfraction : ≈ 15 h 20 de jour.
        assert!(proche(coucher - lever, 15.3, 0.15), "{lever} {coucher}");
        let s = soleil(SOLSTICE_ETE, lever);
        assert!(proche(s.hauteur_deg, 0.0, 0.1), "{s:?}");
        assert!(s.azimut_deg < 90.0, "lever au nord-est en été : {s:?}");
    }

    #[test]
    fn matin_et_soir_symetriques() {
        // Symétrie approchée : la déclinaison change un peu entre le matin et le soir (≈ 0,4° par jour au plus).
        for jour in [EQUINOXE, SOLSTICE_ETE, SOLSTICE_HIVER, 0, 200] {
            for ecart in [1.0_f32, 3.0, 5.5, 9.0] {
                let matin = soleil(jour, 12.0 - ecart);
                let soir = soleil(jour, 12.0 + ecart);
                assert!(proche(matin.hauteur_deg, soir.hauteur_deg, 0.5), "{jour} {ecart}");
                assert!(
                    proche(matin.azimut_deg + soir.azimut_deg, 360.0, 1.0),
                    "{jour} {ecart} {matin:?} {soir:?}"
                );
            }
        }
    }

    #[test]
    fn hemisphere_sud_soleil_au_nord() {
        let reglages = ReglagesCycle {
            latitude_deg: -33.9,
            ..default()
        };
        let s = calculer(
            &HeureDuMonde {
                jour: EQUINOXE,
                heure: 12.0,
            },
            &reglages,
        )
        .soleil;
        assert!(proche(s.hauteur_deg, 56.1, 0.05), "{s:?}");
        assert!(s.azimut_deg < 0.05 || s.azimut_deg > 359.95, "{s:?}");
    }

    #[test]
    fn jour_et_nuit_polaires() {
        let reglages = ReglagesCycle {
            latitude_deg: 80.0,
            ..default()
        };
        assert!(lever_coucher(SOLSTICE_ETE, &reglages).is_none());
        assert!(lever_coucher(SOLSTICE_HIVER, &reglages).is_none());
        let minuit_ete = calculer(
            &HeureDuMonde {
                jour: SOLSTICE_ETE,
                heure: 0.0,
            },
            &reglages,
        );
        assert!(minuit_ete.soleil.est_leve(), "soleil de minuit");
    }

    #[test]
    fn phase_de_la_lune() {
        let reglages = fiction();
        let nouvelle = calculer(&HeureDuMonde { jour: 0, heure: 0.0 }, &reglages);
        assert!(nouvelle.phase_lune < 1e-4 && nouvelle.eclairement_lune < 1e-4);
        // Demi-mois plus tard : pleine lune.
        let mut h = HeureDuMonde { jour: 0, heure: 0.0 };
        h.avancer(29.530_59 * 12.0);
        let pleine = calculer(&h, &reglages);
        assert!(proche(pleine.phase_lune, 0.5, 1e-3), "{pleine:?}");
        assert!(pleine.eclairement_lune > 0.999);
        // Un mois entier : de nouveau nouvelle lune (phase proche de 0 ou de 1).
        h.avancer(29.530_59 * 12.0);
        let p = calculer(&h, &reglages).phase_lune;
        assert!(!(1e-3..=1.0 - 1e-3).contains(&p), "{p}");
    }

    #[test]
    fn pleine_lune_au_sud_a_minuit_nouvelle_lune_pres_du_soleil() {
        let reglages = fiction();
        // Le minuit de l'année où la phase est la plus proche de la pleine lune.
        let jour_pleine = (0..365u32)
            .map(|j| (j, calculer(&HeureDuMonde { jour: j, heure: 0.0 }, &reglages)))
            .min_by(|a, b| {
                (a.1.phase_lune - 0.5)
                    .abs()
                    .total_cmp(&(b.1.phase_lune - 0.5).abs())
            })
            .expect("365 jours")
            .0;
        let minuit = calculer(
            &HeureDuMonde {
                jour: jour_pleine,
                heure: 0.0,
            },
            &reglages,
        );
        // Pleine lune ≈ opposée au soleil : au sud vers minuit, soleil sous l'horizon.
        assert!(!minuit.soleil.est_leve());
        assert!(minuit.lune.est_leve(), "{minuit:?}");
        assert!(
            proche(minuit.lune.azimut_deg, 180.0, 15.0),
            "écart d'une demi-journée de phase au plus : {minuit:?}"
        );
        let angle = minuit
            .lune
            .direction()
            .angle_between(-minuit.soleil.direction())
            .to_degrees();
        assert!(angle < 8.0, "lune opposée au soleil à {angle}°");

        // Nouvelle lune : même direction que le soleil, à quelques degrés près.
        let midi = calculer(&HeureDuMonde { jour: 0, heure: 12.0 }, &reglages);
        let angle = midi
            .lune
            .direction()
            .angle_between(midi.soleil.direction())
            .to_degrees();
        assert!(angle < 8.0, "nouvelle lune à {angle}° du soleil");
    }

    #[test]
    fn la_lune_se_leve_plus_tard_chaque_jour() {
        // Retard moyen du passage au méridien : 24 h / 29,53 ≈ 49 min par jour.
        let reglages = ReglagesCycle::default();
        let passage = |jour: u32| {
            (0..24 * 60)
                .map(|m| {
                    let h = m as f32 / 60.0;
                    (h, calculer(&HeureDuMonde { jour, heure: h }, &reglages).lune)
                })
                .max_by(|a, b| a.1.hauteur_deg.total_cmp(&b.1.hauteur_deg))
                .expect("1 440 minutes")
                .0
        };
        let mut retard = passage(101) - passage(100);
        if retard < 0.0 {
            retard += 24.0;
        }
        assert!(proche(retard, 0.81, 0.25), "retard {retard} h");
    }

    /// JPL Horizons (lune, 301), observateur 43,6° N, 0° E, altitude 0, topocentrique, sans réfraction (AIRLESS),
    /// 2026, temps TU : (jour de l'année, heure, azimut °, hauteur °, part éclairée %). Requête du 2026-12-19.
    const HORIZONS_2026: [(u32, f32, f32, f32, f32); 28] = [
        (78, 0.0, 344.678, -38.738, 1.12),   // 2026-Mar-20 00 h TU
        (78, 4.0, 50.785, -24.375, 1.69),    // 2026-Mar-20 04 h TU
        (78, 8.0, 92.694, 15.607, 2.28),     // 2026-Mar-20 08 h TU
        (78, 12.0, 149.247, 52.787, 2.79),   // 2026-Mar-20 12 h TU
        (78, 16.0, 239.315, 42.303, 3.27),   // 2026-Mar-20 16 h TU
        (78, 20.0, 284.518, 2.090, 3.91),    // 2026-Mar-20 20 h TU
        (79, 0.0, 333.021, -29.507, 4.81),   // 2026-Mar-21 00 h TU
        (171, 0.0, 279.309, -6.126, 40.30),  // 2026-Jun-21 00 h TU
        (171, 4.0, 331.134, -41.085, 42.39), // 2026-Jun-21 04 h TU
        (171, 8.0, 46.472, -35.390, 44.65),  // 2026-Jun-21 08 h TU
        (171, 12.0, 93.339, 2.630, 46.61),   // 2026-Jun-21 12 h TU
        (171, 16.0, 144.251, 38.641, 48.05), // 2026-Jun-21 16 h TU
        (171, 20.0, 220.359, 35.672, 49.25), // 2026-Jun-21 20 h TU
        (172, 0.0, 267.638, -2.764, 50.70),  // 2026-Jun-22 00 h TU
        (265, 0.0, 223.322, 16.412, 85.41),  // 2026-Sep-23 00 h TU
        (265, 4.0, 265.476, -20.416, 86.49), // 2026-Sep-23 04 h TU
        (265, 8.0, 321.886, -57.679, 87.86), // 2026-Sep-23 08 h TU
        (265, 12.0, 60.131, -47.484, 89.25), // 2026-Sep-23 12 h TU
        (265, 16.0, 104.276, -6.262, 90.36), // 2026-Sep-23 16 h TU
        (265, 20.0, 151.166, 27.770, 91.14), // 2026-Sep-23 20 h TU
        (266, 0.0, 215.974, 26.000, 91.79),  // 2026-Sep-24 00 h TU
        (354, 0.0, 256.178, 44.508, 86.20),  // 2026-Dec-21 00 h TU
        (354, 4.0, 296.220, 4.034, 87.39),   // 2026-Dec-21 04 h TU
        (354, 8.0, 342.858, -22.487, 88.91), // 2026-Dec-21 08 h TU
        (354, 12.0, 37.506, -14.272, 90.47), // 2026-Dec-21 12 h TU
        (354, 16.0, 76.857, 20.967, 91.75),  // 2026-Dec-21 16 h TU
        (354, 20.0, 125.120, 61.997, 92.63), // 2026-Dec-21 20 h TU
        (355, 0.0, 246.431, 57.055, 93.33),  // 2026-Dec-22 00 h TU
    ];

    #[test]
    fn lune_contre_horizons_2026() {
        // C-2026-12-19-E9 : solstices et équinoxes, tolérance 2° (mesuré : 0,05° au plus).
        let reglages = ReglagesCycle::default();
        assert_eq!(reglages.annee_reelle, Some(2026));
        let mut ecart_max = 0.0_f32;
        for (jour, heure, azimut, hauteur, eclaire) in HORIZONS_2026 {
            let e = calculer(&HeureDuMonde { jour, heure }, &reglages);
            let attendue = direction(hauteur, azimut);
            let ecart = e.lune.direction().angle_between(attendue).to_degrees();
            ecart_max = ecart_max.max(ecart);
            assert!(
                ecart <= 2.0,
                "jour {jour} {heure} h : {e:?} contre ({azimut}, {hauteur}), {ecart}°"
            );
            assert!(
                proche(e.eclairement_lune * 100.0, eclaire, 1.5),
                "jour {jour} {heure} h : éclairée {} % contre {eclaire} %",
                e.eclairement_lune * 100.0
            );
        }
        assert!(ecart_max <= 0.2, "écart maximal {ecart_max}°");
    }

    #[test]
    fn la_lune_est_visible_des_nuits_d_ete() {
        // Retour d'Aroun (2026-12-18) : plus de lune en été. Nuits du 21 juin au 22 septembre 2026 : la lune doit
        // être levée, soleil couché (sous −6°), au moins une heure de la nuit, une nuit sur deux au moins.
        let reglages = ReglagesCycle::default();
        let nuits = 171..265u32;
        let visibles = nuits
            .clone()
            .filter(|&jour| {
                (0..12).any(|k| {
                    let h = HeureDuMonde { jour, heure: 20.0 };
                    let mut h = h;
                    h.avancer(f64::from(k) * 0.75);
                    let e = calculer(&h, &reglages);
                    e.soleil.hauteur_deg < -6.0 && e.lune.hauteur_deg > 5.0 && e.eclairement_lune > 0.05
                })
            })
            .count();
        assert!(
            visibles * 2 >= nuits.len(),
            "{visibles} nuits sur {}",
            nuits.len()
        );
        // Pleine lune d'été (29 juin 2026, jour 179) : haute au sud vers minuit.
        let e = calculer(
            &HeureDuMonde {
                jour: 180,
                heure: 0.0,
            },
            &reglages,
        );
        assert!(e.eclairement_lune > 0.95, "{e:?}");
        assert!(
            e.lune.hauteur_deg > 15.0 && proche(e.lune.azimut_deg, 180.0, 25.0),
            "{e:?}"
        );
    }

    #[test]
    fn annee_reelle_absente_du_fichier_garde_la_fiction() {
        let r: ReglagesCycle = serde_json::from_str(
            r#"{"latitude_deg":43.6,"inclinaison_axe_deg":23.44,"jours_par_an":365,"jour_equinoxe":79.5,
                "mois_lunaire_jours":29.53059,"phase_lune_origine":0.0}"#,
        )
        .expect("ancien fichier");
        assert_eq!(r, fiction());
    }

    #[test]
    fn heure_normalisee_et_avancer() {
        let h = HeureDuMonde { jour: 3, heure: 25.5 }.normalisee();
        assert_eq!(h, HeureDuMonde { jour: 4, heure: 1.5 });
        let h = HeureDuMonde { jour: 3, heure: -1.0 }.normalisee();
        assert_eq!(h, HeureDuMonde { jour: 2, heure: 23.0 });
        let h = HeureDuMonde { jour: 0, heure: -5.0 }.normalisee();
        assert_eq!(h, HeureDuMonde { jour: 0, heure: 0.0 });
        assert_eq!(
            HeureDuMonde {
                jour: 7,
                heure: f32::NAN
            }
            .normalisee(),
            HeureDuMonde { jour: 7, heure: 12.0 }
        );

        let mut h = HeureDuMonde {
            jour: 10,
            heure: 22.0,
        };
        h.avancer(3.0);
        assert_eq!(h, HeureDuMonde { jour: 11, heure: 1.0 });
        h.avancer(-50.0);
        assert_eq!(h, HeureDuMonde { jour: 8, heure: 23.0 });
        h.avancer(f64::NAN);
        assert_eq!(h, HeureDuMonde { jour: 8, heure: 23.0 });
        h.avancer(-1e9);
        assert_eq!(h, HeureDuMonde { jour: 0, heure: 0.0 });
    }

    #[test]
    fn reglages_non_finis_sans_danger() {
        let reglages = ReglagesCycle {
            latitude_deg: f32::NAN,
            inclinaison_axe_deg: f32::INFINITY,
            jours_par_an: 0,
            jour_equinoxe: f32::NAN,
            mois_lunaire_jours: f32::NAN,
            phase_lune_origine: f32::NEG_INFINITY,
            annee_reelle: Some(i32::MAX),
        };
        for heure in [0.0, 6.0, 12.0, 23.99] {
            let e = calculer(&HeureDuMonde { jour: 123, heure }, &reglages);
            for v in [
                e.soleil.hauteur_deg,
                e.soleil.azimut_deg,
                e.lune.hauteur_deg,
                e.lune.azimut_deg,
                e.phase_lune,
                e.eclairement_lune,
            ] {
                assert!(v.is_finite(), "{e:?}");
            }
            assert!((0.0..360.0).contains(&e.soleil.azimut_deg));
            assert!((0.0..1.0).contains(&e.phase_lune));
        }
    }

    #[test]
    fn direction_dans_le_repere_mcf() {
        // Est = +X, nord = −Z, zénith = +Y.
        assert!((direction(0.0, 90.0) - Vec3::X).length() < 1e-6);
        assert!((direction(0.0, 0.0) - Vec3::NEG_Z).length() < 1e-6);
        assert!((direction(0.0, 180.0) - Vec3::Z).length() < 1e-6);
        assert!((direction(90.0, 37.0) - Vec3::Y).length() < 1e-6);
        let s = soleil(EQUINOXE, 9.0);
        assert!((s.direction().length() - 1.0).abs() < 1e-6);
        assert!(s.direction().x > 0.0, "le matin, le soleil est à l'est");
    }
}
