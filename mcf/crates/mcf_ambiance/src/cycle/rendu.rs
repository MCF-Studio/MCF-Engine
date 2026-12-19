//! Rendu du cycle jour / nuit, lot 3b (feature `rendu`) : le soleil, la lune et l'exposition suivent
//! [`HeureDuMonde`].
//!
//! Utilisation :
//! - poser [`SoleilDuCycle`] sur la `DirectionalLight` du soleil, [`LuneDuCycle`] sur une seconde
//!   `DirectionalLight` (avec le ciel de Bevy : `SunDisk::EARTH` sur le soleil, [`DISQUE_LUNE`] sur la lune) ;
//! - **soleil et lune en entités racines** (sans `ChildOf`) : le cycle écrit la rotation LOCALE ; sous un parent
//!   tourné, le vrai soleil n'est plus celui du cycle (jeu noir à 19 h : soleil enfant d'un nœud de scène, couché à
//!   18 h 24 au lieu de 19 h 37, C-2026-12-16-E5). Pas de compensation par le `GlobalTransform` du parent (une image
//!   de retard, visible avec une heure figée) : un avertissement est écrit une fois par entité
//!   ([`AstresHorsRacine`]) ;
//! - poser [`ExpositionDuCycle`] sur la caméra (elle reçoit `Exposure`), ou [`NuitLisibleDuCycle`] pour une
//!   caméra de jeu dont la nuit doit rester lisible hors des villes (lumière ambiante du ciel de nuit, exposition
//!   plafonnée) ;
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
use bevy::light::{AtmosphereEnvironmentMapLight, SunDisk};
use bevy::prelude::*;
use bevy::render::view::ColorGrading;
use bevy::transform::TransformSystems;

use super::lumiere::{
    LumiereAstre, LumiereCycle, ReglagesEtalonnage, ReglagesLumiereCycle, eclairer, etalonner,
    intensite_environnement,
};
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

/// Marque une caméra de jeu dont la nuit reste lisible, même loin des lumières : en plus de
/// [`ExpositionDuCycle`], elle reçoit une `AmbientLight` (lumière du ciel de nuit, plus forte sous la lune) ajoutée
/// à la `GlobalAmbientLight` de la scène, et son exposition est plafonnée la nuit
/// ([`ReglagesLumiereCycle::ev100_nuit_lisible`]). Le jour, l'`AmbientLight` est égale à la `GlobalAmbientLight`.
/// Une scène de ville déjà éclairée (rues, néons) peut s'en passer.
#[derive(Component, Debug, Default, Clone, Copy)]
#[require(ExpositionDuCycle, AmbientLight)]
pub struct NuitLisibleDuCycle;

/// Marque une caméra dont l'étalonnage (`ColorGrading` : exposition, température, teinte, saturation, contraste)
/// suit la hauteur du soleil ([`ReglagesEtalonnage`], ton chaud au lever et au coucher). L'application ne doit pas
/// écrire elle-même ce `ColorGrading`.
#[derive(Component, Debug, Default, Clone, Copy)]
#[require(ColorGrading)]
pub struct EtalonnageDuCycle;

/// Système du cycle (`PostUpdate`) : soleil, lune, exposition. L'exposition adaptative
/// ([`crate::exposition`]) tourne après lui.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct MiseAJourCycle;

/// Réglages par défaut et système du cycle.
pub(crate) fn construire(app: &mut App) {
    app.init_resource::<ReglagesCycle>()
        .init_resource::<ReglagesLumiereCycle>()
        .init_resource::<ReglagesEtalonnage>()
        .init_resource::<AstresHorsRacine>()
        .add_systems(
            PostUpdate,
            (
                appliquer_cycle
                    .run_if(resource_exists::<HeureDuMonde>)
                    .in_set(MiseAJourCycle)
                    .before(TransformSystems::Propagate),
                signaler_astres_enfants,
            ),
        );
}

/// Soleils et lunes du cycle trouvés avec un parent (`ChildOf`), déjà signalés : un avertissement par entité.
#[derive(Resource, Debug, Default)]
pub struct AstresHorsRacine(pub std::collections::HashSet<Entity>);

