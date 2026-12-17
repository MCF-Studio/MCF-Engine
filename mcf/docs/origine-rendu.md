# Origine de rendu — spec du chantier (C-2026-12-16-R5)

Statut : **validée par Boss le 2026-12-16** (option (b), grille de 512 m, recentrage à 768 m, ordre des étapes).
Écrite par la session Renfort le 2026-12-16, par lecture du code et simulation `f32`. Les [mesures GPU et tests du 17 décembre](correctifs-2026-12-17.md)
complètent le relevé initial. Les inventaires « fichier:ligne » viennent d'une lecture large (moteur `7fea27b56`, jeu `93914ffc`).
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

**Compilé et testé le 17 décembre** sur `codex/correctifs-moteur-1712`. Les seuils initiaux viennent d'une simulation `f32` hors dépôt.

Fait :

| Sujet | Où | Détail |
|---|---|---|
| Vocabulaire | `mcf_core/src/origine.rs` | `OrigineRendu` (grille de 512 m, `y = 0`, champ privé), `PositionMonde(DVec3)`, `vers_rendu`, `vers_monde`, `proche_de`, `McfOriginePlugin` (ressource nulle + système unique `ecrire_transforms`, `PostUpdate`, avant la propagation). **Aucune application n'ajoute encore le greffon** |
| Repère local | `mcf_monde/src/rendu/maillage.rs` | `RepereMaillage` (origine exacte en `f32`, origine des UV multiple de `PERIODE_UV_M` = 60 m), `maillage_morceau_3d_local` |
| Terrain grossier et fin | `rendu/terrain.rs` (2 appels) | sommets et UV en `f64` relatifs au repère ; plus de `recentrer` |
| Tunnels | `rendu/tunnel.rs` | `tranches` reçoit l'origine : plans des voûtes et sommets dans le même repère |
| Bâti en blocs | `rendu/bati.rs` (`TamponBloc`, `construire`) | repère par case de 512 m ; toits : sommets et UV en `f64` |

Règle (**validée par Boss le 2026-12-16**) : **toute répétition de texture posée sur un maillage du monde divise
60 m.** Répétitions en service relues : 2,5, 3 et 4 m (`mcf_editor/src/conception/textures.rs:51-62`,
`rendu/bati.rs:553-557`, jeu `modules/terrain/src/lib.rs:51`). Une répétition qui ne divise pas 60 m montre un
raccord au bord de chaque morceau. Contrôle : `mcf_monde::rendu::repetition_valide` (test des valeurs refusées,
`debug_assert!` à la création des matériaux du bâti, test sur les rôles de l'éditeur). Le jeu fabrique son matériau
du terrain lui-même (`modules/terrain/src/lib.rs:140`) : à lui d'appeler le même contrôle.

Reste à faire dans l'étape 1 (non demandé par la consigne R6, à faire avant l'étape 2) :

1. Les murs passent dans le repère du tampon en double précision depuis `577271491`. Les sommets des fondations
   arrivent encore en `f32` monde (`mcf_monde/src/fondations.rs:154, 419, 816`). La soustraction du repère est
   exacte mais l'arrondi préalable peut atteindre 0,5 mm. Les UV à plat des escaliers et des rampes (`uv_sol`,
   `fondations.rs:1017, 1255, 1437`) restent absolues, avec un pas de 1 mm à 14 km. Passer le repère à
   `socle`, `escaliers_ext`, `rampes_ext` (type public `Jupe`, partagé avec l'éditeur et les collisions).
2. Éditeur : `recentrer` toujours appelée (`scene.rs:532, 560`, `references.rs:171`) ; son terrain 3D passe par
   `McfTerrainPlugin` et profite donc du correctif.
3. Lectures directes d'un `Transform` comme position monde (œil du terrain `rendu/terrain.rs:81, 323-347`, flux du
   bâti, nature) : non touchées. Sans effet tant que l'origine est nulle.
4. Garde par test sur les `as f32` de coordonnées de carte : écrite pour `mcf_monde` (§ 7.2).
5. Les entités des morceaux reçoivent encore un `Transform` (translation = origine du repère, exacte), pas une
   `PositionMonde` : le passage se fait à l'étape 2, quand le greffon est ajouté.

### 7.2 Préparation de l'étape 2 : inventaire (C-2026-12-16-R7)

