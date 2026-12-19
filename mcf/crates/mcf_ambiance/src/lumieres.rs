//! Lumières locales (consigne C-2026-12-11-LUMIERE, étape 1 ; `mcf/docs/ambiance.md`, brique 2) : lampadaires,
//! enseignes et néons.
//!
//! - [`Motif`] : allumage d'une lumière ou d'un tube dans le temps (fixe, clignotant, tube fatigué qui coupe par
//!   salves, tube mourant). Déterministe : même graine = même motif sur toutes les machines (rejouable pour une
//!   mesure, identique pour tous les joueurs).
//! - [`LumiereLocale`] : sur une entité qui porte une `PointLight` ou une `SpotLight`. Le moteur règle son intensité
//!   (motif × fondu de distance) et, si elle est candidate, son ombre (budget [`BudgetOmbres`] : les plus proches de
//!   la caméra seulement).
//! - [`TubeLumineux`] : la partie émissive (tube, lettre, lanterne) liée à sa lumière. Elle change de matériau
//!   seulement quand elle s'allume ou s'éteint (deux matériaux préparés à l'avance) : aucun matériau modifié à chaque
//!   image. Un tube peut avoir son propre motif (une lettre qui meurt dans une enseigne).
//!
//! Au loin, la lumière s'efface par un fondu (pas de saut) ; le tube émissif reste visible et le bloom fait le halo.
//!
//! Cycle jour / nuit (lot 3c) : [`AllumageDeNuit`] à côté d'une [`LumiereLocale`] l'éteint le jour, selon la hauteur
//! du soleil et les seuils de [`ReglagesAllumage`] (fichier d'ambiance). Le soleil est calculé depuis
//! [`crate::cycle::HeureDuMonde`] dans la même image : pas d'image de retard.

use crate::melange;
use crate::particules::lisse;
use bevy::math::ops;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Période la plus courte d'un clignotement (s) : en dessous, l'œil voit un scintillement, pas un clignotement.
pub const PERIODE_MIN_S: f32 = 0.1;
/// Salves de coupures par minute, au plus, pour un tube fatigué.
pub const SALVES_MAX_PAR_MIN: f32 = 30.0;
/// Durée d'un créneau dans une salve de coupures (s).
const CRENEAU_SALVE_S: f64 = 0.05;
/// Fenêtre de tirage des salves (s) : au plus une salve par fenêtre.
const FENETRE_SALVE_S: f64 = 4.0;
/// Durée d'une salve (s).
const SALVE_S: f64 = 0.7;
/// Tube mourant : fenêtre de tirage (s), durée d'un sursaut (s), créneau dans le sursaut (s).
const FENETRE_MOURANT_S: f64 = 2.5;
const SURSAUT_S: f64 = 0.9;
const CRENEAU_MOURANT_S: f64 = 0.06;

/// Allumage dans le temps. Toujours lu à travers [`Motif::borne`] (fait par [`Motif::allume`]).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Motif {
    /// Toujours allumé.
    #[default]
    Fixe,
    /// Clignotement régulier (enseigne « OPEN », flèche). Période bornée à [`PERIODE_MIN_S`] .. 60 s.
    Clignotant {
        /// Durée d'un cycle allumé + éteint (s).
        periode_s: f32,
        /// Part du cycle passée allumée (0 à 1).
        part_allumee: f32,
    },
    /// Tube fatigué : allumé la plupart du temps, coupé par salves brèves et irrégulières.
    Panne {
        /// Salves par minute en moyenne (0 à [`SALVES_MAX_PAR_MIN`]).
        salves_par_min: f32,
    },
    /// Tube mourant : éteint la plupart du temps, il se rallume par sursauts.
    Mourant,
}

fn fini(v: f32, min: f32, max: f32, defaut: f32) -> f32 {
    if v.is_finite() { v.clamp(min, max) } else { defaut }
}

/// Tirage stable dans [0, 1[ pour (graine, canal, indice).
fn tirage(graine: u32, canal: u64, indice: u64) -> f64 {
    let h = melange(melange(u64::from(graine) << 8 | canal) ^ indice);
    (h >> 11) as f64 / (1u64 << 53) as f64
}

impl Motif {
    /// Copie dont chaque valeur est dans ses bornes (non fini → valeur par défaut).
    pub fn borne(self) -> Self {
        match self {
            Self::Clignotant {
                periode_s,
                part_allumee,
            } => Self::Clignotant {
                periode_s: fini(periode_s, PERIODE_MIN_S, 60.0, 1.0),
                part_allumee: fini(part_allumee, 0.0, 1.0, 0.5),
            },
            Self::Panne { salves_par_min } => Self::Panne {
                salves_par_min: fini(salves_par_min, 0.0, SALVES_MAX_PAR_MIN, 3.0),
            },
            autre => autre,
        }
    }

    /// Allumé à l'instant `t` (s) ? `t` non fini ou négatif → instant 0.
    pub fn allume(self, t: f64, graine: u32) -> bool {
        let t = if t.is_finite() { t.max(0.0) } else { 0.0 };
        match self.borne() {
            Self::Fixe => true,
            Self::Clignotant {
                periode_s,
                part_allumee,
            } => {
                // Décalage tiré de la graine : deux enseignes voisines ne clignotent pas ensemble.
                let phase = (t / f64::from(periode_s) + tirage(graine, 1, 0)).fract();
                phase < f64::from(part_allumee)
            }
            Self::Panne { salves_par_min } => {
                let k = (t / FENETRE_SALVE_S).floor();
                let ki = k as u64;
                let probabilite = f64::from(salves_par_min) * FENETRE_SALVE_S / 60.0;
                if tirage(graine, 2, ki) >= probabilite {
                    return true;
                }
                let debut = k * FENETRE_SALVE_S + tirage(graine, 3, ki) * (FENETRE_SALVE_S - SALVE_S);
                if t < debut || t >= debut + SALVE_S {
                    return true;
                }
                let j = ((t - debut) / CRENEAU_SALVE_S) as u64;
                tirage(graine, 4, ki << 8 | j) >= 0.55
            }
            Self::Mourant => {
                let k = (t / FENETRE_MOURANT_S).floor();
                let ki = k as u64;
                if tirage(graine, 5, ki) >= 0.6 {
                    return false;
                }
                let debut = k * FENETRE_MOURANT_S + tirage(graine, 6, ki) * (FENETRE_MOURANT_S - SURSAUT_S);
                if t < debut || t >= debut + SURSAUT_S {
                    return false;
                }
                let j = ((t - debut) / CRENEAU_MOURANT_S) as u64;
                tirage(graine, 7, ki << 8 | j) < 0.55
            }
        }
    }
}

/// Facteur de fondu à la distance `d` (m) : 1 jusqu'à `plein_m`, 0 au-delà de `coupe_m`, Hermite entre les deux.
/// Bornes non finies ou inversées → 1 (pas de fondu). `d` non fini → 0.
pub fn fondu(d: f32, [plein_m, coupe_m]: [f32; 2]) -> f32 {
    if !(plein_m.is_finite() && coupe_m.is_finite()) || coupe_m <= plein_m {
        return 1.0;
    }
    if !d.is_finite() {
        return 0.0;
    }
    1.0 - lisse(plein_m, coupe_m, d)
}

/// Lumière locale gérée par le moteur. À poser sur une entité qui porte une `PointLight` ou une `SpotLight`.
#[derive(Component, Debug, Clone, PartialEq)]
#[require(EtatLumiere, EtatZoneLumiere)]
pub struct LumiereLocale {
    /// Intensité Bevy (lm) allumée et proche. Spot : déjà convertie pour le cône par l'appelant.
    pub intensite: f32,
    /// Allumage dans le temps.
    pub motif: Motif,
    /// Graine du motif.
    pub graine: u32,
    /// Fondu de distance `[pleine, éteinte]` (m) depuis la caméra ; `None` = aucun fondu.
    pub fondu_m: Option<[f32; 2]>,
    /// Candidate au budget d'ombres : le moteur lui donne une ombre si elle est parmi les plus proches.
    pub candidate_ombre: bool,
}