/// Avertit (une fois par entité) qu'un [`SoleilDuCycle`] ou une [`LuneDuCycle`] a un parent : le cycle écrit la
/// rotation locale, l'astre réel ne suit donc pas l'heure (voir le module).
fn signaler_astres_enfants(
    astres: Query<(Entity, &ChildOf, Has<SoleilDuCycle>), Or<(With<SoleilDuCycle>, With<LuneDuCycle>)>>,
    mut signales: ResMut<AstresHorsRacine>,
) {
    for (entite, parent, soleil) in &astres {
        if signales.0.insert(entite) {
            warn!(
                "cycle jour / nuit : {} {entite} est l'enfant de {} ; le cycle écrit sa rotation locale, l'astre \
                 réel ne suit pas l'heure. Le poser en entité racine.",
                if soleil { "le soleil" } else { "la lune" },
                parent.parent()
            );
        }
    }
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
    reglages_etalonnage: Res<ReglagesEtalonnage>,
    etat_publie: Option<ResMut<EtatCycle>>,
    mut soleils: Query<(Ref<SoleilDuCycle>, &mut DirectionalLight, &mut Transform), Without<LuneDuCycle>>,
    mut lunes: Query<(Ref<LuneDuCycle>, &mut DirectionalLight, &mut Transform), Without<SoleilDuCycle>>,
    ambiante_globale: Option<Res<GlobalAmbientLight>>,
    mut cameras: Query<(
        Ref<ExpositionDuCycle>,
        &mut Exposure,
        Option<(Ref<NuitLisibleDuCycle>, &mut AmbientLight)>,
        Option<&mut AtmosphereEnvironmentMapLight>,
        Option<&mut crate::exposition::ExpositionAdaptative>,
    )>,
    mut etalonnages: Query<(Ref<EtalonnageDuCycle>, &mut ColorGrading)>,
) {
    let change = heure.is_changed()
        || reglages.is_changed()
        || reglages_lumiere.is_changed()
        || reglages_etalonnage.is_changed()
        || ambiante_globale.as_ref().is_some_and(|a| a.is_changed());
    let arrivees = soleils.iter().any(|(m, ..)| m.is_added())
        || lunes.iter().any(|(m, ..)| m.is_added())
        || cameras
            .iter()
            .any(|(m, _, n, ..)| m.is_added() || n.is_some_and(|(n, _)| n.is_added()))
        || etalonnages.iter().any(|(m, _)| m.is_added());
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
    let etalonnage = etalonner(etat.soleil.hauteur_deg, &reglages_etalonnage);
    for (marque, mut grading) in &mut etalonnages {
        if change || marque.is_added() {
            appliquer_etalonnage(&mut grading, &etalonnage);
        }
    }
    let globale = ambiante_globale.as_deref();
    for (marque, mut exposition, nuit_lisible, ciel, adaptative) in &mut cameras {
        let ev100 = match nuit_lisible {
            Some((nuit, mut ambiante)) => {
                if !(change || marque.is_added() || nuit.is_added()) {
                    continue;
                }
                *ambiante = ambiante_nuit(globale, &lumiere);
                lumiere.ev100_nuit_lisible
            }
            None => {
                if !(change || marque.is_added()) {
                    continue;
                }
                lumiere.ev100
            }
        };
        // Caméra à exposition adaptative : le cycle donne l'exposition de dehors, l'adaptation écrit `Exposure`.
        match adaptative {
            Some(mut a) => a.ev100_exterieur = ev100,
            None => exposition.ev100 = ev100,
        }
        // Lumière du ciel de Bevy : éteinte en douceur sous l'horizon, à la mesure de l'exposition (E6-3).
        if let Some(mut ciel) = ciel {
            let intensite = intensite_environnement(etat.soleil.hauteur_deg, ev100, &reglages_lumiere);
            if ciel.intensity != intensite {
                ciel.intensity = intensite;
            }
        }
    }
}

/// `AmbientLight` d'une caméra « nuit lisible » : la lumière ambiante de la scène plus celle du ciel de nuit.
fn ambiante_nuit(globale: Option<&GlobalAmbientLight>, lumiere: &LumiereCycle) -> AmbientLight {
    let (base, lumieres_cuites) = globale.map_or((LinearRgba::BLACK, true), |g| {
        (
            g.color.to_linear() * g.brightness.max(0.0),
            g.affects_lightmapped_meshes,
        )
    });
    let nuit = lumiere.ambiante_nuit_couleur.to_linear() * lumiere.ambiante_nuit_cd_m2;
    AmbientLight {
        color: Color::LinearRgba(LinearRgba::rgb(
            base.red + nuit.red,
            base.green + nuit.green,
            base.blue + nuit.blue,
        )),
        brightness: 1.0,
        affects_lightmapped_meshes: lumieres_cuites,
    }
}

