# MCF Engine — MCF Network
## Spécification fonctionnelle et technique — v0.2

**Destination :** agent de développement Rust/Bevy (Claude Code)  
**Projet :** MCF Engine / MCF Studio  
**Date :** 1 décembre 2026  
**Statut :** architecture proposée, à adapter après audit du dépôt.

## 1. Mission et principes non négociables

Créer un module réseau natif, générique et facultatif permettant à tout jeu MCF Engine de proposer « Héberger une partie », « Rejoindre une partie », des lobbies, la découverte LAN et des sessions Internet. Le PC de l'hôte exécute la simulation faisant autorité. Aucun compte, serveur de jeu, annuaire, télémétrie ou service MCF obligatoire. Le mode hors ligne doit fonctionner sans Internet. Le module doit également permettre un serveur dédié exploité par le développeur ou les joueurs, sans modifier le gameplay.

Le premier consommateur sera Dead or Alive Paintball, mais la validation du module se fera avec une scène générique de cubes colorés et un jeu coopératif minimal. Aucun concept métier spécifique à un jeu dans le moteur.

### 1.1. Frontière impérative : hébergement par les joueurs et jeu RP

**MCF RP (jeu RP principal de MCF Studio) doit exclusivement fonctionner sur serveur dédié.** Il ne doit jamais être migré vers un listen server, un lobby hébergé par un joueur, une session LAN hébergée par un joueur ou une migration d’autorité vers un client. Cette spécification ne constitue ni une demande d’intégration de ce module à MCF RP, ni une autorisation de modifier son architecture réseau existante. Ne pas modifier le code, les configurations ou les exports du jeu RP dans le cadre de cette mission.

Dead or Alive Paintball est le premier consommateur prévu du mode hébergement par joueur. Les autres projets choisissent explicitement leur topologie. La disponibilité d’une fonctionnalité dans le moteur n’implique jamais son activation dans un jeu.

Le module réseau est facultatif, désactivé par défaut pour les nouveaux projets. Distinguer l’activation du réseau et l’autorisation d’héberger depuis un client. Le listen server et la découverte LAN doivent être activés explicitement par projet ; un profil serveur dédié exclusif interdit tout hébergement depuis le client. Les projets existants conservent leur configuration et leur architecture sans migration automatique.

« Natif » signifie une API publique stable, une intégration à l'ECS, à l'éditeur et au système de build MCF ; cela n'impose pas de réimplémenter les protocoles réseau ou cryptographiques.

## 2. Audit préalable obligatoire

- [ ] Inspecter Cargo.toml, Cargo.lock, version Rust/Bevy, MSRV, structure des crates et conventions de MCF Engine.
- [ ] Identifier le réseau existant, la sérialisation, les identifiants d'entités, les schedules, les scènes, l'éditeur, le scripting Lua et le build headless.
- [ ] Exécuter les tests existants et cargo check avant modification ; consigner les résultats.
- [ ] Créer docs/network/ADR-001.md avec comparaison des backends, compatibilité, licences, dépendances, limites et choix motivé.
- [ ] Prototyper la coexistence client/serveur dans une application Bevy avant de figer l'architecture.

Ne pas mettre à jour globalement Bevy pour satisfaire une dépendance sans décision explicite. Ne pas dupliquer une infrastructure existante. Les noms ci-dessous sont des contrats proposés, pas des API MCF vérifiées.

## 3. Topologies et disponibilité

| Topologie | Autorité | Découverte | Dépendance externe |
|---|---|---|---|
| Solo | locale | aucune | aucune |
| Listen server LAN | hôte | mDNS/DNS-SD, adresse directe | aucune |
| Listen server Internet direct | hôte | adresse/port partagé | aucune infrastructure MCF ; joignabilité requise |
| Internet assisté | hôte | fournisseur d'invitations/annuaire | fournisseur facultatif |
| Dédié | processus headless | LAN, adresse directe ou fournisseur | aucune infrastructure MCF |

Le listen server est une architecture client-serveur hébergée par un joueur, pas un maillage P2P. Un lobby est un espace de coordination ; ce n'est ni un relais ni nécessairement le processus qui simule la partie.

