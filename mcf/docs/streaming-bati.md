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

## Ce qui n'est pas vérifié

Tout ce document vient de la lecture du code : aucun chiffre n'est encore mesuré.
