# Bancs d'essai décisifs : grosse carte et réseau

> Ce sont **ces deux tests** qui décident si le jeu RP passe de Godot à MCF Engine (décision d'Aroun,
> 2026-11-18). Ils doivent être **reproductibles** (une commande, même résultat), **comparables** (même scène,
> même scénario sous Godot 4.7) et **honnêtes** (résultats bruts publiés ici, bons ou mauvais).

## Matériel de référence

À fixer par Aroun avant les mesures (proposition : son PC de dev + une config « joueur moyen » type
RTX 3060 / Ryzen 5 / 16 Go). Les deux sont mesurées.

## Test A — Grosse carte

### La scène (générée, identique pour Bevy et Godot)

Un générateur (`mcf/crates/mcf_big_map`, commande `cargo big-map`) produit des calques `.mcfmap` déterministes
(graine fixe ; mêmes octets à chaque génération), un par cellule de 500 m, plus `manifest.json` et
`catalogue.json`. Les quantités ci-dessous sont celles des paliers `depart` et `stress` du générateur :

| Élément | Quantité de départ | Palier « stress » |
|---|---|---|
| Terrain | 4 × 4 km, heightmap 4097², 8 matériaux | 8 × 8 km |
| Bâtiments (extérieur mid poly) | 800, ~30 modèles différents | 2 000 |
| Intérieurs visitables | 100 | 300 |
| Objets posés (mobilier, props) | 80 000, ~200 modèles différents | 200 000 |
| Arbres | 30 000 | 100 000 |
| Lampes la nuit | 2 000 (dont 50 avec ombre) | 5 000 |
| Personnages animés | 100 | 300 |
| Véhicules | 200 | 500 |

Modèles mid poly selon les budgets de `rendu-lod-objets.md`, avec LOD. Base de départ possible : l'exemple
`examples/large_scenes/bevy_city` de Bevy (ville procédurale), étendu.

### Le scénario

Un parcours caméra enregistré (même trajet, même durée, ~5 min) : survol de toute l'île, descente en ville,
rue la plus dense à pied, entrée dans un intérieur, conduite rapide (streaming), nuit.

### Les mesures

| Mesure | Comment |
|---|---|
| FPS moyen, **1 % low**, pire image | temps par image, CPU et GPU séparés |
| Saccades de streaming | nombre d'images > 33 ms pendant la conduite |
| Mémoire vidéo et RAM | pic et moyenne |
| Temps de chargement initial | lancement → contrôle du joueur |
| Appels de dessin, triangles affichés | diagnostics de Bevy |
| Temps GPU par passe | `passes.csv` (`mcf_bench`), pour savoir quelle passe coûte |
| Effet de chaque option | occlusion culling on/off, LOD on/off, HLOD on/off |

Seuil de réussite proposé : ≥ 60 FPS en 1 % low sur la config « joueur moyen » au palier de départ, aucune
saccade > 50 ms en conduite, et **au moins aussi bien que Godot** sur la même scène.

### Contrat de comparaison Bevy / Godot

Chaque paire de résultats doit pointer vers le même manifeste de carte et le
même identifiant de parcours. Les deux moteurs sont lancés séparément, mais
avec les invariants suivants : build `release`, même machine et pilote,
résolution 1920 × 1080, VSync désactivée, même heure/météo, mêmes options
LOD/HLOD/occlusion explicitement indiquées, cinq secondes de chauffe et la
durée intégrale du parcours ensuite. Une variante ne peut pas être comparée à
une autre si l'un de ces champs diffère.

Le rapport brut conserve : commit, versions du moteur et du catalogue,
manifeste et somme SHA-256 de la carte, système/pilote, ligne de commande,
horodatage, CSV image-par-image et valeurs agrégées. Une mesure est répétée
trois fois ; le rapport affiche la médiane des moyennes et le pire p99. Les
valeurs indisponibles sont notées `N/D`, jamais remplacées par zéro.