Relevé du 2026-12-16 par recherche de `.translation`, `translation()`, `GlobalTransform`, `from_translation`,
`from_xyz` et `as f32`, puis lecture du contexte de chaque site listé. Moteur `7dedb6ae8` + étape 1, jeu `6ac17376`
(`G:\cargo-cibles\wt-civil`, lecture seule). Les fichiers de tests sont exclus. **Non relus ligne à ligne** :
`mcf_editor` (124 lignes de `Transform`, 267 `as f32`) et `mcf_navire` (24 et 48) ; l'éditeur peut rester à l'origine
nulle pendant les étapes 2 à 4.

Classes :

| Classe | Sens | Ce qu'il faut faire |
|---|---|---|
| **E** | écrit la translation d'une racine ancrée dans le monde | porter `PositionMonde` ; ne plus écrire `Transform::translation` |
| **L** | lit un `Transform` et s'en sert comme position monde (carte, collision, réseau, interface) | `vers_monde`, ou lire `PositionMonde` |
| **G** | garde d'une image à l'autre une position de rendu | réagir à `OrigineRenduChangee` (décaler ou vider), ou garder une position monde |
| **S** | donne à un shader une valeur ancrée au monde | règle du § 5 (étape 3) |
| **R** | relatif : différence de deux positions de rendu, enfant d'une racine, direction | rien |
| **M** | simulation ou serveur, en coordonnées monde `f32` | rien (hors chantier, § 7 « ce que les étapes ne changent pas ») |

#### Moteur

