# Origine de rendu — spec du chantier (C-2026-12-16-R5)

Statut : **validée par Boss le 2026-12-16** (option (b), grille de 512 m, recentrage à 768 m, ordre des étapes).
Écrite par la session Renfort le 2026-12-16, par lecture du code et simulation `f32`. **Rien n'est compilé ni mesuré
à l'écran.** Les inventaires « fichier:ligne » viennent d'une lecture large (moteur `7fea27b56`, jeu `93914ffc`).
Ceux de l'étape 1 (terrain, bâti en blocs, tunnels) ont été relus ligne à ligne le 2026-12-16 (moteur `7dedb6ae8`,
consigne C-2026-12-16-R6) : voir le § 7.1. Les autres restent à confirmer au début de leur étape.

Chemins : moteur = relatifs à `mcf/crates/` ; Bevy = relatifs à la racine du dépôt (`crates/…`) ; jeu = relatifs au
dépôt `MCF-Remember-this-life`.

## 1. Problème

La carte du jeu fait 32 × 32 km, **centrée sur l'origine du monde** (`mcf_carte/src/manifeste.rs:44,110` ; jeu
`docs/20_ILE_NORD_EST_PLAN.md:20`). Les coordonnées vont de −16 000 à +16 000 m. Une origine fixe unique ne peut
donc rien améliorer : la carte est déjà centrée.

Pas d'un `f32` selon la distance à l'origine (par axe) :

| Coordonnée (m) | Pas du `f32` |
|---|---|
| 1 024 à 2 048 | 0,12 mm |
| 2 048 à 4 096 | 0,24 mm |
| 4 096 à 8 192 | 0,49 mm |
| 8 192 à 16 384 | 0,98 mm |

Défauts trouvés par les consignes R3 et R4 (simulation `f32`, caméra à (−11 110, 8 349), écran 1602 × 899) :

| N° | Défaut | Chiffre | État |
|---|---|---|---|
| 1 | Projection des sommets par `clip_from_world` | saut de 0,45 px (moyen) à 3 m, 1,37 px à 1 m, par image en rotation | proposition `[bevy-patch]` 7dcbb945e |
| 2 | Pluie, particules | largeur des gouttes fausse de 10 à 20 % | commits b096c78a6, a925e4595 |
| 3 | Direction des rayons des nuages | 6 px, nuages en pavés | commit e828d03ae |
| 4a | Dérivées d'une position monde dans les shaders du sol | ± 35 % à 3 m (± 0,4 niveau de mip) | ouvert |
| 4b | UV en mètres absolus (terrain, toits) | pas de 0,67 texel (texture 2k tous les 3 m) | ouvert |
| 4c | Os des personnages en coordonnées monde | ≈ 1 mm par sommet, soit 0,35 px à 3 m (estimé) | ouvert |
| 4d | Lecture des ombres (`cascade.clip_from_world × position`) | 1 à 3 mm dans le repère de la lumière | ouvert |
| 5 | Motifs fins en coordonnées monde (asphalte, ronds de pluie, givre) | paliers de 1 mm, fixes | ouvert |

Référence utile : à 1 km de l'origine, le défaut n° 1 vaut 0,04 px à 3 m (0,13 px à 1 m). Garder les coordonnées
de rendu sous ≈ 1 km divise donc toutes ces erreurs par 8 à 16.

## 2. État actuel : où les positions passent de `f64` à `f32`

### 2.1 Données et moteur

