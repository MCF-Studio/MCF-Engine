//! Rendu des véhicules (feature `rendu`) : roues qui tournent, braquent et suivent leur suspension, construction
//! du rendu depuis le modèle glTF ([`VehiculeAuto`]).
//!
//! Une roue visible est un enfant direct de l'entité du véhicule portant [`RoueVisuelle`] (index de la roue dans
//! [`crate::Vehicule::roues`]) ; son modèle est orienté comme une roue au repos (axe le long de X).

use std::collections::HashMap;

use bevy::prelude::*;

use crate::VehiculeSimule;
use crate::feux::{Feux, Phares, RoleFeu};

/// Roue visible : index de la roue simulée.
#[derive(Component, Debug, Clone, Copy)]
pub struct RoueVisuelle(pub usize);

/// Pose sur un véhicule ([`VehiculeSimule`]) qui porte aussi son modèle (`WorldAssetRoot`) : dès que le modèle
/// est chargé, ses roues sont reconnues à leur nom et suivent la simulation, l'enveloppe de collision est cachée.
///
/// Convention (`mcf/docs/convention-vehicules.md`) : racine `Carrosserie` (origine au sol, au centre de
/// l'empattement, avant vers −Z), roues `ROUE_<essieu>_<G|D>` (essieu compté de l'avant à partir de 1, origine
/// au centre de la roue), collision `<nom>-col`. Les noms `…Roue_FL|FR|RL|RR` sont aussi acceptés (deux essieux).
/// Feux (section 4) : maillages `CLIGNOTANT_*`, `PHARE_*`, `FEU_*`, allumés selon [`Feux`] ; couleur allumée =
/// émissif du modèle, luminance = celle d'un feu réel ([`RoleFeu::luminance_cd_m2`]). Lumière des phares : spots
/// sur `SOCK_LUMIERE_PHARE_<G|D|CENTRE>`, à défaut au centre du maillage de chaque optique.
///
/// La position des roues vient de la fiche (la vérité de la physique) ; un écart avec le modèle de plus de
/// 3 cm est signalé dans le journal.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct VehiculeAuto;

/// Rendu du véhicule construit depuis son modèle.
#[derive(Component, Debug, Clone, Copy)]
pub struct VehiculeConstruit;

/// Maillage d'un feu : rôle et ses deux matériaux, partagés par tous les feux de même rôle et de même matériau
/// d'origine, tous véhicules confondus (le nombre de matériaux ne croît pas avec la circulation).
#[derive(Component, Debug, Clone)]
pub struct FeuVisuel {
    /// Véhicule dont les [`Feux`] commandent ce feu.
    pub vehicule: Entity,
    /// Rôle du feu.
    pub role: RoleFeu,
    allume: Handle<StandardMaterial>,
    eteint: Handle<StandardMaterial>,
    etat: bool,
}

/// Compensation d’exposition des phares, appliquée par le rendu aux véhicules sous abri.
#[derive(Component, Debug, Clone, Copy)]
pub struct GainPhares(pub f32);

/// Lumière réelle d'un phare (spot).
#[derive(Component, Debug, Clone, Copy)]
pub struct PhareLumiere {
    /// Véhicule dont les [`Feux`] commandent ce phare.
    pub vehicule: Entity,
}

/// Matériaux allumé / éteint par (matériau d'origine, rôle).
#[derive(Resource, Default)]
struct MateriauxFeux(HashMap<(AssetId<StandardMaterial>, RoleFeu), [Handle<StandardMaterial>; 2]>);

/// Feux d'un modèle qui n'est pas un descendant de son véhicule (par ex. un nœud de scène à part, comme dans le
/// jeu). À poser sur la racine du modèle ; `vehicule` porte [`Feux`]. Dès que le modèle est chargé, ses feux
/// (`CLIGNOTANT_*`, `PHARE_*`, `FEU_*`) reçoivent [`FeuVisuel`] et les spots des phares ([`PhareLumiere`]) sont
/// créés comme enfants du véhicule (à défaut du modèle), avant vers −Z. Même convention que [`VehiculeAuto`].
#[derive(Component, Debug, Clone, Copy)]
pub struct ModeleFeux {
    /// Véhicule dont les [`Feux`] commandent ce modèle.
    pub vehicule: Entity,
}

