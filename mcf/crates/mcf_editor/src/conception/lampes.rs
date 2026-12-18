//! Lumières des lampadaires du décor (C-2026-12-18-E5) : Aroun posait un lampadaire de la bibliothèque, il
//! n'éclairait rien. Cause : les `.glb` des lampadaires n'ont ni lumière (`KHR_lights_punctual`) ni matériau émissif,
//! et l'éditeur ne posait aucune lumière sur le décor.
//!
//! Ici, une table donne, pour chaque lampadaire de la bibliothèque (identifiant du catalogue), la place de ses
//! lampes dans le repère du modèle (mesurée sur la géométrie : matériau `M_LampCool` / `M_LampWarm`, ou bout de la
//! crosse). `decor::synchroniser` pose ces lumières en enfants du modèle : [`LumiereLocale`] (fondu de distance,
//! candidate au budget d'ombres de `mcf_ambiance` : seules les plus proches de la caméra ont une ombre) et
//! [`AllumageDeNuit::Lampadaire`] (éteintes le jour quand le cycle jour / nuit est actif ; sans cycle, allumées).
//!
//! Un modèle hors de la table n'a pas de lumière. Plus tard (livraison d'assets), les lampes viendront du `.glb`
//! (nœuds `LAMP_*` ou `KHR_lights_punctual`, comme la banque) : la table sert en attendant.

use bevy::{camera::visibility::RenderLayers, prelude::*};
use mcf_ambiance::lumieres::{AllumageDeNuit, LumiereLocale};

/// Une lampe d'un modèle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lampe {
    /// Position dans le repère du modèle (m).
    pub position: [f32; 3],
    /// Direction du faisceau dans le repère du modèle (spot) ; `None` : lumière ponctuelle (globe).
    pub faisceau: Option<[f32; 3]>,
    /// Flux lumineux envoyé (lm) : dans le cône pour un spot.
    pub lumens: f32,
    /// Demi-angle extérieur du cône (rad), pour un spot.
    pub angle_ext: f32,
    /// Lumière chaude (sodium, ampoule) plutôt que froide (LED).
    pub chaude: bool,
    /// Portée (m).
    pub portee_m: f32,
}

const BAS: Option<[f32; 3]> = Some([0.0, -1.0, 0.0]);

/// Spot vers le bas : `(position, lumens, demi-angle, chaude, portée)`.
const fn spot(position: [f32; 3], lumens: f32, angle_ext: f32, chaude: bool, portee_m: f32) -> Lampe {
    Lampe {
        position,
        faisceau: BAS,
        lumens,
        angle_ext,
        chaude,
        portee_m,
    }
}

/// Lampes des lampadaires de la bibliothèque (`assets/bibliotheque.json`, section des lampadaires). Positions lues
/// sur la géométrie des `.glb` (boîte des parties `M_Lamp*`, ou bout de la crosse sans elle).
const LAMPES: &[(&str, &[Lampe])] = &[
    // Crosse vers +Z jusqu'à 1,74 m, tête à 6,1 m ; pas de matériau de lampe : sous le bout de la crosse.
    (
        "street_lamp_single_arm6m",
        &[spot([0.0, 5.85, 1.55], 9_000.0, 1.0, false, 30.0)],
    ),
    // Deux têtes `M_LampCool` à x = ±2,23 m, y = 8,2 m.
    (
        "street_lamp_double_arm8m",
        &[
            spot([-2.1, 8.15, 0.0], 12_000.0, 1.0, false, 36.0),
            spot([2.1, 8.15, 0.0], 12_000.0, 1.0, false, 36.0),
        ],
    ),
    // Globe dépoli de 3,53 à 3,95 m, ampoule `M_LampWarm` à 3,6–3,8 m : lumière ponctuelle chaude.
    (
        "street_lamp_park4m",
        &[Lampe {
            position: [0.0, 3.7, 0.0],
            faisceau: None,
            lumens: 3_500.0,
            angle_ext: 0.0,
            chaude: true,
            portee_m: 20.0,
        }],
    ),
    // Projecteurs `M_LampCool` de −0,91 à 0,91 m, à 11,5–11,8 m, tournés vers +Z.
    (
        "street_lamp_parking_mast12m",
        &[Lampe {
            position: [0.0, 11.45, 0.3],
            faisceau: Some([0.0, -1.0, 0.35]),
            lumens: 24_000.0,
            angle_ext: 1.05,
            chaude: false,
            portee_m: 50.0,
        }],
    ),
    // Rampe `M_LampCool` de −1,46 à 1,46 m, à 17,8–19,5 m, face à +Z, penchée vers le sol.
    (
        "stadium_floodlight18m",
        &[Lampe {
            position: [0.0, 18.6, 0.6],
            faisceau: Some([0.0, -0.6, 1.0]),
            lumens: 90_000.0,
            angle_ext: 0.6,
            chaude: false,
            portee_m: 90.0,
        }],
    ),
    // Applique : ampoule `M_LampWarm` sous le capot, à 0,18–0,42 m du mur.
    ("wall_lamp", &[spot([0.0, -0.06, 0.3], 1_500.0, 1.1, true, 12.0)]),
];

/// Lampes du modèle `id` du catalogue (vide si ce n'est pas un lampadaire connu).
pub fn lampes(id: &str) -> &'static [Lampe] {
    LAMPES.iter().find(|(i, _)| *i == id).map_or(&[], |(_, l)| l)
}

/// Intensité Bevy d'un spot qui envoie `lumens` DANS son cône de demi-angle `angle_ext` : Bevy compte l'intensité
/// d'un spot comme celle d'une source qui éclaire dans toutes les directions (piège noté dans `demo_ambiance`).
pub fn intensite_spot(lumens: f32, angle_ext: f32) -> f32 {
    let part_du_cone = (1.0 - bevy::math::ops::cos(angle_ext.clamp(0.01, std::f32::consts::FRAC_PI_2))) * 0.5;
    lumens / part_du_cone
}