| Décision | Condition à vérifier |
|---|---|
| Continuer | Tous les seuils du scénario sont atteints et aucune métrique MCF critique n'est inférieure à Godot de plus de 5 %. |
| Réorienter | Un écart de plus de 5 % est reproduit, mais une piste technique mesurable (streaming, LOD, HLOD ou occlusion) existe. |
| Arrêter | Les seuils échouent après les pistes retenues, ou l'écart défavorable dépasse 15 % sur trois répétitions. |

### Générateur : état (2026-11-18)

- ✅ Éléments posés : bâtiments (dont intérieurs), objets, arbres, lampes (dont 50 avec ombre), points
  d'apparition des personnages, véhicules. Ville carrée au centre (30 % du côté), îlots de 100 m, rues de 20 m,
  bâtiments sur des parcelles de 20 m distinctes ; arbres hors de la ville, 70 % en forêts.
- Mesuré (Ryzen 7 3700X, profil `release`) : palier `depart` = 113 100 éléments, 72 fichiers, 40,4 Mio, 1,2 s ;
  palier `stress` = 307 800 éléments, 272 fichiers, 110,2 Mio, 3,8 s. Plus gros fichier : 1,78 Mio (limite
  du format : 8 Mio).
- ⬜ Terrain (heightmap 4097², 8 matériaux) : toutes les hauteurs valent 0 pour l'instant.
- ✅ Routes en `.mcfmap` (2026-12-13). Avec les cellules de 500 m, le générateur écrit 104 polylignes
  pour 31,2 km de rues au départ et 300 pour 120 km en stress. Chaque axe est coupé aux frontières,
  avec un sommet à chaque croisement. Pas de carrefours explicites (`junctions`). Le premier fichier
  de la cellule porte ses rues, même si la cellule ne contient aucun objet.
  Le manifeste v2 compte les `routes` à part des `elements`, globalement et par fichier. Les véhicules,
  personnages et lampes suivent le profil `rue` de `mcf_geo`. Régénérer les deux cartes de comparaison
  dans des dossiers neufs, les placements diffèrent de la v1.
- ⬜ Modèles mid poly derrière les identifiants `bench_*` (catalogue du banc) et chargeur Bevy.
- ⬜ Même carte chargée sous Godot 4.7 (le format `.mcfmap` est commun : seul le catalogue est à brancher).

Les objets « en ville » sont tirés dans les îlots, donc parfois dans l'emprise d'un bâtiment (comme du
mobilier intérieur) : acceptable pour mesurer le rendu, à revoir si le test l'exige.

## Test B — Réseau

### Le montage

- 1 serveur dédié headless (conteneur Docker, CPU / RAM limités comme en production).
- N clients **bots** headless (pas de rendu) qui jouent un scénario RP : marcher, courir, conduire, entrer
  dans un bâtiment, parler (événements de chat), échanger un objet, se regrouper sur une place.
- Réseau dégradé simulé : 80 ms de latence, 20 ms de gigue, 1 % de pertes.
- Paliers officiels : 32, 60, 80, 128, 256 joueurs. Les paliers 60 et 80
  couvrent respectivement la cible serveur déjà mesurée et la charge RP visée ;
  32, 128 et 256 conservent l'échelle demandée par la roadmap. Un palier 64
  peut servir au diagnostic interne mais ne remplace aucun résultat officiel.
- Deux bibliothèques comparées sur le même scénario : **`lightyear`** et **`bevy_replicon` + `renet`**
  (les deux existent en version compatible Bevy 0.20, vérifié le 2026-11-18).

### Les mesures

| Mesure | Comment |
|---|---|
| Temps de tick serveur (moyen, p99) | à 30 et 60 ticks/s |
| Bande passante par client, montante et descendante | moyenne et pic, avec et sans interest management |
| CPU et RAM du serveur | par palier de joueurs |
| Fluidité côté client | erreurs de prédiction visibles (téléportations), délai ressenti |
| Robustesse | déconnexions / reconnexions, client qui envoie n'importe quoi (le serveur ne plante pas, ne se laisse pas tromper) |