impl LumiereLocale {
    /// Lumière fixe, sans fondu, sans ombre gérée.
    pub fn new(intensite: f32) -> Self {
        Self {
            intensite,
            motif: Motif::Fixe,
            graine: 0,
            fondu_m: None,
            candidate_ombre: false,
        }
    }

    /// Avec un motif d'allumage.
    pub fn motif(mut self, motif: Motif, graine: u32) -> Self {
        self.motif = motif;
        self.graine = graine;
        self
    }

    /// Avec un fondu de distance.
    pub fn fondu(mut self, plein_m: f32, coupe_m: f32) -> Self {
        self.fondu_m = Some([plein_m, coupe_m]);
        self
    }

    /// Candidate au budget d'ombres.
    pub fn avec_ombre(mut self) -> Self {
        self.candidate_ombre = true;
        self
    }

    /// Intensité Bevy (lm) pour un état d'allumage et une distance à la caméra (m). Jamais négative ni non finie.
    pub fn intensite_a(&self, allumee: bool, distance_m: f32) -> f32 {
        if !allumee {
            return 0.0;
        }
        let base = fini(self.intensite, 0.0, 1.0e9, 0.0);
        base * self.fondu_m.map_or(1.0, |f| fondu(distance_m, f))
    }
}

/// État calculé d'une [`LumiereLocale`] (lu par les tubes et le diagnostic).
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct EtatLumiere {
    /// Allumée selon son motif (avant le fondu).
    pub allumee: bool,
    /// Distance à la caméra (m).
    pub distance_m: f32,
    /// A une ombre (choisie par le budget).
    pub ombre: bool,
}

/// Pièce ou étage fermé pour la lumière (C-2026-12-19-E5, a) : boîte de demi-taille [`ZoneLumieres::demi_taille`]
/// centrée sur l'entité, orientée et placée par son `GlobalTransform` (échelle comprise).
///
/// Une [`LumiereLocale`] dont la position est dans une zone éclaire seulement quand la caméra est dans la même zone.
/// Caméra hors de toute zone (dehors) : la lumière éclaire si la zone est [`ZoneLumieres::visible_dehors`]. Une
/// lumière hors de toute zone éclaire toujours. Le passage d'une zone à l'autre est un fondu de
/// [`FONDU_ZONE_S`] (pas de saut).
///
/// Pourquoi : un point lumineux de Bevy sans ombre éclaire tous les maillages de sa portée, à travers murs et
/// dalles (`RenderLayers` filtre la vue et les ombres, pas les maillages éclairés). Essai de la banque : les lampes
/// des sous-sols éclairaient le hall, celles du hall le sol de la salle des coffres. Une zone par étage coupe la
/// lumière d'une dalle à l'autre ; une zone par pièce la coupe aussi d'un mur à l'autre.
///
/// Zones voisines (E5, e) : une zone déclare ses voisines ([`ZoneLumieres::voisines`] : escalier, porte, trémie).
/// Caméra dans une zone : les lampes de ses voisines restent allumées (un joueur en haut d'un escalier voit le niveau
/// du dessous éclairé). Le lien vaut dans les deux sens : il suffit qu'une des deux zones déclare l'autre. Le budget
/// d'ombres reste global.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct ZoneLumieres {
    /// Demi-taille de la boîte (m, repère local).
    pub demi_taille: Vec3,
    /// Priorité quand deux zones contiennent le même point : la plus haute gagne (à égalité : la plus petite).
    pub priorite: i32,
    /// Ses lumières éclairent quand la caméra est dehors (étage à fenêtres : oui ; sous-sol : non).
    pub visible_dehors: bool,
    /// Zones vues depuis celle-ci (escalier, porte, trémie) : leurs lampes restent allumées. Lien dans les deux sens.
    pub voisines: Vec<Entity>,
    /// Facteur de la lumière ambiante quand la caméra est dans la zone (E5, d), 0 à 1 : 1 = aucun changement ;
    /// sous-sol sans fenêtre = valeur basse (pas de lumière du ciel). Fondu [`FONDU_ZONE_S`].
    pub ambiante: f32,
}

impl ZoneLumieres {
    /// Zone de demi-taille `demi_taille`, priorité 0, visible du dehors.
    pub fn new(demi_taille: Vec3) -> Self {
        Self {
            demi_taille,
            priorite: 0,
            visible_dehors: true,
            voisines: Vec::new(),
            ambiante: 1.0,
        }
    }

    /// Facteur de l'ambiante dans la zone, borné à 0 à 1 (valeur non finie : 1).
    pub fn facteur_ambiante(&self) -> f32 {
        fini(self.ambiante, 0.0, 1.0, 1.0)
    }

    /// Avec des zones voisines.
    pub fn voisines(mut self, voisines: impl IntoIterator<Item = Entity>) -> Self {
        self.voisines.extend(voisines);
        self
    }

    /// Le point (repère local de la boîte) est dedans, bords compris. Entrée non finie : dehors.
    pub fn contient_local(&self, local: Vec3) -> bool {
        let demi = self.demi_taille.abs();
        local.is_finite() && demi.is_finite() && local.abs().cmple(demi).all()
    }

    fn volume(&self) -> f32 {
        let d = self.demi_taille.abs();
        d.x * d.y * d.z
    }
}

/// Durée du fondu d'une lumière qui entre dans sa zone ou en sort (s, 95 % de l'écart).
pub const FONDU_ZONE_S: f32 = 0.4;

/// Zone qui contient un point du monde : la plus haute priorité, à égalité la plus petite, puis la première.
/// `zones` = (clé, zone, transformation monde). Renvoie la clé et la zone.
pub fn zone_du_point<'a, K>(
    point: Vec3,
    zones: impl IntoIterator<Item = (K, &'a ZoneLumieres, &'a GlobalTransform)>,
) -> Option<(K, &'a ZoneLumieres)> {
    let mut meilleure: Option<(K, &'a ZoneLumieres)> = None;
    for (cle, zone, global) in zones {
        let local = global.affine().inverse().transform_point3(point);
        if !zone.contient_local(local) {
            continue;
        }
        let meilleure_que = |(_, m): &(K, &ZoneLumieres)| {
            zone.priorite > m.priorite || (zone.priorite == m.priorite && zone.volume() < m.volume())
        };
        if meilleure.as_ref().is_none_or(meilleure_que) {
            meilleure = Some((cle, zone));
        }
    }
    meilleure
}

/// Part de lumière voulue (0 ou 1) : `lumiere` = zone de la lumière (clé, visible du dehors), `camera` = zones vues
/// par la caméra (la sienne et ses voisines, [`zones_vues`]) ; `None` = caméra dehors. Lumière hors zone : 1. Zone
/// vue : 1. Caméra dehors : selon « visible du dehors ». Autre zone : 0.
pub fn cible_zone<K: PartialEq>(lumiere: Option<(K, bool)>, camera: Option<&[K]>) -> f32 {
    match (lumiere, camera) {
        (None, _) => 1.0,
        (Some((_, dehors)), None) => {
            if dehors {
                1.0
            } else {
                0.0
            }
        }
        (Some((zl, _)), Some(vues)) => {
            if vues.contains(&zl) {
                1.0
            } else {
                0.0
            }
        }
    }
}

/// Zones vues depuis la zone `camera` : elle-même, ses voisines, et les zones qui la déclarent voisine. Résultat dans
/// `vues` (vidé d'abord ; sans doublon). `zones` = (clé, zone).
pub fn zones_vues<'a>(
    camera: Entity,
    zones: impl IntoIterator<Item = (Entity, &'a ZoneLumieres)>,
    vues: &mut Vec<Entity>,
) {
    vues.clear();
    vues.push(camera);
    let ajouter = |e: Entity, vues: &mut Vec<Entity>| {
        if !vues.contains(&e) {
            vues.push(e);
        }
    };
    for (cle, zone) in zones {
        if cle == camera {
            for v in &zone.voisines {
                ajouter(*v, vues);
            }
        } else if zone.voisines.contains(&camera) {
            ajouter(cle, vues);
        }
    }
}

/// Avance la part de zone vers la cible en `dt` s : exponentielle, 95 % en [`FONDU_ZONE_S`], indépendante de la
/// cadence. Arrive pile sur la cible à moins de 1 % (une lumière à 0 est cachée et ne coûte rien). `dt` non fini ou
/// négatif : aucune avance.
pub fn avancer_part_zone(courante: f32, cible: f32, dt: f32) -> f32 {
    let courante = fini(courante, 0.0, 1.0, cible);
    let dt = fini(dt, 0.0, 1.0, 0.0);
    let tau = FONDU_ZONE_S / 3.0;
    let suivante = courante + (cible - courante) * (1.0 - ops::exp(-dt / tau));
    if (suivante - cible).abs() < 0.01 {
        cible
    } else {
        suivante
    }
}

/// Zone d'une [`LumiereLocale`] et sa part de lumière (fondu d'entrée et de sortie). Calculée par le moteur.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct EtatZoneLumiere {
    /// Zone qui contient la lumière (recalculée quand la lumière ou une zone bouge).
    pub zone: Option<Entity>,
    /// Cette zone est visible du dehors.
    pub visible_dehors: bool,
    /// Part de lumière, 0 à 1 (multiplie l'intensité).
    pub part: f32,
    /// Déjà calculée une fois (la première image prend la cible sans fondu).
    pub connue: bool,
}

