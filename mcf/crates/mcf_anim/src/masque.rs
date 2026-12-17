//! Masques d'animation depuis la hiérarchie des os (ex. « haut du corps » = `mixamorig:Spine` et ses descendants).
//!
//! Le chargeur glTF de Bevy pose un [`AnimationTargetId`] sur chaque nœud sous la racine d'animation (identifiant
//! calculé sur le chemin des noms, ex. `mixamorig:Hips/mixamorig:Spine`). Ces helpers lisent ces identifiants sur
//! les entités et les rangent dans un groupe de masque du graphe.
//!
//! Utilisation type (locomotion sur les jambes, clip d'arme sur le haut du corps) :
//! 1. `haut` = groupe 0 : [`masque_depuis_os`] depuis `mixamorig:Spine`.
//! 2. `bas` = groupe 1 : [`masque_depuis_os`] depuis `mixamorig:Hips`, avec `mixamorig:Spine` dans `exclus`.
//! 3. Clip de locomotion : `graph.add_clip_with_mask(loco, bit_masque(0), racine)` (il n'anime pas le haut).
//! 4. Clip d'arme : `graph.add_clip_with_mask(arme, bit_masque(1), racine)` (il n'anime pas le bas).

use bevy::animation::AnimationTargetId;
use bevy::animation::graph::{AnimationGraph, AnimationMask};
use bevy::prelude::*;

/// Nombre de groupes de masque d'un graphe Bevy (masque sur 64 bits).
pub const GROUPES_MAX: u32 = 64;

/// Bit du groupe `groupe`, à passer à `add_clip_with_mask` ou `add_mask`. `None` si `groupe >= 64`.
pub fn bit_masque(groupe: u32) -> Option<AnimationMask> {
    (groupe < GROUPES_MAX).then(|| 1u64 << groupe)
}

/// Ajoute `depart` et tous ses descendants (sauf les sous-arbres de `exclus`) au groupe `groupe` du graphe.
/// Rend le nombre d'os ajoutés (entités sans [`AnimationTargetId`] traversées mais pas comptées), ou `None`
/// si `groupe >= 64`.
pub fn masque_depuis_os(
    graphe: &mut AnimationGraph,
    depart: Entity,
    exclus: &[Entity],
    groupe: u32,
    enfants: &Query<&Children>,
    cibles: &Query<&AnimationTargetId>,
) -> Option<usize> {
    bit_masque(groupe)?;
    let mut n = 0;
    let mut pile = vec![depart];
    while let Some(e) = pile.pop() {
        if exclus.contains(&e) {
            continue;
        }
        if let Ok(id) = cibles.get(e) {
            graphe.add_target_to_mask_group(*id, groupe);
            n += 1;
        }
        if let Ok(c) = enfants.get(e) {
            pile.extend(c.iter());
        }
    }
    Some(n)
}

/// Cherche sous `racine` (comprise) la première entité dont le [`Name`] vaut `nom` (ex. `mixamorig:Spine`).
pub fn trouver_os(
    racine: Entity,
    nom: &str,
    enfants: &Query<&Children>,
    noms: &Query<&Name>,
) -> Option<Entity> {
    let mut pile = vec![racine];
    while let Some(e) = pile.pop() {
        if noms.get(e).is_ok_and(|n| n.as_str() == nom) {
            return Some(e);
        }
        if let Ok(c) = enfants.get(e) {
            pile.extend(c.iter());
        }
    }
    None
}
