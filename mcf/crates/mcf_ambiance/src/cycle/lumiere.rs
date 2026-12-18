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
    /// à l'écran : le jeu prend 8 lux (lune « de jeu », ombres visibles).
    pub lune_lux: f32,
    /// Couleur de la lumière de la lune, sRGB, chaque composante dans [0, 1] (bleutée : vision de nuit).
    pub lune_couleur_srgb: [f32; 3],
    /// Vrai si la lune porte les ombres la nuit (quand le soleil ne les porte pas).
    pub ombres_lune: bool,
    /// Éclat relatif minimal de la lune ([`eclat_relatif_lune`], dans [0, 1]) pour qu'elle porte les ombres. Sous
    /// ce seuil, une ombre de lune serait invisible : les cascades restent coupées.
    pub eclat_min_ombres_lune: f32,
    /// Exposant de l'éclat de la lune selon la phase ([`eclat_relatif_lune`]), dans [0, 1]. 1 = loi d'Allen (un
    /// quartier éclaire ≈ 9 % de la pleine lune) ; 0,5 = lune « de jeu » lisible à toutes les phases (quartier
    /// ≈ 30 %, nouvelle lune ≈ 2 %) ; 0 = même lumière à toutes les phases.
    pub exposant_phase_lune: f32,
    /// Nuit lisible (caméras [`super::rendu::NuitLisibleDuCycle`]) : luminance de la lumière ambiante du ciel de
    /// nuit sans lune (étoiles, lueur de l'air et des villes), en cd/m², dans [0, 100]. Valeur « de jeu » : le vrai
    /// ciel fait ≈ 0,001 cd/m², illisible à l'écran.
    pub ciel_nuit_cd_m2: f32,
    /// Luminance ambiante ajoutée par une pleine lune levée (× éclat de la phase), en cd/m², dans [0, 100].
    pub ciel_lune_cd_m2: f32,
    /// Couleur de la lumière ambiante de nuit, sRGB, chaque composante dans [0, 1] (bleutée : vision de nuit). Sa
    /// luminance est ramenée à 1 : seule la teinte compte, la force vient des deux champs précédents.
    pub ciel_nuit_couleur_srgb: [f32; 3],
    /// Nuit lisible : exposition de nuit plafonnée (EV100, dans [[`EV100_MIN`], [`EV100_MAX`]]).
    /// Quand le soleil passe sous −10,5° avec atmosphère ou −6° sans ciel,
    /// l'exposition des caméras [`super::rendu::NuitLisibleDuCycle`] ne dépasse pas cette valeur (scène plus
    /// claire) ; transition depuis l’horizon. Sans effet si la courbe d'exposition est déjà plus basse.
    pub ev100_nuit_lisible: f32,
    /// Sans ciel : part de l'éclairement et filtre de couleur selon la hauteur de l'astre (1 à [`POINTS_MAX`]
    /// points, triés). Valeur bornée aux extrémités.
    pub courbe_sans_ciel: Vec<PointLumiere>,
    /// Exposition selon la hauteur du soleil (1 à [`POINTS_MAX`] points, triés). Valeur bornée aux extrémités.
    pub exposition: Vec<PointExposition>,
}

impl Default for ReglagesLumiereCycle {
    /// Ciel de Bevy, soleil de la Terre, lune « de jeu » (8 lux, bleutée), exposition de la démo.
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
            lune_lux: 8.0,
            lune_couleur_srgb: [0.72, 0.80, 1.0],
            ombres_lune: true,
            eclat_min_ombres_lune: 0.2,
            exposant_phase_lune: 0.5,
            ciel_nuit_cd_m2: 2.5,
            ciel_lune_cd_m2: 1.5,
            ciel_nuit_couleur_srgb: [0.60, 0.70, 1.0],
            ev100_nuit_lisible: 3.0,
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
    /// Exposition des caméras « nuit lisible » : [`LumiereCycle::ev100`] plafonnée la nuit.
    pub ev100_nuit_lisible: f32,
    /// Lumière ambiante du ciel de nuit pour les caméras « nuit lisible » (cd/m², ≥ 0 ; 0 le jour).
    pub ambiante_nuit_cd_m2: f32,
    /// Teinte de cette lumière (luminance 1).
    pub ambiante_nuit_couleur: Color,
}

