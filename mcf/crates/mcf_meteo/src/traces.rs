//! Traces de pas dans la neige, natives : une entité marquée [`LaisseTraces`] (joueur, PNJ, animal) laisse des
//! empreintes dès que la neige couvre le sol ([`SurfacesMeteo::neige`]). Chaque empreinte reste nette un moment, puis
//! la neige la recouvre peu à peu (plus vite s'il neige fort) et elle disparaît. Leur nombre est plafonné.
//!
//! L'entité doit avoir ses **pieds à son origine** (le `Transform` posé au sol), ce qui est la convention des
//! personnages du moteur. Ses `RenderLayers` éventuels sont recopiés sur les empreintes. Sous un abri
//! ([`crate::AbriPrecipitations`]), pas de neige, donc pas d'empreinte.

use std::collections::VecDeque;

use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::MiseAJourMeteo;
use crate::abris::CarteAbris;
use crate::etat::EtatMeteo;
use crate::surfaces::SurfacesMeteo;

/// Marque une entité qui laisse des traces de pas dans la neige.
#[derive(Component, Debug, Clone, Copy)]
pub struct LaisseTraces {
    /// Longueur d'un pas (m) : une empreinte par pas, pied gauche puis droit.
    pub pas_m: f32,
    /// Écart entre les deux pieds (m).
    pub ecart_m: f32,
    /// Échelle des empreintes (1 = pied d'adulte).
    pub taille: f32,
}

impl Default for LaisseTraces {
    fn default() -> Self {
        Self {
            pas_m: 0.7,
            ecart_m: 0.22,
            taille: 1.0,
        }
    }
}

/// Réglages des traces.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct ReglagesTraces {
    /// Empreintes vivantes au plus (les plus anciennes partent d'abord).
    pub max_empreintes: usize,
    /// Durée pendant laquelle une empreinte reste nette (s).
    pub nette_s: f32,
    /// Durée du recouvrement par la neige, ensuite (s) ; raccourcie quand il neige fort.
    pub recouvrement_s: f32,
    /// Couverture de neige au sol à partir de laquelle on marque (0 à 1).
    pub neige_min: f32,
}

impl Default for ReglagesTraces {
    fn default() -> Self {
        Self {
            max_empreintes: 400,
            nette_s: 10.0,
            recouvrement_s: 8.0,
            neige_min: 0.25,
        }
    }
}

/// Paliers d'opacité : chaque empreinte passe d'un matériau partagé au suivant en vieillissant (pas un matériau par
/// empreinte).
const PALIERS: usize = 12;

/// Une empreinte vivante.
#[derive(Debug, Clone, Copy)]
struct Empreinte {
    entite: Entity,
    age: f32,
    palier: usize,
}

#[derive(Resource, Default)]
struct EtatTraces {
    empreintes: VecDeque<Empreinte>,
    maillage: Option<Handle<Mesh>>,
    materiaux: Vec<Handle<StandardMaterial>>,
}

/// Dernier pied posé par un marcheur.
#[derive(Component, Debug, Clone, Copy)]
struct DernierPas {
    position: Vec3,
    gauche: bool,
}

/// Opacité (0 à 1) d'une empreinte de cet âge : nette, puis recouverte. `vitesse` > 1 quand il neige fort.
pub fn opacite(age: f32, nette_s: f32, recouvrement_s: f32, vitesse: f32) -> f32 {
    let t = age * vitesse.max(0.1);
    if t <= nette_s {
        1.0
    } else {
        (1.0 - (t - nette_s) / recouvrement_s.max(0.01)).clamp(0.0, 1.0)
    }
}

/// Plugin des traces de pas. Nécessite [`crate::McfMeteoPlugin`] et le rendu 3D.
pub struct McfTracesPlugin;

impl Plugin for McfTracesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ReglagesTraces>()
            .init_resource::<EtatTraces>()
            .add_systems(Update, (marquer, vieillir).chain().after(MiseAJourMeteo));
    }
}

