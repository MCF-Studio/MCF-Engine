# Ambiance : lumière, particules, feu (chantier E-9)

## Direction artistique (Aroun, 2026-12-11, transmise par Boss)

> « Les persos, les véhicules, etc. : on ne vise pas le photo-réaliste, mais des choses propres. L'ENVIRONNEMENT,
> par contre : le plus réaliste possible. On veut des vues de villes et de paysages qui font plaisir à voir, avec de
> belles couleurs et un beau rendu, comme la rue mouillée. »

Conséquence : ciel, atmosphère, lumière du soleil, brume, eau, sol mouillé et matériaux du décor visent le réalisme
(unités physiques, pas de raccourci qui se voit). Personnages et véhicules : propres et lisibles, sans viser la
photo. Chaque étape de lumière livre une planche avant / après pour Aroun.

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
| A2 | Choix du système de particules (essai comparé sur S1). **Provisoire : maison** (`mcf_ambiance::particules`, décision d'Engine du 2026-12-05, voir ci-dessous) ; comparaison avec `bevy_hanabi` plus tard si les mesures l'exigent | décision écrite ici, chiffres, `cargo deny` |
| A3 | Feu complet (flammes, braises, fumée, lumière, son) | S1 validée par Aroun |
| A4 | Ville de nuit + sol mouillé ; gouttes éclairées par les lumières locales (constat A1 : les gouttes ne voient que la lumière directionnelle, donc pluie invisible la nuit en ville ; à faire : lampadaires et phares lus dans `precipitations.wesl` par les clusters de Bevy, diffusion vers l'avant plus forte en contre-jour) | S2 validée par Aroun |
| A5 | Coucher de soleil, intérieurs, niveaux de qualité | S3 et S4 validées, coûts par niveau |


**Pièges vus en A1 (2026-12-05)** : (1) `GlobalAmbientLight` vaut 80 cd/m² par défaut (plein jour) : toute scène de nuit doit la fixer (ciel de nuit ≈ 0,4, halo de ville ≈ 1). (2) La couleur de `DistanceFog` se mélange **après** l'exposition (`apply_fog` dans `pbr_functions.wesl`) : c'est une valeur d'affichage ; de nuit, elle doit rester sous ≈ 0,01, sinon elle noie les flaques de lumière. (3) Les albédos se donnent en linéaire : un sRGB de 0,045 = 0,35 %, plus noir que le charbon (asphalte mouillé ≈ 5 %, sRGB ≈ 0,22). (4) `SpotLight::intensity` est le flux d'une source qui éclairerait partout : le cône n'en reçoit que (1 − cos θ) / 2. Un lampadaire de 12 000 lm dans un cône de 1 rad se déclare ≈ 52 000 (fonction `lumens_spot` de la démo). Diagnostic fait : spots × 10 = chaussée éclairée ; tri des lumières CPU ou GPU, ombres, angle : sans effet.

## A2 : particules maison, provisoires (décision d'Engine, 2026-12-05)

Besoin immédiat : fumée de burn, moteur chaud et poussière des véhicules (retour d'Aroun après essai). Décision :
un système **maison, simple et borné** tout de suite ; `bevy_hanabi` sera comparé plus tard si les mesures
l'exigent (aucune nouvelle crate externe pour l'instant, donc pas de `cargo deny` à passer).

- **Réserve bornée** (`ReserveParticules`) : plafond global **4 096** particules vivantes (toutes sources), au plus
  64 préréglages, au plus 256 particules par émission ; au-delà, l'émission est refusée et comptée. Mémoire
  réservée une fois, aucune allocation par image.
- **Simulation CPU** : vitesse, gravité (part de g, négative = monte), traînée implicite vers le vent
  (`VentParticules`, recopié de la météo), durée de vie ; taille et opacité interpolées sur la vie, fondu d'entrée.
- **Préréglages = données bornées** (`Prereglage::borne`) : vie 0,05 à 20 s, taille 0,01 à 20 m, opacité 0 à 1,
  gravité −1 à 1, traînée 0 à 20 /s, dispersion 0 à 30 m/s. Aucun shader ne vient d'une donnée.
- **Rendu** : un quad face caméra par particule, déplié dans le shader de sommets ; tous les quads d'un matériau dans
  **un seul maillage réécrit par image = un seul draw par matériau** (un seul matériau aujourd'hui : bouffée douce,
  mélange prémultiplié). Ce n'est pas de l'instanciation GPU au sens strict (Bevy recopie le maillage modifié vers le
  GPU à chaque image) : choix provisoire, le plus court à écrire et à mesurer. Tri du plus loin au plus proche.
  Particules douces si la caméra a un `DepthPrepass` (l'éditeur n'en a pas aujourd'hui : bord net contre le sol).
  Éclairage simple : luminance du ciel et du soleil calculée sur le CPU (lumière directionnelle la plus forte,
  lumière ambiante globale), bas de la bouffée assombri ; aucune lumière locale (phares, lampadaires) : à faire avec A4.
- **Air chaud** (`particules::chaleur`) : quad face caméra au-dessus de la source, qui relit la texture de
  transmission d'écran de Bevy avec un décalage animé (bruit qui monte). Choisi plutôt qu'une passe de distorsion
  plein écran : coût limité aux pixels couverts, plus une copie de l'image opaque par Bevy quand un quad est visible ;
  quad masqué (aucun coût) quand l'intensité est nulle. Intensité passée par `MeshTag` : aucun matériau modifié par
  image.

- **Caméra** : l'air chaud exige `ScreenSpaceTransmission` sur la caméra (Bevy 0.20 ne la met pas par défaut). La
  vue 3D de l'éditeur la reçoit en mode Conduite ; sans elle, le quad ne dessine rien (aucune erreur de shader).

Mesures brutes (2026-12-05, `demo_effets` en release, PC d'Aroun : Ryzen 7 3700X, RTX 3060 Ti, Vulkan, 1600 × 900,
fenêtre hors écran sans focus, donc limitée à 60 images/s ; mémoire du système à 88-96 % pendant les mesures :
chiffres indicatifs). CPU = moyenne glissante du système, relevée toutes les 2 s ; GPU = `mcf_bench`, moyenne sur
10 s (environ 600 images).

| Cas | Simulation CPU | Maillage CPU (remplissage + tri) | Passe transparente GPU |
|---|---|---|---|
| 0 particule | 0,000-0,001 ms | 0,000 ms | 0,036 ms |
| 1 000 particules | 0,006-0,007 ms | 0,033-0,039 ms | 0,56 ms (p99 1,09) |
| 4 000 particules | 0,079-0,154 ms | 0,187-0,305 ms | 1,76 ms (p99 2,97) |

Les 1 000 et 4 000 particules du banc sont des bouffées de 0,5 à 3 m près de la caméra : beaucoup de
recouvrement, donc cas défavorable pour le GPU. Air chaud au-dessus du capot (moteur 115-117 °C) : passe
transmissive 0,009 ms (p99 0,010) ; temps GPU total avec 2,56 ms, sans 3,21 ms (bruit plus grand que l'écart :
coût non mesurable ici). La copie de l'image par Bevy n'est peut-être pas comptée dans la passe mesurée.
Conclusion provisoire : le CPU reste sous 0,5 ms au plafond ; le GPU est le poste à surveiller (recouvrement).
`bevy_hanabi` n'est pas nécessaire pour ces effets.


## Rue de New York de nuit : lumières locales + vapeur (consigne C-2026-12-11-LUMIERE)

Scène `demo_ambiance --scene ny` (rue mouillée, plaque d'égout et cheminée de vapeur, enseignes « HOTEL » avec une
lettre mourante, « BAR », « OPEN » clignotant, lampadaires, vitrines, feu rouge, taxi). `--avant` = néons fixes,
4 ombres fixes, pas de vapeur : la planche et la mesure utilisent le même exe.

Briques : `mcf_ambiance::lumieres` (`Motif` fixe / clignotant / panne par salves / mourant, déterministe par graine ;
`LumiereLocale` = intensité × motif × fondu de distance ; `TubeLumineux` ; `BudgetOmbres` = N lumières les plus
proches avec ombres, marge de 3 m contre les bascules) ; `EmetteurParticules` + `Prereglage::vapeur()` ;
`particules.wesl` éclairé par les lumières en grappes de Bevy (phase Henyey-Greenstein g 0,45, contre-jour).

**Pièges vus** : (1) `StandardMaterial::emissive_exposure_weight` vaut 0 par défaut dans Bevy : l'émissif est alors
une valeur d'affichage (50 = blanc saturé quelle que soit l'exposition). Avec un poids de 1, il se donne en cd/m²
(fenêtres 8 à 24, vitrines 22 à EV 4). (2) Une `PointLight` invisible de grand rayon devant une vitrine se reflète en
disque net sur une chaussée mouillée (rugosité 0,12) : la mettre dans la boutique, derrière la vitre, avec un petit
rayon (0,12 m). (3) Rendu hors écran (`--hors-ecran`, sans winit) : marche sur le serveur en llvmpipe, sert à
contrôler les shaders et les captures, jamais à mesurer.

Mesures brutes (2026-12-11, exe croisé 299684c3a, `--mesure --duree 30`, PC d'Aroun : Ryzen 7 3700X, **RTX 3060 Ti**,
Vulkan, pilote 610.88, 1920 × 1080, fenêtre hors écran sans focus, sans vsync, release ; aucun build pendant la
mesure ; CPU du système à 39-44 % en moyenne (autres logiciels d'Aroun) : chiffres indicatifs).

| | Avant | Après | Écart |
|---|---|---|---|
| GPU total, moyen / p99 | 1,254 / 1,671 ms | 1,372 / 2,078 ms | +0,118 / +0,407 ms |
| Passe transparente (vapeur), moyen / p99 | absente | 0,120 / 0,622 ms | +0,120 / +0,622 ms |
| Ombres (`auxiliary_views`), moyen | 0,366 ms | 0,382 ms | +0,017 ms |
| Passe opaque, moyen | 0,445 ms | 0,415 ms | −0,030 ms (bruit) |
| Image, moyen / p99 / pire | 4,14 / 5,86 / 11,6 ms | 4,52 / 6,94 / 93,6 ms | 1 image > 50 ms après |
| Images/s moyen / 1 % bas | 241,8 / 151,0 | 221,4 / 89,4 | |
| Rendu CPU moyen | 0,584 ms | 0,562 ms | |

Lecture : le coût GPU vient surtout de la vapeur quand la caméra passe près d'elle (p99 0,62 ms : recouvrement).
Le motif des lumières et le budget d'ombres ne coûtent presque rien. L'image (≈ 4,5 ms) est limitée par le CPU, pas
par le GPU (1,4 ms). La pire image de 93,6 ms (une seule) n'est pas expliquée : compilation d'un pipeline à la
première vapeur ou bruit du système, à vérifier par une seconde mesure. Le banc écrit `commit = ?` (pas de git
dans le dossier de l'exe croisé) : le commit est 299684c3a.

### Étape 2 : soleil bas, rayons, brume (branche `ambiance/rayons-brume`)

Demande d'Aroun : lever et coucher du soleil, rayons dans les arbres, lieux brumeux. Scènes de référence (Boss) :
lisière au lever du soleil, vue large de ville au coucher. `demo_ambiance --scene aube|ville` (module `jour` de
l'exemple) ; `--avant` = le ciel de l'éditeur (atmosphère de Bevy telle quelle, sans brume volumétrique).

Briques : `mcf_ambiance::brume` (doc du module = référence).
- `milieu_terre(aerosols)` : air de la Terre, aérosols réglables (× air pur ; `visibilite()` donne la distance).
  Aube 25 (≈ 35 km), ville 45 (≈ 20 km).
- `texture_densite(ProfilBrume)` : densité 3D en nappes, périodique en X et Z (plusieurs boîtes côte à côte se
  raccordent sans couture), dense en bas, nulle au plafond. `ProfilBrume::vallee()`, `air_humide()`.
- `BrumeDerivante` (la nappe glisse), `compensation_lumiere` (piège 1), `orientation_soleil(hauteur, azimut)`.

Pièges de Bevy 0.20 (lus dans le code, voir la doc du module) :
1. Lumière entrant dans la brume × `exp(−densité × demi-diagonale de la boîte × (absorption + diffusion))` : une
   grande boîte est noire. Découper (vallée : 4 boîtes de 600 m), densité basse, `light_intensity` compensée.
2. Ambiante de la brume inutilisable (pas d'exposition, décroît avec la longueur du rayon) : une brume à l'ombre
   ne fait qu'assombrir. Poser les nappes au soleil (vallée ouverte vers le soleil levant).
3. Brume éclairée seulement dans les cascades d'ombre du soleil (aube 2,8 km, ville 3,5 km).
4. `step_count` pas sur la traversée de la boîte : boîte longue = rayons en marches.
5. `ScatteringMedium::earth` : Mie avec absorption (3,996e-6) et diffusion (0,444e-6) inversées par rapport à
   Hillaire 2020. `milieu_terre` les remet dans l'ordre.

État (2026-12-11) : serveur 36 tests OK, clippy `-D warnings` propre. Planche llvmpipe avant / après :
`I:\Aa_MCF_Studio\serveur-build-sauvegarde\sorties\jour\planche-etape2-v1.png` (images `aube-*-v2`, `ville-*-v4`).
Vu : rayons nets entre les troncs, contre-jour doré, ciel du couchant, rivière qui reflète le ciel. Tonemap :
Tony gardé (AgX plus terne sur ces vues, `*-apres-agx-v2.png`). **Limites honnêtes** : la vallée brumeuse se voit
peu derrière les troncs (aube) ; les rayons des tours dans la brume restent discrets (ville) ; brume à l'ombre
sombre (piège 2) ; blocs = repères, pas des modèles.

**Coût mesuré** (2026-12-11, exe croisé 20019af4b, PC d'Aroun : Ryzen 7 3700X, RTX 3060 Ti, Vulkan, pilote 610.88,
1920 × 1080, `mesurer-discret.ps1` : fenêtre hors écran, focus jamais pris, aucun build ; 30 s ; parcours lent).
Données : `I:\cargo-cibles\lumiere-brume\mesures\` (l'essai `1796972003_*` est refusé : un `cargo` court est passé).

| | aube-avant | aube | ville-avant | ville |
|---|---|---|---|---|
| GPU total, moyen / p99 | 2,78 / 3,27 ms | 9,21 / 10,16 ms | 2,55 / 2,91 ms | 6,88 / 7,38 ms |
| `volumetric_lighting`, moyen / p99 | absente | **6,52 / 7,35 ms** | absente | **4,26 / 4,68 ms** |
| Boîtes de brume | 0 | 5 (sous-bois + 4 vallée) | 0 | 4 |
| Passe opaque, moyen | 0,91 ms | 0,81 ms | 0,68 ms | 0,69 ms |
| Mémoire du processus, moyenne | 0,62 Gio | 0,53 Gio | 0,56 Gio | 0,66 Gio |

Lecture : les autres passes (atmosphère, ciel, sondes du ciel, bloom) ne changent pas ; le milieu `milieu_terre`
ne coûte rien de plus. **La brume volumétrique de Bevy coûte ≈ 1,1 à 1,3 ms GPU par boîte** en 1080p (marche de
64 pas en pleine résolution, une passe par boîte) : **trop cher pour le jeu en l'état** (budget de l'ambiance
entière visé : quelques ms). Aube : `images_sans_focus` = toutes et 60 images/s plafonnées (fenêtre non active),
les trois autres mesures non ; le temps GPU par passe reste comparable. Pistes, à mesurer avant tout usage en jeu :
(1) `[bevy-patch]` du piège 1 → une boîte par zone au lieu de 4 ; (2) `--pas-brume 32` ; (3) brume en demi ou quart
de résolution puis mise à l'échelle (`[bevy-patch]`) ; (4) brume lointaine par l'atmosphère seule, boîtes
seulement près de la caméra.
Pistes ensuite : `[bevy-patch]` mesuré de la lumière ambiante de la brume (ciel × exposition × densité) et de
l'atténuation par la boîte (piège 1), pour une brume claire à l'ombre et des boîtes de toute taille.

**Décision de Boss (2026-12-11, budget)** : brume volumétrique en jeu ≤ **1,5 ms GPU** (3060 Ti, 1080p, réglage
« haut ») ; réglage « bas » = atmosphère seule (coût nul). Rien dans le jeu tant que ce budget n'est pas tenu.

**Budget de la brume (point 3 de Boss, branche `ambiance/brume-budget`)** : deux `[bevy-patch]` dans
`crates/bevy_pbr/src/volumetric_fog/` (repères `[MCF]` dans le code).
- A (automatique) : la 2e marche du shader (lampes ponctuelles et spots, `step_count` pas, densité + grappes à
  chaque pas) est sautée quand aucune lampe ponctuelle ne porte `VolumetricLight` ; la transmittance de
  l'atmosphère vers le soleil est lue aux deux bouts du rayon puis interpolée (2 lectures au lieu de 64).
- B (option) : `bevy::light::VolumetricFogHalfResolution` sur la caméra. Boîtes calculées dans une texture
  Rgba16Float de demi-résolution, puis `volumetric_fog_upsample.wesl` les agrandit sur la vue : le pixel en haut à
  gauche de chaque bloc 2×2 est exact, les 3 autres mélangent les texels voisins selon l'écart de profondeur (pas de
  brume qui déborde sur un tronc). Démo : `--brume-demi`.
- Images llvmpipe 1280 × 720 (`I:\Aa_MCF_Studio\serveur-build-sauvegarde\sorties\brume\planche-brume-budget.png`) :
  A = image de `main` (écart max 3/255) ; B = écart moyen 0,06/255, max 42 sur 0,002 % des pixels (bords).
- Coût GPU mesuré (2026-12-11, créneau de Boss, `mesurer-discret.ps1`, 3060 Ti, Vulkan, 1920 × 1080, 30 s,
  passe `volumetric_lighting`, moyenne / p99 / pic en ms) :

  | Scène | `main` (avant) | A (brume pleine) | A + B (`--brume-demi`) | A + B, `--pas-brume 32` |
  |---|---|---|---|---|
  | aube | 6,54 / 7,54 / 7,84 | 3,65 / 4,15 / 4,30 | **1,23 / 1,46** / 1,56 | 0,78 / 1,05 / 1,19 |
  | ville | 3,68 / 4,73 / 5,11 | 2,05 / 2,74 / 3,12 | **0,72 / 1,10** / 1,43 | 0,43 / 0,48 / 1,05 |

  Budget ≤ 1,5 ms tenu avec B dans les deux scènes : aube en moyenne et p99 (un pic à 1,56 ms), ville en moyenne,
  p99 et pic. Gain de A + B sur `main` : ÷ 5,3 (aube), ÷ 5,1 (ville). Réserves sur les images par seconde :
  - aube (lancement `Start-Process`) : `main` à 90 i/s, mesures brume à 60 i/s (limite sans focus) ; une carte
    moins chargée baisse ses fréquences, donc les chiffres brume de l'aube sont plutôt pessimistes ;
  - ville (lancement par WMI, voir plus bas) : pas de limite, `main` 146 i/s, A 195, A + B 243, pas 32 244. Les
    4 mesures ville sont comparables entre elles ; une comparaison aube / ville est moins sûre.
  Lancement par WMI : le 1er essai ville a pris le focus (Windows Terminal au premier plan, ancêtre de la session :
  la démo hérite du droit de premier plan, winit fait `SW_SHOW`), le garde-fou l'a arrêtée en 2 s.
  `mesurer-discret.ps1` lance maintenant la démo par `Win32_Process.Create` (`SW_SHOWMINNOACTIVE`) : aucun focus pris
  sur 5 lancements. Une 1re mesure ville-demi a été faussée par un build d'une autre session (refaite).
  Mesures : `I:\cargo-cibles\brume-budget\mesures\` (`summary.csv`, un dossier par mesure).

### Vitrine de la place d'Alavak (C-2026-12-11-VITRINE-ALAVAK, branche `ambiance/vitrine-alavak`)

`voir_monde --ambiance soleil|coucher|matin-brume|nuit-pluie` (module `vitrine` de l'exemple de `mcf_monde`) : le
monde du jeu (copie de la carte) sous le ciel de `mcf_ambiance`, sans brume volumétrique. Nuit : pluie et sol mouillé
de `mcf_meteo`, une lumière par lampadaire du décor (`street_lamp_park4m` seulement : foyer du `.glb` à 3,7 m), une
sonde de reflet. Options `--taille LxH` (rendu hors écran) et `--regard m`. Images, planche et liste « vrai en jeu /
pas encore » : `I:\Aa_MCF_Studio\vitrine\alavak-2026-12-11\`. Constats : EV 2,5 et 6 000 lm la nuit (EV 4 : place
noire) ; `DistanceFog` + atmosphère en vue large = défaut à l'horizon (montagnes inversées dans le ciel, liseré
coloré) : brume du matin par l'atmosphère seule (aérosols × 200).

### Étape 3 : cycle jour / nuit (demande d'Aroun, 2026-12-11 ; après l'étape 2 et la vitrine d'Alavak)

Ordre fixé par Boss : étape 2 → vitrine de la place d'Alavak → étape 3.
- Soleil qui se déplace selon l'heure (lever, midi, coucher ; latitude et saison réglables). Lune qui se déplace
  (position et phase), lumière de lune bleutée la nuit. Étoiles la nuit.
- Transitions douces (heure bleue, heure dorée, crépuscule), exposition automatique qui suit.
- Lampadaires et enseignes allumés à la tombée de la nuit (seuil réglable). Brume du matin liée à l'heure.
- **Le moteur ne possède pas l'horloge du jeu** : ressource d'entrée (ex. `HeureDuMonde` : jour, heure décimale)
  que le jeu remplit depuis l'heure du serveur (règle du jeu : 1 jour = 48 min réelles). Éditeur et démo : curseur
  d'heure et vitesse réglable.
- Réglages (latitude, courbes de couleur, seuils) dans un fichier d'ambiance, rien en dur.
- Recette : planche de 8 heures de la même vue (5 h, 7 h, 10 h, 13 h, 18 h, 19 h 30, 21 h, minuit) ; coût mesuré au
  créneau de Boss (`mesurer-discret.ps1`).
- Découpage, une PR par lot :
  - **3a fait (2026-12-11)** : `mcf_ambiance::cycle`, calcul pur sans feature `rendu` (doc du module = référence).
    `HeureDuMonde` (jour continu depuis l'origine, heure solaire décimale), `ReglagesCycle` (latitude 43,6° N,
    inclinaison 23,44°, 365 jours, équinoxe le jour 79,5, mois lunaire 29,53 j), `calculer` → soleil, lune, phase,
    éclairement ; `lever_coucher`. Orbite circulaire, lune dans l'écliptique : précision ≈ 1°. 13 tests (équinoxe
    midi 46,4°, solstices 69,8° et 23,0°, lever à 6 h à l'est, jour polaire, hémisphère sud, pleine lune au sud à
    minuit, retard de la lune ≈ 49 min par jour).
  - **3b fait (2026-12-11, code seulement, pas d'image)** : `cycle::lumiere` (calcul pur), `cycle::rendu`
    (feature `rendu`), `fichier` (doc des modules = référence). Marques `SoleilDuCycle`, `LuneDuCycle`,
    `ExpositionDuCycle` ; le système ne fait rien sans la ressource `HeureDuMonde`. Avec le ciel de Bevy, le
    soleil garde 130 klx à toute heure (Bevy filtre la couleur et éteint le disque sous l'horizon ; sous l'horizon,
    il éclaire encore le ciel du crépuscule) ; sans ciel, courbe de part d'éclairement et de couleur. Une seule
    lumière à ombres : soleil au-dessus de −1°, sinon lune levée assez pleine. Lune « de jeu » 3 lux bleutée, éclat
    selon la phase par la loi d'Allen (quartier ≈ 9 %). Exposition : courbe EV100 selon la hauteur du soleil (nuit
    4, soleil bas 12, midi 15), sans histogramme. Fichier d'ambiance JSON version 1 (`cycle`, `lumiere_cycle`),
    validation stricte ; exemple = valeurs par défaut : `mcf_ambiance/ambiance/defaut.ambiance.json`. Limite :
    disque de la lune toujours plein.
  - **3c fait (2026-12-11, code seulement, pas d'image ; shader des étoiles pas encore exécuté)** : doc des modules
    = référence. `cycle::etoiles` : ciel tiré d'une graine (4 000 étoiles, déterministe), tourné par le temps
    sidéral (`cycle::temps_sideral`, un tour de plus par an ; test : identique à la formule horizontale classique),
    marque `EtoilesDuCycle` (le moteur pose maillage et matériau) ; quads dessinés à l'infini (profondeur 0 du Z
    inversé) : seulement sur le ciel, jamais devant le décor ; effacés sous l'horizon ; 1,5 pixel au moins ;
    scintillement ; visibles du soleil à −4° (début) à −14° (plein), 60 % effacés par une pleine lune levée ;
    visibilité par `MeshTag`, aucun matériau modifié à chaque image, un appel de dessin, masqué le jour.
    `lumieres::AllumageDeNuit` (`Lampadaire`, `Enseigne`) à côté d'une `LumiereLocale` : éteinte le jour,
    seuils −1° et +3° de hauteur du soleil, écart ± 1° tiré de la position (la rue s'allume lampe par lampe) ; sans
    `HeureDuMonde`, allumée. `cycle::brume_matin` : brume formée en 5 h après le coucher, dissipée de 0 h 30 à 3 h
    après le lever (suit les saisons, continue à toute heure) ; `BrumeDuMatin { volume, compensation }` pose le
    `FogVolume` (densité × facteur, paliers de 1/64) et le **retire** à 0 (un volume masqué coûte encore sa marche).
    Fichier d'ambiance **version 2** : sections `etoiles`, `allumage`, `brume_matin` (la version 1 n'est plus lue).
    83 tests.
  - **3d fait (2026-12-11, code ; images llvmpipe : voir la PR)** : éditeur, section « Heure du jour » de la
    fenêtre Météo (`mcf_editor::conception::heure`, doc du module = référence) : cycle **coupé par défaut** (soleil
    fixe d'après-midi, comme avant) ; actif : heure, jour de l'année, vitesse × règle du jeu (1 = 1 jour en
    48 min), pause ; soleil `SoleilDuCycle`, lune, étoiles (vue 3D seule), `ExpositionDuCycle` sur la caméra 3D.
    `MCF_HEURE` / `MCF_JOUR` : cycle actif au lancement, en pause (captures `--remote`). La météo règle
    `soleil_lux` / `lune_lux` du cycle (nuages) et n'écrit plus les lumières du cycle. Démo : `--heure`, `--jour`,
    `--vitesse` ; `ny --heure` = ciel physique, soleil et lune du cycle, `AllumageDeNuit` sur les lumières
    locales (globes des lampadaires éteints avec leur lampe) ; `aube --heure` = nappes en `BrumeDuMatin`.
    **Nuit lisible** (retour de Boss : nuit hors ville noire) : lune « de jeu » 8 lux, éclat selon la phase adouci
    (`exposant_phase_lune` 0,5 : quartier ≈ 30 %) ; caméra `NuitLisibleDuCycle` = `AmbientLight` de la caméra
    (ambiance de la scène + ciel de nuit bleuté 2,5 cd/m², + 1,5 sous une pleine lune levée, fondu entre 0° et
    −6°) et exposition de nuit plafonnée à EV 3 ; cinq champs de plus dans `lumiere_cycle`. Éditeur et démo `aube`
    / `ville` l'utilisent ; `ny` non (rues éclairées). Limite : les particules ne reçoivent pas ce plancher.
    Reste : planche des 8 heures (`ny --heure 5`, 7, 10, 13, 18, 19.5, 21, 0) et coût GPU au créneau de Boss.

#### C-2026-12-19-E9 (1) : l'eau la nuit (retour d'Aroun du 2026-12-18, capture `water_night.png`)

- Étape 0 : la capture d'Aroun (18/12, 14 h 59) est antérieure au correctif c9d956040 (18/12, 17 h 04 : écume ×
  part du ciel de jour, reflet ambiant 0,08 la nuit, `mcf_meteo::lumiere_ciel`). Preuve avec deux exes de
  l'éditeur : « avant » = `MCF Engine avant 88905abdd E5 …exe` (18/12, 10 h 53), « après » = `MCF Engine.exe`
  (110da58f0, 19/12, 2 h 14). Carte du jeu en lecture seule, 22 mars (jour 81, comme la capture d'Aroun), vue 3D
  cible (−11 157, 8 000), 900 m, tangage 18°, lacet 0. Captures : `I:\cargo-cibles\essai-e9\{avant,apres}-*.png`.
- Mesure : luminance relative moyenne (sRGB → linéaire, Rec. 709) de l'image capturée, deux zones fixes de l'image
  768 × 713 : « large » (60, 130)-(640, 190), « baie » (10, 290)-(170, 400) (`mesurer.py`, même dossier).

  | Heure | Large avant | Large après | Baie avant | Baie après |
  |---|---|---|---|---|
  | 12 h | 0,1203 | 0,1195 | 0,0281 | 0,0282 |
  | 18 h 25 (crépuscule, coucher 18 h 01) | 0,1187 | 0,1127 | 0,1538 | 0,0256 |
  | 0 h 54 (lune de fiction à +3°, dernier quartier, 52 %) | 0,0534 | 0,0010 | 0,4419 | 0,0001 |

  Le jour ne change pas. Avant : au crépuscule et la nuit, la baie est un champ de points blancs (écume à sa
  luminance de jour) et le large reflète l'ambiante « nuit lisible » (bleu-gris). Après : l'eau reflète le ciel
  (rose au crépuscule, noir la nuit sans lune haute). Elle est plus sombre que le sol, éclairé par l'ambiante.
- Avec la lune du vrai ciel (éditeur dev sur 0458354cc), 30 juin 2026 à 0 h, pleine lune d'été, même vue :
  large 0,0084 (sRGB 14, 22, 40), baie 0,0021. La houle se voit sous la lune, sans point blanc
  (`ete-pleine-lune-0h-eau.png`). Vue au sud depuis Alavak (60 m, tangage 3°, lacet 180°) : lune visible au-dessus
  de l'horizon, entre les nuages (`ete-pleine-lune-0h-ciel.png`).

#### C-2026-12-19-E9 (2) : lune du vrai ciel (retour d'Aroun du 2026-12-18 : pas de lune en été)

- Cause : la lune de fiction a une phase fixée par le seul jour du monde (phase 0 au jour 0), et le curseur
  « Jour » de l'éditeur change la date sans changer l'année. Une date a donc toujours la même phase : le 21 juin
  (jour 171), phase 0,84 = dernier croissant levé vers 3 h ; jamais de pleine lune en été. Le calcul de position
  était juste pour ce modèle (dernier quartier à +3,2° à 0 h 54 le 22 mars, capture d'Aroun : plausible).
- Correctif : `ReglagesCycle::annee_reelle` (section `cycle`, défaut 2026, fichier par défaut mis à jour). Jour 0 =
  1er janvier de cette année à 0 h TU ; heure du monde = TU au méridien 0. Module `cycle::lune` : orbite képlérienne
  de la lune (inclinaison 5,145°, excentricité, nœuds et périgée qui tournent) + 12 termes de longitude et 5 de
  latitude (Schlyter), temps sidéral de Greenwich, parallaxe. Phase et part éclairée selon l'angle vrai
  lune-soleil. Champ absent d'un fichier : ancienne lune de fiction (fichiers existants valides).
- Le soleil et les étoiles gardent le modèle (soleil au sud à midi pile) : écart lune / étoiles ≈ 1°, invisible.
- Preuve : test `lune_contre_horizons_2026`, 28 positions (21 mars, 21 juin, 23 septembre, 21 décembre 2026, toutes
  les 4 h) contre JPL Horizons (43,6° N, 0° E, topocentrique, sans réfraction) : écart 0,044° au plus (tolérance
  de la consigne : 2°), part éclairée à 1,5 % près. Test `la_lune_est_visible_des_nuits_d_ete` : du 21 juin au
  22 septembre 2026, lune levée (> 5°) de nuit (soleil < −6°) au moins une nuit sur deux ; 30 juin 0 h (pleine lune
  du 29) : haute au sud. Éditeur : 21 juin 23 h = « Lune visible : oui » (avant : « non : sous l'horizon »).

### Étape 4 : rue mouillée, reflets (branche `ambiance/fenetre-position`, PR #188)

- **Décision de Boss (2026-12-11)** : SSR refusé (grain à tous les réglages essayés). A) **sondes de reflet
  posables** d'abord, fusionnables seules ; B) ensuite, SSR au-dessus des sondes (`[bevy-patch]` mesuré : écrêtage
  des lucioles, rayon raté → valeur de la sonde). Pas de reflet plan (carte à relief).
- **A fait : `mcf_ambiance::sondes`** (doc du module = référence). `SondeReflet` + `Transform` (translation = point
  de capture, échelle = boîte en m, zone d'effet = boîte de parallaxe). 6 caméras HDR → 6 images → copie dans un
  cube (seulement si aucun pipeline n'attend), `GeneratedEnvironmentMapLight` filtre puis s'arrête : plus aucun
  coût par image après ≈ 10 images. **Pièges trouvés** : (1) Bevy lit le cube dans l'espace de la sonde, échelle
  comprise → projection anisotrope par face (sinon reflets faux dans une boîte non cubique) ; (2) le diffus d'un
  cube = éclairage AU POINT DE CAPTURE → façades blanchies : **spéculaire seul par défaut** ; (3) un globe de
  lampadaire près du point de capture grise toutes les façades (mips rugueux) → **`couches_hors_sondes()`** pour
  les sources déjà analytiques, `couches_camera()` sur les caméras du jeu ; (4) un matériau en rendu différé n'est
  pas dessiné par une vue sans `DeferredPrepass` (les caméras de capture le reçoivent si besoin). `demo_ambiance` :
  `--sondes oui|non` (oui dans `ny`), 5 sondes de 22 × 24 × 44 m, `--reflets` à `aucun` par défaut.
  Planche llvmpipe : `I:\Aa_MCF_Studio\serveur-build-sauvegarde\sorties\sondes\planche-sondes-v3.png`. À juger :
  trottoirs mouillés (0,55) teintés rose / bleu sur toute leur longueur (néons proches du point de capture).
  **Coût mesuré** (2026-12-11, RTX 3060 Ti, 1080p, `ny`, 30 s, exe 6482405d, mesures avec le focus complet
  seulement) : rendu GPU 1,382 → 1,626 ms en moyenne (+0,24 ms ; p99 2,288 → 2,475), passe opaque 0,460 → 0,645 ms.
  Les autres passes ne changent pas. Données : `I:\cargo-cibles\lumiere-sondes\mesures*`. **Point ouvert** : mémoire
  du processus 0,45 → 0,85 Gio avec les sondes, cause pas trouvée (cubes ≈ 10 Mo).
- **Plus tard (avis d'Aroun : « assez réaliste, on peaufinera »)** : trottoir mouillé (0,55) teinté rose uni sur
  toute sa longueur, façades sèches teintées par la sonde. Pistes : points de capture au centre de la chaussée à
  1,5 m, loin des néons ; sondes plus petites avec fondu ; pas d'apport de la sonde au-dessus d'une rugosité seuil.

- **Reflets écran (SSR) de Bevy 0.20** (essai, refusé) : `--reflets ssr|aucun` (défaut `aucun`). Le SSR de
  Bevy exige le **rendu différé** (`DefaultOpaqueRendererMethod::deferred()`), donc **pas de MSAA** : SMAA à la
  place (TAA écarté : traînées sur les néons qui clignotent et sur la vapeur). La vapeur reste en rendu direct.
- **Piège** : par défaut, Bevy coupe le SSR **sous** une rugosité de 0,08 (`min_perceptual_roughness: 0.08..0.12`),
  donc sur une flaque presque miroir. Réglage de la démo : `0.0..0.0` ; fin du SSR entre 0,32 et 0,42 (le trottoir
  à 0,55 garde seulement les taches de la lumière directe) ; 16 pas linéaires ; fondu sur 6 % des bords.
- **Flaques sans géométrie** (aucun plan superposé, donc aucun risque de scintillement de profondeur) : texture de
  rugosité 256 × 4096 sur la chaussée (≈ 4,7 cm par texel), bruit stable, eau dans les caniveaux et les ornières :
  flaque 0,03, asphalte mouillé 0,16 à 0,28. Mips calculés sur le CPU et filtrage anisotrope ×16 (contre le
  scintillement au loin). Pour le jeu : à remplacer par un masque de flaques par tuile de route (pas encore spécifié).
- **Limite connue du SSR** : il ne reflète que ce qui est à l'écran (une enseigne hors du cadre disparaît du
  reflet). Repli possible : sonde de lumière (`LightProbe` + `EnvironmentMapLight`) cuite pour la rue, statique.
- **Gouttes éclairées par les lumières locales** (constat A1, NON COMPILÉ) : `precipitations.wesl` lit les
  `PointLight` et `SpotLight` de la grappe de chaque fragment de pluie (même calcul que la vapeur de
  `particules.wesl`, sans ombre). Phase de Henyey-Greenstein vers l'avant : goutte g = 0,6 (≈ 7 fois en
  contre-jour, ≈ 0,4 fois du côté de la lumière), flocon g = 0,3. Les grappes de Bevy sont visibles du fragment
  seulement, donc la boucle est par fragment ; les fragments presque transparents sont rejetés avant. Réglage
  `ReglagesPrecipitations::lumieres_locales` (vrai par défaut). Éclaboussures au sol : même calcul (2026-12-12,
  `eclaboussures.wesl`, mêmes réglages, NON COMPILÉ en local).
  À vérifier : capture `s2` avant / après, coût de la passe transparente en tempête.
- **Ondes de pluie dans les flaques** : déjà dans le matériau météo du jeu (`materiau_meteo.wesl`, `ondulations` :
  anneaux par cellule, 2 couches, à moins de 35 m de la caméra). Aucune scène de recette ne les montrait : option
  `--sol-meteo` de `s2` (2026-12-12), chaussée en `MateriauMeteo` mouillée par la pluie de la scène.
- **Reste de l'étape 4** : captures avant / après (`s2` sans / avec `--sol-meteo`, éclaboussures éclairées) et coût GPU. Planche avant / après (`--reflets aucun` / `ssr`) et mesure au créneau de Boss,
  sur le même exe, avec `--position -4000,0`.

### Intérieurs : exposition adaptative et ombres des lampes proches (C-2026-12-18-E4)

Constat de l'essai de la banque de Tolosa dans le jeu (Game, C-2026-12-18-G2) : exposition fixe du jeu (EV100 13,8,
réglée pour le soleil) = sous-sol presque noir ; 72 points lumineux du glTF sans ombre, leur lumière traverse murs et
dalles.

- **Exposition** (`mcf_ambiance::exposition`) : `ExpositionAdaptative` sur la caméra, `ZoneExposition` (boîte
  orientée, EV100, fondu, priorité) posée par la carte ou le jeu. Dehors : exposition du cycle (ou valeur fixe), non
  bornée (la nuit reste à EV100 ≈ 4). Dans une zone : EV100 de la zone, bornée à 8 à 14. Transition exponentielle,
  95 % en 1,5 s, indépendante de la cadence. Pas d'histogramme GPU (l'`AutoExposure` de Bevy suit un mur blanc ou une
  porte ouverte sur la rue) : déterministe, aucun coût GPU.
- **Ombres** : `AdopterLumieres` sur la racine d'une scène glTF : ses `PointLight` / `SpotLight` entrent dans le
  budget d'ombres existant (`BudgetOmbres`, N plus proches de la caméra, 2 par défaut depuis l'essai du 2026-12-19 (0,95 ms GPU par ombre), 2 / 4 / 8 selon la qualité).
- Essai : exemple `essai_banque` (GLB de la banque hors git, `--mode avant|apres`, `--vue dehors|hall|coffres`).
- **Reste à faire (E5, plus tard)** : couper la lumière d'une lampe hors de sa pièce. Une lampe sans ombre éclaire
  encore à travers les murs et les dalles.

#### Mesures de l'essai de la banque (2026-12-19, commit 1f1bb8ab9)

Conditions : RTX 3060 Ti, profil dev (dépendances opt 3), 1600 × 900, sans vsync, caméra fixe, 20 s après 5 s de
chauffe, fenêtre hors écran. 81 points lumineux dans la scène. Captures (hors git) :
`I:\cargo-cibles\essai-e4\captures\e4-{hall,coffres}-{avant,apres}.png` ; script `I:\cargo-cibles\essai-e4\lancer.sh`.

| Vue | Mode | EV100 | Ombres | GPU total (ms) | dont ombres `auxiliary_views` | dont `main_opaque` | FPS moyen | FPS 1 % bas |
|---|---|---|---|---|---|---|---|---|
| hall | avant | 13,8 fixe | 0 | 8,32 | 0,00 | 7,68 | 96,1 | 64,5 |
| hall | après | 11 (zone) | 4 | 11,11 | 3,83 | 6,72 | 60,0 | 48,1 |
| hall | après | 11 (zone) | 2 | 10,87 | 1,96 | 8,22 | 77,6 | 58,0 |
| coffres | avant | 13,8 fixe | 0 | 5,62 | 0,00 | 5,04 | 130,7 | 107,9 |
| coffres | après | 9,5 (zone) | 4 | 9,85 | 3,70 | 5,62 | 84,8 | 63,8 |
| coffres | après | 9,5 (zone) | 2 | 7,66 | 1,88 | 5,14 | 103,2 | 74,6 |

- Exposition : à l'écran, le hall et la salle des coffres deviennent lisibles (avant : coffres presque noirs). Coût
  GPU nul, comme prévu.
- Ombres : environ **0,95 ms GPU par lampe ponctuelle avec ombre** (6 faces de profondeur) sur la 3060 Ti. 4 ombres
  = 3,7 à 3,8 ms. C'est le poste le plus cher de l'étape.
- Le temps CPU du rendu monte de 0,15 à 2,55 ms en mode après (choix des ombres + vues d'ombre).
- `main_opaque` du hall varie de 6,7 à 8,2 ms d'une mesure à l'autre : bruit de mesure de ± 1 ms, non expliqué.
- Hall après (4 ombres) : FPS moyen bloqué à 60,0 exactement alors que le GPU prend 11,1 ms. Cause non trouvée
  (vsync coupé dans l'exemple).
- Coffres après : la lumière visible est surtout l'ambiante bleue du ciel, pas les lampes. Les ombres des lampes ne
  sont pas visibles sur la capture. La lumière des lampes sans ombre traverse encore les dalles (reste E5).
- Avertissement Bevy au démarrage : la liste de clustering passe de 1 024 à 2 048 tranches (81 lampes).

#### E5 (a) : la lumière ne traverse plus les dalles (C-2026-12-19-E5)

- Cause : un point lumineux de Bevy sans ombre éclaire tous les maillages à sa portée. `RenderLayers` filtre la vue
  et les ombres, pas les maillages éclairés. Les 81 lampes du GLB de la banque n'ont pas de portée (`range` absent =
  infinie).
- Mesure : `mcf_ambiance::lumieres::ZoneLumieres` (boîte orientée, priorité, `visible_dehors`). Une `LumiereLocale`
  dans une zone éclaire seulement si la caméra est dans la même zone. Caméra dehors : seulement les zones
  `visible_dehors`. Lumière hors zone : toujours. Fondu `FONDU_ZONE_S` = 0,4 s. Une lampe à 0 est cachée (hors des
  grappes). La zone d'une lampe est recalculée seulement quand la lampe ou une zone bouge.
- Essai : une zone par niveau (sous-sol 2, sous-sol 1, rez, étage ; limites 0,3 m sous chaque sol). Option
  `--lampes` : liste des lampes, position, intensité, zone. Toutes les 81 lampes ont la bonne zone (29 / 23 / 18 / 11).
  Allumées : hall 17 (la 18e = `SOCK_LUMIERE_Secours6`, intensité 0 dans le GLB), coffres 23, dehors 27.
- Mesures (mêmes conditions, 2 ombres) :

| Vue | GPU total (ms) | `main_opaque` | ombres | FPS moyen | FPS 1 % bas |
|---|---|---|---|---|---|
| hall, sans zones | 10,87 | 8,22 | 1,96 | 77,6 | 58,0 |
| hall, zones | 4,33 | 2,12 | 1,71 | 141,1 | 110,5 |
| coffres, sans zones | 7,66 | 5,14 | 1,88 | 103,2 | 74,6 |
| coffres, zones | 4,19 | 2,13 | 1,57 | 146,2 | 107,3 |

- À l'écran (`I:\cargo-cibles\essai-e4\captures\e5a-*-zones.png`) : le hall perd la teinte bleue des autres
  niveaux. Plus d'avertissement de redimensionnement des grappes.
- La salle des coffres reste bleue. **Correction (2026-12-19)** : ce n'est pas l'ambiante (celle de l'essai est la
  `GlobalAmbientLight` de Bevy, blanche, 80). Les lampes des sous-sols ont dans le GLB la couleur (0,49 ; 0,74 ; 1),
  environ 10 000 K. Décision de Boss : Game passe ces lampes en blanc neutre d'environ 4 500 K ; le moteur ne change
  pas les couleurs d'un asset.
- Limite levée par (e) : vue d'une zone vers une autre (escalier, porte) = zones voisines.

#### E5 (b) : carte d'ombre des points lumineux, 1024 contre 512

Zones actives, 2 ombres, option `--carte-ombre` de l'essai. `auxiliary_views` = ombres des points lumineux.

| Vue | Carte | Ombres moyen (ms) | Ombres p99 | GPU total | FPS moyen |
|---|---|---|---|---|---|
| hall | 1024 | 1,72 | 2,22 | 4,64 | 133,9 |
| hall | 512 | 1,55 | 2,06 | 4,62 | 132,3 |
| coffres | 1024 | 1,57 | 2,07 | 4,20 | 144,8 |
| coffres | 512 | 1,45 | 1,95 | 4,08 | 146,5 |

- Gain de 512 : 0,12 à 0,16 ms seulement. Le coût d'une ombre vient du nombre d'objets dessinés dans les 6 faces,
  pas de la taille de la carte.
- Captures `e5b-{hall,coffres}-{1024,512}.png` : écart presque nul (hall : 413 pixels, 0,03 %, écart max 12/255 ;
  coffres : aucun pixel au-dessus de 8/255). Ces vues montrent peu d'ombres de lampes : la qualité n'est pas jugée
  sur une ombre nette.
- Conclusion : garder 1024 (défaut de Bevy). Pour baisser le coût des ombres : moins d'objets par face (portée des
  lampes, objets sans ombre), pas une carte plus petite.

#### E5 (c) : blocage à 60,0 FPS dans le hall

- Mesure d'origine (hall, sans zones, 4 ombres) : 1 200 images en 20 s, temps d'image centrés sur 16,7 ms (cadence
  60 Hz), alors que le GPU prend 11,1 ms. `focus` = 0, `masquee` = 0.
- Refaite deux fois avec les mêmes réglages (`--sans-zones --ombres 4`) : 83,5 et 74,2 FPS, pas de cadence à 60 Hz.
- Cause : non trouvée. Hypothèse non prouvée : cadence imposée à cet instant par l'extérieur (compositeur Windows,
  autre programme sur le GPU). Le blocage n'est pas dans le code de l'essai (`PresentMode::AutoNoVsync` en mesure).
  Avec les zones : 141 FPS, plus de blocage.

#### E5 (d) : ambiante par zone

- `ZoneLumieres::ambiante` : facteur de 0 à 1 de la lumière ambiante quand la caméra est dans la zone (1 = aucun
  changement). Système `ambiante_par_zone` (PostUpdate, après le cycle jour / nuit) : il écrit l'`AmbientLight` de la
  caméra active = base × facteur, avec un fondu de `FONDU_ZONE_S`. La base est l'`AmbientLight` de la caméra, sinon la
  `GlobalAmbientLight`. Une valeur écrite par un autre système (cycle de nuit) devient la nouvelle base. À la sortie,
  la caméra retrouve sa base, et l'`AmbientLight` ajoutée par le moteur est retirée (`EtatAmbianteZone`). Hors zone
  de facteur différent de 1 : rien ne change, coût nul. Test : `l_ambiante_suit_le_facteur_de_la_zone`.
- Essai : `essai_banque --ambiante-sous-sols <facteur>` (zones `B..`), `--ambiante <cd/m²>`.
- Mesure (2026-12-19, vue `coffres`, mode après, ev100 = 9,50 dans les deux cas, capture après 1 800 images,
  `I:\cargo-cibles\essai-e4\captures\e5d-coffres-amb{1,0.2}.png`) :

  | Facteur | Luminance linéaire moyenne | sRGB moyen R / G / B | B / R |
  |---|---|---|---|
  | 1 | 0,0760 | 67,0 / 77,0 / 90,0 | 1,34 |
  | 0,2 | 0,0439 | 41,1 / 56,4 / 73,7 | 1,79 |

  Luminance −42 %. Le voile gris uniforme disparaît. Le reste est la lumière des lampes : B / R monte, donc la
  teinte bleue vient des lampes du GLB (correction de Game, 4 500 K), pas de l'ambiante.
- Remarque corrigée par C-2026-12-19-E8 : aucune perte de textures au fil du temps. Les captures des coffres à
  600, 1 200, 1 800 et 3 000 images (`I:\cargo-cibles\essai-e4\e8\coffres-<n>.png`) sont identiques à l'octet près
  (md5 `3ea1dc89…`), et identiques à `e5d-coffres-amb1.png` et à `e5a-coffres-zones.png` (600 images). Seule autre
  sortie : `c-600-a.png` = `e5b-coffres-1024.png`, qui diffère d'un seul pixel, d'une valeur de 1. Le journal
  `journal_textures` (`essai_banque`) donne à chaque seconde, de 1 à 21 s : 12 matériaux à texture de couleur,
  12 chargées, 0 en attente, 0 en échec, 42 images. Explication probable de la vue unie : 16 des 28 matériaux du GLB
  n'ont pas de texture, seulement une couleur (`M_BankLimestone`, `M_BankPorcelain`, `M_BankNickel`,
  `M_BankSerpentine`…). Sous −6 m, ils portent 65 % des sommets (Nickel 37 180, Brass 12 432, Gold 9 488,
  Limestone 5 152…). Non prouvé : le matériau de chaque mur visible dans la capture. La remarque « une capture à
  600 images avait ses textures » était fausse.

#### E5 (e) : zones voisines

- `ZoneLumieres::voisines` (liste d'entités, constructeur `.voisines([..])`) : escalier, porte, trémie. Caméra dans
  une zone : ses lampes, celles de ses voisines et celles des zones qui la déclarent voisine restent allumées
  (`zones_vues`). Le budget d'ombres reste global.
- Une cage d'escalier = une petite zone qui déclare les deux niveaux voisins. Plus petite que les niveaux, elle gagne
  au palier : la caméra y voit les deux niveaux éclairés. Au rez loin de l'escalier : le rez et la cage, pas le
  sous-sol. Test : `au_palier_les_deux_niveaux_sont_eclaires`.

#### E5 (f) : source automatique des zones pour les bâtiments du jeu (ACCORDÉE par Boss le 2026-12-19, côté moteur codé)

Constat (2026-12-19, `assets/batiments` du jeu) : 13 GLB de bâtiments. **Seule la banque a des lampes** (81) et une
convention de noms par niveau : `SM_BANK_<niveau>_<pièce>_<matériau>`, niveaux `B02`, `B01`, `L00`, `L01`, pièces
`Lobby`, `Stairs`, `Cafe`, `Washroom`… Les 12 autres GLB n'ont ni lampe ni niveau nommé. Le nombre de 76 bâtiments
compte les instances sur la carte : les zones se calculent par modèle, une fois, pas par instance.

Décision : **calcul hors ligne, à la validation de l'asset (outil de Game), résultat dans un fichier à part
`<modele>.zones.json`**, à côté du GLB. Pas dans la fiche `<modele>.objet.json` : son lecteur strict
(`mcf_destruction`, `deny_unknown_fields`, v1) appartient au chantier de Fable. Un format = un seul propriétaire.
Le moteur lit `<modele>.zones.json` et pose les zones sous la racine de chaque instance. Sans ce fichier : aucune
zone, rien ne change.

1. **Niveaux** : grouper les maillages par jeton `_(L|B)\d\d_`. Zone d'un niveau = boîte englobante des maillages du
   niveau, dans le repère du modèle. En hauteur : du sol du niveau (−0,3 m) au sol du niveau suivant (−0,3 m), pour
   que les lampes de plafond soient dedans. `visible_dehors` = vrai pour `L..`, faux pour `B..`.
2. **Escaliers et trémies** : les maillages `Stairs` d'un niveau donnent une petite zone (leur boîte, étendue au
   niveau suivant). Elle déclare voisins les deux niveaux qu'elle relie.
3. **Pièces** (plus tard, si une mesure le demande) : même méthode avec le jeton de pièce ; portes = voisines.
4. **Ambiante (d)** : facteur par zone, `B..` = valeur basse par défaut (sans fenêtre), `L..` = 1.
5. **Contrôle** : chaque lampe du GLB doit tomber dans une zone. Sinon, la validation échoue et donne la liste.
   Un GLB avec des lampes mais sans jeton de niveau : refusé à la validation (un humain ajoute les jetons dans
   Blender, pas des boîtes à la main).
6. **Sans lampe** : aucune zone, rien ne change (les 12 autres modèles aujourd'hui).

Format de `<modele>.zones.json` (données NON FIABLES, validation stricte côté moteur : au plus 64 zones, valeurs finies,
boîtes dans l'emprise du modèle, voisines = indices existants, facteur ambiant dans [0 ; 1]) :

```json
{
  "version": 1,
  "zones": [
    { "nom": "B02", "min": [-32.4, -12.4, -22.4], "max": [32.4, -6.3, 25.6], "dehors": false, "ambiante": 0.2 },
    { "nom": "B02-B01 escalier", "min": [...], "max": [...], "dehors": false, "ambiante": 0.2, "voisines": [0, 1] }
  ]
}
```

Pourquoi hors ligne plutôt qu'au chargement : pas de coût par instance ni à chaque chargement, un résultat
vérifiable dans git (diff du fichier), et le moteur ne dépend pas des noms de maillages à l'exécution.
Coût : un passage de l'outil de validation de Game ; côté moteur, un lecteur de `<modele>.zones.json`
(`deny_unknown_fields`, version 1) et la pose des zones.

**Côté moteur (fait)** : `mcf_ambiance::zones` — `FichierZones::lire` / `lire_chemin` (au plus 64 Kio, 64 zones,
16 voisines par zone, coordonnées finies à 1 000 m au plus, côté de boîte ≥ 0,1 m, ambiante dans [0 ; 1], nom de 1 à
64 caractères, voisines = autre zone existante sans doublon ; refus avec le champ), et `poser_zones(commandes,
instance, &fichier)` (zones enfants de l'instance : elles suivent sa position, sa rotation et son échelle).
`voisines` est le seul champ facultatif (absent = aucune). **Reste côté Game** : l'outil qui écrit
`<modele>.zones.json` à la validation, et l'appel à `poser_zones` au chargement d'une instance.

### Étape 5 : ville de nuit, fenêtres éclairées (C-2026-12-19-E10, étape 1)

Module `mcf_ambiance::fenetres` (doc du module = référence). Poser `AdopterFenetres` sur la racine de la scène d'un
**bâtiment** (jamais d'un prop ni d'un personnage). Chaque vitre arrivée sous elle passe au matériau météo de vitre
(matériau d'origine + météo + allumage de nuit ; avant l'étape 2c : `MateriauVitre`, retiré). Aucune lumière ajoutée : émissif seulement, le bloom fait le halo.

- **Îlots** : au chargement (CPU, une fois par maillage), le maillage de vitre est découpé en îlots connexes
  (sommets soudés à 1 mm). Une fenêtre fusionnée avec d'autres dans un même maillage n'est jamais coupée. Le numéro
  d'îlot est écrit dans `UV_1` (`x` = numéro, `y` = 1 si mur-rideau). Un `UV_1` d'origine est remplacé.
- **Mur-rideau** : îlot dont la boîte a un côté de plus de 4 m. Découpé dans le shader en cellules monde de
  1,6 × 3,2 × 1,6 m (une travée sur un étage).
- **Graine** : origine monde de l'instance (arrondie à 10 cm) mêlée au numéro d'îlot. Écart avec la méthode de la
  passation (centre monde de l'îlot) : même stabilité, mais le maillage reste partagé entre les instances d'un même
  bâtiment (pas de copie par instance). Même placement = même graine sur tous les clients, sans réseau.
- **Part allumée** : profil horaire (≈ 0,35 à 21 h, ≈ 0,05 à 4 h, réveil vers 6-7 h ; réglage du 2026-12-19) multiplié par l'obscurité
  (soleil de +4° à −6°). Nulle de jour. Une fenêtre est allumée si son tirage du jour est sous la part : la ville
  s'éteint fenêtre par fenêtre, et ce ne sont pas les mêmes fenêtres chaque nuit.
- **Couleur** : 88 % chaudes (2 700 à 3 500 K, plus saturées que le corps noir), 12 % froides (4 000 à
  6 500 K) ; force 0,3 à 1 par fenêtre. Luminance réglable (`ReglagesFenetres::luminance`, **3** par défaut).
- **Profondeur** : bas de l'étage plus sombre (étage de 3,2 m, monde) ; 35 % des fenêtres ont un rideau tiré
  d'un côté (motif de 1,3 m le long de la façade). Facteur dans [0,13 ; 1] (`fenetres::profondeur`).
- **Coût** : aucune entité ni aucun matériau en plus par fenêtre (un matériau de vitre par matériau d'origine) ;
  les matériaux sont réécrits seulement quand la part change de 0,005 ou plus (quelques fois par minute de jeu).

**Contrat de nommage des vitres (pour Game)** : le **nom du matériau** décide (casse ignorée, suffixe Blender
`.007` ignoré). Nom conseillé pour un nouvel asset : `MCF_Fenetre` (ou `MCF_Fenetre_<variante>`). Reconnus aussi
(assets existants) : un nom qui contient `fenetre`, `glass`, `vitre`, `vitrage` ou `windows`, ou le nom `verre`
seul. Refusés : `verre_noir`, `verre_fume`, `M_Window_Frame` (cadre), panneaux (`M_ATMPanel`, `M_NoisePanel`).
Une vitre = un matériau à part, appliqué seulement aux faces de verre (pas au cadre). Une fenêtre = une surface
connexe ; deux fenêtres ne partagent aucun sommet.

**Bâtiments conformes** (inventaire du 2026-12-19, 1 067 GLB lus, `I:\cargo-cibles\essai-e10\inventaire-vitres.txt`) :
- `11_Batiments\*` (9 GLB : banque centrale, usine, deux fermes, station-service, maisons A, B, C, supérette) et
  `15_Garage\Garage\Workshop_Garage.glb` : `M_Glass`, vitres fusionnées en 1 à 4 primitives.
- `14_Cite\*` (barre, commerces, tour) : `M_Cite_Windows` et `M_Glass`.
- `buildings\*` (caserne, commissariat, hôpital, hôtel d'affaires, immeubles grand / moyen / petit, tour
  d'appartements, tour de bureaux) : `MI_Glass`, un maillage par fenêtre (2 à 154 primitives).
- `buildings\MCF\banque_centrale_tolosa` : `BANK_Vitrage.007`, 67 grands panneaux (mur-rideau).
- `buildings\Panics\maison_plein_pied`, `maison_surelevee` : `verre`.

**Essai à l'écran (2026-12-19, éditeur en profil dev, `--features dev,remote`, cible `moteur-dev`, exe sur c2786c510 +
variables d'essai)** : carte du jeu en lecture seule, jour 81 (22 mars), fenêtre hors écran sans focus. Aucun éditeur
d'Aroun ouvert pendant l'essai (vérifié), aucun build. Variables d'essai : `MCF_FENETRES=0` (avant, même exe),
`MCF_FENETRES_LUMINANCE` (nombre dans [0, 1000]). Captures et planche : `I:\cargo-cibles\essai-e10\`
(`planche-e10-fenetres.png`, script `lancer-e10.ps1`).

- Le shader compile et s'affiche. Chaque fenêtre s'allume seule, aucune fenêtre coupée ; 21 h nettement plus
  allumé que 0 h 54 ; 12 h : aucune fenêtre allumée, vitres inchangées.
- Luminance : 40 = fenêtres blanches saturées (refusé) ; 8 = lisible, ton crème chaud ; 4 = plus discret, encore
  pâle. **Défaut 8.** Reste : le ton reste trop pâle à l'œil (pas d'orange franc) ; piste : couleurs plus saturées
  dans `COULEURS_K` (2 700 K), à juger avec Aroun.
- GPU (RTX 3060 Ti, vue (−11 450, 8 300), 350 m, tangage 14°, 1 870 entités visibles, 3,19 M triangles,
  3 relevés par cas) :

  | 21 h | GPU total | `main_opaque_pass_3d` | `main_transparent_pass_3d` | `bloom` |
  |---|---|---|---|---|
  | avant (`MCF_FENETRES=0`) | 8,09 / 7,84 / 7,77 ms | 5,26 / 5,07 / 4,98 ms | 0,14 / 0,12 / 0,12 ms | 0,13 / 0,11 / — ms |
  | après (luminance 8) | 7,98 / 7,80 / 7,71 ms | 5,26 / 5,10 / 5,01 ms | 0,09 / 0,09 / 0,09 ms | 0,10 / 0,10 / 0,10 ms |

  Écart dans le bruit de mesure (± 0,2 ms) : coût non mesurable à cette échelle. Non mesuré : mur-rideau de la
  banque de Tolosa (pas dans cette vue), build release.
- Mesure « avant » de l'essai E9 (`essai-e9\apres-0h54.png`) non utilisable comme avant : les immeubles n'y étaient
  pas chargés.

**Réglage après le retour de Boss (2026-12-19, même exe dev, luminance 3)** : 35 % à 21 h, 5 % à 4 h ; tons
chauds variés, quelques fenêtres froides ; intensité et profondeur variables (plus d'aplat crème). Captures :
`essai-e10\r2-*.png`, planche `essai-e10\planche-e10-fenetres-r2.png`. GPU à 21 h (même vue, 3 relevés) : total
7,79 / 7,72 / 7,74 ms, `main_opaque_pass_3d` 5,02 / 5,02 / 5,01 ms (avant : 5,26 / 5,07 / 4,98), transparent
0,11 / 0,09 / 0,09 ms. Écart sous le bruit (± 0,15 ms) : l'objectif « moins de 0,05 ms » n'est pas mesurable
avec ce relevé, il n'est pas contredit.

**Mini-carte vide la nuit (vue sur la planche de 0 h 54)** : pas lié à la nuit en soi. Le premier refait (60 images
au lancement) passe avant que les pipelines de la vue hors écran soient prêts ; un refait forcé (Plan puis
perspective) donne la bonne image la nuit. Lancement de nuit = plus de shaders à compiler (étoiles, lune, vitres).
Correctif : deux refaits de confirmation, 5 s et 20 s après le premier (`minicarte.rs`, `CONFIRMATIONS_S`). Vérifié :
lancement neuf à 0 h 54, trois refaits dans le journal, mini-carte correcte (`essai-e10\r3-minicarte-0h54.png`).


### Étape 5, partie 2 : lueur de la ville (C-2026-12-19-E10, étape 2) — spec acceptée par Boss, code fait

**But** : halo orangé au-dessus des quartiers éclairés, vu de loin, sur l'horizon et le ciel (pas sur la rue).

- **Source des zones** : calculées depuis le **bâti de la carte** (`Carte::batiments`, déjà lu et validé par
  `mcf_carte`), pas depuis un nouveau fichier. Fonction pure `mcf_ambiance::lueur::zones_depuis_bati(points)` :
  entrée = (centre xz, altitude du sol, surface de plancher = aire de l'empreinte × niveaux) par bâtiment ; grille
  de 400 m ; une zone par case dont la surface de plancher dépasse un seuil ; force = surface de plancher bornée.
  Couvre toute la carte (32 km), y compris les quartiers dont les modèles ne sont pas chargés. Aucun travail pour Game.
- **Bornes (entrée non fiable, même si validée en amont)** : nombres non finis ignorés ; coordonnées à ± 20 km ;
  zones au plus 2 048 (les plus fortes gardées) ; rayon 200 à 800 m ; hauteur 150 à 400 m ; force dans [0, 1].
  Un fichier de réglage à la main (`lueur.json`) viendra seulement si Game le demande, avec lecture stricte sur le
  modèle de `zones::FichierZones::lire` (taille, champs inconnus refusés, bornes).
- **Pose** : l'éditeur (puis `mcf_monde` pour le jeu) appelle la fonction au chargement et à chaque révision du bâti ;
  une entité par zone : ellipsoïde aplati posé au sol, matériau non éclairé, **additif**, faces arrière (visible de
  l'intérieur), test de profondeur sans écriture. Fragment : longueur de corde du rayon de vue dans l'ellipsoïde ×
  densité qui décroît avec la hauteur, couleur 2 200 K (sodium), × `part_allumee` (même courbe que les fenêtres) ×
  obscurité. Effacée près de la caméra (distance < rayon) : jamais de brouillard orange dans la rue.
- **Coût visé** : moins de 0,1 ms GPU vue d'Alavak (quelques dizaines de zones à l'écran, fragments additifs
  simples) ; CPU : calcul de la grille seulement quand le bâti change. Mesure GPU par passe avant / après.
- **Menaces** : bâti énorme ou faux (NaN, coordonnées folles) → bornes ci-dessus ; trop de zones → plafond 2 048 ;
  aucun code ni chemin venant de la carte.
- **Étape 2b** (base des nuages éclairée par la ville, `mcf_meteo`) : seulement si la mesure de l'étape 2 est bonne.

**Code (2026-12-19)** : `mcf_ambiance::lueur` (calcul pur + rendu), `lueur.wesl`, `mcf_monde::rendu::lueur`
(`points_lueur`, `McfLueurPlugin` ajouté par `McfBatiPlugin` : le jeu l'a sans travail), `mcf_editor` `conception/lueur.rs`.

- **Retour de Boss** : (1) lueur aussi dans le jeu → `McfLueurPlugin` (zones refaites quand `MondeCharge` change,
  `OeilLueur` posé sur la caméra qui porte `OeilNature`) ; (2) borne de dessin → `zones_a_dessiner` : au plus
  256 zones par image, poids force × rayon / distance, choix refait quand la caméra bouge de 50 m.
- **Écarts avec la spec** : allumage = moitié éclairage public (plein dès la nuit tombée) + moitié fenêtres
  (`part_allumee` rapportée à son maximum de 21 h), et pas `part_allumee` seul : à 4 h les rues restent éclairées.
  De jour, aucune zone n'est montrée (coût nul). Caméra désignée par `OeilLueur` (pas « la caméra active » : le
  Plan de l'éditeur a un ordre plus grand). Éditeur : couche de la vue 3D seulement (`ReglagesLueur::couches`).
- **Rendu** : sphère unité (ico 3) mise à l'échelle (rayon, hauteur, rayon), force dans `MeshTag`, un seul
  matériau partagé (uniforme réécrit quand l'allumage bouge de 0,005). Fragment : corde du rayon de vue dans
  l'ellipsoïde, 8 échantillons d'une densité nulle au bord et au ras du sol ; effacée sous 0,75 × rayon de la
  caméra (pleine à 1,6 × rayon). Essai : `MCF_LUEUR=0` (avant), `MCF_LUEUR_ECLAT` (défaut 1,2).
- **Faces avant, pas arrière** (1er essai refusé) : une face arrière est cachée par le sol opaque mais pas par l'eau
  (qui n'écrit pas la profondeur) → bord dur de la lueur sur la ligne de côte. Faces avant : corde de l'entrée (le
  fragment) à la sortie, coupée au sol (y = 0 local) ; effacée sous 1 rayon (la caméra n'est jamais dedans).

**Essai à l'écran (2026-12-19, éditeur dev, RTX 3060 Ti, 21 h, jour 81)** : la carte n'a que 76 bâtiments, tous à
Alavak → **une seule zone** (entités maillées 17 698 → 17 699). Captures `I:\cargo-cibles\essai-e10\l*-*.png`,
planche `essai-e10\planche-e10-lueur.png`.

- Horizon (cible (−11 400, 8 000), 2,5 km, tangage 3°) : éclat 0,4 = voile à peine visible ; **1,2 = dôme orangé
  doux au-dessus de la ville, sur l'horizon et le bas du ciel, sans bord** → défaut 1,2.
- Vue d'Alavak (900 m, tangage 18°) à 1,2 : voile orangé sur la ville, plus visible sur l'eau sombre ; sa limite
  gauche suit un peu la côte (contraste eau sombre / sable), bien plus douce qu'au 1er essai. À juger par Boss.
- GPU, vue d'Alavak, 3 relevés :

  | 21 h | GPU total | `main_opaque_pass_3d` | `main_transparent_pass_3d` |
  |---|---|---|---|
  | avant (`MCF_LUEUR=0`) | 7,41 / 7,57 / 7,54 ms | 4,24 / 4,39 / 4,41 ms | 0,09 / 0,09 / 0,09 ms |
  | après (éclat 0,4) | 7,45 / 7,63 / 7,34 ms | 4,36 / 4,45 / 4,25 ms | 0,11 / 0,11 / 0,11 ms |
  | après (éclat 1,2) | 7,59 / 7,54 / 7,70 ms | 4,41 / 4,37 / 4,41 ms | 0,11 / 0,11 / 0,11 ms |

  Coût de la lueur : **+0,02 ms** sur la passe transparente (une zone, en partie à l'écran) ; total dans le bruit
  (± 0,2 ms). Objectif < 0,1 ms tenu pour cette vue. Non mesuré : ville dense (plusieurs dizaines de zones à
  l'écran ; la carte n'en a pas encore), jeu (`McfLueurPlugin` compilé, pas essayé à l'écran), build release.

**Retour de Boss (10 h 15) et correctifs (2026-12-19, `lueur.wesl` seulement)** : horizon, bornes, pose dans le jeu,
coût acceptés ; vue de haut refusée (voile posé sur le sol et l'eau, bord qui suit la côte).

- Centre de la zone : c'était déjà le barycentre du plancher (`zones_depuis_bati`, test). Le décalage vu d'en haut
  venait de la corde la plus longue au-dessus de la baie sombre.
- **Base au-dessus des toits** : densité nulle sous 60 m au-dessus du sol, pleine à 110 m ; la corde s'arrête à
  cette base. Le voile ne touche plus le sol ni l'eau : plus de bord sur la côte.
- **Direction du regard** : composante y du regard sous −0,22 → rien ; au-dessus de −0,03 → plein. Vu d'en haut, la
  lueur ne se pose plus sur le sol ; sur l'horizon et le ciel, elle reste.
- Essai à l'écran (même exe, 21 h) : planche `I:\cargo-cibles\essai-e10\planche-e10-lueur-r2.png`. Alavak 900 m :
  aucune tache ni bord. Horizon 2,5 km : dôme orangé au-dessus de la ville, plus petit et plus bas qu'avant (à
  juger : `-Eclat` sans build). Au sol à 60 m de la ville : ciel noir, pas de brouillard (effacement voulu ; la
  lueur vue de la rue viendra des nuages, étape 2b).
- GPU, vue d'Alavak, 3 relevés : total 6,63 / 6,59 / 6,57 ms ; `main_opaque_pass_3d` 3,76 / 3,75 / 3,77 ms ;
  `main_transparent_pass_3d` 0,11 / 0,08 / 0,08 ms (les fragments vers le bas sont rejetés tôt). Le total est plus
  bas que le matin (7,5 ms) : autre état du PC, pas un gain de la lueur.

### Étape 5, partie 2b : base des nuages éclairée par la ville (C-2026-12-19-E10, étape 2b) — spec, code fait

**But** : vue de la rue ou de loin, la base des nuages bas au-dessus de la ville prend une teinte orangée ; ciel
couvert = ville visible par son reflet sur les nuages. Avec les deux réglages du dôme demandés par Boss.

- **Qui** : `mcf_meteo` reste sans dépendance vers `mcf_ambiance`. Il expose la ressource publique
  `LueurVilleNuages` (au plus 8 zones : centre xz, rayon, force ; couleur × allumage). Le pont est dans
  `mcf_monde::rendu::lueur` (système public `relayer_lueur_nuages`, ajouté par `McfLueurPlugin` pour le jeu et par
  `LueurPlugin` pour l'éditeur) : il prend les 8 zones de plus grand poids autour de `OeilLueur`
  (`zones_a_dessiner`, même règle que le dôme) et l'allumage (nouvelle ressource `AllumageLueur` de
  `mcf_ambiance`, écrite par le système `allumer`). Refait quand la caméra bouge de 50 m ou quand zones /
  allumage changent.
- **Comment** : `ParamsNuages` reçoit `lueur_couleur` (luminance linéaire, cd/m²), `lueur_nb` et
  `lueur_zones[8]`. Dans `marcher_rayon`, à chaque échantillon dense, la lumière ambiante reçoit
  `couleur × Σ force × (1 − smoothstep(rayon, rayon + 2 km, distance horizontale))` (somme bornée à 1,5) ×
  atténuation d'altitude `1 / (1 + (y / 2 km)²)` × « vu du dessous » (plein à la base de la couche, 15 % au
  sommet). Le cube de ciel (reflets) passe par la même fonction : il l'a sans travail. Luminance pleine par
  défaut : 8 cd/m² (`ReglagesNuages::lueur_ville`, `MCF_LUEUR_NUAGES` pour l'essai), réglée à l'œil.
- **Réglages du dôme** : éclat 1,2 → 1,6 ; `HAUTEUR_M` (150, 400) → (250, 600) (toujours ≤ rayon max) ; au sol
  dans la ville, faces arrière dessinées aussi : corde de la caméra (ou de la base à 60 m) au fragment, × 0,35,
  teinte gris-orangé, seulement sous ≈ 20° au-dessus de l'horizon. L'effacement près de la caméra passe en
  coordonnées locales de l'ellipsoïde (continu entre dehors et dedans). Aucun brouillard dans la rue : la densité
  reste nulle sous 60 m.
- **Coût visé** : nuages + 0,1 ms au plus vue d'Alavak à 21 h (boucle de 8 zones seulement sur les échantillons
  denses, et seulement si `lueur_nb > 0` : de jour, coût nul). Dôme : faces arrière en plus, rejetées tôt
  dehors. Mesure GPU avant / après sur 3 relevés.
- **Menaces** : zones venues de la carte (non fiable) déjà bornées par `zones_depuis_bati` ; bornées encore dans
  le pont (nombres finis, rayon et force dans leurs bornes, 8 au plus : tableau fixe de l'uniforme, aucun indice
  venu des données). Variable d'essai bornée ([0, 50] cd/m²), valeur refusée ignorée.

**Code et essai (2026-12-19, éditeur dev, RTX 3060 Ti, 21 h, jour 81)** : planche
`I:\cargo-cibles\essai-e10\planche-e10-2b.png` (captures `essai-e10\m*-*.png`).

- **Nuages** : à 0,08 cd/m² (1re valeur de la spec), rien de visible avec l'exposition de nuit. À 10 cd/m², la
  base des nuages au-dessus de la ville, vue à 6 km, devient orangée et douce, sans bord. **Défaut : 8 cd/m²**
  (borne de la variable d'essai portée à [0, 50]).
- **Dôme** : éclat 1,6 et hauteur (250, 600) m : à 2,5 km, dôme plus haut et plus large qu'à la planche r2.
  Alavak 900 m : aucune tache sur le sol ni sur l'eau.
- **Rue vers le ciel** : 1er essai (corde depuis la caméra) = ciel noir (corde courte, au bord de l'ellipsoïde).
  Remplacé par une **bande simple sur les faces arrière** quand la caméra est dedans. Réglage 1 (0,35, nulle à
  25°, gris 0,4) = ciel brun jusqu'en haut de l'image, trop fort. **Réglage gardé : 0,2, pleine jusqu'à 6°, nulle à
  21°, gris 0,6** = faible lueur gris-orangé au-dessus des toits, ciel noir plus haut. Rien dans la rue.
- **GPU, vue d'Alavak (900 m, tangage 18°), nuageux, 3 relevés** :

  | 21 h, nuageux | GPU total | `nuages_marche` | `nuages_ciel` | `main_transparent_pass_3d` |
  |---|---|---|---|---|
  | avant (`MCF_LUEUR=0`, `MCF_LUEUR_NUAGES=0`) | 6,69 / 6,70 / 6,68 ms | 0,21 / 0,21 / 0,21 | 0,18 / 0,22 / 0,22 | 0,10 / 0,10 / 0,08 |
  | après (défauts) | 6,67 / 6,75 / 6,69 ms | 0,21 / 0,21 / 0,21 | 0,22 / 0,21 / 0,19 | 0,14 / 0,13 / 0,13 |

  Coût : nuages **dans le bruit** (0,00 ms) ; dôme **+0,03 à +0,04 ms** (faces arrière dessinées en plus) ;
  total dans le bruit. Objectif < 0,1 ms tenu. Non mesuré : ville dense (une seule zone sur la carte), jeu,
  build release. Les mesures « après » sont du réglage 1 de la bande (même coût : seules des constantes changent).

### Étape 5, partie 2c : un seul matériau pour la vitre et la météo (C-2026-12-19-E10, avant l'étape 3) — spec, code fait

**Problème** : une vitre a un seul matériau. Adoptée par `fenetres` (`MateriauVitre`, `PreUpdate`), elle n'a plus la
météo : pas de mouillé, pas de ruissellement, pas de givre. Prise d'abord par la météo, elle reste éteinte la nuit.
Sous la pluie de l'étape 3, les vitres de la rue restent donc sèches.

- **Qui** : le calcul de la fenêtre allumée (tirages, couleur, profondeur) passe dans le shader météo, comme une
  partie de plus de `MateriauMeteo`. Fichier `mcf_meteo/src/vitres_allumees.wesl` (bibliothèque chargée par
  `McfMateriauMeteoPlugin`), appelé par `materiau_meteo.wesl` après le givre. `UniformesSurface` reçoit
  `vitre: Vec4` (part allumée, jour, luminance, 1 si vitre). `mcf_meteo` reste sans dépendance vers `mcf_ambiance`.
- **Côté `mcf_ambiance::fenetres`** : îlots (`UV_1`), contrat de nommage, `part_allumee`, profil horaire : sans
  changement. L'adoption crée un `MateriauMeteo` (`mcf_meteo::materiau_objet`, porosité 0, givre reçu) avec
  `vitre.w = 1`. Elle prend une vitre au `StandardMaterial` **ou** déjà au `MateriauMeteo` (ordre des systèmes
  sans importance). `allumer_fenetres` écrit seulement `vitre` dans ces matériaux. `MateriauVitre`,
  `ExtensionVitre`, `fenetres.wesl` sont retirés (aucun usage dans le jeu : `git grep origin/main`).
  `mcf_ambiance` (feature `rendu`) dépend de `mcf_meteo` (feature `rendu`). Sans `McfMateriauMeteoPlugin` :
  aucune vitre adoptée, un avertissement.
- **Rendu d'une vitre** : mouillé (rugosité plus basse : reflets des lampes sur la vitre), ruissellement sur les
  faces verticales, givre en fleurs. Puis la lumière de la fenêtre (émissif ajouté, alpha 0,9 au moins) : une
  fenêtre allumée reste lisible sous la pluie et le givre. `UV_1` = îlots ; la carte d'eau locale ne le lit que si
  `eau_locale = 1` (jamais sur une vitre).
- **Coût visé** : vitres au plus + 0,05 ms vue d'Alavak à 21 h (le shader météo est plus lourd que le shader vitre,
  mais les vitres sont peu de pixels). Autres matériaux : une branche uniforme de plus (`vitre.w`), coût nul. Mesure
  GPU avant / après sur 3 relevés, `MCF_FENETRES=0` pour « avant ».
- **Menaces** : rien de nouveau venu des données (nom de matériau et maillage déjà traités par `fenetres`) ; tirages
  identiques au shader retiré (même code, test de parité Rust conservé).
- **Critère de fin** : vue de rue (−11 285, 8 313) à 21 h sous la pluie : vitres allumées ET mouillées ; même vue
  `-Meteo nuageux` (bande refaite, demande de Boss) ; 3 relevés GPU ; tests `mcf_ambiance`, `mcf_meteo` et clippy verts.

**Code et essai (2026-12-19, éditeur dev, RTX 3060 Ti, 21 h, jour 81)** : planche
`I:\cargo-cibles\essai-e10\planche-e10-2c.png` (captures `essai-e10\v-*.png`).

- Le shader météo compile avec la partie vitre ; les fenêtres s'allument comme avant (même tirage, mêmes tons).
- **Pluie, 30 m d'une façade** : gouttes visibles, fenêtres allumées, vitres du rez-de-chaussée avec reflets. Le
  mouillé d'une vitre ne se juge pas bien à l'œil de nuit (vitre déjà lisse) : non prouvé par l'image, seulement
  par le code (la vitre passe par le même shader que les murs mouillés).
- **Rue, nuageux** (vue demandée par Boss) : même rendu que la capture m3 du matin, bande refaite comprise.
- **Écart vu, pas de cette étape** : sous la pluie, des étoiles restent visibles dans le ciel de nuit. À voir avec
  la couverture des nuages de nuit (`mcf_meteo`), pas avec la vitre.
- **GPU, vue d'Alavak (cible (−11 285, 8 313), 900 m, tangage 18°), nuageux, même exe, 3 relevés** :

  | 21 h, nuageux | GPU total | `main_opaque_pass_3d` | `main_transparent_pass_3d` |
  |---|---|---|---|
  | avant (`MCF_FENETRES=0` : vitres en matériau météo, éteintes) | 7,10 / 7,23 / 7,14 ms | 4,18 / 4,22 / 4,17 | 0,14 / 0,13 / 0,14 |
  | après (vitres météo allumées) | 7,09 / 7,24 / 7,13 ms | 4,20 / 4,27 / 4,23 | 0,13 / 0,13 / 0,14 |

  Coût de la lumière des vitres : **+0,03 à +0,05 ms** sur la passe opaque, total dans le bruit. Objectif ≤ 0,05 ms
  tenu. Non mesuré : écart avec l'ancien `MateriauVitre` (exe retiré ; le relevé 2b, 6,7 ms, est d'un autre état
  du PC et de la scène : 4,1 M triangles ici), ville dense, jeu, build release.
- Tests (lib) : `mcf_ambiance` et `mcf_meteo`, 148 + 16 verts ; clippy `-p mcf_ambiance -p mcf_meteo --all-targets` vert ;
  `cargo check -p mcf_ambiance --no-default-features` vert (serveur sans rendu) ; éditeur dev compilé.

### Étape 5, partie 2d : les nuages masquent les étoiles et la lune (C-2026-12-19-E10, décision de Boss 12 h 05) — spec

**Problème** : sous la pluie, la nuit, des étoiles restent visibles. Cause (lue dans le code) : la passe transparente
trie par distance croissante. La composition des nuages (`mcf_meteo::nuages::mettre_en_file`) a la distance −∞
(`AlwaysOnTop`), le ciel étoilé −1e9 (`depth_bias`). Les nuages passent donc d'abord, puis les étoiles s'ajoutent
par-dessus : rien ne les masque. Le disque de la lune (`SunDisk` du ciel de Bevy) est dessiné avant la passe
transparente : la transmittance des nuages le masque déjà, pixel par pixel.

**Règle (Boss)** : la couverture masque les étoiles en proportion. Pluie ou ciel couvert : aucune étoile. Nuages
épars : étoiles dans les trous seulement. Même règle pour la lune.

- **Masque pixel par pixel** : la composition des nuages passe à la distance −1e8 (`Sorted`, centre = position de la
  caméra, biais −1e8). Ordre : ciel étoilé (−1e9), nuages (−1e8), puis tout le reste (au plus quelques dizaines de
  km). La composition fait `nuages + transmittance × image` : les étoiles déjà dessinées sont masquées là où le
  nuage est épais, visibles dans les trous.
- **Voile global** (ciel couvert sans trou, au loin les nuages deviennent transparents) : fonction pure
  `etoiles::ciel_degage(couverture, precipitations)` = (1 − lisse(0,5 ; 0,85 ; couverture)) × (1 − lisse(0 ; 0,1 ;
  précipitations)). Clair (0,25) = 1 ; nuageux (0,6) ≈ 0,8 ; pluie, neige (0,85, précipitations) = 0. Elle multiplie
  la visibilité des étoiles (`MeshTag`) et l'intensité du disque des `LuneDuCycle` qui portent un `SunDisk`
  (`DISQUE_LUNE.intensity × ciel_degage`). Lue dans `mcf_meteo::EtatMeteo` (absente : 1, rien ne change).
- **Hors champ** : l'éclairement de la lune sur le sol (déjà réduit par la météo ailleurs) ; le halo du soleil.
- **Coût visé** : nul (un tri différent, une multiplication par image).
- **Menaces** : rien de nouveau (couverture et précipitations déjà bornées dans `EtatMeteo::borner`, NaN traité).
- **Critère de fin** : vue de rue (−11 285, 8 313), 120 m, tangage 3°, puis vers le ciel, à 21 h : pluie = aucune
  étoile ; nuageux = étoiles dans les trous seulement ; clair = ciel étoilé comme avant. Tests `mcf_ambiance`,
  `mcf_meteo` et clippy verts.

**Résultats (19/12, 14 h 30)** — exe dev de `3eae55780` (compilé à 11 h 55, sans build pour l'essai), jour 81,
21 h, vue (−11 285, 8 313), 120 m, tangage 3°, lacet 34,4° (même cadre que `m3-rue-vers-ciel.png` : le haut de
l'image est le ciel). Planche : `I:\cargo-cibles\essai-e10\planche-e10-2d.png` (captures `essai-e10\d1..d3-*.png`).

| 21 h | À l'œil | Étoiles comptées (ciel à gauche, 438 × 168 px, maximum local > 120) | Pixel le plus clair du ciel |
|---|---|---|---|
| pluie | aucune étoile, ciel brun-noir uniforme | 0 | 56 (le fond) |
| nuageux | quelques étoiles faibles, dans les trous seulement ; nuages visibles | 5 | 312 |
| clair | ciel étoilé comme avant | 14 | 312 |

- Avant la correction (`m3-rue-vers-ciel.png`, nuageux) : étoiles nettes à travers les nuages. Le compte de m3
  (702) n'est pas comparable : son fond brun est plus clair et passe le seuil.
- Lune : hors du cadre dans cette vue, pas vérifiée à l'image (seulement par les tests de `ciel_degage`).
- **Critère de fin atteint** (pluie = aucune étoile ; nuageux = trous ; clair = comme avant ; tests et clippy verts
  au commit `3eae55780`).
