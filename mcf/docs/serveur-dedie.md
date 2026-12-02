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
- **Jeton de console court et personnel**, délivré par rp.mcfstudio.fr après connexion **avec 2FA** (détail
  ci-dessous). Le serveur ne garde aucun jeton : il vérifie la signature et en déduit le **compte** de l'opérateur,
  puis lit **son rôle dans sa propre table** `operateurs` (compte du site → nom affiché, rôle, actif). Le champ
  `operator` envoyé par l'appli n'est pas cru : s'il est présent et diffère du nom attaché au compte, la requête est
  refusée (403). Ainsi un modérateur ne peut pas signer une action au nom d'un autre.
- Révocation : désactivation de la ligne `operateurs` (effet immédiat, pas de cache) ; révocation d'une session
  précise par son `jti` (§ 6.1).
- Limitation : derrière le tunnel SSH toutes les requêtes ont la même origine (127.0.0.1 ou la passerelle Docker) :
  la limite est donc **globale** (20 échecs par minute, puis 429 pendant 5 minutes pour tout jeton inconnu) et
  **par opérateur** pour les commandes (ex. 30 par minute). Corps limités
  (64 Kio), délais de lecture courts.
- Une clé SSH avec phrase de passe n'est **pas** une 2FA (règle du studio : 2FA pour tout accès admin). La 2FA
  est celle du compte rp.mcfstudio.fr (§ 6.1). Il faut donc **deux preuves indépendantes** pour agir sur un
  serveur : la clé SSH (pour atteindre le VPS) et un jeton de console obtenu avec la 2FA du site.