**Limite fondamentale :** sans annuaire, signalisation, réseau de découverte distribué ou autre service partagé, un navigateur ne peut pas découvrir automatiquement tous les hôtes Internet inconnus. Le LAN est autonome ; la connexion Internet directe dépend de la joignabilité. Un code court résolu à distance nécessite un mécanisme de résolution. Ne jamais promettre une connexion universelle derrière NAT/CGNAT sans infrastructure adaptée.

## 4. Architecture logique

```text
Jeu / UI / Lua (facultatif)
          |
    McfNetworkPlugin (façade)
          |
  SessionManager --- LobbyManager --- DiscoveryProvider
          |
  Replication / Messages / Clock / Permissions
          |
     TransportBackend
          |
  Backend local | Backend réseau | Adaptateurs facultatifs
```

Commencer avec un crate et des modules internes ; extraire des crates si la compilation ou les responsabilités le justifient.

```text
crates/mcf_network/
  Cargo.toml
  src/
    lib.rs             # API publique et prelude
    config.rs
    session/           # lifecycle, rôles, erreurs
    lobby/             # membres, ready, métadonnées
    discovery/         # LAN, direct, providers
    transport/         # interface et adaptateur backend
    protocol/          # version, messages, codecs
    replication/       # registre, mapping, snapshots
    security/          # admission, quotas, permissions
    diagnostics/       # statistiques, logs
    editor/            # feature optionnelle
    scripting/         # feature optionnelle
  examples/
    local_host.rs
    lan_browser.rs
    replicated_cubes.rs
    dedicated.rs
  tests/
  README.md
```

Prévoir une feature distincte `listen_host` pour exclure le code d’hébergement par joueur des builds clients qui ne l’autorisent pas. Features Cargo proposées : `client`, `server`, `lan`, `editor`, `lua`, `provider_steam`, `diagnostics`. Le build headless ne dépend pas du rendu ; le jeu solo ne requiert aucun SDK externe. Un seul backend réseau en V1.

## 5. Choix techniques et références

### Backend recommandé à évaluer : Lightyear

La documentation consultée décrit une bibliothèque réseau Bevy modulaire, avec réplication et mode host-client. La version 0.31.0 documentée cible Bevy 0.20 et Rust 1.97.1 ou ultérieur ; vérifier le couple réellement utilisé par MCF avant sélection. Ne pas copier les API de la dernière version dans un moteur basé sur une version différente.

Évaluer aussi le backend déjà intégré à MCF ; préférer l'existant s'il couvre les exigences. Ne pas empiler deux couches de réplication ou deux systèmes de fiabilité concurrents. Une alternative à investiguer est un transport QUIC éprouvé si la couche de réplication existante est suffisante. Aucun protocole cryptographique maison.

### Découverte LAN

Utiliser mDNS/DNS-SD via une bibliothèque Rust maintenue et compatible avec les plateformes cibles. Référence : RFC 6762 et RFC 6763. Service proposé `_mcf-game._udp.local.` si le transport choisi est UDP. Déclarer le protocole réel. Une annonce ne constitue pas une preuve d'identité.

### Internet facultatif

Prévoir une interface DiscoveryProvider et une interface ConnectionProvider séparées. Steamworks peut offrir des lobbies et des transports assistés pour les jeux distribués dans son écosystème, sous réserve des conditions d'intégration. Un fournisseur indépendant auto-hébergeable peut être développé ultérieurement. ICE/STUN/TURN sont des standards à évaluer pour la connectivité assistée ; STUN seul ne garantit pas la connexion, TURN implique un relais. Aucun de ces services ne doit être requis en LAN. Ne pas supposer que le backend sélectionné implémente ICE.

## 6. API développeur (pseudocode Rust)

Les signatures sont des propositions contractuelles ; adapter aux conventions réelles de Bevy et MCF. Les exemples ne sont pas des snippets compilés.

