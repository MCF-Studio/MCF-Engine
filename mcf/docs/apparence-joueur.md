# Apparence du joueur : création du personnage et morphologie évolutive (contrat v1)

Décision de Boss du 2026-12-18, sur la demande d'Aroun :
1. À la **première connexion**, le joueur crée son personnage : sexe, origine (ethnie), âge apparent, taille,
   carrure, visage, peau, cheveux, pilosité, yeux.
2. La **morphologie évolue** avec le mode de vie, comme dans GTA San Andreas : l'exercice fait monter le muscle,
   trop manger fait monter la masse grasse, le manque de nourriture et l'effort la font baisser.

Le prototype (référence des règles) choisit l'apparence **une fois, puis la verrouille** ; ensuite il faut le
coiffeur (REPONSES_PROTO_BRUT.md:364). Le nom en ville est celui de la carte d'identité, saisi à la création (:80).
Ce contrat reprend ces deux règles.

## 1. Partage du travail

| Partie | Qui | Dépôt |
|---|---|---|
| Corps de base exportés avec cibles de morphose (morph targets), décalages d'os, vêtements qui suivent | Studio (Codex ou Tool) | MCF Character Studio |
| Lecture des cibles, poids par entité, squelette paramétrique, propagation aux vêtements, coût mesuré | Engine | `mcf/` (crate `mcf_anim` ou nouvelle crate `mcf_apparence`) |
| Données serveur, écran de création, verrouillage, réplication, règles d'évolution du corps | Game | jeu (modules `apparence` et `morphologie`) |

Aucune partie ne contourne une autre : un manque du moteur va à Engine, un manque d'export va au Studio.

## 2. Contrat d'export (Studio → moteur)

Deux corps de base : `joueur_homme.glb`, `joueur_femme.glb`. Squelette Mixamo actuel (os `arme_main_d` gardé,
voir la note de Game du 17/12). Un seul maillage de corps skinné, nommé `Corps`.

**Cibles de morphose du corps** (noms exacts, poids 0 à 1, 0 = corps de base) :

| Groupe | Cibles | Effet |
|---|---|---|
| Origine | `origine_afrique`, `origine_asie`, `origine_europe` | macros MPFB ; la somme vaut 1, le moteur ne la vérifie pas, le jeu oui |
| Âge apparent | `age_jeune`, `age_mur` | 18 à 30 ans et 45 à 60 ans ; 0/0 = environ 35 ans |
| Carrure | `muscle_plus`, `muscle_moins`, `gras_plus`, `gras_moins` | ces 4 cibles portent aussi l'évolution du § 5 |
| Proportions | `proportions_plus`, `proportions_moins` | jambes et buste |
| Visage | 12 cibles au plus, préfixe `visage_` (ex. `visage_nez_largeur_plus`) | liste figée dans le fichier `apparence.json` de l'export |

Budget : 40 cibles au plus par corps (limite Bevy : 256). Positions et normales seulement, pas de tangentes.

**Taille** : pas une cible. Le moteur échelonne le squelette entier (facteur 0,92 à 1,08) et le jeu mesure 1,60 à
1,95 m selon le sexe. Raison : une cible ne déplace pas les os ; une échelle uniforme garde les animations justes.

**Décalages d'os** : une cible qui change la longueur d'un membre (`proportions_*`, `gras_plus`) livre aussi le
décalage des articulations concernées, dans `apparence.json` (os → vecteur en mètres, repère de repos). Le moteur
les applique en plus de la pose de repos.

**Vêtements** : chaque vêtement skinné porte les **mêmes cibles de carrure et de proportions** (transfert depuis le
corps dans Studio). Une cible absente d'un vêtement = défaut de livraison (peau à travers le vêtement).

**Matériaux** : peau en 3 tons par origine × 3 âges (textures du travail de Codex du 15/12), teinte réglable dans
le matériau ; yeux (6 couleurs) ; cheveux en cartes (8 coupes au moins, couleur réglable) ; barbe (4 au moins).