/// État de l'ambiante par zone d'une caméra (E5, d), posé par le moteur quand la caméra entre dans une zone dont
/// le facteur ambiant n'est pas 1.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct EtatAmbianteZone {
    /// Facteur appliqué (fondu vers celui de la zone).
    pub facteur: f32,
    /// Luminosité de base (cd/m²) : celle de la caméra ou de la `GlobalAmbientLight`, avant le facteur.
    pub base: f32,
    /// Dernière luminosité écrite par le moteur (une autre valeur = écrite par un autre système : nouvelle base).
    pub ecrite: f32,
    /// L'`AmbientLight` de la caméra a été ajoutée par le moteur (retirée au retour à 1).
    pub ajoutee: bool,
}

/// Budget d'ombres des lumières locales candidates (niveau de qualité).
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct BudgetOmbres {
    /// Lumières candidates avec ombre, au plus (défaut 2 ; qualité bas 2, moyen 4, haut 8). Borné à [`OMBRES_MAX`].
    /// Défaut 2 (décision de Boss, essai de la banque E4) : une ombre de point lumineux ≈ 0,95 ms GPU (RTX 3060 Ti).
    pub max: usize,
    /// Avance (m) gardée par une lumière qui a déjà son ombre : pas de bascule quand deux lumières sont à égale
    /// distance (l'ombre qui saute est un défaut visible).
    pub marge_m: f32,
}

/// Plafond du budget d'ombres (une ombre de lumière ponctuelle = 6 rendus de profondeur).
pub const OMBRES_MAX: usize = 16;

impl Default for BudgetOmbres {
    fn default() -> Self {
        Self { max: 2, marge_m: 3.0 }
    }
}

impl BudgetOmbres {
    /// Niveau de qualité : 0 bas, 1 moyen, 2 haut (au-delà : haut).
    pub fn qualite(niveau: u8) -> Self {
        Self {
            max: match niveau {
                0 => 2,
                1 => 4,
                _ => 8,
            },
            ..default()
        }
    }
}

/// Choisit les ombres : `candidates` = (distance m, a déjà l'ombre, clé). Trie sur place et renvoie le nombre de
/// gagnantes, rangées en tête. Une distance non finie passe en dernier.
pub fn choisir_ombres<K>(candidates: &mut [(f32, bool, K)], budget: BudgetOmbres) -> usize {
    let marge = fini(budget.marge_m, 0.0, 1000.0, 0.0);
    let rang = |(d, actuelle, _): &(f32, bool, K)| {
        let d = if d.is_finite() { *d } else { f32::INFINITY };
        if *actuelle { d - marge } else { d }
    };
    candidates.sort_by(|a, b| rang(a).total_cmp(&rang(b)));
    budget.max.min(OMBRES_MAX).min(candidates.len())
}

/// Adopte les lumières d'une scène chargée (glTF d'un bâtiment) : à poser sur la racine de la scène. Chaque
/// `PointLight` ou `SpotLight` qui apparaît sous elle, sans [`LumiereLocale`], en reçoit une : intensité lue à
/// l'arrivée, candidate au budget d'ombres ([`BudgetOmbres`] : seules les N plus proches de la caméra ont une ombre,
/// les autres n'en ont pas), fondu de distance [`AdopterLumieres::fondu_m`].
///
/// Constat de l'essai de la banque (C-2026-12-18-G2) : 72 points lumineux du glTF, tous sans ombre (import glTF de
/// Bevy) ; leur lumière traverse murs et dalles. Donner une ombre aux 72 coûterait 432 rendus de profondeur.
/// Une lumière sans ombre éclaire à travers murs et dalles : poser une [`ZoneLumieres`] par étage ou par pièce.
#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
pub struct AdopterLumieres {
    /// Fondu de distance `[pleine, éteinte]` (m) depuis la caméra ; `None` = aucun fondu.
    pub fondu_m: Option<[f32; 2]>,
}

/// Lumière allumée seulement la nuit (lot 3c du cycle, `mcf/docs/ambiance.md` § Étape 3). À poser à côté d'une
/// [`LumiereLocale`]. Le seuil (hauteur du soleil) vient de [`ReglagesAllumage`] selon la sorte. Sans la ressource
/// [`crate::cycle::HeureDuMonde`], la lumière reste allumée (scène à lumière fixe). Ses tubes lumineux suivent.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AllumageDeNuit {
    /// Lampadaire : allumé à la tombée de la nuit.
    Lampadaire,
    /// Enseigne, vitrine : allumée plus tôt, soleil encore levé.
    Enseigne,
}

/// Seuils d'allumage : section `allumage` du fichier d'ambiance ([`crate::fichier`]).
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReglagesAllumage {
    /// Les lampadaires s'allument quand le soleil passe sous cette hauteur (degrés, dans [−18, 18]) et s'éteignent
    /// le matin quand il la repasse.
    pub lampadaires_hauteur_soleil_deg: f32,
    /// Même seuil pour les enseignes (degrés, dans [−18, 18]).
    pub enseignes_hauteur_soleil_deg: f32,
    /// Écart maximal (degrés, dans [0, 10]) autour du seuil, tiré de la position de chaque lumière : la rue
    /// s'allume lampe par lampe, pas toutes à la même image. Même position = même écart sur toutes les machines.
    pub ecart_deg: f32,
}

impl Default for ReglagesAllumage {
    /// Lampadaires vers −1° (± 1°), enseignes vers +3° (± 1°).
    fn default() -> Self {
        Self {
            lampadaires_hauteur_soleil_deg: -1.0,
            enseignes_hauteur_soleil_deg: 3.0,
            ecart_deg: 1.0,
        }
    }
}

/// Vrai si une lumière de sorte `sorte`, à la `position` (m, repère MCF), est allumée quand le soleil est à
/// `hauteur_soleil_deg`. Hauteur non finie → allumée.
pub fn allumee_de_nuit(
    sorte: AllumageDeNuit,
    hauteur_soleil_deg: f32,
    position: Vec3,
    reglages: &ReglagesAllumage,
) -> bool {
    if !hauteur_soleil_deg.is_finite() {
        return true;
    }
    let seuil = match sorte {
        AllumageDeNuit::Lampadaire => fini(reglages.lampadaires_hauteur_soleil_deg, -18.0, 18.0, -1.0),
        AllumageDeNuit::Enseigne => fini(reglages.enseignes_hauteur_soleil_deg, -18.0, 18.0, 3.0),
    };
    let ecart = fini(reglages.ecart_deg, 0.0, 10.0, 0.0);
    // Position arrondie au mètre : un écart stable même si la lumière bouge de quelques centimètres.
    let cellule = |v: f32| u64::from(if v.is_finite() { v.round() as i32 as u32 } else { 0 });
    let cle = (cellule(position.x) << 32) ^ cellule(position.z) ^ cellule(position.y).rotate_left(16);
    let u = (melange(cle) >> 40) as f32 / (1u64 << 24) as f32;
    hauteur_soleil_deg < seuil + ecart * (2.0 * u - 1.0)
}

