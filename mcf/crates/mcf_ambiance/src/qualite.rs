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

use bevy::light::{VolumetricFog, VolumetricFogHalfResolution, VolumetricLight};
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

pub(crate) fn construire(app: &mut App) {
    app.add_systems(PostUpdate, appliquer);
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
    fn camera_ajoutee_apres_coup() {
        let mut app = app();
        app.insert_resource(QualiteAmbiance::Haut);
        app.update();
        let camera = app.world_mut().spawn(CameraAmbiance).id();
        app.update();
        assert!(app.world().get::<VolumetricFog>(camera).is_some());
    }
}
