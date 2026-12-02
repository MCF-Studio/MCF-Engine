//! Pavillons et flammes : **l'indicateur de vent** de base du navire.
//!
//! Le pavillon (drapeau, flamme) flotte dans le **vent apparent** du navire ([`EtatNavigation::vent_apparent`],
//! celui que sentent les voiles) : il s'oriente vers où le vent souffle, pend le long de sa hampe quand il n'y a
//! pas de vent, ondule puis claque quand il forcit. On lit d'un coup d'œil d'où vient le vent et s'il est fort.
//!
//! Trouvé au nom du nœud par [`crate::NavireAuto::mots_pavillons`] (pavillon, drapeau, flamme, flag, pennant). Le
//! guindant (le bord tenu à la hampe ou au mât) est le bout du pavillon le plus proche d'un mât à sa hauteur.
//! Chaque sommet est replacé à chaque image d'après sa position au repos (CPU : quelques centaines de sommets par
//! navire) ; le maillage est copié par navire, deux navires du même modèle flottent chacun à leur vent.
//!
//! **Girouette** ([`Girouette`]) : l'indicateur des navires sans pavillon (un simple voilier), posé en tête du plus
//! haut mât par [`crate::NavireAuto`] ([`IndicateurVent`]). Elle pointe d'où vient le vent.
//!
//! **Remplaçable** : un jeu qui veut un autre indicateur (girouette, manche à air, flèche à l'écran) vide
//! `mots_pavillons` et lit lui-même `EtatNavigation::vent_apparent` ; [`ReglagesPavillon`] règle l'allure de celui-ci.

use bevy::{
    math::{Affine3A, ops},
    mesh::VertexAttributeValues,
    prelude::*,
};

use crate::EtatNavigation;

/// Réglages de l'animation des pavillons.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Resource, Default)]
pub struct ReglagesPavillon {
    /// Vent apparent (m/s) à partir duquel le pavillon flotte à l'horizontale.
    pub vent_plein_m_s: f32,
    /// Amplitude des ondulations, en part de la longueur du pavillon, au bout libre.
    pub amplitude: f32,
    /// Longueurs d'onde le long du pavillon.
    pub ondes: f32,
}

impl Default for ReglagesPavillon {
    fn default() -> Self {
        Self {
            vent_plein_m_s: 6.0,
            amplitude: 0.09,
            ondes: 1.6,
        }
    }
}

/// Un pavillon animé (sur l'entité du maillage). Positions au repos dans le repère du navire.
#[derive(Component, Debug, Clone)]
pub struct Pavillon {
    /// Navire porteur (son vent apparent).
    pub navire: Entity,
    /// Maillage propre à ce pavillon (copie).
    pub maillage: Handle<Mesh>,
    /// Sommets au repos, repère du navire.
    pub repos: Vec<Vec3>,
    /// Repère du navire → repère du maillage.
    pub vers_maillage: Affine3A,
    /// Guindant : x (repère du navire).
    pub guindant_x: f32,
    /// Sens du bout libre au repos (+1 vers +X, −1 vers −X).
    pub sens: f32,
    /// Bas du guindant (y), repère du navire.
    pub bas_y: f32,
    /// Plan du pavillon (z), repère du navire.
    pub plan_z: f32,
    /// Longueur (m) du guindant au bout libre.
    pub longueur: f32,
    /// Phase propre (deux pavillons ne battent pas à l'unisson).
    pub phase: f32,
}

