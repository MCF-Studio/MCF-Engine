# Ambiance : lumière, particules, feu (chantier E-9)

## Décision d'Aroun (2026-12-05)

L'ambiance compte énormément. Le moteur doit avoir de beaux effets de particules, de belles flammes et de beaux
jeux de lumière. Deux moments doivent être réussis : **en ville**, et **à la campagne, au bord d'un feu**.
Tout ce qui touche à la lumière et aux particules doit être extrêmement bien travaillé.

Conséquence : l'ambiance est un chantier de premier rang, pas une finition de fin de projet. Visée inchangée :
semi-réaliste, entre GTA IV et GTA V, mid poly. Un effet laid ou qui scintille est un défaut visible : refusé.

## Scènes de référence (elles servent de recette)

| Id | Scène | Ce qui doit être beau |
|---|---|---|
| S1 | Feu de camp, campagne, nuit claire | flammes vivantes, braises qui montent, fumée éclairée par le feu, lumière chaude qui vacille, ombres portées des personnages et des arbres, ciel étoilé |
| S2 | Rue de ville, nuit, pluie | lampadaires, fenêtres éclairées, enseignes, phares, reflets sur le sol mouillé, halo dans la pluie, flaques |
| S3 | Coucher de soleil sur la ville et la mer | atmosphère, brume lointaine, rayons de soleil, contre-jour, transition vers la nuit |
| S4 | Intérieur éclairé (bar, appartement) | lumière douce, pas de fuite de lumière à travers les murs, contraste avec la rue |

Chaque scène existe dans une démo reproductible (`demo_ambiance`, caméra et heure fixes). Recette : capture avant /
après, validée par Aroun, et coût GPU mesuré par effet.

## État au 2026-12-05 (lu dans le code)

- Existe : `Atmosphere` de Bevy (ciel), tonemapping, nuages volumétriques (`mcf_meteo`), pluie et neige GPU
  (`precipitations.wesl`), éclaboussures, gouttes sur l'écran, bloom dans deux démos, quelques `PointLight` /
  `SpotLight` (véhicule, éditeur).
- N'existe pas : système de particules général, flammes, fumée, braises, éclairage de ville de nuit (lampadaires en
  nombre, fenêtres, phares), sol mouillé avec reflets, lumière des intérieurs, mesure du coût GPU par passe.

## Briques

1. **Chaîne de rendu de référence** : HDR, tonemapping choisi par comparaison (AgX, TonyMcMapface), bloom réglé,
   exposition automatique (passage rue sombre / feu / jour), anticrénelage temporel stable, occlusion ambiante,
   brouillard volumétrique local (`FogVolume`) pour les halos et les rayons. Réflexions écran pour le sol mouillé.
   Lumière indirecte : irradiance volumes ou lightmaps pour les intérieurs ; le lancer de rayons (Solari) est à
   évaluer plus tard, jamais requis.
2. **Beaucoup de lumières** : éclairage en grappes de Bevy. Budget de lumières avec ombre (proches seulement) ;
   au loin, un lampadaire devient un point émissif + bloom ; fondu entre les deux, sans saut visible.
3. **Particules GPU** : décider par mesure entre `bevy_hanabi` (licence, maintenance, version compatible
   Bevy 0.20, `cargo deny`) et un système maison bâti sur `precipitations.wesl`. Besoins : simulation en compute,
   particules éclairées, planches d'animation (flipbook), particules douces (lecture de profondeur avec
   `view.viewport`), collision avec la profondeur, vent de `mcf_meteo`, tri ou mélange sans ordre, niveaux de qualité.
4. **Feu** : flammes (flipbook ou volume par bruit), braises, fumée éclairée, lumière couplée aux flammes
   (intensité et couleur bruitées, une ombre), distorsion de chaleur, son, la pluie atténue le feu (couplage météo).
5. **Ville de nuit** : fenêtres éclairées procédurales (choix stable par bâtiment, horaires), lampadaires sur le
   réseau de routes de la carte, enseignes, phares et feux des véhicules, sol mouillé et flaques.

## Règles

- Chaque effet a des niveaux de qualité (bas / moyen / haut) et un coût GPU mesuré, brut, sur le PC d'Aroun.
  Budget fixé après la première mesure de S1 et S2 ; jamais de coût annoncé sans mesure.
- Pas de matériau modifié à chaque image, pas d'allocation par image.
- Menaces : un préréglage d'effet venant d'une carte ou d'un mod est une **donnée** validée (nombre de particules,
  taille de texture et durée bornés). Jamais de shader venant d'une carte. Un plafond global de particules empêche
  une carte de saturer le GPU.

## Étapes

| Étape | Contenu | Critère de fin |
|---|---|---|
| A1 | `demo_ambiance` : S1 et S2 en blocs simples ; mesure GPU par passe (requêtes d'horodatage) | captures de départ + tableau de coûts bruts |
| A2 | Choix du système de particules (essai comparé sur S1) | décision écrite ici, chiffres, `cargo deny` |
| A3 | Feu complet (flammes, braises, fumée, lumière, son) | S1 validée par Aroun |
| A4 | Ville de nuit + sol mouillé ; gouttes éclairées par les lumières locales (constat A1 : les gouttes ne voient que la lumière directionnelle, donc pluie invisible la nuit en ville ; à faire : lampadaires et phares lus dans `precipitations.wesl` par les clusters de Bevy, diffusion vers l'avant plus forte en contre-jour) | S2 validée par Aroun |
| A5 | Coucher de soleil, intérieurs, niveaux de qualité | S3 et S4 validées, coûts par niveau |


**Pièges vus en A1 (2026-12-05)** : (1) `GlobalAmbientLight` vaut 80 cd/m² par défaut (plein jour) : toute scène de nuit doit la fixer (ciel de nuit ≈ 0,4, halo de ville ≈ 1). (2) La couleur de `DistanceFog` se mélange **après** l'exposition (`apply_fog` dans `pbr_functions.wesl`) : c'est une valeur d'affichage ; de nuit, elle doit rester sous ≈ 0,01, sinon elle noie les flaques de lumière. (3) Les albédos se donnent en linéaire : un sRGB de 0,045 = 0,35 %, plus noir que le charbon (asphalte mouillé ≈ 5 %, sRGB ≈ 0,22). (4) `SpotLight::intensity` est le flux d'une source qui éclairerait partout : le cône n'en reçoit que (1 − cos θ) / 2. Un lampadaire de 12 000 lm dans un cône de 1 rad se déclare ≈ 52 000 (fonction `lumens_spot` de la démo). Diagnostic fait : spots × 10 = chaussée éclairée ; tri des lumières CPU ou GPU, ombres, angle : sans effet.
