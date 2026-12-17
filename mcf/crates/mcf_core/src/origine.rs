//! Origine de rendu (`docs/origine-rendu.md`, étape 1 : vocabulaire, origine toujours nulle).
//!
//! La carte du jeu fait 32 km : à 14 km de l'origine du monde, un `f32` n'a plus que 1 mm de précision. Trois mots :
//!
//! - **position monde** : la vraie position sur la carte, en mètres, en `f64` ([`PositionMonde`]). Source de vérité.
//!   La carte, le serveur, le protocole et les sauvegardes ne connaissent qu'elle ;
//! - **origine de rendu** : un point de la carte propre à un client ([`OrigineRendu`]), jamais transmis ni
//!   sauvegardé ;
//! - **position de rendu** : position monde − origine de rendu, en `f32`. C'est la valeur de
//!   `Transform::translation`.
//!
//! Un seul système écrit la translation des entités ancrées dans le monde ([`McfOriginePlugin`]). La simulation
//! (marcheur, véhicules, collisions) ne lit jamais l'origine : elle reste en positions monde.
//!
//! À cette étape l'origine reste nulle : rien ne change à l'écran. Le recentrage en mouvement est l'étape 4.

use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

/// Pas de la grille des origines de rendu (m), en X et en Z : 2 tuiles de 256 m. Tout multiple de ce pas est exact
/// en `f32` et en `i32` sur une carte de 32 km.
pub const PAS_ORIGINE_M: f64 = 512.0;

/// Distance (m, sur un axe) entre l'œil et l'origine au-delà de laquelle l'origine sera déplacée (étape 4).
pub const SEUIL_RECENTRAGE_M: f64 = 768.0;

/// Origine de rendu d'un client : point de la carte soustrait à toute position monde avant le passage en `f32`.
///
/// Toujours sur la grille de [`PAS_ORIGINE_M`] en X et Z, et toujours `y = 0` (les altitudes vont de −20 à 2 500 m :
/// leur précision suffit, et le niveau de la mer garde sa valeur dans les shaders). Le champ est privé : une origine
/// hors grille ne peut pas exister.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub struct OrigineRendu {
    origine: DVec3,
}

impl OrigineRendu {
    /// Origine nulle : position de rendu = position monde (serveur, outils, et tout client jusqu'à l'étape 2).
    pub const NULLE: Self = Self { origine: DVec3::ZERO };

    /// Origine au nœud `(x, z)` de la grille (unités de [`PAS_ORIGINE_M`]).
    pub fn sur_grille(x: i32, z: i32) -> Self {
        Self {
            origine: DVec3::new(f64::from(x) * PAS_ORIGINE_M, 0.0, f64::from(z) * PAS_ORIGINE_M),
        }
    }

    /// Origine au nœud de la grille le plus proche de `monde` (position monde, m). Position non finie : origine
    /// nulle.
    pub fn proche_de(monde: DVec3) -> Self {
        if !monde.is_finite() {
            return Self::NULLE;
        }
        let noeud = |v: f64| {
            let n = (v / PAS_ORIGINE_M).round();
            // Bornes larges (± 1 000 km) : une valeur absurde ne déborde pas l'`i32`.
            n.clamp(-2048.0, 2048.0) as i32
        };
        Self::sur_grille(noeud(monde.x), noeud(monde.z))
    }

    /// Le point de la carte (position monde, m).
    pub fn origine(&self) -> DVec3 {
        self.origine
    }

    /// Position monde → position de rendu.
    pub fn vers_rendu(&self, monde: DVec3) -> Vec3 {
        (monde - self.origine).as_vec3()
    }

    /// Position de rendu → position monde.
    pub fn vers_monde(&self, rendu: Vec3) -> DVec3 {
        rendu.as_dvec3() + self.origine
    }
}

/// Position monde (m, `f64`) d'une entité racine ancrée dans le monde : source de vérité de sa translation.
///
/// Avec [`McfOriginePlugin`], `Transform::translation` est recalculée depuis cette valeur ; ne plus l'écrire à la
/// main pour une entité qui porte ce composant. Rotation et échelle restent dans le `Transform`.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct PositionMonde(pub DVec3);

impl PositionMonde {
    /// Depuis des coordonnées de carte `[x, y, z]` (m).
    pub fn de(p: [f64; 3]) -> Self {
        Self(DVec3::from_array(p))
    }
}

/// Jeu de systèmes qui écrit les translations depuis [`PositionMonde`] (`PostUpdate`, avant la propagation des
/// `Transform`). Un système qui change une [`PositionMonde`] dans `PostUpdate` se place avant ce jeu.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct EcritureTransforms;

/// Origine de rendu : la ressource [`OrigineRendu`] (nulle) et le système unique qui écrit les translations.
pub struct McfOriginePlugin;

impl Plugin for McfOriginePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OrigineRendu>().add_systems(
            PostUpdate,
            ecrire_transforms
                .in_set(EcritureTransforms)
                .before(TransformSystems::Propagate),
        );
    }
}