```rust
app.add_plugins(McfNetworkPlugin::new(NetworkConfig {
    game_id: "studio.example.coop".into(),
    protocol_version: 1,
    max_players: 8,
    ..Default::default()
}));

// Enregistrer uniquement les types explicitement autorisés.
app.register_network_component::<CubeColor>(ReplicationPolicy::OnChange);
app.register_network_component::<NetworkTransform>(ReplicationPolicy::Snapshot);
app.register_network_message::<ChangeColorRequest>(Direction::ClientToServer);
```

Commandes asynchrones typées, traitées dans les schedules du moteur :

```rust
enum NetworkCommand {
    Host(HostOptions),
    Browse(DiscoveryScope),
    StopBrowsing,
    Join(JoinTarget),
    CancelConnection,
    SetReady(bool),
    StartSession,
    LeaveSession,
    CloseSession,
}
```

`HostOptions` : nom du lobby, game_id, capacité, visibilité, port configurable ou automatique, métadonnées bornées, autorisation d'arrivée tardive, accès privé facultatif, mode/scène. `JoinTarget` : adresse directe ou identifiant de lobby résolu par un provider. Aucun secret dans les structures publiques de découverte.

Événements : HostStarted, HostFailed, LobbyFound, LobbyUpdated, LobbyExpired, Connecting, Connected, ConnectionFailed, MemberJoined, MemberLeft, ReadyChanged, SessionStarted, SessionEnded, Disconnected, Reconnected. Ajouter identifiant de requête, session_id et erreur structurée pour corréler les opérations.

Ressources publiques en lecture : NetworkStatus, LocalPlayerId, LobbyView, NetworkStats, SessionInfo. Les systèmes de jeu ne manipulent jamais directement les sockets.

## 7. Cycle de vie

```text
Offline -> Hosting -> Lobby -> Loading -> Running -> Closing -> Offline
Offline -> Browsing -> Connecting -> Lobby/Loading -> Running
                                  -> Failed -> Offline
Running -> Reconnecting -> Running ou Offline
```

Rôles : Offline, Client, ListenHost, DedicatedServer. Les états de session et rôles sont distincts. Une seule session active par contexte V1. Toute transition invalide retourne une erreur explicite.

Héberger : valider options, charger le backend, ouvrir le transport, créer l'autorité locale, connecter le client local, annoncer le lobby si autorisé, émettre HostStarted. Si une étape échoue, rollback et libération des ressources. Fermer : retirer l'annonce, notifier les invités, arrêter la simulation, fermer connexions, libérer tâches et monde réseau. Aucun socket orphelin.

## 8. Listen server et simulation locale

L'hôte a deux rôles : autorité serveur et joueur client. Utiliser le host mode natif du backend lorsqu'il est compatible. Sinon envisager un SubApp/monde serveur séparé et un transport interne. Faire un ADR sur ce choix. Ne jamais appliquer deux fois un système de simulation à une entité partagée.

- Le serveur exécute la simulation à pas fixe configurable (défaut proposé 30 Hz, pas une obligation universelle).
- Le rendu client a sa propre cadence ; aucun rendu requis pour le serveur.
- Le joueur hôte passe par les mêmes validations et permissions que les invités.
- Le transport local peut éviter les sockets pour le solo ; conserver les mêmes contrats métier.
- Les opérations réseau ne bloquent jamais le thread de rendu.
- Définir les sets Receive, Validate, Simulate, Replicate, Present avec ordre explicite adapté à Bevy.
- Limiter le rattrapage des ticks pour éviter une boucle de surcharge ; exposer le retard dans les diagnostics.

## 9. Lobby natif

LobbyDescriptor : lobby_id aléatoire, game_id, protocol_version, build_id, nom, map_id, mode_id, places occupées/max, état, visibilité, accès privé, endpoint ou identifiant provider, métadonnées personnalisées bornées. Ne pas annoncer les membres, les secrets ou l'adresse publique sans nécessité.

LobbyMember : player_id stable dans la session, pseudonyme, ready, rôle, métadonnées validées. Un invité ne peut modifier que ses propres champs autorisés. L'hôte possède les permissions d'administration, démarrage, exclusion et fermeture. Les changements sont répliqués depuis l'autorité.

