//! Couche « après l'animation » de MCF Engine.
//!
//! - [`ik`] : solveur IK à deux os, fonction pure ([`resoudre_deux_os`]).
//! - [`IkDeuxOs`] : composant qui applique ce solveur à trois os d'un squelette (mains sur une arme ou un volant,
//!   pieds sur les marches).
//! - [`ViseeColonne`] : composant qui répartit une rotation de visée (tangage, lacet) sur plusieurs os.
//! - [`masque`] : masques d'animation construits depuis un os et ses descendants (haut du corps / bas du corps).
//!
//! Ordre dans `PostUpdate` (sets [`McfApresAnimSet`], posés par [`McfAnimPlugin`]) :
//! `AnimationSystems` → `AvantIk` (le jeu place l'arme) → `Ik` (colonne, puis chaînes IK) → `ApresIk` (doigts)
//! → `TransformSystems::Propagate`. Dans ces sets, les `GlobalTransform` sont **périmés** : tout se calcule avec
//! les `Transform` locaux, remontés jusqu'à un ancêtre commun (le « repère »).

pub mod ik;
pub mod masque;

use bevy::app::AnimationSystems;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

pub use ik::{EntreeIk, PoseOs, SortieIk, resoudre_deux_os};

/// Sets publics de la couche « après l'animation », dans `PostUpdate`, dans cet ordre.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum McfApresAnimSet {
    /// Avant l'IK : le jeu pose ici ce que l'IK va viser (arme dans la main, volant).
    AvantIk,
    /// IK : [`ViseeColonne`] d'abord, puis les chaînes [`IkDeuxOs`] (dans l'ordre de leur champ `ordre`).
    Ik,
    /// Après l'IK : retouches finales (poses de doigts).
    ApresIk,
}

/// Plugin de la couche « après l'animation ». Fonctionne sans rendu et sans `AnimationPlugin`.
pub struct McfAnimPlugin;

impl Plugin for McfAnimPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            PostUpdate,
            (
                McfApresAnimSet::AvantIk,
                McfApresAnimSet::Ik,
                McfApresAnimSet::ApresIk,
            )
                .chain()
                .after(AnimationSystems)
                .before(TransformSystems::Propagate),
        )
        .add_systems(
            PostUpdate,
            (appliquer_visee_colonne, appliquer_ik_deux_os)
                .chain()
                .in_set(McfApresAnimSet::Ik),
        );
    }
}

/// Cible d'une chaîne IK.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CibleIk {
    /// Pose d'une entité (ex. repère « PRISE_G » de l'arme). Elle doit descendre du `repere` de la chaîne.
    /// Sa pose est lue après `AvantIk` et après les chaînes d'`ordre` plus petit.
    Entite(Entity),
    /// Pose fixe, exprimée dans le repère de l'entité `repere` de la chaîne.
    Locale(Transform),
}

/// Chaîne IK à deux os, posée sur n'importe quelle entité (le personnage, ou une entité dédiée).
///
/// Contraintes : `milieu` est un enfant direct de `racine`, `bout` un enfant direct de `milieu`, et les trois
/// descendent de `repere`. Échelles uniformes seulement. Une chaîne invalide est ignorée (un seul avertissement).
#[derive(Component, Clone, Debug)]
pub struct IkDeuxOs {
    /// Premier os (bras, cuisse).
    pub racine: Entity,
    /// Os du milieu (avant-bras, jambe).
    pub milieu: Entity,
    /// Bout (main, pied).
    pub bout: Entity,
    /// Ancêtre commun qui sert de repère de calcul (en général la racine du personnage).
    pub repere: Entity,
    /// Cible du bout.
    pub cible: CibleIk,
    /// Direction de pliage du milieu (coude, genou), dans le repère de `repere`.
    pub pole: Vec3,
    /// Poids 0..1. 0 : la chaîne n'est pas touchée (pose de l'animation exacte).
    pub poids: f32,
    /// Vrai : le bout prend aussi la rotation de la cible. Faux : il garde sa rotation locale de l'animation.
    pub orienter_bout: bool,
    /// Ordre de résolution entre chaînes (croissant). Ex. main droite 0, main gauche 1 si la cible gauche
    /// dépend de la main droite (arme tenue par la main droite).
    pub ordre: i32,
}

/// Rotation de visée répartie sur une liste d'os (colonne), appliquée avant les chaînes IK.
///
/// Les angles tournent autour des axes **du repère** : tangage autour de son X, lacet autour de son Y (radians,
/// sens direct). Chaque os reçoit `angle × part × poids`, dans l'ordre de la liste.
#[derive(Component, Clone, Debug, Default)]
pub struct ViseeColonne {
    /// Ancêtre commun qui sert de repère (racine du personnage).
    pub repere: Option<Entity>,
    /// Os et part de chacun (ex. Spine 0,3 / Spine1 0,3 / Spine2 0,4).
    pub os: Vec<(Entity, f32)>,
    /// Tangage (autour de X du repère), radians.
    pub tangage: f32,
    /// Lacet (autour de Y du repère), radians.
    pub lacet: f32,
    /// Poids 0..1.
    pub poids: f32,
}