/// Écrit `e` dans `grading` (sections ombres, tons moyens, hautes lumières : même saturation et même contraste).
fn appliquer_etalonnage(grading: &mut ColorGrading, e: &super::lumiere::Etalonnage) {
    grading.global.exposure = e.exposition_ev;
    grading.global.temperature = e.temperature;
    grading.global.tint = e.teinte;
    for section in [
        &mut grading.shadows,
        &mut grading.midtones,
        &mut grading.highlights,
    ] {
        section.saturation = e.saturation;
        section.contrast = e.contraste;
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
            annee_reelle: None,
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
    fn soleil_enfant_signale_une_fois() {
        let mut app = App::new();
        construire(&mut app);
        let racine = app.world_mut().spawn(SoleilDuCycle).id();
        let noeud = app.world_mut().spawn(Transform::default()).id();
        let soleil = app.world_mut().spawn((SoleilDuCycle, ChildOf(noeud))).id();
        let lune = app.world_mut().spawn((LuneDuCycle, ChildOf(noeud))).id();
        app.update();
        app.update();
        let signales = &app.world().resource::<AstresHorsRacine>().0;
        assert_eq!(signales.len(), 2);
        assert!(signales.contains(&soleil) && signales.contains(&lune));
        assert!(!signales.contains(&racine), "un soleil racine n'est pas signalé");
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
        assert!((l.illuminance - 8.0).abs() < 0.01, "{}", l.illuminance);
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
    fn camera_nuit_lisible() {
        let mut app = App::new();
        construire(&mut app);
        app.insert_resource(GlobalAmbientLight {
            color: Color::WHITE,
            brightness: 0.5,
            affects_lightmapped_meshes: false,
        });
        app.insert_resource(HeureDuMonde {
            jour: 79,
            heure: 12.0,
        });
        let camera = app.world_mut().spawn(NuitLisibleDuCycle).id();
        let simple = app.world_mut().spawn(ExpositionDuCycle).id();
        app.update();
        let luminance = |app: &App| {
            let a = app.world().get::<AmbientLight>(camera).expect("AmbientLight");
            let c = a.color.to_linear() * a.brightness;
            (
                0.2126 * c.red + 0.7152 * c.green + 0.0722 * c.blue,
                c,
                a.affects_lightmapped_meshes,
            )
        };
        let ev = |app: &App, e: Entity| app.world().get::<Exposure>(e).expect("Exposure").ev100;
        // Midi : la lumière ambiante de la scène seule, exposition de la courbe.
        let (y, _, cuites) = luminance(&app);
        assert!((y - 0.5).abs() < 1e-3, "{y}");
        assert!(!cuites);
        assert_eq!(ev(&app, camera), ev(&app, simple));

        // Minuit : plancher bleuté ajouté, exposition plafonnée sous celle de la caméra simple.
        app.world_mut().resource_mut::<HeureDuMonde>().heure = 0.0;
        app.update();
        let (y, c, _) = luminance(&app);
        assert!(y > 0.5 + 2.0, "{y}");
        assert!(c.blue > c.red, "{c:?}");
        assert_eq!(ev(&app, simple), 4.0);
        assert_eq!(ev(&app, camera), 3.0);
    }

    #[test]
    fn etalonnage_suit_le_soleil() {
        let mut app = App::new();
        construire(&mut app);
        app.insert_resource(HeureDuMonde {
            jour: 79,
            heure: 12.0,
        });
        let camera = app.world_mut().spawn(EtalonnageDuCycle).id();
        app.update();
        let g = |app: &App| {
            app.world()
                .get::<ColorGrading>(camera)
                .expect("ColorGrading")
                .clone()
        };
        let midi = g(&app);
        assert_eq!(midi.global.exposure, 0.0);
        // Le soir, l'étalonnage écrit est celui de la hauteur du soleil publiée.
        for heure in [17.5, 18.0, 18.5, 19.0] {
            app.world_mut().resource_mut::<HeureDuMonde>().heure = heure;
            app.update();
            let h = app.world().resource::<EtatCycle>().soleil.hauteur_deg;
            let e = etalonner(h, &ReglagesEtalonnage::default());
            let soir = g(&app);
            assert_eq!(soir.global.exposure, e.exposition_ev, "{heure}");
            assert_eq!(soir.global.temperature, e.temperature, "{heure}");
            assert_eq!(soir.midtones.contrast, e.contraste, "{heure}");
            assert_eq!(soir.shadows.saturation, e.saturation, "{heure}");
            println!("{heure} h : soleil {h:.1}°, {e:?}");
        }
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