Seuil proposé : 128 joueurs sur un seul serveur, tick p99 < 50 % du budget, < 40 ko/s descendant par client
en ville dense, et meilleur que la solution réseau actuelle du jeu sous Godot sur le même scénario.

## Résultats

### 2026-12-18 — UDP en foule dense sur Windows

[Cible de 80 à 100 joueurs](mesures/2026-12-18-udp-windows.md#cible-de-80-à-100-joueurs).
À 100 bots et 30 Hz sur quatre cœurs, le débit descend de 35,04 à 20,28 ko/s/client
avec les positions au centimètre, sans espacer les envois. Reste à vérifier dans le jeu sur Linux.

[Banc réduit avec 128 et 256 bots, ticks et débits](mesures/2026-12-18-udp-windows.md).
À 256 bots et 30 Hz, pertinence par défaut et positions au centimètre, p99 de 21,833 ms
et 36,69 ko/s descendants par client. À 60 Hz, le budget reste dépassé.

### 2026-12-08 — pertinence par client (interest management), test B **réduit** avant / après

`mcf_network::pertinence` (grille XZ, plein débit ≤ 32 m, 1/3 ≤ 96 m, 1/6 ≤ 250 m, caché au-delà), même banc
et même machine partagée que ci-dessous, 30 Hz, commits `edd01dfd` et `cdfc4a3e`. Détail, bruit et limites :
[`mesures/2026-12-08-pertinence-reseau.md`](mesures/2026-12-08-pertinence-reseau.md).

| 128 joueurs, 30 Hz | Tick p99 / budget | Desc. par client (ko/s) | Avatars vus par client |
|---|---:|---:|---:|
| Étalés sur 2 km, sans → avec | 43,2 % → **23,7 / 26,4 %** | 45,8 → **2,4 / 2,5** | 128 → 1 à 12 |
| Foule dense, sans → avec | 47,4 % → 49,9 / 48,0 % | 45,6 → 33,7 / 32,8 | 128 → 128 (espacés) |

Seuil du test B à 128 joueurs : **atteint pour des joueurs étalés** ; pour une foule dense, atteint de justesse
et dans le bruit (le même palier sans pertinence a donné 142,9 % lors d'un passage de contrôle). 256 joueurs :
denses hors budget ; étalés 53,7 % mais 9 déconnexions. Test B complet : pas encore fait.

Suite (E31, commit `814497b6`) : foule dense de 128 joueurs, débit par client 45,8 → **16 ko/s** avec la
pertinence, la position quantifiée au centimètre et des paliers longs (96 m : 1/6, 250 m : 1/12) ; CPU 40-50 %
→ 30-32 % d'un cœur. p99 : non concluant (machine partagée, 39 à 138 % selon les autres jobs). Les
déconnexions à 256 viennent du tampon UDP du serveur saturé (détail dans la page de mesures).

### 2026-12-08 — banc de charge réseau, test B **réduit** (serveur de build)

1 serveur dédié + 32 à 256 bots UDP sur la même machine (EPYC 7452, pas le VPS, machine partagée), mouvement
seulement, réplication tous-vers-tous, lightyear 0.31 (P0), commit `108283f88`. Détail, tableaux bruts et
limites : [`mesures/2026-12-08-banc-reseau-charge.md`](mesures/2026-12-08-banc-reseau-charge.md).

| Joueurs (30 Hz) | Tick p99 (ms) | p99 / budget | Desc. par client (ko/s) | Connectés à la fin |
|---:|---:|---:|---:|---:|
| 80 | 6,9 | 20,7 % | 28,4 | 80 / 80 |
| 128 | 19,6 | 58,8 % | 45,7 | 128 / 128 |
| 256 | 40,0 | 119,9 % | 78,1 | 234 / 256 |

**Seuil du test B non atteint** dans cette configuration (sans interest management) ; la charge RP visée
(80 joueurs, 30 Hz) passe. Test B complet (scénario RP, réseau dégradé, deux bibliothèques) : pas encore fait.

### 2026-12-04 — calibrage exploratoire de l’audit, hors tests A / B

Trois passages en `bench-release`, 100 000 objets synthétiques, 20 modèles, huit matériaux, 200 lampes
sans ombres, zone de 2 km, 1920 × 1080 réel, sans VSync, 40 s après 5 s de chauffe. Ryzen 7 3700X,
16 Go, RTX 3060 Ti ; commit `e4ba6ebb2`, contexte complet et bruts dans
`bench/results/audit-20261204-173659/` (non versionné).

| Passage | FPS moyen | FPS 1 % low | Image p99 (ms) | Pire image (ms) | GPU moyen (ms) |
|---|---:|---:|---:|---:|---:|
| 1 | 113,9 | 41,2 | 23,593 | 26,333 | 3,892 |
| 2 | 133,8 | 39,4 | 24,605 | 27,128 | 3,627 |
| 3 | 145,3 | 34,8 | 25,586 | 48,159 | 3,808 |

Zéro image sans focus/masquée. D’autres sessions installées du moteur étaient ouvertes ; CPU système
moyen 59–63 %, aucune compilation pendant les mesures. **Pas une baseline sur machine au repos,
pas un avant/après, aucune validation des tests A/B ni de la cible 32 km / 80 joueurs.**
Rapport détaillé, dépendances, limites et suite :
[`audit-optimisation-2026-12-04.md`](audit-optimisation-2026-12-04.md).

Les tests A et B complets n'ont pas encore été mesurés (test B réduit : 2026-12-08, ci-dessus). Chaque campagne ajoute ici : date, commit, matériel, tableau brut,
conclusion.

### 2026-11-28 — module météo (`cargo bench-meteo`), hors tests A / B

- Commit `ed04e3832` (branche `meteo/nuages-msaa`) ; le résumé indique `commit = ?` car git n'est pas dans le
  PATH de la machine.
- Matériel : PC de Panic_xXx_, NVIDIA GeForce RTX 3070 (pilote 610.88, Vulkan), AMD Ryzen 7 9800X3D, 31 Go,
  Windows 11 Home. Profil `bench-release`, `AutoNoVsync`, MSAA ×4, préréglage tempête, parcours caméra de 40 s
  après 8 s de chauffe. Fenêtre demandée 1920 × 1080, réelle 1920 × 1009 (barre des tâches).

| Variante | Images | FPS moyen | FPS 1 % low | ms moyen | ms p50 | ms p99 | ms pire | GPU moyen | GPU p99 | GPU pic |
|---|---|---|---|---|---|---|---|---|---|---|
| base | 19 819 | 495,5 | 57,5 | 2,018 | 1,677 | 16,469 | 110,573 | 1,409 | 2,336 | 6,921 |
| ocean (1er passage, faussé) | 2 655 | 66,4 | 31,8 | 15,066 | 16,585 | 30,921 | 32,526 | 2,954 | 6,614 | 7,520 |
| ocean (relance) | 14 407 | 360,2 | 52,4 | 2,776 | 1,941 | 16,962 | 32,285 | 1,738 | 5,276 | 8,264 |
| nuages | 9 696 | 242,3 | 48,2 | 4,127 | 2,689 | 17,097 | 31,870 | 2,355 | 5,061 | 8,481 |
| complet | 10 818 | 270,4 | 56,2 | 3,698 | 2,734 | 17,032 | 31,660 | 2,416 | 4,600 | 9,176 |

Passes du module météo, variante complet (ms GPU, moyenne / p50 / p99 / pic) :

| Passe | Moyenne | p50 | p99 | Pic |
|---|---|---|---|---|
| `nuages_marche` | 0,3357 | 0,2683 | 0,9615 | 1,8217 |
| `nuages_ciel` | 0,1970 | 0,2068 | 0,5939 | 1,3568 |
| `ocean_fft` | 0,1473 | 0,1413 | 0,2294 | 0,9861 |
| `main_transparent_pass_3d` (pluie + composition des nuages) | 0,0787 | 0,0778 | 0,1167 | 0,9236 |
| `nuages_reconstruction` | 0,0358 | 0,0338 | 0,0604 | 0,6758 |
| `nuages_ombre` | 0,0257 | 0,0236 | 0,0369 | 0,5161 |
| `nuages_ciel_composition` | 0,0136 | 0,0133 | 0,0215 | 0,5028 |
| **Somme des moyennes** | **0,835** | | | |

Passes de Bevy les plus lourdes, même variante : `lightprobe_irradiance_map` 0,49 ms, `atmosphere_luts`
0,38 ms, `lightprobe_radiance_map` 0,27 ms, `main_opaque_pass_3d` 0,13 ms (p99 1,68 ms, océan compris).

Constats :
- Le module météo coûte **~0,8 ms GPU** en moyenne (pire passe au p99 : `nuages_marche` 0,96 ms), sous le
  budget de 4 ms. Le filtrage de la carte d'environnement par Bevy (0,76 ms) coûte presque autant que tout le
  module.
- Les mesures sur llvmpipe (étapes 9 à 18) étaient 50 à 100 fois plus lentes et ne disent rien du coût réel.
- **Variante ocean, 1er passage faussé** : 66 FPS, p50 à 16,6 ms (cadence de 60 Hz) pour 2,95 ms de GPU.
  Relancée seule à 06:20 UTC, fenêtre au premier plan sans y toucher : **360 FPS**, p50 1,94 ms, GPU 1,74 ms.
  Le premier passage était donc un accident de mesure (cause exacte non établie : focus de la fenêtre le plus
  probable). L'océan coûte ~0,33 ms GPU de plus que la base (1,74 contre 1,41 ms en moyenne). On garde la ligne
  faussée dans le tableau pour la traçabilité.
- Toutes les variantes ont un p99 vers 16–17 ms et un 1 % low de 48–57 FPS. Lecture de `frames.csv` image par
  image : ce ne sont pas des à-coups isolés mais des **blocs de plusieurs secondes calés à 60 Hz** (chaque image
  16,2–17,1 ms, GPU 1,6–4 ms) : base 284 images > 10 ms, presque toutes entre 19 et 25 s ; ocean (relance) 703,
  entre 0–5 s et 30–40 s ; complet 688, presque toutes entre 0 et 15 s. Même phénomène que le 1er passage ocean,
  en plus court, extérieur au rendu (présentation Windows, focus ou fenêtre recouverte : non établi). Les temps
  GPU restent valables ; **FPS moyens, p99 d'image et 1 % low sont pollués et ne se comparent pas entre
  variantes**.
  Le banc note maintenant, pour chaque image, si la fenêtre a le focus et si le système la dit recouverte
  (colonnes `focus` et `masquee` de `frames.csv`, totaux `images_sans_focus` et `images_fenetre_masquee` du
  résumé) : à la prochaine mesure, on saura si ces blocs coïncident avec une perte de focus.
- Pire image de base : 110 ms (une seule au-dessus de 33 ms), probablement au début de la mesure.

### 2026-11-28 (2) — module météo, fenêtre au premier plan vérifiée

- Branche `bench/focus-fenetre` (commit `a2984b47b`, même code de rendu que la mesure précédente ; le banc note
  en plus le focus de la fenêtre). Même machine, mêmes réglages. `images_sans_focus = 0` et
  `images_fenetre_masquee = 0` pour les 4 lignes.

| Variante | Images | FPS moyen | FPS 1 % low | ms moyen | ms p50 | ms p99 | ms pire | GPU moyen | GPU p99 | GPU pic |
|---|---|---|---|---|---|---|---|---|---|---|
| base | 21 818 | 545,4 | 350,9 | 1,833 | 1,715 | 2,694 | 3,343 | 1,431 | 1,973 | 2,580 |
| ocean | 18 268 | 456,7 | 140,2 | 2,190 | 2,014 | 4,382 | 16,614 | 1,721 | 3,432 | 4,878 |
| nuages | 13 988 | 349,7 | 124,9 | 2,860 | 2,691 | 4,997 | 16,767 | 2,285 | 3,961 | 5,200 |
| complet | 13 661 | 341,5 | 118,6 | 2,928 | 2,756 | 5,125 | 16,496 | 2,333 | 4,063 | 5,498 |

Passes rejetées : un passage nuages entièrement sans focus (2 401 images sur 2 401, 60,0 FPS pile), un autre qui
perd le focus à 6 s (117 FPS). Le passage gardé est le troisième (06:59 UTC).

Constats :
- **Les blocs calés à 60 Hz de la première mesure venaient de la perte de focus** : 100 % des images du passage
  rejeté sont à `focus = 0`, aucune n'est « masquée ». Fenêtre au premier plan, base n'a plus aucune image
  au-dessus de 10 ms. Les FPS de la première mesure sont à oublier ; ses temps GPU étaient justes.
- Coût GPU moyen par rapport à la base : océan +0,29 ms, nuages (avec l'océan) +0,85 ms, complet +0,90 ms.
- **À-coup réel, variantes avec océan** : 44 à 45 images de 13 à 16,6 ms, focus présent, GPU à 1,6–2,5 ms, aux
  mêmes instants dans ocean, nuages et complet (7,02 / 9,23 / 10,77 / 12,08 s…), aucune dans base. Cause : la
  reconstruction de la grille du rivage, faite dans l'image à chaque quart de grille (128 m) parcouru par la
  caméra. Le parcours du banc rejoué hors rendu donne 45 reconstructions aux mêmes instants (7,00 / 9,21 /
  10,75 / 12,06 s…), 17,5 à 23,6 ms chacune sur la machine de développement (le fond du banc appelle un bruit de
  Perlin par case ; l'étape 6 annonçait 2,8 ms pour un fond simple). Corrigé à l'étape 19 de `meteo.md`
  (construction en tâche de fond) : **à remesurer**.

### 2026-11-28 (3) — après l'étape 19 (grille du rivage en tâche de fond)

- Branche `meteo/rivage-arriere-plan` (commit `3cd9d365b`), même machine, mêmes réglages, 0 image sans focus.
  Fenêtre réelle 1920 × 1080 cette fois (1920 × 1009 aux mesures précédentes : ~7 % de pixels en plus).

| Variante | Images | FPS moyen | FPS 1 % low | ms moyen | ms p50 | ms p99 | ms pire | GPU moyen | GPU p99 | GPU pic |
|---|---|---|---|---|---|---|---|---|---|---|
| ocean | 18 735 | 468,4 | 217,7 | 2,135 | 1,989 | 4,149 | 5,890 | 1,680 | 3,359 | 4,925 |
| complet | 13 630 | 340,7 | 183,9 | 2,935 | 2,800 | 4,983 | 6,778 | 2,347 | 4,042 | 5,497 |

Constats :
- **Les 45 à-coups ont disparu** : plus aucune image au-dessus de 10 ms (45 avant dans chaque variante), rien aux
  instants 7,02 / 9,23 / 10,77 s. Pire image 16,6 → 5,9 ms (ocean) et 16,5 → 6,8 ms (complet) ; 1 % low
  140 → 218 FPS et 119 → 184 FPS. Coût GPU moyen inchangé (1,72 → 1,68 ms et 2,33 → 2,35 ms).
- Images restantes au-dessus de 5 ms (30 en ocean, 131 en complet, toutes ≤ 6,8 ms) : groupées à 0–0,7 s, vers
  8 s et à 39,6–40 s, avec un GPU à 3,4–5,5 ms. Ce sont des vues chargées du parcours, pas des à-coups CPU.
- base et nuages non remesurées sur cette branche.

### 2026-11-28 (4) — pluie réaliste (étapes 20 à 22)

- Branche `meteo/eclaboussures` (commit `7e1a8229f`), même machine, variante complet, tempête, 1920 × 1080,
  0 image sans focus dans les deux passages.

| Passage | Images | FPS moyen | FPS 1 % low | ms moyen | ms p50 | ms p99 | ms pire | GPU moyen | GPU p99 | GPU pic |
|---|---|---|---|---|---|---|---|---|---|---|
| avec éclaboussures | 13 396 | 334,9 | 179,2 | 2,986 | 2,847 | 5,180 | 10,178 | 2,377 | 4,292 | 5,322 |
| `MCF_ECLABOUSSURES=0` | 13 621 | 340,5 | 183,2 | 2,937 | 2,810 | 5,101 | 8,715 | 2,343 | 4,221 | 5,381 |
| avant (mesure (3), étape 19) | 13 630 | 340,7 | 183,9 | 2,935 | 2,800 | 4,983 | 6,778 | 2,347 | 4,042 | 5,497 |

Constats :
- Passe `pluie_impacts` : 0,0235 ms en moyenne (p99 0,028, pic 0,51). Éclaboussures complètes (passe + dessin) :
  +0,034 ms de GPU moyen, −5,6 FPS (340,5 → 334,9).
- Ronds de pluie (mer et sol), ruissellement et nouvelles gouttes restent actifs dans les deux passages : leur
  coût est l'écart avec la mesure (3), soit −0,004 ms : **invisible dans le bruit de mesure**.
  `main_transparent_pass_3d` (pluie, éclaboussures, composition des nuages) : 0,080 ms dans les deux cas.
- **Réserve** : le parcours du banc passe l'essentiel de son temps en altitude ; les ronds et le ruissellement
  ne sont calculés qu'à moins de 35–40 m des surfaces. Leur coût au ras du sol, écran plein de sol mouillé,
  n'est pas isolé par cette mesure (pic GPU inchangé : 5,3 ms contre 5,5 ms avant, sur les vues près de la plage).
- Une image à 10,2 ms à 28,84 s dans le passage avec éclaboussures (GPU 2,1 ms : à-coup CPU isolé, absent de
  l'autre passage, non expliqué).

### 2026-11-28 (5) : écume du rivage (étape 24)

RTX 3070, Ryzen 9800X3D, Vulkan, 1920 × 1080, sans vsync, MSAA ×4, preset tempête, 40 s, fenêtre au premier plan
(0 image sans focus, 0 fenêtre masquée). Avant = `meteo/son-niveau` (e52e852), après = `meteo/ecume-rivage`
(3ec4ddc). Un seul run par cas.

| Mesure | FPS moyen | GPU moyen | GPU p99 | Image p99 | Pire image | Images > 10 ms | FPS 1 % bas |
|---|---|---|---|---|---|---|---|
| océan avant | 453,5 | 1,748 ms | 3,469 ms | 4,282 ms | 10,199 ms | 1 | 208,9 |
| océan après | 458,1 | 1,730 ms | 3,646 ms | 4,411 ms | 6,364 ms | 0 | 203,4 |
| complet avant | 333,1 | 2,393 ms | 4,232 ms | 5,183 ms | 6,204 ms | 0 | 182,3 |
| complet après | 332,2 | 2,421 ms | 4,536 ms | 5,422 ms | 7,245 ms | 0 | 170,9 |

Moyenne : écart dans le bruit. p99 GPU en hausse de 0,18 et 0,30 ms, non attribuable avec un seul run. Le trajet
du banc passe peu de temps près du rivage : le coût au bord de l'eau, caméra au sol, n'est pas isolé.