Options du lobby : public, non listé, privé ; démarrage manuel ou condition personnalisée ; nombre minimal de joueurs ; arrivée tardive ; configuration métier sérialisée validée par le jeu. La capacité inclut l'hôte joueur. Réserver une place atomiquement pendant l'admission ; empêcher les doubles connexions et dépassements.

Démarrage : figer la configuration, annoncer la scène et son hash de contenu, attendre les clients prêts ou appliquer un timeout, publier un tick de départ commun. Le lobby peut survivre à plusieurs manches ; la partie ne doit pas imposer de recréer la session.

## 10. Navigateur de parties et découverte

### LAN (V1)

Démarrer une recherche mDNS sur les interfaces pertinentes ; écouter les ajouts, changements et expirations ; filtrer strictement par game_id et compatibilité. Fusionner les annonces correspondant au même lobby. Respecter TTL et retrait des annonces. L'annonce est mise à jour lors des changements de places/état. Prévoir repli par adresse directe lorsque multicast est bloqué (Wi-Fi invité, VLAN, isolation clients, pare-feu). Tester plusieurs interfaces et IPv4/IPv6 si pris en charge.

### Connexion directe (V1)

Saisie adresse/port ; validation de format, résolution DNS asynchrone si nécessaire ; timeout et annulation. Ne pas ouvrir automatiquement des ports sur le routeur ni désactiver le pare-feu. Expliquer que le LAN ne prouve pas la joignabilité Internet. Afficher une erreur utile si la destination ne répond pas ; ne pas prétendre diagnostiquer un CGNAT à partir d'un simple timeout.

### Internet assisté (V2)

Contrats de provider : publish/update/unpublish, search, resolve, invite ; résultats asynchrones et erreurs normalisées. Un provider de transport distinct peut gérer la signalisation, les connexions assistées et les relais. Gérer l'expiration des invitations et la panne du fournisseur. L'utilisateur choisit explicitement le fournisseur ; aucune requête externe en mode LAN seul. Un fournisseur indisponible ne casse pas le LAN ni le solo.

## 11. Protocole, admission et messages

Handshake versionné : game_id, version protocole, build/manifest de contenu, capacités, identité de session, admission, attribution player_id, synchronisation initiale. Refuser proprement les incompatibilités. Un mot de passe de lobby ne doit jamais circuler en clair ni figurer dans les annonces/logs. Utiliser un mécanisme d'authentification établi fourni par le backend ; pour Internet, exiger un canal authentifié et chiffré avant échange de secrets. Distinguer identité locale de session et compte vérifié externe.

Canaux logiques à adapter au backend :

| Canal | Propriétés | Exemple générique |
|---|---|---|
| Control | fiable, ordonné | admission, lifecycle |
| State | récent prioritaire | snapshots de positions |
| Events | fiable, identifiants idempotents | changement de couleur |
| Bulk | fiable, borné, priorité basse | snapshot initial |

Utiliser un codec versionné compatible avec le backend. Longueurs, tailles, nombres de collections, fréquence et files d'attente bornés. Rejeter NaN/infini et champs invalides. Ne jamais désérialiser des types arbitraires demandés par un client. Ne pas transporter les identifiants ECS bruts comme identifiants réseau.

## 12. Réplication ECS

Registre explicite des composants et messages : identifiant stable du type, direction, version de schéma, politique de réplication, validation, visibilité. Ne pas synchroniser automatiquement tous les composants Reflect.

NetworkEntityId stable dans une session + génération ou epoch ; mapping local bidirectionnel. Spawn initial, mise à jour, despawn, nettoyage au changement de scène. Politique d'autorité serveur par défaut ; ownership ne signifie pas autorité d'écriture arbitraire. Les clients envoient des intentions métier validées par le jeu.

Politiques : OnChange, Snapshot, InitialOnly, Manual. Destinataires : tous, propriétaire, groupe d'intérêt. Les données cosmétiques purement locales restent locales. V1 : réplication simple avec budget ; V2 : intérêt spatial, compression/deltas si les mesures le justifient. Utiliser l'interpolation du backend lorsque disponible ; prédiction/réconciliation facultatives et documentées pour chaque jeu. Ne pas promettre un déterminisme cross-platform sans validation.

