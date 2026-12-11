//! Rendu du cycle jour / nuit, lot 3b (feature `rendu`) : le soleil, la lune et l'exposition suivent
//! [`HeureDuMonde`].
//!
//! Utilisation :
//! - poser [`SoleilDuCycle`] sur la `DirectionalLight` du soleil, [`LuneDuCycle`] sur une seconde
//!   `DirectionalLight` (avec le ciel de Bevy : `SunDisk::EARTH` sur le soleil, [`DISQUE_LUNE`] sur la lune) ;
//! - poser [`ExpositionDuCycle`] sur la caméra (elle reçoit `Exposure`) ;
//! - insérer [`HeureDuMonde`] et la faire avancer (le jeu : heure du serveur ; l'éditeur : curseur). **Sans cette
//!   ressource, le système ne fait rien** : les scènes à lumière fixe ne changent pas.
//!
//! Réglages : [`ReglagesCycle`] et [`ReglagesLumiereCycle`] (valeurs par défaut posées par le plugin, à remplacer
//! par celles du fichier d'ambiance : [`crate::fichier::FichierAmbiance::inserer`]).
//!
//! Le système tourne dans `PostUpdate`, avant la propagation des `Transform` : l'heure écrite dans `Update` se voit
//! dans la même image. Il n'écrit les lumières que si l'heure ou un réglage change, ou si une entité marquée
//! arrive : aucun travail ni aucune détection de changement inutile quand l'heure est figée. L'état du ciel est
//! publié dans la ressource [`EtatCycle`].
//!
//! Limite connue : le disque de la lune est toujours plein (la phase règle seulement son éclairement). Étoiles,
//! brume du matin et lampadaires (lot 3c) : [`super::etoiles`], [`super::brume_matin`],
//! [`crate::lumieres::AllumageDeNuit`].

use bevy::camera::Exposure;
use bevy::light::SunDisk;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use super::lumiere::{LumiereAstre, ReglagesLumiereCycle, eclairer};
use super::{EtatCycle, HeureDuMonde, ReglagesCycle, calculer};

/// Disque de la lune pour le ciel de Bevy : diamètre apparent moyen 0,518° (31′), éclat physique.
pub const DISQUE_LUNE: SunDisk = SunDisk {
    angular_size: 0.009_04,
    intensity: 1.0,
};

/// Marque la lumière directionnelle du soleil : orientation, éclairement, couleur et ombres suivent l'heure.
#[derive(Component, Debug, Default, Clone, Copy)]
#[require(DirectionalLight)]
pub struct SoleilDuCycle;

/// Marque la lumière directionnelle de la lune : orientation, éclairement (phase), couleur et ombres suivent l'heure.
#[derive(Component, Debug, Default, Clone, Copy)]
#[require(DirectionalLight)]
pub struct LuneDuCycle;

/// Marque une caméra dont l'exposition (EV100) suit la hauteur du soleil.
#[derive(Component, Debug, Default, Clone, Copy)]
#[require(Exposure)]
pub struct ExpositionDuCycle;

/// Réglages par défaut et système du cycle.
pub(crate) fn construire(app: &mut App) {
    app.init_resource::<ReglagesCycle>()
        .init_resource::<ReglagesLumiereCycle>()
        .add_systems(
            PostUpdate,
            appliquer_cycle
                .run_if(resource_exists::<HeureDuMonde>)
                .before(TransformSystems::Propagate),
        );
}

/// Orientation d'une lumière directionnelle (elle éclaire vers son −Z local) pour un astre dans la direction
/// unitaire `vers_l_astre` (repère MCF). Astre au zénith ou au nadir : orientation stable quand même.
pub fn orientation_lumiere(vers_l_astre: Vec3) -> Quat {
    Transform::IDENTITY.looking_to(-vers_l_astre, Vec3::Y).rotation
}

fn appliquer_cycle(
    mut commandes: Commands,
    heure: Res<HeureDuMonde>,
    reglages: Res<ReglagesCycle>,
    reglages_lumiere: Res<ReglagesLumiereCycle>,
    etat_publie: Option<ResMut<EtatCycle>>,
    mut soleils: Query<(Ref<SoleilDuCycle>, &mut DirectionalLight, &mut Transform), Without<LuneDuCycle>>,
    mut lunes: Query<(Ref<LuneDuCycle>, &mut DirectionalLight, &mut Transform), Without<SoleilDuCycle>>,
    mut cameras: Query<(Ref<ExpositionDuCycle>, &mut Exposure)>,
) {
    let change = heure.is_changed() || reglages.is_changed() || reglages_lumiere.is_changed();
    let arrivees = soleils.iter().any(|(m, ..)| m.is_added())
        || lunes.iter().any(|(m, ..)| m.is_added())
        || cameras.iter().any(|(m, _)| m.is_added());
    if !change && !arrivees && etat_publie.is_some() {
        return;
    }
    let etat = calculer(&heure, &reglages);
    let lumiere = eclairer(&etat, &reglages_lumiere);
    match etat_publie {
        Some(mut publie) => {
            if *publie != etat {
                *publie = etat;
            }
        }
        None => commandes.insert_resource(etat),
    }
    for (marque, mut l, mut t) in &mut soleils {
        if change || marque.is_added() {
            appliquer(&mut l, &mut t, etat.soleil.direction(), &lumiere.soleil);
        }
    }
    for (marque, mut l, mut t) in &mut lunes {
        if change || marque.is_added() {
            appliquer(&mut l, &mut t, etat.lune.direction(), &lumiere.lune);
        }
    }
    for (marque, mut exposition) in &mut cameras {
        if change || marque.is_added() {
            exposition.ev100 = lumiere.ev100;
        }
    }
}

