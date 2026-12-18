//! Apparence des personnages MCF (contrat `mcf/docs/apparence-joueur.md`).
//!
//! - [`definition`] : lecture stricte de `apparence.json` (fichier non fiable).
//! - [`Apparence`] : composant posé sur l'entité **visuelle** du personnage (celle qui porte la scène glTF, enfant
//!   de l'entité de jeu). Il porte les poids voulus des cibles et la taille ; les valeurs courantes les rejoignent
//!   progressivement (pas de saut visible).
//! - [`poids`] : écrit les poids dans chaque `MorphWeights` sous l'entité (corps **et** vêtements), par nom de
//!   cible. Une cible absente d'un vêtement est signalée une fois (défaut de livraison).
//! - [`squelette`] : taille = échelle uniforme de l'entité visuelle (0,92 à 1,08) ; décalages d'os ajoutés à la
//!   pose animée ; hanches remontées ou baissées pour garder le pied d'appui à sa hauteur d'origine.
//!
//! Ordre dans `PostUpdate` : `AnimationSystems` → [`McfApparenceSet`] → `McfApresAnimSet::AvantIk` (IK de
//! `mcf_anim`) → propagation des transformations. Les poids et les os sont réécrits à chaque image après
//! l'animation (une animation qui pilote `MorphWeights` réécrit tous les poids).

pub mod definition;
pub mod poids;
pub mod squelette;

use bevy::app::AnimationSystems;
use bevy::prelude::*;
use mcf_anim::McfApresAnimSet;
use std::sync::Arc;

pub use definition::{DefinitionApparence, ErreurDefinition, TAILLE_MAX, TAILLE_MIN};

/// Set public de la couche apparence, dans `PostUpdate`.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct McfApparenceSet;

/// Plugin de l'apparence. Sans rendu : fonctionne sous `MinimalPlugins` avec `AssetPlugin` et `Assets<Mesh>`.
pub struct McfApparencePlugin;

impl Plugin for McfApparencePlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(
            PostUpdate,
            McfApparenceSet
                .after(AnimationSystems)
                .before(McfApresAnimSet::AvantIk)
                .before(bevy::transform::TransformSystems::Propagate),
        )
        .add_systems(
            PostUpdate,
            (
                avancer_transitions,
                (poids::lier_maillages, poids::ecrire_poids).chain(),
                (squelette::lier_os, squelette::appliquer_squelette).chain(),
            )
                .chain()
                .in_set(McfApparenceSet),
        );
    }
}

/// Erreur d'une demande de poids.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ErreurPoids {
    /// Cible absente de `apparence.json`.
    #[error("cible inconnue : {0}")]
    CibleInconnue(String),
    /// Valeur non finie.
    #[error("valeur non finie pour {0}")]
    NonFinie(String),
}

/// Apparence d'un personnage, posée sur son entité visuelle (parent de la scène glTF du corps et des vêtements).
#[derive(Component, Debug, Clone)]
pub struct Apparence {
    definition: Arc<DefinitionApparence>,
    voulus: Vec<f32>,
    courants: Vec<f32>,
    taille_voulue: f32,
    taille: f32,
    /// Vitesse de transition des poids (unités de poids par seconde). `f32::INFINITY` : immédiat.
    pub vitesse_poids: f32,
    /// Vitesse de transition de la taille (unités d'échelle par seconde). `f32::INFINITY` : immédiat.
    pub vitesse_taille: f32,
    /// LOD : vrai = poids et os figés (plus aucune écriture). Le jeu le pose au-delà d'une distance.
    pub figee: bool,
}

impl Apparence {
    /// Apparence au poids par défaut de chaque cible, taille 1, transitions de 0,5 /s.
    pub fn new(definition: Arc<DefinitionApparence>) -> Self {
        let voulus: Vec<f32> = definition.cibles.iter().map(|c| c.defaut).collect();
        Self {
            courants: voulus.clone(),
            voulus,
            definition,
            taille_voulue: 1.0,
            taille: 1.0,
            vitesse_poids: 0.5,
            vitesse_taille: 0.05,
            figee: false,
        }
    }

    /// Définition partagée.
    pub fn definition(&self) -> &DefinitionApparence {
        &self.definition
    }

    /// Pose le poids voulu d'une cible, borné par `apparence.json`. Renvoie la valeur retenue.
    pub fn poser_poids(&mut self, nom: &str, poids: f32) -> Result<f32, ErreurPoids> {
        let i = self
            .definition
            .indice(nom)
            .ok_or_else(|| ErreurPoids::CibleInconnue(nom.to_owned()))?;
        if !poids.is_finite() {
            return Err(ErreurPoids::NonFinie(nom.to_owned()));
        }
        let c = &self.definition.cibles[i];
        let v = poids.clamp(c.min, c.max);
        self.voulus[i] = v;
        Ok(v)
    }

    /// Pose la taille voulue (échelle du squelette), bornée à [`TAILLE_MIN`]..[`TAILLE_MAX`]. Une valeur non
    /// finie est ignorée. Renvoie la valeur retenue.
    pub fn poser_taille(&mut self, taille: f32) -> f32 {
        if taille.is_finite() {
            self.taille_voulue = taille.clamp(TAILLE_MIN, TAILLE_MAX);
        }
        self.taille_voulue
    }

