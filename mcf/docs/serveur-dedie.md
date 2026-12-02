# Serveur dédié MCF RP : contrat d'exploitation et d'administration

> **Statut : PROPOSITION** (2026-12-02). Rédigée par la session de MCF Server Manager (appli d'administration des
> serveurs, `I:\Aa_MCF_Studio\MCF RP\AppServerManager`) avec l'accord de principe de la session moteur. Rien n'est
> codé : `mcf/crates/mcf_server` n'est encore qu'un squelette (boucle à `MCF_TICK_RATE`). Cette spec doit entrer
> dans la phase 6 de la ROADMAP. Aroun peut revenir sur chaque décision.
>
> Elle fixe **l'interface entre le serveur et ce qui l'exploite** (déploiement, santé, console, données
> d'administration), pas le gameplay ni le réseau de jeu.
>
> L'ancien jeu Godot est abandonné (décision d'Aroun, 2026-12-02) : ce contrat ne cherche aucune compatibilité
> avec lui. Le serveur Godot sert seulement de référence pour la liste des fonctions d'administration.

## 1. Vue d'ensemble

```
PC (MCF Server Manager) ── SSH (clé de chacun, identité du VPS vérifiée) ──► VPS
   │                                                                          │
   ├─ tunnel SSH ─► 127.0.0.1:<port admin de l'instance> ─► conteneur mcf_server (HTTP /healthz, /v1/…)
   ├─ commandes : scripts root à arguments fixes (déploiement, arrêt, journaux), jamais docker en direct
   └─ client Windows ─► /srv/mcf-maj (fiche signée minisign sur le PC) ─► launcher des joueurs

VPS : une instance = un conteneur mcf_server + sa base PostgreSQL + son volume de contenu (lecture seule)
       instances « stable » (joueurs) et « test », isolées (voir § 8)
```

## 2. Construction et livraison

| Élément | Décision |
|---|---|
| Binaire serveur | `cargo build --release -p mcf_server --target x86_64-unknown-linux-gnu` |
| Livraison | **image Docker** (utilisateur non root, aucune autre donnée que le binaire et ses bibliothèques) |
| Carte, collision | **pas dans l'image** : « paquet de contenu » versionné à part (il change plus souvent que le binaire), monté en **lecture seule** ; `manifest.json` (version, `build_id` compatibles, sha256 de chaque fichier) vérifié par le serveur au démarrage |
| Client | `-p mcf_client`, .exe Windows + dossier d'assets ; liste exacte des fichiers fixée avec le premier vrai client (pas avant la phase 6). Publication au launcher inchangée : fiche signée minisign, fichiers rangés par sha256 |
| Où se fait le build | **CI**, conformément aux règles du studio (pas de procédure manuelle comme mode principal) : build, tests, `cargo deny`, image poussée dans un registre privé, désignée par son **digest** (`sha256:…`), jamais par une étiquette mobile |
| Déploiement | MCF Server Manager choisit un digest (et un paquet de contenu), le VPS le télécharge puis vérifie le digest et la signature de l'image. Registre : **GHCR privé**, image signée par la CI avec **cosign** (décision du 2026-12-02) |

### Version

`mcf_server --version` écrit **une ligne JSON** puis sort avec le code 0 :

```json
{"moteur":"0.20.1-mcf","build_id":"<commit court>+<date>","protocole":12,"schema":7}
```

- `protocole` : constante du crate réseau. Un client d'un autre protocole est refusé à la connexion.
- `schema` : version du schéma de base attendue (§ 7).
- Les mêmes champs apparaissent dans `/healthz`.

## 3. Lancement et configuration

Pas d'argument de configuration : tout passe par **variables d'environnement**, les secrets par **fichiers**.

| Variable | Rôle |
|---|---|
| `MCF_INSTANCE` | nom de l'instance (`stable`, `test`), écrit dans chaque ligne de journal |
| `MCF_SERVER_NAME`, `MCF_MAX_PLAYERS` | nom affiché, places |
| `MCF_GAME_ADDR` | écoute du jeu (ex. `0.0.0.0:7777`), seul port public |
| `MCF_ADMIN_ADDR` | écoute HTTP d'administration et de santé (ex. `0.0.0.0:8080` **dans** le conteneur, publié sur l'hôte en `127.0.0.1:<port>` seulement, § 8) |
| `MCF_CONTENT_DIR` | paquet de contenu monté en lecture seule |
| `MCF_DATABASE_URL_FILE` | fichier contenant l'URL PostgreSQL (rôle d'exécution, § 7) |
| `MCF_TICK_RATE` | ticks par seconde (existant) |
| `MCF_RESTART_ANNOUNCE` | facultatif : compte à rebours par défaut d'un redémarrage |

