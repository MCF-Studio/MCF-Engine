# MCF Network — jetons de connexion (E-25)

Statut : **v1, 2026-12-08** (consigne C-2026-12-08-E32 de Boss). Code : `mcf/crates/mcf_network/src/jeton.rs`,
`session.rs`. Tests : `mcf/crates/mcf_network/tests/jetons.rs` et tests unitaires de `jeton.rs`.

## 1. Problème

Avant E-25, le client recevait la **clé privée netcode du serveur** (`Authentication::Manual`, feature
`insecure_dev`). Avec cette clé, un testeur peut :
- se forger un jeton pour n'importe quel identifiant (usurper un autre joueur) ;
- déchiffrer la partie privée du jeton d'un autre joueur (paquet de demande de connexion capté sur le réseau),
  donc lire ses clés de session et déchiffrer tout son trafic.

E-25 retire la clé du client. C'est la condition pour ouvrir le jeu au-delà des testeurs de confiance.

## 2. Principe

Le client reçoit un **jeton de connexion** netcode.io 1.02 (2048 octets, opaque pour lui). Le jeton est émis par
un `EmetteurJetons` qui tient la clé, **côté serveur seulement**. Le serveur de jeu vérifie le jeton.

| Partie du jeton | Contenu | Protection |
|---|---|---|
| Privée (1024 octets) | identifiant de connexion, adresses du serveur, 2 clés de session, données du jeu (identité) | chiffrée et authentifiée (XChaCha20-Poly1305) avec la clé du serveur ; version, protocole et expiration dans les données associées |
| Publique | version, protocole, dates, nonce, adresses du serveur, les 2 clés de session | lisible par le client (il en a besoin pour chiffrer ses paquets) |

Les clés de session sont **tirées au hasard pour chaque jeton**. La clé du serveur ne sort jamais du serveur.

## 3. Qui émet le jeton : choix et coût

L'**identité** du joueur vient du site (serveur OAuth de mcfstudio.fr, JWT EdDSA de 15 min, portée `rtl:jeu` :
spec A-04, `MCF-app-RTL/docs/10_DECISIONS_OUVERTES.md`). Le site ne tient **jamais** la clé netcode : il ne
connaît ni les mondes ni les adresses des serveurs.

