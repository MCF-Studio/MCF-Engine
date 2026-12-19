//! Lueur de la ville dans l'éditeur (C-2026-12-19-E10, étape 2) : zones tirées du bâti de la carte
//! ([`mcf_monde::rendu::lueur::points_lueur`], même calcul que le jeu), refaites quand le bâti ou le relief change.
//! Dessinée dans la vue 3D seulement (couche [`super::COUCHE_3D`]), jamais dans le Plan ni la mini-carte. Étape 2b :
//! la base des nuages s'éclaire au-dessus de la ville (pont `relayer_lueur_nuages` de `mcf_monde`).

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use mcf_ambiance::lueur::{ReglagesLueur, ZonesLueur, zones_depuis_bati};
use mcf_monde::rendu::lueur::points_lueur;

use super::Projet;

pub struct LueurPlugin;

impl Plugin for LueurPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, couches_3d).add_systems(
            Update,
            (zones_de_la_carte, mcf_monde::rendu::lueur::relayer_lueur_nuages),
        );
    }
}

fn couches_3d(reglages: Option<ResMut<ReglagesLueur>>) {
    if let Some(mut r) = reglages {
        r.couches = RenderLayers::layer(super::COUCHE_3D);
    }
}

/// Refait les zones quand le bâti ou le relief change. Ressource réécrite seulement si les zones diffèrent : les
/// entités ne sont pas refaites pour rien.
fn zones_de_la_carte(
    mut projet: ResMut<Projet>,
    zones: Option<ResMut<ZonesLueur>>,
    mut vu: Local<Option<(u64, u64)>>,
) {
    let Some(mut zones) = zones else {
        return;
    };
    let r = projet.carte.revisions;
    let etat = (r.batiments, r.relief);
    if *vu == Some(etat) {
        return;
    }
    *vu = Some(etat);
    let terrain = std::sync::Arc::clone(&projet.carte.derive().terrain);
    let nouvelles = zones_depuis_bati(points_lueur(projet.carte.batiments.values(), |p| {
        terrain.hauteur(p)
    }));
    if zones.zones != nouvelles {
        zones.zones = nouvelles;
    }
}
