//! P0 : une session minimale hôte joueur + invité, dans un seul processus (transport crossbeam en
//! mémoire, temps piloté à la main, aucun rendu).
//!
//! Vérifie : connexion, réplication de l'état des cubes, même chemin de validation pour l'hôte et
//! l'invité, absence de double simulation chez l'hôte, serveur dédié, refus d'un protocole différent.

use core::net::{IpAddr, Ipv4Addr, SocketAddr};
use core::time::Duration;

use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use lightyear::crossbeam::CrossbeamIo;
use lightyear::prelude::client::*;
use lightyear::prelude::server::*;
use lightyear::prelude::*;
use mcf_network::config::{ConfigReseau, ErreurConfig};
use mcf_network::cubes::{AutoriteCubesPlugin, StatsDemandes, TicksServeur, TicksSimules, creer_cubes};
use mcf_network::jeton::EmetteurJetons;
use mcf_network::protocole::{CanalEvenements, CouleurCube, DemandeCouleur, IdCube, ProtocolePlugin};
use mcf_network::session::{
    ParametresNetcode, ajouter_plugins_dedie, ajouter_plugins_hote, ajouter_plugins_invite,
    creer_client_hote, creer_client_jeton, creer_serveur_jetons, duree_tick,
};

const NOMBRE_CUBES: u16 = 4;
const PROTOCOLE: u64 = 0x4d43_465f_4e45_5430; // « MCF_NET0 »
/// Adresse fictive : crossbeam n'a pas d'adresse, netcode en exige une dans le jeton.
const ADRESSE_FICTIVE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 5000);

struct Banc {
    autorite: App,
    invite: App,
    client_hote: Option<Entity>,
    client_invite: Entity,
    lien_invite: Entity,
    pas: Duration,
    maintenant: Instant,
}

impl Banc {
    /// `hote` : `true` = hôte joueur (serveur + client local), `false` = serveur dédié.
    fn nouveau(hote: bool, protocole_invite: u64) -> Self {
        let pas = duree_tick(60.0);
        let cle = lightyear::netcode::generate_key();
        let params = ParametresNetcode {
            protocol_id: PROTOCOLE,
            cle,
        };

        let config = ConfigReseau::hebergement_joueur();
        let mut autorite = App::new();
        autorite.add_plugins(MinimalPlugins);
        if hote {
            ajouter_plugins_hote(
                &mut autorite,
                &config,
                pas,
                (ProtocolePlugin, AutoriteCubesPlugin),
            )
            .expect("hôte autorisé");
        } else {
            ajouter_plugins_dedie(
                &mut autorite,
                &config,
                pas,
                (ProtocolePlugin, AutoriteCubesPlugin),
            )
            .expect("dédié autorisé");
        }
        // Crossbeam n'a pas d'adresse : pas de contrôle d'adresse (liste vide), le reste du mode jetons s'applique.
        let serveur = creer_serveur_jetons(autorite.world_mut(), params, &[]);
        let client_hote = hote.then(|| creer_client_hote(autorite.world_mut(), serveur));

        let mut invite = App::new();
        invite.add_plugins(MinimalPlugins);
        ajouter_plugins_invite(&mut invite, &config, pas, ProtocolePlugin).expect("client autorisé");
        // Jeton émis pour `protocole_invite` : un protocole différent simule une autre version du jeu.
        let params_invite = ParametresNetcode {
            protocol_id: protocole_invite,
            cle,
        };
        let (_, jeton) = EmetteurJetons::new(params_invite, &[ADRESSE_FICTIVE])
            .and_then(|e| e.emettre(b"invite"))
            .expect("jeton");
        let client_invite = creer_client_jeton(invite.world_mut(), &jeton).expect("client netcode");

        let (io_client, io_serveur) = CrossbeamIo::new_pair();
        invite.world_mut().entity_mut(client_invite).insert(io_client);
        let lien_invite = autorite
            .world_mut()
            .spawn((
                LinkOf { endpoint: serveur },
                Link::default(),
                PeerAddr(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 1)),
                Linked,
                io_serveur,
            ))
            .id();

        for app in [&mut autorite, &mut invite] {
            app.finish();
            app.cleanup();
        }
        let maintenant = Instant::now();
        for app in [&mut autorite, &mut invite] {
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .update_with_instant(maintenant);
        }
        // L'hôte : démarrer le serveur avant de connecter son client local.
        autorite.world_mut().trigger(Start { entity: serveur });
        autorite.world_mut().flush();
        if let Some(c) = client_hote {
            autorite.world_mut().trigger(Connect { entity: c });
        }
        invite.world_mut().trigger(Connect {
            entity: client_invite,
        });

