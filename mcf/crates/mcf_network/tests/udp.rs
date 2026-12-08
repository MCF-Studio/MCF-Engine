//! Transport UDP réel en boucle locale : un serveur (`demarrer_serveur_udp_jetons`) et un invité
//! (`connecter_invite_udp_jeton`, jeton émis côté serveur) dans deux `App`, de vraies sockets sur 127.0.0.1, puis un message de l'invité
//! reçu par l'autorité et l'état répliqué en retour. C'est le chemin d'un jeu « Héberger / Rejoindre ».

use core::net::{IpAddr, Ipv4Addr, SocketAddr};
use core::time::Duration;

use bevy::prelude::*;
use lightyear::prelude::*;
use mcf_network::config::ConfigReseau;
use mcf_network::cubes::{AutoriteCubesPlugin, StatsDemandes, creer_cubes};
use mcf_network::jeton::EmetteurJetons;
use mcf_network::protocole::{CanalEvenements, CouleurCube, DemandeCouleur, IdCube, ProtocolePlugin};
use mcf_network::session::{
    ParametresNetcode, ajouter_plugins_dedie, ajouter_plugins_invite, connecter_invite_udp_jeton,
    demarrer_serveur_udp_jetons, duree_tick,
};

#[test]
fn hote_et_invite_sur_udp_local() {
    let pas = duree_tick(60.0);
    let params = ParametresNetcode {
        protocol_id: 0x4d43_465f_5544_5030,
        cle: lightyear::netcode::generate_key(),
    };
    let config = ConfigReseau::hebergement_joueur();
    // Port choisi par le système pour éviter les collisions entre tests : on lit une socket éphémère.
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
        (ProtocolePlugin, AutoriteCubesPlugin),
    )
    .expect("autorisé");
    let mut invite = App::new();
    invite.add_plugins(MinimalPlugins);
    ajouter_plugins_invite(&mut invite, &config, pas, ProtocolePlugin).expect("autorisé");
    for app in [&mut autorite, &mut invite] {
        app.finish();
        app.cleanup();
    }
    demarrer_serveur_udp_jetons(autorite.world_mut(), params, adresse, &[adresse]);
    let (_, jeton) = EmetteurJetons::new(params, &[adresse])
        .and_then(|e| e.emettre(b"joueur-7"))
        .expect("jeton");
    let client = connecter_invite_udp_jeton(invite.world_mut(), &jeton, adresse).expect("client");

    let mut connecte = false;
    for _ in 0..400 {
        std::thread::sleep(Duration::from_millis(5));
        invite.update();
        autorite.update();
        if invite.world().entity(client).contains::<Connected>() {
            connecte = true;
            break;
        }
    }
    assert!(connecte, "l'invité se connecte en UDP");

    creer_cubes(&mut autorite.world_mut().commands(), 2);
    autorite.world_mut().flush();
    invite
        .world_mut()
        .entity_mut(client)
        .get_mut::<MessageSender<DemandeCouleur>>()
        .expect("MessageSender")
        .send::<CanalEvenements>(DemandeCouleur {
            cube: IdCube(1),
            couleur: 4,
        });
    let mut vu = false;
    for _ in 0..400 {
        std::thread::sleep(Duration::from_millis(5));
        invite.update();
        autorite.update();
        let monde = invite.world_mut();
        vu = monde
            .query::<(&IdCube, &CouleurCube)>()
            .iter(monde)
            .any(|(id, c)| id.0 == 1 && c.0 == 4);
        if vu {
            break;
        }
    }
    assert_eq!(autorite.world().resource::<StatsDemandes>().acceptees, 1);
    assert!(vu, "l'état validé revient à l'invité");
}