    /// Saute la transition : les valeurs courantes prennent tout de suite les valeurs voulues (création du
    /// personnage, apparition à l'écran).
    pub fn sans_transition(&mut self) {
        self.courants.clone_from(&self.voulus);
        self.taille = self.taille_voulue;
    }

    /// Poids courants (indexés comme les cibles de la définition).
    pub fn poids_courants(&self) -> &[f32] {
        &self.courants
    }

    /// Poids voulus.
    pub fn poids_voulus(&self) -> &[f32] {
        &self.voulus
    }

    /// Taille courante.
    pub fn taille(&self) -> f32 {
        self.taille
    }

    /// Facteur à appliquer à la vitesse de lecture d'une animation de déplacement pour que la foulée suive la
    /// vitesse de jeu sans glissement : `1 / taille` (la foulée s'allonge avec l'échelle).
    pub fn facteur_lecture_deplacement(&self) -> f32 {
        1.0 / self.taille
    }

    /// Vrai si les valeurs courantes ont rejoint les valeurs voulues.
    pub fn au_repos(&self) -> bool {
        self.taille == self.taille_voulue && self.courants == self.voulus
    }
}

/// Rapproche `courant` de `voulu` d'au plus `vitesse × dt` (transition linéaire, sans dépassement).
pub fn rapprocher(courant: f32, voulu: f32, vitesse: f32, dt: f32) -> f32 {
    let pas = vitesse.max(0.0) * dt.max(0.0);
    if !pas.is_finite() || (voulu - courant).abs() <= pas {
        voulu
    } else {
        courant + pas.copysign(voulu - courant)
    }
}

fn avancer_transitions(time: Res<Time>, mut apparences: Query<(&mut Apparence, &mut Transform)>) {
    let dt = time.delta_secs();
    for (mut a, mut t) in &mut apparences {
        if a.figee {
            continue;
        }
        if !a.au_repos() {
            let a = a.as_mut();
            for (c, v) in a.courants.iter_mut().zip(&a.voulus) {
                *c = rapprocher(*c, *v, a.vitesse_poids, dt);
            }
            a.taille = rapprocher(a.taille, a.taille_voulue, a.vitesse_taille, dt);
        }
        // Échelle uniforme autour de l'origine de l'entité visuelle (au sol, entre les pieds) : le sol reste
        // au sol et les animations gardent leurs angles.
        let echelle = Vec3::splat(a.taille);
        if t.scale != echelle {
            t.scale = echelle;
        }
    }
}

/// Remonte la hiérarchie depuis `e` jusqu'à la première entité qui porte une [`Apparence`] (≤ 128 niveaux).
pub(crate) fn racine_apparence(
    parents: &Query<&ChildOf>,
    apparences: &Query<(), With<Apparence>>,
    e: Entity,
) -> Option<Entity> {
    let mut cur = e;
    for _ in 0..128 {
        if apparences.contains(cur) {
            return Some(cur);
        }
        cur = parents.get(cur).ok()?.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def() -> Arc<DefinitionApparence> {
        Arc::new(
            DefinitionApparence::lire(
                br#"{"version":1,"cibles":[{"nom":"muscle_plus"},{"nom":"gras_plus","max":0.8}]}"#,
            )
            .expect("valide"),
        )
    }

    #[test]
    fn rapprocher_sans_depasser() {
        assert_eq!(rapprocher(0.0, 1.0, 0.5, 0.5), 0.25);
        assert_eq!(rapprocher(0.9, 1.0, 0.5, 0.5), 1.0);
        assert_eq!(rapprocher(1.0, 0.0, 0.5, 0.5), 0.75);
        assert_eq!(rapprocher(0.0, 1.0, f32::INFINITY, 0.016), 1.0);
        assert_eq!(rapprocher(0.3, 0.3, 0.5, 0.0), 0.3);
    }

    #[test]
    fn bornes_des_poids_et_de_la_taille() {
        let mut a = Apparence::new(def());
        assert_eq!(a.poser_poids("gras_plus", 2.0), Ok(0.8));
        assert_eq!(a.poser_poids("muscle_plus", -1.0), Ok(0.0));
        assert!(a.poser_poids("inconnue", 0.5).is_err());
        assert!(a.poser_poids("muscle_plus", f32::NAN).is_err());
        assert_eq!(a.poser_taille(2.0), TAILLE_MAX);
        assert_eq!(a.poser_taille(f32::NAN), TAILLE_MAX);
        assert_eq!(a.poser_taille(0.5), TAILLE_MIN);
    }

    #[test]
    fn transition_progressive_dans_l_app() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(McfApparencePlugin);
        let mut a = Apparence::new(def());
        a.vitesse_poids = 1.0;
        a.poser_poids("muscle_plus", 1.0).expect("connue");
        a.poser_taille(1.08);
        let e = app.world_mut().spawn((a, Transform::default())).id();
        // Temps fixe : 0,1 s par mise à jour.
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(100),
        ));
        app.update();
        app.update();
        app.update();
        let a = app.world().get::<Apparence>(e).expect("apparence");
        let m = a.poids_courants()[0];
        assert!(m > 0.0 && m < 1.0, "poids en transition : {m}");
        let t = app.world().get::<Transform>(e).expect("transform");
        assert!(t.scale.x > 1.0 && t.scale.x < 1.08 && t.scale.x == t.scale.y);
    }
}