        Self {
            autorite,
            invite,
            client_hote,
            client_invite,
            lien_invite,
            pas,
            maintenant,
        }
    }

    fn images(&mut self, n: usize) {
        for _ in 0..n {
            self.maintenant += self.pas;
            for app in [&mut self.autorite, &mut self.invite] {
                app.insert_resource(TimeUpdateStrategy::ManualInstant(self.maintenant));
            }
            // netcode horodate aussi avec l'horloge réelle : on la fait avancer de la même durée.
            std::thread::sleep(self.pas);
            self.invite.update();
            self.autorite.update();
        }
    }

    fn invite_connecte(&self) -> bool {
        self.invite
            .world()
            .entity(self.client_invite)
            .contains::<Connected>()
    }

    /// Avance jusqu'à la connexion de tous les clients (au plus `max` images).
    fn attendre_connexion(&mut self, max: usize) -> bool {
        for _ in 0..max {
            let hote_ok = self
                .client_hote
                .is_none_or(|c| self.autorite.world().entity(c).contains::<Connected>());
            if hote_ok && self.invite_connecte() {
                return true;
            }
            self.images(1);
        }
        false
    }

    fn creer_cubes(&mut self) {
        let monde = self.autorite.world_mut();
        creer_cubes(&mut monde.commands(), NOMBRE_CUBES);
        monde.flush();
    }

    fn couleurs(monde: &mut World) -> Vec<(u16, u8)> {
        let mut v: Vec<_> = monde
            .query::<(&IdCube, &CouleurCube)>()
            .iter(monde)
            .map(|(id, c)| (id.0, c.0))
            .collect();
        v.sort_unstable();
        v
    }

    fn couleurs_autorite(&mut self) -> Vec<(u16, u8)> {
        Self::couleurs(self.autorite.world_mut())
    }

    fn couleurs_invite(&mut self) -> Vec<(u16, u8)> {
        Self::couleurs(self.invite.world_mut())
    }

    fn envoyer(app: &mut App, client: Entity, cube: u16, couleur: u8) {
        app.world_mut()
            .entity_mut(client)
            .get_mut::<MessageSender<DemandeCouleur>>()
            .expect("MessageSender<DemandeCouleur> sur le client")
            .send::<CanalEvenements>(DemandeCouleur {
                cube: IdCube(cube),
                couleur,
            });
    }

    fn stats(&self) -> StatsDemandes {
        *self.autorite.world().resource::<StatsDemandes>()
    }
}

fn attendu(couleurs: &[(u16, u8)]) -> Vec<(u16, u8)> {
    let mut v: Vec<_> = (0..NOMBRE_CUBES).map(|i| (i, 0)).collect();
    for &(i, c) in couleurs {
        v[usize::from(i)].1 = c;
    }
    v
}

#[test]
fn hote_et_invite_partagent_le_meme_etat() {
    let mut banc = Banc::nouveau(true, PROTOCOLE);
    assert!(banc.attendre_connexion(200), "connexion hôte + invité");
    banc.creer_cubes();
    banc.images(10);

    // L'invité voit les mêmes cubes que l'hôte.
    assert_eq!(banc.couleurs_autorite(), attendu(&[]));
    assert_eq!(banc.couleurs_invite(), attendu(&[]));

    // Demande de l'invité : validée par l'autorité, répliquée à tous.
    let client_invite = banc.client_invite;
    Banc::envoyer(&mut banc.invite, client_invite, 2, 5);
    banc.images(10);
    assert_eq!(banc.couleurs_autorite(), attendu(&[(2, 5)]));
    assert_eq!(banc.couleurs_invite(), attendu(&[(2, 5)]));

    // Demande du joueur hôte : même chemin (MessageReceiver côté serveur), même validation.
    let client_hote = banc.client_hote.expect("mode hôte");
    Banc::envoyer(&mut banc.autorite, client_hote, 1, 3);
    banc.images(10);
    assert_eq!(banc.couleurs_autorite(), attendu(&[(1, 3), (2, 5)]));
    assert_eq!(banc.couleurs_invite(), attendu(&[(1, 3), (2, 5)]));
    assert_eq!(
        banc.stats(),
        StatsDemandes {
            acceptees: 2,
            rejetees: 0
        }
    );

    // Demandes invalides, de l'hôte comme de l'invité : rejetées, état inchangé.
    Banc::envoyer(&mut banc.autorite, client_hote, 0, 200);
    Banc::envoyer(&mut banc.invite, client_invite, 99, 1);
    banc.images(10);
    assert_eq!(banc.couleurs_autorite(), attendu(&[(1, 3), (2, 5)]));
    assert_eq!(banc.couleurs_invite(), attendu(&[(1, 3), (2, 5)]));
    assert_eq!(
        banc.stats(),
        StatsDemandes {
            acceptees: 2,
            rejetees: 2
        }
    );
}

