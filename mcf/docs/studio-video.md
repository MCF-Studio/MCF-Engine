# Studio vidéo (E-20) — travellings de caméra et enregistrement

Demande d'Aroun, 2026-12-06 : un petit studio vidéo dans le moteur pour présenter le moteur et les cartes (villes,
paysages) : enregistrer des scènes et faire des déplacements de caméra « stylés » (travellings).

État : **spec**, aucun code. Décisions prises par Engine (Aroun délègue les choix techniques).

## But et critère de fin global

Dans l'éditeur, Aroun pose quelques points de caméra, lit le travelling, puis exporte une vidéo MP4 fluide
(1080p ou 4K, 30 ou 60 images/s), **sans saccade même si l'éditeur tourne à 25 images/s**.

Preuve attendue : une vidéo de 20 s sur Alavak (travelling au-dessus de la ville, puis poursuite d'une voiture),
le temps de rendu par image mesuré, et la taille du fichier.

## Décisions

1. **Rendu image par image (hors temps réel)** : c'est la base du studio. Pour chaque image de la vidéo, le moteur
   avance la simulation d'un pas fixe (1/30 s ou 1/60 s), rend l'image, puis la lit. La vidéo reste fluide quel que
   soit le coût du rendu. Une image peut prendre 200 ms : la vidéo ne le montre pas. L'enregistrement « en direct »
   (OBS, Xbox Game Bar) reste possible pour Aroun, mais le moteur ne le gère pas.
2. **Encodage par ffmpeg, programme externe** installé par l'utilisateur. Le moteur envoie les images brutes (RGBA) à
   ffmpeg par un tube (`stdin`) : aucune image ne passe par le disque. Sans ffmpeg, le studio écrit une suite
   d'images PNG (montage dans DaVinci Resolve ou Blender), après un contrôle de l'espace disque.
   Licence : ffmpeg (LGPL / GPL) n'est ni lié ni livré avec le moteur : aucune contrainte sur notre code.
3. **Résolution de sortie indépendante de la fenêtre** : rendu dans une image cible (`RenderTarget::Image`) à la
   résolution choisie (1920×1080, 2560×1440, 3840×2160), interface de l'éditeur absente de l'image.
4. **Une seule caméra pilotée** : le studio impose la pose de la caméra 3D par le même mécanisme que les vues de
   conduite (`camera::appliquer` lit une pose imposée, voir `camera-vues.md`). Le mode « poursuite » réutilise
   `mcf_core::vues` (3e personne, distances, anti-mur).
5. **Logique pure et testable dans une nouvelle crate `mcf_video`** (sans dépendance tierce, `cargo deny`) :
   trajectoires, interpolation, format de fichier, validation. Feature `rendu` : capture, lecture, aperçu du tracé.
   L'interface (frise du temps, liste des points) va dans `mcf_editor` (egui).
6. **Éditeur seulement** au départ (feature `video` de `mcf_editor`, active dans l'exe d'Aroun). Le client du jeu ne
   l'a pas. Un mode « replay » du jeu pourra le réutiliser plus tard (hors périmètre).

## Fonctions

### Trajectoire (étape 1)
- **Points clés** : position, orientation, champ de vision (FOV), instant. « Ajouter un point » = pose actuelle de la
  caméra de l'éditeur (touche `K` dans le mode studio, ou bouton). Déplacer, supprimer, changer l'instant d'un point.
- **Interpolation** : spline de Catmull-Rom **centripète** pour la position (pas de boucle ni de dépassement entre
  deux points proches), `slerp` en chaîne (squad) pour l'orientation, interpolation lisse du FOV.
- **Vitesse** : par défaut constante le long du tracé (re-paramétrage par la longueur d'arc) ; accélération et
  freinage doux au début et à la fin (réglables), ou instants libres point par point.
- **Aperçu** : tracé de la trajectoire dans la vue 3D (lignes, points numérotés, cône de vue au point choisi),
  lecture / pause, frise du temps que l'on fait glisser, vitesse de lecture ×0,25 à ×2.

### Modes de caméra (étape 3)
- **Libre** : la trajectoire seule.
- **Regard fixé** : la caméra suit le tracé mais regarde toujours un point ou un élément de la carte (drone autour
  d'un bâtiment).
- **Orbite** : cercle autour d'un point (rayon, hauteur, durée d'un tour), sans poser de points.
- **Poursuite** : la caméra suit un véhicule en mouvement (voiture, hélicoptère) avec une position relative qui
  peut elle-même suivre une trajectoire (passer de l'arrière au côté, comme une voiture-travelling).
- **Effets** : profondeur de champ (distance de mise au point animée), flou de mouvement (rendu image par image
  seulement), bandes noires 2,39:1, heure et météo figées pendant la prise (ou animées : coucher de soleil en
  accéléré).

### Enregistrement (étape 2)
- Réglages : résolution, images/s (24, 30, 60), qualité (CRF), dossier de sortie, nom du fichier.
- Pendant l'export : barre de progression, temps restant estimé, bouton « Arrêter » (fichier partiel gardé et
  lisible : ffmpeg est fermé proprement).
- Déterminisme : météo, eau et véhicules avancent du même pas fixe. Deux exports du même plan donnent la même vidéo
  (à l'exception des systèmes qui ne sont pas encore déterministes : à mesurer et à lister).

### Plus tard (étape 4, hors du premier critère)
- Liste de plans enchaînés (coupes, fondus), titres et logo.
- **Son** : la synthèse de `mcf_core::son_mobilite` est déterministe ; elle peut être rendue hors temps réel au même
  pas et envoyée à ffmpeg comme piste audio. Non garanti avant une mesure.

## Fichier de plan `.mcfcam`

- JSON versionné : `{ "version": 1, "nom", "duree_s", "images_s", "mode", "points": [...], "effets": {...} }`,
  rangé dans le dossier du projet de carte, sous-dossier `video/`.
- **Fichier non fiable** (même règle que `.mcfmap`) : taille ≤ 1 Mio, ≤ 1 000 points, champs inconnus refusés,
  nombres finis, positions dans l'emprise de la carte ± 2 km, FOV de 5° à 120°, durée ≤ 30 min, instants
  croissants. Aucun chemin, aucune commande, aucun réglage de ffmpeg dans le fichier.

## Modèle de permissions (qui voit quoi)

- Outil local de l'éditeur. Aucun accès réseau, aucun envoi de la vidéo : l'utilisateur choisit seul où elle va.
- Le studio lit la carte ouverte et écrit seulement dans le dossier de sortie choisi (par défaut
  `%USERPROFILE%\Videos\MCF Engine\<carte>_<date>\`). Il n'écrase jamais un fichier existant.
- Le chemin de ffmpeg vient des réglages locaux de l'éditeur, jamais d'un fichier `.mcfcam` ni d'une carte.
- L'interface de l'éditeur (chemins, noms de fichiers, messages) n'apparaît jamais dans l'image enregistrée.

## Menaces et mesures

| Menace | Mesure |
|---|---|
| `.mcfcam` piégé (taille énorme, valeurs NaN, millions de points) | validation stricte ci-dessus, lecture bornée, test par cas refusé |
| Injection de commande vers ffmpeg | pas de shell : `std::process::Command` avec une liste d'arguments construite par le moteur ; chemin de ffmpeg issu des réglages locaux seulement |
| Sortie hors du dossier choisi (`..`, chemin absolu dans le nom) | nom de fichier nettoyé (caractères autorisés seulement), dossier racine fixe, chemin final vérifié sous la racine |
| Disque plein (suite PNG en 4K : ≈ 15 Mo par image) | estimation avant l'export, refus si l'espace libre est insuffisant, arrêt propre si l'écriture échoue |
| Mémoire saturée (encodeur plus lent que le rendu) | file d'images bornée (4 images) : le rendu attend l'encodeur |
| ffmpeg bloqué ou absent | délai maximal, message clair, repli sur la suite PNG |
| Données privées dans la vidéo | interface absente de l'image (rendu dans une image cible, pas une capture de la fenêtre) |

Isolation entre clients : sans objet (outil local, aucun serveur, aucun compte).

## Étapes et critères de fin

1. **Trajectoire + aperçu** : crate `mcf_video` (points, Catmull-Rom centripète, vitesse constante, `.mcfcam` +
   validation, tests), mode studio dans l'éditeur (ajouter / déplacer des points, tracé, lecture, frise).
   Critère : travelling joué à l'écran sur Alavak (captures), tests et clippy `-D warnings` verts.
2. **Export image par image** : image cible à la résolution choisie, pas fixe, tube vers ffmpeg, repli PNG.
   Critère : vidéo 1080p30 de 20 s sans saccade, temps de rendu par image et taille du fichier mesurés (bruts).
3. **Modes et effets** : regard fixé, orbite, poursuite d'un véhicule, profondeur de champ, flou de mouvement,
   bandes noires, heure et météo figées. Critère : la vidéo de preuve du début de cette spec.
4. Plus tard : plans enchaînés, titres, son.

## Limites connues au départ

- PNJ et circulation : pas encore dans le moteur ; la vidéo montre ce qui existe.
- Les systèmes non déterministes (s'il y en a) donnent deux exports légèrement différents : mesurer à l'étape 2.
- 4K : coût de lecture GPU → CPU et d'encodage non mesuré sur la 3060 Ti d'Aroun.
