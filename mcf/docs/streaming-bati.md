# Streaming du bâti et du décor (consigne C-2026-12-15-E3)

État : **brouillon** (2026-12-15), écrit par lecture du code, AVANT la mesure. Les budgets chiffrés ci-dessous sont des
valeurs de départ ; la mesure AVANT / APRÈS les fixe.

## But

Bâtiments et décor de la carte d'Aroun chargés et déchargés autour de la caméra **sans à-coup**, avec le **même
mécanisme** dans l'éditeur et dans le jeu. Génération hors du fil principal, budget de temps par image, priorité à
la distance, LOD (E-41, #176), instanciation GPU des modèles répétés.

## Ce qui existe (lu dans le code, 2026-12-15)

- Jeu : `mcf_monde::rendu::bati` (`McfBatiPlugin`).
  - `construire` : à chaque révision du monde, **tous** les blocs de bâtiments de la carte, par cases de 512 m,
    sur le fil principal, en une image.
  - `synchroniser` : quand l'œil change de case (200 m pour les modèles de bâtiments, 100 m pour le décor), parcours
    de **tous** les bâtiments puis de **tous** les objets de la carte (O(N), 169 000 bâtiments sur la carte cible),
    puis création de **tous** les nouveaux modèles **dans la même image** (aucun budget, aucune priorité).
  - Retrait sans hystérésis : un aller-retour sur une limite de case recharge les mêmes modèles.
- Éditeur : son propre code (`conception/modeles.rs`, `decor.rs`, `scene.rs`), qui partage seulement les fonctions
  de pose (`placement_batiment`, `placement_decor`).
- LOD : bandes par catégorie (`distances.rs`), LOD automatiques meshopt (`lod_auto.rs`, E-41 b), fondu par
  `VisibilityRange`.
- Instanciation : Bevy regroupe déjà les maillages identiques (même maillage + même matériau) en un appel de
  dessin. À vérifier par la mesure (appels de dessin) : un `.glb` chargé une fois et posé N fois partage ses
  maillages et matériaux ; une copie de matériau par pose (météo, enseigne) casse le regroupement.

Causes probables d'à-coups (à confirmer par la mesure) : le parcours O(N) au changement de case, la création de
toutes les instances de scène en une image, la reconstruction de tous les blocs à chaque révision (éditeur : à
chaque modification de la carte).

## Mécanisme proposé

Un cœur **sans rendu**, partagé : `mcf_monde::flux` (Rust pur, testé sans GPU).

1. **Index par chunk** : grille fixe de **128 m** (= `relief::BLOC_TERRAIN` × 4 m, même grille que le terrain et
   les collisions). Pour chaque chunk : identifiants des bâtiments et des objets du décor dont le centre y tombe.
   Construit une fois par révision du monde, dans une tâche (`AsyncComputeTaskPool`), pas sur le fil principal.
   Mise à jour incrémentale dans l'éditeur : seuls les éléments modifiés changent de chunk.
2. **Ensemble voulu** : chunks dont la distance à l'œil est sous la portée de la catégorie (bâtiment modélisé :
   `PORTEE_MODELE_M` ; décor : fin de sa catégorie). Recalculé quand l'œil change de chunk : coût O(chunks dans le
   rayon), plus O(N).
3. **Hystérésis** : charger sous la portée, décharger au-delà de portée + 1 chunk.
4. **File de priorité** : créations triées par distance à l'œil (le plus proche d'abord), recalculées quand l'œil
   bouge d'un chunk. Retraits : dès que possible, mais bornés eux aussi.
5. **Budget par image** (fil principal) : au plus **1,0 ms** de créations et retraits par image et au plus **32**
   instances créées par image (valeurs de départ, réglables, mesurées). Ce qui dépasse attend l'image suivante.
6. **Blocs (bâti non modélisé ou lointain)** : maillage d'une case construit dans une tâche, posé sur le fil
   principal dans le même budget. Une modification de l'éditeur ne refait que les cases touchées.
7. **LOD et instanciation** : inchangés dans le principe (E-41) ; un `.glb` est chargé une fois (handle partagé),
   ses maillages et matériaux sont partagés par toutes ses poses. Toute variante de matériau par pose est interdite
   sauf besoin prouvé (elle casse le regroupement).

Le jeu (`McfBatiPlugin`) et l'éditeur (3D) branchent leur création d'entités sur ce cœur. Ce que l'éditeur seul
affiche (sélection, gizmos, Plan) reste dans l'éditeur.

## Mesure (avant et après, même trajet)

