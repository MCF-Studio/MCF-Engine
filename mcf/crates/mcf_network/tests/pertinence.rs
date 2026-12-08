//! Pertinence par client, de bout en bout (UDP local) : l'invité reçoit seulement les cubes à portée de
//! son point d'observation ; quand ce point se téléporte, l'ancien voisinage disparaît chez lui et le
//! nouveau apparaît. Un cube créé hors de portée n'arrive jamais chez lui.

use core::net::{IpAddr, Ipv4Addr, SocketAddr};
use core::time::Duration;

use bevy::prelude::*;
use lightyear::prelude::*;
use mcf_network::config::ConfigReseau;
use mcf_network::jeton::EmetteurJetons;
use mcf_network::pertinence::{ObservateurPertinence, PertinencePlugin, PointPertinence, ReglagesPertinence};
use mcf_network::protocole::{CouleurCube, IdCube, ProtocolePlugin};
use mcf_network::session::{
    ParametresNetcode, ajouter_plugins_dedie, ajouter_plugins_invite, connecter_invite_udp_jeton,
    demarrer_serveur_udp_jetons, duree_tick,
};

fn cubes_vus(invite: &mut App) -> Vec<u16> {
    let monde = invite.world_mut();
    let mut ids: Vec<u16> = monde.query::<&IdCube>().iter(monde).map(|i| i.0).collect();
    ids.sort_unstable();
    ids
}

/// Fait tourner les deux applications jusqu'à ce que l'invité voie exactement `attendu` (2 s au plus).
fn attendre(autorite: &mut App, invite: &mut App, attendu: &[u16]) -> Vec<u16> {
    let mut vus = Vec::new();
    for _ in 0..400 {
        std::thread::sleep(Duration::from_millis(5));
        autorite.update();
        invite.update();
        vus = cubes_vus(invite);
        if vus == attendu {
            break;
        }
    }
    vus
}

#[test]
fn l_invite_recoit_seulement_son_voisinage() {
    let pas = duree_tick(60.0);
    let params = ParametresNetcode {
        protocol_id: 0x4d43_465f_5045_5254,
        cle: lightyear::netcode::generate_key(),
    };
    let config = ConfigReseau::dedie_exclusif();
    let port = std::net::UdpSocket::bind("127.0.0.1:0")
        .and_then(|s| s.local_addr())
        .expect("port libre")
        .port();
    let adresse = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);

    let mut autorite = App::new();
    autorite.add_plugins(MinimalPlugins);
    ajouter_plugins_dedie(
        &mut autorite,
        &config,
        pas,
        (ProtocolePlugin, PertinencePlugin(ReglagesPertinence::default())),
    )
    .expect("autorisé");
    let mut invite = App::new();
    invite.add_plugins(MinimalPlugins);
    ajouter_plugins_invite(&mut invite, &config, pas, ProtocolePlugin).expect("autorisé");
    for app in [&mut autorite, &mut invite] {
        app.finish();
        app.cleanup();
    }

    // Cubes 0 et 1 près de l'origine, cube 2 à 1 km (hors de portée : 250 m par défaut).
    let monde = autorite.world_mut();
    for (id, x) in [(0u16, 5.0f32), (1, 60.0), (2, 1000.0)] {
        monde.spawn((
            IdCube(id),
            CouleurCube(0),
            Replicate::to_clients(NetworkTarget::All),
            PointPertinence(Vec3::new(x, 0.0, 0.0)),
        ));
    }
    // Point d'observation du joueur (son avatar, ici non répliqué).
    let oeil = monde.spawn(PointPertinence(Vec3::ZERO)).id();

    demarrer_serveur_udp_jetons(autorite.world_mut(), params, adresse, &[adresse]);
    let (_, jeton) = EmetteurJetons::new(params, &[adresse])
        .and_then(|e| e.emettre(b"joueur-7"))
        .expect("jeton");
    let client = connecter_invite_udp_jeton(invite.world_mut(), &jeton, adresse).expect("client");
    let mut lien = None;
    for _ in 0..400 {
        std::thread::sleep(Duration::from_millis(5));
        invite.update();
        autorite.update();
        // Le jeu pose l'observateur sur le lien dès la connexion (ici : au premier lien connecté vu).
        let monde = autorite.world_mut();
        if lien.is_none()
            && let Some(l) = monde
                .query_filtered::<Entity, (With<LinkOf>, With<Connected>)>()
                .iter(monde)
                .next()
        {
            monde.entity_mut(l).insert(ObservateurPertinence(oeil));
            lien = Some(l);
        }
        if invite.world().entity(client).contains::<Connected>() && lien.is_some() {
            break;
        }
    }
    assert!(lien.is_some(), "l'invité se connecte");

    assert_eq!(attendre(&mut autorite, &mut invite, &[0, 1]), vec![0, 1]);
    // Quelques ticks de plus : le cube lointain n'arrive toujours pas.
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(5));
        autorite.update();
        invite.update();
    }
    assert_eq!(cubes_vus(&mut invite), vec![0, 1], "cube hors de portée reçu");

    // Téléport du point d'observation près du cube 2.
    autorite
        .world_mut()
        .get_mut::<PointPertinence>(oeil)
        .expect("point d'observation")
        .0 = Vec3::new(990.0, 0.0, 0.0);
    assert_eq!(attendre(&mut autorite, &mut invite, &[2]), vec![2]);

    // Cube créé loin de l'observateur : jamais reçu. Cube créé près : reçu.
    let monde = autorite.world_mut();
    monde.spawn((
        IdCube(3),
        CouleurCube(0),
        Replicate::to_clients(NetworkTarget::All),
        PointPertinence(Vec3::new(-3000.0, 0.0, 0.0)),
    ));
    monde.spawn((
        IdCube(4),
        CouleurCube(0),
        Replicate::to_clients(NetworkTarget::All),
        PointPertinence(Vec3::new(1000.0, 0.0, 10.0)),
    ));
    assert_eq!(attendre(&mut autorite, &mut invite, &[2, 4]), vec![2, 4]);
}