Une valeur invalide fait **refuser le démarrage** (journal `fatal`, code ≠ 0), jamais une valeur par défaut
silencieuse. Aucun secret dans les arguments, l'environnement en clair du conteneur ou les journaux.

### Codes de sortie

| Code | Sens | Conduite du superviseur |
|---|---|---|
| 0 | arrêt propre (SIGTERM ou commande `stop`), tout est sauvegardé | ne pas relancer |
| 75 | redémarrage demandé (commande `restart`), tout est sauvegardé | relancer |
| 78 | configuration invalide ou schéma de base pas à jour | ne pas relancer en boucle ; alerte |
| autre ≠ 0 | plantage | relancer, au plus 5 fois en 5 minutes, puis alerte |

### Arrêt

**SIGTERM** → arrêt des connexions, sauvegarde de toutes les parties, sortie 0. Délai d'arrêt accordé par le
superviseur : 45 s (à ajuster selon le temps de sauvegarde mesuré). Pas besoin de passer par la console pour
arrêter.

## 4. Santé

`GET /healthz` sur l'écouteur d'administration, **sans authentification** (joignable seulement depuis le VPS, § 8).
Il ne renvoie que l'état et la version, rien sur les joueurs :

```json
{"etat":"pret","instance":"stable","moteur":"0.20.1-mcf","build_id":"…","protocole":12,"schema":7,
 "contenu":"2026-12-01.3","depuis_s":5231}
```

- `etat` : `demarrage` (carte ou base en cours de chargement), `pret` (accepte des joueurs), `arret` (sauvegarde
  avant sortie). Code HTTP 200 si `pret`, 503 sinon.
- Le déploiement attend `pret` (délai à fixer d'après le temps de chargement mesuré), ce qui remplace la ligne de
  journal « démarré sur le port N » du serveur Godot.

## 5. Journaux

JSON sur stdout, **une ligne par événement** :

```json
{"ts":"2026-12-02T20:15:03.120Z","niveau":"info","instance":"stable","cible":"mcf_server::admin","message":"…"}
```

- Niveaux : `trace`, `debug`, `info`, `warn`, `error`, `fatal`. Une erreur fatale = ligne `fatal` puis sortie ≠ 0.
- Jamais dans les journaux : jetons, URL de base, mots de passe, adresses e-mail. Les adresses IP des joueurs
  seulement là où c'est nécessaire (anti-abus), jamais dans les réponses aux modérateurs.
- Rotation et conservation gérées par le VPS (pilote de journaux Docker), lues par l'appli via un script à
  arguments fixes.

## 6. Console d'administration

### Transport et authentification

- **HTTP JSON** sur `MCF_ADMIN_ADDR`, préfixe `/v1/`. Toute route autre que `/healthz` exige
  `Authorization: Bearer <jeton>`.
- **Un jeton par personne**, et pas un jeton commun : 256 bits aléatoires. Le serveur ne garde que
  l'**empreinte SHA-256** du jeton (table `operateurs`), la compare à temps constant, et en déduit **le nom de
  l'opérateur et son rôle**. Le champ `operator` envoyé par l'appli n'est pas cru : s'il est présent et diffère
  du nom attaché au jeton, la requête est refusée (403). Ainsi un modérateur ne peut pas signer une action au nom
  d'un autre.
- Révocation : suppression ou désactivation de la ligne `operateurs` (effet immédiat, pas de cache).
- Limitation : derrière le tunnel SSH toutes les requêtes ont la même origine (127.0.0.1 ou la passerelle Docker) :
  la limite est donc **globale** (20 échecs par minute, puis 429 pendant 5 minutes pour tout jeton inconnu) et
  **par opérateur** pour les commandes (ex. 30 par minute). Corps limités
  (64 Kio), délais de lecture courts.
- La 2FA des personnes reste côté accès au VPS : une clé SSH avec phrase de passe n'est **pas** une 2FA (règle du
  studio : 2FA pour tout accès admin). Proposition : clés SSH matérielles FIDO2 (`sk-ssh-ed25519`, présence
  physique exigée) pour les rôles admin. Le serveur ne voit que le jeton.
