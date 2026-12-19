//! Végétation de l'éditeur : branchement du streaming générique [`McfNaturePlugin`] (`mcf_monde::rendu::nature`,
//! consigne N5 ; le jeu prend le même plugin) sur le projet ouvert.
//!
//! - Source : instantané de la carte refait quand la végétation, le relief, les routes ou le bâti changent, au plus une
//!   fois par [`PAUSE_GESTE_S`] pendant un geste. Un changement de la végétation seule avec des coups de pinceau
//!   ([`CoupsNature`], notés par `nature::appliquer_coup`) ne refait que les chunks touchés.
//! - Œil : la caméra 3D (elle porte `OeilNature` dès sa création, `camera::creer`).
//! - Catalogue : chemin de chaque modèle des palettes peintes dans la bibliothèque, ou la raison du manque.
//! - Sortie : bilan et modèles manquants copiés dans [`Edition`] (panneau Nature, pont distant). Les plantes portent
//!   `PlanteNature` : `calques::appliquer` les range dans le Décor de la vue 3D.

use bevy::{camera::visibility::RenderLayers, prelude::*};
use mcf_geo::P2;
use mcf_monde::rendu::nature::{
    CatalogueNature, Instantane, McfNaturePlugin, NatureFlux, NatureSet, ReglagesNature, SourceNature,
    obstacles_de_carte,
};

pub use mcf_monde::rendu::nature::BilanNature;

use super::{
    COUCHE_3D, Edition, Projet,
    bibliotheque::{self, Catalogue as Bibliotheque},
    decor::Modeles,
};

/// Pendant un geste, l'instantané de la carte est refait au plus une fois par cet intervalle (s).
const PAUSE_GESTE_S: f32 = 0.25;
/// Tâches de génération en vol au plus dans l'éditeur (le jeu : `mcf_monde::rendu::nature::TACHES_EN_VOL`).
const TACHES_EN_VOL: usize = 2;
/// Rayon (m) vidé tout de suite au pied d'une plante déplacée : la plante seule, pas ses voisines (espacement d'au
/// moins 1 m entre deux arbres).
const RAYON_PLANTE_DEPLACEE_M: f64 = 0.3;

/// Coups de pinceau `(centre, rayon)` depuis le dernier instantané (notés par `nature::appliquer_coup`).
#[derive(Resource, Default)]
pub(super) struct CoupsNature(pub(super) Vec<(P2, f64)>);

/// Streaming de la végétation de l'éditeur.
pub struct NatureFluxPlugin;

impl Plugin for NatureFluxPlugin {
    fn build(&self, app: &mut App) {
        let reglages = ReglagesNature {
            taches_en_vol: TACHES_EN_VOL,
            couches_rendu: RenderLayers::layer(COUCHE_3D),
            ..default()
        };
        app.add_plugins(McfNaturePlugin)
            .insert_resource(reglages)
            .insert_resource(CatalogueNature {
                racine_assets: bibliotheque::racine_assets(),
                ..default()
            })
            .init_resource::<CoupsNature>()
            .configure_sets(
                Update,
                NatureSet
                    .after(super::nature::appliquer_coup)
                    .in_set(crate::moteur::CARTE),
            )
            .add_systems(
                Update,
                (fournir.before(NatureSet), rapporter.after(NatureSet))
                    .after(super::nature::appliquer_coup)
                    .in_set(crate::moteur::CARTE),
            );
    }
}

/// Instantané de la carte et catalogue des modèles, donnés à [`SourceNature`] quand la carte a changé.
#[allow(clippy::too_many_arguments)]
fn fournir(
    temps: Res<Time>,
    boutons: Res<ButtonInput<MouseButton>>,
    biblio: Res<Bibliotheque>,
    mut modeles: ResMut<Modeles>,
    mut projet: ResMut<Projet>,
    mut coups: ResMut<CoupsNature>,
    mut source: ResMut<SourceNature>,
    mut catalogue: ResMut<CatalogueNature>,
    mut edition: ResMut<Edition>,
    mut vu: Local<Option<(u64, u64)>>,
    mut dernier: Local<f32>,
) {
    // Plante déplacée au gizmo : elle quitte l'écran à cette image ; les chunks de départ et d'arrivée sont refaits.
    for (avant, apres) in std::mem::take(&mut edition.nature_deplacements) {
        source.effacer_tout_de_suite(avant, RAYON_PLANTE_DEPLACEE_M);
        coups.0.push((avant, 1.0));
        coups.0.push((apres, 1.0));
    }
    let r = projet.carte.revisions;
    let cle = (
        r.vegetation,
        r.relief.wrapping_add(r.reseau).wrapping_add(r.batiments),
    );
    let maintenant = temps.elapsed_secs();
    if *vu == Some(cle) || (boutons.pressed(MouseButton::Left) && maintenant - *dernier < PAUSE_GESTE_S) {
        return;
    }
    let seule_vegetation = vu.is_some_and(|(_, autre)| autre == cle.1);
    *vu = Some(cle);
    *dernier = maintenant;
    let projet = &mut *projet;
    let v = &projet.carte.vegetation;
    let instantane = if v.biomes.is_empty() && v.retouches.posees.is_empty() {
        None
    } else {
        let obstacles = obstacles_de_carte(&mut projet.carte);
        let relief = projet.carte.derive().terrain.clone();
        Some(Instantane {
            vegetation: projet.carte.vegetation.clone(),
            obstacles,
            relief,
        })
    };
    // Modèles des palettes peintes : chemin dans la bibliothèque (lu une fois par identifiant).
    let ids = projet
        .carte
        .vegetation
        .biomes
        .values()
        .flat_map(|b| &b.biome.strates)
        .flat_map(|s| &s.plantes)
        .map(|p| &p.modele);
    for id in ids {
        if !catalogue.modeles.contains_key(id) {
            let chemin = modeles
                .chemin(&biblio, id)
                .ok_or_else(|| Modeles::attendu(&biblio, id));
            catalogue.modeles.insert(id.clone(), chemin);
        }
    }
    let coups = std::mem::take(&mut coups.0);
    if seule_vegetation {
        source.retoucher(instantane, coups);
    } else {
        source.remplacer(instantane);
    }
}

/// Bilan du streaming et modèles manquants, copiés dans [`Edition`].
fn rapporter(flux: Res<NatureFlux>, mut edition: ResMut<Edition>) {
    let bilan = flux.bilan();
    edition.nature_apercu = bilan.couches.iter().map(|c| c.instances).sum();
    edition.nature_flux = bilan;
    let (manquants, sans_modele) = flux.manquants();
    if sans_modele > 0 {
        if edition.nature_manquants != manquants {
            edition.nature_manquants = manquants.to_vec();
        }
        edition.nature_sans_modele = sans_modele;
    }
}
