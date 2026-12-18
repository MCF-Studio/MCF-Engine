# Streaming du bâti — mesure AVANT (consigne C-2026-12-15-E3)

Spec : `mcf/docs/streaming-bati.md`. Résultats bruts, sans retouche. Dossiers complets (summary.txt, frames.csv,
passes.csv) : `I:\cargo-cibles\essai-e3\mesures\avant\` (hors git).

## Conditions

- Éditeur `mcf_editor` release, commit `bfd0306cb`, features `remote,trajet`, **sans LTO** (`CARGO_PROFILE_RELEASE_LTO=false`,
  16 unités de code : réglages de l'exe d'Aroun).
- PC d'Aroun : Ryzen 7 3700X, 16 Go, RTX 3060 Ti, pilote 610.88, Vulkan, Fifo (vsync).
- Fenêtre par défaut **1600 × 900** (la spec demande 1920 × 1080 : écart). Trajet voiture d'Aroun : 1460 × 900 lu
  dans le résumé (inspecteur ouvert ?).
- `MCF_TRAJET`, 20 s de chauffe. Copies de carte : `carte` (carte d'Aroun, 73 bâtiments, 483 objets) et
  `carte-dense` (ancienne carte, 16 533 bâtiments). Aucun autre build pendant la mesure.
- Focus : une partie des images est sans focus (colonne « sans focus ») : la fenêtre ne passait pas toujours au
  premier plan. Pas d'effet connu sur le rendu.

## Résultats

| Carte | Trajet | Images | i/s moy. | ms moy. | ms p99 | ms pire | GPU moy. / p99 (ms) | Rendu CPU moy. (ms) | Triangles | Entités maillées | Mém. processus pic (Gio) | Sans focus |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Aroun | voiture (1,6 m, 14 m/s, 150 s) | 1 798 | 12,0 | 83,5 | 99,4 | 123,9 | 16,0 / 20,6 | 0,78 | 2 456 058 | 10 809 | 2,02 | 257 |
| Aroun | survol (150 m, 60 m/s, 35 s) | 431 | 12,3 | 81,4 | 88,7 | 95,3 | 15,9 / 34,2 | 0,70 | 2 456 058 | 10 809 | 1,98 | 0 |
| dense | voiture (292 s) | 658 | 2,3 | 443,6 | 780,2 | 1 014,1 | 58,5 / 111,0 | 4,02 | 2 379 902 | 12 414 | 3,07 | 542 |
| dense | survol (68 s) | 158 | 2,3 | 432,5 | 739,9 | 881,5 | 58,8 / 128,5 | 4,00 | 2 379 902 | 12 414 | 3,31 | 142 |

Appels de dessin : non exposés par Bevy 0.20.1.

Passes GPU les plus chères (moyenne, ms) :

| Carte | `uniform_allocation` | `bin_unpacking` | `main_opaque_pass_3d` |
|---|---|---|---|
| Aroun | 6,0 | 4,7 à 4,9 | 0,7 à 0,9 |
| dense | 29,3 à 29,7 | 24,0 | 1,4 à 1,6 |

## Lecture

- Le temps d'image est **constant** sur tout le trajet (p50 proche de la moyenne) : pas d'à-coup de chargement
  visible, mais un coût fixe à chaque image.
- GPU + rendu CPU = 17 ms (Aroun) et 63 ms (dense) sur 83 ms et 440 ms. Le reste (≈ 65 ms et ≈ 380 ms) est sur le
  fil principal : systèmes de l'éditeur, **cause non mesurée** (profil Tracy à faire).
- Triangles et entités maillées ne changent pas le long du trajet : l'éditeur garde tout le bâti chargé, quel que
  soit l'endroit de l'œil.
- Sur le GPU, `uniform_allocation` et `bin_unpacking` (préparation par entité) coûtent 10 à 50 fois la passe opaque :
  le nombre d'entités, pas le nombre de triangles, limite le GPU.

## Ce qui n'est pas mesuré

Mémoire GPU, nombre de modèles créés, jeu (seulement l'éditeur), 1920 × 1080.