/// Hauteur du soleil (degrés) à l'heure du monde, `None` sans heure du monde.
#[cfg(feature = "rendu")]
fn hauteur_soleil(
    heure: Option<&crate::cycle::HeureDuMonde>,
    cycle: &crate::cycle::ReglagesCycle,
) -> Option<f32> {
    heure.map(|h| crate::cycle::calculer(h, cycle).soleil.hauteur_deg)
}

#[cfg(feature = "rendu")]
pub use rendu::{MiseAJourLumieres, TubeLumineux};

#[cfg(feature = "rendu")]
pub(crate) fn construire(app: &mut App) {
    rendu::construire(app);
}

#[cfg(feature = "rendu")]
mod rendu {
    use super::*;

    /// Systèmes des lumières locales (`Update`) : lumières, puis tubes.
    #[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
    pub struct MiseAJourLumieres;

    /// Partie émissive liée à une [`LumiereLocale`] : allumée quand la lumière est allumée ET que son propre motif
    /// l'est. Deux matériaux préparés à l'avance : le tube change de matériau seulement à l'allumage ou à l'extinction.
    #[derive(Component, Debug, Clone)]
    #[require(EtatTube)]
    pub struct TubeLumineux {
        /// Entité de la lumière (si elle disparaît, seul le motif du tube compte).
        pub lumiere: Entity,
        /// Matériau allumé.
        pub allume: Handle<StandardMaterial>,
        /// Matériau éteint.
        pub eteint: Handle<StandardMaterial>,
        /// Motif propre au tube (`Fixe` = suit sa lumière).
        pub motif: Motif,
        /// Graine du motif propre.
        pub graine: u32,
    }

    /// Dernier état appliqué au tube (`None` = jamais appliqué).
    #[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
    pub struct EtatTube(Option<bool>);

    pub(super) fn construire(app: &mut App) {
        app.init_resource::<BudgetOmbres>()
            .init_resource::<ReglagesAllumage>()
            .init_resource::<crate::cycle::ReglagesCycle>()
            .add_systems(
                Update,
                (adopter_lumieres, mettre_a_jour_lumieres, mettre_a_jour_tubes)
                    .chain()
                    .in_set(MiseAJourLumieres),
            )
            .add_systems(
                PostUpdate,
                ambiante_par_zone.after(crate::cycle::rendu::MiseAJourCycle),
            );
    }

    type Lumieres<'w, 's> = Query<
        'w,
        's,
        (
            Entity,
            &'static LumiereLocale,
            &'static mut EtatLumiere,
            &'static mut EtatZoneLumiere,
            Ref<'static, GlobalTransform>,
            Option<&'static mut PointLight>,
            Option<&'static mut SpotLight>,
            Option<&'static mut Visibility>,
            Option<&'static AllumageDeNuit>,
        ),
    >;

    /// Motif, fondu, intensité et budget d'ombres. Une valeur est écrite seulement si elle change. Une lumière
    /// d'intensité nulle (éteinte ou effacée au loin) est cachée : elle sort des grappes de Bevy et ne coûte rien.
    /// Une lumière [`AllumageDeNuit`] est éteinte le jour (soleil calculé depuis l'heure du monde).
    #[allow(clippy::too_many_arguments)]
    fn mettre_a_jour_lumieres(
        temps: Res<Time>,
        budget: Res<BudgetOmbres>,
        heure: Option<Res<crate::cycle::HeureDuMonde>>,
        cycle: Res<crate::cycle::ReglagesCycle>,
        allumage: Res<ReglagesAllumage>,
        cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
        mut lumieres: Lumieres,
        zones: Query<(Entity, &ZoneLumieres, &GlobalTransform)>,
        zones_changees: Query<
            (),
            (
                With<ZoneLumieres>,
                Or<(Changed<ZoneLumieres>, Changed<GlobalTransform>)>,
            ),
        >,
        mut zones_retirees: RemovedComponents<ZoneLumieres>,
        mut candidates: Local<Vec<(f32, bool, Entity)>>,
        mut vues: Local<Vec<Entity>>,
    ) {
        let t = temps.elapsed_secs_f64();
        let camera = cameras
            .iter()
            .filter(|(c, _)| c.is_active)
            .max_by_key(|(c, _)| c.order)
            .map(|(_, g)| g.translation());
        candidates.clear();
        let soleil = hauteur_soleil(heure.as_deref(), &cycle);
        let dt = temps.delta_secs();
        // Zones : recalcul de la zone d'une lumière seulement si elle bouge ou si une zone change.
        let zones_bougent = !zones_changees.is_empty() || zones_retirees.read().count() > 0;
        let zone_camera = camera
            .and_then(|c| zone_du_point(c, zones.iter()))
            .map(|(e, _)| e);
        if let Some(zc) = zone_camera {
            zones_vues(zc, zones.iter().map(|(e, z, _)| (e, z)), &mut vues);
        }
        let zones_camera = zone_camera.map(|_| vues.as_slice());
        for (entite, locale, mut etat, mut zone, global, point, spot, visibilite, de_nuit) in &mut lumieres {
            let distance_m = camera.map_or(0.0, |c| c.distance(global.translation()));
            let mut z = *zone;
            if zones_bougent || global.is_changed() || !z.connue {
                let trouvee = zone_du_point(global.translation(), zones.iter());
                z.zone = trouvee.map(|(e, _)| e);
                z.visible_dehors = trouvee.is_none_or(|(_, zl)| zl.visible_dehors);
            }
            let cible = cible_zone(z.zone.map(|e| (e, z.visible_dehors)), zones_camera);
            z.part = if z.connue {
                avancer_part_zone(z.part, cible, dt)
            } else {
                cible
            };
            z.connue = true;
            if *zone != z {
                *zone = z;
            }
            let nuit = match (soleil, de_nuit) {
                (Some(h), Some(sorte)) => allumee_de_nuit(*sorte, h, global.translation(), &allumage),
                _ => true,
            };
            let allumee = nuit && locale.motif.allume(t, locale.graine);
            let intensite = locale.intensite_a(allumee, distance_m) * z.part;
            if let Some(mut p) = point {
                if p.intensity != intensite {
                    p.intensity = intensite;
                }
            } else if let Some(mut s) = spot
                && s.intensity != intensite
            {
                s.intensity = intensite;
            }
            if let Some(mut v) = visibilite {
                let voulue = if intensite > 0.0 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                if *v != voulue {
                    *v = voulue;
                }
            }
            // Une lumière éteinte ou effacée ne prend pas de place dans le budget d'ombres.
            if locale.candidate_ombre && intensite > 0.0 {
                candidates.push((distance_m, etat.ombre, entite));
            }
            let nouveau = EtatLumiere {
                allumee,
                distance_m,
                ombre: etat.ombre && locale.candidate_ombre && intensite > 0.0,
            };
            if *etat != nouveau {
                *etat = nouveau;
            }
        }
        let gagnantes = choisir_ombres(&mut candidates, *budget);
        for (k, (_, _, entite)) in candidates.iter().enumerate() {
            let ombre = k < gagnantes;
            if let Ok((_, _, mut etat, _, _, point, spot, _, _)) = lumieres.get_mut(*entite) {
                if etat.ombre != ombre {
                    etat.ombre = ombre;
                }
                if let Some(mut p) = point {
                    if p.shadow_maps_enabled != ombre {
                        p.shadow_maps_enabled = ombre;
                    }
                } else if let Some(mut s) = spot
                    && s.shadow_maps_enabled != ombre
                {
                    s.shadow_maps_enabled = ombre;
                }
            }
        }
        // Les candidates sorties du budget (éteintes, effacées) perdent leur ombre.
        for (_, locale, etat, _, _, point, spot, _, _) in &mut lumieres {
            if !locale.candidate_ombre || etat.ombre {
                continue;
            }
            if let Some(mut p) = point {
                if p.shadow_maps_enabled {
                    p.shadow_maps_enabled = false;
                }
            } else if let Some(mut s) = spot
                && s.shadow_maps_enabled
            {
                s.shadow_maps_enabled = false;
            }
        }
    }