- Inscription d'un opérateur : commande `mcf_server operateur ajouter <compte du site> <nom> --role
  admin|moderation` lancée sur le VPS par un admin (aucun secret affiché ni stocké). `operateur retirer` /
  `desactiver` pour l'inverse ; chaque changement est écrit dans l'audit.

### 6.1 Connexion des opérateurs avec 2FA (MCF Server Manager ↔ rp.mcfstudio.fr)

Flux **OAuth 2.0 « authorization code » + PKCE** pour application native (RFC 8252), sans secret client
dans l'appli :

1. Dans MCF Server Manager, « Se connecter » ouvre **le navigateur du système** (jamais une WebView de l'appli :
   l'appli ne voit ni le mot de passe ni le code 2FA) sur `https://rp.mcfstudio.fr/oauth/authorize` avec
   `client_id=mcf-server-manager`, `code_challenge` (S256), `state` aléatoire, `redirect_uri` =
   `http://127.0.0.1:<port libre>/retour` (écoute ouverte par l'appli pour cette seule réponse, fermée ensuite),
   et `scope` = les instances demandées (`console:stable console:test`).
2. Le site exige le mot de passe **et la 2FA**, quelle que soit la session déjà ouverte dans le navigateur (`max_age`
   court : une 2FA de moins de 5 minutes). Un compte sans 2FA active est refusé.
3. Retour sur `127.0.0.1` avec `code` et `state` (vérifié par l'appli). L'appli échange le code contre les jetons sur
   `POST /oauth/token` avec le `code_verifier`. Code à usage unique, valable 60 s.
4. Le site délivre **un jeton par instance** :
   - format : jeton signé **Ed25519** (PASETO `v4.public` ou JWT `EdDSA`, à fixer avec le site) ;
   - revendications : `iss=rp.mcfstudio.fr`, `aud=mcf-console:<instance>`, `sub` = identifiant opaque du compte,
     `amr` contenant la 2FA, `iat`, `exp` (**8 h au plus**, une session de travail), `jti` aléatoire ;
   - clé de signature **dédiée** aux jetons de console (distincte de celle des jetons de jeu des joueurs), clé
     publique donnée au serveur par `MCF_CONSOLE_ISSUER_KEY_FILE`, avec rotation (deux clés acceptées pendant la
     bascule, identifiées par `kid`).
5. Pas de jeton de rafraîchissement : à l'expiration, nouvelle connexion avec 2FA.

Vérification par le serveur, à chaque requête : signature, `iss`, `aud` = sa propre instance (un jeton de `test`
est refusé par `stable`), `exp` et `iat` (tolérance d'horloge 60 s, VPS synchronisé par NTP), présence de la 2FA
dans `amr`, `jti` absent de la liste des sessions révoquées (`sessions_revoquees`, purgée après expiration), compte
présent et actif dans `operateurs`. Le **rôle vient de la table `operateurs`**, jamais du jeton : le site prouve
l'identité, le serveur décide des droits (et donc du découpage fin de Joaquine, § 12.5).

Côté appli :

- jetons **en mémoire seulement** (jamais sur disque, ni dans le coffre du système, ni dans le journal), effacés à la
  déconnexion, à la fermeture et à l'expiration ; l'appli affiche le compte connecté et l'heure d'expiration ;
- l'appli envoie le jeton dans le tunnel SSH vers `127.0.0.1:<port admin>` : sans clé SSH valide, le jeton ne sert à
  rien ; sans jeton valide, la clé SSH ne permet aucune commande de console ;
- « Se déconnecter » demande au site de révoquer la session (`POST /oauth/revoke`) et au serveur d'inscrire le
  `jti` dans `sessions_revoquees` (`POST /v1/logout`).

Ce que doit fournir rp.mcfstudio.fr (hors de ce dépôt, à faire côté site) : client OAuth public
`mcf-server-manager` avec PKCE obligatoire et redirections limitées à `http://127.0.0.1:*/retour` ; 2FA
**obligatoire** pour tout compte inscrit comme opérateur ; clé de signature dédiée et sa rotation ; révocation ;
limitation des tentatives ; journal des connexions d'opérateurs. Recommandation : pour les opérateurs, une 2FA par
application (TOTP) ou clé de sécurité (WebAuthn) plutôt que par e-mail (une boîte mail compromise contournerait la
2FA).

**Accès de secours** (site indisponible) : sur le VPS, en SSH avec le compte d'administration système,
`mcf_server operateur urgence <nom> --duree 1h` crée un jeton local signé par une clé propre à l'instance, valable
1 h au plus, rôle admin, marqué `urgence` dans l'audit. Usage exceptionnel, signalé dans le journal et à relire
après coup.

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
| `logout` | — | ✔ | ✔ | révoque la session en cours (`jti` inscrit dans `sessions_revoquees`) |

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
  que les commandes du rôle `moderation` et transmet la requête avec le jeton court du modérateur (obtenu par sa
  propre connexion 2FA, § 6.1). Le relais ne détient aucun jeton. Le serveur revérifie le rôle dans `operateurs` :
  deux barrières indépendantes.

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
| Autre programme du VPS parlant à la console | jeton signé obligatoire (signature, audience, expiration, 2FA vérifiées), limitation des échecs |
| Modérateur qui dépasse son rôle ou usurpe un nom | identité tirée de la signature, rôle lu dans `operateurs` côté serveur ; relais SSH limité ; refus journalisés dans l'audit |
| Jeton volé | 8 h au plus, en mémoire seulement côté PC, propre à une instance, inutile sans une clé SSH du VPS ; révocable par `jti` ou en désactivant l'opérateur |
| Mot de passe d'un opérateur volé | 2FA du site exigée à chaque connexion (moins de 5 min) ; inutile sans clé SSH |
| PC d'un opérateur volé (clé SSH) | phrase de passe sur la clé ; sans connexion 2FA au site, aucune commande de console ; retrait de la clé du VPS |
| Site rp.mcfstudio.fr compromis (clé de signature volée) | clé dédiée aux jetons de console, rotation ; le serveur n'accepte que les comptes de sa table `operateurs` ; la clé SSH reste exigée ; révocation de la clé par remplacement de `MCF_CONSOLE_ISSUER_KEY_FILE` |
| Interception du code OAuth sur le PC | PKCE (S256), `state` vérifié, redirection limitée à 127.0.0.1, code à usage unique valable 60 s |
| Site indisponible | accès de secours local d'une heure, réservé au compte d'administration du VPS et marqué dans l'audit |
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
   **court** (heures, pas mois) au lieu d'un jeton permanent ; l'accès SSH au VPS reste à clé. Détaillé au § 6.1
   (OAuth + PKCE, jeton Ed25519 de 8 h au plus par instance, rôle lu dans `operateurs`). Reste à faire côté
   rp.mcfstudio.fr : client OAuth, clé de signature dédiée, 2FA obligatoire pour les opérateurs.

Points ouverts :

- Délais (chargement jusqu'à `pret`, arrêt) : à mesurer dès que le serveur charge une vraie carte.
- Transport du jeu (UDP / WebTransport selon le test B) : seul le port de jeu public en dépend.