- Carte : copie de la carte d'Aroun (skill `mcf-carte`), jamais l'original.
- Éditeur en `--release`, fenêtre 1920 × 1080, même machine (PC d'Aroun), rien d'autre de lourd en cours.
- Deux trajets fixes, rejoués par une option d'essai de l'éditeur (`MCF_TRAJET=<fichier>`, polyligne `[x, z]` +
  hauteur + vitesse) : **voiture** (1,6 m au-dessus de la route, 14 m/s) et **survol** (150 m, 60 m/s).
- Valeurs : pire image et 99e centile (ms), mémoire GPU et mémoire du processus (Mo, max), appels de dessin
  (moyenne, max), nombre de modèles créés. Résultats bruts dans `mcf/docs/mesures/streaming-bati.md`.

## Menaces

| Menace | Mesure |
|---|---|
| Carte non fiable très dense (100 000 objets dans un chunk) : file et mémoire sans fin | plafond d'instances vivantes par catégorie (départ : 20 000 décor, 4 000 bâtiments modélisés) ; au-delà, les plus lointaines ne sont pas créées ; un avertissement par chunk |
| Mémoire GPU sans limite (trop de `.glb` différents) | décharge des `.glb` sans pose vivante ; plafond de modèles différents chargés ; compteur dans `sante.rs` |
| Modèle piégé (`.glb` énorme) | validation existante (`mcf_monde::glb`, `Limites`) ; inchangé |
| Tâche de fond qui lit un état périmé | chaque résultat porte la révision et la génération ; un résultat ancien est jeté |

## Étapes

| Étape | Contenu | Preuve |
|---|---|---|
| a | Option d'essai `MCF_TRAJET` + journal des temps d'image ; mesure AVANT | tableau brut |
| b | `mcf_monde::flux` (index, ensemble voulu, hystérésis, file, budget) | tests sans GPU |
| c | `McfBatiPlugin` sur `flux` ; blocs par tâche | tests ; essai du jeu |
| d | Éditeur sur `flux` | mesure APRÈS, captures |

## Clients du streaming : végétation (consigne C-2026-12-15-N3, session Nature)

État : écrit le 2026-12-15 par lecture du code, avant toute compilation et toute mesure. Remplace
le brouillon de la session Nature (supprimé). Si `flux` change, cette section suit `flux`.

### Principe
- Un seul système de chunks : `mcf_monde::flux`. La végétation est un client de plus, sans second index ni second
  ordonnanceur.
- **Arbres et buissons** : un `Flux` par couche, clé = chunk de 128 m (`flux::Chunk`). L'`Index` de la couche
  contient les chunks qui ont au moins une cellule peinte (cellule de génération `mcf_vegetation` = 64 m, donc
  4 cellules par chunk), placés au centre du chunk. Taille de l'index : chunks peints seulement (carte de 32 km
  pleine = 62 500 chunks au plus).
- **Herbe (V5)** : pas de `Flux`. Anneau de tuiles fixes autour de la caméra, généré sur le GPU (voir plus bas).
  Raison : une clé par tuile de 16 m sur toute la carte ferait un index de 4 millions d'éléments, sans état utile
  côté CPU.
- Génération **déterministe** (graine de la carte + coordonnées de cellule) : un chunk qui sort puis revient redonne
  les mêmes plantes. Aucun état gardé après la sortie.

### Distances et LOD (valeurs de départ, fixées par la mesure)
| Couche | Portée | Marge (`Flux::avec_marge`) | Niveaux |
|---|---|---|---|
| Arbres | 2 000 m | 128 m | LOD0 < 60 m, LOD1 < 150 m, LOD2 < 300 m, imposteur au-delà |
| Buissons | 300 m | 40 m | LOD0 < 50 m, LOD1 < 120 m, LOD2 au-delà |
| Herbe | anneau de 80 m | — | un niveau, fondu de densité de 60 à 80 m |

- LOD : fichiers `<nom>_LOD1.glb` / `<nom>_LOD2.glb` à côté du modèle (présents pour les modèles RTL). Absents :
  le niveau précédent sert, sans erreur. Passage d'un niveau à l'autre par `VisibilityRange` avec fondu (pas de
  saut), comme le bâti (E-41).
- Ombres : LOD0 à LOD2 projettent ; imposteurs sans ombre portée (`NotShadowCaster`).

### Imposteurs (au-delà de 300 m)
- Une image par espèce : **8 angles** autour de l'axe vertical (vue latérale, tangage 10°), 256 × 256 par angle,
  couleur + normale + découpe alpha, rendus **par le moteur** au chargement du modèle LOD2 (caméra orthographique,
  `RenderTarget::Image`). Cache disque hors git, clé = hachage du `.glb` ; refait si le `.glb` change.
- Affichage : un maillage carré par instance, tourné vers la caméra autour de Y ; le shader choisit l'angle le plus
  proche et fond les deux voisins (pas de saut en tournant).
