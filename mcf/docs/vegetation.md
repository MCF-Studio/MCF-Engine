# Végétation (E-23) — générateur de forêts, d'herbe et de sous-bois

Demande d'Aroun, 2026-12-06 : « on ne va pas poser les arbres un à un ». Le moteur doit remplir la carte de
végétation par zones et par règles, dans l'éditeur, et la même végétation doit exister dans le jeu (rendu côté
client, collisions côté serveur). Carte cible : 32 × 32 km, proportions réelles, visée semi-réaliste
(entre GTA IV et GTA V), **mid poly, pas de low poly**.

État : V1 en revue (PR #114, crate `mcf_vegetation`, 11 tests, 0,14 ms par cellule en profil dev). V2 en revue (PR #115, `vegetation.json` + pinceaux, 18 + 127 tests ; relecture de la carte d'Aroun à faire). V3 à V7 : à faire. Décisions prises par Engine (Aroun délègue, 2026-12-06). Rattachée à la phase 4 du
`ROADMAP.md` (« herbe en instancing GPU avec densité peinte, arbres en instances + imposteurs »).

## Décisions

### 1. On enregistre des règles, pas des arbres
- La carte (`.mcfmap`) garde des **zones** (polygones), des **pinceaux de densité**, un **préréglage** (mélange
  d'espèces) et une **graine**. Elle ne garde pas la liste des arbres : 32 km² de forêt = des millions d'instances,
  qu'aucun fichier de carte ne doit porter.
- La position de chaque plante est calculée par une fonction **déterministe** (même entrée, même résultat, sur
  toute machine) : l'éditeur, le client et le serveur obtiennent exactement les mêmes arbres sans rien échanger.
- Chaque instance a un **identifiant stable** (zone, cellule, rang). Il servira au gameplay (arbre abattu,
  buisson coupé) : l'état modifié vit côté serveur, la carte reste intacte.

### 2. Crate `mcf_vegetation` (pur Rust, sans rendu)
- Compilable pour le serveur dédié (aucune dépendance de rendu), comme `mcf_core`.
- Placement par **cellules de 64 m** : la graine d'une cellule = hachage (graine de la zone, coordonnées de la
  cellule). Une cellule se calcule seule, dans n'importe quel ordre, en parallèle, et se recalcule seule quand une
  route ou un bâtiment change à côté (pas de régénération de toute la carte).
- Répartition **Poisson disque** (espacement minimum par espèce, pas de grille visible), modulée par un bruit de
  **bosquets** (forêt naturelle : clairières et groupes), puis tirage de l'espèce selon le préréglage.
- **Lisière** : sur une bande réglable (10 à 25 m) au bord de la zone, densité réduite et espèces de lisière
  (arbustes, jeunes arbres). Une forêt ne s'arrête pas net.
- Variation par instance : échelle ± 20 %, rotation autour de Y, légère inclinaison (arbres seulement en pente
  forte, herbe selon la pente).
- **Exclusions automatiques** (lues dans la carte, jamais à la main) :
  - routes et chemins : emprise + marge (1,5 m pour l'herbe haute, 3 m pour les arbres) ;
  - bâtiments : empreinte + marge 2 m ; parcelles des quartiers (les jardins ont leur propre préréglage) ;
  - eau, rivières, grottes à l'entrée ; sous le niveau de la mer ;
  - sol peint dur (bitume, béton, dalles, pavés, pierre de quai) ;
  - pente maximale et altitudes min / max **par espèce** (pas de pin parasol sur une falaise).
- Règles d'attraction : ripisylve (peupliers, roseaux) à moins de N m de l'eau ; oliveraie et vignes en **rangées**
  (mode verger : grille orientée, espacement réglable, petits écarts naturels).

### 3. Couches
| Couche | Contenu | Pose |
|---|---|---|
| Forêt | arbres + sous-bois + litière | zones polygonales + préréglage |
| Maquis, buissons | arbustes, ronces, genêts | zones ou pinceau de densité |
| Herbe | touffes d'herbe, fleurs, herbes sèches | **automatique** sur le terrain nu de nature « herbe », densité retouchée au pinceau |
| Verger, haies | rangées (oliviers, vignes), haies le long d'un tracé | zone orientée ou tracé |
| Arbre isolé | un arbre précis (place, parc) | objet posé à la main (bibliothèque, existant) |

Préréglages de départ (île méditerranéenne de la carte) : pinède (pin parasol, pin d'Alep, maquis), chênaie verte,
oliveraie, ripisylve, prairie, prairie sèche, maquis, jardin. Un préréglage = liste d'espèces avec poids, densité,
espacement, pente et altitudes ; fichier de données validé, éditable dans l'éditeur.

### 4. Rendu (client)
- **Arbres** : instances GPU par espèce et par LOD (regroupement automatique de Bevy : même maillage, même
  matériau). LOD0 / LOD1 / LOD2 aux distances de `rendu-lod-objets.md` (40 / 100 m), puis **imposteurs**
  (image du modèle sous plusieurs angles, octaédrique) jusqu'à l'horizon, puis HLOD par cellule. Ombres : LOD2 et
  cascade lointaine ; pas d'ombre pour les imposteurs lointains.
- **Herbe** : générée sur le GPU dans des tuiles autour de la caméra (pas d'entité par touffe), densité qui baisse
  avec la distance, fondu à 60–80 m, **vent** lu dans `mcf_meteo` (balancement dans le shader, rafales), écrasée
  par les roues et les pas (déjà la nature « herbe » du sol pour le son et l'adhérence).
- Streaming par cellules (phase 5) : seules les cellules proches ont des instances réelles ; les lointaines n'ont
  que des imposteurs ou le HLOD.
- Saisons et météo : teinte et humidité des feuillages par paramètres du matériau (pas de modèles en double).

### 5. Serveur et collisions
- Le serveur calcule les mêmes instances avec `mcf_vegetation`, **sans rendu**, seulement dans les cellules où il
  y a des joueurs ou des véhicules.
- Troncs = cylindres de collision ; végétation basse traversable (règle déjà en place :
  `mcf_carte::bibliotheque::VEGETATION_BASSE`). Buissons : ralentissement, pas de blocage.

### 6. Éditeur : nouvelle étape « Nature »
- Rail des étapes (refonte E-21) : **Nature** entre Sol et Quartiers (9 étapes, touches 1 à 9).
- Outils en tuiles : Zone de forêt (polygone), Pinceau de densité, Gomme (clairière), Rangées (verger), Haie
  (tracé), Arbre isolé. Panneau : préréglage (liste avec vignettes), densité, lisière, graine (« Autre tirage »).
- Aperçu immédiat dans la 3D et dans le Plan (taches de couleur par couche), compteurs d'instances par zone, alerte
  si le budget de la vue est dépassé.

### 7. Assets : mid poly obligatoire
- Budget arbre (`rendu-lod-objets.md`) : **5 000 à 15 000 triangles au LOD0**, écorce réelle (matériaux Poly
  Haven, `I:/game_dev/assets/MCF-Rp/materials/polyhaven`), feuillage en cartes alpha texturées, textures 1 k, LOD1
  et LOD2 faits main ou simplifiés, imposteur généré par le moteur.
- Herbe : touffes de cartes texturées (pas de brins plats unis), 3 à 5 variantes par type.
- **Lot Codex `nature_rp` (branche `codex/assets-nature-rp`) refusé pour la forêt** : arbres de 3 056 triangles
  au plus, couleurs par sommet, style géométrique = low poly (règle d'Aroun). Ses herbes et sa flore marine sont à
  vérifier avec le même critère avant tout usage. Ses GLB sont aussi commités dans git, contre la règle « gros
  binaires hors git » : à corriger avant fusion.
- Source des arbres à trancher à l'étape V3 : modèles CC0 existants s'ils tiennent le budget et le style, sinon
  création dans Blender (skills blender, porte qualité `blender-asset-qa`), livrés selon `mcf-livraison-asset`.

### 8. Fichier de la carte (V2)
- `vegetation.json` dans le dossier de la carte, à côté de `paysage.json`. **Facultatif** : absent = aucune
  végétation ; une carte sans végétation n'écrit aucun fichier (les cartes d'avant E-23 restent identiques).
- Contenu : `format` (`mcfvegetation`), `version` (1), `version_algorithme`, `prereglages` (par nom `[a-z0-9_]`,
  64 octets au plus), `zones` (identifiant stable, nom du préréglage, polygone, graine, lisière, densité),
  `pinceaux` (couche, centre, rayon 1 à 200 m, facteur 0 à 1).
- Une carte réglée avec un algorithme plus récent que le code est **refusée** (sinon ses plantes changeraient sans
  que personne ne le voie). Changer l'algorithme = nouvelle version + empreinte de référence mise à jour.
- Pinceau de densité : il baisse la densité de sa couche (0 = clairière, gomme), jamais au-dessus de la zone.
  Effet plein sur les trois quarts du rayon, fondu sur le quart extérieur. Plusieurs pinceaux : produit, dans
  l'ordre de pose. Au plus 16 384 pinceaux, 64 par cellule de 64 m.
- Lecture : 16 Mio au plus, liens symboliques refusés, clés en double refusées (fusion Git mal résolue), champs
  inconnus refusés, zones et pinceaux dans les limites de la carte.

## Budgets (à valider par les bancs d'essai)
- Arbres : 30 000 instances proches au départ, 100 000 au palier « stress » (`bancs-essai.md`) ; au-delà,
  imposteurs et HLOD.
- Herbe : à mesurer sur le PC d'Aroun à 1080p ; cible de départ ≤ 1,5 ms GPU pour l'herbe seule. Mesure brute dans
  la PR, même mauvaise.
- Génération d'une cellule de 64 m : ≤ 2 ms sur un cœur (mesurée en test).

## Modèle de permissions (qui voit quoi)
| Acteur | Peut | Ne peut pas |
|---|---|---|
| Éditeur (Aroun, Joaquine, équipe) | créer / modifier zones, pinceaux, préréglages | — |
| Client du jeu | lire la carte et calculer la végétation à afficher | modifier la carte ; décider qu'un arbre est abattu |
| Serveur | calculer les collisions ; tenir l'état gameplay (arbre abattu) par identifiant stable | rien écrire dans la carte |
| Joueur | interagir selon le gameplay (couper, récolter) via le serveur | poser de la végétation |

## Menaces et mesures
| Menace | Mesure |
|---|---|
| Carte piégée (zones géantes, densité absurde) qui gèle l'éditeur, le client ou le serveur | bornes strictes à la lecture : ≤ 4 096 zones, ≤ 1 024 points par polygone, densité ≤ maximum de l'espèce, ≤ 2 048 instances par cellule et par couche, temps de génération borné par cellule |
| Chemin de fichier dans un préréglage | espèces référencées par identifiant du catalogue, jamais par chemin libre |
| Client qui triche (retire les arbres pour voir loin, passe à travers) | les collisions sont calculées par le serveur ; masquer la végétation chez soi ne donne aucun passage |
| Désaccord client / serveur (arbre ici, pas là) | placement déterministe testé (mêmes instances sur deux plateformes, même graine), version de l'algorithme écrite dans la carte |
| Ordre de calcul en virgule flottante différent | hachage entier pour les graines, positions quantifiées au centimètre avant usage |

## Isolation
Une carte = un monde. Les états gameplay (arbre abattu) sont rangés par monde côté serveur (base du socle, une base
par monde, ADR-013 du jeu). Aucun état de végétation n'est partagé entre mondes.

## Étapes et critères de fin
| Étape | Contenu | Critère de fin |
|---|---|---|
| V1 | `mcf_vegetation` : cellules, Poisson disque, bosquets, lisière, exclusions, identifiants stables | tests : déterminisme (deux exécutions, ordre des cellules mélangé), exclusions (aucune instance sur route / bâtiment / eau), temps par cellule mesuré |
| V2 | format `.mcfmap` (zones, pinceaux, préréglages, graine, version de l'algorithme) + validation bornée | tests de lecture de cartes piégées refusées ; carte d'Aroun relue sans perte |
| V3 | assets mid poly : 6 arbres méditerranéens + 4 herbes + 3 buissons, LOD et imposteurs | porte qualité Blender, triangles dans le budget, captures |
| V4 | rendu des arbres (instances, LOD, imposteurs, ombres) | banc 30 000 arbres : mesure brute images/s et ms GPU |
| V5 | herbe GPU (tuiles, densité, vent, écrasement) | mesure ms GPU à 1080p ; capture jour / vent fort |
| V6 | éditeur : étape Nature (outils, panneau, aperçu, compteurs) | captures ; une forêt de 1 km² posée en moins d'une minute |
| V7 | jeu : rendu client + collisions serveur (avec Game) | même forêt dans l'éditeur et le jeu ; tronc bloquant, herbe traversable |
