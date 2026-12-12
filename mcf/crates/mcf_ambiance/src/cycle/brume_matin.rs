//! Brume du matin liée à l'heure, lot 3c (`mcf/docs/ambiance.md` § Étape 3).
//!
//! Modèle : l'air se refroidit après le coucher du soleil, la brume se forme pendant
//! [`ReglagesBrumeMatin::formation_h`] heures, reste jusqu'au lever, puis le soleil la dissipe entre
//! [`ReglagesBrumeMatin::dissipation_debut_h`] et [`ReglagesBrumeMatin::dissipation_fin_h`] heures après le lever.
//! Les heures de lever et de coucher viennent de [`super::lever_coucher`] : la brume suit les saisons. Le facteur
//! est continu à toute heure (pas de saut à minuit, au coucher ni à midi). Nuit polaire : brume pleine ; jour
//! polaire : aucune.
//!
//! [`facteur_brume_matin`] est un calcul pur. Avec la feature `rendu`, [`BrumeDuMatin`] (sur une entité) applique
//! le facteur à un `FogVolume` : densité multipliée par le facteur, compensation de lumière recalculée
//! ([`crate::brume::compensation_lumiere`]). À 0, le `FogVolume` est **retiré** de l'entité : Bevy ne le marche
//! plus du tout (un volume masqué ou de densité nulle coûte encore sa marche de rayon). Il revient quand la brume
//! revient.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::{HEURES_PAR_JOUR, HeureDuMonde, ReglagesCycle, calculer, finie_ou, lever_coucher};

/// Réglages de la brume du matin : section `brume_matin` du fichier d'ambiance ([`crate::fichier`]).
#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReglagesBrumeMatin {
    /// Facteur au plus fort de la brume, dans [0, 1] (0 = jamais de brume du matin).
    pub maximum: f32,
    /// Heures après le coucher pour que la brume soit pleine, dans [0,1, 24].
    pub formation_h: f32,
    /// Heures après le lever où la dissipation commence, dans [−6, 12] (négatif : avant le lever).
    pub dissipation_debut_h: f32,
    /// Heures après le lever où la brume a disparu, dans [−6, 12], après le début de la dissipation.
    pub dissipation_fin_h: f32,
}

impl Default for ReglagesBrumeMatin {
    /// Brume pleine 5 h après le coucher, dissipée entre 0 h 30 et 3 h après le lever.
    fn default() -> Self {
        Self {
            maximum: 1.0,
            formation_h: 5.0,
            dissipation_debut_h: 0.5,
            dissipation_fin_h: 3.0,
        }
    }
}