#[test]
fn pas_de_double_simulation_chez_l_hote() {
    let mut banc = Banc::nouveau(true, PROTOCOLE);
    assert!(banc.attendre_connexion(200), "connexion hôte + invité");
    banc.creer_cubes();
    banc.images(30);

    let monde = banc.autorite.world_mut();
    let ticks_serveur = monde.resource::<TicksServeur>().0;
    assert!(ticks_serveur > 0, "la simulation à pas fixe a tourné");
    let ticks: Vec<u32> = monde.query::<&TicksSimules>().iter(monde).map(|t| t.0).collect();
    // Un seul exemplaire de chaque cube chez l'hôte (pas de copie répliquée locale)…
    assert_eq!(ticks.len(), usize::from(NOMBRE_CUBES));
    let cubes_hote = monde.query::<&IdCube>().iter(monde).count();
    assert_eq!(cubes_hote, usize::from(NOMBRE_CUBES));
    // … simulé exactement une fois par tick (cubes créés après les ticks de connexion).
    let premier = ticks[0];
    assert!(ticks.iter().all(|&t| t == premier), "{ticks:?}");
    assert!(
        premier > 0 && premier <= ticks_serveur,
        "{premier} / {ticks_serveur}"
    );

    // Sur les 30 images suivantes, cubes et serveur avancent du même nombre de ticks.
    banc.images(30);
    let monde = banc.autorite.world_mut();
    let delta_serveur = monde.resource::<TicksServeur>().0 - ticks_serveur;
    let deltas: Vec<u32> = monde
        .query::<&TicksSimules>()
        .iter(monde)
        .map(|t| t.0 - premier)
        .collect();
    assert!(delta_serveur > 0);
    assert!(
        deltas.iter().all(|&d| d == delta_serveur),
        "{deltas:?} / {delta_serveur}"
    );

    // L'invité n'a aucune simulation qui fait autorité.
    let monde_invite = banc.invite.world_mut();
    assert_eq!(
        monde_invite.query::<&TicksSimules>().iter(monde_invite).count(),
        0
    );
    assert!(monde_invite.get_resource::<TicksServeur>().is_none());
}

#[test]
fn serveur_dedie_meme_protocole() {
    let mut banc = Banc::nouveau(false, PROTOCOLE);
    assert!(banc.client_hote.is_none());
    assert!(
        banc.attendre_connexion(200),
        "connexion de l'invité au serveur dédié"
    );
    banc.creer_cubes();
    banc.images(10);
    let client_invite = banc.client_invite;
    Banc::envoyer(&mut banc.invite, client_invite, 3, 7);
    banc.images(10);
    assert_eq!(banc.couleurs_autorite(), attendu(&[(3, 7)]));
    assert_eq!(banc.couleurs_invite(), attendu(&[(3, 7)]));
}

#[test]
fn protocole_different_refuse() {
    let mut banc = Banc::nouveau(true, PROTOCOLE + 1);
    assert!(
        !banc.attendre_connexion(120),
        "un autre protocole ne doit pas se connecter"
    );
    assert!(!banc.invite_connecte());
    assert!(
        !banc
            .autorite
            .world()
            .entity(banc.lien_invite)
            .contains::<Connected>()
    );
    banc.creer_cubes();
    banc.images(10);
    assert!(banc.couleurs_invite().is_empty(), "aucun état transmis");
}

#[test]
fn profil_dedie_exclusif_refuse_l_hebergement() {
    let config = ConfigReseau::dedie_exclusif();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    assert_eq!(
        ajouter_plugins_hote(
            &mut app,
            &config,
            duree_tick(30.0),
            (ProtocolePlugin, AutoriteCubesPlugin)
        ),
        Err(ErreurConfig::HebergementInterdit)
    );
    // Rien n'a été installé : aucun plugin serveur, aucune simulation.
    assert!(!app.is_plugin_added::<ProtocolePlugin>());
    assert!(app.world().get_resource::<TicksServeur>().is_none());
    // La connexion à un serveur dédié reste possible.
    let mut client = App::new();
    client.add_plugins(MinimalPlugins);
    assert_eq!(
        ajouter_plugins_invite(&mut client, &config, duree_tick(30.0), ProtocolePlugin),
        Ok(())
    );
}

#[test]
fn module_desactive_par_defaut_n_installe_rien() {
    let config = ConfigReseau::default();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let tick = duree_tick(30.0);
    assert_eq!(
        ajouter_plugins_hote(&mut app, &config, tick, (ProtocolePlugin, AutoriteCubesPlugin)),
        Err(ErreurConfig::ReseauDesactive)
    );
    assert_eq!(
        ajouter_plugins_dedie(&mut app, &config, tick, (ProtocolePlugin, AutoriteCubesPlugin)),
        Err(ErreurConfig::ReseauDesactive)
    );
    assert_eq!(
        ajouter_plugins_invite(&mut app, &config, tick, ProtocolePlugin),
        Err(ErreurConfig::ReseauDesactive)
    );
    assert!(!app.is_plugin_added::<ProtocolePlugin>());
    assert!(app.world().get_resource::<TicksServeur>().is_none());
}
