# Personnage jouable v1 : fiche de conception

État : **en cours** (2026-12-01) : étapes 1 à 8, 10 et 11 (code) faites, LOD et poses extrêmes à faire, vérification à l'écran dans la promenade en attente. Remplace le personnage de base v0 (`perso_base`, 23 os, incompatible Mixamo) et,
à terme, `perso_homme.glb` (modèle Godot, clips Quaternius `q_*`) utilisé par la promenade de l'éditeur.

## 1. But et critère de fin

Un homme adulte réaliste mid poly, habillé (tenue civile), qui joue **les 26 clips Mixamo** triés dans
`MCF-Remember-this-life/assets/animations_mixamo/` sans reciblage côté moteur, chargé dans la promenade de l'éditeur.

Critère de fin (preuve exigée) :
1. `qa_check` (profil `game`) sans erreur sur chaque maillage, avertissements acceptés listés ici ;
2. planche de poses de contrôle (coude 140°, genou 150°, bras levés, accroupi, volant, fusil) sans effondrement
   ni peau qui traverse les vêtements ;
3. GLB : 1 peau, 52 os de déformation, 26 animations, triangles dans le budget, taille notée ;
4. promenade de l'éditeur : marche / course / attente jouées sur le nouveau modèle, pieds au sol (capture).

## 2. Origine des données et licences

| Élément | Source | Licence |
|---|---|---|
| Corps, morphologie, squelette Mixamo et ses poids | MPFB 2.0.18 (MakeHuman pour Blender), installé | Code GPL ; maillage, cibles, poids et **sorties CC0** |
| Yeux, sourcils, cils, dents, peau, cheveux, vêtements de départ | pack « MakeHuman system assets » | CC0 |
| Animations (26 clips) | Mixamo (Adobe), squelette `mixamorig6:` sans maillage | gratuites pour un jeu commercial, **intégrées au jeu seulement**, jamais redistribuées seules |
| Matériaux de vêtements | bibliothèque Poly Haven locale | CC0 |

Rien ne vient d'un autre jeu. Volumeo (génération image → 3D) écarté pour ce perso : maillage non animable, d'un
bloc, et SDXL-Turbo est sous licence non commerciale.

## 3. Spécifications

- **Repère** : Blender Z haut, face −Y, pieds à Z = 0, origine entre les pieds. Dans le glTF exporté, cela donne
  **Y haut, avant +Z** (conversion standard Blender → glTF, comme Mixamo ; côté gauche du personnage = +X).
  Le moteur (avant = −Z) tourne la racine du personnage de 180° autour de Y à l'import, une seule fois : maillage,
  squelette et piste `ground_motion` tournent ensemble. Les fichiers ne sont jamais retournés. (Correction du
  2026-12-05 : la phrase « glTF : avant −Z » était fausse, mesure de tool character sur `perso_civil_h.glb`.)
- **Taille** : ~1,78 m (homme adulte moyen). Morphologie MPFB : genre 1, âge 0,5 (25 ans), muscle 0,6, poids 0,5.
- **Squelette** : Mixamo standard MPFB, 52 os de déformation, noms `mixamorig:<Os>`. Pas d'os de contrôle exporté.
  Les clips (`mixamorig6:`, 65 os dont les bouts `*_End` / `*4`) sont recibles **dans Blender** sur ce squelette
  (rotation monde relative au repos, donc T-pose Mixamo ↔ pose de repos MakeHuman sans souci).
- **Peau** : ≤ 4 influences par sommet, normalisées, aucun sommet sans poids.
- **Budget** (`rendu-lod-objets.md`) : corps + vêtements 25 000 – 45 000 triangles au LOD0, textures 2k.
  Corps nu MPFB = 26 756 tris : les **faces de peau couvertes par un vêtement sont supprimées** (une rangée de peau
  gardée sous poignets et cols). Cible : corps visible ≈ 10 k + vêtements ≈ 15 k + cheveux/yeux ≈ 5 k ≈ 30 k.
- **LOD** : LOD1 50 %, LOD2 25 % (sans os de doigts animés à cette distance, poids des doigts reportés sur la main),
  LOD3 ~12 %. Distances 15 / 40 / 150 m.