/// Feux du modèle construits (posé par le moteur sur la racine qui porte [`ModeleFeux`]).
#[derive(Component, Debug, Clone, Copy)]
pub struct FeuxModeleConstruits;

/// Feux des véhicules seuls : allumage ([`FeuVisuel`], [`PhareLumiere`]) et construction de [`ModeleFeux`], sans
/// les roues. Ajouté par [`McfVehiculeRenduPlugin`] s'il manque.
pub struct McfVehiculeFeuxPlugin;

impl Plugin for McfVehiculeFeuxPlugin {
    fn build(&self, app: &mut App) {
        // Sans rendu (serveur, bots, tests du jeu), `Assets<StandardMaterial>` n'existe pas : rien à allumer.
        app.init_resource::<MateriauxFeux>().add_systems(
            Update,
            (construire_feux_modele, allumer_feux)
                .chain()
                .run_if(resource_exists::<Assets<StandardMaterial>>),
        );
    }
}

/// Rendu des véhicules.
pub struct McfVehiculeRenduPlugin;

impl Plugin for McfVehiculeRenduPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<McfVehiculeFeuxPlugin>() {
            app.add_plugins(McfVehiculeFeuxPlugin);
        }
        app.add_plugins(crate::surface::McfSurfaceVehiculePlugin)
            .add_systems(
                Update,
                construire
                    .before(allumer_feux)
                    .run_if(resource_exists::<Assets<StandardMaterial>>),
            )
            .add_systems(PostUpdate, placer_roues.before(TransformSystems::Propagate));
    }
}

/// Requêtes et ressources de la construction des feux.
#[derive(bevy::ecs::system::SystemParam)]
struct OutilsFeux<'w, 's> {
    enfants: Query<'w, 's, &'static Children>,
    noeuds: Query<'w, 's, (&'static Name, &'static GlobalTransform)>,
    volumes: Query<'w, 's, (&'static bevy::camera::primitives::Aabb, &'static GlobalTransform)>,
    materiaux_q: Query<'w, 's, &'static MeshMaterial3d<StandardMaterial>>,
    materiaux: ResMut<'w, Assets<StandardMaterial>>,
    cache: ResMut<'w, MateriauxFeux>,
}

