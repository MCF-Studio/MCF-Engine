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

use crate::melange;
use crate::particules::lisse;
use bevy::prelude::*;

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
#[require(EtatLumiere)]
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

/// Budget d'ombres des lumières locales candidates (niveau de qualité).
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct BudgetOmbres {
    /// Lumières candidates avec ombre, au plus (bas 2, moyen 4, haut 8). Borné à [`OMBRES_MAX`].
    pub max: usize,
    /// Avance (m) gardée par une lumière qui a déjà son ombre : pas de bascule quand deux lumières sont à égale
    /// distance (l'ombre qui saute est un défaut visible).
    pub marge_m: f32,
}

/// Plafond du budget d'ombres (une ombre de lumière ponctuelle = 6 rendus de profondeur).
pub const OMBRES_MAX: usize = 16;

impl Default for BudgetOmbres {
    fn default() -> Self {
        Self { max: 4, marge_m: 3.0 }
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
        app.init_resource::<BudgetOmbres>().add_systems(
            Update,
            (mettre_a_jour_lumieres, mettre_a_jour_tubes)
                .chain()
                .in_set(MiseAJourLumieres),
        );
    }

    type Lumieres<'w, 's> = Query<
        'w,
        's,
        (
            Entity,
            &'static LumiereLocale,
            &'static mut EtatLumiere,
            &'static GlobalTransform,
            Option<&'static mut PointLight>,
            Option<&'static mut SpotLight>,
            Option<&'static mut Visibility>,
        ),
    >;

    /// Motif, fondu, intensité et budget d'ombres. Une valeur est écrite seulement si elle change. Une lumière
    /// d'intensité nulle (éteinte ou effacée au loin) est cachée : elle sort des grappes de Bevy et ne coûte rien.
    fn mettre_a_jour_lumieres(
        temps: Res<Time>,
        budget: Res<BudgetOmbres>,
        cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
        mut lumieres: Lumieres,
        mut candidates: Local<Vec<(f32, bool, Entity)>>,
    ) {
        let t = temps.elapsed_secs_f64();
        let camera = cameras
            .iter()
            .filter(|(c, _)| c.is_active)
            .max_by_key(|(c, _)| c.order)
            .map(|(_, g)| g.translation());
        candidates.clear();
        for (entite, locale, mut etat, global, point, spot, visibilite) in &mut lumieres {
            let distance_m = camera.map_or(0.0, |c| c.distance(global.translation()));
            let allumee = locale.motif.allume(t, locale.graine);
            let intensite = locale.intensite_a(allumee, distance_m);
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
            if let Ok((_, _, mut etat, _, point, spot, _)) = lumieres.get_mut(*entite) {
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
        for (_, locale, etat, _, point, spot, _) in &mut lumieres {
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
}