/// Profondeur maximale d'une remontée de hiérarchie (garde contre une hiérarchie anormale).
const PROFONDEUR_MAX: usize = 128;

/// Pose de `e` dans le repère de son ancêtre `repere`, par composition des `Transform` locaux.
/// `None` si `repere` n'est pas un ancêtre (ou `e` lui-même).
pub(crate) fn pose_dans_repere(
    os: &Query<(&mut Transform, Option<&ChildOf>)>,
    e: Entity,
    repere: Entity,
) -> Option<Transform> {
    let mut acc = Transform::IDENTITY;
    let mut cur = e;
    for _ in 0..PROFONDEUR_MAX {
        if cur == repere {
            return Some(acc);
        }
        let (t, parent) = os.get(cur).ok()?;
        acc = t.mul_transform(acc);
        cur = parent?.parent();
    }
    None
}

fn parent_de(os: &Query<(&mut Transform, Option<&ChildOf>)>, e: Entity) -> Option<Entity> {
    os.get(e).ok().and_then(|(_, p)| p.map(ChildOf::parent))
}

fn appliquer_visee_colonne(visees: Query<&ViseeColonne>, mut os: Query<(&mut Transform, Option<&ChildOf>)>) {
    for v in &visees {
        let poids = if v.poids.is_finite() {
            v.poids.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let Some(repere) = v.repere else { continue };
        if poids <= 0.0 || !(v.tangage.is_finite() && v.lacet.is_finite()) {
            continue;
        }
        for &(e, part) in &v.os {
            if !part.is_finite() {
                continue;
            }
            let k = part * poids;
            let q = Quat::from_rotation_y(v.lacet * k) * Quat::from_rotation_x(v.tangage * k);
            let Some(parent) = parent_de(&os, e) else { continue };
            let Some(p) = pose_dans_repere(&os, parent, repere) else {
                continue;
            };
            if let Ok((mut t, _)) = os.get_mut(e) {
                t.rotation = (p.rotation.inverse() * q * p.rotation * t.rotation).normalize();
            }
        }
    }
}

fn appliquer_ik_deux_os(
    chaines: Query<(Entity, &IkDeuxOs)>,
    mut os: Query<(&mut Transform, Option<&ChildOf>)>,
    mut ordre: Local<Vec<(i32, Entity)>>,
    mut deja_signale: Local<HashSet<Entity>>,
) {
    ordre.clear();
    ordre.extend(
        chaines
            .iter()
            .filter(|(_, c)| c.poids > 0.0)
            .map(|(e, c)| (c.ordre, e)),
    );
    ordre.sort_unstable();
    for &(_, e) in ordre.iter() {
        let Ok((_, c)) = chaines.get(e) else { continue };
        match preparer(&os, c) {
            Some(entree) => {
                let s = resoudre_deux_os(&entree);
                for (os_e, rot) in [(c.racine, s.racine), (c.milieu, s.milieu), (c.bout, s.bout)] {
                    if let Ok((mut t, _)) = os.get_mut(os_e) {
                        t.rotation = rot;
                    }
                }
            }
            None => {
                if deja_signale.insert(e) {
                    bevy::log::warn!(
                        "mcf_anim : chaîne IkDeuxOs invalide sur {e} (hiérarchie racine → milieu → bout ou repère)"
                    );
                }
            }
        }
    }
}

/// Construit l'entrée du solveur depuis les `Transform` locaux. `None` si la chaîne est invalide.
fn preparer(os: &Query<(&mut Transform, Option<&ChildOf>)>, c: &IkDeuxOs) -> Option<EntreeIk> {
    if parent_de(os, c.milieu) != Some(c.racine) || parent_de(os, c.bout) != Some(c.milieu) {
        return None;
    }
    let parent = parent_de(os, c.racine)?;
    let p = pose_dans_repere(os, parent, c.repere)?;
    let local = |e: Entity| os.get(e).ok().map(|(t, _)| *t);
    let ra = p.mul_transform(local(c.racine)?);
    let mi = ra.mul_transform(local(c.milieu)?);
    let bo = mi.mul_transform(local(c.bout)?);
    let cible = match c.cible {
        CibleIk::Entite(e) => pose_dans_repere(os, e, c.repere)?,
        CibleIk::Locale(t) => t,
    };
    let pose = |t: Transform| PoseOs {
        position: t.translation,
        rotation: t.rotation,
    };
    Some(EntreeIk {
        rotation_parent: p.rotation,
        racine: pose(ra),
        milieu: pose(mi),
        bout: pose(bo),
        cible: cible.translation,
        rotation_cible: c.orienter_bout.then_some(cible.rotation),
        pole: c.pole,
        poids: c.poids,
    })
}