#[allow(clippy::too_many_arguments)]
fn marquer(
    mut commandes: Commands,
    surfaces: Res<SurfacesMeteo>,
    reglages: Res<ReglagesTraces>,
    mut etat: ResMut<EtatTraces>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux: ResMut<Assets<StandardMaterial>>,
    carte: Option<Res<CarteAbris>>,
    mut marcheurs: Query<(
        Entity,
        &GlobalTransform,
        &LaisseTraces,
        Option<&RenderLayers>,
        Option<&mut DernierPas>,
    )>,
) {
    if etat.maillage.is_none() {
        // Empreinte : ellipse à plat (avant du pied vers +Z local).
        let m = Mesh::from(Ellipse::new(0.055, 0.13)).rotated_by(Quat::from_rotation_arc(Vec3::Z, Vec3::Y));
        etat.maillage = Some(maillages.add(m));
        // Creux dans la neige : gris bleuté, mat ; du plus net au presque invisible.
        etat.materiaux = (0..PALIERS)
            .map(|k| {
                let a = 1.0 - k as f32 / PALIERS as f32;
                materiaux.add(StandardMaterial {
                    base_color: Color::srgba(0.55, 0.6, 0.7, 0.55 * a),
                    perceptual_roughness: 0.95,
                    alpha_mode: AlphaMode::Blend,
                    depth_bias: 4.0,
                    ..default()
                })
            })
            .collect();
    }
    let neige = surfaces.neige >= reglages.neige_min;
    for (e, t, traces, couches, dernier) in &mut marcheurs {
        let p = t.translation();
        let Some(mut dernier) = dernier else {
            commandes.entity(e).insert(DernierPas {
                position: p,
                gauche: true,
            });
            continue;
        };
        let pas = Vec2::new(p.x - dernier.position.x, p.z - dernier.position.z);
        // Saut (téléportation) : on repart de là, sans empreinte.
        if pas.length() > traces.pas_m * 4.0 || (p.y - dernier.position.y).abs() > 2.0 {
            dernier.position = p;
            continue;
        }
        if pas.length() < traces.pas_m {
            continue;
        }
        let direction = pas.normalize();
        dernier.position = p;
        dernier.gauche = !dernier.gauche;
        let abrite = carte
            .as_ref()
            .is_some_and(|c| c.grille.hauteur(p.x, p.z) > p.y + 0.1);
        if !neige || abrite {
            continue;
        }
        let cote = Vec3::new(direction.y, 0.0, -direction.x) * traces.ecart_m * 0.5;
        let pied = p + if dernier.gauche { -cote } else { cote } + Vec3::Y * 0.02;
        let cap = Quat::from_rotation_y(bevy::math::ops::atan2(direction.x, direction.y));
        let (Some(maillage), Some(materiau)) = (etat.maillage.clone(), etat.materiaux.first().cloned())
        else {
            continue;
        };
        let mut ec = commandes.spawn((
            Name::new("Empreinte"),
            Mesh3d(maillage),
            MeshMaterial3d(materiau),
            Transform::from_translation(pied)
                .with_rotation(cap)
                .with_scale(Vec3::splat(traces.taille)),
            NotShadowCaster,
        ));
        if let Some(c) = couches {
            ec.insert(c.clone());
        }
        let entite = ec.id();
        etat.empreintes.push_back(Empreinte {
            entite,
            age: 0.0,
            palier: 0,
        });
        while etat.empreintes.len() > reglages.max_empreintes {
            if let Some(v) = etat.empreintes.pop_front() {
                commandes.entity(v.entite).try_despawn();
            }
        }
    }
}

fn vieillir(
    mut commandes: Commands,
    temps: Res<Time>,
    meteo: Res<EtatMeteo>,
    surfaces: Res<SurfacesMeteo>,
    reglages: Res<ReglagesTraces>,
    mut etat: ResMut<EtatTraces>,
) {
    let dt = temps.delta_secs();
    // Il neige fort : recouvertes plus vite ; la neige fond : elles partent avec elle.
    let vitesse = 1.0 + 1.5 * meteo.neige();
    let fondue = surfaces.neige < reglages.neige_min * 0.5;
    let EtatTraces {
        empreintes,
        materiaux,
        ..
    } = &mut *etat;
    empreintes.retain_mut(|v| {
        v.age += dt;
        let a = opacite(v.age, reglages.nette_s, reglages.recouvrement_s, vitesse);
        if a <= 0.0 || fondue {
            commandes.entity(v.entite).try_despawn();
            return false;
        }
        let palier = (((1.0 - a) * PALIERS as f32) as usize).min(PALIERS - 1);
        if palier != v.palier
            && let Some(m) = materiaux.get(palier)
        {
            commandes.entity(v.entite).insert(MeshMaterial3d(m.clone()));
            v.palier = palier;
        }
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empreinte_nette_puis_recouverte() {
        assert_eq!(opacite(0.0, 10.0, 8.0, 1.0), 1.0);
        assert_eq!(opacite(9.9, 10.0, 8.0, 1.0), 1.0);
        assert!((opacite(14.0, 10.0, 8.0, 1.0) - 0.5).abs() < 1e-6);
        assert_eq!(opacite(18.0, 10.0, 8.0, 1.0), 0.0);
        // Forte neige : recouverte plus tôt.
        assert_eq!(opacite(12.0, 10.0, 8.0, 2.5), 0.0);
    }
}