/// Écrit `Transform::translation` de chaque entité ancrée : toutes si l'origine a changé, sinon celles dont la
/// position a changé. Une position non finie n'est pas écrite (pas de `Transform` non fini à l'écran).
fn ecrire_transforms(origine: Res<OrigineRendu>, mut ancrees: Query<(Ref<PositionMonde>, &mut Transform)>) {
    let tout = origine.is_changed();
    for (position, mut transform) in &mut ancrees {
        if !(tout || position.is_changed() || transform.is_added()) {
            continue;
        }
        let rendu = origine.vers_rendu(position.0);
        if rendu.is_finite() && transform.translation != rendu {
            transform.translation = rendu;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Points de contrôle : centre, apparition du jeu, 4 coins de la carte de 32 km, altitude haute.
    fn points() -> [DVec3; 7] {
        [
            DVec3::new(3.25, 12.0, -7.5),
            DVec3::new(-11_110.0, 31.7, 8_349.3),
            DVec3::new(15_999.123, 5.0, 15_999.456),
            DVec3::new(-15_999.123, 5.0, 15_999.456),
            DVec3::new(15_999.123, 5.0, -15_999.456),
            DVec3::new(-15_999.123, 5.0, -15_999.456),
            DVec3::new(9_876.543, 2_499.9, -4_321.098),
        ]
    }

    #[test]
    fn origine_nulle_ne_change_rien() {
        assert_eq!(OrigineRendu::default(), OrigineRendu::NULLE);
        for p in points() {
            assert_eq!(OrigineRendu::NULLE.vers_rendu(p), p.as_vec3());
            assert_eq!(
                OrigineRendu::NULLE.vers_monde(p.as_vec3()),
                p.as_vec3().as_dvec3()
            );
        }
    }

    /// Avec l'origine au nœud le plus proche, l'aller-retour garde 0,05 mm en X et Z partout sur la carte ; avec
    /// l'origine nulle, il perd jusqu'à 0,5 mm (pas de 1 mm du `f32` au-delà de 8 km).
    #[test]
    fn aller_retour_precis_avec_une_origine_proche() {
        let (mut pire_proche, mut pire_nulle) = (0.0_f64, 0.0_f64);
        for p in points() {
            let origine = OrigineRendu::proche_de(p);
            let o = origine.origine();
            assert_eq!(o.y, 0.0);
            assert_eq!(o.x.rem_euclid(PAS_ORIGINE_M), 0.0);
            assert_eq!(o.z.rem_euclid(PAS_ORIGINE_M), 0.0);
            // Le nœud est exact en `f32` : le shader peut le recevoir sans perte.
            assert_eq!(f64::from(o.x as f32), o.x);
            assert_eq!(f64::from(o.z as f32), o.z);
            let rendu = origine.vers_rendu(p);
            assert!(rendu.x.abs() <= 256.0 && rendu.z.abs() <= 256.0, "{rendu}");
            let ecart = (origine.vers_monde(rendu) - p).abs();
            pire_proche = pire_proche.max(ecart.x).max(ecart.z);
            // L'altitude n'est pas recentrée : pas de 0,24 mm au plus à 2 500 m.
            assert!(ecart.y < 1.3e-4, "altitude : {} m", ecart.y);
            let nulle = OrigineRendu::NULLE;
            let ecart = (nulle.vers_monde(nulle.vers_rendu(p)) - p).abs();
            pire_nulle = pire_nulle.max(ecart.x).max(ecart.z);
        }
        assert!(pire_proche < 5e-5, "origine proche : {pire_proche} m");
        assert!(
            pire_nulle > 1e-4,
            "origine nulle : {pire_nulle} m (attendu : quelques dixièmes de mm)"
        );
    }

    #[test]
    fn origine_proche_d_une_position_absurde() {
        assert_eq!(
            OrigineRendu::proche_de(DVec3::new(f64::NAN, 0.0, f64::INFINITY)),
            OrigineRendu::NULLE
        );
        assert_eq!(
            OrigineRendu::proche_de(DVec3::new(2048.0, f64::NAN, 1.0)),
            OrigineRendu::NULLE
        );
        let loin = OrigineRendu::proche_de(DVec3::new(1e300, 0.0, -1e300)).origine();
        assert!(loin.is_finite());
    }

    /// Le système écrit la translation depuis la position monde, puis la réécrit quand l'origine change. Rotation et
    /// échelle ne sont pas touchées. Une position non finie laisse le `Transform` tel quel.
    #[test]
    fn le_systeme_ecrit_la_translation() {
        let mut app = App::new();
        app.add_plugins(McfOriginePlugin);
        let monde = DVec3::new(-11_110.0, 31.7, 8_349.3);
        let rotation = Quat::from_rotation_y(0.5);
        let ancree = app
            .world_mut()
            .spawn((
                PositionMonde(monde),
                Transform::from_rotation(rotation).with_scale(Vec3::splat(2.0)),
            ))
            .id();
        let invalide = app
            .world_mut()
            .spawn((
                PositionMonde(DVec3::new(f64::NAN, 0.0, 0.0)),
                Transform::from_xyz(1.0, 2.0, 3.0),
            ))
            .id();
        app.update();
        let lire = |app: &App, e: Entity| *app.world().get::<Transform>(e).expect("Transform");
        assert_eq!(lire(&app, ancree).translation, monde.as_vec3());
        assert_eq!(lire(&app, ancree).rotation, rotation);
        assert_eq!(lire(&app, ancree).scale, Vec3::splat(2.0));
        assert_eq!(lire(&app, invalide).translation, Vec3::new(1.0, 2.0, 3.0));

        let origine = OrigineRendu::proche_de(monde);
        app.insert_resource(origine);
        app.update();
        assert_eq!(lire(&app, ancree).translation, origine.vers_rendu(monde));
        assert!(lire(&app, ancree).translation.abs().max_element() <= 256.0);

        app.world_mut()
            .get_mut::<PositionMonde>(ancree)
            .expect("PositionMonde")
            .0
            .x += 2.0;
        app.update();
        assert_eq!(
            lire(&app, ancree).translation,
            origine.vers_rendu(monde + DVec3::X * 2.0)
        );
    }
}
