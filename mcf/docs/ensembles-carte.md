# Ensembles d'objets : créer dans Scènes, poser sur la carte

État : **spec validée par Boss le 2026-12-12** (consigne C-2026-12-12-E4, point 6). Code : étapes E1 à E6.

## But (note d'Aroun dans `todo.md`)

« La section Scène, on ne peut presque rien y faire, ou ça ne marche pas. Il faut pouvoir constituer des ensembles
et les utiliser sur la carte. »

Un **ensemble** est un groupe d'objets enregistré une fois (exemple : terrasse de café = tables, chaises, parasols,
jardinières, lampadaire). Aroun le pose ensuite sur la carte autant de fois qu'il veut, en un clic.

## Décision proposée : un ensemble = un prefab de `mcf_scene`

Le format existe déjà. Il est validé, et le jeu le lit déjà (`mcf_scene`, la même crate pour l'éditeur et le jeu) :

- une entité de scène porte une position, une rotation, une échelle et un `modele` = identifiant de la
  bibliothèque d'assets, **le même identifiant que `ObjetDecor::modele`** sur la carte ;
- lumières, hiérarchie et prefabs imbriqués sont déjà gérés ;
- bornes déjà en place : 20 000 entités, champs inconnus refusés, aucun chemin de fichier.

Aucun format nouveau. Un ensemble = un fichier `<projet>/scenes/ensembles/<nom>.mcfscene.json`
(projet par défaut `mcf/jeu/`), versionné, partagé avec Joaquine par git.

Autre solution écartée : un format « presse-papiers enregistré » propre à la carte. Il double un format qui existe,
et l'onglet Scènes ne pourrait pas l'éditer.

## Parcours d'Aroun

### A. Créer un ensemble depuis la carte (le plus direct)

1. Étape Bâti : sélectionner des objets de décor (rectangle ou Ctrl+clic).
2. Clic droit → « Enregistrer comme ensemble… », saisir un nom.
3. L'éditeur écrit le prefab. Origine = centre de la sélection au sol, Y relatif au sol (`decalage_y_m`), cap,
   tangage, roulis et échelle convertis en rotation et échelle de l'entité.

### B. Créer ou retoucher un ensemble dans l'onglet Scènes

- Liste des scènes : un dossier « Ensembles ». Ouvrir, ajouter des modèles de la bibliothèque, déplacer, enregistrer.
- Ce qui manque aujourd'hui pour que ce soit utilisable (à confirmer par un essai à l'écran au créneau, liste de
  `todo.md`) : gizmo de déplacement / rotation dans la vue, Ctrl+Z fiable, pose au sol. Ces corrections font partie
  de ce chantier (étape E3).

### C. Poser un ensemble sur la carte

1. Bibliothèque de l'éditeur de carte : onglet « Ensembles » (vignette, nom, nombre d'objets).
2. Clic sur un ensemble, puis clic sur la carte : aperçu fantôme sous la souris, molette ou R pour tourner, clic pour
   poser. Chaque objet est posé sur le sol sous lui (pas de bloc rigide qui flotte sur une pente).
3. **Une seule étape d'historique** (Ctrl+Z retire tout l'ensemble).

## Pose : copies dépliées, groupe gardé

À la pose, l'ensemble est **déplié en objets de décor ordinaires** (`ObjetDecor`) :

- le jeu et le serveur n'ont rien de nouveau à lire (aucun contrat nouveau avec Game) ;
- chaque objet reste retouchable seul ;
- chaque objet posé garde un champ facultatif `groupe: Option<Id>` (identifiant de la pose). Un clic sur un objet
  du groupe sélectionne tout le groupe ; Alt+clic sélectionne l'objet seul. « Dissocier » efface le champ.
- Attention : `ObjetDecor` refuse les champs inconnus. Un jeu avec un moteur plus ancien refuserait une carte avec
  `groupe`. Donc, comme pour les fondations : « Publier sur le jeu » refuse une carte avec des groupes tant que le
  jeu n'a pas monté le moteur (message clair), et Boss prévient Game à la fusion de E5.

Lien vivant (modifier l'ensemble met à jour toutes les poses) : **v2** (décision de Boss). Il demande un contrat
de carte nouveau et une lecture côté jeu.

Contenu d'un ensemble posable sur la carte, v1 :

| Entité du prefab | Sur la carte |
|---|---|
| `modele` (bibliothèque) | `ObjetDecor` |
| prefab imbriqué | déplié récursivement (cycle refusé par `mcf_scene`) |
| lumière, caméra, collision seule | ignorée, avec un compte dans le message (« 2 lumières ignorées ») |
| modèle absent de la bibliothèque | ensemble refusé, message avec l'identifiant |

Bâtiments modélisés dans un ensemble (station-service = bâtiment + pompes, « bâtiment + décor autour », le cas
d'usage d'Aroun) : **étape E6, juste après F2 des fondations** (décision de Boss). Il faut une entité de scène
« fiche du catalogue », absente de `mcf_scene` aujourd'hui.

## Permissions

Éditeur local, un seul utilisateur. Il lit et écrit seulement dans `<projet>/scenes/ensembles/`. Le nom saisi
devient un identifiant de scène validé par `mcf_scene` (caractères permis, longueur bornée). Aucun chemin libre.

## Menaces

| Menace | Mesure |
|---|---|
| Fichier d'ensemble modifié à la main ou reçu d'un tiers | Lecture par `mcf_scene` (validation stricte existante) ; bornes de la carte à la pose (`decor::MAX_OBJETS`, échelle, décalage, inclinaison) ; refus en bloc si un objet est hors bornes |
| Nom saisi qui sort du dossier (`..\`) | Identifiant validé par `mcf_scene`, jamais un chemin |
| Ensemble énorme (gel de l'éditeur) | Au plus 2 000 objets par pose ; refus au-delà |
| Prefabs en boucle | Cycle refusé par `mcf_scene` |

## Étapes (une PR par étape)

1. **E1** : conversion pure prefab ↔ objets de décor (aller et retour, au sol, bornes), tests unitaires.
2. **E2** : « Enregistrer comme ensemble » depuis la sélection de la carte.
3. **E3** : onglet Scènes : gizmo, Ctrl+Z, pose au sol, dossier Ensembles (après essai à l'écran au créneau).
4. **E4** : onglet « Ensembles » de la bibliothèque de la carte, aperçu fantôme, pose en une étape d'historique.
5. **E5** : champ `groupe`, sélection du groupe, « Dissocier ».
6. **E6** (juste après F2 des fondations) : bâtiments modélisés dans un ensemble.
7. v2 : lien vivant.

## Critère de fin

Aroun crée une terrasse de café de 10 objets depuis la carte, la retouche dans l'onglet Scènes, puis la pose
3 fois sur une pente : chaque objet est au sol, Ctrl+Z retire une pose entière, un clic sélectionne le groupe
(captures au créneau, tests de la conversion).

## Décisions de Boss (2026-12-12)

1. Format prefab `mcf_scene`, pose en copies dépliées. Lien vivant en v2.
2. Bâtiments dans les ensembles : étape E6, juste après F2 des fondations.
