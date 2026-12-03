# Correctif de voirie — 3 décembre 2026

## Problème et comportement corrigé

Sur Kavala, la chaussée d'une droite pouvait passer sous le relief : son maillage ne comportait que les
extrémités, alors que le terrain suivait un profil échantillonné tous les 2 m. Des carrefours conservaient
également leurs reculs lorsque leur polygone central était rejeté ; les bras courbes étaient raccordés à une
coupe projetée sur la tangente initiale, au lieu de leur extrémité réellement coupée.

- `ProfilLong::bandes_adaptees` conserve les sommets horizontaux et les coupes, puis ajoute seulement les
  stations nécessaires pour suivre le profil vertical à 2 cm près. Une droite plate garde quatre sommets
  par bande. La subdivision binaire borne le travail à O(n log n).
- `GeoTroncon::section` fournit les bords réels d'une coupe. Le carrefour partage ces sections avec ses bras,
  en Plan, en 3D et dans le terrassement.
- Si un contour arrondi n'est pas simple, une enveloppe convexe limitée aux sections remplit le centre.
  Ce repli peut rendre un carrefour très aigu plus large et moins arrondi ; il évite de laisser un trou.
- Les reculs sont calculés séparément des polygones, pour ne pas générer une première géométrie jetée ensuite.
- Le rendu appelle le maillage adaptatif dans sa reconstruction existante par zones modifiées. Aucun
  recalcul par image, changement du format de carte, densification des points éditables ni nouvelle dépendance.

Les ronds-points existants gardent leur génération circulaire ; ce correctif ne refond pas cette fonction.

## Vérification des routes

Tests : bosse et creux de 8 m sur une droite de 400 m, terrain à 4 m ; écart vertical maximal contrôlé tout au
long du profil ; droite plate sans densification ; conservation exacte des bords et onglets d'un virage plat.

Le cas isolé initial montrait 7,7788 m d'enfouissement au centre. Le maillage corrigé suit le profil et les
tests imposent une erreur au plus égale à 0,020001 m.

## Vérification des intersections

Le jeu de régression `mcf_carte/tests/donnees/intersections_kavala.json` conserve les 22 nœuds problématiques
et leurs 73 tronçons incidents. Les tests vérifient des polygones simples et la couverture de toute chaque
section de raccord, chaussée et emprise comprises. Ce sont des données de test autonomes, sans dépendance au
projet local, aux images ni à Bevy.

Sur le réseau local de 3 566 tronçons : les centres de chaussée vides malgré recul passent de **9 à 0** pour
Kavala ; aucun bord de coupe contrôlé ne reste hors de son polygone central.

## Mesures sur la grande carte

Ryzen 7 3700X, Windows, profil `bench-release`, carte locale de 32 × 32 km, 3 566 tronçons. Médiane de sept
calculs pour chaque temps. Les deux constructions de rubans utilisent la même géométrie horizontale corrigée
afin d'isoler le coût du suivi vertical.

| Mesure CPU / géométrie | Avant | Après |
|---|---:|---:|
| Géométrie complète du réseau | 26,332 ms | 27,986 ms |
| Construction des maillages de rubans | 12,399 ms | 59,554 ms |
| Sommets de rubans de tout le réseau | 183 912 | 570 014 |

Une densification uniforme aux stations du profil donnerait **3 271 550 sommets** : le découpage adaptatif
en utilise environ **82,6 % de moins**. L'erreur verticale sondée sur le réseau est de **0,019996 m**.
L'ancien maillage est plus petit, mais ne suit pas le relief : ces chiffres ne représentent pas une
accélération par rapport à un rendu correct existant.

Ces temps concernent la construction, pas chaque image. L'ouverture du projet a pris 47,230 s et est exclue
des mesures de noyau ; le calcul du relief est également exclu. FPS, temps GPU, RAM et VRAM n'ont pas été
mesurés par ce banc : aucun gain de FPS ni budget global de rendu n'est déduit de ces chiffres.

Sources et sortie brute locales : `mcf/outils/kavala/mesure_voirie_session.rs`, `carrefour_avant.rs`,
`geometrie_avant.rs`, `mesure-voirie-correctif.txt`. Les sources « avant » viennent du commit de départ de la
branche ; seuls les imports/types ont été adaptés pour la comparaison dans un même exécutable.

## Contrôles effectués

- `cargo test -p mcf_geo -p mcf_carte --lib -j 6 --quiet` : **122 tests réussis**.
- `cargo clippy -p mcf_geo -p mcf_carte --lib --tests -j 6 -- -D warnings` : réussi.
- `cargo clippy -p mcf_editor --features dev,remote -j 6 -- -D warnings` : réussi.
- Contrôle visuel de l’éditeur reconstruit : effectué en Plan et en 3D sur Kavala après redémarrage,
  puis après reprise des tracés. Ce contrôle local ne valide pas toute la grande carte.

Les pentes trop fortes, la géométrie des tracés source et les conflits avec les bâtiments restent des
contrôles cartographiques distincts : ce correctif ne les efface pas automatiquement.