| Crate / module | Site | Classe | Détail |
|---|---|---|---|
| `mcf_monde` terrain | `rendu/terrain.rs:255, 385` | E | morceaux : `PositionMonde(repere.origine)` au lieu de `Transform::from_translation(repere.translation())` |
| `mcf_monde` terrain | `rendu/terrain.rs:81-87` (`Oeil { sol: Vec3 }`), `:325-326, 348-349` | L | l'œil donné par l'hôte est une position monde : type `P2` / `f64`, calcul des distances en `f64` (4 `as f32` au plafond du test de garde) |
| `mcf_monde` bâti en blocs | `rendu/bati.rs:852` | E | cases : `PositionMonde(repere.origine)` |
| `mcf_monde` bâti modélisé | `rendu/bati.rs:99-111` (`placement_batiment_dalle`), `:121-128` (`placement_decor`) | E | rendent un `Transform` en `f32` absolu : rendre aussi la position monde `f64` (centre − décalage tourné), l'appelant pose `PositionMonde` |
| `mcf_monde` flux | `rendu/bati.rs:963-967` | L | œil des flux du bâti et du décor, pris de `TerrainRendu::oeil` : suit le type de l'œil |
| `mcf_monde` nature | `rendu/nature.rs:1729, 1753-1756` (`Query<&Transform, With<OeilNature>>`) | L | lecture directe du `Transform` de l'œil pour choisir tuiles et lots : `vers_monde` |
| `mcf_monde` nature | `rendu/nature.rs:574-584` (`transform_instance`, centimètres `i32` → mètres `f32` absolus), `:1176` (lot), `:1203` (plante proche) | E | positions relatives au centre du lot calculées en entiers (cm), puis `PositionMonde` sur la racine |
| `mcf_monde` nature | `rendu/nature.rs:119-126` | M | obstacles de la génération (routes, empreintes) en `f32` absolu : données de génération, pas de rendu |
| `mcf_monde` instances | `rendu/instances.rs:224-232` | R | pose de l'instance relative à la racine du lot |
| `mcf_monde` imposteurs | `rendu/imposteurs.rs:272, 354` | R | scène de cuisson à un endroit technique, hors du monde |
| `mcf_monde` revêtement | `rendu/revetement.rs:111-114` (relatif à une origine, déjà bon), `:128-129, 492-493` (origines en `f32` absolu) | S | origines des grilles (routes peintes, peinture du sol) : étape 3 |
| `mcf_monde` tunnels | `rendu/tunnel.rs:214-226` (`oeil_promenade`) | L | reçoit cible et œil en `Vec3` de rendu, les compare à l'axe des tunnels (monde) : passer l'origine, comme `tranches` |
| `mcf_monde` véhicule, collisions | `vehicule.rs:60-61`, `collisions.rs` | M | contacts de la simulation |
| `mcf_meteo` centre | `lib.rs:114-120` (`centre_meteo`) | R / L | position de rendu de la caméra. R pour la boîte de pluie. L pour ses usages ci-dessous |
| `mcf_meteo` pluie | `precipitations.rs:311-312` | L | vent lu dans le champ météo à la position de la caméra : `vers_monde` |
| `mcf_meteo` abris | `abris.rs:131, 190-196` | G, S | grille d'abris autour de la caméra, boîtes prises des `GlobalTransform` : refaire la grille au changement d'origine |
| `mcf_meteo` rivage, océan | `ocean.rs:358` (centre du rivage), `:468-480` (coques) | L, S | la carte du rivage vient de la carte du monde : centre par `vers_monde`. Coques : R (distance à la caméra) |
| `mcf_meteo` sillages | `sillages.rs:78-79, 116, 168-172` | G, S | grille de sillages calée sur un pas monde et gardée d'une image à l'autre |
| `mcf_meteo` embruns | `embruns.rs:547-553` | G, L | bouffées gardées côté processeur ; semis lu dans l'océan et la carte du rivage |
| `mcf_meteo` traces | `traces.rs:151-158` (`DernierPas.position`), `:188` (empreinte posée en racine) | G, E | dernier pas gardé ; chaque empreinte est une racine : `PositionMonde` |
| `mcf_meteo` ombre des nuages | `ombre_nuages.rs:223-227` | R, S | le plan d'ombre suit la caméra (R) ; son contenu est ancré au monde (S) |
| `mcf_meteo` son | `audio.rs:146-153` | R | abri au-dessus de l'auditeur, dans la même grille de rendu |
| `mcf_ambiance` lumières | `lumieres.rs:414` (distance à la caméra : R), `:416` avec `:312-314` (clé de hasard = position arrondie au mètre) | L | l'heure d'allumage de chaque lampadaire dépend de sa position : avec une position de rendu elle change à chaque recentrage. `vers_monde` |
| `mcf_ambiance` particules | `particules.rs:666-671` (émission), `:714` (caméra : R) | G | particules gardées côté processeur en coordonnées de rendu : décaler la réserve au changement d'origine |
| `mcf_ambiance` sondes | `sondes.rs:340, 355-377` | E | 6 caméras de capture posées en racines au centre de la sonde : les rendre enfants de la sonde, ou `PositionMonde` |
| `mcf_ambiance` soleil, cycle | `soleil.rs:179-349`, `cycle/rendu.rs` | R | directions seulement |
| `mcf_vehicule`, `mcf_vol` | `mcf_vehicule/src/lib.rs:119`, `mcf_vol/src/lib.rs:92` (`transform.translation = v.0.origine()`) | E | la simulation reste en monde `f32` (M) ; l'écriture devient `PositionMonde(origine.as_dvec3())` |
| `mcf_vehicule` rendu | `rendu.rs:152, 170, 338, 454, 505`, `surface.rs:158`, `effets.rs:353` | R | repère local de la caisse |
| `mcf_core` vues | `vues.rs:265, 331-467` | R | caméras calculées depuis une pose cible de rendu ; `libre` (`:265`) garde une position : G pour la vue libre |
| `mcf_core` ancien format | `coords.rs:10-27` | M | conversion `MapTransform` ; outil, pas le jeu |
| `mcf_vegetation` | `generation.rs:60-62, 401, 609-610`, `zone.rs:41-42` | M | centimètres `i32` → mètres `f32` absolus. Source de `nature.rs:574` : offrir la position en `f64` ou en entiers |

#### Jeu (`6ac17376`)

