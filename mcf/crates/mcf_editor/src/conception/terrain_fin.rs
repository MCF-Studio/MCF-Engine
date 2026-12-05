//! Terrain 3D de l'éditeur : dessiné par `mcf_monde::rendu` (morceaux grossiers sur toute la carte, tuiles en pleine
//! résolution autour de l'œil de la caméra). Ce module ne fait que le brancher sur l'éditeur :
//! - la source est la carte ouverte ([`Projet`], dérivés à jour) ;
//! - les zones recalculées par `mcf_carte` (pinceau, routes) sont signalées, un nouveau manifeste refait tout ;
//! - l'œil vient de l'orbite, la portée du terrain fin du réglage « détail » ;
//! - pendant un coup de pinceau, le terrain grossier est refait au plus 12 fois par seconde (comme le Plan).
//!
//! Le matériau est l'herbe des surfaces de l'éditeur : la météo et le revêtement (`sol_peint`) s'y branchent ensuite
//! par l'emprise de chaque morceau, comme avant.

use bevy::{camera::visibility::RenderLayers, prelude::*};
use mcf_monde::rendu::{McfTerrainPlugin, Oeil, SourceTerrain, TerrainRendu, TerrainSet, VueTerrain};

use super::{COUCHE_3D, Projet, camera::Orbite, textures::Surfaces};

pub use mcf_monde::rendu::{TUILE, portee_grossier};

impl SourceTerrain for Projet {
    fn terrain(&self) -> Option<VueTerrain<'_>> {
        let d = self.carte.derive_a_jour()?;
        Some(VueTerrain {
            relief: &d.terrain,
            eau: self.carte.manifeste.niveau_eau_m,
            grottes: d.grottes.values().collect(),
        })
    }
}

/// Ce qui a déjà été signalé au rendu du terrain.
#[derive(Resource, Default)]
struct Suivi {
    /// Révision du manifeste et version du terrain final (`mcf_carte::MajTerrain`) signalées.
    terrain_vu: Option<(u64, u64)>,
    /// Révisions du réseau et du manifeste au dernier terrain grossier permis (un changement lève la pause).
    geometrie_vue: Option<(u64, u64)>,
}

pub struct TerrainFinPlugin;

impl Plugin for TerrainFinPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(McfTerrainPlugin::<Projet>::default())
            .init_resource::<Suivi>()
            .configure_sets(Update, TerrainSet.in_set(crate::moteur::CARTE))
            .add_systems(
                Update,
                alimenter
                    .in_set(crate::moteur::CARTE)
                    .before(TerrainSet),
            );
    }
}

fn alimenter(
    mut projet: ResMut<Projet>,
    affichage: Res<super::affichage::Affichage>,
    orbite: Res<Orbite>,
    surfaces: Res<Surfaces>,
    boutons: Res<ButtonInput<MouseButton>>,
    mut rendu: ResMut<TerrainRendu>,
    mut suivi: ResMut<Suivi>,
) {
    if rendu.materiau.as_ref() != Some(&surfaces.herbe) {
        rendu.materiau = Some(surfaces.herbe.clone());
        rendu.couches = RenderLayers::layer(COUCHE_3D);
    }
    if rendu.detail_m != affichage.detail_m {
        rendu.detail_m = affichage.detail_m;
    }
    // Œil de la caméra (au sol) et hauteur.
    let (s, c) = bevy::math::ops::sin_cos(orbite.lacet);
    let avant = Vec3::new(-s, 0.0, -c);
    let oeil = Some(Oeil {
        sol: orbite.cible - avant * orbite.distance * bevy::math::ops::cos(orbite.tangage),
        hauteur: orbite.distance * bevy::math::ops::sin(orbite.tangage),
    });
    if rendu.oeil != oeil {
        rendu.oeil = oeil;
    }
    let r = projet.carte.revisions;
    projet.carte.derive();
    let version = projet.carte.version_terrain();
    // Terrain modifié : seules les zones recalculées ; un nouveau manifeste (ou un historique perdu) refait tout.
    if suivi.terrain_vu != Some((r.manifeste, version)) {
        let zones = suivi
            .terrain_vu
            .filter(|(m, _)| *m == r.manifeste)
            .and_then(|(_, v)| projet.carte.rectangles_terrain(Some(v)));
        rendu.signaler(zones);
        suivi.terrain_vu = Some((r.manifeste, version));
    }
    // Pendant un coup de pinceau (relief seul), le grossier attend 80 ms entre deux reconstructions.
    let geometrie = (r.reseau, r.manifeste);
    let pause = suivi.geometrie_vue == Some(geometrie)
        && boutons.pressed(MouseButton::Left)
        && rendu
            .dernier_grossier()
            .is_some_and(|t| t.elapsed().as_millis() < 80);
    if !pause {
        suivi.geometrie_vue = Some(geometrie);
    }
    if rendu.pause_grossier != pause {
        rendu.pause_grossier = pause;
    }
}
