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
