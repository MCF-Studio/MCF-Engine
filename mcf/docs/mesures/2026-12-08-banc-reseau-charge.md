# 2026-12-08 — Banc de charge réseau (test B **réduit**), serveur de build

Consigne C-2026-12-08-E28 (tâche 3). Mesures brutes, même mauvaises. Journal complet :
[`bruts/2026-12-08-banc-reseau-108283f8.log`](bruts/2026-12-08-banc-reseau-108283f8.log).

## Ce qui est mesuré, ce qui ne l'est pas

- **Montage** : 1 serveur dédié headless (`mcf_network`, lightyear 0.31, UDP + netcode) et N bots headless dans
  un second processus (12 fils), **sur la même machine**, en boucle locale (127.0.0.1). Exemple
  `mcf_network/examples/banc_charge.rs`, script `mcf/tools/banc-reseau/paliers.sh`.
- **Scénario** : chaque bot envoie une entrée à chaque tick (canal séquencé non fiable) : direction, course.
  Changement de direction toutes les 1 à 4 s, 20 % d'arrêts, 25 % de course. Le serveur valide l'entrée, déplace
  l'avatar et réplique sa position vers **tous** les clients. Avatars en grille de 4 m autour de l'origine : une
  place très chargée.
- **Pas couvert** : conduite, bâtiments, chat, échange d'objets, réseau dégradé (80 ms / 20 ms / 1 %),
  interest management, deuxième bibliothèque (`bevy_replicon` + `renet`), robustesse. **Ce n'est pas le test B
  complet** : c'est le coût de base du serveur et de la réplication tous-vers-tous.
- **Machine** : AMD EPYC 7452 (32 cœurs vus, 2 places de 16 cœurs pour les builds), 64 Go, conteneur Linux.
  **Ce n'est pas le VPS de production** et ce n'est pas une machine au repos : d'autres jobs tournaient
  (voir « Bruit »).