/// Position animée d'un sommet au repos `r` (repère du navire), pour un vent apparent horizontal `vent` (m/s, repère
/// du navire) au temps `t` (s). Fonction pure : testée sans rendu.
pub fn position(p: &Pavillon, r: Vec3, vent: Vec3, t: f32, reglages: &ReglagesPavillon) -> Vec3 {
    let s = ((r.x - p.guindant_x) * p.sens).max(0.0);
    let h = r.y - p.bas_y;
    let horizontal = Vec3::new(vent.x, 0.0, vent.z);
    let force = horizontal.length();
    // 0 : le pavillon pend ; 1 : il flotte à l'horizontale.
    let porte = (force / reglages.vent_plein_m_s.max(0.1)).clamp(0.0, 1.0);
    let porte = porte * porte * (3.0 - 2.0 * porte);
    let sous_le_vent = if force > 1e-3 {
        horizontal / force
    } else {
        Vec3::new(p.sens, 0.0, 0.0)
    };
    // Direction du bout libre : vers le bas sans vent (un peu écarté de la hampe), sous le vent avec.
    let pendu = (Vec3::NEG_Y + sous_le_vent * 0.15).normalize();
    let fly = pendu.lerp(sous_le_vent, porte).normalize_or(Vec3::NEG_Y);
    // Le guindant reste vertical, tenu à la hampe : sans vent, le pavillon retombe le long de celle-ci.
    let haut = Vec3::Y;
    let travers = Vec3::new(-sous_le_vent.z, 0.0, sous_le_vent.x);
    let u = s / p.longueur.max(0.01);
    // Ondulation : nulle au guindant, croissante vers le bout libre, plus rapide quand le vent forcit.
    let k = std::f32::consts::TAU * reglages.ondes / p.longueur.max(0.01);
    let w = 3.0 + 1.1 * force;
    let a = reglages.amplitude * p.longueur * u * (0.35 + 0.65 * porte);
    let onde =
        a * (ops::sin(k * s - w * t + p.phase) + 0.35 * ops::sin(2.3 * k * s - 1.7 * w * t + 1.3 * p.phase));
    // Le bout libre bat aussi un peu en hauteur.
    let battement = 0.3 * a * ops::sin(k * s - w * t + p.phase + 1.2);
    let base = Vec3::new(p.guindant_x, p.bas_y, p.plan_z);
    // Épaisseur du modèle (emblème posé sur le drapeau) conservée le long du travers.
    let epaisseur = r.z - p.plan_z;
    base + fly * s + haut * (h + battement) + travers * (onde + epaisseur)
}

/// Indicateur de vent ajouté par [`crate::NavireAuto`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Reflect)]
pub enum IndicateurVent {
    /// Le pavillon du modèle s'il en a un, sinon une girouette en tête de mât.
    #[default]
    Auto,
    /// Toujours une girouette en tête de mât (en plus d'un éventuel pavillon).
    Girouette,
    /// Rien : le jeu pose son propre indicateur (composant [`Girouette`] sur son modèle, ou affichage à l'écran
    /// d'après [`EtatNavigation::vent_apparent`]).
    Aucun,
}

/// Une girouette : l'entité tourne autour de son axe Y pour que son axe +X pointe **d'où vient** le vent apparent
/// du navire (comme une girouette de tête de mât). Se pose sur n'importe quel modèle, enfant du navire : c'est le
/// moyen simple de remplacer l'indicateur par défaut.
#[derive(Component, Debug, Clone, Copy)]
pub struct Girouette {
    /// Navire porteur (son vent apparent).
    pub navire: Entity,
}

/// Lacet (rotation autour de Y, repère du navire) qui pointe +X vers d'où vient `vent` (m/s, repère du navire).
/// `None` sans vent : la girouette garde sa position.
pub fn lacet_girouette(vent: Vec3) -> Option<Quat> {
    let d = Vec2::new(-vent.x, -vent.z);
    (d.length_squared() > 0.04).then(|| Quat::from_rotation_y(-ops::atan2(d.y, d.x)))
}

/// Pose la girouette par défaut (flèche rouge et empennage blanc, `taille` m de long) en `position` (repère du
/// navire), enfant de `navire`.
pub fn poser_girouette(
    commandes: &mut Commands,
    maillages: &mut Assets<Mesh>,
    materiaux: &mut Assets<StandardMaterial>,
    navire: Entity,
    position: Vec3,
    taille: f32,
) -> Entity {
    let rouge = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.08, 0.06),
        emissive: LinearRgba::rgb(0.6, 0.02, 0.0),
        ..default()
    });
    let blanc = materiaux.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.95, 0.92),
        ..default()
    });
    let l = taille;
    commandes
        .spawn((
            Name::new("Girouette"),
            Girouette { navire },
            Transform::from_translation(position),
            Visibility::default(),
            ChildOf(navire),
        ))
        .with_children(|g| {
            // Hampe.
            g.spawn((
                Mesh3d(maillages.add(Cuboid::new(l, l * 0.04, l * 0.04))),
                MeshMaterial3d(rouge.clone()),
            ));
            // Pointe (vers +X : d'où vient le vent).
            g.spawn((
                Mesh3d(maillages.add(Cone::new(l * 0.1, l * 0.25))),
                MeshMaterial3d(rouge),
                Transform::from_xyz(l * 0.6, 0.0, 0.0)
                    .with_rotation(Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2)),
            ));
            // Empennage (sous le vent).
            g.spawn((
                Mesh3d(maillages.add(Cuboid::new(l * 0.3, l * 0.22, l * 0.02))),
                MeshMaterial3d(blanc),
                Transform::from_xyz(-l * 0.42, 0.0, 0.0),
            ));
        })
        .id()
}