/// Transition douce de 0 (`x <= bas`) à 1 (`x >= haut`) ; `x` non fini → 0.
fn lisse(bas: f32, haut: f32, x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let t = ((x - bas) / (haut - bas)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Teinte sRGB ramenée à une luminance de 1 (linéaire). Teinte noire ou non finie → blanc.
fn teinte_luminance_un(srgb: [f32; 3]) -> Color {
    let c = Color::srgb(
        finie_ou(srgb[0], 1.0).clamp(0.0, 1.0),
        finie_ou(srgb[1], 1.0).clamp(0.0, 1.0),
        finie_ou(srgb[2], 1.0).clamp(0.0, 1.0),
    )
    .to_linear();
    let y = 0.2126 * c.red + 0.7152 * c.green + 0.0722 * c.blue;
    if y > 1e-4 {
        Color::LinearRgba(LinearRgba::rgb(c.red / y, c.green / y, c.blue / y))
    } else {
        Color::WHITE
    }
}

/// Éclat « de jeu » de la lune pour sa phase : [`eclat_relatif_lune`] à la puissance
/// [`ReglagesLumiereCycle::exposant_phase_lune`], dans [0, 1].
pub fn eclat_jeu_lune(phase: f32, reglages: &ReglagesLumiereCycle) -> f32 {
    let exposant = finie_ou(reglages.exposant_phase_lune, 1.0).clamp(0.0, 1.0);
    ops::powf(eclat_relatif_lune(phase), exposant).clamp(0.0, 1.0)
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

/// À cette hauteur, la lumière diffusée de l'atmosphère ne décolore plus la scène
/// même avec le gain maximal de nuit (recette GPU du jour 172, de 18 h à 21 h).
const FIN_CREPUSCULE_DEG: f32 = -10.5;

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

    let eclat = eclat_jeu_lune(etat.phase_lune, reglages);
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
    let ev100 = finie_ou(ev100, EV100_SANS_COURBE).clamp(EV100_MIN, EV100_MAX);

    // Nuit lisible : 1 quand le soleil est sous −6°, 0 au-dessus de l'horizon.
    let nuit = 1.0 - lisse(-6.0, 0.0, etat.soleil.hauteur_deg);
    let plafond = finie_ou(reglages.ev100_nuit_lisible, ev100).clamp(EV100_MIN, EV100_MAX);
    let mut ev100_nuit_lisible = ev100 - nuit * (ev100 - plafond).max(0.0);
    // Le ciel physique continue de diffuser après le coucher. La courbe de la caméra
    // part de l'exposition à l'horizon et rejoint le plafond une fois la diffusion
    // estompée. Garder la courbe sans ciel et les réglages sans gain nocturne.
    let h = etat.soleil.hauteur_deg;
    if reglages.couleur_par_le_ciel && (FIN_CREPUSCULE_DEG..0.0).contains(&h) && ev100 > plafond {
        let horizon = exposition_horizon(reglages);
        let transition = lisse(FIN_CREPUSCULE_DEG, 0.0, h);
        let plancher = plafond + (horizon - plafond) * transition;
        // Si une courbe personnalisée atteint déjà le plafond, annuler le
        // retard progressivement pour ne pas sauter au point de croisement.
        ev100_nuit_lisible = ev100_nuit_lisible.max(plancher.min(ev100 + (ev100 - plafond)));
    }
    // Ciel éclairé par la lune : même fondu à l'horizon que les étoiles qu'elle efface.
    let lune_levee = lisse(-2.0, 5.0, etat.lune.hauteur_deg);
    let ciel = finie_ou(reglages.ciel_nuit_cd_m2, 0.0).clamp(0.0, 100.0)
        + finie_ou(reglages.ciel_lune_cd_m2, 0.0).clamp(0.0, 100.0) * eclat * lune_levee;
    LumiereCycle {
        soleil,
        lune,
        ev100,
        ev100_nuit_lisible,
        ambiante_nuit_cd_m2: nuit * ciel,
        ambiante_nuit_couleur: teinte_luminance_un(reglages.ciel_nuit_couleur_srgb),
    }
}

fn exposition_horizon(reglages: &ReglagesLumiereCycle) -> f32 {
    let ev = interpoler(&reglages.exposition, 0.0, |p| p.hauteur_soleil_deg, |p| [p.ev100])
        .map_or(EV100_SANS_COURBE, |[ev]| ev);
    finie_ou(ev, EV100_SANS_COURBE).clamp(EV100_MIN, EV100_MAX)
}

/// Hauteur du soleil (degrés) sous laquelle la lumière du ciel (`AtmosphereEnvironmentMapLight`) est éteinte.
pub const HAUTEUR_CIEL_ETEINT_DEG: f32 = -8.0;

/// Intensité à donner à l'`AtmosphereEnvironmentMapLight` d'une caméra d'exposition `ev100_camera`, pour un soleil à
/// `hauteur_soleil_deg` (E6-3, 2026-12-15). Le jour : 1 (lumière du ciel de Bevy, inchangée).
///
/// Sous l'horizon, la carte d'environnement du ciel de Bevy reste presque aussi claire qu'au coucher (le soleil garde
/// son éclairement hors atmosphère), alors que l'exposition descend de ≈ 9 à 3 EV : le sol était 60 fois trop
/// éclairé, blanc, sous un ciel noir (image « négative » vue par Aroun à 18 h 30). Ici, la lumière du ciel
/// compense la baisse de l'exposition depuis l'horizon (même clarté à l'écran qu'au coucher), puis s'éteint en
/// douceur jusqu'à [`HAUTEUR_CIEL_ETEINT_DEG`]. La nuit, la lumière vient de la lune et de la lumière ambiante
/// « nuit lisible ». Valeur dans [0, 1] ; entrée non finie : 0 sous l'horizon, 1 sinon.
pub fn intensite_environnement(
    hauteur_soleil_deg: f32,
    ev100_camera: f32,
    reglages: &ReglagesLumiereCycle,
) -> f32 {
    if !hauteur_soleil_deg.is_finite() {
        return 0.0;
    }
    if hauteur_soleil_deg >= 0.0 {
        return 1.0;
    }
    let ev_horizon = exposition_horizon(reglages);
    let ev = finie_ou(ev100_camera, ev_horizon).clamp(EV100_MIN, EV100_MAX);
    let compensation = ops::exp2(ev - ev_horizon).min(1.0);
    (compensation * lisse(HAUTEUR_CIEL_ETEINT_DEG, 0.0, hauteur_soleil_deg)).clamp(0.0, 1.0)
}

/// Point de la courbe d'étalonnage ([`ReglagesEtalonnage`]) : réglage de l'image pour un soleil à `hauteur_soleil_deg`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointEtalonnage {
    /// Hauteur du soleil en degrés, dans [−90, 90]. Points triés par hauteur strictement croissante.
    pub hauteur_soleil_deg: f32,
    /// Décalage d'exposition (EV), dans [−3, 3], ajouté à l'exposition de la caméra.
    pub exposition_ev: f32,
    /// Température (décalage de la chromaticité x), dans [−0,3, 0,3] : positive = plus chaud (rouge).
    pub temperature: f32,
    /// Teinte (décalage de la chromaticité y), dans [−0,3, 0,3] : positive = plus magenta.
    pub teinte: f32,
    /// Saturation, dans [0, 2] : 1 = inchangée.
    pub saturation: f32,
    /// Contraste, dans [0, 2] : 1 = inchangé.
    pub contraste: f32,
}

/// Étalonnage de l'image selon la hauteur du soleil (C-2026-12-15-N4, ton chaud « Vice City ») : couchers et
/// levers dorés, crépuscule rose et contrasté, midi à peine réchauffé, nuit neutre (la teinte bleue de la nuit vient
/// de la lune et de la lumière ambiante). Ressource à part de [`ReglagesLumiereCycle`] : les fichiers d'ambiance
/// existants restent valides.
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReglagesEtalonnage {
    /// 1 à [`POINTS_MAX`] points, triés. Valeur bornée aux extrémités. Vide : aucun étalonnage.
    pub courbe: Vec<PointEtalonnage>,
}

impl Default for ReglagesEtalonnage {
    fn default() -> Self {
        let p =
            |hauteur_soleil_deg, exposition_ev, temperature, teinte, saturation, contraste| PointEtalonnage {
                hauteur_soleil_deg,
                exposition_ev,
                temperature,
                teinte,
                saturation,
                contraste,
            };
        Self {
            courbe: vec![
                // Nuit (dès −10°, 19 h d'équinoxe) : neutre, la nuit lisible d'Engine reste telle quelle.
                p(-10.0, 0.0, 0.0, 0.0, 1.0, 1.0),
                // Heure bleue : rose, nettement moins d'exposition (le crépuscule était laiteux ; réglé à l'écran,
                // 18 h 30 d'équinoxe, soleil à −5,4°).
                p(-6.0, -1.2, 0.0, 0.02, 1.1, 1.12),
                // Soleil juste couché (18 h 30 d'Aroun) : l'image la plus « chaude », plus sombre et contrastée.
                p(-2.0, -0.9, 0.05, 0.015, 1.2, 1.12),
                // Heure dorée. Lever (7 h) moins brûlé : moins chaud et un peu plus sombre (réglé à l'écran avec
                // `MCF_ETALONNAGE`, 2026-12-15 ; avant : 3° = −0,5 EV, 0,06 ; 10° = −0,2 EV, 0,035).
                p(3.0, -0.8, 0.03, 0.006, 1.12, 1.08),
                p(10.0, -0.35, 0.02, 0.0, 1.08, 1.05),
                // Jour : à peine plus chaud et plus vif que l'image physique.
                p(25.0, 0.0, 0.012, 0.0, 1.06, 1.04),
                p(50.0, 0.0, 0.008, 0.0, 1.05, 1.03),
            ],
        }
    }
}

/// Étalonnage à appliquer pour un soleil à `hauteur_soleil_deg` : sortie de [`etalonner`], valeurs bornées.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Etalonnage {
    /// Décalage d'exposition (EV).
    pub exposition_ev: f32,
    /// Température (chromaticité x).
    pub temperature: f32,
    /// Teinte (chromaticité y).
    pub teinte: f32,
    /// Saturation.
    pub saturation: f32,
    /// Contraste.
    pub contraste: f32,
}