- Création du premier jeton administrateur : commande `mcf_server operateur ajouter <nom> --role admin` lancée
  sur le VPS (affiche le jeton **une seule fois**, à ranger par l'appli dans le coffre du système de la personne).

### Format

Requête : `POST /v1/<commande>` avec un objet JSON d'arguments. Réponse :

```json
{"ok":true,"message":"texte lisible pour l'opérateur","data":{…}}
```

Erreurs : 400 (arguments), 401 (jeton), 403 (rôle insuffisant), 404 (joueur introuvable), 409 (état
incompatible, ex. redémarrage déjà programmé), 429, 503 (serveur pas prêt). `ok:false` et `message` toujours
remplis.

### Commandes

| Commande | Arguments | admin | moderation | Effet |
|---|---|:-:|:-:|---|
| `status` | — | ✔ | ✔ | joueurs connectés / places, uptime, version, redémarrage programmé éventuel, ticks/s mesurés |
| `players` | — | ✔ | ✔ | liste : identifiant de compte, pseudo, personnage, argent liquide et banque, métier, ping, durée de connexion |
| `announce` | `message` | ✔ | ✔ | message à tout le serveur |
| `message` | `joueur`, `message` | ✔ | ✔ | message privé |
| `kick` | `joueur`, `motif` | ✔ | ✔ | expulsion |
| `ban` | `compte`, `motif`, `duree_s` (absent = définitif) | ✔ | ✔ | ban par **compte** rp.mcfstudio.fr (pas par pseudo), connecté ou non |
| `unban` | `compte` | ✔ | ✔ | lève un ban |
| `bans` | — | ✔ | ✔ | liste des bans actifs (compte, pseudo connu, motif, auteur, fin) |
| `money` | `joueur`, `compte_argent` (`liquide`/`banque`), `delta`, `confirmer` | ✔ | ✔ | crédit / débit (remboursements). Le palier du jeu (1 000 000 par transfert entre joueurs) **ne s'applique pas** à la console : un remboursement de 40 M se fait en une opération. Au-delà de 1 000 000, `confirmer: true` est exigé (garde-fou contre une faute de frappe) |
| `save_all` | — | ✔ | ✔ | sauvegarde immédiate de toutes les parties |
| `restart` | `delai_s`, `motif` | ✔ | ✔ | compte à rebours annoncé en jeu, sauvegarde, sortie 75 |
| `cancel_restart` | — | ✔ | ✔ | annule le redémarrage programmé |
| `stop` | `delai_s` | ✔ | ✘ | annonce, sauvegarde, sortie 0 (arrêt définitif) |
| `admins` | — | ✔ | ✘ | rôles en jeu (admins du jeu, distincts des opérateurs de la console) |
| `admins_set` | `compte`, `role` | ✔ | ✘ | modifie un rôle en jeu |
| `operateurs` | — | ✔ | ✘ | liste des opérateurs de la console (nom, rôle, actif, dernière utilisation), jamais les jetons |

Les modérateurs ne voient ni adresses IP, ni e-mails, ni journaux du serveur, ni sauvegardes.

### Audit

Chaque appel authentifié (réussi ou refusé pour rôle insuffisant) est écrit **en base** (`audit_admin` :
horodatage, opérateur, rôle, commande, arguments, résultat) **avant** la réponse, et une ligne `info` est écrite
dans le journal. Table en ajout seul pour le rôle d'exécution (pas d'`UPDATE` ni de `DELETE`). Consultation par
une commande `audit` (admin) à ajouter si besoin.

## 7. Données

- PostgreSQL : **bans, rôles en jeu, opérateurs de la console, audit**, ainsi que la persistance du jeu (personnages,
  inventaires, biens) prévue en phase 6.
- **Migrations versionnées** (fichiers numérotés dans le dépôt), appliquées par une commande séparée
  `mcf_server migrate`, lancée par le déploiement **avant** la bascule et **après** une sauvegarde de la base.
  Le serveur vérifie la version du schéma au démarrage et refuse de démarrer si elle diffère (code 78).
