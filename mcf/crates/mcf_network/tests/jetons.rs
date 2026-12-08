//! E-25 : jetons de connexion émis côté serveur, sur UDP réel en boucle locale.
//!
//! Le client ne reçoit jamais la clé du serveur. Cas vérifiés : connexion normale ; jeton forgé (autre
//! clé) refusé ; jeton expiré refusé ; jeton émis pour une autre adresse refusé ; jeton rejoué refusé
//! après une première connexion. Un refus = aucune connexion établie en 1,5 s (la connexion normale
//! prend quelques dizaines de millisecondes ici).

use core::net::{IpAddr, Ipv4Addr, SocketAddr};
use core::time::Duration;

use bevy::prelude::*;
use lightyear::netcode::{ConnectToken, TokenUserData};
use lightyear::prelude::*;
use mcf_network::config::ConfigReseau;
use mcf_network::jeton::{EmetteurJetons, JetonConnexion, RegistreJetons, lire_donnees};
use mcf_network::protocole::ProtocolePlugin;
use mcf_network::session::{
    ParametresNetcode, ajouter_plugins_dedie, ajouter_plugins_invite, connecter_invite_udp_jeton,
    demarrer_serveur_udp_jetons, duree_tick,
};

const PROTOCOLE: u64 = 0x4d43_465f_4a45_544f; // « MCF_JETO »
/// Tours d'attente d'un refus : 300 × 5 ms = 1,5 s.
const TOURS_REFUS: usize = 300;

fn port_libre() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .and_then(|s| s.local_addr())
        .expect("port libre")
        .port()
}

fn local(port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
}

struct Banc {
    autorite: App,
    params: ParametresNetcode,
    adresse: SocketAddr,
}

impl Banc {
    /// Serveur dédié en mode jetons, à l'écoute de 127.0.0.1:<port libre>, adresse publique = la même.
    fn nouveau() -> Self {
        let params = ParametresNetcode {
            protocol_id: PROTOCOLE,
            cle: lightyear::netcode::generate_key(),
        };
        let adresse = local(port_libre());
        let mut autorite = App::new();
        autorite.add_plugins(MinimalPlugins);
        ajouter_plugins_dedie(
            &mut autorite,
            &ConfigReseau::dedie_exclusif(),
            duree_tick(60.0),
            ProtocolePlugin,
        )
        .expect("autorisé");
        autorite.finish();
        autorite.cleanup();
        demarrer_serveur_udp_jetons(autorite.world_mut(), params, adresse, &[adresse]);
        Self {
            autorite,
            params,
            adresse,
        }
    }

    /// Jeton honnête, émis par le serveur pour son adresse publique.
    fn emettre(&self, donnees: &[u8]) -> (u64, JetonConnexion) {
        EmetteurJetons::new(self.params, &[self.adresse])
            .and_then(|e| e.emettre(donnees))
            .expect("jeton")
    }

    /// Nouvel invité (sa propre `App`, sa propre socket) qui présente `jeton`.
    fn invite(&self, jeton: &JetonConnexion) -> (App, Entity) {
        let mut invite = App::new();
        invite.add_plugins(MinimalPlugins);
        ajouter_plugins_invite(
            &mut invite,
            &ConfigReseau::dedie_exclusif(),
            duree_tick(60.0),
            ProtocolePlugin,
        )
        .expect("autorisé");
        invite.finish();
        invite.cleanup();
        let client = connecter_invite_udp_jeton(invite.world_mut(), jeton, self.adresse).expect("client");
        (invite, client)
    }

    /// Fait tourner serveur et invité au plus `tours` × 5 ms ; `true` dès que l'invité est connecté.
    fn connecte(&mut self, invite: &mut App, client: Entity, tours: usize) -> bool {
        for _ in 0..tours {
            std::thread::sleep(Duration::from_millis(5));
            invite.update();
            self.autorite.update();
            if invite.world().entity(client).contains::<Connected>() {
                return true;
            }
        }
        false
    }

    fn liens_connectes(&mut self) -> usize {
        let monde = self.autorite.world_mut();
        monde
            .query_filtered::<(), (With<LinkOf>, With<Connected>)>()
            .iter(monde)
            .count()
    }
}

#[test]
fn jeton_du_serveur_connecte_et_porte_l_identite() {
    let mut banc = Banc::nouveau();
    let (id, jeton) = banc.emettre(b"sub-1234");
    let (mut invite, client) = banc.invite(&jeton);
    assert!(banc.connecte(&mut invite, client, 400), "connexion normale");

    // Côté serveur : identifiant de connexion du jeton et identité du joueur lisibles, et consommés.
    banc.autorite.update();
    let monde = banc.autorite.world_mut();
    let (remote, donnees) = monde
        .query_filtered::<(&RemoteId, &TokenUserData), (With<LinkOf>, With<Connected>)>()
        .single(monde)
        .expect("un lien connecté");
    assert_eq!(remote.0, PeerId::Netcode(id));
    assert_eq!(lire_donnees(&donnees.0), Some(&b"sub-1234"[..]));
    assert!(monde.resource::<RegistreJetons>().est_consomme(id));
}

