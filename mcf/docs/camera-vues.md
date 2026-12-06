# Vues de caméra : 1re personne, 3e personne (3 distances), libre

Demande d'Aroun (2026-12-06, redite) : comme dans GTA, plusieurs vues de caméra, à pied et en véhicule. Il joue et
filme des vidéos de démonstration : la caméra unique qui revient toujours derrière le véhicule le gêne.

## Décisions (Engine, 2026-12-06)

- **Un seul module de logique** dans le moteur : `mcf_core::vues`. Il calcule la pose de la caméra (position,
  rotation) à partir de la vue choisie, de la pose de la cible et des entrées. Il ne lit ni le clavier ni la souris,
  et il ne touche pas au rendu : `mcf_core` reste compilable pour le serveur dédié (pas de rendu).
- **Deux clients** : l'éditeur (`mcf_editor`, mode conduite / vol, puis promenade à pied) et le jeu (`rtl_camera`,
  intégré par Game). Chaque client lit ses entrées (l'éditeur respecte `ZoneVues` et egui), les donne au module,
  et écrit le `Transform` de sa caméra. Environ 40 lignes de colle par client.
- **Cinq vues**, une touche pour passer à la suivante :
  `PremierePersonne` → `Proche` → `Moyenne` → `Eloignee` → `Libre` (si autorisée) → `PremierePersonne`.
- **Touche : C** (comme BeamNG). La vue choisie est gardée **par contexte** (à pied / véhicule terrestre /
  hélico) : sortir du véhicule rend la vue à pied d'avant.
  - Éditeur : C est déjà « physique des bâtiments coupée » en promenade. Cette bascule passe sur **K**.
  - Jeu : C et V sont libres aujourd'hui (aucun usage dans `modules/`).

## Les vues

| Vue | À pied | Véhicule (r = demi-diagonale de la caisse, `dimensions_m`) |
|---|---|---|
| `PremierePersonne` | œil de la tête (os `mixamorig:Head` + 0,10 m, sinon cible + 1,62 m) | `SOCK_SIEGE_CONDUCTEUR` + 0,62 m en Y (œil au-dessus de l'assise) |
| `Proche` | 2,0 m, épaule 0,35 m | 2,2 × r (berline 4,5 × 1,9 × 1,4 m : 5,6 m) |
| `Moyenne` | 3,8 m (distance actuelle du jeu) | 3,2 × r (8,1 m) |
| `Eloignee` | 6,5 m | 4,8 × r (12,1 m) |
| `Libre` | détachée : reste où elle est | détachée : reste où elle est |

- **1re personne en véhicule** : le socket `SOCK_SIEGE_CONDUCTEUR` est déjà au contrat (`mcf-livraison-asset` § 2).
  Sans socket : point déduit de la fiche, `x = −0,22 × largeur` (conduite à gauche), `y = 0,35 × hauteur` (origine du modèle au sol),
  `z = −0,05 × longueur`, puis + 0,62 m. Regard libre à la souris : lacet ± 150°, tangage ± 60°, retour lent vers
  l'avant quand la souris ne bouge plus (2 s). Hélico : même règle (socket du pilote).
- **3e personne** : orbite autour du point visé (cible + hauteur), molette = distance fine **dans** la vue
  (± 30 %), souris = lacet / tangage. En véhicule, la caméra revient derrière le véhicule (comportement actuel de
  `conduite.rs`) sauf pendant que le joueur la tourne, et 1,5 s après.
- **Libre** : la caméra ne suit plus rien. Elle reste à sa place quand le véhicule part (plan fixe pour une vidéo).
  Clic droit maintenu = tourner + ZQSD / flèches pour se déplacer, A / E pour monter / descendre, Maj = vite.
  Pendant le clic droit, ces touches vont à la caméra, pas au véhicule. Sans clic droit, le curseur reste libre :
  Aroun peut bouger les curseurs du tableau (saleté, usure, météo).

## Anti-mur et sol

- Trait `Obstacle` : `fn lancer(&self, de: Vec3, vers: Vec3) -> Option<f32>` (fraction du segment touchée).
  L'éditeur donne le sol (`Monde`, hauteur du relief) ; le jeu donne `MondeCollision`.
- Rapprochement immédiat, éloignement lissé, 0,2 m avant la paroi, jamais sous le sol + 0,3 m : même règle que
  `rtl_camera::distance_libre` aujourd'hui (le module reprend ce code, Game le retire ensuite de son côté).
- 1re personne : pas de lancer (l'œil est dans l'habitacle ou la tête).
- Libre : la caméra ne passe pas sous le sol ; elle traverse les murs (outil de vidéo).

## Modèle de permissions et menaces

| Menace | Mesure |
|---|---|
| Vue libre en multijoueur = voir à travers les murs, espionner (triche RP) | `Libre` seulement si le client a `libre_autorisee` : éditeur toujours ; jeu seulement en solo ou pour un compte admin, valeur donnée par le **serveur** (jamais par un fichier local). La touche saute la vue sinon. |
| 3e personne éloignée pour regarder par-dessus un mur | Anti-mur (la caméra ne passe pas une paroi) ; distance bornée à 4,8 × r. |
| Fiche ou modèle non fiable (socket absurde, dimensions nulles ou énormes) | Socket hors de la boîte de la caisse = ignoré ; dimensions bornées (0,5 à 30 m) avant tout calcul ; valeurs non finies refusées. |

Aucune donnée réseau, aucun fichier écrit par le module. La vue choisie n'est pas encore gardée entre deux lancements.

## Étapes

1. `mcf_core::vues` : types (`Vue`, `Contexte`, `EtatVues`, `PoseCible`, `EntreesVue`, `Obstacle`), fonction
   `avancer(&mut self, cible, entrees, dt, obstacle) -> Transform`, tests unitaires (cycle des vues, libre sautée
   sans autorisation, anti-mur, retour derrière le véhicule, socket hors caisse ignoré, valeurs non finies).
2. Éditeur, mode conduite et vol : `conduite.rs` `suivre` remplacé par le module ; caméra 3D de l'éditeur rendue
   à la sortie comme aujourd'hui. Captures des 5 vues (skill `mcf-essai-ecran`).
3. Éditeur, promenade à pied (C → vues, K → collisions des bâtiments).
4. Consigne à Game : `rtl_camera` utilise le module (à pied, puis véhicules), `libre_autorisee` donnée par le serveur.

Critère de fin : les 5 vues à l'écran dans l'éditeur en conduite et dans le jeu à pied, captures dans la PR,
clippy `-D warnings` et tests de `mcf_core` et `mcf_editor` verts.