- Deux rôles PostgreSQL par instance : `mcf_<instance>_migrate` (DDL, utilisé seulement par `migrate`) et
  `mcf_<instance>_app` (lecture / écriture des tables, ajout seul sur l'audit, aucun DDL).
- Migrations **en avant seulement**. Revenir à une version précédente du serveur après une migration = restaurer
  la sauvegarde faite avant le déploiement (les données écrites depuis sont perdues) : l'appli l'affiche
  clairement avant de le proposer.
- Sauvegardes : `pg_dump` avant chaque déploiement et chaque nuit, gardées 30 jours, **restauration testée**
  régulièrement (restauration automatique dans une base jetable + `mcf_server migrate --verifier`).
- **Chiffrement** (décision d'Aroun, 2026-12-02 : « si on se fait voler la base, rien ne doit être exploitable ») :
  - au repos : volume chiffré (LUKS) pour la base et les sauvegardes, sauvegardes chiffrées avant de quitter le VPS,
    copie hors du VPS ;
  - **en plus, dans l'application** : toute donnée personnelle ou sensible est chiffrée colonne par colonne par le
    serveur avant d'entrer en base (AES-256-GCM ou XChaCha20-Poly1305, crate auditée, `cargo deny`) : pseudos et
    noms des personnages liés à un compte, e-mails, identifiants de compte, IP, motifs de ban, messages privés,
    arguments de l'audit. Une copie volée de la base (ou un `pg_dump`) ne révèle rien sans la clé ;
  - recherche sur une donnée chiffrée (ban par compte, joueur par pseudo) : **index aveugle** (HMAC-SHA-256 avec
    une clé distincte), jamais le clair ;
  - clés **hors de la base et hors de l'image** : gestionnaire de secrets (fichier monté depuis le coffre de l'hôte,
    puis KMS si l'hébergement le permet), une clé par instance, rotation prévue (version de clé stockée avec chaque
    valeur chiffrée) ;
  - non chiffré (aucune valeur sans le lien au joueur) : inventaires, positions, biens, états de jeu, rattachés à
    un identifiant interne opaque.
- Données de l'ancien jeu Godot : **départ de zéro** (décision d'Aroun, 2026-12-02). Le prototype était en low
  poly, le nouveau jeu est en mid poly : ni personnages, ni véhicules, ni parties ne sont repris ; seuls quelques
  assets de décor pourront l'être s'ils atteignent le niveau mid poly.

## 8. Isolation entre instances

| Ressource | Isolation |
|---|---|
| Processus | un conteneur par instance, utilisateur non root, système de fichiers en lecture seule, `cap_drop: ALL`, `no-new-privileges`, limites mémoire / processus |
| Réseau | un réseau Docker par instance (serveur + sa base) ; la base n'est **jamais** publiée sur l'hôte ; l'écouteur d'administration est publié en `127.0.0.1:<port>` uniquement (attention : un port Docker publié sans adresse contourne ufw) ; seul le port de jeu est public |
| Base | une base et deux rôles par instance ; le rôle de `test` n'a aucun droit sur la base `stable` |
| Jetons | opérateurs déclarés par instance : un jeton de `test` est refusé par `stable` |
| Contenu | volume en lecture seule par instance (le serveur de test peut tourner sur un autre paquet de contenu) |
| Sauvegardes | rangées par instance, lisibles par l'appli seulement via un script à arguments fixes |

## 9. Exploitation sur le VPS (côté MCF Server Manager)