Arrivée tardive : capture d'un snapshot à un tick T, transmission bornée par lots, buffer des événements postérieurs, application ordonnée, confirmation de readiness. Si le buffer déborde, reprendre un snapshot. Identifiants et epoch empêchent les événements obsolètes de contaminer une nouvelle session. Les jeux peuvent enregistrer des fournisseurs de snapshot métier (inventaire, couleurs de surfaces, objectifs coopératifs, etc.).

## 13. Déconnexion, reconnexion, migration

Déconnexion volontaire et timeout distincts. Réserver temporairement une place si la politique du jeu le permet. Jeton de reprise opaque, expirant, lié à la session et à l'identité ; invalider les anciens jetons après reprise. Reconnexion = réadmission et resynchronisation, pas confiance dans l'ancien état client.

V1 : lorsque l'hôte ferme ou disparaît, fin de session et retour au menu avec message. Ne pas promettre une migration automatique. V3 facultative : état transférable, élection/validation d'autorité, rotation des identifiants de session, reprise par les clients ; nécessite une étude de confiance, de connectivité et de split-brain. Un hôte est techniquement capable de modifier son serveur : ne pas présenter le listen server comme un environnement compétitif inviolable.

## 14. Éditeur MCF Engine

Ajouter panneau Projet > Réseau : profil désactivé / client-serveur dédié / hébergement par joueur (opt-in), activation, topologies autorisées, capacité, tick rate, backend, découverte LAN, provider facultatif, politique de reconnexion, budget réseau. Sérialiser dans le format de projet existant (exemple RON ci-dessous).

Inspecteur : afficher les composants réplicables enregistrés, politique, direction/autorité et visibilité ; avertir si schéma incompatible ou identifiant dupliqué. Ne pas rendre des composants arbitraires réplicables par simple checkbox sans codec validé.

Panneau Test multijoueur : lancer un hôte et N clients locaux avec ports/identités isolés ; arrêter tous les processus ; sélectionner les logs ; afficher RTT, pertes estimées, débit, tick, entités répliquées, tailles de queues. Simulation de latence/pertes réservée aux builds de test. UI ne fige jamais le moteur.

Fournir des widgets ou scènes réutilisables : HostDialog, ServerBrowser, LobbyView, ConnectionOverlay, DisconnectDialog. Séparer présentation et contrôleur ; les jeux personnalisent librement le style. En V1 une UI de référence suffit.

## 15. Configuration et scripting

```ron
// Exemple indicatif, à adapter à la sérialisation du moteur
(
    enabled: true,
    game_id: "studio.example.coop",
    protocol_version: 1,
    allow_listen_host: true,
    allow_dedicated: true,
    lan_discovery: true,
    internet_provider: None,
    max_players: 8,
    tick_hz: 30,
    reconnect_timeout_seconds: 30,
)
```

L’exemple ci-dessus concerne exclusivement un jeu coopératif optant explicitement pour l’hébergement par joueur. Les valeurs par défaut du moteur sont `enabled: false`, `allow_listen_host: false`, `lan_discovery: false`. Pour un projet configuré en serveur dédié exclusif : `enabled: true`, `allow_listen_host: false`, `allow_dedicated: true`, `lan_discovery: false`. Ce profil est illustratif et ne doit pas être appliqué automatiquement à MCF RP. Refuser les commandes Host lorsque l’hébergement par joueur est interdit, y compris via Lua et l’API Rust ; masquer les contrôles correspondants dans les menus et exclure la feature du build client lorsque possible. La connexion à un serveur dédié reste possible.

Valider la configuration au chargement ; ne pas stocker les secrets dans les assets. Documenter les valeurs par défaut et les incompatibilités.

Lua (V2, si couche existante) : `network.host(options)`, `network.browse(scope)`, `network.join(target)`, `network.leave()`, `network.status()`, `network.on(event, callback)` ; envoi de messages uniquement via registre explicitement exposé. Appliquer permissions, quotas et sandbox du moteur. Aucun accès brut au transport par les mods non approuvés ; scripts de gameplay distants non téléchargés/exécutés automatiquement.

