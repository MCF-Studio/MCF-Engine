# 2026-12-08 — Pertinence par client (interest management), banc réseau avant / après

Consigne C-2026-12-08-E30. Mesures brutes, même mauvaises. Journaux complets :
[`bruts/2026-12-08-pertinence-edd01dfd.log`](bruts/2026-12-08-pertinence-edd01dfd.log) (passage 1) et
[`bruts/2026-12-08-pertinence-cdfc4a3e.log`](bruts/2026-12-08-pertinence-cdfc4a3e.log) (passage 2).

## Ce qui a changé

`mcf_network::pertinence` (feature `server`) :
- grille spatiale du plan XZ (cellules de 64 m) ; chaque lien client porte un `ObservateurPertinence` qui
  pointe sur son avatar ;
- paliers de distance : **plein débit jusqu'à 32 m, 1 tick sur 3 jusqu'à 96 m, 1 sur 6 jusqu'à 250 m, caché
  au-delà** (l'entité est supprimée chez le client) ;
- visibilité : filtre manuel de lightyear (`VisibilityExt`) ; période : priorité de replicon (`PriorityMap`
  du lien, 1/période) ;
- une entité nouvelle est cachée à tous les observateurs dès sa création, puis montrée à ceux qui sont à
  portée ; un observateur nouveau ne reçoit d'abord rien, puis son voisinage ;
- passage 2 (`cdfc4a3e`) : voisinage recalculé un tick sur 3 au lieu de chaque tick.

Tests : 7 tests unitaires (entrée et sortie de zone, changement de palier, téléport de l'observateur et
d'une entité, bord de cellule, positions absurdes, réglages invalides) et 1 test UDP de bout en bout
(`tests/pertinence.rs` : l'invité reçoit son voisinage seulement, puis le nouveau après un téléport ; un cube
créé loin n'arrive jamais).

## Montage

Même banc que [`2026-12-08-banc-reseau-charge.md`](2026-12-08-banc-reseau-charge.md) (test B **réduit** :
mouvement seulement, 1 serveur + N bots UDP sur la même machine, 12 fils de bots, 5 s de chauffe, 30 s de
mesure, 30 ticks/s), avec deux options nouvelles :
- `--pertinence 0|1` : sans / avec la pertinence (même binaire pour l'avant et l'après) ;
- `--etalement <m>` : 0 = grille de 4 m autour de l'origine (**foule dense** : tous les joueurs restent à
  moins de 250 m les uns des autres pendant toute la mesure) ; 2000 = départ pseudo-aléatoire dans un
  carré de 2 km (**joueurs étalés**).

Machine : AMD EPYC 7452 (32 cœurs vus), 64 Go, serveur de build **partagé** (pas le VPS, pas au repos :
charge système 25 à 32 pendant les mesures, avec la campagne de fuzzing sur 8 cœurs, d'autres builds et
Blender). Profil `bench-release`.

## Résultats bruts (30 ticks/s)

«Paires» = paires (client, avatar) à portée, moyenne par tick ; «plein» = parmi elles, à plein débit.

### Foule dense (étalement 0)

| Joueurs | Pertinence | Passage | Tick moy (ms) | p99 | max | p99 / budget | Hors budget | Desc moy (ko/s/client) | Desc min / max | CPU serveur | RSS (Mo) | Paires / plein |
|---:|---|---|---:|---:|---:|---:|---:|---:|---|---:|---:|---|
| 64 | non | 1 | 3,626 | 4,782 | 6,449 | 14,3 % | 0 | 23,07 | 23,05 / 23,14 | 14,4 % | 23,7 | — |
| 64 | oui | 1 | 4,452 | 6,172 | 13,213 | 18,5 % | 0 | 18,09 | 12,21 / 20,80 | 17,3 % | 24,0 | 4096 / 2517 |
| 64 | oui (1 sur 3) | 2 | 3,786 | 5,619 | 6,309 | 16,9 % | 0 | 17,37 | 13,24 / 20,29 | 14,9 % | 23,4 | 4096 / 2502 |
| 128 | non | 1 | 10,597 | 15,787 | 20,397 | 47,4 % | 0 | **45,63** | 45,51 / 45,68 | 42,0 % | 72,5 | — |
| 128 | oui | 1 | 10,450 | 16,617 | 31,971 | 49,9 % | 0 | 33,68 | 21,45 / 40,76 | 37,5 % | 60,5 | 16384 / 9057 |
| 128 | oui (1 sur 3) | 2 | 10,123 | 16,000 | 34,157 | **48,0 %** | 1 | **32,81** | 18,99 / 39,75 | 38,0 % | 57,2 | 16384 / 8759 |
| 256 | non | 1 | 31,152 | 53,462 | 72,964 | 160,4 % | 323 | 84,69 | 84,15 / 88,83 | 125,5 % | 330,2 | — |
| 256 | oui | 1 | 40,997 | 56,018 | 77,473 | 168,1 % | 692 | 60,94 | 48,29 / 74,74 | 124,2 % | 312,6 | 65536 / 29014 |
| 256 | oui (1 sur 3) | 2 | 32,587 | 49,603 | 60,265 | 148,8 % | 391 | 65,49 | 47,55 / 82,10 | 123,1 % | 268,0 | 65536 / 26335 |
| 128 | non (contrôle du bruit) | 2 | 11,563 | 47,621 | 52,786 | **142,9 %** | 35 | 44,01 | 43,98 / 44,10 | 40,8 % | 61,3 | — |

### Joueurs étalés (2 km)

| Joueurs | Pertinence | Passage | Tick moy (ms) | p99 | max | p99 / budget | Hors budget | Desc moy (ko/s/client) | CPU serveur | Avatars vus par bot (min / moy / max) |
|---:|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| 64 | non | 1 | 3,611 | 4,843 | 5,577 | 14,5 % | 0 | 23,08 | 14,3 % | 64 / 64 / 64 |
| 64 | oui | 1 | 3,359 | 4,167 | 4,795 | 12,5 % | 0 | 2,20 | 13,2 % | 1 / 3,4 / 6 |
| 128 | non | 1 | 10,572 | 14,387 | 20,527 | 43,2 % | 0 | 45,80 | 42,2 % | 128 / 128 / 128 |
| 128 | oui | 1 | 5,817 | 7,896 | 14,182 | **23,7 %** | 0 | **2,44** | 21,7 % | 1 / 6,7 / 12 |
| 256 | non | 1 | 35,501 | 51,943 | 66,808 | 155,8 % | 580 | 83,27 | 143,1 % | 256 / 256 / 256 |
| 256 | oui | 1 | **échec de connexion : 224 / 256 connectés après 60 s** (bots : 242 vus connectés) | | | | | | | |
| 64 | oui (1 sur 3) | 2 | 3,228 | 20,843 | 25,139 | 62,5 % | 0 | 2,16 | 12,1 % | 1 / 3,4 / 6 |
| 128 | oui (1 sur 3) | 2 | 5,804 | 8,802 | 9,250 | **26,4 %** | 0 | **2,52** | 23,2 % | 1 / 6,5 / 12 |
| 256 | oui (1 sur 3) | 2 | 12,619 | 17,904 | 32,644 | 53,7 % | 0 | 3,22 | 49,4 % | 2 / 11,9 / 23 (247 connectés au minimum) |

## Déconnexions à 256 joueurs (consigne E31, tâche 1)

Diagnostic avec un journal de chaque déconnexion (instant, raison netcode, côté serveur et côté bot) et le
compteur du noyau `RcvbufErrors` (datagrammes UDP jetés faute de place dans un tampon de réception). Journal :
[`bruts/2026-12-08-deconnexions-3c6ff1e5.log`](bruts/2026-12-08-deconnexions-3c6ff1e5.log).

- **Cause constatée : le tampon de réception UDP du serveur déborde.** `ss -u -m` pendant un palier de 256
  joueurs : socket du serveur `rb212992` (208 Kio, valeur par défaut), **`d1971`** pertes en cours de palier ;
  les 256 sockets des bots : 0 perte. `RcvbufErrors` du conteneur : +13 500 sur trois paliers de 256.
  Ordre de grandeur : 256 clients × 30 paquets/s = 7 680 datagrammes/s, lus une fois par tick ; un tick de
  33 ms (ou plus, quand le serveur prend du retard) laisse ~256 datagrammes en file, soit à peu près la
  capacité du tampon (le noyau compte ~800 octets par datagramme, en-têtes compris).
- Effet : des entrées perdues et des poignées de main netcode incomplètes. Le serveur coupe les liens dont il
  ne reçoit plus rien pendant 10 s (`ByPeer`, liens avec 7 à 286 paquets reçus) ; 5 bots abandonnent la
  poignée de main (`ChallengeResponseTimedOut`). Ce ne sont **pas** les bots en manque de CPU (0 % de
  retard dans leurs fils) ni la file d'envoi du serveur.
- **Non expliqué** : avec la pertinence, la connexion de 256 joueurs étalés échoue 3 fois sur 3 (224, 233,
  227 connectés en 60 s) ; sans pertinence, 256 sur 256 se connectent (mais 17 avatars perdus pendant la
  mesure). Le tampon déborde dans les deux cas ; le lien avec la pertinence reste à trouver.
- **Correction** : pas simple dans ce conteneur. Le socket appartient à `lightyear_udp` (champ privé, pas
  d'option de taille de tampon), et `net.core.rmem_default` / `rmem_max` ne sont pas réglables sans sudo.
  Pour le VPS de production : `net.core.rmem_default` et `net.core.rmem_max` à 4 Mio au moins (réglage
  système, aucun code ; retenu dans la checklist de déploiement par Boss). Essai de Boss avec sudo : impossible
  aussi, `/proc/sys/net/core/rmem_*` n'existe pas dans le conteneur ; la mesure reste telle quelle.
- `lightyear_udp` 0.31 n'accepte pas de socket fourni par nous : l'observateur `LinkStart` fait lui-même
  `UdpSocket::bind`, le champ est privé, sans option de tampon. Même un `SO_RCVBUF` posé dans le code est
  plafonné par `net.core.rmem_max` (seul `SO_RCVBUFFORCE` passe outre, avec `CAP_NET_ADMIN`) : le réglage
  système reste nécessaire. Pistes de code, plus tard : PR amont à lightyear (taille de tampon sur
  `UdpEndpoint`) ou transport UDP à nous ; grouper deux entrées par paquet (15 paquets/s par client au lieu
  de 30).

## Foule dense : quantification et paliers longs (consigne E31, tâches 2 et 3)

128 joueurs denses, 30 Hz, commit `814497b6`, deux tours de cinq variantes. Journal :
[`bruts/2026-12-08-foule-dense-814497b6.log`](bruts/2026-12-08-foule-dense-814497b6.log).
**Pas une machine au repos** : la campagne de fuzzing était finie, mais d'autres sessions avaient des jobs sur le
serveur (charge 32 à 52 au tour 1, 22 à 26 au tour 2, notée par palier dans le journal).

| Variante | Tour | Tick moy (ms) | p99 | p99 / budget | Hors budget | Desc moy (ko/s/client) | Desc max | CPU serveur | Pertes UDP du palier |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| A sans pertinence | 1 | 13,105 | 39,667 | 119,0 % | 18 | 43,82 | 43,90 | 50,3 % | 20 |
| A sans pertinence | 2 | 10,164 | 12,950 | 38,9 % | 0 | 45,77 | 45,78 | 40,0 % | 0 |
| B pertinence | 1 | 10,309 | 36,270 | 108,8 % | 18 | 31,57 | 38,35 | 35,1 % | 21 |
| B pertinence | 2 | 10,329 | 16,860 | 50,6 % | 0 | 34,22 | 40,88 | 38,6 % | 18 |
| C + quantification | 1 | 9,455 | 15,700 | 47,1 % | 0 | **18,97** | 22,44 | 35,1 % | 33 |
| C + quantification | 2 | 9,257 | 21,847 | 65,5 % | 1 | **18,91** | 23,04 | 33,0 % | 35 |
| D + paliers 32:1, 96:6, 250:12 | 1 | 9,772 | 35,186 | 105,6 % | 15 | 28,47 | 36,69 | 34,7 % | 0 |
| D + paliers 32:1, 96:6, 250:12 | 2 | 8,345 | 13,598 | 40,8 % | 0 | 28,74 | 36,95 | 30,0 % | 32 |
| E quantification + paliers longs | 1 | 8,990 | 30,341 | 91,0 % | 1 | **16,08** | 20,24 | 30,6 % | 0 |
| E quantification + paliers longs | 2 | 9,577 | 45,950 | 137,9 % | 16 | **16,54** | 20,64 | 31,9 % | 276 |

Lecture :
- **Débit** (mesure stable d'un tour à l'autre) : 45,8 → 34 ko/s avec la pertinence, → **19 ko/s** avec la
  quantification (−45 %), → 28,7 ko/s avec les paliers longs seuls, → **16 ko/s** avec les deux (−65 % par
  rapport à A). Le seuil de 40 ko/s est tenu avec une marge large dès la quantification.
- **CPU** : 40-50 % → 30-32 % d'un cœur avec E ; tick moyen 10-13 → 9 ms. Gain réel mais modeste : la
  réplication de 128 × 128 paires reste le coût principal.
- **p99** : ici, il dépend des autres jobs du serveur et non de la variante (A : 38,9 % puis 119 % ; E : 91 %
  puis 138 %, avec 276 datagrammes perdus pendant ce palier). **Le critère p99 < 50 % n'est ni prouvé ni
  réfuté** sur cette machine partagée ; il faut une mesure sur machine réservée (VPS ou serveur seul).

## Lecture

- **Critère de E30 (128 joueurs, p99 < 50 % du budget, < 40 ko/s par client)** :
  - joueurs étalés : **atteint largement** (p99 23,7 et 26,4 %, 2,4 à 2,5 ko/s ; avant : 43,2 %, 45,8 ko/s).
    Chaque bot voit 1 à 12 avatars au lieu de 128 ;
  - foule dense : **atteint de justesse, dans le bruit** (p99 49,9 puis 48,0 %, 33,7 puis 32,8 ko/s). Le débit
    baisse d'un quart ; le CPU du serveur ne baisse presque pas (42 % → 38 % d'un cœur). Le contrôle du bruit
    (même configuration sans pertinence, passage 2) donne 142,9 % à cause d'une rafale de ticks à 50 ms
    pendant 3 s : sur ce serveur partagé, un p99 proche de 50 % n'est **pas** une preuve.
- Dans la foule dense, tous les joueurs sont à moins de 250 m : la pertinence ne cache rien, elle espace
  seulement les envois lointains. Le coût restant est la réplication elle-même (replicon et netcode
  parcourent chaque paire client × entité à chaque tick). Recalculer le voisinage un tick sur 3 au lieu de
  chaque tick ne change presque rien : ce calcul n'est pas le goulot.
- 256 joueurs : denses, toujours hors budget (149 à 168 %, avant 160 %) ; étalés, 53,7 % et 3,2 ko/s, mais
  9 clients sur 256 déconnectés (247 au minimum), et le passage 1 n'a pas réussi à connecter les 256 en 60 s
  (224). Sans pertinence et étalés, les 256 se connectent. Cause non trouvée (connexions en rafale sur un
  serveur chargé, ou coût de la vue initiale de chaque nouvel observateur) : à étudier avant de viser 256.
- Pistes pour la foule dense, non faites : compression des positions (quantification, deltas), envoi
  groupé des avatars proches, période plus longue au-delà de 32 m, mesure du coût de replicon par paire.
- Pas mesuré : réseau dégradé, test B complet (conduite, bâtiments, chat), deuxième bibliothèque, VPS de
  production, machine au repos.