- Instanciation : un seul maillage et un seul matériau par espèce → un appel de dessin par espèce et par chunk
  (regroupement de Bevy). Si la mesure montre trop d'appels, un lot par chunk (un maillage fusionné des carrés du
  chunk) est l'étape suivante.

### Travail par chunk
1. Entrée (`Flux::prochain`) : tâche de fond (`AsyncComputeTaskPool`) qui tire les plantes des 4 cellules (densité
   peinte, biomes, neige d'altitude, routes et bâtiments écartés : même tirage que l'aperçu N1) → liste bornée
   `(modèle, transform)`. Le résultat porte la révision de la végétation ; un résultat périmé est jeté.
2. Fin de tâche, sur le fil principal, dans le budget : une entité parent par chunk, puis une entité par plante et
   par niveau (LOD0, LOD1, LOD2, imposteur), chacune avec sa `VisibilityRange`.
3. Sortie (`Flux::prochain_retrait`) : `despawn` du parent du chunk. Tâche encore en cours : abandonnée.
4. Pinceau de l'éditeur : les chunks touchés passent par `Flux::oublier` + retrait, puis reviennent dans la file :
   pas d'attente de la sortie. Visé : 1 km² visible moins d'une seconde après le geste.

### Budgets donnés par l'hôte
- Tâches de génération en vol : 2 (éditeur), 4 (jeu).
- Par image : au plus 1,0 ms et 2 000 entités créées (valeur de départ ; un chunk de forêt dense = ~500 arbres).
- Plafond par chunk : 2 000 arbres, 8 000 buissons. Au-delà, le chunk est coupé et un avertissement l'indique.
- Ordre : arbres avant buissons ; dans une couche, le plus proche d'abord (ordre de `Flux`).

### Herbe (V5)
- Anneau de tuiles de 16 m autour de la caméra (rayon 80 m, ~80 tuiles), recentré quand la caméra change de tuile.
- Chaque tuile : un maillage de brins généré une fois (positions dans la tuile, graine fixe), posé par instance.
  Le shader de vertex lit la carte des biomes (`sol_biome`, 4 m par texel) et la densité de la couche herbe :
  un brin au-dessus de la densité locale est écrasé à zéro. Vent léger : balancement par le temps et la position.