fn appliquer(
    lumiere: &mut DirectionalLight,
    transform: &mut Transform,
    vers_l_astre: Vec3,
    astre: &LumiereAstre,
) {
    lumiere.illuminance = astre.lux;
    lumiere.color = astre.couleur;
    lumiere.shadow_maps_enabled = astre.ombres;
    transform.rotation = orientation_lumiere(vers_l_astre);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Réglages où la pleine lune tombe le jour 79 à 0 h (équinoxe) : lune pleine, haute au sud à minuit.
    fn reglages_pleine_lune() -> ReglagesCycle {
        let defaut = ReglagesCycle::default();
        let origine = (0.5 - 79.0 / f64::from(defaut.mois_lunaire_jours)).rem_euclid(1.0);
        ReglagesCycle {
            phase_lune_origine: origine as f32,
            ..defaut
        }
    }

    fn lumiere(app: &App, entite: Entity) -> DirectionalLight {
        *app.world()
            .get::<DirectionalLight>(entite)
            .expect("lumière directionnelle requise par la marque")
    }

    fn eclaire_vers(app: &App, entite: Entity) -> Vec3 {
        app.world()
            .get::<Transform>(entite)
            .expect("Transform requis par DirectionalLight")
            .rotation
            * Vec3::NEG_Z
    }

    #[test]
    fn soleil_lune_et_exposition_suivent_l_heure() {
        let mut app = App::new();
        construire(&mut app);
        app.insert_resource(reglages_pleine_lune());
        app.insert_resource(HeureDuMonde {
            jour: 79,
            heure: 12.0,
        });
        let soleil = app.world_mut().spawn(SoleilDuCycle).id();
        let lune = app.world_mut().spawn(LuneDuCycle).id();
        let camera = app.world_mut().spawn(ExpositionDuCycle).id();
        app.update();

        // Midi : soleil au sud, la lumière part vers le nord (−Z) et descend ; il porte les ombres.
        let s = lumiere(&app, soleil);
        assert!(s.shadow_maps_enabled && s.illuminance == 130_000.0);
        let v = eclaire_vers(&app, soleil);
        assert!(v.z < -0.5 && v.y < -0.5, "{v}");
        assert!(!lumiere(&app, lune).shadow_maps_enabled);
        let ev = app.world().get::<Exposure>(camera).expect("Exposure").ev100;
        assert!(ev > 14.5, "{ev}");
        let etat = *app.world().resource::<EtatCycle>();
        assert!(etat.soleil.est_leve());

        // Minuit : la lune porte les ombres, l'exposition descend à celle de la nuit.
        app.world_mut().resource_mut::<HeureDuMonde>().heure = 0.0;
        app.update();
        assert!(!lumiere(&app, soleil).shadow_maps_enabled);
        let l = lumiere(&app, lune);
        assert!(l.shadow_maps_enabled, "pleine lune levée");
        assert!((l.illuminance - 3.0).abs() < 0.01, "{}", l.illuminance);
        // Pleine lune au sud vers minuit : lumière vers le nord, du haut vers le bas.
        let v = eclaire_vers(&app, lune);
        assert!(v.z < -0.3 && v.y < -0.3, "{v}");
        assert_eq!(app.world().get::<Exposure>(camera).expect("Exposure").ev100, 4.0);
        assert!(!app.world().resource::<EtatCycle>().soleil.est_leve());
    }

    #[test]
    fn une_entite_marquee_plus_tard_est_reglee_tout_de_suite() {
        let mut app = App::new();
        construire(&mut app);
        app.insert_resource(HeureDuMonde {
            jour: 79,
            heure: 12.0,
        });
        app.update();
        app.update();
        // Heure figée : rien n'a changé, mais une nouvelle caméra marquée reçoit l'exposition du moment.
        let camera = app.world_mut().spawn(ExpositionDuCycle).id();
        app.update();
        let ev = app.world().get::<Exposure>(camera).expect("Exposure").ev100;
        assert!(ev > 14.5, "{ev}");
    }

    #[test]
    fn sans_heure_du_monde_rien_ne_bouge() {
        let mut app = App::new();
        construire(&mut app);
        let soleil = app
            .world_mut()
            .spawn((
                SoleilDuCycle,
                DirectionalLight {
                    illuminance: 123.0,
                    ..default()
                },
            ))
            .id();
        app.update();
        assert_eq!(lumiere(&app, soleil).illuminance, 123.0);
        assert!(app.world().get_resource::<EtatCycle>().is_none());
    }

    #[test]
    fn orientation_stable_au_zenith() {
        let q = orientation_lumiere(Vec3::Y);
        assert!(q.is_finite());
        assert!((q * Vec3::NEG_Z - Vec3::NEG_Y).length() < 1e-5);
        let q = orientation_lumiere(Vec3::new(0.0, -1.0, 0.0));
        assert!((q * Vec3::NEG_Z - Vec3::Y).length() < 1e-5);
    }
}
