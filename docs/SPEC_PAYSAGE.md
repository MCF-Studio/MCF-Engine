# Spécification — Marqueurs, rivières, cascades et grottes (éditeur de carte)

> Demande d'Aroun, 2026-12-01 : « mettre des markers sur la carte, un système de rivière et de cascade qu'on puisse
> poser facilement comme les routes, et enfin le système de grotte ». Complète `SPEC_CONCEPTION_CARTE_2D_3D.md`
> (§5 : « les rivières suivront la spec de l'eau », « le masque de trous est réservé aux souterrains »).

## 1. Données : `paysage.json` (source, dans le dossier de carte)

```text
{ "format": "mcfpaysage", "version": 2,
  "marqueurs": { "<id>": { "nom", "icone", "couleur": [r, v, b], "position": [x, z], "note"?,
                           "type"?, "lacet_deg"?, "proprietes"?: { "<clé>": "<valeur>" } } },
  "rivieres":  { "<id>": { "nom"?, "points": [[x, z]…], "largeur_m", "profondeur_m", "cascades"?: [{ "distance_m", "hauteur_m" }] } },
  "grottes":   { "<id>": { "nom", "points": [[x, z]…], "sols": [y…], "largeur_m", "hauteur_m" } } }
```

- **Marqueur** : un point nommé (repère, apparition, info, danger, objectif, lieu) avec une note. Dessiné dans le Plan
  et en 3D (éditeur seulement). **Version 2 (B-02, 2026-12-09)** : `type` de jeu (`apparition_joueur`, `comptoir`,
  `garage`, ou un autre identifiant sûr de 32 octets au plus ; absent = simple repère), `lacet_deg` dans [0 ; 360[
  (rotation autour de +Y, à 0 l'avant regarde vers +Z, comme le décor) et `proprietes` (32 au plus, clé = identifiant
  sûr de 64 octets au plus, valeur de 256 octets au plus sans caractère de contrôle). Le jeu les lit par
  `mcf_monde::Monde::marqueurs()` ; le moteur ne donne aucun sens aux propriétés. La v1 reste lue (sans ces champs) ;
  la carte est réécrite en v2 au prochain enregistrement du paysage.
- **Rivière** : un tracé cliqué de la source vers l'embouchure (le sens compte), arrondi comme une route. Le lit est
  **dérivé** : il creuse le **terrain final**, jamais le relief sculpté ; supprimer la rivière rend
  le terrain d'origine.
  - Niveau d'eau : on lit le relief **source** sur les deux berges (hors du lit) tous les 2 m ; l'eau ne remonte jamais
    (minimum courant depuis la source). Le calcul ne dépend que du relief source : il est stable, refaire le terrain
    donne le même lit.
  - Lit : fond plat de `largeur_m` à `profondeur_m` sous l'eau, berges en pente 2 pour 3, raccord au terrain.
  - **Cascades** : toute chute d'eau de plus de 1,5 m à plus de 35° devient une cascade (rideau d'eau blanc, écume en
    pied). On peut aussi en **poser** une : clic sur la rivière, hauteur ; l'eau chute d'autant à cet endroit et la
    gorge en aval s'efface quand le terrain redescend.
  - Une route peinte suit le terrain final ; un pont nécessite un objet distinct.
- **Grotte** : un tracé cliqué depuis l'entrée, avec l'altitude du sol à chaque point (`sols`, proposée à la pose :
  le sol part du terrain de l'entrée puis reste à plat ou descend pour garder 3 m de roche au-dessus ; réglable
  ensuite). Section en voûte de `largeur_m` × `hauteur_m`. Le terrain est **percé** là où sa surface traverse le
  volume de la grotte (l'entrée, ou une sortie si le tracé ressort à flanc). Promenade : on marche sur le sol de la
  grotte quand on est dedans.

## 2. Permissions (qui voit quoi)

Identiques au reste du projet de carte : outil local, le dossier de carte appartient à celui qui l'édite ; le
MCP `mcf-engine` (local, jeton) lit les compteurs et peut sélectionner/viser ces éléments comme le reste. Aucun accès
réseau, aucun secret. Les notes des marqueurs sont du texte libre : elles ne doivent pas contenir de données
personnelles de joueurs (rappel dans l'interface : elles finissent dans le dépôt de la carte).

## 3. Menaces et parades

| Menace | Parade |
|---|---|
| `paysage.json` piégé (taille, champs inconnus, valeurs folles) | taille plafonnée à la lecture, `deny_unknown_fields`, validation complète : bornes de nombre (10 000 marqueurs, 2 000 rivières, 500 grottes), de points (500), de largeur / profondeur / hauteur, positions dans la carte, sols dans la plage d'altitude, textes bornés sans caractères de contrôle |
| Texte d'une note ou d'un nom interprété comme une consigne (IA via MCP) | renvoyé comme donnée, jamais exécuté ; le MCP le signale déjà comme donnée de carte |
| Calcul trop long (rivière immense, grotte immense) | axe borné (`MAX_POINTS_DISCRETS`), échantillonnage tous les 2 m, longueurs plafonnées par la taille de la carte |
| Perte de travail | toute pose / modification passe par une transaction annulable ; le lit est dérivé : le relief sculpté n'est jamais réécrit |

## 4. Isolation

Une carte = un dossier ; rien n'est partagé entre cartes. Les éléments ne référencent ni chemin ni fichier.

## 5. Critères de fin (v1)

- Poser, sélectionner, déplacer (marqueur), supprimer, annuler chaque type ; aller-retour disque identique ; fichiers
  piégés refusés (tests).
- Rivière posée sur une pente avec une marche : lit creusé, eau qui descend sans remonter, cascade détectée (test).
- Grotte à flanc de colline : terrain percé à l'entrée seulement, sol de la grotte sous le relief (test) ; vue à
  l'écran avant de cocher.

## 6. Ajouts (Aroun, 2026-12-01)

- **Marqueurs à icônes** (remplace la première liste à emoji, 2026-12-01) : pack de MCF Studio, 246 icônes
  blanches en 9 familles (services, commerces, véhicules, logements, ressources, transformation, loisirs, activités
  RP, navigation), copiées par `mcf/tools/marqueurs_pack.py` (atlas 64 px + catalogue + licence Lucide ISC à garder).
  Un marqueur enregistre `icone` (identifiant du pack, jamais un chemin) et `couleur` (sRGB) : l'icône blanche est
  teintée à l'affichage. Catalogue lu et validé par `mcf_carte::pack_marqueurs` (bornes, identifiants sûrs,
  rectangles dans l'atlas). Icône inconnue : icône par défaut, la carte s'ouvre quand même.
- **Souterrains** (étape Réseau, « 🚇 Souterrain ») : même modèle que la grotte, avec un `genre` (grotte, tunnel,
  égout, métro, galerie technique, passage secret ; grotte si absent du fichier). Parois rocheuses pour grotte et
  passage, béton lisse sinon. Deux modes : entrée à l'air libre au premier point (trémie percée), ou enterré à une
  profondeur choisie sous le terrain (aucune ouverture).
- Limites v1 : pas de collision avec les parois en promenade (on marche sur le sol, on traverse les murs) ; pas de
  route posée dans un tunnel (le tunnel est un volume, la route reste à tracer dessus plus tard) ; eau des rivières
  sans animation d'écoulement.

## 7. Ajustements de l'éditeur (2026-12-04)

- **Lit limité** : le creusement ne dépasse plus `profondeur_m + 0,4 m` par rapport au relief source. Le profil
  d'eau continue de descendre ; les portions où il s'enfonce sous un relief montant sont signalées dans
  l'inspecteur. L'auteur corrige le relief ou le tracé ; l'outil n'éventre plus une colline pour dégager l'eau.
  Le terrain source reste intact et deux calculs successifs donnent le même résultat.
- **Cascade A/B** : `distance_m` désigne le haut A ; `fin_m` facultatif désigne le pied B le long de la rivière,
  et `niveau_amont_m` facultatif règle l'altitude de A. L'altitude de B est A moins `hauteur_m`. L'inspecteur
  permet de déplacer la chute, régler les deux altitudes, et les caler sur le terrain. Ces opérations s'annulent.
  Lecture des anciennes cascades : sans ces deux champs, la chute ponctuelle historique est conservée.
- **Entrée des souterrains** : la promenade choisit le sol du volume accessible, y compris au seuil de l'ouverture.
  La caméra ne se recale plus sur le terrain situé au-dessus pendant la promenade. Un personnage marchant sur le
  toit du tunnel reste sur ce toit.
- **Ambiance marine** : sable / roche selon la pente, atténuation des rouges avec la profondeur et caustiques
  animées dans le matériau du sol. Sous l'eau libre, la caméra reçoit une brume turquoise et un bloom modéré ;
  ces effets se retirent à la sortie et ne s'appliquent pas à une galerie sèche sous une colline. Des herbiers et
  petits bancs de poissons sont générés près de l'œil, d'après le relief et la graine, puis retirés au loin.
  Le réglage « Vie marine » désactive ce décor d'ambiance. Aucun objet n'est ajouté au fichier de carte.
  Ce sont des effets visuels et une faune décorative, sans simulation d'écosystème ni pêche.