- Fondu : densité multipliée par une rampe de 60 à 80 m. Pas d'ombre portée de l'herbe.
- **Écrit le 15/12 sans compiler (v1, écarts à valider par Boss)** — essai : `MCF_HERBE_DENSE=1`
  (`HERBE_DENSE`, aujourd'hui dans `mcf_monde::rendu::nature`) :
  - Touffes tirées sur le **CPU** en grille (`mcf_vegetation::Generateur::generer_grille` : un point au hasard par
    case, mêmes filtres que le tirage de Poisson — densité peinte, bosquets, pinceaux, routes, bâtiments, mer, sol
    dur, pente, altitude, neige — sans règle d'espacement). Pas = √(10 000 / (densité de la strate × 12)) : prairie
    900/ha → 0,96 m. Raison : les filtres existent et sont testés ; une tuile = ~280 touffes, < 1 ms.
  - Modèles = touffes RTL des palettes (20 à 60 triangles, texture alpha), en **lots instanciés** (un appel par
    tuile et par modèle), sans entité ni ombre. Vent : `MateriauLointain::vent` (0,4 m à 1 m de hauteur, carré de la
    hauteur), balancement + rafale lente dans `instances.wesl` (`globals.time`). Pas encore lu dans `mcf_meteo`.
  - Anneau : clé = tuile de 16 m dans `mcf_monde::rendu::nature` (avant N5 : `nature_flux`) (même machinerie que les chunks : tâches, budget, refaits au
    pinceau). L'index de l'herbe ne contient que les tuiles peintes à moins de 80 + 8 + 16 m de l'œil, refait quand
    l'œil change de tuile : jamais d'index sur toute la carte.
  - Écarts acceptés par Boss (15/12) à condition de : sortie de Poisson inchangée (test d'empreinte), coût mesuré
    (> 2 ms : regrouper par anneau ou baisser la portée). **Étape suivante : vent lu dans `mcf_meteo`** (force et
    direction du vent de la météo vers `MateriauLointain::vent` et une direction dans le bloc uniforme).
  - Fondu : chaque touffe a sa fin de vue tirée entre 0,35 et 1 × la distance de la plante (70 m), fondu tramé de
    12 m : la densité baisse de ~25 m à 70 m, sans bord net.

### Collisions
- Arbres seulement (cylindre du tronc), même tirage que le rendu, dans le rayon de physique de l'hôte. Le serveur
  n'a pas besoin du rendu.

### Mesure (même vue, avant / après)
- Vues : forêt à 200 m et à 900 m (P1 = (−870, −1140), scénario Nature `essai_n2.py`).
- Valeurs : `image_ms` (10 relevés, min / médiane / max), instances vivantes par couche et par niveau, chunks
  vivants et en attente (`Flux::vivants`, `Flux::en_attente`), au pont `etat`. Temps GPU : à ajouter au pont
  (`RenderDiagnosticsPlugin`), sinon dit « non mesuré ».

### Menaces
| Menace | Mesure |
|---|---|
| Densité peinte hors bornes ou carte trafiquée | plafond par chunk, tirage borné, avertissement, pas de panique |
| Modèle absent du catalogue | plante ignorée et comptée (panneau Nature) ; aucun chemin venu de la carte n'est chargé |
| Cache d'imposteurs corrompu ou piégé | taille et format vérifiés à la lecture ; sinon refait depuis le `.glb` |
| Résultat de tâche périmé | révision portée par le résultat, jeté si ancienne |

### Étapes
| Étape | Contenu | Preuve |
|---|---|---|
| N3-1 | Forêt sombre de loin : couverture alpha conservée dans les mipmaps du feuillage (`revetement::mipmaps_decoupe`, appliqué par `mipmaps_modeles` à toute texture de couleur d'un matériau `AlphaMode::Mask`), couleur pondérée par l'alpha ; normales des cartes : non fait | capture à 200 m : teinte de couronne proche de la vue de près (mesure RVB) |
| N3-2 | Client arbres + buissons sur `flux`, LOD1 / LOD2 ; aperçu N1 retiré. Code : `mcf_editor/src/conception/nature_flux.rs` (écrit le 15/12 sans compiler). Rendu refait le 15/12 sur décision de Boss (sans compiler) : modèles aplatis une fois ; niveau proche (avant la fin de la 1re bande) = une entité par primitive, flux proche à part ; au-delà = lots instanciés `mcf_monde::rendu::instances` (une entité par chunk et par (maillage, matériau, bande), passe juste avant l'opaque, sans ombre). Provisoire jusqu'à N3-3 : arbres à 1 000 m (LOD2 de 150 à 1 000 m), herbe dans `flux` à 80 m (sans ombre) jusqu'à N3-4 | tests sans GPU ; forêt visible à 900 m |
| N3-3 | Imposteurs 8 angles. Code (15/12, sans compiler) : `mcf_monde::rendu::imposteurs` (cuisson par 2 × 8 caméras orthographiques dans deux atlas 512 × 64, couleur sans éclairage + normale du modèle ; fin quand textures chargées et pipelines au repos 3 images de suite) ; shader des lots, variante `IMPOSTEUR` (carré tourné vers la caméra, 2 angles fondus, lecture 2 × 2) ; arbres : 4e bande 1 000 à 2 000 m, `distance_m` des arbres des palettes 1 500 → 2 000. Écarts « v1 » acceptés par Boss : tuiles de 64 px (à 1 400 m : si l'imposteur scintille, mipmaps de l'atlas ou 128 px), vue latérale sans tangage, sans cache disque (le jeu cuit aussi au premier besoin : mesurer la pire image pendant une cuisson, `image_ms_pire` de `mcf.etat`). Avant : normales sphériques du feuillage (décision de Boss après N3-2), même matériau pour entités et lots | forêt visible à 2 km, sans trou ni saut ; images/s avant / après |
| N3-4 | Herbe dense (V5). Code (15/12, sans compiler) : `Generateur::generer_grille`, `MateriauLointain::vent` + `balancement` (shader des lots), tuiles d'herbe de `mcf_monde::rendu::nature` depuis N5 (`MCF_HERBE_DENSE=1`) | capture de près, vent ; images/s avant / après |
| N5 | Plugin générique `McfNaturePlugin` (`mcf_monde::rendu::nature`, code de `nature_flux.rs` déplacé, 15/12 sans compiler) : même rendu pour l'éditeur et le jeu. Interface : `SourceNature` (instantané : végétation, relief, obstacles ; `remplacer` / `retoucher` par disques de pinceau), `OeilNature` (caméra marquée), `CatalogueNature` (identifiant → chemin `.glb`, racine des LOD), `ReglagesNature` (imposteurs, herbe dense, réglage par couche, tâches, budget, couches de rendu). Sortie : `NatureFlux::bilan` / `manquants`, marqueur `PlanteNature`. Sans rendu : tirage seul. L'éditeur garde dans `nature_flux.rs` le branchement (instantané, pause pendant un geste, catalogue de la bibliothèque, bilan dans `Edition`) | test `MinimalPlugins` + `AssetPlugin` sans panique ; empreinte du tirage identique à l'ancien code ; capture avant / après identique |

## Ce qui n'est pas vérifié

Tout ce document vient de la lecture du code : aucun chiffre n'est encore mesuré.