    /// Ambiante par zone (E5, d) : la luminosité de l'`AmbientLight` de la caméra active suit le facteur de sa zone.
    /// Rien ne change tant que la caméra n'entre pas dans une zone de facteur différent de 1.
    #[allow(clippy::type_complexity)]
    fn ambiante_par_zone(
        mut commandes: Commands,
        temps: Res<Time>,
        globale: Option<Res<GlobalAmbientLight>>,
        zones: Query<(Entity, &ZoneLumieres, &GlobalTransform)>,
        mut cameras: Query<
            (
                Entity,
                &Camera,
                &GlobalTransform,
                Option<&mut AmbientLight>,
                Option<&mut EtatAmbianteZone>,
            ),
            With<Camera3d>,
        >,
    ) {
        let dt = temps.delta_secs();
        let (couleur_globale, base_globale) = globale
            .as_deref()
            .map_or((Color::WHITE, 80.0), |g| (g.color, g.brightness));
        for (entite, camera, global, ambiante, etat) in &mut cameras {
            if !camera.is_active {
                continue;
            }
            let cible =
                zone_du_point(global.translation(), zones.iter()).map_or(1.0, |(_, z)| z.facteur_ambiante());
            let Some(mut etat) = etat else {
                if cible == 1.0 {
                    continue;
                }
                // Entrée dans une zone sombre : la base est l'ambiante actuelle de la caméra, sinon la globale.
                let ajoutee = ambiante.is_none();
                let base = ambiante.as_ref().map_or(base_globale, |a| a.brightness);
                let facteur = avancer_part_zone(1.0, cible, dt);
                let ecrite = base * facteur;
                match ambiante {
                    Some(mut a) => a.brightness = ecrite,
                    None => {
                        commandes.entity(entite).insert(AmbientLight {
                            color: couleur_globale,
                            brightness: ecrite,
                            ..default()
                        });
                    }
                }
                commandes.entity(entite).insert(EtatAmbianteZone {
                    facteur,
                    base,
                    ecrite,
                    ajoutee,
                });
                continue;
            };
            let Some(mut a) = ambiante else {
                // AmbientLight retirée par un autre système : on repart de zéro à l'image suivante.
                commandes.entity(entite).remove::<EtatAmbianteZone>();
                continue;
            };
            if etat.ajoutee {
                // Ajoutée par le moteur : elle suit la globale.
                etat.base = base_globale;
                if a.color != couleur_globale {
                    a.color = couleur_globale;
                }
            } else if a.brightness != etat.ecrite {
                // Écrite par un autre système (cycle de nuit) : nouvelle base.
                etat.base = a.brightness;
            }
            etat.facteur = avancer_part_zone(etat.facteur, cible, dt);
            if etat.facteur == 1.0 && cible == 1.0 {
                if etat.ajoutee {
                    commandes
                        .entity(entite)
                        .remove::<(AmbientLight, EtatAmbianteZone)>();
                } else {
                    a.brightness = etat.base;
                    commandes.entity(entite).remove::<EtatAmbianteZone>();
                }
                continue;
            }
            let voulue = etat.base * etat.facteur;
            if a.brightness != voulue {
                a.brightness = voulue;
            }
            etat.ecrite = voulue;
        }
    }

    /// Donne une [`LumiereLocale`] candidate à l'ombre aux lumières arrivées sous une racine [`AdopterLumieres`].
    /// L'ombre est coupée tout de suite : le budget la rend aux plus proches dans la même image.
    #[allow(clippy::type_complexity)]
    fn adopter_lumieres(
        mut commandes: Commands,
        mut arrivees: Query<
            (Entity, Option<&mut PointLight>, Option<&mut SpotLight>),
            (Or<(Added<PointLight>, Added<SpotLight>)>, Without<LumiereLocale>),
        >,
        parents: Query<&ChildOf>,
        racines: Query<&AdopterLumieres>,
    ) {
        for (entite, point, spot) in &mut arrivees {
            let Some(adoption) = core::iter::once(entite)
                .chain(parents.iter_ancestors(entite))
                .find_map(|e| racines.get(e).ok())
            else {
                continue;
            };
            let intensite = match (point, spot) {
                (Some(mut p), _) => {
                    p.shadow_maps_enabled = false;
                    p.intensity
                }
                (None, Some(mut s)) => {
                    s.shadow_maps_enabled = false;
                    s.intensity
                }
                (None, None) => continue,
            };
            let mut locale = LumiereLocale::new(intensite).avec_ombre();
            locale.fondu_m = adoption.fondu_m;
            commandes.entity(entite).insert(locale);
        }
    }

