//! Réglage de qualité de l'ambiance, lot 3e (`mcf/docs/cycle-jour-nuit-jeu.md` § 4).
//!
//! [`QualiteAmbiance`] bascule à chaud la brume volumétrique, pour le jeu et l'éditeur (pas de code en double) :
//!
//! | | Haut | Bas |
//! |---|---|---|
//! | `VolumetricFog` sur les caméras [`CameraAmbiance`] | oui, [`PAS_BRUME_HAUT`] pas | non |
//! | `VolumetricFogHalfResolution` (`[bevy-patch]`, #198) | oui | non |
//! | `VolumetricLight` sur les lumières [`SoleilAmbiance`] (rayons) | oui | non |
//! | Boîtes [`crate::cycle::brume_matin::BrumeDuMatin`] | posées selon l'heure | aucun `FogVolume` |
//!
//! Atmosphère, soleil, lune, exposition, étoiles et allumage de nuit ne changent pas : ils sont là dans les deux
//! réglages. `VolumetricLight` sur une lampe ponctuelle reste interdit (relance la 2e marche de rayon, § 5 de la
//! spec) : seules les lumières marquées [`SoleilAmbiance`] le reçoivent.
//!
//! Sans la ressource, ce module ne touche à rien (la démo pose sa brume elle-même). L'application qui veut le
//! réglage l'insère : **Bas** par défaut tant que le coût du cycle n'est pas mesuré (décision de Boss, 2026-12-11).
//! Coût mesuré du réglage Haut (passe `volumetric_lighting`, RTX 3060 Ti, 1080p) : aube 0,78 / 1,05 / 1,19 ms,
//! ville 0,43 / 0,48 / 1,05 ms (moyenne / p99 / pic, PR #198).
//!
//! [`PorteeOmbres`] règle les cascades d'ombre de toutes les lumières directionnelles (soleil, lune) : le coût des
//! ombres sur le fil de rendu croît avec le nombre d'entités dans les cascades (4 vues d'ombre × entités, consigne
//! C-2026-12-15-E3). Même règle : sans la ressource, rien ne change ; l'application la choisit (qualité graphique).
//! Les cascades doivent couvrir les boîtes de brume (piège 3 de [`crate::brume`]).

use bevy::light::{
    CascadeShadowConfig, CascadeShadowConfigBuilder, VolumetricFog, VolumetricFogHalfResolution,
    VolumetricLight,
};
use bevy::prelude::*;

/// Pas de la marche de rayon de la brume en réglage Haut (64 chez Bevy) : budget ≤ 1,5 ms tenu (PR #198).
pub const PAS_BRUME_HAUT: u32 = 32;

/// Qualité de l'ambiance. À insérer par l'application (voir la doc du module) ; changer la valeur bascule à chaud.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QualiteAmbiance {
    /// Brume volumétrique, rayons du soleil, brume du matin.
    Haut,
    /// Sans brume volumétrique : atmosphère, soleil, lune, étoiles seulement.
    #[default]
    Bas,
}

impl QualiteAmbiance {
    /// Brume volumétrique active.
    pub fn brume(self) -> bool {
        self == Self::Haut
    }
}

/// Caméra qui reçoit la brume volumétrique en réglage Haut. Ne pas poser `VolumetricFog` soi-même sur elle.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct CameraAmbiance;

/// Lumière directionnelle (soleil) qui reçoit `VolumetricLight` (rayons dans la brume) en réglage Haut. Elle doit
/// avoir ses ombres (Bevy l'exige) et des cascades qui couvrent les boîtes de brume (piège 3 de [`crate::brume`]).
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct SoleilAmbiance;

/// Brume de la caméra en réglage Haut (ambiante nulle : piège 2 de [`crate::brume`] ; pas de gigue : image stable).
pub fn brume_camera() -> VolumetricFog {
    VolumetricFog {
        ambient_intensity: 0.0,
        step_count: PAS_BRUME_HAUT,
        jitter: 0.0,
        ..default()
    }
}