- **Matériaux** : peau, yeux, cheveux (alpha découpé), un matériau par vêtement au plus ; ORM glTF
  (R = AO, G = rugosité, B = métal), normales OpenGL. Pas de nœud procédural à l'export (cuit avant).
- **Animations** : une action par clip, en place (pas de déplacement racine : c'est le moteur qui déplace), boucles
  exactes pour les cycles (`loop_check`). Noms de clips = noms de fichiers normalisés (`Walking` → `walk`,
  `Rifle Run` → `rifle_run`…), liste et vitesses de référence dans `report.json`.

## 4. Chaîne de production (un script, régénérable)

Script : `MCF-Remember-this-life/tools/blender/gen_perso_mpfb_v1.py` (sans interface,
`blender -b --python … -- <dossier>`), sorties dans `assets/personnages/perso_civil_h/`
(`source.blend`, `perso_civil_h.glb`, `report.json`, planches de contrôle). Chaque étape a un **portail** : on
s'arrête et on corrige avant de continuer.

| # | Étape | Outil | Portail |
|---|---|---|---|
| 1 | Corps MPFB (morphologie, aides masquées) | `HumanService.create_human` | hauteur 1,75–1,82 m, pieds à 0 |
| 2 | Yeux, sourcils, cils, dents, langue | MPFB proxies du pack | `qa_check` : rien de flottant hors de la tête |
| 3 | Squelette Mixamo + poids MPFB | `add_builtin_rig("mixamo")` | `rig_check`, 0 sommet sans poids, ≤ 4 influences |
| 4 | Peau (texture du pack, matériau Principled exportable) | MPFB puis remplacement par une chaîne image → BSDF | couleur de base sRGB, normales Non-Color |
| 5 | Tenue : t-shirt, pantalon, chaussures, cheveux | vêtements MPFB du pack (ajustés au corps par MPFB) | test de traversée (`garment --check`) en poses de contrôle |
| 6 | Suppression de la peau couverte | masques de MPFB (`delete_group`) appliqués sur une copie | budget de triangles atteint |
| 7 | Recibler les 26 clips | `retarget.py` (skill animation), carte auto Mixamo, `--in-place` | `--show-map` sans os clé manquant ; `loop_check` sur les cycles |
| 8 | Poses de contrôle + planches | `stress_poses.py`, `review_shots.py` | pas d'effondrement coudes / genoux / épaules |
| 9 | LOD | `make_lods.py` | silhouette vérifiée sur planche |
| 10 | Export GLB + rapport | exporteur glTF (`ACTIONS`, peau, 4 poids, os de déformation seulement) | relecture du GLB : 1 peau, 52 joints, 26 animations |
| 11 | Promenade de l'éditeur | `promenade.rs` : modèle, échelle 1, clips `idle` / `walk` / `run` | capture, pieds au sol |

## 5. Modèle de permissions et menaces

Pas de données de joueurs ici ; la question est la confiance accordée aux fichiers.

| Menace | Mesure |
|---|---|
| GLB malformé ou piégé chargé par le moteur (plus tard : persos de joueurs ou d'artistes) | le moteur ne charge que des GLB du projet ; tailles, nombre d'os et de sommets bornés au chargement ; jamais de code exécuté depuis un asset |
| Asset sous licence incompatible glissé dans le perso (ripping, IA non commerciale) | tableau des sources ci-dessus tenu à jour ; tout nouvel élément y entre avec sa licence avant d'être utilisé |
| Clips Mixamo redistribués seuls | ils ne sortent du dépôt privé qu'intégrés au jeu ; pas de pack d'animations publié |
| Régénération qui casse le perso sans qu'on le voie | portails chiffrés dans `report.json` + planches de contrôle à chaque génération |

## 6. Résultats de la génération v1 (2026-12-01, mesures brutes)

Commandes (dépôt du jeu) : `python tools/blender/perso_textures_v1.py` puis
`blender -b --python tools/blender/gen_perso_mpfb_v1.py -- assets/personnages/perso_civil_h` : **30 s** en tout
(export glTF 6,5 s sans rééchantillonnage ; 9 min 23 s avec).

- Hauteur 1,833 m, semelles posées à 0 (perso remonté de 1,76 cm, les semelles dépassaient sous le corps MPFB).
- Triangles : 34 948 au LOD0 (corps visible 17 256, tenue 7 168, cheveux 3 344, chaussures 3 064, yeux 2 040,
  dents 1 068 après réduction à 15 %, langue 448, cils 368, sourcils 192). Dans le budget 25–45 k.
- Squelette : 52 os, tous de déformation ; 0 sommet sans poids ; 4 influences au plus (6 avant limitation).
- GLB : 21,7 Mo, 9 maillages, 9 matériaux (donc ~9 appels de dessin), 10 images 2k PNG, 1 peau, 27 animations
  (26 clips + attente synthétique).
- Clips à **60 i/s** (cadence des FBX fournis). Vitesses mesurées sur le pied d'appui : marche 1,79 m/s, course
  6,18 m/s (un sprint), course au fusil 3,45, marche au fusil 1,31, marche blessé 0,85.
- `qa_check` (profil game) : chevauchement cheveux/crâne corrigé (217 paires → 0, cheveux décollés de 2 mm). Restent
  **acceptés** : yeux 586 paires (cornée posée sur le globe, construction normale de l'œil MakeHuman, rien de
  visible en gros plan), cils/peau 4, tenue/peau 2, dents 2 ; recouvrement UV des chaussures (gauche/droite
  partagent la texture, rien à cuire).
- `rig_check` (skill) : **non exécuté**, le script plante sous Blender 5.2 (`bpy_prop_collection[slice]: slice steps
  not supported`) ; les mêmes contrôles (poids, influences) sont faits par le générateur.
- Textures retouchées : logo « MakeHuman » du t-shirt et marque « Duststorm » de l'étiquette du jean effacés ;
  t-shirt anthracite avec le logo MCF Studio (poitrine + dos).
- Reciblage : pose de repos virtuelle en T pour bras, jambes et doigts ; pour le buste, neutre = 1re image de
  « Salute » (le squelette Mixamo des clips a le cou incliné de ~28° en station debout : sans cette correction le
  perso regardait ses pieds) ; pieds en rotation relative au repos (cheville → orteils : 39° vers le bas chez
  Mixamo, 17° chez MPFB ; copier la direction enfonçait la pointe des chaussures de ~5 cm).
- Bras : le perso Mixamo des clips, plus large, a les bras écartés de 16–26° en marche et 33–38° debout. Quand le
  bras pend, l'écartement de face est ramené à 30 % (marche : 6–10°, attente : 9–12°) ; bras levés intacts.
- Contact au sol mesuré sur le maillage des chaussures à chaque image : marches et clips debout recalés semelle au
  sol (corrections de 0,6 à 4,2 cm) ; course, sauts, chutes seulement remontés quand la semelle traverse (jusqu'à
  18 cm pour « rifle_death », 15 cm pour « hip_hop_dancing ») ; clips assis (conduite, klaxon) non recalés.
- Vérifié par réimport du GLB dans Blender : pieds, mains et tête à 0,000 m de la source à toutes les images
  contrôlées (l'export sans rééchantillonnage est fidèle).

Limites constatées : « Driving » garde la tête ~16° en arrière du buste (c'est dans le clip source) ; aucune vraie
attente dans les clips (attente synthétique = 1re image de « Salute » + respiration) ; GLB lourd (PNG 2k, à passer
en JPEG / KTX2) ; pas encore de LOD (étape 9 à faire) ; poses de contrôle extrêmes (`stress_poses`) pas encore
passées.

## 7. Hors périmètre v1 (dit franchement)

Expressions du visage et lèvres (les cibles d'expression MPFB existent, à brancher plus tard), vêtements modulaires
variés (policier, militaire), femme, physique des vêtements, os de torsion d'avant-bras (le squelette Mixamo n'en a
pas : léger effet « papillote » possible au poignet en rotation extrême).