/// Oriente les girouettes vers d'où vient le vent apparent de leur navire (sans à-coups).
pub(crate) fn orienter_girouettes(
    temps: Res<Time>,
    navires: Query<(&GlobalTransform, &EtatNavigation)>,
    mut girouettes: Query<(&Girouette, &mut Transform)>,
) {
    let k = (temps.delta_secs() * 3.0).min(1.0);
    for (g, mut t) in &mut girouettes {
        let Ok((gt, etat)) = navires.get(g.navire) else {
            continue;
        };
        let (_, rotation, _) = gt.to_scale_rotation_translation();
        if let Some(voulu) = lacet_girouette(rotation.inverse() * etat.vent_apparent) {
            t.rotation = t.rotation.slerp(voulu, k);
        }
    }
}

/// Replace les sommets de chaque pavillon d'après le vent apparent de son navire.
pub(crate) fn animer(
    temps: Res<Time>,
    reglages: Res<ReglagesPavillon>,
    pavillons: Query<&Pavillon>,
    navires: Query<(&GlobalTransform, &EtatNavigation)>,
    mut maillages: ResMut<Assets<Mesh>>,
) {
    let t = temps.elapsed_secs();
    for p in &pavillons {
        let Ok((gt, etat)) = navires.get(p.navire) else {
            continue;
        };
        let (_, rotation, _) = gt.to_scale_rotation_translation();
        let vent = rotation.inverse() * etat.vent_apparent;
        let Some(mut mesh) = maillages.get_mut(&p.maillage) else {
            continue;
        };
        let positions: Vec<[f32; 3]> = p
            .repos
            .iter()
            .map(|r| {
                p.vers_maillage
                    .transform_point3(position(p, *r, vent, t, &reglages))
                    .to_array()
            })
            .collect();
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            VertexAttributeValues::Float32x3(positions),
        );
        if mesh.indices().is_some() {
            mesh.compute_smooth_normals();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drapeau() -> Pavillon {
        Pavillon {
            navire: Entity::PLACEHOLDER,
            maillage: Handle::default(),
            repos: Vec::new(),
            vers_maillage: Affine3A::IDENTITY,
            guindant_x: 0.0,
            sens: 1.0,
            bas_y: 10.0,
            plan_z: 0.0,
            longueur: 2.0,
            phase: 0.0,
        }
    }

    #[test]
    fn le_guindant_reste_tenu_a_la_hampe() {
        let p = drapeau();
        let r = ReglagesPavillon::default();
        for vent in [Vec3::ZERO, Vec3::new(0.0, 0.0, 8.0), Vec3::new(-12.0, 0.0, 3.0)] {
            let q = position(&p, Vec3::new(0.0, 11.0, 0.0), vent, 1.3, &r);
            assert!(q.distance(Vec3::new(0.0, 11.0, 0.0)) < 1e-4, "{vent} → {q}");
        }
    }

    #[test]
    fn le_bout_libre_part_sous_le_vent() {
        let p = drapeau();
        let r = ReglagesPavillon::default();
        // Vent qui souffle vers +Z (tribord) : le bout libre part vers +Z.
        let q = position(&p, Vec3::new(2.0, 10.5, 0.0), Vec3::new(0.0, 0.0, 10.0), 0.0, &r);
        assert!(q.z > 1.5, "{q}");
        assert!(q.y > 10.0, "il flotte, il ne pend pas : {q}");
        // Vent vers −X : le bout libre part vers −X.
        let q = position(&p, Vec3::new(2.0, 10.5, 0.0), Vec3::new(-10.0, 0.0, 0.0), 0.0, &r);
        assert!(q.x < -1.5, "{q}");
    }

    #[test]
    fn la_girouette_pointe_d_ou_vient_le_vent() {
        // Vent qui souffle vers +Z (il vient de −Z) : la pointe (+X) tourne vers −Z.
        let q = lacet_girouette(Vec3::new(0.0, 0.0, 8.0)).expect("vent");
        let pointe = q * Vec3::X;
        assert!(pointe.z < -0.99, "{pointe}");
        // Vent de face (il souffle vers −X) : la pointe reste vers l'avant.
        let pointe = lacet_girouette(Vec3::new(-8.0, 0.0, 0.0)).expect("vent") * Vec3::X;
        assert!(pointe.x > 0.99, "{pointe}");
        assert!(lacet_girouette(Vec3::ZERO).is_none());
    }

    #[test]
    fn sans_vent_le_pavillon_pend() {
        let p = drapeau();
        let r = ReglagesPavillon::default();
        let q = position(&p, Vec3::new(2.0, 10.5, 0.0), Vec3::ZERO, 0.0, &r);
        assert!(q.y < 9.0, "{q}");
    }
}