/// Portée des ombres des lumières directionnelles. À insérer par l'application ; changer la valeur s'applique à
/// chaud. Les cascades suivent une progression géométrique de [`Self::premiere_cascade_m`] à [`Self::portee_m`] :
/// la 1re reste serrée (ombres nettes de près) quelle que soit la portée.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct PorteeOmbres {
    /// Distance de la caméra au-delà de laquelle rien ne projette d'ombre (m).
    pub portee_m: f32,
    /// Fin de la 1re cascade (m).
    pub premiere_cascade_m: f32,
    /// Nombre de cascades (1 à 4).
    pub cascades: usize,
}

impl PorteeOmbres {
    /// Portée de l'éditeur (décision de Boss, 2026-12-15) : 1 200 m, 1re cascade à 40 m, 3 cascades (E3 : +20 %
    /// d'images par seconde en survol par rapport à 4, sans perte visible sur les captures avant / après).
    pub const EDITEUR: Self = Self {
        portee_m: 1_200.0,
        premiere_cascade_m: 40.0,
        cascades: 3,
    };

    /// Cascades de ce réglage. Valeurs hors bornes ramenées dans les bornes (portée au moins 2 × la 1re cascade,
    /// 1re cascade d'au moins 1 m, 1 à 4 cascades).
    pub fn config(&self) -> CascadeShadowConfig {
        let premiere = if self.premiere_cascade_m.is_finite() {
            self.premiere_cascade_m.max(1.0)
        } else {
            40.0
        };
        let portee = if self.portee_m.is_finite() {
            self.portee_m.max(2.0 * premiere)
        } else {
            2.0 * premiere
        };
        CascadeShadowConfigBuilder {
            num_cascades: self.cascades.clamp(1, 4),
            first_cascade_far_bound: premiere,
            maximum_distance: portee,
            ..default()
        }
        .build()
    }
}

impl Default for PorteeOmbres {
    fn default() -> Self {
        Self::EDITEUR
    }
}

pub(crate) fn construire(app: &mut App) {
    app.add_systems(PostUpdate, (appliquer, appliquer_ombres));
}

/// Pose les cascades de [`PorteeOmbres`] sur chaque lumière directionnelle : toutes quand le réglage change, sinon
/// seulement les lumières nouvelles. Coût sans changement : une lecture de la ressource.
fn appliquer_ombres(
    mut commandes: Commands,
    portee: Option<Res<PorteeOmbres>>,
    lumieres: Query<(Entity, Ref<DirectionalLight>)>,
) {
    let Some(portee) = portee else {
        return;
    };
    let tout = portee.is_changed();
    let config = portee.config();
    for (entite, lumiere) in &lumieres {
        if tout || lumiere.is_added() {
            commandes.entity(entite).insert(config.clone());
        }
    }
}