impl OutilsFeux<'_, '_> {
    /// Pose les feux du modèle (`descendants`) : spots des phares, enfants de `parent` (repère `inverse` = inverse
    /// de la transformation globale de `parent`), et [`FeuVisuel`] sur les maillages des feux, commandés par
    /// `vehicule`.
    fn poser(
        &mut self,
        commandes: &mut Commands,
        descendants: &[Entity],
        vehicule: Entity,
        parent: Entity,
        inverse: bevy::math::Affine3A,
    ) {
        // L'Aurex possède les optiques mais aucun point d'attache de lumière. Le repère du
        // modèle peut être tourné : placer les deux faisceaux dans celui du véhicule (avant −Z).
        for (socket, optique) in [
            ("SOCK_LUMIERE_PHARE_G", "PHARE_G"),
            ("SOCK_LUMIERE_PHARE_D", "PHARE_D"),
            ("SOCK_LUMIERE_PHARE_CENTRE", "PHARE_CENTRE"),
        ] {
            let chercher = |nom: &str| {
                descendants
                    .iter()
                    .copied()
                    .find(|&e| self.noeuds.get(e).is_ok_and(|(n, _)| n.as_str() == nom))
            };
            let position = chercher(socket)
                .and_then(|e| self.noeuds.get(e).ok())
                .map(|(_, gt)| inverse.transform_point3(gt.translation()))
                .or_else(|| {
                    let e = chercher(optique)?;
                    std::iter::once(e)
                        .chain(self.enfants.iter_descendants(e))
                        .find_map(|m| {
                            let (volume, gt) = self.volumes.get(m).ok()?;
                            Some((inverse * gt.affine()).transform_point3(volume.center.into()))
                        })
                });
            if let Some(position) = position {
                commandes.spawn((
                    PhareLumiere { vehicule },
                    SpotLight {
                        color: Color::srgb(1.0, 0.95, 0.88),
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_translation(position),
                    Visibility::Hidden,
                    ChildOf(parent),
                ));
            }
        }
        for &e in descendants {
            let Ok((nom, _)) = self.noeuds.get(e) else {
                continue;
            };
            let Some(role) = RoleFeu::du_nom(nom) else {
                continue;
            };
            // Le nœud du feu et ses primitives : chacun reçoit ses matériaux allumé / éteint.
            for m in std::iter::once(e).chain(self.enfants.iter_descendants(e)) {
                let Ok(origine) = self.materiaux_q.get(m) else {
                    continue;
                };
                let Some([allume, eteint]) =
                    materiaux_feu(&mut self.cache, &mut self.materiaux, &origine.0, role)
                else {
                    warn!("Véhicule : matériau du feu « {nom} » introuvable.");
                    continue;
                };
                commandes.entity(m).insert((
                    MeshMaterial3d(eteint.clone()),
                    FeuVisuel {
                        vehicule,
                        role,
                        allume,
                        eteint,
                        etat: false,
                    },
                ));
            }
        }
    }
}

/// Construit les feux des modèles marqués [`ModeleFeux`] dès qu'ils sont chargés (un nœud de feu présent, deux
/// images de suite pour que les transformations soient propagées).
fn construire_feux_modele(
    mut commandes: Commands,
    modeles: Query<(Entity, &ModeleFeux, &GlobalTransform), Without<FeuxModeleConstruits>>,
    vehicules: Query<&GlobalTransform>,
    mut outils: OutilsFeux,
    mut attente: Local<HashMap<Entity, u8>>,
) {
    attente.retain(|e, _| modeles.contains(*e));
    for (racine, modele, gt_modele) in &modeles {
        let descendants: Vec<Entity> = outils.enfants.iter_descendants(racine).collect();
        if !descendants.iter().any(|e| {
            outils
                .noeuds
                .get(*e)
                .is_ok_and(|(n, _)| RoleFeu::du_nom(n).is_some())
        }) {
            continue;
        }
        let n = attente.entry(racine).or_insert(0);
        *n += 1;
        if *n < 2 {
            continue;
        }
        attente.remove(&racine);
        let (parent, gt) = match vehicules.get(modele.vehicule) {
            Ok(gt) => (modele.vehicule, gt),
            Err(_) => (racine, gt_modele),
        };
        let inverse = gt.affine().inverse();
        outils.poser(&mut commandes, &descendants, modele.vehicule, parent, inverse);
        commandes.entity(racine).insert(FeuxModeleConstruits);
    }
}

/// Roue désignée par un nom de nœud : (essieu à partir de 0, côté −1 gauche / 1 droite).
pub fn roue_du_nom(nom: &str) -> Option<(usize, f32)> {
    if let Some(reste) = nom.strip_prefix("ROUE_") {
        let (essieu, cote) = reste.split_once('_')?;
        let essieu: usize = essieu.parse().ok()?;
        let cote = match cote {
            "G" => -1.0,
            "D" => 1.0,
            _ => return None,
        };
        return essieu.checked_sub(1).map(|e| (e, cote));
    }
    let suffixe = nom.rsplit_once("Roue_")?.1;
    match suffixe {
        "FL" => Some((0, -1.0)),
        "FR" => Some((0, 1.0)),
        "RL" => Some((1, -1.0)),
        "RR" => Some((1, 1.0)),
        _ => None,
    }
}

/// Construit le rendu des véhicules dont le modèle est chargé : chaque nœud de roue passe sous un pivot
/// [`RoueVisuelle`] (enfant direct du véhicule), les nœuds `-col` sont cachés.
#[allow(clippy::type_complexity)]
fn construire(
    mut commandes: Commands,
    vehicules: Query<
        (Entity, &VehiculeSimule, &GlobalTransform),
        (With<VehiculeAuto>, Without<VehiculeConstruit>),
    >,
    mut outils: OutilsFeux,
    mut attente: Local<HashMap<Entity, u8>>,
) {
    for (racine, v, gt_racine) in &vehicules {
        let descendants: Vec<Entity> = outils.enfants.iter_descendants(racine).collect();
        if !descendants
            .iter()
            .any(|e| outils.noeuds.get(*e).is_ok_and(|(n, _)| roue_du_nom(n).is_some()))
        {
            continue;
        }
        // Deux images de suite prêtes : les transformations du modèle sont propagées.
        let n = attente.entry(racine).or_insert(0);
        *n += 1;
        if *n < 2 {
            continue;
        }
        attente.remove(&racine);

        let inverse = gt_racine.affine().inverse();
        outils.poser(&mut commandes, &descendants, racine, racine, inverse);
        let mut trouvees = vec![false; v.0.roues.len()];
        for e in descendants {
            let Ok((nom, gt)) = outils.noeuds.get(e) else {
                continue;
            };
            if nom.as_str().ends_with("-col") {
                commandes.entity(e).insert(Visibility::Hidden);
                continue;
            }
            if RoleFeu::du_nom(nom).is_some() {
                continue;
            }
            let Some((essieu, cote)) = roue_du_nom(nom) else {
                continue;
            };
            let Some(i) =
                v.0.roues
                    .iter()
                    .position(|r| r.essieu == essieu && r.cote == cote)
            else {
                warn!("Véhicule : roue « {nom} » absente de la fiche.");
                continue;
            };
            if trouvees[i] {
                continue;
            }
            trouvees[i] = true;
            // Pose de la roue dans le repère du véhicule ; le pivot porte position, braquage et rotation, la roue
            // garde son orientation propre (les roues gauches sont retournées pour montrer la jante).
            let (_, rotation, position) = (inverse * gt.affine()).to_scale_rotation_translation();
            let attendu = v.0.centre_roue(i);
            let ecart = Vec2::new(position.x - attendu.x, position.z - attendu.z).length();
            if ecart > 0.03 {
                warn!(
                    "Véhicule : roue « {nom} » à ({:.3}, {:.3}) dans le modèle, ({:.3}, {:.3}) dans la fiche (x, z).",
                    position.x, position.z, attendu.x, attendu.z
                );
            }
            let pivot = commandes
                .spawn((
                    RoueVisuelle(i),
                    Transform::from_translation(attendu),
                    Visibility::default(),
                    ChildOf(racine),
                ))
                .id();
            commandes
                .entity(e)
                .insert((ChildOf(pivot), Transform::from_rotation(rotation)));
        }
        if trouvees.iter().any(|t| !t) {
            warn!(
                "Véhicule : {} roue(s) sur {} trouvée(s) dans le modèle.",
                trouvees.iter().filter(|t| **t).count(),
                trouvees.len()
            );
        }
        commandes.entity(racine).insert(VehiculeConstruit);
    }
}

/// Matériaux allumé / éteint d'un feu, tirés de son matériau d'origine (créés une fois, partagés ensuite).
fn materiaux_feu(
    cache: &mut MateriauxFeux,
    materiaux: &mut Assets<StandardMaterial>,
    origine: &Handle<StandardMaterial>,
    role: RoleFeu,
) -> Option<[Handle<StandardMaterial>; 2]> {
    if let Some(paire) = cache.0.get(&(origine.id(), role)) {
        return Some(paire.clone());
    }
    let base = materiaux.get(origine)?.clone();
    // Couleur allumée : l'émissif du modèle normalisé (sa valeur n'a pas d'unité physique), à défaut la couleur
    // de base.
    let e = base.emissive;
    let max = e.red.max(e.green).max(e.blue);
    let couleur = if max > 0.0 {
        LinearRgba::rgb(e.red / max, e.green / max, e.blue / max)
    } else {
        base.base_color.to_linear()
    };
    let allume = materiaux.add(StandardMaterial {
        emissive: couleur * role.luminance_cd_m2(),
        ..base.clone()
    });
    let eteint = materiaux.add(StandardMaterial {
        emissive: LinearRgba::BLACK,
        ..base
    });
    let paire = [allume, eteint];
    cache.0.insert((origine.id(), role), paire.clone());
    Some(paire)
}

/// Allume et éteint les feux (échange de matériau seulement quand l'état change) et règle les spots des phares.
fn allumer_feux(
    temps: Res<Time>,
    vehicules: Query<&Feux>,
    gains: Query<&GainPhares>,
    mut feux: Query<(&mut FeuVisuel, &mut MeshMaterial3d<StandardMaterial>)>,
    mut phares: Query<(&PhareLumiere, &mut SpotLight, &mut Visibility, &mut Transform)>,
) {
    let t = temps.elapsed_secs_wrapped();
    for (mut feu, mut materiau) in &mut feux {
        let Ok(etat) = vehicules.get(feu.vehicule) else {
            continue;
        };
        let allume = etat.allume(feu.role, t);
        if allume != feu.etat {
            feu.etat = allume;
            materiau.0 = if allume {
                feu.allume.clone()
            } else {
                feu.eteint.clone()
            };
        }
    }
    for (phare, mut spot, mut visible, mut transform) in &mut phares {
        let Ok(etat) = vehicules.get(phare.vehicule) else {
            continue;
        };
        // (intensité dans l'axe en cd, portée m, demi-ouverture rad, inclinaison rad).
        let (cd, portee, ouverture, inclinaison) = match etat.phares {
            Phares::Eteints => {
                visible.set_if_neq(Visibility::Hidden);
                continue;
            }
            Phares::Codes => (15_000.0, 70.0, 0.42, -0.03),
            Phares::Route => (50_000.0, 180.0, 0.3, -0.005),
        };
        visible.set_if_neq(Visibility::Inherited);
        // Puissance d'une source ponctuelle équivalente (lm) = 4π × intensité dans l'axe (cd).
        let gain = gains.get(phare.vehicule).map_or(1., |g| g.0);
        let intensite = 4.0 * std::f32::consts::PI * cd * gain;
        if spot.intensity != intensite {
            spot.intensity = intensite;
            spot.range = portee;
            spot.outer_angle = ouverture;
            spot.inner_angle = ouverture * 0.6;
            transform.rotation = Quat::from_rotation_x(inclinaison);
        }
    }
}

/// Place chaque roue visible : centre (suspension comprise), braquage, rotation.
fn placer_roues(
    vehicules: Query<(&VehiculeSimule, &Children)>,
    mut roues: Query<(&RoueVisuelle, &mut Transform)>,
) {
    for (v, enfants) in &vehicules {
        for enfant in enfants {
            let Ok((roue, mut t)) = roues.get_mut(*enfant) else {
                continue;
            };
            let Some(r) = v.0.roues.get(roue.0) else {
                continue;
            };
            t.translation = v.0.centre_roue(roue.0);
            t.rotation = Quat::from_rotation_y(-r.braquage) * Quat::from_rotation_x(-r.angle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deux_faisceaux_avec_et_sans_point_d_attache() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_plugins(McfVehiculeFeuxPlugin)
            .add_systems(Update, construire.before(allumer_feux));
        let fiche = crate::Fiche::lire(crate::fiche::BERLINE.as_bytes()).expect("berline");
        let monde = app.world_mut();
        let auto = monde
            .spawn((
                VehiculeAuto,
                VehiculeSimule::nouveau(fiche.into(), Vec3::ZERO, Quat::IDENTITY),
            ))
            .id();
        monde.spawn((Name::new("ROUE_1_G"), Transform::default(), ChildOf(auto)));
        for cote in ["PHARE_G", "PHARE_D"] {
            let feu = monde
                .spawn((Name::new(cote), Transform::default(), ChildOf(auto)))
                .id();
            monde.spawn((
                bevy::camera::primitives::Aabb::from_min_max(Vec3::ZERO, Vec3::ONE),
                Transform::default(),
                ChildOf(feu),
            ));
        }
        monde.spawn((
            Name::new("SOCK_LUMIERE_PHARE_G"),
            Transform::default(),
            ChildOf(auto),
        ));
        monde.get_mut::<Feux>(auto).expect("feux").phares = Phares::Codes;
        app.update();
        app.update();
        let monde = app.world_mut();
        let mut spots = monde.query::<(&SpotLight, &Transform, &Visibility)>();
        let positions: Vec<_> = spots
            .iter(monde)
            .map(|(spot, t, v)| {
                assert_eq!(*v, Visibility::Inherited);
                assert!(spot.intensity > 0.0 && t.forward().y < 0.0);
                t.translation
            })
            .collect();
        assert_eq!(positions.len(), 2);
        assert!(positions.contains(&Vec3::ZERO) && positions.contains(&Vec3::splat(0.5)));
        monde.get_mut::<Feux>(auto).expect("feux").phares = Phares::Eteints;
        app.update();
        assert!(spots.iter(app.world()).all(|(_, _, v)| *v == Visibility::Hidden));
    }

    #[test]
    fn modele_a_part_commande_par_son_vehicule() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_plugins(McfVehiculeFeuxPlugin);
        let monde = app.world_mut();
        let vehicule = monde.spawn((Feux::default(), Transform::default())).id();
        // Modèle : nœud de scène à part, pas un enfant du véhicule.
        let modele = monde.spawn((ModeleFeux { vehicule }, Transform::default())).id();
        let phare = monde
            .spawn((Name::new("PHARE_G"), Transform::default(), ChildOf(modele)))
            .id();
        monde.spawn((
            bevy::camera::primitives::Aabb::from_min_max(Vec3::ZERO, Vec3::ONE),
            Transform::default(),
            ChildOf(phare),
        ));
        monde.get_mut::<Feux>(vehicule).expect("feux").phares = Phares::Codes;
        app.update();
        app.update();
        app.update();
        let monde = app.world_mut();
        assert!(monde.get::<FeuxModeleConstruits>(modele).is_some());
        let mut spots = monde.query::<(&SpotLight, &ChildOf, &Visibility)>();
        let liste: Vec<_> = spots.iter(monde).collect();
        assert_eq!(liste.len(), 1);
        let (spot, parent, visible) = liste[0];
        assert_eq!(parent.parent(), vehicule, "spot enfant du véhicule");
        assert_eq!(*visible, Visibility::Inherited);
        assert!(spot.intensity > 0.0);
    }

    #[test]
    fn feux_sans_rendu_ne_paniquent_pas() {
        // Appli du jeu sans rendu (tests, serveur, bots) : pas d'`Assets<StandardMaterial>`.
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, McfVehiculeFeuxPlugin));
        let monde = app.world_mut();
        let vehicule = monde.spawn((Feux::default(), Transform::default())).id();
        let modele = monde.spawn((ModeleFeux { vehicule }, Transform::default())).id();
        monde.spawn((Name::new("PHARE_G"), Transform::default(), ChildOf(modele)));
        monde.get_mut::<Feux>(vehicule).expect("feux").phares = Phares::Codes;
        for _ in 0..4 {
            app.update();
        }
        assert!(app.world().get::<FeuxModeleConstruits>(modele).is_none());
    }

    #[test]
    fn noms_de_roues() {
        assert_eq!(roue_du_nom("ROUE_1_G"), Some((0, -1.0)));
        assert_eq!(roue_du_nom("ROUE_2_D"), Some((1, 1.0)));
        assert_eq!(roue_du_nom("ROUE_0_D"), None);
        assert_eq!(roue_du_nom("ROUE_1_X"), None);
        assert_eq!(roue_du_nom("SM_Berline_A_Roue_RL"), Some((1, -1.0)));
        assert_eq!(roue_du_nom("SM_Berline_A_Roue_FL.001"), None);
        assert_eq!(roue_du_nom("SOCK_wheel_FL"), None);
        assert_eq!(roue_du_nom("Carrosserie"), None);
    }
}
