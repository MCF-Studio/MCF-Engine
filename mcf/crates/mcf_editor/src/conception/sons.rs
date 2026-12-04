//! Son du véhicule piloté : une seule voix, alimentée par les valeurs de la simulation.

use bevy::prelude::*;
use mcf_core::son_mobilite::{EntreesMobilite, McfSonMobilitePlugin, SonMobilite, VolumeMobilite};
use mcf_navire::{Barre, EtatNavigation, Mouvement, Navire, rendu::ImpactEtrave};
use mcf_vehicule::{Commandes, PiloteLocal, VehiculeSimule};

use super::{Edition, navires::Navigation};

pub struct SonsPlugin;
impl Plugin for SonsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(McfSonMobilitePlugin)
            .add_systems(PostUpdate, transmettre);
    }
}

#[allow(clippy::too_many_arguments)]
fn transmettre(
    edition: Res<Edition>,
    module: Res<State<crate::moteur::Module>>,
    navigation: Res<Navigation>,
    son: Res<SonMobilite>,
    volume: Res<VolumeMobilite>,
    voitures: Query<(&VehiculeSimule, &Commandes), With<PiloteLocal>>,
    navires: Query<(&Navire, &Mouvement, &EtatNavigation, &Barre)>,
    fenetres: Query<&Window>,
    temps: Res<Time<Virtual>>,
    mut impacts: MessageReader<ImpactEtrave>,
    mut choc: Local<(u64, f32)>,
) {
    let pilote = navigation.navire_pilote();
    for i in impacts.read() {
        if Some(i.navire) == pilote {
            choc.0 = choc.0.wrapping_add(1);
            choc.1 = i.force;
        }
    }
    let mut e = EntreesMobilite {
        numero_choc: choc.0,
        ..default()
    };
    let carte_active = *module.get() == crate::moteur::Module::Carte;
    if carte_active
        && edition.conduite
        && let Some((v, c)) = voitures.iter().next()
    {
        e.type_son = 1;
        e.regime = v.0.transmission.tr_min();
        e.charge = c.accelerateur;
        e.vitesse = v.0.vitesse.length();
    } else if carte_active
        && edition.navigation
        && let Some(Ok((n, m, etat, barre))) = pilote.map(|p| navires.get(p))
    {
        e.type_son = 2;
        e.vitesse = m.vitesse.length();
        e.vent = etat.vent_apparent.length();
        let surface: f32 = n.voiles.iter().map(|v| v.surface_m2).sum();
        e.faseyement = n.voiles.iter().map(|v| v.faseyement * v.surface_m2).sum::<f32>() / surface.max(0.001);
        e.voilure = barre.voilure;
        e.roulis = m.vitesse_angulaire.length();
        e.numero_choc = choc.0;
        e.choc = choc.1;
    }
    if !temps.is_paused() && fenetres.iter().any(|f| f.focused) {
        e.volume = volume.0;
    }
    son.transmettre(e);
}