/// Pose ou retire les composants du réglage. Coût sans changement : une lecture par caméra et par soleil marqués.
fn appliquer(
    mut commandes: Commands,
    qualite: Option<Res<QualiteAmbiance>>,
    cameras: Query<(Entity, Has<VolumetricFog>), With<CameraAmbiance>>,
    soleils: Query<(Entity, Has<VolumetricLight>), With<SoleilAmbiance>>,
) {
    let Some(qualite) = qualite else {
        return;
    };
    let haut = qualite.brume();
    for (entite, a_la_brume) in &cameras {
        if haut && !a_la_brume {
            commandes
                .entity(entite)
                .insert((brume_camera(), VolumetricFogHalfResolution));
        } else if !haut && a_la_brume {
            commandes
                .entity(entite)
                .remove::<(VolumetricFog, VolumetricFogHalfResolution)>();
        }
    }
    for (entite, a_les_rayons) in &soleils {
        if haut && !a_les_rayons {
            commandes.entity(entite).insert(VolumetricLight);
        } else if !haut && a_les_rayons {
            commandes.entity(entite).remove::<VolumetricLight>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        construire(&mut app);
        app
    }

    #[test]
    fn bas_par_defaut() {
        assert_eq!(QualiteAmbiance::default(), QualiteAmbiance::Bas);
        assert!(!QualiteAmbiance::Bas.brume());
        assert!(QualiteAmbiance::Haut.brume());
        assert_eq!(brume_camera().step_count, PAS_BRUME_HAUT);
    }

    #[test]
    fn sans_la_ressource_rien_ne_change() {
        let mut app = app();
        let camera = app.world_mut().spawn(CameraAmbiance).id();
        let pose_a_la_main = app
            .world_mut()
            .spawn((CameraAmbiance, VolumetricFog::default()))
            .id();
        app.update();
        assert!(app.world().get::<VolumetricFog>(camera).is_none());
        assert!(app.world().get::<VolumetricFog>(pose_a_la_main).is_some());
    }

    #[test]
    fn bascule_a_chaud_dans_les_deux_sens() {
        let mut app = app();
        app.insert_resource(QualiteAmbiance::Bas);
        let camera = app.world_mut().spawn(CameraAmbiance).id();
        let soleil = app.world_mut().spawn(SoleilAmbiance).id();
        let autre = app.world_mut().spawn_empty().id();
        app.update();
        assert!(app.world().get::<VolumetricFog>(camera).is_none());
        assert!(app.world().get::<VolumetricLight>(soleil).is_none());

        for _ in 0..3 {
            *app.world_mut().resource_mut::<QualiteAmbiance>() = QualiteAmbiance::Haut;
            app.update();
            let brume = app.world().get::<VolumetricFog>(camera).expect("brume en Haut");
            assert_eq!(brume.step_count, PAS_BRUME_HAUT);
            assert_eq!(brume.ambient_intensity, 0.0);
            assert!(app.world().get::<VolumetricFogHalfResolution>(camera).is_some());
            assert!(app.world().get::<VolumetricLight>(soleil).is_some());
            // Entité non marquée : jamais touchée.
            assert!(app.world().get::<VolumetricFog>(autre).is_none());
            assert!(app.world().get::<VolumetricLight>(autre).is_none());

            *app.world_mut().resource_mut::<QualiteAmbiance>() = QualiteAmbiance::Bas;
            app.update();
            assert!(app.world().get::<VolumetricFog>(camera).is_none());
            assert!(app.world().get::<VolumetricFogHalfResolution>(camera).is_none());
            assert!(app.world().get::<VolumetricLight>(soleil).is_none());
        }
    }

    #[test]
    fn portee_des_ombres() {
        let mut app = app();
        let soleil = app.world_mut().spawn(DirectionalLight::default()).id();
        app.update();
        let defaut = app.world().get::<CascadeShadowConfig>(soleil).cloned();
        // Sans la ressource : cascades de Bevy (posées par le composant requis), pas les nôtres.
        assert!(defaut.as_ref().is_none_or(|c| c.bounds.last() != Some(&1_200.0)));

        app.insert_resource(PorteeOmbres::EDITEUR);
        app.update();
        let c = app
            .world()
            .get::<CascadeShadowConfig>(soleil)
            .expect("cascades posées")
            .clone();
        assert_eq!(c.bounds.len(), 3);
        assert_eq!(c.bounds[0], 40.0);
        assert!((c.bounds[2] - 1_200.0).abs() < 1e-3, "{:?}", c.bounds);

        // Lumière ajoutée après coup (lune) : mêmes cascades.
        let lune = app.world_mut().spawn(DirectionalLight::default()).id();
        app.update();
        let l = app
            .world()
            .get::<CascadeShadowConfig>(lune)
            .expect("cascades de la lune");
        assert_eq!(l.bounds, c.bounds);

        // Changement à chaud.
        app.world_mut().resource_mut::<PorteeOmbres>().portee_m = 300.0;
        app.update();
        let c = app.world().get::<CascadeShadowConfig>(soleil).expect("cascades");
        assert!((c.bounds[2] - 300.0).abs() < 1e-3, "{:?}", c.bounds);
    }

    #[test]
    fn portee_hors_bornes_ramenee() {
        let p = PorteeOmbres {
            portee_m: f32::NAN,
            premiere_cascade_m: -5.0,
            cascades: 9,
        };
        let c = p.config();
        assert_eq!(c.bounds.len(), 4);
        assert!(
            c.bounds.iter().all(|b| b.is_finite() && *b > 0.0),
            "{:?}",
            c.bounds
        );
    }

    #[test]
    fn camera_ajoutee_apres_coup() {
        let mut app = app();
        app.insert_resource(QualiteAmbiance::Haut);
        app.update();
        let camera = app.world_mut().spawn(CameraAmbiance).id();
        app.update();
        assert!(app.world().get::<VolumetricFog>(camera).is_some());
    }
}