- L'utilisateur `mcf` **n'est pas dans le groupe `docker`** (ce groupe équivaut à root). Il lance des scripts
  root à arguments fixes et validés via `sudo` limité, comme aujourd'hui : `mcf-deploy <instance> <digest>
  <contenu>`, `mcf-ctl <instance> start|stop|restart|logs|status`, `mcf-backup <instance>`.
- **Déploiement** (détaché, verrou par instance, ligne finale `RESULT ok|rollback|fail …`) :
  1. téléchargement de l'image par digest, vérification de la signature et du paquet de contenu (sha256) ;
  2. **essai à blanc** : base jetable créée, `migrate`, serveur démarré sur un port libre, `/healthz` doit passer
     à `pret` dans le délai, puis tout est détruit ;
  3. sauvegarde de la base de l'instance ;
  4. annonce et arrêt du serveur en service (SIGTERM, sauvegarde des parties) ;
  5. `mcf_server migrate` sur la vraie base ;
  6. démarrage de la nouvelle image, attente de `pret` ;
  7. échec à l'étape 5 ou 6 → restauration de la base sauvegardée à l'étape 3, redémarrage de l'image précédente,
     `RESULT rollback`.
- Le client n'est publié aux launchers qu'après `RESULT ok` (mécanisme actuel conservé).
- **Accès modération** : la clé SSH du modérateur reste bridée (`restrict,command=`) sur un relais qui n'accepte
  que les commandes du rôle `moderation`, ajoute le jeton **personnel** du modérateur (rangé sur le VPS, jamais
  sur son PC) et transmet la requête. Le serveur revérifie le rôle : deux barrières indépendantes.

## 10. Modèle de permissions (qui voit quoi)

| Qui | Voit / peut | Ne peut pas |
|---|---|---|
| Aroun, Joaquine (rôle `admin`) | toutes les commandes du § 6, déploiement, journaux, sauvegardes, audit | rien de plus côté serveur : pas d'accès aux mots de passe des comptes (gérés par rp.mcfstudio.fr) |
| Modérateur (rôle `moderation`) | `status`, `players` (sans IP ni e-mail), messages, kick, ban / unban, argent, sauvegarde, redémarrage | arrêt définitif, rôles, opérateurs, journaux, sauvegardes, déploiement, autre instance |
| `mcf` (VPS) | scripts à arguments fixes | Docker en direct, root, base `stable` depuis le conteneur `test` |
| CI | pousser une image signée dans le registre | se connecter au VPS ou aux bases |
| Joueurs | port de jeu seulement | écouteur d'administration (non publié), base |

## 11. Menaces et mesures

| Menace | Mesure |
|---|---|
| Console d'administration atteinte depuis Internet | publiée sur 127.0.0.1 de l'hôte seulement, accès par tunnel SSH ; vérifié par un test de déploiement (connexion depuis l'extérieur refusée) |
| Autre programme du VPS parlant à la console | jeton personnel de 256 bits, empreinte seule en base, comparaison à temps constant, limitation des échecs |
| Modérateur qui dépasse son rôle ou usurpe un nom | rôle et nom déduits du jeton côté serveur ; relais SSH limité ; refus journalisés dans l'audit |
| Jeton volé | jeton jamais écrit sur disque côté PC (coffre du système), révocable immédiatement en base, propre à une instance |
| Image modifiée (registre ou transit) | déploiement par digest et vérification de la signature de la CI sur le VPS |
| Contenu de carte modifié | manifeste sha256 vérifié au démarrage, volume en lecture seule |
| Évasion du conteneur ou serveur compromis | non root, rootfs en lecture seule, capacités retirées, réseau isolé, base limitée à son rôle (pas de DDL) |
| Fuite par les journaux | aucun secret ni e-mail dans les journaux ; IP seulement là où c'est nécessaire |
| Version qui ne démarre pas | essai à blanc avant d'arrêter le serveur, attente de `pret`, retour arrière automatique avec restauration de la base |
| Migration qui casse les données | sauvegarde avant migration, migrations testées en CI sur une copie anonymisée, restauration testée |
| Parties perdues à l'arrêt | SIGTERM = sauvegarde complète ; délai d'arrêt mesuré ; sauvegarde périodique |
| Boucle de plantages | relance limitée (5 en 5 min) puis alerte ; code 78 jamais relancé en boucle |
| Abus de la console (argent) | confirmation au-delà de 1 000 000, audit en ajout seul consultable par les admins, droits fins de la modération réglés par Joaquine |
| Client publié alors que le serveur n'a pas suivi | fiche du launcher mise en service seulement après `RESULT ok` |

## 12. Décisions et points ouverts

Décisions d'Aroun (2026-12-02) :

1. Ancien jeu Godot : **rien n'est repris** (low poly refusé ; voir § 7).
2. Registre : GHCR privé + signature cosign.
3. Chiffrement : tout ce qui est sensible ou personnel, y compris pseudos et e-mails (§ 7).
4. Argent : palier de 1 000 000 par transfert entre joueurs ; la console (admin et modération) peut le dépasser
   en une opération ; la modération fait les remboursements.
5. **Droits de la modération et panel d'administration : Joaquine** (attribution fine des droits, panel). Le
   serveur fournit les deux rôles de base et la vérification côté serveur ; le découpage fin est à intégrer avec
   Joaquine.
6. 2FA : rp.mcfstudio.fr a déjà la 2FA (téléphone ou e-mail). Pour la couvrir aussi sur la console, l'opérateur
   s'identifie dans MCF Server Manager avec son compte du site (2FA comprise), qui délivre un jeton de console
   **court** (heures, pas mois) au lieu d'un jeton permanent ; l'accès SSH au VPS reste à clé. À détailler avec la
   session MCF Server Manager.

Points ouverts :

- Délais (chargement jusqu'à `pret`, arrêt) : à mesurer dès que le serveur charge une vraie carte.
- Transport du jeu (UDP / WebTransport selon le test B) : seul le port de jeu public en dépend.