/// Fondu de distance des lampes du décor (m) : pleines jusqu'à 80 m, éteintes à 120 m (le décor est affiché dans
/// un rayon plus grand ; au-delà, le budget de lumières du GPU passe aux lampes proches).
const FONDU_M: (f32, f32) = (80.0, 120.0);

/// Pose les lampes du modèle `id` en enfants de `modele`, sur la couche `couche`. Rend le nombre de lampes posées.
pub fn poser(commands: &mut Commands, modele: Entity, id: &str, couche: usize) -> usize {
    let liste = lampes(id);
    if !liste.is_empty() {
        // Le modèle ne reçoit sa visibilité qu'au chargement du `.glb` (fusion) : sans elle tout de suite, ses
        // lampes ont un parent sans `InheritedVisibility` (avertissement B0004, une fois par lampe).
        commands.entity(modele).insert_if_new(Visibility::default());
    }
    for (rang, l) in liste.iter().enumerate() {
        let couleur = if l.chaude {
            Color::srgb(1.0, 0.82, 0.6)
        } else {
            Color::srgb(0.92, 0.95, 1.0)
        };
        let position = Vec3::from_array(l.position);
        let nom = Name::new(format!("Lampe {} {rang}", id));
        let mut e = commands.spawn((
            nom,
            RenderLayers::layer(couche),
            AllumageDeNuit::Lampadaire,
            ChildOf(modele),
        ));
        match l.faisceau {
            Some(f) => {
                let intensite = intensite_spot(l.lumens, l.angle_ext);
                let vise = Vec3::from_array(f).normalize_or(Vec3::NEG_Y);
                // Axe « haut » de la visée : pas colinéaire au faisceau (vertical le plus souvent).
                let haut = if vise.cross(Vec3::Z).length_squared() > 1e-4 {
                    Vec3::Z
                } else {
                    Vec3::X
                };
                e.insert((
                    SpotLight {
                        intensity: intensite,
                        range: l.portee_m,
                        radius: 0.15,
                        color: couleur,
                        outer_angle: l.angle_ext,
                        inner_angle: l.angle_ext * 0.4,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_translation(position).looking_to(vise, haut),
                    LumiereLocale::new(intensite)
                        .fondu(FONDU_M.0, FONDU_M.1)
                        .avec_ombre(),
                ));
            }
            None => {
                e.insert((
                    PointLight {
                        intensity: l.lumens,
                        range: l.portee_m,
                        radius: 0.2,
                        color: couleur,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_translation(position),
                    LumiereLocale::new(l.lumens)
                        .fondu(FONDU_M.0, FONDU_M.1)
                        .avec_ombre(),
                ));
            }
        }
    }
    liste.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// Chaque lampadaire de la table existe dans le catalogue livré avec l'éditeur, et ses lampes sont sensées.
    #[test]
    fn table_coherente_avec_la_bibliotheque() {
        let catalogue =
            std::fs::read_to_string(super::super::bibliotheque::racine_assets().join("bibliotheque.json"))
                .expect("bibliotheque.json lisible");
        for (id, lampes) in LAMPES {
            assert!(
                catalogue.contains(&format!("\"id\": \"{id}\""))
                    || catalogue.contains(&format!("\"id\":\"{id}\"")),
                "{id} absent du catalogue"
            );
            assert!(!lampes.is_empty(), "{id}");
            for l in *lampes {
                assert!(l.lumens > 0.0 && l.portee_m > 0.0, "{id}");
                assert!(l.position.iter().all(|v| v.is_finite()), "{id}");
                if let Some(f) = l.faisceau {
                    assert!(Vec3::from_array(f).length() > 0.5, "{id}");
                    assert!(
                        l.angle_ext > 0.1 && l.angle_ext < std::f32::consts::FRAC_PI_2,
                        "{id}"
                    );
                }
            }
        }
        assert!(lampes("banc").is_empty());
    }

    /// Un lampadaire posé reçoit ses lampes, en enfants, sur la couche 3D, candidates au budget d'ombres, éteintes
    /// le jour par le cycle.
    #[test]
    fn lampadaire_pose_ses_lampes() {
        let mut app = App::new();
        let modele = app.world_mut().spawn(Transform::default()).id();
        let n = app
            .world_mut()
            .run_system_once(move |mut c: Commands| poser(&mut c, modele, "street_lamp_double_arm8m", 3))
            .expect("système");
        assert_eq!(n, 2);
        // Parent visible tout de suite (pas d'avertissement B0004 avant le chargement du modèle).
        assert!(app.world().get::<InheritedVisibility>(modele).is_some());
        let mut q = app.world_mut().query::<(
            &ChildOf,
            &SpotLight,
            &LumiereLocale,
            &AllumageDeNuit,
            &RenderLayers,
            &Transform,
        )>();
        let lampes: Vec<_> = q.iter(app.world()).collect();
        assert_eq!(lampes.len(), 2);
        for (parent, spot, locale, allumage, couches, t) in lampes {
            assert_eq!(parent.parent(), modele);
            assert!(locale.candidate_ombre && spot.intensity > 12_000.0);
            assert_eq!(*allumage, AllumageDeNuit::Lampadaire);
            assert!(couches.intersects(&RenderLayers::layer(3)));
            // Le faisceau descend.
            assert!((t.rotation * Vec3::NEG_Z).y < -0.9, "{t:?}");
        }
        let n = app
            .world_mut()
            .run_system_once(move |mut c: Commands| poser(&mut c, modele, "banc", 3))
            .expect("système");
        assert_eq!(n, 0);
    }
}