impl Etalonnage {
    /// Aucun changement de l'image.
    pub const NEUTRE: Self = Self {
        exposition_ev: 0.0,
        temperature: 0.0,
        teinte: 0.0,
        saturation: 1.0,
        contraste: 1.0,
    };
}

/// Étalonnage pour un soleil à `hauteur_soleil_deg`. Calcul pur, sans allocation. Courbe vide ou entrée non finie :
/// valeurs du premier point ou [`Etalonnage::NEUTRE`] ; chaque valeur est bornée à sa plage.
pub fn etalonner(hauteur_soleil_deg: f32, reglages: &ReglagesEtalonnage) -> Etalonnage {
    let Some([e, t, n, s, c]) = interpoler(
        &reglages.courbe,
        hauteur_soleil_deg,
        |p| p.hauteur_soleil_deg,
        |p| {
            [
                p.exposition_ev,
                p.temperature,
                p.teinte,
                p.saturation,
                p.contraste,
            ]
        },
    ) else {
        return Etalonnage::NEUTRE;
    };
    Etalonnage {
        exposition_ev: finie_ou(e, 0.0).clamp(-3.0, 3.0),
        temperature: finie_ou(t, 0.0).clamp(-0.3, 0.3),
        teinte: finie_ou(n, 0.0).clamp(-0.3, 0.3),
        saturation: finie_ou(s, 1.0).clamp(0.0, 2.0),
        contraste: finie_ou(c, 1.0).clamp(0.0, 2.0),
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
        assert!((nuit.lune.lux - 8.0).abs() < 1e-4);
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
    fn lune_de_jeu_visible_a_toutes_les_phases() {
        let r = ReglagesLumiereCycle::default();
        // Pleine lune : l'éclairement du réglage. Quartier : ≈ 30 % (exposant 0,5), pas 9 %.
        assert!((eclairer(&etat(-30.0, 40.0, 0.5), &r).lune.lux - 8.0).abs() < 1e-4);
        let quartier = eclairer(&etat(-30.0, 40.0, 0.25), &r).lune.lux / 8.0;
        assert!((0.25..0.36).contains(&quartier), "{quartier}");
        // Exposant 1 : loi d'Allen. Exposant 0 : même lumière à toutes les phases.
        let allen = ReglagesLumiereCycle {
            exposant_phase_lune: 1.0,
            ..default()
        };
        let quartier = eclairer(&etat(-30.0, 40.0, 0.25), &allen).lune.lux / 8.0;
        assert!((0.07..0.12).contains(&quartier), "{quartier}");
        let plate = ReglagesLumiereCycle {
            exposant_phase_lune: 0.0,
            ..default()
        };
        assert!((eclairer(&etat(-30.0, 40.0, 0.25), &plate).lune.lux - 8.0).abs() < 1e-4);
    }

    #[test]
    fn nuit_lisible_plancher_bleute_et_exposition_plafonnee() {
        let r = ReglagesLumiereCycle::default();
        // Jour : ni lumière ambiante ni changement d'exposition.
        let jour = eclairer(&etat(30.0, 40.0, 0.5), &r);
        assert_eq!(jour.ambiante_nuit_cd_m2, 0.0);
        assert_eq!(jour.ev100_nuit_lisible, jour.ev100);
        // Nuit sans lune : le plancher du ciel seul. Pleine lune levée : plancher + lune.
        let sans_lune = eclairer(&etat(-30.0, -20.0, 0.0), &r);
        assert!((sans_lune.ambiante_nuit_cd_m2 - 2.5).abs() < 1e-4);
        let pleine = eclairer(&etat(-30.0, 40.0, 0.5), &r);
        assert!((pleine.ambiante_nuit_cd_m2 - 4.0).abs() < 1e-4);
        // Nouvelle lune levée : presque rien de plus que le plancher.
        let nouvelle = eclairer(&etat(-30.0, 40.0, 0.0), &r);
        assert!(nouvelle.ambiante_nuit_cd_m2 - 2.5 < 0.2, "{nouvelle:?}");
        // Exposition plafonnée la nuit (courbe 4, plafond 3), pas au-dessus de l'horizon.
        assert!((pleine.ev100_nuit_lisible - 3.0).abs() < 1e-4);
        assert_eq!(pleine.ev100, 4.0);
        // Teinte bleutée de luminance 1.
        let c = pleine.ambiante_nuit_couleur.to_linear();
        assert!(c.blue > c.red, "{c:?}");
        let y = 0.2126 * c.red + 0.7152 * c.green + 0.0722 * c.blue;
        assert!((y - 1.0).abs() < 1e-3, "{y}");
        // Transition sans saut du coucher à la nuit.
        let mut avant: Option<LumiereCycle> = None;
        for i in 0..=100 {
            let l = eclairer(&etat(2.0 - i as f32 * 0.1, -20.0, 0.0), &r);
            if let Some(a) = avant {
                assert!((l.ambiante_nuit_cd_m2 - a.ambiante_nuit_cd_m2).abs() < 0.2);
                assert!((l.ev100_nuit_lisible - a.ev100_nuit_lisible).abs() < 0.4);
            }
            avant = Some(l);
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
            exposant_phase_lune: f32::NAN,
            ciel_nuit_cd_m2: f32::INFINITY,
            ciel_lune_cd_m2: f32::NAN,
            ciel_nuit_couleur_srgb: [f32::NAN, 0.0, f32::INFINITY],
            ev100_nuit_lisible: f32::NAN,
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
            assert!((EV100_MIN..=EV100_MAX).contains(&l.ev100_nuit_lisible), "{l:?}");
            assert!(
                l.ambiante_nuit_cd_m2.is_finite() && l.ambiante_nuit_cd_m2 >= 0.0,
                "{l:?}"
            );
            let a = l.ambiante_nuit_couleur.to_linear();
            assert!(
                [a.red, a.green, a.blue]
                    .iter()
                    .all(|x| x.is_finite() && *x >= 0.0),
                "{a:?}"
            );
            let c = l.soleil.couleur.to_srgba();
            assert!(
                [c.red, c.green, c.blue].iter().all(|x| (0.0..=1.0).contains(x)),
                "{c:?}"
            );
        }
    }

    #[test]
    fn le_retard_disparait_sans_saut_sur_une_exposition_personnalisee() {
        let r = ReglagesLumiereCycle {
            ev100_nuit_lisible: 6.0,
            ..default()
        };
        // La courbe de base franchit 6 EV à −4°, pendant le crépuscule.
        let mut precedent = None;
        for i in -401..=-399 {
            let l = eclairer(&etat(i as f32 * 0.01, -20.0, 0.0), &r);
            if l.ev100 <= 6.0 {
                assert_eq!(l.ev100_nuit_lisible, l.ev100);
            }
            if let Some(ev) = precedent {
                assert!(f32::abs(l.ev100_nuit_lisible - ev) < 0.02);
            }
            precedent = Some(l.ev100_nuit_lisible);
        }
    }

    #[test]
    fn soiree_du_jour_172_par_quart_d_heure() {
        let r = ReglagesLumiereCycle::default();
        let mut avant = EV100_MAX;
        println!("heure,hauteur_deg,ev_avant,ev_apres,ambiante_cd_m2,environnement");
        for quart in 72..=84 {
            let heure = quart as f32 / 4.0;
            let etat = calculer(&HeureDuMonde { jour: 172, heure }, &ReglagesCycle::default());
            let h = etat.soleil.hauteur_deg;
            let l = eclairer(&etat, &r);
            let ancien = eclairer(&etat, &sans_ciel()).ev100_nuit_lisible;
            let ev = l.ev100_nuit_lisible;
            let ciel = intensite_environnement(h, ev, &r);
            println!(
                "{heure:.2},{h:.4},{ancien:.4},{ev:.4},{:.4},{ciel:.6}",
                l.ambiante_nuit_cd_m2
            );
            assert!(ev <= avant && ev >= ancien && ev - ancien <= 3.5);
            if !(FIN_CREPUSCULE_DEG..0.0).contains(&h) {
                assert_eq!(ev, ancien);
            }
            if quart == 80 {
                assert!((7.4..7.8).contains(&ev) && l.ambiante_nuit_cd_m2 > 1.0 && ciel > 0.0);
            }
            assert_eq!(l.soleil.lux, r.soleil_lux);
            assert_eq!(l.soleil.couleur, Color::srgb(1.0, 1.0, 1.0));
            avant = ev;
        }
    }

    #[test]
    fn lumiere_du_ciel_compensee_puis_eteinte_sous_l_horizon() {
        let r = ReglagesLumiereCycle::default();
        let i = |h: f32| {
            let l = eclairer(&etat(h, -20.0, 0.0), &r);
            intensite_environnement(h, l.ev100_nuit_lisible, &r)
        };
        // Jour : inchangée.
        for h in [0.0, 0.1, 10.0, 60.0] {
            assert_eq!(i(h), 1.0, "{h}");
        }
        // Sous l'horizon : la clarté à l'écran (intensité / 2^EV) ne dépasse jamais celle du coucher.
        let ecran = |h: f32| {
            let l = eclairer(&etat(h, -20.0, 0.0), &r);
            i(h) / ops::exp2(l.ev100_nuit_lisible)
        };
        let coucher = ecran(0.0);
        let mut avant = i(0.0);
        for k in 1..=200 {
            let h = -k as f32 * 0.05;
            assert!(ecran(h) <= coucher * 1.0001, "{h} : {} > {coucher}", ecran(h));
            // Décroissante et sans saut (0,05° ≈ 12 s de jeu).
            assert!(
                i(h) <= avant + 1e-6 && avant - i(h) < 0.05,
                "{h} : {avant} → {}",
                i(h)
            );
            avant = i(h);
        }
        assert_eq!(i(HAUTEUR_CIEL_ETEINT_DEG), 0.0);
        assert_eq!(i(-40.0), 0.0);
        // Entrées non finies.
        assert_eq!(intensite_environnement(f32::NAN, 3.0, &r), 0.0);
        assert!((0.0..=1.0).contains(&intensite_environnement(-2.0, f32::NAN, &r)));
    }

    #[test]
    fn etalonnage_chaud_au_coucher_neutre_la_nuit() {
        let r = ReglagesEtalonnage::default();
        let nuit = etalonner(-40.0, &r);
        assert_eq!(nuit, Etalonnage::NEUTRE);
        let couche = etalonner(-2.0, &r);
        let midi = etalonner(60.0, &r);
        assert!(couche.temperature > midi.temperature * 3.0, "{couche:?} {midi:?}");
        assert!(
            couche.exposition_ev < -0.5,
            "crépuscule moins laiteux : {couche:?}"
        );
        assert!(couche.contraste > 1.05 && couche.saturation > 1.1);
        assert_eq!(midi.exposition_ev, 0.0);
        // Sans saut : 0,05° ≈ 12 s de jeu.
        let mut avant = etalonner(-20.0, &r);
        for k in 0..=1400 {
            let e = etalonner(-20.0 + k as f32 * 0.05, &r);
            assert!((e.exposition_ev - avant.exposition_ev).abs() < 0.02, "{k}");
            assert!((e.temperature - avant.temperature).abs() < 0.002, "{k}");
            avant = e;
        }
        // Courbe vide, entrées et réglages absurdes : bornés.
        assert_eq!(
            etalonner(10.0, &ReglagesEtalonnage { courbe: Vec::new() }),
            Etalonnage::NEUTRE
        );
        let absurde = ReglagesEtalonnage {
            courbe: vec![PointEtalonnage {
                hauteur_soleil_deg: 0.0,
                exposition_ev: f32::INFINITY,
                temperature: f32::NAN,
                teinte: 9.0,
                saturation: -1.0,
                contraste: f32::NAN,
            }],
        };
        let e = etalonner(f32::NAN, &absurde);
        assert_eq!(
            e,
            Etalonnage {
                exposition_ev: 0.0,
                temperature: 0.0,
                teinte: 0.3,
                saturation: 0.0,
                contraste: 1.0
            }
        );
    }

    /// E6-3 (crépuscule « négatif » d'Aroun à 18 h 30) : sur 24 h, à plusieurs jours de l'année, avec et sans le
    /// ciel de Bevy, aucune couleur ni éclairement négatif ou NaN, et une exposition sans saut.
    #[test]
    fn toute_la_journee_couleurs_finies_et_positives() {
        let cycle = ReglagesCycle::default();
        for reglages in [ReglagesLumiereCycle::default(), sans_ciel()] {
            for jour in [0, 79, 172, 266, 355] {
                let mut avant: Option<LumiereCycle> = None;
                for minute in 0..24 * 60 {
                    let h = HeureDuMonde {
                        jour,
                        heure: minute as f32 / 60.0,
                    };
                    let l = eclairer(&calculer(&h, &cycle), &reglages);
                    let ou = format!("jour {jour}, {minute} min : {l:?}");
                    for astre in [l.soleil, l.lune] {
                        assert!(astre.lux.is_finite() && astre.lux >= 0.0, "{ou}");
                        let c = astre.couleur.to_linear();
                        assert!(
                            [c.red, c.green, c.blue]
                                .iter()
                                .all(|x| x.is_finite() && (0.0..=1.0).contains(x)),
                            "{ou}"
                        );
                    }
                    let a = l.ambiante_nuit_couleur.to_linear();
                    assert!(
                        [a.red, a.green, a.blue]
                            .iter()
                            .all(|x| x.is_finite() && *x >= 0.0),
                        "{ou}"
                    );
                    assert!(
                        l.ambiante_nuit_cd_m2.is_finite() && l.ambiante_nuit_cd_m2 >= 0.0,
                        "{ou}"
                    );
                    assert!((EV100_MIN..=EV100_MAX).contains(&l.ev100), "{ou}");
                    assert!((EV100_MIN..=EV100_MAX).contains(&l.ev100_nuit_lisible), "{ou}");
                    let hauteur = calculer(&h, &cycle).soleil.hauteur_deg;
                    let ciel = intensite_environnement(hauteur, l.ev100_nuit_lisible, &reglages);
                    assert!((0.0..=1.0).contains(&ciel), "{ou}");
                    if let Some(a) = avant {
                        // Le soleil bouge de ≈ 0,25° par minute : pas de saut d'exposition d'une minute à l'autre.
                        assert!((l.ev100 - a.ev100).abs() < 0.3, "{ou}");
                        assert!((l.ev100_nuit_lisible - a.ev100_nuit_lisible).abs() < 0.3, "{ou}");
                    }
                    avant = Some(l);
                }
            }
        }
    }
}