## 16. Sécurité, vie privée et exploitation

- L'hébergement est un choix explicite ; aucune écoute réseau au démarrage en solo. Le périmètre LAN/Internet est clairement indiqué. Le joueur peut arrêter l'hébergement à tout moment.
- Autorité serveur ; contrôle de permission pour chaque commande d'administration ; limites de connexions, messages, bande passante, mémoire et travail par tick.
- Bibliothèques éprouvées pour chiffrement, authentification, aléas et gestion des secrets. Aucune crypto maison, aucun contournement de pare-feu.
- Aucun transfert automatique d'exécutables ou mods. Manifest/hash des contenus ; incompatibilité => refus explicite.
- Pas de télémétrie obligatoire, pas de données personnelles inutiles dans les annonces et logs. Informer qu'une connexion directe expose potentiellement l'adresse IP aux pairs concernés.
- Messages d'erreur utilisables : PortInUse, PermissionDenied, DiscoveryUnavailable, Timeout, LobbyFull, VersionMismatch, ContentMismatch, AccessDenied, HostClosed, ProviderUnavailable.
- Dépendances : vérifier licence et compatibilité de distribution, audit de vulnérabilités, versions verrouillées, procédure de mise à jour.

## 17. Build et déploiement

Le jeu exporté contient le client et les fonctions d'hébergement sélectionnées. Le serveur headless est un export facultatif ; pas besoin de distribuer un deuxième programme aux joueurs pour héberger depuis le menu. Options CLI indicatives : `--dedicated --config <path>` ; le build serveur exclut rendu/audio/UI si possible. Windows prioritaire, Linux serveur ensuite ; autres plateformes après tests. Ports configurables, logs structurés, arrêt propre. Pas de service système ni accès administrateur requis pour le fonctionnement normal.

## 18. Tests et critères mesurables

| Test | Acceptation |
|---|---|
| Module désactivé | aucun service réseau lancé, aucune UI d’hébergement |
| Profil dédié exclusif | commande Host refusée, aucun menu d’hébergement, connexion au serveur dédié fonctionnelle |
| Projets existants | aucune modification de MCF RP ni migration automatique |
| Solo hors ligne | aucune connexion externe ni socket d'écoute |
| Host + invité local | même session, même état de cubes |
| Deux PC LAN | lobby visible, connexion, fermeture et retrait |
| Multicast indisponible | adresse directe utilisable si joignable |
| Deux jeux différents | filtrage game_id, refus handshake croisé |
| Version/contenu différent | erreur explicite sans crash |
| Lobby plein | admission atomique, aucun dépassement |
| Hôte joueur | même validation que les invités, pas de double simulation |
| Arrivée tardive | snapshot puis événements cohérents |
| Doublons/ordre | pas de duplication d'entités ou événements persistants |
| Reconnexion | état restauré ou échec explicite |
| Fermeture/crash hôte | retour menu, ressources libérées |
| Création/fermeture répétée | 50 cycles sans fuite observable de sockets/tâches |
| Réseau dégradé | tester 100 ms RTT et 2 % de pertes simulées, sans crash ni croissance illimitée des queues |
| Messages invalides | rejet, pas de panique ni allocation non bornée |
| Provider absent | LAN et solo opérationnels |
| Dédié | exécutable sans fenêtre, même protocole |

Objectifs de benchmark proposés, non garantis : 2 clients au premier jalon, 8 puis 16 joueurs ; 500 entités simples répliquées pour le scénario de référence ; mesurer p50/p95 de durée du tick, RTT, débit par client, mémoire et coût du rendu. À 30 Hz, budget de tick 33,3 ms ; viser une marge substantielle et reporter le matériel de référence. Ne pas utiliser ces cibles comme garantie pour tous les jeux. Tests unitaires des machines à états, codecs et permissions ; tests d'intégration multi-processus ; CI avec timeouts et ports dynamiques ; test physique LAN Windows obligatoire.

## 19. Roadmap exécutable par l'agent