| Sous-système | Type des positions | Passage en `f32` | Origine locale déjà là |
|---|---|---|---|
| Carte (`mcf_carte`, `mcf_geo`) | `P2 = [f64; 2]` en mètres (`mcf_geo/src/lib.rs:21`), JSON en `f64`. Hauteurs : grille `f32` (`relief.rs:14-25`) | aucun (lecture) | `Relief.origine` (coin) |
| Ancien format (`mcf_map`) | `MapTransform.origin: [f64; 3]` (`model.rs:11`) | `mcf_core/src/coords.rs:11` | non |
| Terrain (`mcf_monde`) | sommets `f32` absolus (**avant l'étape 1**, relu) | `rendu/maillage.rs:275` (positions), `:282, :369` (UV = mètres absolus) ; plans des voûtes des tunnels : `rendu/tunnel.rs:13-15` | `recentrer` (`maillage.rs:192-208`, appelée en `rendu/terrain.rs:253, 381`) **après** l'arrondi : le millimètre est déjà perdu, et les UV restent absolues |
| Bâti en blocs | sommets `f32` absolus (**avant l'étape 1**, relu) | `rendu/bati.rs:204` (coins des murs), `:671` (toit), `:679-680` (UV du toit) ; `mcf_monde/src/fondations.rs:154, 419, 816` (fondations : fichier hors de `rendu/`), UV `:156, 421, 818`, UV à plat `uv_sol` `:1017, 1255, 1437` | `recentrer` (`bati.rs:879, 895`), même défaut. Aussi dans l'éditeur : `mcf_editor/src/conception/scene.rs:532, 560`, `references.rs:171` |
| Bâti et décor modélisés | sommets locaux glTF, `Transform` absolu | `bati.rs:109, 122-125` | le modèle lui-même |
| Végétation proche | `Instance.x_cm / z_cm: i32` (centimètres, `mcf_vegetation/src/generation.rs:40-62`) | `nature.rs:582` | non |
| Végétation en lots | matrices `f32` absolues par instance (`instances.rs:215-243`) | `nature.rs:1144` | non (le `Transform` du lot ne sert qu'à la visibilité) |
| Routes et peinture | segments rendus relatifs à la tuile en `f64` (`revetement.rs:111-114`) | coin de tuile en uniforme `f32` absolu (`revetement.rs:126-133, 486-495`) | oui pour les segments |
| Collisions du monde | triangles `[[f64; 3]; 3]`, cases de 16 m (`collisions.rs:155-163, 37`), requêtes `f64` (`monde.rs:664, 683`) | aucun | sans objet |
| Flux (streaming) | index en `f64` (`flux.rs:17, 23`) ; œil lu comme coordonnée absolue (`terrain.rs:81, 323-347`, `bati.rs:935-945`, `nature.rs:1729-1777`) | lecture d'un `Transform` | non |
| Véhicules, navires, avions | `Vec3` `f32` absolu (`mcf_vehicule/src/physique.rs:210, 252`, `mcf_navire/src/physique.rs:329, 347`, `mcf_vol/src/corps.rs:13`) | pont sol : `mcf_monde/src/vehicule.rs:45-61` | non |
| Réseau moteur (`mcf_network`) | `PositionReseau(Vec3)` quantifiée en `i32` centimètres (`quantification.rs:17-30`) ; grille de pertinence `f32` (`pertinence.rs:145-153`) | à la source | non |
| Scènes (`mcf_scene`) | `Entite.position: [f32; 3]` (`format.rs:210`), relatif au nœud | — | le nœud |
| Météo | caméra `f32` absolue (`mcf_meteo/src/lib.rs:114-119`) pour les grilles : abris (`abris.rs:48-50`), rivage (`rivage.rs:319`), sillages (`sillages.rs:78`), ombre des nuages (`ombre_nuages.rs:127-135`), océan (`ocean.rs:358, 476-480`) | uniformes et textures | grilles calées sur la caméra |
| Particules (CPU) | `Vec3` `f32` absolu intégré à chaque image (`mcf_ambiance/src/particules.rs:318`, `mcf_meteo/src/embruns.rs:191`) | — | non |
| Éditeur (`mcf_editor`) | carte `f64`, caméra `f32` (`conception/camera.rs:42, 57`) | ≈ 290 `as f32` dans 36 fichiers (`outils.rs` 58, `fonds_marins.rs` 15, `distant.rs` 13…) | `rayon_precis` (`outils.rs:124-139`) déjà relatif à la caméra |
| Bevy | `Transform` / `GlobalTransform` `f32` ; os : `joint_transform.affine() * inverse_bindpose` absolu (`crates/bevy_pbr/src/render/skin.rs:410`) ; ombres : `crates/bevy_pbr/src/render/shadows.wesl:157` | partout | non |

Shaders qui utilisent une position monde absolue comme clé : `mcf_meteo/src/materiau_meteo.wesl` (≈ 35 expressions,
dont `:229, :239-246, :271-340, :373, :473, :554-555`), `routes_peintes.wesl:16-40`, `ocean.wesl:128, 353-355,
404-408, 515-517, 640`, `nuages_marche.wesl:64`, `nuages_ombre.wesl:35`, `precipitations.wesl:43, 95`,
`eclaboussures_calcul.wesl:44, 117`, `mcf_monde/src/rendu/instances.wesl:104-134`, `mcf_editor/…/plan_peint.wesl:37-46`,
`mcf_vehicule/src/surface.wesl:69-71`.

Aucun mécanisme d'origine décalée n'existe (ni `big_space`, ni équivalent). Deux docs en parlent déjà sans décider :
`docs/rendu-lod-objets.md:21` et `docs/pistes-sig-qgis.md:118`.

### 2.2 Jeu (Remember This Life)

| Sujet | Constat |
|---|---|
| Serveur | Autoritaire. Le client envoie ses entrées (`noyau/src/protocole.rs:261`) ; le serveur fait tourner le même marcheur que le client (`serveur/src/reseau.rs:1041`). |
| Simulation | `EtatMarche` (`noyau/src/marche.rs:165`) : `pieds`, `vitesse`, `apparition` en `Vec3` `f32` **absolu**. Collision maison `MondeCollision` en `f32` (`noyau/src/collision.rs`). Ni avian ni rapier. Véhicules : `mcf_vehicule`, écrits dans un `Transform` côté serveur aussi (`serveur/src/voitures.rs:129`). |
| Protocole | `f32` absolu, sans quantification (postcard) : `EtatPublic.position` (`:367`), `Correction.pieds` (`:440`), `PoseVehicule.origine` (`:528`), `TirVisible` (`:408`). |
| Persistance | Aucune position de joueur ni de véhicule en base. Seule exception : `retour_hopital_x / z` en `double precision` (migration `20261212001000_g3_admin_audit_retour.sql:21-27`). Données : `donnees/economie.json` en `f64`. |
| Apparition | `APPARITION_1 = [-11_110.0, 8_349.3, 180.0]` en `f64` (`noyau/src/terrain.rs:52`), convertie en `f32` (`:530-535`). |
| Écrit un `Transform` depuis la simulation | `modules/reseau/src/lib.rs:921, 1326, 1358`, `modules/personnage/src/lib.rs:480`, `modules/vehicule/src/client.rs:908`, `modules/camera/src/lib.rs:479-581`. |
| Lit un `Transform` comme position monde | GPS et quartier (`modules/hud/src/lib.rs:437-475`, `modules/player/src/lib.rs:686`), mini-carte (`modules/player/src/carte.rs:337`), interactions (`modules/interaction/src/lib.rs:99`, `modules/commerce/src/lib.rs:1059`), armes (`modules/arme/src/lib.rs:184-210, 405-431`), pas (`modules/personnage/src/pas.rs:222-267`), œil du terrain et de la nature (`modules/terrain/src/lib.rs:380-399`, `modules/nature/src/lib.rs:258`), vendeurs (`modules/vendeur/src/lib.rs:210, 241`). |
| Collision du client | Construite à partir du `GlobalTransform` des maillages (`modules/collision/src/lib.rs:71, 173, 198`, `modules/sol/src/lib.rs:241`). |

Conséquence importante : le client **prédit** avec le même marcheur que le serveur. La simulation doit donc rester
dans les mêmes coordonnées des deux côtés, bit pour bit. L'origine de rendu ne doit jamais entrer dans la simulation.

## 3. Vocabulaire commun aux options

- **Position monde** : la vraie position sur la carte, en mètres. Source de vérité. Carte, serveur, protocole, base,
  appli compagnon ne connaissent qu'elle.
- **Origine de rendu** : un point `f64` de la carte, propre à un client, jamais transmis ni sauvegardé.
- **Position de rendu** : position monde − origine de rendu, en `f32`. C'est la valeur de `Transform.translation`.

## 4. Options

### (a) Origine fixe par zone

Le monde est coupé en zones (par exemple 4 × 4 km). L'origine est le centre de la zone du joueur. Elle change au
passage d'une frontière, avec un rechargement de la zone.

- Ce qui change : la même chose que (b) pour les conversions (étapes 1 à 3 du § 7), sans le recentrage en mouvement.
- Coût : la plus grande partie de (b), puisque toutes les conversions sont à faire (estimation, non mesurée).
- Risques : transition visible à chaque frontière (à 100 km/h, une frontière toutes les 2 min 30). Sur une île
  ouverte parcourue en voiture, c'est un défaut visible. Les objets vus de l'autre côté de la frontière gardent la
  précision actuelle.
- Verdict : **rejetée comme cible**. Elle sert d'étape : « origine fixe choisie au lancement » (étape 2) valide toutes
  les conversions avant le recentrage.

### (b) Origine flottante

L'origine suit la caméra par crans, sans rechargement.

- Grille : multiples de **512 m** en X et Z (2 tuiles de 256 m ; exact en `f32` et en `i32`). `origine.y = 0`
  toujours : les altitudes vont de −20 à 2 500 m (pas ≤ 0,24 mm), et le niveau de la mer et les seuils d'altitude des
  shaders restent inchangés.
- Recentrage : quand l'œil est à plus de 768 m de l'origine sur un axe, l'origine va au multiple de 512 m le plus
  proche de l'œil. Après un recentrage, l'œil est à 256 m au plus : il faut 512 m de trajet avant le suivant (10 s à
  180 km/h). Les coordonnées de rendu des objets proches restent sous 1 024 m : pas ≤ 0,12 mm.
- Ce qui change :
  1. Une ressource `OrigineRendu` (moteur) et deux fonctions : `vers_rendu(DVec3) -> Vec3`,
     `vers_monde(Vec3) -> DVec3`. Un message `OrigineRenduChangee { ancienne, nouvelle }`.
  2. Un composant `PositionMonde(DVec3)` pour toute entité racine ancrée dans le monde. **Un seul système** du moteur
     écrit `Transform.translation = vers_rendu(position)` (avant `TransformSystems::Propagate`), quand la position ou
     l'origine change. Le recentrage n'est donc pas un « décalage de tout » : c'est le même système qui recalcule.
     Il est idempotent.
  3. La simulation (marcheur, véhicules, `MondeCollision`) reste en coordonnées monde, comme aujourd'hui. Elle écrit
     `PositionMonde`, plus `Transform`. Le serveur n'a pas d'origine de rendu (origine nulle : `vers_rendu` est
     l'identité).
  4. Plus personne ne lit `Transform` / `GlobalTransform` comme une position monde : `vers_monde` obligatoire (liste
     du § 2).
  5. Maillages construits en `f64` relativement à une origine de morceau **exacte en `f32`**, puis convertis. Sans
     cela, deux morceaux voisins s'écartent d'un pas à leur bord commun. Fait à l'étape 1 : l'origine est le centre
     de la boîte du morceau, arrondi à la valeur `f32` la plus proche (`RepereMaillage::autour`) ; sur la grille du
     jeu, c'est un multiple de 2 m.
  6. Ce qui garde un état `f32` en coordonnées de rendu réagit au message : particules CPU, matrice précédente de la
     reprojection des nuages (`mcf_meteo/src/nuages.rs`, à composer avec la translation), cartes calées sur la caméra
     (sillages, abris, rivage, ombre des nuages).
  7. Shaders : règle du § 5.
- Coût : le plus élevé en nombre de fichiers. Moteur : ≈ 100 conversions dans `mcf_monde`, ≈ 15 lectures dans
  `mcf_meteo`, ≈ 12 shaders. Jeu : ≈ 25 endroits (§ 2.2). Éditeur : ≈ 290 conversions, traitées à part (étape 6).
  Aucun patch de Bevy.
- Risques :
  - *Endroit oublié* : un objet apparaît à des kilomètres. Le défaut est bruyant, donc facile à détecter par test
    (invariant « aucune racine ancrée au-delà de 2 048 m de rendu »).
  - *Saut au recentrage* : motifs des shaders, nuages, ombres (les cascades de Bevy se recalent : léger glissement
    d'une image), historiques temporels. Couvert par le § 5 et par le critère de l'étape 5.
  - *Pic de temps au recentrage* : tous les `Transform` ancrés changent dans la même image, Bevy les ré-extrait
    tous. À mesurer (critère : pas d'image au-delà de 2 fois la durée médiane).
  - *Prédiction du client* : nulle si la simulation ne voit jamais l'origine (test de déterminisme, § 6).
  - *Collision du client* : `modules/collision` et `modules/sol` lisent le `GlobalTransform` des maillages. Ils doivent
    partir de `PositionMonde`, sinon la collision du client diffère de celle du serveur.
- Tests : § 6.

### (c) Rendu relatif à la caméra seulement (patch de Bevy élargi)

`Transform` reste la position monde. Le rendu soustrait la caméra à l'extraction.

- Ce qui change : dans Bevy, toutes les données envoyées au GPU passent en repère caméra : matrices des maillages
  (`crates/bevy_pbr/src/render/mesh.rs`), vues, lumières et grappes, cascades et vues d'ombre, sondes, décalques,
  volumes de brume, atmosphère (`world_to_atmosphere`), os (`skin.rs:410`). Tous les shaders qui lisent
  `world_position` reçoivent une position relative. Les pipelines du moteur (`instances.rs`, océan, météo) suivent.
- Coût : aucun changement dans le jeu, le réseau, la collision ni l'éditeur. C'est son grand avantage. En échange :
  un patch large et permanent du fork de Bevy, à refaire à chaque montée de version.
- Ce que (c) ne corrige pas : un `Transform` à 14 km garde un pas de 1 mm (objets qui bougent : mouvement par
  crans) ; les UV absolus (4b) ; les motifs (5), qui deviennent pires si on ajoute la caméra en `f32` à chaque image
  (le décalage change à chaque image au lieu d'un cran tous les 512 m).
- Risques : régressions discrètes dans le rendu de Bevy (ombres, grappes de lumières, brume), difficiles à tester sans
  écran ; dette de fusion avec l'amont.
- Verdict : **non retenue comme cible**. Sa forme minimale (la seule fonction `position_world_to_clip`, 6 lignes)
  est l'étape 0.

### Comparaison

| Critère | (a) zones | (b) flottante | (c) caméra |
|---|---|---|---|
| Défaut 1 (sommets) | corrigé | corrigé | corrigé |
| 4a dérivées, 4d ombres, 4c os | corrigés | corrigés | corrigés si le patch couvre tout |
| 4b UV absolus | corrigé | corrigé | non |
| 5 motifs fins | corrigé avec le § 5 | corrigé avec le § 5 | non |
| Simulation et gameplay plus précis | non (hors périmètre) | non (hors périmètre) | non |
| Code du jeu à changer | oui | oui | non |
| Patch de Bevy | aucun | aucun | large, permanent |
| Défaut visible ajouté | transition aux frontières | aucun si le § 5 est respecté | aucun |
| Un oubli se voit | tout de suite | tout de suite | parfois jamais |

## 5. Règle pour les shaders (options a et b)

Un shader ne reçoit **jamais** l'origine en `f32` pour l'ajouter à une position : la somme retombe à 14 km et reperd
le millimètre. Trois cas :

1. **Dérivées, distances, directions** (4a) : utiliser la position de rendu telle quelle. La dérivée d'une position
   de rendu est exacte. Aucun paramètre à ajouter.
2. **Motif à cellules** (`floor(p * k)` puis hachage : bruits, grain, ronds de pluie, givre) : le shader reçoit
   l'origine en **cellules entières** (`i32`). Condition : `512 × k` entier, donc `k` multiple de 1/512 m⁻¹. Les
   fréquences actuelles qui ne le sont pas (0,15 ; 0,43 ; 0,27…) sont arrondies au multiple voisin (écart < 0,7 %
   pour k ≥ 0,15, jusqu'à quelques % pour les plus basses, k ≈ 0,02). Un motif **tourné** (grain de l'asphalte,
   `materiau_meteo.wesl:230`) n'a pas d'origine entière : il suit le cas 3, avec la cellule entière et la fraction
   de l'origine tournée calculées en `f64`.
3. **Texture répétée et phase** (`p * k` vers un UV, cascades de l'océan, carte météo des nuages) : le CPU calcule en
   `f64` `fract(origine × k)` par couche et l'envoie en uniforme. Il change seulement au recentrage.

Avec cette règle, un motif est identique avant et après un recentrage, au bit près pour le cas 2, à l'arrondi de
l'uniforme près pour le cas 3.

## 6. Tests

| Test | Ce qu'il prouve | Étape |
|---|---|---|
| Unitaire `f32` / `f64` (modèle : `mcf_meteo/tests/loin_origine.rs`) | aller-retour `vers_rendu` / `vers_monde` exact au pas près, aux 4 coins de la carte | 1 |
| Maillage local = maillage d'avant près de l'origine du monde : X, Z et UV au bit près une fois l'origine rendue, mêmes triangles, normales, couleurs, tangentes (`maillage_local_identique_au_maillage_du_monde`) | l'étape 1 ne déplace rien : loin de l'origine, un sommet bouge de 0,5 mm au plus (c'est le correctif) | 1 |
| À 14 km : sommets et UV locaux à moins de 0,02 mm du vrai point, contre plus de 0,2 mm en coordonnées monde (`precision_des_sommets_et_des_textures_a_14_km`) | 4b corrigé pour le terrain | 1 |
| Bord commun de deux morceaux voisins, deux origines : X et Z égaux au bit près après le replacement en `f32`, hauteur à 0,02 mm (`bord_commun_de_deux_morceaux_sans_fissure_a_14_km`) | pas de fissure | 1 |
| Invariant : aucune racine avec `PositionMonde` à plus de 2 048 m de rendu ; aucune racine de maillage sans `PositionMonde` | pas d'endroit oublié | 2, 4 |
| Déterminisme : mêmes entrées, même `EtatMarche` bit pour bit avec origine nulle et origine (−11 264, 8 192) | la prédiction du client ne change pas | 2 |
| Deux captures au même endroit avec deux origines différentes : écart moyen < 1 / 255 | motifs et textures ancrés au monde (§ 5) | 3 |
| Mesure de R4 (`demo_ocean`, `MCF_ORIGINE`) : saut d'un point à 3 m en rotation | précision réellement gagnée | 0, 2 |
| Trajet sans écran de 5 km : position monde de 100 entités suivies continue à 0,5 mm près à chaque recentrage ; durée de l'image du recentrage | recentrage juste et sans pic | 4 |

## 7. Recommandation et étapes

**Recommandation : (b) origine flottante**, avec `PositionMonde` comme source de vérité, précédée du correctif minimal
de (c). Raisons : elle corrige tous les défauts à la racine, elle ne demande aucun patch permanent de Bevy, et un
oubli se voit tout de suite. Son coût est dans le code du jeu et du moteur, que l'équipe maîtrise.

Chaque étape est livrable seule. La colonne de droite dit ce qui reste visible des défauts du § 1.

| Étape | Contenu | Critère de fin mesurable | Reste visible après |
|---|---|---|---|
| 0 | `[bevy-patch]` minimal `position_world_to_clip` (7dcbb945e) + commits R3 et R4 | mesure de R4 : saut à 3 m < 0,05 px à (−11 110, 8 349) ; pas de trou de profondeur entre prepass et passe principale | 4a, 4b, 4c, 4d, 5 |
| 1 | Vocabulaire, origine toujours nulle. `OrigineRendu`, `PositionMonde`, système unique d'écriture. `mcf_monde` : maillages et UV relatifs à une origine de morceau exacte, calculés en `f64`. Aucune lecture directe d'un `Transform` comme position monde dans `mcf_monde`, `mcf_meteo`, `mcf_ambiance`. **État : § 7.1** | tests de l'étape 1 du § 6 ; garde par test sur les `as f32` de coordonnées de carte dans les fichiers listés au § 2.1 | 4a, 4c, 4d, 5. **4b corrigé** pour les UV de maillage |
| 2 | Origine fixe non nulle, derrière un réglage de lancement (inactif par défaut). Le jeu passe par `PositionMonde` : écritures et lectures du § 2.2, collision du client | le jeu tourne avec l'origine (−11 264, 8 192) ; invariant et déterminisme du § 6 ; saut à 3 m < 0,05 px **sans** le patch de l'étape 0 | près de l'origine choisie : 5 seulement. Ailleurs : comme avant (réglage inactif par défaut) |
| 3 | Shaders : règle du § 5 (sol, routes, océan, nuages, pluie, lots de végétation) | deux captures, deux origines : écart moyen < 1 / 255 | près de l'origine choisie : rien de mesurable |
| 4 | Recentrage en mouvement (grille de 512 m, seuil de 768 m). Réactions au message : particules, nuages, cartes météo | trajet de 5 km du § 6 ; aucune image au-delà de 2 fois la durée médiane ; capture juste avant et juste après un recentrage, même pose : écart moyen < 1 / 255 | rien de mesurable sur toute la carte |
| 5 | Activation par défaut dans le jeu, retrait du réglage | une session de jeu d'Aroun sans défaut signalé ; mesure de R4 à 4 endroits de la carte | — |
| 6 | Éditeur (≈ 290 conversions) : même mécanisme, ou origine fixe choisie à l'ouverture de la vue | édition à (15 900, 15 900) : saut à 3 m < 0,05 px ; aller-retour d'un clic au millimètre | — |

Ordre imposé : 3 avant 4 (sinon les motifs du sol sautent à chaque recentrage). L'étape 0 est indépendante et reste
utile jusqu'à l'étape 5 ; elle peut être retirée ensuite.

Ce que les étapes ne changent pas : la simulation reste en `f32` absolu (pas de 1 mm à 14 km pour le marcheur et les
véhicules). L'effet à l'écran est sous 0,2 px à 3 m. Passer la simulation en `f64` est un autre chantier, à ouvrir
seulement si une mesure le demande.

### 7.1 État de l'étape 1 (C-2026-12-16-R6, branche `renfort/origine-etape-1`)

**Non compilé, non lancé** (consigne : pas de cargo). Les seuils des tests viennent d'une simulation `f32` hors dépôt.

Fait :

| Sujet | Où | Détail |
|---|---|---|
| Vocabulaire | `mcf_core/src/origine.rs` | `OrigineRendu` (grille de 512 m, `y = 0`, champ privé), `PositionMonde(DVec3)`, `vers_rendu`, `vers_monde`, `proche_de`, `McfOriginePlugin` (ressource nulle + système unique `ecrire_transforms`, `PostUpdate`, avant la propagation). **Aucune application n'ajoute encore le greffon** |
| Repère local | `mcf_monde/src/rendu/maillage.rs` | `RepereMaillage` (origine exacte en `f32`, origine des UV multiple de `PERIODE_UV_M` = 60 m), `maillage_morceau_3d_local` |
| Terrain grossier et fin | `rendu/terrain.rs` (2 appels) | sommets et UV en `f64` relatifs au repère ; plus de `recentrer` |
| Tunnels | `rendu/tunnel.rs` | `tranches` reçoit l'origine : plans des voûtes et sommets dans le même repère |
| Bâti en blocs | `rendu/bati.rs` (`TamponBloc`, `construire`) | repère par case de 512 m ; toits : sommets et UV en `f64` |

Règle nouvelle : **toute répétition de texture posée sur un maillage du monde divise 60 m.** Répétitions en service
relues : 2,5, 3 et 4 m (`mcf_editor/src/conception/textures.rs:51-62`, `rendu/bati.rs:553-557`, jeu
`modules/terrain/src/lib.rs:51`). Une répétition qui ne divise pas 60 m montre un raccord au bord de chaque morceau.

Reste à faire dans l'étape 1 (non demandé par la consigne R6, à faire avant l'étape 2) :

1. Murs et fondations du bâti en blocs : les sommets arrivent encore en `f32` monde (`rendu/bati.rs:204`,
   `mcf_monde/src/fondations.rs:154, 419, 816`). Ils sont ramenés au repère de la case par une différence exacte :
   écart fixe de 0,5 mm au plus, sans fissure, comme avant. Les UV à plat des escaliers et des rampes (`uv_sol`,
   `fondations.rs:1017, 1255, 1437`) restent absolues : pas de 1 mm à 14 km. Correctif : passer le repère à
   `geometrie_bloc_assise`, `socle`, `escaliers_ext`, `rampes_ext` (types publics `MurBloc` et `Jupe`, partagés
   avec l'éditeur et les collisions).
2. Éditeur : `recentrer` toujours appelée (`scene.rs:532, 560`, `references.rs:171`) ; son terrain 3D passe par
   `McfTerrainPlugin` et profite donc du correctif.
3. Lectures directes d'un `Transform` comme position monde (œil du terrain `rendu/terrain.rs:81, 323-347`, flux du
   bâti, nature) : non touchées. Sans effet tant que l'origine est nulle.
4. Garde par test sur les `as f32` de coordonnées de carte : non écrite.
5. Les entités des morceaux reçoivent encore un `Transform` (translation = origine du repère, exacte), pas une
   `PositionMonde` : le passage se fait à l'étape 2, quand le greffon est ajouté.

## 8. Permissions, menaces, isolation

Permissions (qui voit quoi) :

| Donnée | Client | Serveur | Base, appli compagnon |
|---|---|---|---|
| Position monde | la sienne et celles que le serveur lui envoie (pertinence, inchangée) | toutes | selon les règles actuelles, inchangées |
| Origine de rendu | la sienne seulement | n'existe pas | n'existe pas |

Menaces et mesures :

| Menace | Mesure |
|---|---|
| Un client envoie une origine ou une position de rendu pour tromper le serveur | Le protocole ne transporte que des positions monde et des entrées. L'origine n'a aucun champ dans le protocole. Le serveur simule lui-même (inchangé). |
| Position monde non finie ou hors carte reçue du réseau ou d'un fichier | Validation à l'entrée de `vers_rendu` : valeur finie et dans les bornes de la carte ± marge ; sinon l'entité n'est pas affichée et l'erreur est journalisée. Pas de `Transform` non fini. |
| Fichier de carte ou de scène qui vise un débordement (coordonnées énormes) | Les bornes existent déjà (`manifeste.rs:24`, `mcf_scene/src/format.rs:606`). L'origine se calcule depuis l'œil, jamais depuis un fichier. |
| Écart entre prédiction du client et serveur à cause de l'origine | La simulation ne lit jamais l'origine. Test de déterminisme (§ 6). |
| Origine écrite dans une sauvegarde ou un journal, puis relue comme position monde | L'origine n'est ni sérialisable ni sauvegardée. Les journaux et la console d'administration affichent des positions monde. |

Isolation entre clients : l'origine est locale à chaque client. Deux joueurs côte à côte peuvent avoir deux origines
différentes sans effet l'un sur l'autre, puisque seules les positions monde circulent.

## 9. Questions ouvertes

1. `big_space` (greffon de la communauté Bevy pour ce problème) : `docs/rendu-lod-objets.md:21` note qu'il n'existe
   pas encore pour Bevy 0.20. À revérifier avant l'étape 1. Même s'il existe, le § 5 (shaders) et le § 2.2 (jeu)
   restent à faire.
2. Écran partagé ou plusieurs caméras éloignées (vue de carte, caméra de surveillance) : une seule origine par monde.
   Une caméra à plus de 2 km de l'origine garde la précision actuelle. À décider si un cas de jeu le demande.
3. Coût réel du recentrage (ré-extraction de tous les `Transform`) : inconnu avant l'étape 4. Si le pic dépasse le
   critère, agrandir la grille (1 024 m) pour le rendre plus rare.
4. Ombres au recentrage : glissement d'une image des bords d'ombre, à juger à l'écran.
5. Arrondi des fréquences des motifs (§ 5, cas 2) : change très peu l'aspect du sol. À valider à l'écran par Aroun.
6. `mcf_network` (quantification en centimètres depuis un `f32`) et le protocole du jeu (`f32` brut) sont deux chemins
   différents. Lequel reste ? Hors de ce chantier, mais la source doit être `PositionMonde` dans les deux cas.

## 10. Hors périmètre

- Simulation en `f64` (marcheur, véhicules, navires).
- Format du protocole et de la base.
- Tramage des plantes (fondu par distance) : ce n'est pas un défaut de précision.
