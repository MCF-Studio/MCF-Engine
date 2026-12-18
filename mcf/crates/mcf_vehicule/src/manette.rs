//! Manette active (feature `rendu`, côté client) : la manette que le joueur utilise, quand Windows en voit plusieurs.
//!
//! Avant (2026-12-15), chaque lecture prenait « la première manette » de la requête. Un PC peut exposer une
//! deuxième manette qui ne bouge jamais (adaptateur USB, émulation de manette d'un pilote graphique, pilote de
//! volant). Si elle passe en premier, la vraie manette ne répond plus. Constat chez Aroun : « Manette Xbox One »
//! et un « Contrôleur XBOX 360 pour Windows » (`VID_16D0&PID_12F7`) branchés ensemble.
//!
//! Règle : le marqueur [`ManetteActive`] va sur la dernière manette qui a servi : un bouton vient d'être appuyé, ou
//! un stick vient de sortir de sa zone centrale. Le stick compte seulement sur un front (centre → dehors) : un stick
//! bloqué hors du centre ne prend donc pas la main en permanence. Sans activité, la première manette reçoit le
//! marqueur (même comportement qu'avant avec une seule manette).
//!
//! Lecture : `Query<&Gamepad, With<ManetteActive>>`, puis `.iter().next()`.

use bevy::input::InputSystems;
use bevy::input::gamepad::Gamepad;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;

/// Seuil de sortie du stick (part de la course) pour prendre la main.
const SEUIL_STICK: f32 = 0.5;

/// Marqueur de la manette utilisée par le joueur. Une seule manette le porte.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct ManetteActive;

/// Choix de la manette active (`PreUpdate`, après la lecture des entrées de Bevy).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChoixManette;

/// Pose et déplace [`ManetteActive`]. Plusieurs plugins l'ajoutent : il ne s'installe qu'une fois.
pub struct ManetteActivePlugin;

impl Plugin for ManetteActivePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PreUpdate,
            choisir_manette.in_set(ChoixManette).after(InputSystems),
        );
    }

    fn is_unique(&self) -> bool {
        true
    }
}

/// Ajoute [`ManetteActivePlugin`] s'il manque (appelé par chaque plugin d'entrées).
pub fn installer(app: &mut App) {
    if !app.is_plugin_added::<ManetteActivePlugin>() {
        app.add_plugins(ManetteActivePlugin);
    }
}

/// Le stick est-il hors de sa zone centrale ?
fn stick_sorti(m: &Gamepad) -> bool {
    m.left_stick().length() > SEUIL_STICK || m.right_stick().length() > SEUIL_STICK
}

/// Manette qui doit porter le marqueur : celle qui vient de servir, sinon l'actuelle, sinon la première.
/// `manettes` : (entité, vient de servir, porte le marqueur), dans l'ordre de la requête.
fn elue(manettes: &[(Entity, bool, bool)]) -> Option<Entity> {
    manettes
        .iter()
        .find(|(_, active_maintenant, _)| *active_maintenant)
        .or_else(|| manettes.iter().find(|(_, _, marquee)| *marquee))
        .or_else(|| manettes.first())
        .map(|(e, _, _)| *e)
}

fn choisir_manette(
    mut commands: Commands,
    manettes: Query<(Entity, &Gamepad, Has<ManetteActive>)>,
    mut sticks_sortis: Local<HashSet<Entity>>,
) {
    let mut etat = Vec::new();
    let mut sortis = HashSet::default();
    for (e, m, marquee) in &manettes {
        let sorti = stick_sorti(m);
        if sorti {
            sortis.insert(e);
        }
        let front_stick = sorti && !sticks_sortis.contains(&e);
        let bouton = m.get_just_pressed().next().is_some();
        etat.push((e, bouton || front_stick, marquee));
    }
    *sticks_sortis = sortis;
    let cible = elue(&etat);
    for (e, _, marquee) in etat {
        if marquee && Some(e) != cible {
            commands.entity(e).remove::<ManetteActive>();
        } else if !marquee && Some(e) == cible {
            commands.entity(e).insert(ManetteActive);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(i: u32) -> Entity {
        Entity::from_raw_u32(i).expect("indice d'entité")
    }

    #[test]
    fn manette_qui_sert_prend_la_main() {
        // La vraie manette (2) sert, la manette fantôme (1) porte le marqueur : la main passe à 2.
        assert_eq!(elue(&[(e(1), false, true), (e(2), true, false)]), Some(e(2)));
    }

    #[test]
    fn sans_activite_le_marqueur_reste() {
        assert_eq!(elue(&[(e(1), false, false), (e(2), false, true)]), Some(e(2)));
    }

    #[test]
    fn premiere_manette_par_defaut() {
        assert_eq!(elue(&[(e(1), false, false), (e(2), false, false)]), Some(e(1)));
        assert_eq!(elue(&[]), None);
    }
}