#[test]
fn jeton_forge_refuse() {
    let mut banc = Banc::nouveau();
    // Le testeur malveillant n'a pas la clé : il forge un jeton avec la sienne (même protocole, même adresse).
    let fausse = ParametresNetcode {
        protocol_id: PROTOCOLE,
        cle: lightyear::netcode::generate_key(),
    };
    let (_, jeton) = EmetteurJetons::new(fausse, &[banc.adresse])
        .and_then(|e| e.emettre(b"admin"))
        .expect("jeton forgé");
    let (mut invite, client) = banc.invite(&jeton);
    assert!(
        !banc.connecte(&mut invite, client, TOURS_REFUS),
        "jeton forgé accepté"
    );
    assert_eq!(banc.liens_connectes(), 0);
}

#[test]
fn jeton_modifie_refuse() {
    let mut banc = Banc::nouveau();
    let (_, jeton) = banc.emettre(b"sub-1");
    // Un octet de la partie privée chiffrée change (identité ou identifiant visé) : l'authentification échoue.
    let mut octets = *jeton.octets();
    octets[13 + 8 + 8 + 8 + 24 + 10] ^= 0x01;
    let modifie = JetonConnexion::depuis_octets(&octets).expect("forme valide");
    let (mut invite, client) = banc.invite(&modifie);
    assert!(
        !banc.connecte(&mut invite, client, TOURS_REFUS),
        "jeton modifié accepté"
    );
    assert_eq!(banc.liens_connectes(), 0);
}

#[test]
fn jeton_expire_refuse() {
    let mut banc = Banc::nouveau();
    // Bonne clé, mais expiré dès l'émission (l'émetteur du moteur refuse une durée nulle : on passe par
    // netcode directement pour fabriquer ce cas).
    let jeton = ConnectToken::build(banc.adresse, PROTOCOLE, 99, banc.params.cle)
        .expire_seconds(0)
        .generate()
        .expect("jeton");
    let jeton = JetonConnexion::depuis_octets(&jeton.try_into_bytes().expect("octets")).expect("forme");
    let (mut invite, client) = banc.invite(&jeton);
    assert!(
        !banc.connecte(&mut invite, client, TOURS_REFUS),
        "jeton expiré accepté"
    );
    assert_eq!(banc.liens_connectes(), 0);
}

#[test]
fn jeton_d_une_autre_adresse_refuse() {
    let mut banc = Banc::nouveau();
    // Bonne clé, mais émis pour un autre serveur (autre port) : présenté à ce serveur-ci, il est ignoré.
    let autre = local(port_libre());
    let (_, jeton) = EmetteurJetons::new(banc.params, &[autre])
        .and_then(|e| e.emettre(b"sub-1"))
        .expect("jeton");
    let (mut invite, client) = banc.invite(&jeton);
    assert!(
        !banc.connecte(&mut invite, client, TOURS_REFUS),
        "jeton d'une autre adresse accepté"
    );
    assert_eq!(banc.liens_connectes(), 0);
}

#[test]
fn jeton_rejoue_refuse() {
    let mut banc = Banc::nouveau();
    let (id, jeton) = banc.emettre(b"sub-1");
    let (mut premier, client) = banc.invite(&jeton);
    assert!(banc.connecte(&mut premier, client, 400), "première connexion");

    // Le premier client part ; le serveur constate la déconnexion.
    premier.world_mut().trigger(Disconnect { entity: client });
    premier.world_mut().flush();
    for _ in 0..400 {
        std::thread::sleep(Duration::from_millis(5));
        premier.update();
        banc.autorite.update();
        if banc.liens_connectes() == 0 {
            break;
        }
    }
    assert_eq!(banc.liens_connectes(), 0, "déconnexion vue par le serveur");
    drop(premier);

    // Le même jeton, rejoué depuis une autre socket (autre adresse) dans sa durée de validité : refusé.
    let (mut rejeu, client) = banc.invite(&jeton);
    assert!(
        !banc.connecte(&mut rejeu, client, TOURS_REFUS),
        "jeton rejoué accepté"
    );
    assert_eq!(banc.liens_connectes(), 0);
    assert!(
        banc.autorite
            .world()
            .resource::<RegistreJetons>()
            .est_consomme(id)
    );
}

#[test]
fn deux_joueurs_ont_des_cles_de_session_differentes() {
    // Chaque jeton porte ses propres clés de session : un joueur ne peut pas déchiffrer le trafic d'un autre.
    // Les clés sont dans la partie publique du jeton, après l'en-tête, la partie privée, le délai et les
    // adresses : on compare les deux jetons entiers et leurs identifiants.
    let banc = Banc::nouveau();
    let (id_a, a) = banc.emettre(b"a");
    let (id_b, b) = banc.emettre(b"b");
    assert_ne!(id_a, id_b);
    let fin = |j: &JetonConnexion| -> Vec<u8> {
        // 13 + 8 + 8 + 8 + 24 + 1024 + 4 = 1089 ; puis 4 + 7 octets d'une adresse IPv4 ; puis 2 × 32 octets.
        j.octets()[1089 + 4 + 7..1089 + 4 + 7 + 64].to_vec()
    };
    assert_ne!(fin(&a), fin(&b), "clés de session identiques");
}