| Option | Pour | Coût |
|---|---|---|
| A. Le serveur de jeu émet lui-même (route HTTPS dans le processus du serveur) | un seul processus tient la clé ; pas de partage de secret | le processus UDP du jeu expose aussi du HTTPS (surface d'attaque, certificat par serveur) ; la limite de débit et le refus des comptes bannis se font sur chaque serveur |
| B. **Un service séparé émet** (la passerelle `rtl_api`, déjà prévue) | une seule entrée HTTPS, limite de débit et bannissement au même endroit ; choix du monde et du serveur avant l'UDP ; le serveur de jeu reste sans HTTP | un service de plus à exploiter ; la clé est partagée entre la passerelle et les serveurs (gestionnaire de secrets, rotation à deux endroits) ; horloges synchronisées (NTP) : l'expiration est calculée par l'émetteur et vérifiée par le serveur |

**Choix : B en production.** Le coût (un service, un secret partagé, NTP) est faible devant le gain : un seul point
d'entrée authentifié, un serveur de jeu sans HTTP. **A est acceptable pour la tranche des testeurs**, tant que la
passerelle n'existe pas. Le moteur fournit le même `EmetteurJetons` pour les deux cas (feature `emetteur`).

Flux (B) :
1. Le client se connecte au site (OAuth + PKCE, A-04) et reçoit un JWT `rtl:jeu`.
2. Le client demande un jeton de connexion à la passerelle, en HTTPS, avec le JWT.
3. La passerelle vérifie le JWT (A-04 § 5 : EdDSA seul, `iss`, `aud`, `exp`, portée), le compte (banni ?), choisit le
   serveur, puis appelle `EmetteurJetons::emettre(sub)`. Elle renvoie le jeton et l'adresse du serveur.
4. Le client appelle `connecter_invite_udp_jeton(jeton, adresse)`.
5. Le serveur vérifie le jeton (§ 5) et lit l'identité dans `TokenUserData` (`lire_donnees`).

## 4. Modèle de permissions (qui voit quoi)

| Acteur | Voit | Ne voit jamais |
|---|---|---|
| Site (OAuth) | compte, sessions, JWT | clé netcode, jetons de connexion |
| Passerelle / émetteur | clé netcode (gestionnaire de secrets, en mémoire), `sub` du JWT, jeton qu'elle vient d'émettre (pas stocké) | mot de passe, secrets 2FA ; trafic de jeu |
| Serveur de jeu | clé netcode, identifiant de connexion et identité (`TokenUserData`) de chaque client connecté | JWT (en B), mot de passe |
| Client du joueur | **son** jeton et **ses** clés de session | clé netcode ; jeton, clés ou identité d'un autre joueur |
| Journaux | identifiant de connexion, adresse, motif de refus | clé, jeton, clés de session (`Debug` les masque : `ParametresNetcode`, `EmetteurJetons`, `JetonConnexion`) |

Isolation entre joueurs : chaque connexion a ses clés de session ; un joueur ne peut ni lire ni injecter du trafic
dans la connexion d'un autre. Isolation entre serveurs : un jeton désigne les adresses d'un serveur (§ 6).

## 5. Menaces et mesures

| Menace | Mesure | Preuve |
|---|---|---|
| Jeton **forgé** (sans la clé) | partie privée authentifiée par la clé du serveur : déchiffrement refusé | test `jeton_forge_refuse` |
| Jeton **modifié** (identité, identifiant) | même authentification (AEAD) : un octet changé = refus | test `jeton_modifie_refuse` |
| Jeton **expiré** | le serveur compare l'expiration à son horloge (`RequestPacket::validate`) | test `jeton_expire_refuse` |
| Jeton **rejoué** (même jeton, une 2e fois) | identifiant de connexion tiré au hasard **par jeton** ; `RegistreJetons` refuse un identifiant qui a déjà donné une connexion (`TokenAlreadyUsed`), pendant 300 s + 60 s | test `jeton_rejoue_refuse`, test unitaire du registre |
| Jeton **volé** (journal, mémoire, transit) | transit en HTTPS seulement ; durée courte (30 s) ; usage unique ; `Debug` masqué. Reste : un voleur qui l'utilise **avant** le vrai client, dans les 30 s, passe ; le vrai client est alors refusé et redemande un jeton (le refus se voit dans les journaux) | — (risque résiduel accepté, voir § 9) |
| Jeton d'**un autre serveur** | les adresses du serveur sont dans la partie privée ; le serveur refuse un jeton qui ne désigne pas une de ses adresses publiques | test `jeton_d_une_autre_adresse_refuse` |
| **Clé dans le binaire** du client | le client n'a plus d'API qui prend la clé (hors `insecure_dev`) ; `insecure_dev` refusé à la compilation hors profil de développement ; l'émetteur est derrière la feature `emetteur` (serveur) | `compile_error!` dans `lib.rs` |
| **Trafic d'un autre joueur** | clés de session tirées au hasard par jeton ; la clé du serveur n'est plus chez les clients | test `deux_joueurs_ont_des_cles_de_session_differentes` |
| Clé du serveur dans le dépôt | lue au démarrage (fichier de secret ou variable d'environnement, `lire_cle_hex`), jamais dans le code ; clé nulle refusée | test unitaire `cle_hex` |
| Inondation de demandes de connexion | netcode : le serveur répond seulement à un jeton valide, sans amplification (réponse plus petite que la demande) ; émission limitée en débit par la passerelle | — (pare-feu et limite de débit : exploitation) |

## 6. Durée de vie et lien à l'adresse

- **Durée du jeton : 30 s** (`DUREE_JETON_PAR_DEFAUT_S`), le temps de **commencer** la connexion. Maximum accepté
  par l'émetteur : 300 s (`DUREE_JETON_MAX_S`, banc de charge seulement). Une partie en cours n'est pas limitée
  par cette durée. La session longue est revalidée par le jeu avec un JWT neuf sur le canal fiable (A-04 § 5.6).
- **Délai d'inactivité de la connexion : 3 s** (`DELAI_INACTIVITE_PAR_DEFAUT_S`, comme avant E-25), écrit dans le
  jeton : netcode l'applique au client **et** au serveur (`server.rs:786` de `lightyear_netcode`). Réglable de 1 à
  60 s (`EmetteurJetons::delai_inactivite`) ; « aucun délai » (négatif) est refusé : un client mort garderait sa
  place. Avant le 2026-12-09, le jeton prenait le défaut de netcode (15 s) : un client expulsé ou muet gardait sa
  place 15 s (remontée de Game, 4 tests de `serveur/tests/reseau.rs`).
- **Adresse du serveur** : le jeton liste les adresses **publiques** du serveur (celles que le client compose).
  `demarrer_serveur_udp_jetons(ecoute, adresses_publiques)` active le contrôle d'adresse de netcode et accepte ces
  adresses en plus de l'adresse d'écoute (serveur derrière un NAT ou lié à `0.0.0.0`).
- **Adresse du client** : le jeton ne la porte pas (inconnue à l'émission, change derrière un NAT ; la norme netcode
  ne la met pas non plus). La norme garde « (MAC du jeton, adresse du client) » au serveur pour refuser le même jeton
  depuis une autre adresse ; lightyear 0.31 ne l'applique pas (`TokenEntries::find_or_insert` rend toujours `true`).
  `RegistreJetons` le remplace par une règle plus forte : **un jeton = une connexion**, quelle que soit l'adresse.
  Les renvois de la demande pendant la poignée de main restent acceptés (l'identifiant est consommé à la
  connexion établie).

## 7. `insecure_dev`

- Garde à la compilation : `#[cfg(all(feature = "insecure_dev", not(debug_assertions)))] compile_error!`. Un build
  `--release` (ou tout profil sans `debug_assertions`) qui active `insecure_dev` ne compile pas.
- Les tests et le banc de charge du moteur n'utilisent plus `insecure_dev` (jetons partout).
- **Impact sur le jeu** (Game) : `serveur/Cargo.toml` active `insecure_dev` sans en avoir besoin (les API du
  serveur n'en dépendent pas) ; `bots` et `reseau_dev` l'utilisent. Un build `--release` de ces paquets avec
  `insecure_dev` échouera après mise à jour du moteur : passer serveur et bots aux jetons (comme
  `examples/banc_charge.rs`), garder `insecure_dev` pour le client de développement en profil dev seulement.

## 8. API (moteur)

| Élément | Feature | Rôle |
|---|---|---|
| `jeton::EmetteurJetons::new(params, adresses_publiques)`, `.duree(s)`, `.emettre(donnees)` | `emetteur` | émet un jeton ; rend `(identifiant, JetonConnexion)` |
| `jeton::JetonConnexion` (`octets`, `depuis_octets`, `expiration`) | toujours | jeton opaque transmis au client |
| `jeton::lire_donnees(&TokenUserData.0)` | toujours | identité du joueur, côté serveur |
| `jeton::lire_cle_hex(texte)` | toujours | lit la clé du serveur (64 chiffres hexadécimaux), refuse une clé nulle |
| `jeton::RegistreJetons` | `server` | registre anti-rejeu (ressource de l'`App`) |
| `session::demarrer_serveur_udp_jetons(world, params, ecoute, adresses_publiques)` | `server` | serveur UDP en mode jetons |
| `session::creer_serveur_jetons(world, params, adresses_publiques)` | `server` | idem sans transport (liste vide = pas de contrôle d'adresse : crossbeam) |
| `session::config_netcode_jetons(world, params, adresses_publiques)` | `server` | `NetcodeConfig` du mode jetons, pour un jeu qui crée lui-même son `NetcodeServer` (installe le registre ; ne pas remplacer ensuite le `connection_request_handler`) |
| `session::connecter_invite_udp_jeton(world, &jeton, adresse)`, `creer_client_jeton` | `client` | client sans clé |

`demarrer_serveur_udp`, `creer_serveur`, `creer_client_invite`, `connecter_invite_udp` restent pour le mode de
développement (pas de contrôle d'adresse ni de rejeu ; clé chez le client pour les deux derniers).

## 9. Limites connues (honnêtes)

- Course au jeton volé (§ 5) : non couverte par le moteur ; couverte par HTTPS et la durée de 30 s.
- Registre anti-rejeu **par processus** : un jeton émis pour un serveur n'est valable que chez lui (adresse), donc
  un registre local suffit ; il se vide au redémarrage du serveur (un jeton de moins de 30 s pourrait alors servir
  une 2e fois). Accepté : redémarrage rare, jeton court.
- Rotation de la clé : une seule clé par serveur (lightyear). Changer la clé invalide les jetons pas encore
  utilisés (30 s au plus) ; les parties en cours continuent (clés de session indépendantes). Il faut redémarrer
  le serveur avec la nouvelle clé et la donner à la passerelle en même temps.
- Pas mesuré ici : coût CPU de l'émission (une génération de clés et un chiffrement par jeton, négligeable devant
  la requête HTTPS) ; comportement sous inondation réelle.
- La route HTTPS de la passerelle, la vérification du JWT et la revalidation de session sont du code du jeu
  (Game), pas du moteur.
