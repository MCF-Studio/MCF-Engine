# E3 — Terrain lointain regroupé (spec courte, 2026-12-15)

Consigne : C-2026-12-15-E3, piste (1) de Boss. But : moins d'entités maillées dans l'éditeur, pour aller vers
≥ 60 i/s en survol sur la carte d'Aroun avec modèles (31,6–31,9 i/s le 15/12, ombres corrigées après).
Statut : étapes 0 et 1 **faites** (2026-12-15) ; étape 2 **en attente** (décision de Boss après une mesure avec
modèles).

## Constat (lecture du code, sans mesure)

Carte d'Aroun : 32 × 32 km, relief à 4 m → 8 001 × 8 001 points ; `morceaux_terrain` (`mcf_monde/src/rendu/
maillage.rs`) coupe la carte en morceaux de `TUILE` = 128 points source (512 m), sous-échantillonnés au pas 8 :
**63 × 63 = 3 969 morceaux** de 16 × 16 carreaux (512 triangles chacun). Chaque morceau existe en :

| Entités | Où | Vues | Nombre |
|---|---|---|---|
| Morceau grossier 3D (`MorceauGrossier`) | `mcf_monde/src/rendu/terrain.rs` (`grossier`) | caméra 3D + 3 cascades | 3 969 |
| Morceau du Plan (`Partie::Terrain`) | `mcf_editor/src/conception/scene.rs` (≈ l. 390) | caméra Plan | 3 969 |
| Courbes de niveau du Plan | même boucle | caméra Plan | ≤ 3 969 |
| Tuiles fines 3D (`TuileFine`) | `terrain.rs` (`fin`) | 3D | ≈ 30 (1 500 m) |

En disposition « perspective », **le Plan reste actif** (mini-carte en incrustation) : il voit toute la carte à
chaque image, soit ≈ 7 900 entités pour une vignette de 340 px au plus. Total ≈ 11 900 : cohérent avec les
≈ 10 800 entités maillées mesurées sans modèles (une partie des courbes est vide).
De plus, un morceau peint (`sol_peint.rs`, `poser_materiaux`) a **son propre matériau** (image de peinture par
tuile), en 3D et dans le Plan : un lot de dessin par morceau peint, par vue.

## Étape 0 — mesure de répartition (obligatoire, avant tout code)

Ajouter au journal `OMBRES` de l'outil d'essai (`trajet.rs`, feature `trajet`) : nombre d'entités `Mesh3d`
visibles par vue et par catégorie (`MorceauGrossier`, `TuileFine`, `Partie::Terrain`, courbes, bâti, décor,
nature, autre) et nombre de matériaux distincts par catégorie. Une mesure `mesure.ps1` en plus : disposition
« perspective » **sans** mini-carte (Plan inactif), même trajet. Le chiffre décide de l'ordre des étapes 1 et 2.

## Étape 1 — mini-carte sans scène Plan (si l'étape 0 la confirme)

En disposition « perspective », la mini-carte ne dessine plus la scène Plan complète : la caméra Plan reste
inactive et la mini-carte affiche une **image** de la carte (l'aperçu Plan déjà rendu, `references.json` →
`apercu_plan` 2048 px, ou une capture de la caméra Plan faite une fois dans une texture, refaite quand la carte
change), avec le repère de la caméra 3D par-dessus (UI). Le Plan complet reste pour la disposition « plan » et
« partagée ». Effet attendu : − ≈ 7 900 entités et leurs lots par image en vue 3D. Coût : une texture de
2048² (16 Mio en RGBA8), une mise à jour quand la carte change.

**Conditions de Boss (accord du 2026-12-15)** :
- Ce qui bouge reste vivant, dessiné **par-dessus** l'image en UI : position et cap de la caméra, sélection,
  repères, curseur. Seul le fond (terrain, routes, bâti) est figé.
- Image refaite automatiquement quand la carte change, avec un délai court après un geste (pas à chaque image
  d'un pinceau), et à un clic sur la vignette.
- Courbes de niveau et scène Plan entière actives **seulement** quand la vue Plan est affichée en grand.

**Fait (2026-12-15, `minicarte.rs`)** : caméra hors écran (HDR, sans tonemapping, ordre −1) qui dessine la scène
Plan dans une image de 1024² (4 Mio), active 3 images par refait (60 au premier : compilation des pipelines),
refaite 0,4 s après le dernier changement (révisions, calques, scène, matériaux du Plan ; 2 s au plus pendant un
geste long) et au retour en vue 3D. Caméra Plan inactive en « perspective » ; gizmos du Plan coupés ; caméra 3D
(position, cap), sélection (bâtiments, objets) et curseur dessinés en egui par-dessus.

Mesures (carte d'Aroun **sans modèles**, survol 35 s, 1600×900, vsync, release sans LTO, 2026-12-15) :

| | i/s moy | 1 % low | p99 ms | GPU ms | triangles |
|---|---|---|---|---|---|
| e0, mini-carte = scène Plan | 35,3 | 27,6 | 32,7 | 7,94 | 2 456 058 |
| e0, Plan inactif (sans mini-carte) | 60,0 | 37,0 | 24,5 | 4,62 | 42 045 |
| e1, mini-carte en image | 60,0 | 37,1 | 24,5 | 4,92 | 42 047 |

Répartition e0 : caméra 3D 10–11 entités ; caméra Plan 6 795 (terrain 3 969 / 282 matériaux, courbes 2 818).
Pas mesuré : avec modèles, voiture, carte dense. Non vérifié à l'écran : refait après un geste d'édition.

## Étape 2 — macro-morceaux 3D au loin

- Au-delà d'une distance `D_MACRO` (proposition : 3 000 m), la 3D affiche des **macro-morceaux** de K × K
  morceaux (proposition K = 4 : 2 048 m, 16 × 16 = 256 macro-morceaux pour la carte) au lieu des morceaux
  grossiers. Densité : 32 × 32 carreaux par macro-morceau (un point tous les 64 m, assez au-delà de 3 km ;
  à confirmer par capture). Bande 1 500 m → `D_MACRO` : morceaux grossiers actuels, inchangés.
- Bascule par `VisibilityRange` avec fondu, comme fin ↔ grossier (`portee_grossier`, `FONDU_M`). Les macro-
  morceaux n'ont **pas de matériau peint par tuile** : un seul `MateriauMeteo` partagé (biomes du shader, calculés
  par la position) + une image de peinture réduite par macro-morceau (assemblage des images des K × K tuiles,
  64 px par tuile) seulement si la capture à 3 km montre une différence visible. Sinon, pas d'image.
- `NotShadowCaster` sur les macro-morceaux : la dernière cascade s'arrête à 1 200 m (`PorteeOmbres::EDITEUR`).
- Refaits par zone comme les morceaux grossiers (`signaler`), un macro-morceau par image au plus.
- Jeu : même module (`mcf_monde::rendu`), réglable par l'hôte (`TerrainRendu`), **désactivé par défaut** jusqu'à
  l'essai de Game (Game décide avec la qualité graphique).
- Effet attendu : − ≈ 3 700 entités en 3D au-delà de 3 km (selon la vue), et les lots des matériaux peints
  lointains.

## Critère de fin

Tableau AVANT / APRÈS brut (`mesure.ps1`, carte d'Aroun + dense, survol + voiture, avec modèles) par étape ;
captures même vue (150 m et 1 000 m vers le bourg, hauteur d'homme) sans couture ni trou visible entre bandes ;
tests unitaires du découpage (`morceaux_terrain` → macro : couverture complète, bords partagés) ; clippy ciblé.

## Permissions, menaces, isolation

- Permissions : aucune nouvelle (rendu local, pas de réseau, pas de fichier écrit hors cache d'image).
- Menaces : carte non fiable → tailles bornées : K et la densité sont des constantes du moteur ; le nombre de
  macro-morceaux découle de `nx`, `nz` déjà validés par `mcf_carte`. Image d'aperçu : taille vérifiée avant
  chargement (≤ 4096 px), format PNG seulement.
- Isolation : sans objet (pas de données de client).

## Non retenu

- `MateriauMeteo` « bindless » : seulement si les étapes 1 et 2 ne suffisent pas (décision de Boss).
- Fusion générale de tous les morceaux en un seul maillage : casse le refait par zone et la peinture par tuile.
