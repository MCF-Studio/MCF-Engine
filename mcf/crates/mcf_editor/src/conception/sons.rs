//! Son du véhicule piloté : une seule voix, alimentée par les valeurs de la simulation.

use bevy::{math::ops, prelude::*};
use mcf_core::son_mobilite::{EntreesMobilite, McfSonMobilitePlugin, SonMobilite, VolumeMobilite};
use mcf_monde::{Monde, NatureSol};
use mcf_navire::{Barre, EtatNavigation, Mouvement, Navire, rendu::ImpactEtrave};
use mcf_vehicule::{Commandes, PiloteLocal, Vehicule, VehiculeSimule};

use super::{Edition, camera::Orbite, conduite::Conduite, navires::Navigation};

/// Part « meuble » d'un sol pour le bruit des pneus : gravillons et terre crissent sous la roue, l'herbe à peine
/// (terrain nu partout hors route : 0,6 s'entendait sans cesse, retour d'Aroun 2026-12-05) ;
/// les sols durs (asphalte, béton, pavés, dalles, bois, métal) ne font que le crissement en glissade.
fn part_meuble(n: NatureSol) -> f32 {
    match n {
        NatureSol::Gravier | NatureSol::Terre | NatureSol::Sable | NatureSol::Boue => 1.0,
        NatureSol::Herbe => 0.25,
        _ => 0.0,
    }
}

/// Glissement le plus fort, vitesse de glissement la plus forte (m/s) et part des roues sur sol meuble, pour les
/// roues au sol. Vitesse du contact calculée dans le repère de chaque roue (braquage compris).
fn pneus(v: &Vehicule, monde: Option<&Monde>) -> (f32, f32, f32) {
    let (mut glissement, mut vitesse, mut meuble, mut au_sol) = (0.0_f32, 0.0_f32, 0.0, 0.0);
    for (i, r) in v.roues.iter().enumerate() {
        if !r.contact {
            continue;
        }
        let rayon = v.fiche.essieux.get(r.essieu).map_or(0.3, |e| e.rayon_roue_m);
        let haut = v.rotation * Vec3::Y;
        let point = v.origine() + v.rotation * v.centre_roue(i) - haut * rayon;
        let vp = v.vitesse + v.vitesse_angulaire.cross(point - v.centre);
        let cap = v.rotation * (Quat::from_rotation_y(-r.braquage) * Vec3::NEG_Z);
        let long = r.omega * rayon - vp.dot(cap);
        let lat = vp.dot(cap.cross(haut));
        glissement = glissement.max(r.glissement);
        vitesse = vitesse.max(ops::sqrt(long * long + lat * lat));
        meuble += monde.map_or(0.0, |m| {
            part_meuble(m.nature_sol([f64::from(point.x), f64::from(point.z)]))
        });
        au_sol += 1.0;
    }
    let meuble = if au_sol > 0.0 { meuble / au_sol } else { 0.0 };
    (glissement, vitesse, meuble)
}

pub struct SonsPlugin;
impl Plugin for SonsPlugin {
    fn build(&self, app: &mut App) {
        // `Orbite` n'existe qu'après la première entrée dans la Carte : l'éditeur lancé sur Scènes ou Interfaces
        // (`--scenes`, `--interfaces`) paniquait au démarrage sans cette condition.
        app.add_plugins(McfSonMobilitePlugin)
            .add_systems(PostUpdate, transmettre.run_if(resource_exists::<Orbite>));
    }
}

#[allow(clippy::too_many_arguments)]
fn transmettre(
    edition: Res<Edition>,
    module: Res<State<crate::moteur::Module>>,
    navigation: Res<Navigation>,
    conduite: Res<Conduite>,
    orbite: Res<Orbite>,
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
        (e.glissement, e.vitesse_glissement, e.sol_meuble) = pneus(&v.0, conduite.monde());
        // Pas de vue intérieure dans l'éditeur (caméra à 5 m au moins) : l'entrée est prête pour le jeu.
        e.interieur = ((4.0 - orbite.distance) / 1.5).clamp(0.0, 1.0);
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