    /// Change le matériau d'un tube à l'allumage et à l'extinction seulement.
    fn mettre_a_jour_tubes(
        temps: Res<Time>,
        lumieres: Query<&EtatLumiere>,
        mut tubes: Query<(
            &TubeLumineux,
            &mut EtatTube,
            &mut MeshMaterial3d<StandardMaterial>,
        )>,
    ) {
        let t = temps.elapsed_secs_f64();
        for (tube, mut etat, mut materiau) in &mut tubes {
            let lumiere = lumieres.get(tube.lumiere).map_or(true, |e| e.allumee);
            let allume = lumiere && tube.motif.allume(t, tube.graine);
            if etat.0 == Some(allume) {
                continue;
            }
            etat.0 = Some(allume);
            materiau.0 = if allume {
                tube.allume.clone()
            } else {
                tube.eteint.clone()
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part_allumee(m: Motif, graine: u32, duree_s: f64) -> f64 {
        let n = (duree_s / 0.01) as u32;
        let allumes = (0..n).filter(|i| m.allume(f64::from(*i) * 0.01, graine)).count();
        allumes as f64 / f64::from(n)
    }

    #[test]
    fn fixe_toujours_allume() {
        assert!((0..1000).all(|i| Motif::Fixe.allume(f64::from(i) * 0.37, 3)));
        assert!(Motif::Fixe.allume(f64::NAN, 0));
    }

    #[test]
    fn clignotant_respecte_sa_part() {
        let m = Motif::Clignotant {
            periode_s: 1.2,
            part_allumee: 0.6,
        };
        let p = part_allumee(m, 4, 120.0);
        assert!((p - 0.6).abs() < 0.02, "part allumée {p}");
        // Période bornée : un clignotement de 1 ms devient 0,1 s.
        assert_eq!(
            Motif::Clignotant {
                periode_s: 0.001,
                part_allumee: 2.0
            }
            .borne(),
            Motif::Clignotant {
                periode_s: PERIODE_MIN_S,
                part_allumee: 1.0
            }
        );
    }

    #[test]
    fn panne_surtout_allumee_mais_coupe() {
        let m = Motif::Panne { salves_par_min: 6.0 };
        let p = part_allumee(m, 9, 600.0);
        assert!(p > 0.9 && p < 0.999, "part allumée {p}");
        // Aucune salve demandée : toujours allumé.
        let calme = Motif::Panne { salves_par_min: 0.0 };
        assert_eq!(part_allumee(calme, 9, 60.0), 1.0);
        // Valeur folle bornée.
        assert_eq!(
            Motif::Panne {
                salves_par_min: f32::INFINITY
            }
            .borne(),
            Motif::Panne { salves_par_min: 3.0 }
        );
    }

    #[test]
    fn mourant_surtout_eteint_mais_sursaute() {
        let p = part_allumee(Motif::Mourant, 2, 600.0);
        assert!(p > 0.03 && p < 0.35, "part allumée {p}");
    }

    #[test]
    fn motifs_deterministes_et_dependants_de_la_graine() {
        let m = Motif::Panne { salves_par_min: 20.0 };
        let a: Vec<bool> = (0..6000).map(|i| m.allume(f64::from(i) * 0.01, 1)).collect();
        let b: Vec<bool> = (0..6000).map(|i| m.allume(f64::from(i) * 0.01, 1)).collect();
        let c: Vec<bool> = (0..6000).map(|i| m.allume(f64::from(i) * 0.01, 2)).collect();
        assert_eq!(a, b);
        assert_ne!(a, c);
        // Après des jours : toujours défini, sans panique.
        let _ = m.allume(3.0e6, 1);
        let _ = Motif::Mourant.allume(f64::INFINITY, 1);
    }

    #[test]
    fn fondu_borne_et_continu() {
        assert_eq!(fondu(5.0, [10.0, 20.0]), 1.0);
        assert_eq!(fondu(25.0, [10.0, 20.0]), 0.0);
        assert!((fondu(15.0, [10.0, 20.0]) - 0.5).abs() < 1e-6);
        assert_eq!(fondu(f32::NAN, [10.0, 20.0]), 0.0);
        assert_eq!(fondu(50.0, [20.0, 10.0]), 1.0, "bornes inversées : pas de fondu");
        let l = LumiereLocale::new(f32::NAN).fondu(10.0, 20.0);
        assert_eq!(l.intensite_a(true, 0.0), 0.0);
        let l = LumiereLocale::new(1000.0).fondu(10.0, 20.0);
        assert_eq!(l.intensite_a(false, 0.0), 0.0);
        assert_eq!(l.intensite_a(true, 5.0), 1000.0);
    }

    #[test]
    fn budget_ombres_plus_proches_avec_marge() {
        let budget = BudgetOmbres { max: 2, marge_m: 3.0 };
        let mut c = vec![
            (10.0, false, 'a'),
            (4.0, false, 'b'),
            (f32::NAN, false, 'n'),
            (6.0, false, 'c'),
        ];
        let n = choisir_ombres(&mut c, budget);
        assert_eq!(n, 2);
        assert_eq!((c[0].2, c[1].2), ('b', 'c'));
        assert_eq!(c[3].2, 'n', "distance non finie en dernier");
        // 'a' passe juste devant 'c' (qui a l'ombre) : la marge garde 'c', pas de bascule.
        let mut c = vec![(4.0, true, 'b'), (6.0, true, 'c'), (5.0, false, 'a')];
        choisir_ombres(&mut c, budget);
        assert_eq!((c[0].2, c[1].2), ('b', 'c'));
        // Budget plafonné.
        let mut c: Vec<(f32, bool, u32)> = (0..40).map(|i| (i as f32, false, i)).collect();
        let budget = BudgetOmbres {
            max: 1000,
            marge_m: 0.0,
        };
        assert_eq!(choisir_ombres(&mut c, budget), OMBRES_MAX);
        assert_eq!(BudgetOmbres::qualite(0).max, 2);
        assert_eq!(BudgetOmbres::qualite(9).max, 8);
    }

    #[test]
    fn allumage_selon_le_soleil_et_la_sorte() {
        let r = ReglagesAllumage::default();
        let p = Vec3::new(12.0, 3.0, -40.0);
        for sorte in [AllumageDeNuit::Lampadaire, AllumageDeNuit::Enseigne] {
            assert!(!allumee_de_nuit(sorte, 30.0, p, &r), "plein jour : éteinte");
            assert!(allumee_de_nuit(sorte, -10.0, p, &r), "nuit : allumée");
            assert!(
                allumee_de_nuit(sorte, f32::NAN, p, &r),
                "hauteur inconnue : allumée"
            );
        }
        // Soleil à +1° : enseignes allumées (seuil 3 ± 1), lampadaires éteints (seuil −1 ± 1).
        assert!(allumee_de_nuit(AllumageDeNuit::Enseigne, 1.0, p, &r));
        assert!(!allumee_de_nuit(AllumageDeNuit::Lampadaire, 1.0, p, &r));
    }

    #[test]
    fn la_rue_s_allume_lampe_par_lampe() {
        let r = ReglagesAllumage::default();
        let lampes: Vec<Vec3> = (0..200).map(|i| Vec3::new(i as f32 * 25.0, 0.0, 7.0)).collect();
        let allumees = |h: f32| {
            lampes
                .iter()
                .filter(|p| allumee_de_nuit(AllumageDeNuit::Lampadaire, h, **p, &r))
                .count()
        };
        // Au seuil, environ la moitié ; à ± l'écart, toutes ou aucune.
        let moitie = allumees(-1.0);
        assert!((70..130).contains(&moitie), "{moitie}");
        assert_eq!(allumees(-2.01), 200);
        assert_eq!(allumees(0.01), 0);
        // Même position = même écart (déterministe), à quelques centimètres près.
        let a = Vec3::new(100.2, 4.0, -3.1);
        let b = Vec3::new(100.1, 4.05, -3.0);
        for i in 0..50 {
            let h = -2.0 + i as f32 * 0.04;
            assert_eq!(
                allumee_de_nuit(AllumageDeNuit::Lampadaire, h, a, &r),
                allumee_de_nuit(AllumageDeNuit::Lampadaire, h, b, &r)
            );
        }
        // Écart nul : seuil net.
        let net = ReglagesAllumage { ecart_deg: 0.0, ..r };
        assert!(
            lampes
                .iter()
                .all(|p| allumee_de_nuit(AllumageDeNuit::Lampadaire, -1.01, *p, &net))
        );
        assert!(
            !lampes
                .iter()
                .any(|p| allumee_de_nuit(AllumageDeNuit::Lampadaire, -0.99, *p, &net))
        );
    }

    #[cfg(feature = "rendu")]
    #[test]
    fn les_lumieres_d_une_scene_adoptee_ont_une_ombre_pour_les_n_plus_proches() {
        let mut app = App::new();
        app.init_resource::<Time>();
        construire(&mut app);
        // Marge de 0,5 m : aucune égalité de rang dans la rangée de lampes espacées de 1 m.
        app.insert_resource(BudgetOmbres { max: 4, marge_m: 0.5 });
        app.world_mut().spawn((
            Camera3d::default(),
            Camera::default(),
            GlobalTransform::from_translation(Vec3::new(0.0, 1.7, 75.0)),
        ));
        let racine = app
            .world_mut()
            .spawn((AdopterLumieres { fondu_m: None }, Transform::default()))
            .id();
        let noeud = app.world_mut().spawn(ChildOf(racine)).id();
        // 10 lampes à 1, 2, … 10 m de la caméra, sous un nœud intermédiaire, ombres allumées par erreur.
        let lampes: Vec<Entity> = (1..=10)
            .map(|i| {
                app.world_mut()
                    .spawn((
                        PointLight {
                            intensity: 227_000.0,
                            shadow_maps_enabled: true,
                            ..default()
                        },
                        GlobalTransform::from_translation(Vec3::new(i as f32, 1.7, 75.0)),
                        ChildOf(noeud),
                    ))
                    .id()
            })
            .collect();
        // Une lampe hors de la scène adoptée : non touchée.
        let libre = app
            .world_mut()
            .spawn((
                PointLight {
                    shadow_maps_enabled: true,
                    ..default()
                },
                GlobalTransform::default(),
            ))
            .id();
        app.update();
        let ombre = |app: &App, e: Entity| {
            app.world()
                .get::<PointLight>(e)
                .expect("PointLight")
                .shadow_maps_enabled
        };
        let avec: Vec<bool> = lampes.iter().map(|e| ombre(&app, *e)).collect();
        assert_eq!(
            avec,
            [true, true, true, true, false, false, false, false, false, false]
        );
        assert!(ombre(&app, libre), "hors scène adoptée : non touchée");
        assert!(app.world().get::<LumiereLocale>(libre).is_none());
        let l = app.world().get::<LumiereLocale>(lampes[0]).expect("adoptée");
        assert!(l.candidate_ombre && l.intensite == 227_000.0);
        assert_eq!(
            app.world()
                .get::<PointLight>(lampes[9])
                .expect("PointLight")
                .intensity,
            227_000.0
        );
        // La caméra passe au bout de la rangée : les ombres suivent.
        let mut camera = app
            .world_mut()
            .query_filtered::<&mut GlobalTransform, With<Camera3d>>();
        for mut g in camera.iter_mut(app.world_mut()) {
            *g = GlobalTransform::from_translation(Vec3::new(11.0, 1.7, 75.0));
        }
        app.update();
        let avec: Vec<bool> = lampes.iter().map(|e| ombre(&app, *e)).collect();
        assert_eq!(
            avec,
            [false, false, false, false, false, false, true, true, true, true]
        );
    }

    #[cfg(feature = "rendu")]
    #[test]
    fn le_systeme_eteint_le_jour_et_allume_la_nuit() {
        use crate::cycle::HeureDuMonde;
        let mut app = App::new();
        app.init_resource::<Time>();
        construire(&mut app);
        app.insert_resource(HeureDuMonde {
            jour: 79,
            heure: 12.0,
        });
        let de_nuit = app
            .world_mut()
            .spawn((
                LumiereLocale::new(6_000.0),
                AllumageDeNuit::Lampadaire,
                PointLight::default(),
                Transform::default(),
                GlobalTransform::default(),
                Visibility::default(),
            ))
            .id();
        let toujours = app
            .world_mut()
            .spawn((
                LumiereLocale::new(500.0),
                PointLight::default(),
                Transform::default(),
                GlobalTransform::default(),
            ))
            .id();
        let intensite = |app: &App, e: Entity| {
            app.world()
                .get::<PointLight>(e)
                .expect("PointLight posée")
                .intensity
        };
        app.update();
        assert_eq!(intensite(&app, de_nuit), 0.0);
        assert_eq!(app.world().get::<Visibility>(de_nuit), Some(&Visibility::Hidden));
        assert_eq!(intensite(&app, toujours), 500.0);
        app.world_mut().resource_mut::<HeureDuMonde>().heure = 22.0;
        app.update();
        assert_eq!(intensite(&app, de_nuit), 6_000.0);
        assert_eq!(
            app.world().get::<Visibility>(de_nuit),
            Some(&Visibility::Inherited)
        );
        // Retour à midi (éteinte), puis sans heure du monde : allumée (scène fixe).
        app.world_mut().resource_mut::<HeureDuMonde>().heure = 12.0;
        app.update();
        assert_eq!(intensite(&app, de_nuit), 0.0);
        app.world_mut().remove_resource::<HeureDuMonde>();
        app.update();
        assert_eq!(intensite(&app, de_nuit), 6_000.0);
    }

    #[test]
    fn zone_du_point_prend_la_priorite_puis_la_plus_petite() {
        let etage = ZoneLumieres::new(Vec3::new(10.0, 3.0, 10.0));
        let piece = ZoneLumieres::new(Vec3::new(2.0, 3.0, 2.0));
        let prioritaire = ZoneLumieres {
            priorite: 1,
            ..ZoneLumieres::new(Vec3::splat(20.0))
        };
        let origine = GlobalTransform::IDENTITY;
        let zones = [(1, &etage, &origine), (2, &piece, &origine)];
        assert_eq!(
            zone_du_point(Vec3::new(1.0, 0.0, 1.0), zones).map(|z| z.0),
            Some(2)
        );
        assert_eq!(
            zone_du_point(Vec3::new(5.0, 0.0, 5.0), zones).map(|z| z.0),
            Some(1)
        );
        assert_eq!(zone_du_point(Vec3::new(5.0, 4.0, 5.0), zones).map(|z| z.0), None);
        let avec = [
            (1, &etage, &origine),
            (2, &piece, &origine),
            (3, &prioritaire, &origine),
        ];
        assert_eq!(
            zone_du_point(Vec3::new(1.0, 0.0, 1.0), avec).map(|z| z.0),
            Some(3)
        );
        // Boîte placée et tournée par sa transformation ; point non fini : dehors.
        let tournee = GlobalTransform::from(
            Transform::from_xyz(100.0, 0.0, 0.0)
                .with_rotation(Quat::from_rotation_y(core::f32::consts::FRAC_PI_2)),
        );
        let longue = ZoneLumieres::new(Vec3::new(5.0, 1.0, 1.0));
        assert!(zone_du_point(Vec3::new(100.0, 0.0, 4.0), [(1, &longue, &tournee)]).is_some());
        assert!(zone_du_point(Vec3::new(104.0, 0.0, 0.0), [(1, &longue, &tournee)]).is_none());
        assert!(zone_du_point(Vec3::NAN, [(1, &etage, &origine)]).is_none());
    }

    #[test]
    fn cible_et_fondu_de_zone() {
        assert_eq!(cible_zone::<u8>(None, Some(&[1])), 1.0);
        assert_eq!(cible_zone(Some((1, false)), Some(&[1])), 1.0);
        assert_eq!(cible_zone(Some((1, true)), Some(&[2])), 0.0);
        assert_eq!(cible_zone(Some((1, false)), Some(&[2, 1])), 1.0);
        assert_eq!(cible_zone(Some((1, true)), None), 1.0);
        assert_eq!(cible_zone(Some((1, false)), None), 0.0);
        // 95 % en FONDU_ZONE_S, quelle que soit la cadence ; arrivée pile sous 1 %.
        let mut a = 0.0;
        for _ in 0..24 {
            a = avancer_part_zone(a, 1.0, FONDU_ZONE_S / 24.0);
        }
        let mut b = 0.0;
        for _ in 0..240 {
            b = avancer_part_zone(b, 1.0, FONDU_ZONE_S / 240.0);
        }
        assert!((a - 0.95).abs() < 0.01 && (a - b).abs() < 1e-4, "{a} {b}");
        assert_eq!(avancer_part_zone(0.995, 1.0, 0.0), 1.0);
        assert_eq!(avancer_part_zone(0.5, 0.0, 10.0), 0.0);
        assert_eq!(avancer_part_zone(0.5, 1.0, f32::NAN), 0.5);
        assert_eq!(avancer_part_zone(f32::NAN, 1.0, 0.0), 1.0);
    }

    #[cfg(feature = "rendu")]
    #[test]
    fn une_lampe_d_une_autre_zone_n_eclaire_pas() {
        let mut app = App::new();
        app.init_resource::<Time>();
        construire(&mut app);
        let camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Camera::default(),
                GlobalTransform::from_translation(Vec3::new(0.0, 1.7, 0.0)),
            ))
            .id();
        // Rez (y −0,3 à 6,7) visible du dehors, sous-sol (y −6,3 à −0,3) non.
        app.world_mut().spawn((
            ZoneLumieres::new(Vec3::new(30.0, 3.5, 30.0)),
            GlobalTransform::from_translation(Vec3::new(0.0, 3.2, 0.0)),
        ));
        app.world_mut().spawn((
            ZoneLumieres {
                visible_dehors: false,
                ..ZoneLumieres::new(Vec3::new(30.0, 3.0, 30.0))
            },
            GlobalTransform::from_translation(Vec3::new(0.0, -3.3, 0.0)),
        ));
        let lampe = |app: &mut App, y: f32| {
            app.world_mut()
                .spawn((
                    PointLight::default(),
                    LumiereLocale::new(1_000.0),
                    GlobalTransform::from_translation(Vec3::new(0.0, y, 0.0)),
                    Visibility::default(),
                ))
                .id()
        };
        let rez = lampe(&mut app, 4.9);
        let sous_sol = lampe(&mut app, -1.7);
        let rue = lampe(&mut app, 8.0);
        app.update();
        let intensite =
            |app: &App, e: Entity| app.world().get::<PointLight>(e).expect("PointLight").intensity;
        let cachee = |app: &App, e: Entity| app.world().get::<Visibility>(e) == Some(&Visibility::Hidden);
        // Caméra au rez : la lampe du sous-sol est coupée et cachée (hors des grappes).
        assert_eq!(intensite(&app, rez), 1_000.0);
        assert_eq!(intensite(&app, sous_sol), 0.0);
        assert!(cachee(&app, sous_sol));
        assert_eq!(intensite(&app, rue), 1_000.0);
        // Caméra au sous-sol : fondu (pas de saut), puis l'inverse.
        app.world_mut()
            .entity_mut(camera)
            .insert(GlobalTransform::from_translation(Vec3::new(0.0, -4.3, 0.0)));
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(core::time::Duration::from_secs_f32(FONDU_ZONE_S / 4.0));
        app.update();
        let milieu = intensite(&app, sous_sol);
        assert!(milieu > 0.0 && milieu < 1_000.0, "fondu : {milieu}");
        for _ in 0..20 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(core::time::Duration::from_secs_f32(FONDU_ZONE_S / 4.0));
            app.update();
        }
        assert_eq!(intensite(&app, sous_sol), 1_000.0);
        assert_eq!(intensite(&app, rez), 0.0);
        assert_eq!(intensite(&app, rue), 1_000.0);
        // Caméra dehors : le rez éclaire (fenêtres), le sous-sol non.
        app.world_mut()
            .entity_mut(camera)
            .insert(GlobalTransform::from_translation(Vec3::new(0.0, 1.7, -60.0)));
        for _ in 0..20 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(core::time::Duration::from_secs_f32(FONDU_ZONE_S / 4.0));
            app.update();
        }
        assert_eq!(intensite(&app, rez), 1_000.0);
        assert_eq!(intensite(&app, sous_sol), 0.0);
    }

    #[test]
    fn zones_vues_dans_les_deux_sens_sans_doublon() {
        let mut monde = World::new();
        let [a, b, c, d] = [(); 4].map(|_| monde.spawn_empty().id());
        let za = ZoneLumieres::new(Vec3::ONE).voisines([b, b]);
        let zb = ZoneLumieres::new(Vec3::ONE);
        let zc = ZoneLumieres::new(Vec3::ONE).voisines([a]);
        let zd = ZoneLumieres::new(Vec3::ONE).voisines([b]);
        let zones = [(a, &za), (b, &zb), (c, &zc), (d, &zd)];
        let mut vues = vec![d];
        zones_vues(a, zones, &mut vues);
        assert_eq!(vues, [a, b, c]);
        zones_vues(b, zones, &mut vues);
        assert_eq!(vues, [b, a, d]);
    }

    #[cfg(feature = "rendu")]
    #[test]
    fn au_palier_les_deux_niveaux_sont_eclaires() {
        let mut app = App::new();
        app.init_resource::<Time>();
        construire(&mut app);
        // Palier de l'escalier entre le rez (y −0,3 à 6,7) et le sous-sol (y −6,3 à −0,3).
        let camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Camera::default(),
                GlobalTransform::from_translation(Vec3::new(20.0, 1.0, 0.0)),
            ))
            .id();
        let rez = app
            .world_mut()
            .spawn((
                ZoneLumieres::new(Vec3::new(30.0, 3.5, 30.0)),
                GlobalTransform::from_translation(Vec3::new(0.0, 3.2, 0.0)),
            ))
            .id();
        let sous_sol = app
            .world_mut()
            .spawn((
                ZoneLumieres {
                    visible_dehors: false,
                    ..ZoneLumieres::new(Vec3::new(30.0, 3.0, 30.0))
                },
                GlobalTransform::from_translation(Vec3::new(0.0, -3.3, 0.0)),
            ))
            .id();
        // Cage d'escalier : plus petite que les niveaux, elle gagne ; elle déclare ses deux voisins.
        app.world_mut().spawn((
            ZoneLumieres::new(Vec3::new(2.0, 6.5, 2.0)).voisines([rez, sous_sol]),
            GlobalTransform::from_translation(Vec3::new(20.0, 0.2, 0.0)),
        ));
        let lampe = |app: &mut App, p: Vec3| {
            app.world_mut()
                .spawn((
                    PointLight::default(),
                    LumiereLocale::new(1_000.0),
                    GlobalTransform::from_translation(p),
                    Visibility::default(),
                ))
                .id()
        };
        let l_rez = lampe(&mut app, Vec3::new(0.0, 4.9, 0.0));
        let l_sous_sol = lampe(&mut app, Vec3::new(0.0, -1.7, 0.0));
        let l_escalier = lampe(&mut app, Vec3::new(20.0, 2.0, 0.0));
        app.update();
        let intensite =
            |app: &App, e: Entity| app.world().get::<PointLight>(e).expect("PointLight").intensity;
        assert_eq!(intensite(&app, l_rez), 1_000.0);
        assert_eq!(intensite(&app, l_sous_sol), 1_000.0);
        assert_eq!(intensite(&app, l_escalier), 1_000.0);
        // Au rez, loin de l'escalier : la cage est voisine du rez (lien dans les deux sens), le sous-sol non.
        app.world_mut()
            .entity_mut(camera)
            .insert(GlobalTransform::from_translation(Vec3::new(0.0, 1.7, 0.0)));
        for _ in 0..20 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(core::time::Duration::from_secs_f32(FONDU_ZONE_S / 4.0));
            app.update();
        }
        assert_eq!(intensite(&app, l_rez), 1_000.0);
        assert_eq!(intensite(&app, l_escalier), 1_000.0);
        assert_eq!(intensite(&app, l_sous_sol), 0.0);
    }

    #[cfg(feature = "rendu")]
    #[test]
    fn l_ambiante_suit_le_facteur_de_la_zone() {
        let mut app = App::new();
        app.init_resource::<Time>();
        construire(&mut app);
        app.insert_resource(GlobalAmbientLight {
            brightness: 80.0,
            ..default()
        });
        app.world_mut().spawn((
            ZoneLumieres {
                ambiante: 0.2,
                ..ZoneLumieres::new(Vec3::splat(5.0))
            },
            GlobalTransform::default(),
        ));
        let camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Camera::default(),
                GlobalTransform::from_translation(Vec3::new(0.0, 0.0, 50.0)),
            ))
            .id();
        let avancer = |app: &mut App, pas: usize| {
            for _ in 0..pas {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(core::time::Duration::from_secs_f32(FONDU_ZONE_S / 4.0));
                app.update();
            }
        };
        let brillance = |app: &App| app.world().get::<AmbientLight>(camera).map(|a| a.brightness);
        // Dehors : rien n'est posé.
        avancer(&mut app, 2);
        assert_eq!(brillance(&app), None);
        // Dans la zone : fondu (pas de saut), puis 80 × 0,2.
        app.world_mut()
            .entity_mut(camera)
            .insert(GlobalTransform::default());
        avancer(&mut app, 1);
        let b = brillance(&app).expect("ambiante posée");
        assert!(b < 80.0 && b > 16.0, "fondu : {b}");
        avancer(&mut app, 20);
        assert_eq!(brillance(&app), Some(16.0));
        // Sortie : retour à la globale, composants retirés.
        app.world_mut()
            .entity_mut(camera)
            .insert(GlobalTransform::from_translation(Vec3::new(0.0, 0.0, 50.0)));
        avancer(&mut app, 20);
        assert_eq!(brillance(&app), None);
        assert!(app.world().get::<EtatAmbianteZone>(camera).is_none());
        // Caméra avec sa propre ambiante (50) écrite ensuite par un autre système (100) : la base suit.
        app.world_mut().entity_mut(camera).insert((
            AmbientLight {
                brightness: 50.0,
                ..default()
            },
            GlobalTransform::default(),
        ));
        avancer(&mut app, 20);
        assert_eq!(brillance(&app), Some(10.0));
        app.world_mut()
            .get_mut::<AmbientLight>(camera)
            .expect("AmbientLight")
            .brightness = 100.0;
        avancer(&mut app, 1);
        assert_eq!(brillance(&app), Some(20.0));
        // Sortie : la caméra retrouve sa base, son AmbientLight reste.
        app.world_mut()
            .entity_mut(camera)
            .insert(GlobalTransform::from_translation(Vec3::new(0.0, 0.0, 50.0)));
        avancer(&mut app, 20);
        assert_eq!(brillance(&app), Some(100.0));
    }
}