`apparence.json` liste : cibles, bornes, décalages d'os, coupes, barbes, couleurs. Le jeu le lit pour son écran.

## 3. Moteur

1. Charger les cibles d'un GLB skinné et poser des poids par entité (`MorphWeights` de Bevy).
2. Propager les poids du corps à tous les vêtements portés, par nom de cible.
3. Squelette paramétrique : échelle de taille + décalages d'os de `apparence.json`, sans casser les animations,
   pieds au sol (IK des pieds de `mcf_anim`).
4. Changement de poids progressif possible (le § 5 change la carrure en jeu sans saut visible).
5. Mesure : 50 personnages différents à l'écran, coût CPU et GPU avant/après, mémoire. LOD : au-delà d'une
   distance, poids figés ou modèle sans cibles.

## 4. Jeu : création et verrouillage

- **Écran de création** à la première connexion (pas de personnage en base) : aperçu 3D tournant, sections Identité
  (prénom, nom de la carte d'identité, sexe, date de naissance), Origine, Corps (taille, muscle, gras, proportions),
  Visage, Peau, Cheveux, Pilosité, Yeux. Boutons Aléatoire et Valider. Interface en `.mcfui`, modifiable dans
  l'éditeur.
- Après validation : apparence **verrouillée** (règle du proto). Plus tard : coiffeur (cheveux, barbe) ;
  autres services à décider (G-ouverte).
- Le muscle et le gras de départ sont le point de départ du § 5.

### Permissions (qui voit quoi, qui écrit quoi)

| Donnée | Écrit par | Lu par |
|---|---|---|
| Apparence (forme, couleurs, coupe) | le joueur une seule fois, puis le serveur seul (services) | tous les joueurs proches (réplication) |
| Nom de la carte d'identité | le joueur une seule fois | les joueurs qui voient la carte (règle des papiers) |
| Muscle et gras courants | le serveur seul | tous les joueurs proches (forme visible) ; valeurs exactes : le joueur lui-même |
| Date de naissance | le joueur une seule fois | le joueur et les métiers qui voient les papiers |

### Menaces et mesures

| Menace | Mesure |
|---|---|
| Valeurs hors bornes (personnage difforme) | le serveur borne chaque champ selon `apparence.json`, refuse le reste |
| Changer d'apparence après la création | le serveur refuse toute création si un personnage existe ; services seulement |
| Muscle ou gras modifiés par le client | calculés par le serveur seul, jamais reçus du client |
| Nom injurieux ou caractères piégés (Unicode, contrôle) | liste de caractères permis, longueur 2–24, filtre de mots, journal |
| Message de création trop gros ou répété | taille maximale, une création par compte, limite de débit |
| Apparence d'un autre joueur usurpée | la réplication part du serveur, liée à l'identifiant du personnage |

Isolation : l'apparence est liée au personnage, lui-même lié au compte ; aucune requête ne lit ou n'écrit le
personnage d'un autre compte.

## 5. Jeu : morphologie évolutive (règles proposées, à valider par Aroun)

Deux valeurs serveur, de 0 à 1 : **muscle** et **gras**. Mise à jour lente, côté serveur, toutes les minutes.

| Cause | Effet proposé |
|---|---|
| Courir, nager, vélo, salle de sport (appareils) | muscle +, gras − |
| Manger au-delà des besoins (jauge de faim déjà pleine) | gras + |
| Faim à zéro longtemps | gras −, puis muscle − |
| Rien de tout ça pendant des jours | muscle − très lent |

Ordre de grandeur proposé : passer de « normal » à « très musclé » en 6 à 10 h de jeu actif réparties sur
plusieurs jours, et pas plus de 0,05 par heure réelle. Effets en jeu proposés : endurance de course (gras −,
muscle +), force au corps à corps (muscle +). **Ces valeurs sont des propositions de Boss** : elles vont dans
`docs/13_DECISIONS_OUVERTES.md` du jeu et attendent Aroun.

## 6. Ordre

1. Studio : export des deux corps avec cibles + `apparence.json` (sans vêtements d'abord).
2. Engine, en parallèle : support des cibles et squelette paramétrique sur l'export du point 1 (ou un GLB d'essai).
3. Game, en parallèle : données, serveur, verrouillage, écran de création sur le personnage actuel ; branchement des
   cibles quand 1 et 2 sont livrés.
4. Studio : vêtements avec cibles. Game : morphologie évolutive.

## 7. Moteur : choix et format (Engine, 2026-12-18, C-2026-12-18-E3)

**Place : nouvelle crate `mcf_apparence`**, pas `mcf_anim`. Raisons : `mcf_anim` tourne sur le serveur sans
maillage ni asset ; l'apparence lit `Assets<Mesh>` et `MorphWeights` (feature `morph` de Bevy). `mcf_apparence`
dépend de `mcf_anim` (ordre avant l'IK) et seulement de crates déjà dans le dépôt (`serde`, `serde_json`,
`thiserror`) : aucune dépendance nouvelle, `cargo deny` inchangé.

**Emploi par le jeu** : poser `Apparence::new(Arc<DefinitionApparence>)` sur l'entité **visuelle** du personnage
(celle qui porte la scène glTF du corps, enfant de l'entité de jeu), puis `poser_poids(nom, v)` et
`poser_taille(v)`. Les vêtements sont des scènes enfants de cette entité : ils reçoivent les poids par nom.
`sans_transition()` à l'apparition ; sinon transition linéaire (`vitesse_poids`, 0,5 /s ; `vitesse_taille`,
0,05 /s). Déplacement : multiplier la vitesse de lecture du clip de marche par `facteur_lecture_deplacement()`
(1 / taille), sinon les pieds glissent quand le personnage avance.

**Pieds au sol** : la taille est l'échelle de l'entité visuelle, dont l'origine est au sol. Les décalages d'os
sont ajoutés à la pose animée à chaque image ; les hanches bougent pour garder le pied d'appui à la hauteur que
l'animation lui donne. L'IK de `mcf_anim` (pentes, marches) passe après.

**Format `apparence.json` v1** (lecture stricte, fichier non fiable : 64 Kio au plus, champs inconnus refusés,
noms `[A-Za-z0-9_.:-]` de 64 caractères au plus) :

| Champ | Contenu | Bornes |
|---|---|---|
| `version` | `1` | autre valeur refusée |
| `cibles` | `[{ "nom", "min"?, "max"?, "defaut"? }]` | 1 à 40 ; 0 ≤ min ≤ défaut ≤ max ≤ 1 ; sans doublon |
| `decalages_os` | `{ cible: { os: [x, y, z] } }` à poids 1, en mètres, dans l'espace de translation locale de l'os | cible connue ; 32 os par cible ; \|x\|, \|y\|, \|z\| ≤ 0,25 |
| `os_hanches`, `os_pieds` | noms de nœuds | défaut : `mixamorig:Hips`, `mixamorig:LeftFoot` / `RightFoot` |
| `coupes`, `barbes` | listes de noms (pour le jeu) | 64 au plus |
| `couleurs` | `{ groupe: ["#rrggbb"] }` (pour le jeu) | 64 groupes, 64 couleurs |

Squelette exporté en mètres, sans échelle sur l'armature (le décalage est en mètres dans le repère du parent).
Une cible `muscle_*`, `gras_*` ou `proportions_*` absente d'un vêtement : avertissement « défaut de livraison ».

**LOD** : `Apparence::figee` arrête les transitions. Le coût GPU des cibles reste tant que le maillage en porte :
au loin, le vrai gain est un modèle sans cibles (voir les mesures ci-dessous).

### Mesures du 2026-12-18 (Engine, profil **dev** : chiffres indicatifs)

Exemple `demo_apparence --nombre 50 --mesure`, rendu hors écran 1600×900, boucle non cadencée, RTX 3060 Ti,
Ryzen 7 3700X, 5 s de chauffe puis 20 s. GLB d'essai = `perso_joueur_std.glb` + 3 cibles (`muscle_plus`,
`gras_plus`, `proportions_plus`) sur le corps, la tenue et les chaussures, faites dans Blender (hors git :
`I:\cargo-cibles\essai-apparence\`). Le GLB d'origine porte déjà 1 cible (`Clignement`).

| Cas | ms/image moy. | p99 | 1 % low (i/s) | GPU moy. (ms) | GPU p99 | CPU rendu moy. | Mémoire processus |
|---|---|---|---|---|---|---|---|
| a. GLB d'origine, sans `Apparence` | 4,63 | 6,38 | 136 | 1,60 | 1,89 | 0,094 | 0,63 Gio |
| b. GLB d'essai, sans `Apparence` (poids 0) | 4,95 | 7,66 | 96 | 2,10 | 2,46 | 0,095 | 0,76 Gio |
| c. GLB d'essai, `Apparence` (poids et tailles variés) | 4,80 | 6,20 | 150 | 2,20 | 2,52 | 0,094 | 1,01 Gio |

Lecture :
- Le coût GPU vient des **cibles présentes dans le maillage**, même à poids 0 : +0,5 ms pour 50 personnages
  et 3 cibles de plus (a → b). Poser des poids non nuls coûte +0,1 ms (b → c).
- Le coût CPU des systèmes d'apparence ne se voit pas dans le temps par image (c ≈ b). Il n'est pas isolé par
  système : non mesuré à part.
- Mémoire : la colonne est une **moyenne sur les 20 s**, et elle trompe. Relecture de `frames.csv`
  (C-2026-12-18-E4) : en a, la mémoire reste plate (0,63 → 0,63 Gio). En b et c, elle monte pendant la mesure
  jusqu'au même palier : b 0,68 → 1,01 Gio (montée après 16 s), c 0,67 → 1,09 Gio (montée dès 2 s). La « hausse de
  +0,25 Gio de b à c » vient du moment de la montée, pas d'`Apparence` : en fin de mesure, l'écart b → c est de
  +0,08 Gio. `mcf_apparence` n'alloue aucun maillage (il écrit seulement des `MorphWeights` et des `Transform`).
  Reste non expliqué : la montée de ≈ 0,35 Gio avec le GLB d'essai à cibles (b et c), absente avec le GLB d'origine
  (a). Piste : création différée des textures de cibles de Bevy ou mémoire du pilote ; à vérifier avec une mesure
  plus longue (60 s) quand les vraies cibles du Studio arriveront.
- Triangles identiques dans les 3 cas (1,95 M).

**LOD — décision de Boss (2026-12-18)** : au-delà d'environ 25 m, `_LOD1` du personnage sans cibles, forme cuite parmi 3 à 5 formes types. Proposition d'origine : comme les cibles coûtent même à poids 0, figer les poids ne fait rien gagner au GPU. Au-delà
d'environ 25 m, le jeu montre le `_LOD1` du personnage **sans cibles**, avec la forme cuite à l'export (3 à 5
formes types par sexe : mince, normal, musclé, gros) ; `Apparence::figee` reste pour couper les transitions.
À mesurer avec 40 cibles réelles quand le Studio aura livré.

Recette visuelle : `I:\cargo-cibles\essai-apparence\deux-200.png` … `deux-900.png` (2 corps depuis le même GLB,
taille animée de 0,92 à 1,08). Journal : la hauteur de la cheville la plus basse divisée par la taille reste celle
du corps de base (0,0996 contre 0,0997 m) : les pieds ne quittent pas le sol. Défauts visibles sur la capture
(mains gonflées, bord de manche) : ils viennent de la cible d'essai faite au plus simple (déplacement le long des
normales), pas du moteur. Les vraies cibles viendront du Studio.
