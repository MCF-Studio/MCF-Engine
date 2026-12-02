//! Rendu des véhicules (feature `rendu`) : roues qui tournent, braquent et suivent leur suspension, construction
//! du rendu depuis le modèle glTF ([`VehiculeAuto`]).
//!
//! Une roue visible est un enfant direct de l'entité du véhicule portant [`RoueVisuelle`] (index de la roue dans
//! [`crate::Vehicule::roues`]) ; son modèle est orienté comme une roue au repos (axe le long de X).

use bevy::prelude::*;

use crate::VehiculeSimule;

/// Roue visible : index de la roue simulée.
#[derive(Component, Debug, Clone, Copy)]
pub struct RoueVisuelle(pub usize);

/// Pose sur un véhicule ([`VehiculeSimule`]) qui porte aussi son modèle (`WorldAssetRoot`) : dès que le modèle
/// est chargé, ses roues sont reconnues à leur nom et suivent la simulation, l'enveloppe de collision est cachée.
///
/// Convention (`mcf/docs/convention-vehicules.md`) : racine `Carrosserie` (origine au sol, au centre de
/// l'empattement, avant vers −Z), roues `ROUE_<essieu>_<G|D>` (essieu compté de l'avant à partir de 1, origine
/// au centre de la roue), collision `<nom>-col`. Les noms `…Roue_FL|FR|RL|RR` sont aussi acceptés (deux essieux).
///
/// La position des roues vient de la fiche (la vérité de la physique) ; un écart avec le modèle de plus de
/// 3 cm est signalé dans le journal.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct VehiculeAuto;

/// Rendu du véhicule construit depuis son modèle.
#[derive(Component, Debug, Clone, Copy)]
pub struct VehiculeConstruit;

/// Rendu des véhicules.
pub struct McfVehiculeRenduPlugin;

impl Plugin for McfVehiculeRenduPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, construire)
            .add_systems(PostUpdate, placer_roues.before(TransformSystems::Propagate));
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
    enfants: Query<&Children>,
    noeuds: Query<(&Name, &GlobalTransform)>,
    mut attente: Local<std::collections::HashMap<Entity, u8>>,
) {
    for (racine, v, gt_racine) in &vehicules {
        let descendants: Vec<Entity> = enfants.iter_descendants(racine).collect();
        if !descendants
            .iter()
            .any(|e| noeuds.get(*e).is_ok_and(|(n, _)| roue_du_nom(n).is_some()))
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
        let mut trouvees = vec![false; v.0.roues.len()];
        for e in descendants {
            let Ok((nom, gt)) = noeuds.get(e) else { continue };
            if nom.as_str().ends_with("-col") {
                commandes.entity(e).insert(Visibility::Hidden);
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
    use super::roue_du_nom;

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