### P0 — Audit et preuve de concept
- [ ] Inventorier l'existant, choisir backend/version, rédiger ADR.
- [ ] Host et client local avec un état simple répliqué.
- [ ] Vérifier absence de double simulation et compatibilité headless.
- [ ] cargo fmt/check/test, consigner résultats.

### P1 — Sessions et lobbies
- [ ] Façade, rôles, états, commandes et événements.
- [ ] Admission, capacité, ready, démarrage, fermeture.
- [ ] Connexion directe et erreurs typées.
- [ ] Exemple exécutable host + client.

### P2 — LAN et réplication
- [ ] mDNS/DNS-SD et navigateur ; test sur deux machines.
- [ ] Registre de composants/messages, mapping entités, lifecycle.
- [ ] Snapshot initial, arrivée tardive, reconnexion.
- [ ] Tests de dégradation et limites de ressources.

### P3 — Éditeur et exports
- [ ] Panneau réseau et inspecteur.
- [ ] Widgets de référence et lanceur multi-instance.
- [ ] Client exporté et serveur dédié facultatif.
- [ ] Guide développeur et exemple coopératif complet.

### P4 — Validation par un jeu consommateur
- [ ] Intégrer le module sans modification spécifique du noyau réseau.
- [ ] Vérifier l'hébergement par un joueur, le lobby et les états persistants.
- [ ] Consigner les lacunes génériques et les corriger avec tests.

### P5 — Évolutions facultatives
- [ ] Providers Internet/invitations et transport assisté.
- [ ] Scripting Lua, intérêt spatial, optimisations mesurées.
- [ ] Étudier migration d'hôte et sessions persistantes, sans les imposer à V1.

## 20. Livrables et définition de terminé

Code source intégré au workspace, API publique documentée, ADR, configuration de référence, UI de démonstration, exemples compilables, tests automatisés et manuels, résultats de benchmarks, guide d'intégration à un nouveau jeu, guide utilisateur d'hébergement LAN/direct, CHANGELOG et liste des limitations.

V1 terminée seulement si un développeur peut activer le module dans un nouveau projet, enregistrer un composant métier, héberger une session depuis le jeu, la voir depuis un deuxième PC LAN, la rejoindre, synchroniser l'état et quitter proprement sans service MCF. Les fonctionnalités Internet assistées ne bloquent pas V1 mais ne doivent pas être présentées comme implémentées.

## 21. Références vérifiées et liens pour l'agent

- Lightyear : https://docs.rs/crate/lightyear/latest — version et compatibilité à vérifier contre le moteur.
- Lightyear, intégration Bevy : https://cbournhonesque.github.io/lightyear/book/concepts/bevy_integration/title.html
- Dépôt Lightyear : https://github.com/cBournhonesque/lightyear
- mDNS : https://www.rfc-editor.org/info/rfc6762/
- DNS-SD : https://www.rfc-editor.org/info/rfc6763/
- Confidentialité et sécurité DNS-SD : https://www.rfc-editor.org/rfc/rfc8882.html
- ICE : https://www.rfc-editor.org/info/rfc8445/
- TURN : https://www.rfc-editor.org/rfc/rfc8656.html
- Steamworks lobbies : https://partner.steamgames.com/doc/features/multiplayer/matchmaking
- Steamworks networking : https://partner.steamgames.com/doc/features/multiplayer/networking
- Steamworks sockets : https://partner.steamgames.com/doc/api/ISteamNetworkingSockets

## 22. Instruction finale à Claude Code

Commence par P0. Ne crée pas toutes les abstractions avant d'avoir validé une session host-client minimale. Fais des commits cohérents, garde le moteur compilable, documente les décisions et n'annonce aucun test non exécuté. Respecte impérativement la section 1.1 : ne touche pas à MCF RP ; serveur dédié exclusif pour ce jeu. Préserve la compatibilité des projets existants et l'indépendance vis-à-vis de tout service MCF. Les noms, paramètres et exemples de cette spécification sont des propositions : l'architecture réelle du dépôt prévaut lorsque ses contraintes sont documentées.