- **Commit** : `108283f88` (branche `reseau/banc-charge`, base `main` + #134), profil `bench-release`.
- 5 s de chauffe après la connexion de tous les clients, puis 30 s de mesure par palier.
- Débit : charge UDP comptée dans les tampons de chaque lien côté serveur (paquets netcode chiffrés), avec et sans
  les en-têtes IPv4 + UDP (28 octets par datagramme). « desc » = serveur → client, « mont » = client → serveur.
- Tick : durée de `App::update()` du serveur (une image = un tick). Budget : 33,3 ms à 30 Hz, 16,7 ms à 60 Hz.
- CPU : temps CPU du processus serveur / durée (100 % = un cœur entier ; Bevy multi-fils peut dépasser 100 %).

## Résultats bruts

### 30 ticks/s

| Joueurs | Tick moy (ms) | p50 | p99 | max | p99 / budget | Ticks hors budget | Desc moy (ko/s/client) | Desc + IP/UDP | Mont moy | Paquets desc/s | CPU serveur | RSS (Mo) | Connectés min | Avatars vus par bot (min / max) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 32 | 2,642 | 2,305 | 4,676 | 37,138 | 14,0 % | 9 / 901 | 12,51 | 13,35 | 1,71 | 30,0 | 10,5 % | 17,4 | 32 | 32 / 32 |
| 60 | 3,577 | 3,555 | 5,227 | 7,030 | 15,7 % | 0 / 901 | 21,62 | 22,46 | 1,72 | 30,0 | 14,6 % | 22,2 | 60 | 60 / 60 |
| 64 | 3,929 | 3,863 | 5,913 | 22,568 | 17,7 % | 0 / 900 | 23,08 | 23,92 | 1,72 | 30,0 | 15,6 % | 23,5 | 64 | 64 / 64 |
| 80 | 4,825 | 4,705 | 6,895 | 21,639 | 20,7 % | 0 / 901 | 28,39 | 29,23 | 1,72 | 30,0 | 19,4 % | 27,6 | 80 | 80 / 80 |
| 128 | 11,322 | 10,830 | 19,588 | 32,277 | 58,8 % | 0 / 900 | 45,72 | 47,40 | 1,77 | 59,9 | 44,7 % | 68,6 | 128 | 128 / 128 |
| 256 | 26,925 | 27,035 | 39,964 | 69,599 | 119,9 % | 117 / 900 | 78,14 | 80,55 | 1,72 | 85,9 | 112,8 % | 284,5 | **234** | **234** / 256 |

### 60 ticks/s

| Joueurs | Tick moy (ms) | p50 | p99 | max | p99 / budget | Ticks hors budget | Desc moy (ko/s/client) | Desc + IP/UDP | Mont moy | Paquets desc/s | CPU serveur | RSS (Mo) | Connectés min | Avatars vus par bot (min / max) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 32 | 2,143 | 2,080 | 3,585 | 6,789 | 21,5 % | 0 / 1801 | 25,09 | 26,77 | 3,29 | 60,0 | 18,6 % | 18,1 | 32 | 32 / 32 |
| 60 | 4,561 | 3,562 | 49,438 | 55,696 | 296,6 % | 42 / 1801 | 41,02 | 42,67 | 3,27 | 58,7 | 30,6 % | 26,9 | 60 | 60 / 60 |
| 64 | 3,688 | 3,575 | 6,699 | 15,728 | 40,2 % | 0 / 1801 | 45,90 | 47,58 | 3,29 | 60,0 | 29,5 % | 26,9 | 64 | 64 / 64 |
| 80 | 4,739 | 4,341 | 14,033 | 54,257 | 84,2 % | 15 / 1801 | 55,74 | 57,41 | 3,28 | 59,6 | 35,0 % | 28,4 | 80 | 80 / 80 |
| 128 | 13,080 | 12,153 | 34,905 | 74,643 | 209,4 % | 167 / 1762 | 86,09 | 89,30 | 3,33 | 114,7 | 100,4 % | 80,5 | 128 | 128 / 128 |
| 256 | 36,504 | 36,130 | 54,472 | 79,482 | 326,8 % | **822 / 822** | 84,82 | 87,12 | 1,53 | 82,3 | 141,6 % | 436,9 | 256 | 256 / 256 |

## Bruit (machine partagée)

- Pendant le palier 32 à 30 Hz, l'exe croisé de l'éditeur (16 cœurs) et un job de Game compilaient sur la même
  machine : les 9 ticks hors budget (35 à 37 ms) tombent dans les 4 premières secondes.
- 60 à 60 Hz : 42 ticks hors budget groupés entre 13 et 17 s, de 55 ms environ. Cause **non identifiée** (aucun job
  de `mcf-lancer` ne démarre à ce moment ; d'autres processus de l'équipe tournaient sur la machine). Le palier 64
  juste après est propre (p99 6,7 ms) : ce pic n'est pas un effet de la charge.
- 80 à 60 Hz : 15 ticks hors budget, même forme (pics groupés de 38 à 54 ms).
- Les paliers 128 et 256 sont saturés de façon régulière (CPU du serveur ≥ 100 %) : ce n'est pas du bruit.
- À refaire sur une machine au repos (ou sur le VPS) avant toute conclusion ferme sur le p99.

## Lecture

- **Débit descendant** : il croît avec le nombre de joueurs, car chaque client reçoit tous les avatars (pas
  d'interest management) : ≈ 0,33 ko/s par avatar voisin à 30 Hz, ≈ 0,65 à 60 Hz (positions `[f32; 3]` non
  compressées). 128 joueurs à 30 Hz : **45,7 ko/s**, au-dessus du seuil proposé (< 40 ko/s en ville dense).
- **Tick serveur** : sous 21 % du budget jusqu'à 80 joueurs à 30 Hz (hors pics de bruit). 128 joueurs à 30 Hz :
  p99 **58,8 %** du budget, au-dessus du seuil proposé (< 50 %). 256 joueurs à 30 Hz : le serveur ne tient pas
  (p99 120 %) et **22 clients sur 256 se déconnectent** pendant la mesure.
- **60 Hz** : tenable jusqu'à 64 joueurs ; 128 joueurs dépassent le budget (p99 209 %) ; 256 joueurs : chaque tick
  est hors budget, le serveur tourne à 27 ticks/s au lieu de 60.
- **Seuil du test B** (128 joueurs, p99 < 50 %, < 40 ko/s) : **non atteint** avec cette configuration (P0 de
  `mcf_network`, aucun réglage de réplication, aucun interest management, réplication tous-vers-tous). La charge
  RP visée (80 joueurs) passe à 30 Hz : p99 6,9 ms (20,7 %), 28,4 ko/s par client.
- Pistes, non mesurées : interest management (zones), fréquence de réplication plus basse pour les avatars
  lointains, quantification des positions, puis comparaison avec `bevy_replicon` + `renet` (test B complet).
