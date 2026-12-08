# ADR-0002 — Backend réseau de MCF Network (P0)

- **Statut :** proposé (prototype P0 fait ; pas accepté tant que la comparaison du test B n'est pas faite)
- **Date :** 2026-12-01
- **Décideurs :** Aroun (à valider)
- **Remplace / est remplacé par :** aucune

La spec `docs/MCF_Network_Specification_v0.2.md` demande un `docs/network/ADR-001.md` ; la convention du dépôt
(`docs/adr/`, numérotation continue) prévaut, d'où ce fichier.

## Audit préalable (spec §2)

Constaté dans le dépôt le 2026-12-01 (branche `reseau/p0`, partie de `fb46cc8fe`) :

| Point | Constat |
|---|---|
| Versions | Bevy 0.20.1 (fork, dépendance par chemin), Rust 1.99.1 installé, MSRV du workspace 1.97.1, édition 2024 |
| Structure | Workspace séparé `mcf/` (`crates/*`), `[patch.crates-io]` qui redirige les sous-crates Bevy vers le fork : une crate tierce qui dépend de `bevy_ecs` 0.20 utilise donc **notre** ECS |
| Réseau existant | **Aucun.** `mcf_server` = boucle headless à `MCF_TICK_RATE` (30 par défaut) sans socket ; `mcf_client` = squelette |
| Sérialisation | `serde` + `serde_json` (formats de carte / scène) ; rien pour le réseau |
| Identifiants | Identifiants stables de carte dans `mcf_core` ; aucun identifiant d'entité réseau |
| Scripting | **Pas de Lua.** Le langage `.mcf` / `.uimcf` est garé (phase 8) : la partie « Lua » de la spec est sans objet pour l'instant |
| Headless | `mcf_server` : `MinimalPlugins` + `LogPlugin`, sans rendu ni fenêtre |
| Règles | Garde-fou dépendances (`docs/GARDE_FOU_DEPENDANCES_ET_FORMATS.md`), `cargo deny` (`mcf/deny.toml`), registre `docs/DEPENDANCES_ETUDIEES.md` (Lightyear et Replicon + Renet : « à prototyper », comparaison obligatoire au test B) |
| Tests avant modification | `cargo test --workspace -j 6` : 47 suites, **374 réussis, 0 échec, 1 ignoré**, 6 min 35 s (arbre de travail avec les modifications non commitées en cours d'`mcf_godot` / `mcf_scene`) |

## Frontière impérative (spec v0.2, §1.1)

**MCF RP fonctionne exclusivement sur serveur dédié.** Ce module ne le concerne pas : ni `mcf_client` ni
`mcf_server` ne sont modifiés, aucun binaire du jeu ne dépend de `mcf_network`. Le module est désactivé par
défaut (`ConfigReseau::default()`), l'hébergement par un joueur est un opt-in séparé, et son code n'existe que
dans les builds compilés avec la feature `listen_host`. Le profil « serveur dédié exclusif » refuse
l'hébergement et garde la connexion à un serveur dédié.

## Contexte et problème

Il faut un module réseau générique et facultatif (hôte joueur, invité, serveur dédié, LAN, connexion directe)
sans service MCF obligatoire. P0 doit valider une session hôte + invité minimale avant toute abstraction.

## Alternatives étudiées

| Alternative | Compatibilité Bevy/Rust | Licence / maintenance | Résultat du prototype | Avantages | Risques / coût |
|---|---|---|---|---|---|
| **Lightyear 0.31.0** | Cible Bevy 0.20, MSRV 1.97.1 ; dépend de `bevy_app` / `bevy_ecs` 0.20 sans défauts → redirigés vers le fork | MIT OR Apache-2.0 ; release 0.31.0, dépôt actif | voir « Résultats » | Mode hôte natif (client local dans le monde du serveur), réplication (via `bevy_replicon` 0.45), canaux fiables / non fiables, netcode.io (connexion authentifiée et chiffrée), transports UDP / crossbeam / WebTransport / Steam, prédiction et interpolation disponibles | Grosse surface (beaucoup de sous-crates) ; API qui change à chaque version ; netcode suppose un émetteur de jetons de connexion (voir points ouverts) |
| bevy_replicon + bevy_replicon_renet | Versions Bevy 0.20 existantes (vérifié 2026-11-18 dans `bancs-essai.md`) | MIT OR Apache-2.0 | non prototypé en P0 | Plus petit, réplication éprouvée (c'est le cœur de réplication de lightyear lui-même) | Pas de mode hôte clé en main (à bâtir), pas d'auth / chiffrement fournis par renet sans `renet_netcode` à brancher, prédiction à écrire |
| Transport QUIC (quinn) + réplication maison | quinn indépendant de Bevy | MIT OR Apache-2.0 | non prototypé | Chiffrement TLS 1.3 éprouvé | Réplication, mode hôte, canaux à réécrire : contraire à « ne pas réimplémenter » |
| Réseau existant de MCF | — | — | — | — | N'existe pas |

## Critères de décision

- Compatibilité exacte avec Bevy 0.20.1 du fork et Rust ≥ 1.97.1, sans mise à jour de Bevy.
- Licence compatible avec un binaire propriétaire ; `cargo deny` vert.
- Mode hôte sans double simulation, serveur dédié sans rendu, même protocole.
- Aucune cryptographie maison ; connexion authentifiée et chiffrée disponible.
- Un seul système de réplication / fiabilité.

## Décision (proposée)

Prototyper MCF Network sur **Lightyear 0.31.0** (version épinglée `=0.31.0`), fonctionnalités limitées à
`std, client, server, replication, netcode, udp, crossbeam`. Lightyear apporte déjà `bevy_replicon` : on
n'empile pas une seconde couche de réplication.

La décision n'est **pas acceptée** : la comparaison avec Replicon + Renet du test B (`mcf/docs/bancs-essai.md`,
32 → 256 bots, réseau dégradé) reste obligatoire avant toute intégration de production. Le prototype P0 vit
dans `mcf/crates/mcf_network` et n'est utilisé par aucun binaire du jeu.

Mode hôte : celui de lightyear (entité `Client` + `LinkOf` vers le serveur de la même `App`), plutôt qu'un
`SubApp` serveur séparé : un seul monde, aucune copie locale des entités répliquées chez l'hôte.

## Résultats du prototype (2026-12-01, Ryzen 7 3700X, 16 Go, Windows 10, Rust 1.99.1, `-j 6`)

**Compatibilité.** Premier essai : échec de compilation de `lightyear_replication` (`ServerState:
FreelyMutableState` non satisfait…) : `bevy_replicon` tirait une **seconde copie** de `bevy_state`,
`bevy_tasks`, `bevy_ptr`, etc. depuis crates.io. Corrigé en ajoutant 12 sous-crates au `[patch.crates-io]` de
`mcf/Cargo.toml` (`bevy_curve`, `bevy_diagnostic`, `bevy_input_focus`, `bevy_macro_utils`, `bevy_ptr`,
`bevy_sprite`, `bevy_state`, `bevy_state_macros`, `bevy_tasks`, `bevy_text`, `bevy_ui`, `bevy_ui_widgets`).
Aucune modification de Bevy. Ensuite, `StatesPlugin` est requis (ajouté par nos fonctions s'il manque).

**Tests** (`cargo test -p mcf_network`) : 10 réussis, 0 échec, 5 exécutions consécutives identiques
(2,47–2,49 s pour les tests d'intégration, temps piloté à la main + transport crossbeam en mémoire, 60 Hz) :

| Test | Vérifie |
|---|---|
| `hote_et_invite_partagent_le_meme_etat` | connexion netcode hôte + invité ; 4 cubes identiques des deux côtés ; demande de l'invité puis du joueur hôte appliquées et répliquées ; demandes invalides de l'un et de l'autre rejetées (bilan 2 acceptées / 2 rejetées) |
| `pas_de_double_simulation_chez_l_hote` | un seul exemplaire de chaque cube chez l'hôte ; ticks simulés par cube = ticks du serveur sur 30 images ; aucune simulation côté invité |
| `serveur_dedie_meme_protocole` | même protocole sans client local |
| `protocole_different_refuse` | `protocol_id` différent : pas de connexion, aucun état transmis |
| `profil_dedie_exclusif_refuse_l_hebergement` | `HebergementInterdit`, rien d'installé ; connexion invitée possible |
| `module_desactive_par_defaut_n_installe_rien` | `ReseauDesactive` pour les trois rôles |
| 4 tests unitaires de `config` | défauts, profil dédié, LAN sans hébergement, bornes |

**Features** : `cargo check -p mcf_network` sans feature, `client`, `server`, `listen_host` : vert, sans
avertissement ; `clippy --all-targets -D warnings` vert ; `cargo fmt --check` vert.

**Headless** : `cargo tree -p mcf_network --features listen_host -e normal` ne contient ni `wgpu`, ni `winit`,
ni `bevy_render`, ni `bevy_ui`, ni `bevy_text` (0 occurrence).

**Workspace** : `cargo check --workspace --all-targets` vert après l'ajout (1 min 14 s).

**cargo deny** : nouvelle alerte `RUSTSEC-2026-0543` (`chrono` non maintenu, via `lightyear_core`), avis de
maintenance sans faille connue : exception commentée dans `mcf/deny.toml`. Restent deux erreurs **antérieures**
à ce travail, venant de l'éditeur (`epaint_default_fonts` : licences OFL-1.1 / Ubuntu-font-1.0 ; `paste` non
maintenu via `egui_dock`) : non traitées ici. Doublons de versions (avertissements) en plus : `rand`,
`getrandom`, `chacha20`…

**Non mesuré en P0** : vraie connexion UDP entre deux PC, réseau dégradé, charge (500 entités, 8–16 joueurs),
débit, mémoire. Rien de cela n'est annoncé.

## Conséquences

- Nouvelle crate `mcf/crates/mcf_network` (sans rendu) ; dépendance `lightyear` et ses sous-crates ;
  12 redirections de sous-crates Bevy de plus dans `[patch.crates-io]` (à maintenir à chaque synchro Bevy).
- Dépendance transitive non maintenue : `chrono` (exception deny à réévaluer).
- Aucun format persistant modifié.
- Sécurité : seuls les types enregistrés circulent ; identifiants réseau propres (`IdCube`), jamais `Entity` ;
  les clients envoient des demandes validées par l'autorité ; quota de demandes par lien et par image.

### Points ouverts (P1 et au-delà)

1. **Jetons de connexion netcode.** Serveur dédié : **fait (E-25, 2026-12-08)**, spec
   `mcf/docs/reseau-jetons-connexion.md` : jetons émis côté serveur (`EmetteurJetons`), client sans clé,
   registre anti-rejeu, `insecure_dev` refusé hors profil de développement. Pour un hôte joueur sans backend, il faut un mécanisme établi pour remettre un
   jeton au client (p. ex. canal TLS / QUIC éprouvé, ou WebTransport avec empreinte de certificat), à trancher
   dans une ADR dédiée avant tout mot de passe de lobby.
2. **Bornes mémoire** des files de messages de lightyear face à un client hostile : à mesurer (test « messages
   invalides » de la spec §18) ; le quota P0 limite le travail, pas encore la mémoire.
3. **Admission atomique / capacité** : `NetcodeConfig::max_clients` et `connection_request_handler` existent,
   à brancher sur le lobby en P1.
4. **Découverte LAN** (mDNS / DNS-SD) : crate à choisir en P2 (garde-fou dépendances).