| Module | Site | Classe | Détail |
|---|---|---|---|
| `noyau` collision | `noyau/src/collision.rs:117-132` (`Obb::depuis(&GlobalTransform)`) | L | boîtes de collision de la simulation construites depuis un `GlobalTransform` de rendu. **Site le plus sensible** : la collision doit rester en monde |
| `modules/collision` | `src/lib.rs:67-76` (`lire_boites`), `:173` (`triangles`), `:196-204` (`lire_maillages`) | L | même sujet : triangles et boîtes lus sur les maillages affichés. Composer avec `vers_monde` avant d'entrer dans `MondeCollision` |
| `modules/sol` | `src/lib.rs:241` (`percer_sols`), `:209` | L | trous (monde) comparés au `GlobalTransform` du sol |
| `noyau` scène physique | `noyau/src/monde_physique.rs:183-358` | M | composition des transformations d'un fichier de scène, sans rendu |
| `modules/personnage` | `src/lib.rs:276` (apparition), `:480` (`tr.translation = j.etat.pieds`) | E | `PositionMonde(pieds.as_dvec3())` ; `EtatMarche` ne change pas |
| `modules/personnage` pas | `src/pas.rs:222-233` | R, G | son relatif à la caméra ; `derniere` gardée pour la foulée (un recentrage ressemble à une téléportation : déjà traité comme tel) |
| `modules/reseau` | `src/lib.rs:921` (autres joueurs), `:1326` (joueur local, interpolation), `:1358` (pose reçue) | E | positions du protocole (monde `f32`) → `PositionMonde` |
| `modules/vehicule` | `src/lib.rs:203, 246, 373`, `src/client.rs:420, 520, 908-916` | E | poses simulées ou reçues → `PositionMonde`. `:912` recompose un `GlobalTransform` du parent : le faire en rendu |
| `modules/vehicule` roues | `src/client/roues.rs:101-105` | G | position précédente de la caisse ; le filtre de téléportation absorbe un recentrage (une image sans rotation des roues) |
| `modules/vehicule` essai | `src/essai.rs:360` | L | pieds du joueur lus dans le `Transform` |
| `modules/vendeur` | `src/lib.rs:210` | E | vendeur posé à `place.pieds` |
| `modules/arme` | `src/lib.rs:206-211` | L | lancer de rayon dans `MondeCollision` depuis la caméra et le joueur : `vers_monde`. La direction envoyée au serveur en dépend |
| `modules/arme` | `src/lib.rs:353` (arme en main, refaite à chaque image : R), `:405, 420, 431` (traceur, impacts posés en racines) | E | impacts et traceurs durent plusieurs images : `PositionMonde` |
| `modules/arme` son | `src/son.rs:150-152` | R | oreille = caméra |
| `modules/camera` | `src/lib.rs:519-522` (`cible_avant`), `:537-581` | G, R | la caméra suit la cible en rendu (R). `cible_avant` gardée : vitesse fausse pendant une image au recentrage. `:392` : altitude seule (Y n'est pas recentré) |
| `modules/terrain` | `src/lib.rs:380-399` (`placer_oeil`, `oeil_de`) | L | œil du terrain fin, et hauteur du sol lue dans la carte : `vers_monde` |
| `modules/hud`, `modules/player` | `hud/src/lib.rs:437, 458-475`, `player/src/carte.rs:337-342`, `player/src/lib.rs:650-686` | L | GPS, quartier, mini-carte : positions affichées et recherches dans la carte |
| `modules/interaction`, `modules/commerce` | `interaction/src/lib.rs:99-102`, `commerce/src/lib.rs:1059` | L | torse du joueur comparé aux objets interactifs et à `MondeCollision::vue_degagee` (monde) |
| `modules/porte` | `src/lib.rs:155-262` | R | pose de l'ouvrant relative à son parent. `:164-182` et `noyau/src/porte.rs:99` : `f64` → `f32` de données de porte (M, collision) |
| `modules/banc` | `src/lib.rs:312-525` | E, L | outil de mesure : 6 écritures, 1 lecture. À traiter en dernier |
| `modules/ambiance` | `src/lib.rs:273-385` | R | rotations du soleil |
| `noyau` terrain | `noyau/src/terrain.rs:268, 369-370, 423, 531` | M | apparition et hauteurs converties en `f32` pour la simulation |
| `serveur` | `serveur/src/voitures.rs:129`, `commandes.rs:536, 727-729`, `vital.rs:103, 733` | M | le serveur n'a pas d'origine de rendu (origine nulle par construction) |

#### Ordre proposé pour l'étape 2

1. Moteur : type de l'œil en `f64` (`Oeil`, flux, nature), `PositionMonde` sur les morceaux, les cases, les modèles
   et le décor, `vers_monde` dans `oeil_promenade`. Aucun effet avec l'origine nulle.
2. Jeu, lectures **L** de la collision (`noyau/collision`, `modules/collision`, `modules/sol`) : à faire avant toute
   origine non nulle, sinon le marcheur du client ne voit plus le même monde que le serveur.
3. Jeu, écritures **E** (personnage, réseau, véhicules, vendeur), puis les autres lectures **L**.
4. États gardés **G** : aucun n'est touché avant l'étape 4 (l'origine ne bouge pas pendant l'étape 2).

Garde déjà en place : test `pas_de_nouvelle_coordonnee_de_carte_passee_en_f32` (`mcf_monde/src/rendu/maillage.rs`),
plafonds par fichier. Garde à écrire à l'étape 2 : l'invariant du § 6 (aucune racine de maillage sans
`PositionMonde`).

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