fn lisse(bas: f32, haut: f32, x: f32) -> f32 {
    if haut <= bas {
        return if x >= haut { 1.0 } else { 0.0 };
    }
    let t = ((x - bas) / (haut - bas)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Facteur de la brume du matin dans [0, [`ReglagesBrumeMatin::maximum`]] à l'heure donnée. Calcul pur, sans
/// allocation. Réglages non finis : valeurs par défaut.
pub fn facteur_brume_matin(
    heure: &HeureDuMonde,
    cycle: &ReglagesCycle,
    reglages: &ReglagesBrumeMatin,
) -> f32 {
    let maximum = finie_ou(reglages.maximum, 0.0).clamp(0.0, 1.0);
    if maximum <= 0.0 {
        return 0.0;
    }
    let h = heure.normalisee();
    let Some((lever, coucher)) = lever_coucher(h.jour, cycle) else {
        // Jour polaire : jamais de brume du matin ; nuit polaire : brume pleine.
        return if calculer(&h, cycle).soleil.est_leve() {
            0.0
        } else {
            maximum
        };
    };
    // Tout se compte en heures depuis le dernier coucher, sur [0, 24).
    let depuis_coucher = (h.heure - coucher).rem_euclid(HEURES_PAR_JOUR);
    let nuit = (lever - coucher).rem_euclid(HEURES_PAR_JOUR);
    let formation = lisse(
        0.0,
        finie_ou(reglages.formation_h, 5.0).clamp(0.1, 24.0),
        depuis_coucher,
    );
    // Dissipation finie avant le coucher suivant (sinon saut au coucher) : bornée à 24 h après le coucher.
    let fin = (nuit + finie_ou(reglages.dissipation_fin_h, 3.0)).clamp(0.0, HEURES_PAR_JOUR);
    let debut = (nuit + finie_ou(reglages.dissipation_debut_h, 0.5)).clamp(0.0, fin);
    let dissipation = 1.0 - lisse(debut, fin, depuis_coucher);
    (maximum * formation * dissipation).clamp(0.0, maximum)
}

/// Vent à 10 m (m/s) sous lequel la brume du matin garde toute sa densité : l'air calme laisse la brume de
/// rayonnement se former.
pub const VENT_CALME_M_S: f32 = 3.0;
/// Vent à 10 m (m/s) au-delà duquel le brassage de l'air a dissipé la brume du matin.
pub const VENT_DISSIPE_M_S: f32 = 10.0;

/// Facteur de la météo sur la brume du matin, dans [0, 1] : 1 par air calme, décroissance lisse entre
/// [`VENT_CALME_M_S`] et [`VENT_DISSIPE_M_S`], moitié moins sous des précipitations pleines (la pluie lave la
/// brume). À multiplier par [`facteur_brume_matin`]. Calcul pur, sans dépendance à `mcf_meteo` (le jeu et
/// l'éditeur passent `EtatMeteo::vent_vitesse` et `EtatMeteo::precipitations`). Valeurs non finies : air calme, sec.
pub fn facteur_meteo_brume(vent_m_s: f32, precipitations: f32) -> f32 {
    let vent = finie_ou(vent_m_s, 0.0).max(0.0);
    let pluie = finie_ou(precipitations, 0.0).clamp(0.0, 1.0);
    let brassage = lisse(VENT_CALME_M_S, VENT_DISSIPE_M_S, vent);
    ((1.0 - brassage) * (1.0 - 0.5 * pluie)).clamp(0.0, 1.0)
}

#[cfg(feature = "rendu")]
pub use rendu::BrumeDuMatin;

#[cfg(feature = "rendu")]
pub(crate) fn construire(app: &mut App) {
    rendu::construire(app);
}

#[cfg(feature = "rendu")]
mod rendu {
    use super::*;
    use crate::brume::compensation_lumiere;
    use bevy::light::FogVolume;
    use bevy::transform::TransformSystems;

    /// Pas du facteur appliqué (1/64) : la densité change par petits paliers, pas à chaque image.
    const PAS: f32 = 64.0;

    /// Brume du matin sur cette entité : `volume` est la brume pleine (facteur 1). Le moteur pose sur l'entité un
    /// `FogVolume` égal à `volume`, densité multipliée par le facteur de l'heure, et le retire quand le facteur
    /// vaut 0. Ne pas poser de `FogVolume` soi-même sur cette entité.
    #[derive(Component, Debug, Clone)]
    #[require(Transform, Visibility)]
    pub struct BrumeDuMatin {
        /// Brume pleine.
        pub volume: FogVolume,
        /// `Some(d)` : `light_intensity` recalculée par [`compensation_lumiere`] pour une densité relative `d` de
        /// la texture (l'échelle vient du `Transform`) ; `None` : `light_intensity` de `volume` gardée.
        pub compensation: Option<f32>,
    }

    pub(super) fn construire(app: &mut App) {
        app.init_resource::<ReglagesCycle>()
            .init_resource::<ReglagesBrumeMatin>()
            .add_systems(PostUpdate, appliquer.before(TransformSystems::Propagate));
    }

    /// Facteur arrondi au pas, dans [0, 1].
    pub(super) fn palier(facteur: f32) -> f32 {
        if facteur.is_finite() {
            (facteur.clamp(0.0, 1.0) * PAS).round() / PAS
        } else {
            0.0
        }
    }

    fn appliquer(
        mut commandes: Commands,
        heure: Option<Res<HeureDuMonde>>,
        cycle: Res<ReglagesCycle>,
        reglages: Res<ReglagesBrumeMatin>,
        qualite: Option<Res<crate::qualite::QualiteAmbiance>>,
        mut nappes: Query<(Entity, &BrumeDuMatin, &Transform, Option<&mut FogVolume>)>,
    ) {
        // Sans heure du monde : brume pleine (scène fixe, comme le reste du cycle qui ne touche à rien).
        // Réglage Bas (lot 3e) : aucun `FogVolume`, comme un facteur nul.
        let facteur = if qualite.is_some_and(|q| !q.brume()) {
            0.0
        } else {
            heure
                .as_deref()
                .map_or(1.0, |h| palier(facteur_brume_matin(h, &cycle, &reglages)))
        };
        for (entite, brume, transform, volume) in &mut nappes {
            if facteur <= 0.0 {
                if volume.is_some() {
                    commandes.entity(entite).remove::<FogVolume>();
                }
                continue;
            }
            let mut voulu = brume.volume.clone();
            voulu.density_factor = brume.volume.density_factor * facteur;
            if let Some(d) = brume.compensation {
                voulu.light_intensity = compensation_lumiere(&voulu, transform.scale, d);
            }
            match volume {
                Some(mut v) => {
                    // Seules la densité et la lumière changent ; la dérive des nappes garde son décalage.
                    if v.density_factor != voulu.density_factor || v.light_intensity != voulu.light_intensity
                    {
                        v.density_factor = voulu.density_factor;
                        v.light_intensity = voulu.light_intensity;
                    }
                }
                None => {
                    commandes.entity(entite).insert(voulu);
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn densite(app: &App, e: Entity) -> Option<f32> {
            app.world().get::<FogVolume>(e).map(|v| v.density_factor)
        }

        #[test]
        fn le_volume_suit_l_heure_et_disparait_a_midi() {
            let mut app = App::new();
            construire(&mut app);
            app.insert_resource(HeureDuMonde { jour: 79, heure: 5.0 });
            let e = app
                .world_mut()
                .spawn(BrumeDuMatin {
                    volume: FogVolume {
                        density_factor: 0.2,
                        ..default()
                    },
                    compensation: Some(0.5),
                })
                .id();
            app.update();
            // 5 h à l'équinoxe : nuit avancée, brume pleine.
            assert_eq!(densite(&app, e), Some(0.2));
            let lumiere = app.world().get::<FogVolume>(e).map(|v| v.light_intensity);
            assert!(lumiere.is_some_and(|l| l > 1.0), "{lumiere:?}");

            // 7 h 30 : en train de se dissiper.
            app.world_mut().resource_mut::<HeureDuMonde>().heure = 7.5;
            app.update();
            let d = densite(&app, e).expect("brume encore là");
            assert!(d > 0.0 && d < 0.2, "{d}");

            // Midi : plus de FogVolume du tout.
            app.world_mut().resource_mut::<HeureDuMonde>().heure = 12.0;
            app.update();
            app.update();
            assert_eq!(densite(&app, e), None);

            // Nuit suivante : il revient.
            app.world_mut().resource_mut::<HeureDuMonde>().heure = 23.5;
            app.update();
            app.update();
            assert!(densite(&app, e).is_some_and(|d| d > 0.0));
        }

        #[test]
        fn reglage_bas_retire_la_brume_et_haut_la_rend() {
            use crate::qualite::QualiteAmbiance;
            let mut app = App::new();
            construire(&mut app);
            app.insert_resource(HeureDuMonde { jour: 79, heure: 5.0 });
            app.insert_resource(QualiteAmbiance::Haut);
            let e = app
                .world_mut()
                .spawn(BrumeDuMatin {
                    volume: FogVolume {
                        density_factor: 0.2,
                        ..default()
                    },
                    compensation: None,
                })
                .id();
            app.update();
            assert_eq!(densite(&app, e), Some(0.2));
            *app.world_mut().resource_mut::<QualiteAmbiance>() = QualiteAmbiance::Bas;
            app.update();
            app.update();
            assert_eq!(densite(&app, e), None, "Bas : aucun FogVolume");
            *app.world_mut().resource_mut::<QualiteAmbiance>() = QualiteAmbiance::Haut;
            app.update();
            app.update();
            assert_eq!(densite(&app, e), Some(0.2));
        }

        #[test]
        fn palier_borne() {
            assert_eq!(palier(0.0), 0.0);
            assert_eq!(palier(1.0), 1.0);
            assert_eq!(palier(0.5), 0.5);
            assert_eq!(palier(0.004), 0.0);
            assert_eq!(palier(f32::NAN), 0.0);
            assert_eq!(palier(7.0), 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(jour: u32, heure: f32) -> f32 {
        facteur_brume_matin(
            &HeureDuMonde { jour, heure },
            &ReglagesCycle::default(),
            &ReglagesBrumeMatin::default(),
        )
    }

    #[test]
    fn pleine_avant_l_aube_nulle_l_apres_midi() {
        // Équinoxe à 43,6° N : lever ≈ 6 h, coucher ≈ 18 h.
        assert_eq!(f(79, 15.0), 0.0);
        assert_eq!(f(79, 18.0), 0.0);
        assert!(f(79, 20.0) > 0.2 && f(79, 20.0) < 0.8, "{}", f(79, 20.0));
        assert_eq!(f(79, 2.0), 1.0);
        assert_eq!(f(79, 6.2), 1.0);
        let pendant = f(79, 7.5);
        assert!(pendant > 0.1 && pendant < 0.9, "{pendant}");
        assert_eq!(f(79, 9.5), 0.0);
    }

    #[test]
    fn continue_a_toute_heure() {
        // Pas de saut : écart borné entre deux instants à 1 minute d'écart, sur plusieurs saisons.
        for jour in [0, 79, 172, 266, 355] {
            let mut avant = f(jour, 0.0);
            for minute in 1..(24 * 60) {
                let x = f(jour, minute as f32 / 60.0);
                assert!(
                    (x - avant).abs() < 0.03,
                    "jour {jour} minute {minute} : {avant} → {x}"
                );
                avant = x;
            }
            // Minuit : le jour suivant reprend presque où le jour finit.
            assert!((f(jour, 23.99) - f(jour + 1, 0.0)).abs() < 0.03);
        }
    }

    #[test]
    fn suit_les_saisons() {
        // Solstice d'hiver : lever ≈ 7 h 40, la brume est encore pleine à 7 h ; en été (lever ≈ 4 h 20), elle
        // se dissipe déjà à 6 h.
        assert_eq!(f(355, 7.0), 1.0);
        assert!(f(172, 6.0) < 0.6, "{}", f(172, 6.0));
    }

    #[test]
    fn la_meteo_dissipe_la_brume() {
        assert_eq!(facteur_meteo_brume(0.0, 0.0), 1.0);
        assert_eq!(facteur_meteo_brume(VENT_CALME_M_S, 0.0), 1.0);
        // Préréglages de `mcf_meteo` : Clair (vent 5 m/s) ≈ 0,8 ; Nuageux (9 m/s) presque rien.
        let clair = facteur_meteo_brume(5.0, 0.0);
        assert!(clair > 0.75 && clair < 0.85, "{clair}");
        let nuageux = facteur_meteo_brume(9.0, 0.0);
        assert!(nuageux > 0.0 && nuageux < 0.1, "{nuageux}");
        assert_eq!(facteur_meteo_brume(VENT_DISSIPE_M_S, 0.0), 0.0);
        assert_eq!(facteur_meteo_brume(25.0, 1.0), 0.0);
        assert_eq!(facteur_meteo_brume(1.0, 1.0), 0.5);
        // Décroît avec le vent, sans saut.
        let mut avant = 1.0;
        for i in 0..=120 {
            let x = facteur_meteo_brume(i as f32 * 0.1, 0.0);
            assert!(
                x <= avant && avant - x < 0.03,
                "vent {} : {avant} → {x}",
                i as f32 * 0.1
            );
            avant = x;
        }
        for (v, p) in [
            (f32::NAN, f32::NAN),
            (f32::INFINITY, 0.0),
            (-5.0, -1.0),
            (0.0, 7.0),
        ] {
            let x = facteur_meteo_brume(v, p);
            assert!(x.is_finite() && (0.0..=1.0).contains(&x), "{v} {p} → {x}");
        }
    }

    #[test]
    fn polaire_et_reglages_fous() {
        let polaire = ReglagesCycle {
            latitude_deg: 80.0,
            ..default()
        };
        let r = ReglagesBrumeMatin::default();
        // Été polaire : soleil toujours levé, aucune brume ; hiver polaire : brume pleine.
        assert_eq!(
            facteur_brume_matin(
                &HeureDuMonde {
                    jour: 172,
                    heure: 3.0
                },
                &polaire,
                &r
            ),
            0.0
        );
        assert_eq!(
            facteur_brume_matin(
                &HeureDuMonde {
                    jour: 355,
                    heure: 12.0
                },
                &polaire,
                &r
            ),
            1.0
        );
        let fous = ReglagesBrumeMatin {
            maximum: f32::NAN,
            formation_h: f32::INFINITY,
            dissipation_debut_h: f32::NAN,
            dissipation_fin_h: -1e9,
        };
        let cycle = ReglagesCycle::default();
        for i in 0..48 {
            let x = facteur_brume_matin(
                &HeureDuMonde {
                    jour: 79,
                    heure: i as f32 * 0.5,
                },
                &cycle,
                &fous,
            );
            assert!(x.is_finite() && (0.0..=1.0).contains(&x));
        }
        let demi = ReglagesBrumeMatin {
            maximum: 0.4,
            ..default()
        };
        assert_eq!(
            facteur_brume_matin(&HeureDuMonde { jour: 79, heure: 3.0 }, &cycle, &demi),
            0.4
        );
    }
}
