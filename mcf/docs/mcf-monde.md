# `mcf_monde` : charger un projet de carte pour le jeu (proposition d'API)

État : API validée par Remember This Life (2026-12-05). **Étape 1 faite** (2026-12-05, crate `mcf/crates/mcf_monde`) :
voir « Étape 1 : ce qui est fait » en fin de document. Prochaine : étape 2 (murs et collisions).

## But

Une seule façon de passer d'un **projet de carte** (dossier ouvert par `mcf_carte::Carte::ouvrir`, aujourd'hui
`G:\MCF-Remember-this-life\carte`) à un **monde jouable** : terrain, routes, bâti, décor, eau. L'éditeur, le client
et le serveur dédié s'en servent tous les trois. Aujourd'hui cette construction est enfermée dans l'éditeur
(`conception/scene.rs`, `terrain_fin.rs`, `modeles.rs`, `decor.rs`, `meteo::FenetreFond`, murs de `promenade.rs`).

Deux niveaux :
- **sans rendu** (par défaut, sans Bevy rendu) : hauteur du sol, eau, emprises et collisions, requêtes spatiales.
  C'est ce que charge le serveur dédié (autorité physique), et ce dont ont besoin les tests.
- **feature `rendu`** : maillages, matériaux, modèles glTF, découpage en blocs, LOD. Le streaming par distance vient
  plus tard (phase des bancs d'essai grosse carte) mais l'API le prévoit dès maintenant (blocs).

## Ce qui ne bouge pas

- `mcf_carte` reste le **modèle de données et l'édition** (validation, historique, dérivés). `mcf_monde` ne modifie
  jamais une carte : il **lit** une `Carte` (ou un dossier) et produit un monde. Lecture seule de bout en bout.
- Repère du moteur : Y en haut, avant = −Z, mètres ; nord = −Z.

## API sans rendu (proposition)

```rust
/// Monde chargé depuis un projet de carte. Immuable une fois construit (partageable entre threads).
pub struct Monde { /* privé */ }

impl Monde {
    /// Ouvre un dossier de projet (validation stricte de `mcf_carte`) et construit le monde.
    pub fn ouvrir(dossier: &Path, options: &Options) -> Result<Monde, ErreurMonde>;
    /// Construit depuis une carte déjà ouverte (l'éditeur : pas de relecture du disque).
    pub fn depuis_carte(carte: &mut Carte, options: &Options) -> Result<Monde, ErreurMonde>;

    // --- Informations
    pub fn bornes(&self) -> [P2; 2];
    pub fn niveau_eau(&self) -> Option<f64>;
    pub fn revision(&self) -> u64;                 // change à chaque reconstruction

    // --- Sol (terrain final, routes nivelées comprises, interpolé comme le maillage affiché)
    pub fn hauteur(&self, p: P2) -> f64;
    pub fn normale(&self, p: P2) -> Vec3;
    pub fn nature_sol(&self, p: P2) -> NatureSol;  // route, trottoir, herbe, terre, sable… (pneus, pas, sons)
    pub fn eau_en(&self, p: P2) -> Option<Eau>;    // mer / rivière : niveau, profondeur
    /// Premier point du monde (sol, bâti, décor solide) touché par un rayon, à `t_max` m au plus.
    pub fn rayon(&self, o: DVec3, d: DVec3, t_max: f64) -> Option<Impact>;

    // --- Collisions (serveur et client identiques)
    /// Murs (segments 2D + hauteurs) dans un rectangle : coupe des maillages `-col` des bâtiments modélisés,
    /// empreinte des blocs, emprise du décor solide. Même source que la promenade de l'éditeur aujourd'hui.
    pub fn murs_dans(&self, zone: Aabb2) -> impl Iterator<Item = &Mur>;
    /// Volumes de collision 3D d'un bloc (pour la physique des véhicules : trait `mcf_vehicule::Sol` + obstacles).
    pub fn collisions_bloc(&self, bloc: BlocId) -> &Collisions;

    // --- Requêtes de jeu
    pub fn batiment_en(&self, p: P2) -> Option<Id>;
    pub fn batiments_dans(&self, zone: Aabb2) -> impl Iterator<Item = &BatimentMonde>;
    pub fn routes_dans(&self, zone: Aabb2) -> impl Iterator<Item = &TronconMonde>; // axe, largeur, classe, nom
    pub fn marqueurs(&self) -> &[Marqueur];        // points d'apparition, garages… (pack de marqueurs)

    // --- Blocs (base du streaming)
    pub fn bloc_de(&self, p: P2) -> BlocId;        // grille fixe, côté `relief::BLOC_TERRAIN`
    pub fn blocs_dans(&self, zone: Aabb2) -> impl Iterator<Item = BlocId>;
}

pub struct Options {
    /// Plafonds (index des collisions, lecture des `.glb`) : refus explicite au-delà.
    pub limites: Limites,
    /// Racine des modèles de bâtiments (`catalogue.json` + `.glb`), lecture seule, chemins confinés ; `None` : pas
    /// de collision des modèles (outil 2D). Fait à l'étape b de B-03 (2026-12-09).
    pub racine_modeles: Option<PathBuf>,
}
```

`Sol` de `mcf_vehicule` sera implémenté pour `Monde` (la conduite de l'éditeur arrête de copier des fenêtres de
terrain).

## API rendu (feature `rendu`, Bevy)

```rust
pub struct McfMondePlugin;                 // systèmes de construction et de mise à jour

#[derive(Resource)]
pub struct MondeCharge(pub Arc<Monde>);    // le monde affiché

#[derive(Component)]
pub struct BlocMonde(pub BlocId);          // entité racine d'un bloc (terrain, routes, bâti, décor)

pub struct ReglagesRendu {
    pub distance_vue: f32,                 // au-delà : bloc retiré (streaming, plus tard)
    pub lod: ReglagesLod,                  // budgets de `rendu-lod-objets.md`
    pub couches: RenderLayers,             // l'éditeur passe la couche 3D ; le jeu la couche par défaut
}

/// Événement : un bloc a été (re)construit — l'éditeur s'en sert pour ses surcouches.
#[derive(Message)]
pub struct BlocConstruit(pub BlocId);
```

L'éditeur garde ce qui lui est propre (Plan stylisé, gizmos, voile des quartiers, surbrillance des sélections) et
demande à `mcf_monde` la 3D « réaliste ». Le jeu n'a que la 3D.

## Modèle de permissions (qui voit quoi)

- `mcf_monde` **lit** un dossier de carte et une racine de modèles ; il n'écrit rien, n'ouvre aucune connexion.
- **Serveur dédié** : charge le monde complet sans rendu ; il est la seule autorité sur les collisions et positions.
- **Client** : charge le même monde (même révision, vérifiée par hachage du projet à la connexion) pour l'affichage
  et la prédiction ; il ne décide de rien.
- **Éditeur** : seul à modifier la carte, via `mcf_carte` ; reconstruit le monde à partir de la carte en mémoire.
- Pas de données de joueur dans le monde : bâtiments possédés, inventaires, etc. sont côté serveur de jeu, hors
  `mcf_monde`.

## Menaces et mesures

| Menace | Mesure |
| --- | --- |
| Carte ou modèle piégé (fichier énorme, JSON profond, glb malformé) | validation de `mcf_carte` reprise telle quelle ; plafonds `Limites` (taille, triangles, objets) ; refus explicite, jamais de panique |
| Chemin qui sort du dossier (`../`, lien symbolique) | chemins relatifs uniquement, confinés à `racine_modeles` / au dossier de carte, liens refusés (`verifier_pas_lien`) |
| Code exécuté depuis une carte | aucun : données seulement (règle du projet) |
| Client et serveur avec deux cartes différentes (triche, désync) | hachage du projet chargé, comparé à la connexion ; refus si différent |
| Serveur à genoux au chargement (32 km) | construction par blocs, budget mesuré au banc d'essai, chargement paresseux des collisions par bloc |

## Isolation entre projets

Un `Monde` = un projet de carte. Aucun état global : deux mondes peuvent coexister (éditeur avec deux cartes,
serveur qui en héberge plusieurs plus tard) ; aucun cache partagé entre mondes sauf les modèles glTF, en lecture
seule et indexés par chemin confiné + hachage du contenu.

## Étapes (une PR chacune, tests à chaque étape)

1. Crate `mcf_monde` sans rendu : `Monde::depuis_carte`, `hauteur`, `normale`, `eau_en`, `nature_sol`, `bloc_de` ;
   **identifiants stables** (§ « Identifiants stables » : unicité vérifiée au chargement, table de correspondance
   lue) ; tests contre `carte_de_test`. Implémentation de `mcf_vehicule::Sol`. La conduite de l'éditeur passe par elle.
2. Murs et collisions (code repris de `promenade.rs`, coupe des `-col`) ; la promenade passe par `mcf_monde`.
   Volumes souterrains et étages : `sol_sous`, `rayon` et `murs_dans` les incluent. Zones typées.
3. Feature `rendu` : terrain + routes par blocs (repris de `scene.rs` / `terrain_fin.rs`) ; l'éditeur l'utilise
   pour sa 3D, captures avant / après identiques.
4. Bâti et décor (repris de `modeles.rs`, `decor.rs`) ; décor dynamique (`objets_dynamiques`, fiches `.objet.json`).
5. `mcf_server` charge un monde sans rendu ; mesure du temps et de la mémoire sur la carte de 32 km (résultats bruts).

## Étape 2 / B-03 : sol à plusieurs niveaux et collisions (forme de l'API, à valider par Boss et Game)

État : **étape a fusionnée** (#152) ; **étape b fusionnée pour les bâtiments** (#153, voir « Étape b : ce qui est
fait ») ; **étape c codée** (2026-12-09, voir « Étape c : ce qui est fait ») ; décor solide et promenade de
l'éditeur à venir. Besoin B-03 du doc 26 du jeu ; même index que l'étape 4 de E-8
(ponts, `ponts-conception.md` § 6.1), décision de Boss du 2026-12-09 : **un seul index de sol** pour les bâtiments,
les souterrains et les ponts.

### Le problème

`Monde::hauteur(p)` rend **une** altitude par point `(x, z)` : celle du terrain. Un étage, un pont ou une grotte
demandent plusieurs sols au même point. Le piéton du jeu traverse aujourd'hui les bâtiments, et une voiture sous un
futur pont roulerait sur le tablier.

### Principes

1. **Une seule source pour le serveur et le client** : les requêtes ci-dessous, sur le même `Monde` (même empreinte,
   B-01). Le jeu ne recopie aucune géométrie.
2. **Premier contact sous le point** : un point a un sol seulement **sous lui**. Un piéton au rez-de-chaussée ne
   « voit » pas l'étage au-dessus ; une voiture sous un pont ne voit pas le tablier.
3. **Résultats identiques au bit près sur Windows et Linux** : calculs en `f64`, avec seulement `+ − × ÷ sqrt`
   (exacts en IEEE 754) et un ordre de parcours fixe (cellules, puis `Id`). Pas de `sin`, `cos`, `atan2` de std dans
   une requête. Test : empreinte de 10 000 réponses, valeur de référence vérifiée sur le PC et en CI Linux (comme
   B-01).
4. **`hauteur(p)` ne change pas** : elle reste le terrain affiché (rendu, outils 2D, eau). Le sol de jeu passe
   par `sol_sous`.

### Données (index des collisions)

Un index par bloc (`BlocId`, 128 m sur la carte du jeu), découpé en cellules de 16 m, de **triangles de collision**
en `f64`, chacun avec :
- un **rôle**, tiré de sa normale : `Sol` (normale vers le haut, pente ≤ 50°) ou `Paroi` (le reste : murs,
  plafonds, dessous de tablier) ;
- une **source** : `Batiment(Id)`, `Decor(Id)`, `Grotte(Id)`, `Pont(Id)` (E-8 étape 4) ;
- une **nature de sol** (`NatureSol`, pour les pas, les pneus et les sons).

Sources, dans l'ordre des étapes :
| Source | Géométrie | Étape |
|---|---|---|
| Terrain | grille de relief (pas dans l'index : requête directe, comme aujourd'hui), **troué** là où une grotte le perce (`GeoGrotte::perce`) | a |
| Grottes et souterrains | sol (`GeoGrotte::sol`), parois et voûte tirés du tracé (largeur, hauteur) | a |
| Bâti en bloc (non modélisé) | empreinte × hauteur : parois et toit | a |
| Bâtiments modélisés | maillages `-col` du `.glb` (contrat `mcf-livraison-asset`), transformés par la pose du bâtiment | b |
| Décor solide | `-col` du modèle s'il en a, sinon boîte de la fiche | b |
| Ponts (E-8) | tablier, dalles de transition (sol), dessous, piles, garde-corps (parois) | E-8 étape 4 |

### API (sans rendu)

```rust
/// Contact avec un sol.
pub struct ContactSol {
    pub y: f64,                  // altitude du sol (m)
    pub normale: [f64; 3],       // unitaire, vers le haut du sol
    pub nature: NatureSol,
    pub source: SourceSol,       // Terrain | Batiment(Id) | Decor(Id) | Grotte(Id) | Pont(Id)
}

/// Point touché par un rayon.
pub struct Impact {
    pub t: f64,                  // distance depuis l'origine (m)
    pub point: [f64; 3],
    pub normale: [f64; 3],
    pub role: Role,              // Sol | Paroi
    pub source: SourceSol,
}

/// Paroi vue du dessus, pour un piéton (segment 2D et tranche de hauteur).
pub struct Mur {
    pub a: P2,
    pub b: P2,
    pub y_bas: f64,
    pub y_haut: f64,
    pub source: SourceSol,
}

impl Monde {
    /// Premier sol sous `p` (x, y, z), à `descente_max` m au plus sous `p`. Terrain compris, sauf là où une grotte
    /// le perce. `None` : rien dessous (vide, ou hors carte).
    pub fn sol_sous(&self, p: [f64; 3], descente_max: f64) -> Option<ContactSol>;

    /// Premier point touché (terrain, sols, parois) par le rayon `o + t·d`, `d` unitaire, `t` dans [0 ; t_max].
    /// `filtre` : rôles retenus (les roues : `Sol` seulement ; la caméra, les balles : tout).
    pub fn rayon(&self, o: [f64; 3], d: [f64; 3], t_max: f64, filtre: Roles) -> Option<Impact>;

    /// Parois qui coupent la tranche `[y_bas ; y_haut]` dans le rectangle `zone` : le piéton les reçoit en 2D,
    /// seulement pour son étage (une paroi de l'étage au-dessus n'est pas rendue).
    pub fn murs_dans(&self, zone: [P2; 2], y_bas: f64, y_haut: f64) -> impl Iterator<Item = Mur> + '_;

    /// Triangles de collision d'un bloc (physique des véhicules, chargement par bloc plus tard).
    pub fn collisions_bloc(&self, bloc: BlocId) -> Option<&CollisionsBloc>;
}
```

- **`SolMonde`** (sol des véhicules, `mcf_vehicule::Sol`) passe de « terrain seul » à `rayon(…, Roles::ROUES)`
  (sols de l'index et tout le terrain, voir « Étape c ») : une roue sous un tablier ne le touche pas (premier
  contact sous l'origine du rayon).
- **Promenade de l'éditeur** : passe par `sol_sous` et `murs_dans` (le code de coupe des `-col` de
  `promenade.rs` va dans `mcf_monde` ; l'éditeur ne le garde pas en double).
- **Décision finale de Boss (2026-12-09) : AUCUNE capsule dans `mcf_monde`.** Le noyau du jeu a déjà UNE fonction
  partagée solo / serveur / prédiction (`deplacer_corps`, `noyau/src/collision.rs` du jeu). Le moteur donne des
  **données** identiques au bit près : `collisions_bloc(bloc)` (triangles 3D du monde en `f64`, ordre fixe, source
  et nature par triangle ; OBB quand le `.glb` en a, étape b) et `terrain_troue(p)` (grottes ; à l'étape b aussi
  là où un `-col` descend d'au moins 0,5 m sous le sol, règle du noyau). Test de valeur de référence Windows / Linux
  sur ces données. `murs_dans` reste prévu, sans priorité (pas dans l'étape a).

### Options et plafonds

`Options` (déjà `#[non_exhaustive]`) gagne (étape b, fait) :
- `racine_modeles: Option<PathBuf>` (bibliothèque du jeu, lecture seule, chemins confinés ; `None` : un outil 2D
  s'en passe). Un seul champ au lieu de `collisions_modeles: bool` + `racine_modeles` : pas d'état incohérent.
- `limites: Limites` : triangles par bloc (200 000), triangles au total (20 millions, portes comprises), entrées
  (cellule, triangle) au total, et `limites.glb` (`LimitesGlb`) : fichier (1 Gio, seuls l'en-tête, le JSON et les
  plages des `-col` sont lus), JSON (16 Mio), nœuds (10 000), profondeur (64), sommets `-col` (200 000) et triangles
  `-col` (100 000) par modèle, vitres comprises ; refus explicite au-delà, jamais de troncature silencieuse. Un refus
  arrête l'ouverture de **tout** le monde (`Modeles::charger`), pas seulement du bâtiment. 2026-12-10 : 60 000 / 20 000
  refusaient `tour_appartements` (31 482 triangles `-col`) et `hotel_affaires` (35 130) ; essai : test ignoré
  `grandes_tours`. Le plafond de 64 Mio par
  fichier prévu ici refusait les maisons « Panics » de la carte du jeu (75 Mo) : il borne maintenant ce qui est lu.

Lecteur glTF : **pas la crate `gltf`** (décision Engine, 2026-12-09). Licence (MIT OR Apache-2.0) et maintenance
(dépôt actif, dernier commit mai 2026) vérifiées, mais la dernière version publiée, 1.4.1 (2024), panique sur des
fichiers malformés : le correctif amont (PR gltf-rs/gltf#471, « Fix panics », mai 2026 : `binary.rs`,
`accessor/util.rs`, validation) n'est pas publié. Pour un fichier non fiable lu par le serveur, une panique est un
déni de service. Lecteur à nous : `mcf_monde::glb`, sur `serde_json` (déjà dans l'arbre) ; aucune nouvelle crate.

### Modèle de permissions

Inchangé : `mcf_monde` lit la carte et la bibliothèque des modèles, n'écrit rien. Le serveur juge les mouvements
avec **son** index ; le client s'en sert pour la prédiction et l'affichage, sans rien décider.

### Menaces et mesures

| Menace | Mesure |
|---|---|
| `.glb` piégé (énorme, millions de triangles, NaN, indices hors bornes) | taille plafonnée avant lecture, plafonds de triangles, indices vérifiés, nombres finis seulement, refus explicite ; lecteur à ajouter au fuzzing (E-29) |
| Chemin qui sort de la bibliothèque (`../`, lien) | chemins relatifs confinés à `racine_modeles`, liens refusés (`verifier_pas_lien`) |
| Index gonflé par une carte piégée (triangle géant copié dans toutes les cellules) | plafond d'entrées par triangle et au total ; un triangle trop grand va dans une liste testée à part (même méthode que l'index des quartiers, B-08) |
| Désynchronisation client / serveur | même empreinte (B-01), mêmes calculs (principe 3), test de valeur de référence Windows / Linux |
| Joueur qui passe à travers un mur (triche) | le serveur juge avec son index ; le client ne fait que prédire |

### Étapes (une PR chacune) et critères

- **a.** Index + `sol_sous`, `rayon`, `terrain_troue`, `collisions_bloc` pour terrain, grottes, bâti en bloc ; test
  de valeur de référence Windows / Linux. Mesures brutes : temps d'une requête (`sol_sous`, `rayon` de 100 m), mémoire de l'index.
- **b.** Bâtiments modélisés et décor solide (`-col` des `.glb`) ; promenade de l'éditeur branchée.
  **Critère B-03** : le piéton du noyau est arrêté par le mur d'un bâtiment de la carte du jeu, au serveur et au
  client (test du jeu sur `Monde` ; test moteur : `murs_dans` et `rayon` sur un bâtiment modélisé de `carte_de_test`).
- **c.** `SolMonde` sur `rayon(…, SOL)` : la conduite voit les sols posés.
- **E-8 étape 4** : surfaces et obstacles des ponts dans le même index (tests de `ponts-conception.md`).

### Étape a : ce qui est fait (2026-12-09)

- Module `mcf_monde::collisions`. API de `Monde` : `sol_sous(p, descente_max) -> Option<ContactSol>`,
  `rayon(o, d, t_max, Roles) -> Option<Impact>`, `terrain_troue(p) -> bool`, `collisions_bloc(BlocId) ->
  Option<&CollisionsBloc>` (`triangles()` : `TriangleCollision { numero, sommets, normale, role, source, nature }`),
  `grands_triangles()`, `nb_triangles_collision()`. `Options::limites` (`Limites`), erreur
  `ErreurMonde::Collisions`.
- **Index** : cellules de 16 m (le côté réel partage le bloc en parts égales), un bloc garde ses triangles par numéro
  croissant et, par cellule, la liste de leurs indices. Un triangle à cheval sur plusieurs blocs est copié dans
  chacun avec le même `numero` (le jeu retire les doublons par ce numéro). Un triangle qui touche plus de 16 blocs
  va dans `grands_triangles()`, testée à chaque requête.
- **Numéros** : grottes puis bâtiments, chacun par `Id` croissant ; dans une source, ordre de construction fixe.
- **Grottes** : sol plat sur la largeur (rôle `Sol`), voûte en demi-ellipse de 14 facettes et fond fermé (parois),
  entrée ouverte avancée de 1,5 m : la forme du rendu de l'éditeur, sans le bruit des parois rocheuses (± 0,18 m).
  Nature : `Terre` (grotte, passage), `Asphalte` (tunnel), `Beton` (égout, métro, galerie). **Terrain troué** :
  triangles de la grille dont le centre est dans le volume de la grotte (règle de `GeoGrotte::perce`, marge de
  0,3 m, comme le rendu), calculés une fois à la construction ; `sol_sous` et `rayon` ne voient pas le terrain là.
- **Bâti en bloc** : toit plat (sol, `Beton`) et murs (parois) posés comme le rendu (pieds au point le plus bas de
  l'empreinte, décalage vertical compris). Le bloc est plein (pas de dalle). Bâtiment modélisé : ses `-col` si le
  monde a une bibliothèque de modèles (étape b). **Sans bibliothèque (E-40, 2026-12-10)** : son bloc plein, car le
  rendu dessine alors son bloc (règle du projet : ce qui est dessiné a une collision, et inversement ; règle
  commune `Monde::en_modele`, test `dessine_si_et_seulement_si_collision`). Avant E-40 : aucune collision, et le
  joueur traversait le bloc dessiné. Le client et le serveur d'un même jeu doivent donc choisir le même
  `racine_modeles` : sinon leurs collisions diffèrent.
- **Rôle** : `Sol` si la composante Y de la normale est au moins `cos 50°`, sinon `Paroi` (terrain compris : une
  pente raide est une paroi pour les roues). Normale stockée du côté praticable.
- **Égalités** : `sol_sous` prend le plus haut sol sous `p` (bords des triangles compris) ; à égalité, le plus petit
  numéro, puis un triangle avant le terrain. `rayon` prend le plus petit `t` ; à égalité, le plus petit numéro,
  puis le terrain. Rayon : parcours des cellules dans l'ordre (index, puis grille du terrain), arrêt dès qu'une
  cellule commence après le meilleur point.
- **Déterminisme** : `+ − × ÷ sqrt`, constantes de la voûte en littéraux. Correctif dans `mcf_geo` : `distance`
  par `sqrt(dx² + dz²)` au lieu de `hypot`, et les arcs des tracés (`discretiser` : axe des grottes, routes) par
  `libm` (`acos`, `tan`, `sin`, `cos`) au lieu des fonctions de std. `libm` 0.2.16 : MIT, projet rust-lang, déjà dans
  `Cargo.lock`. **Terrain dérivé (E-36, fait)** : la dérivation par `mcf_carte` utilisait encore trois fonctions
  de std. Elles passent par `libm` : `geometrie::cercle` (`sin`, `cos` : nœuds ronds), `ilots::calculer` (`atan2` :
  ordre des demi-arêtes), `mcf_geo::carrefour::angle` (`atan2` : ordre des bras). Relevé fait sur tout le chemin de
  `Carte::derive` (relief, rivières, grottes, réseau, îlots) : plus aucun `sin`, `cos`, `tan`, `atan2`, `exp`,
  `powf`, `hypot` de std hors des tests. Le test `valeur_de_reference_hauteurs_terrain` (`tests.rs` : altitudes de
  la grille dérivée, `hauteur`, `normale`, `nature_sol` sur une carte avec relief et carrefour) doit garder la
  même valeur sous Windows et Linux. Hors terrain, std reste dans des fonctions d'affichage ou d'édition :
  `batiments::tourner` (pose à l'édition, valeur écrite dans la carte), `Marqueur::direction` (affichage),
  `conversion`, `releve`, `references`, `ligne_objets`.
- **Cartes déjà enregistrées** : rien ne change sur le disque. `Carte::enregistrer` n'écrit que les parties
  modifiées, et le relief écrit est la source (traits du pinceau), pas le terrain dérivé ; ouvrir une carte n'écrit
  rien. L'empreinte B-01 porte sur les fichiers : elle ne bouge pas. Seuls les dérivés recalculés à l'ouverture (axe
  des grottes, routes) changent au dernier bit.
- **Test de valeur de référence** (`collisions::tests::valeur_de_reference_identique_windows_linux`) : triangles,
  entrées des cellules, terrain percé, 10 000 `sol_sous` et 10 000 rayons sur un terrain et des sources construits
  dans le test (grotte coudée, bâtiment concave, bâtiment sur quatre blocs). Valeurs prises sur le PC Windows
  (2026-12-09, créneau cargo de Boss) : collisions `0x4757d38078739895`, terrain `0xfa04319abcc1c95a` ; la CI Linux
  vérifie qu'elle donne les mêmes (condition de Boss avant É3 de Game : serveur Linux, client Windows).
  Commande : `cargo test -p mcf_monde --no-default-features --lib valeur_de_reference -j 2`.
- **Plafonds** (`Limites`, refus explicite) : 200 000 triangles par bloc, 20 millions au total, 40 millions
  d'entrées, 256 grands triangles (10 000 avant l'étape b, voir ses mesures), 20 millions de triangles de terrain examinés sous les grottes.
- **Mesures brutes sur la carte du jeu** (PC Windows, 2026-12-09 vers 2 h, test ignoré `carte_du_jeu`, profil
  test optimisé) : empreinte B-01 = 285 fichiers, 26 974 000 octets, **66,7 ms** ; `Monde::ouvrir` (2 empreintes
  comprises) 400,8 ms ; `depuis_carte` 35,2 ms. Index des collisions : **0 triangle**, car la carte n'a que 13
  bâtiments, tous modélisés (étape b), et aucune grotte. Donc les temps suivants mesurent le chemin du terrain
  seul : 160 000 `sol_sous` en 45,6 ms (**0,28 µs**, tous trouvés) ; 20 000 rayons de 100 m en 15,8 ms
  (**0,79 µs**, 18 842 touchés). Temps et mémoire avec des triangles : **pas encore mesurés** sur une vraie carte
  (à refaire à l'étape b avec les `-col`).
- Suivi de B-08 (demande de Boss) : au plus `MAX_GRANDS_QUARTIERS` = 256 quartiers dans la liste « grands » de
  l'index des quartiers, refus explicite au-delà (`ErreurMonde::Quartiers`), test de la carte piégée.

### Étape b : ce qui est fait (2026-12-09, bâtiments modélisés)

- **Lecteur** `mcf_monde::glb::lire_modele` (portes comprises) et `lire_collisions` (et leurs variantes
  `_octets`) : conteneur GLB, JSON, arbre des
  nœuds (un parent au plus par nœud, profondeur bornée), transformations (`matrix` ou `T · R · S`, en `f64`),
  positions `VEC3`/`FLOAT` et indices `u8`/`u16`/`u32` des nœuds dont le nom contient `-col` (donc `-colonly`
  aussi). Refusés : tampon externe ou `data:`, accesseur creux, mode autre que triangles, composante inattendue,
  décalage ou pas hors bornes (arithmétique vérifiée), indice hors bornes, nombre non fini (avant et après
  transformation). Sortie : `MaillageCol { nom, ouvrant, porte, triangles }` dans l'ordre fixe du parcours.
  Fuzzing : cible `glb_collisions` dans `mcf/fuzz`.
- **Bibliothèque** (`modeles.rs`) : `catalogue.json` de `racine_modeles` (plafond et validation de `mcf_carte`),
  chaque fiche utilisée par la carte lue une fois ; aucun lien symbolique sous la racine, chemin résolu confiné.
  Fiche inconnue ou modèle illisible : **le monde est refusé** (`ErreurMonde::Modeles`) : serveur et client ne
  construisent jamais deux index différents en silence.
- **Pose** : celle de l'éditeur (`modeles::placement`) : `Ry(cap) · Rx(tangage) · Rz(roulis)`, centre
  d'encombrement de la fiche sur le centre de l'empreinte, au sol sous ce centre plus le décalage vertical. Sinus et
  cosinus de `libm`. Nature `Beton`, source `Batiment(id)`, normales du fichier gardées (convention du noyau :
  faces vers l'espace jouable).
- **Portes et volets** (règle B, décision de Boss du 2026-12-10, même règle dans la promenade) : un `-col` est
  ouvrant s'il est **sous une porte animable** (ancêtre, même lointain, dont les `extras` portent une clé de
  mouvement : `hinge_axis`, `move_axis`, `open_mode`, ou l'alias du Character Studio `angle_ouvert_deg`,
  `course_m`), quel que soit son nom, **ou** si son nom contient `door`, `shutter`, `porte`, `volet`. Ouvrants :
  **jamais dans l'index fixe**. Un panneau fermé fixe ne porte donc pas ces mots (ex. `<nom>_fermetures-col` des
  maisons Panics). Carte g11 (26018d01) : 1 434 ouvrants avant et après la règle B. Plus tard (règle A, quand les
  immeubles auront leurs extras) : le nom ne décidera plus.
- **Une boîte par porte** (C-2026-12-10-OUVRANTS, décision de Boss, 2026-12-10 ; remplace `Monde::ouvrants()` et
  ses triangles : 255 402 triangles copiés pour les 1 434 portes de la carte 97e8e265). `Monde::portes() ->
  &[PorteCollision]`, **trié par `id`** (même ordre chez le serveur et le client : le rang sert de numéro réseau) :
  - une porte = un nœud dont les `extras` donnent un **mouvement lisible** (mêmes règles et bornes que la promenade :
    `hinge_axis` + `open_angle_deg`, `move_axis` + `travel_m`, `open_mode: roll` + `roll_axis` + `open_scale`,
    alias `type: rotation|translation` + `axe` (lettre ou vecteur de Blender) + `angle_ouvert_deg` / `course_m`).
    Ouvrant sans mouvement lisible (« ouvrant mort ») : pas de boîte, traversable, comme avant ;
  - `id` = `<bâtiment en 16 chiffres hexadécimaux>/<nom du nœud>` (`#<indice du nœud>` en plus pour un nom déjà
    pris dans le modèle), `batiment`, `noeud` et `indice_noeud` (nœud du `.glb` que le rendu fait bouger) ;
  - `obb: Obb { centre, axes, demi }` (monde, porte fermée) : axes du nœud animable ; étendue = points de ses
    `-col` s'il en a (avant toute porte plus bas), sinon de ses maillages visuels (positions seulement, plafond à
    part `LimitesGlb::sommets_portes` = 200 000, pour qu'une porte détaillée ne fasse pas refuser les murs) ;
  - `mouvement: MouvementPorte::Rotation { pivot, axe, angle_ouvert_rad } | Translation { direction, course_m } |
    Enroulement { origine, axe, echelle_ouverte }` (monde ; charnière = origine du nœud) ;
  - `boite_a(ouverture)` (0 fermée, 1 ouverte, bornée) : boîte pour une fraction du mouvement, lissage au jeu ;
    `Obb::rayon`, `Obb::capsule` (contact : normale, enfoncement), `contient`, `point_proche` ;
  - l'état ouvert / fermé appartient au jeu (le serveur décide et le réplique) ; plafond `Limites::portes`
    (500 000). Le maillage complet de la porte sert seulement au rendu.
- **Vitres = murs** (C-2026-12-10-FENETRES, décision de Boss : seules les portes s'ouvrent) : sur le serveur ouvert,
  le joueur passait à travers les fenêtres. Cause : le `-col` livré est troué aux fenêtres dans tout le kit
  `11_Batiments` (maisons A/B/C, garage, supérette, station, banque, usine, fermes, cité : 0 à 11 % des vitres
  couvertes ; `buildings/` et Panics : 100 %). Règle du lecteur : les primitives d'un nœud **visuel** dont le
  matériau contient `glass`, `verre` ou `vitr` (casse ignorée, mode triangles seulement) deviennent un maillage
  fixe `<nœud> #vitres`, si le nœud n'est pas une porte (ni animable, ni sous une porte animable, ni nommé comme une
  porte) **et** si le modèle a déjà un `-col` fixe (sinon bloc plein, E-42, inchangé). Les vitres comptent dans les
  plafonds de sommets et de triangles. Coût : + 6 à 56 triangles par modèle du kit `11_Batiments`, jusqu'à
  + 3 562 pour le commissariat (vitres déjà couvertes, en double). Essai : test ignoré `vitrines_de_la_superette`.
- **Modèle sans `-col` fixe** : rangé **en bloc** (empreinte × hauteur, comme l'étape a) plutôt que sans collision ;
  liste dans `Monde::modeles_en_bloc()`. Sur la carte du jeu : les 4 maisons « Panics » (aucun `-col`) ; à signaler
  au jeu (asset à compléter). **E-42 (2026-12-10)** : le rendu suit la même règle. Une fiche dont le modèle n'a
  aucun `-col` fixe (porte ou volet seuls, ou aucun `-col`) n'est **jamais dessinée en modèle** : `Monde::en_modele`
  est faux, le bâtiment est dessiné en **bloc plein**, comme sa collision. Avant E-42, le modèle était dessiné sur
  un bloc de collision invisible. Liste des fiches : `Monde::fiches_en_bloc()` ; le rendu du jeu
  (`rendu::bati`) en fait un avertissement par fiche au chargement, et le serveur peut lire la même liste. Tests :
  `fiche_sans_col_en_bloc`, `dessine_si_et_seulement_si_collision`. Corriger l'asset (ajouter ses `-col`) rend le
  modèle sans autre changement.
- **Cavité** : un `-col` dont un point descend à plus de 0,5 m sous le sol de son modèle (`PROFONDEUR_CAVITE_M`,
  règle `PROFONDEUR_TROU` du noyau). Le terrain est percé là où son triangle a son centre au-dessus d'un sol de la
  cavité. Écart avec le noyau : il perce par les contours ouverts du maillage au plan y = 0 (sol plat) ; ici le
  terrain a du relief, donc la règle passe par les sols de la cavité.
- **Pas fait dans cette PR** : décor solide (`-col` des objets de la bibliothèque, sinon boîte), promenade de
  l'éditeur branchée sur `mcf_monde`, OBB, `murs_dans` (sans priorité). Étape c ensuite.
- **Valeur de référence** des données de l'étape b : test `valeur_de_reference_modeles_identique_windows_linux`
  (pose `libm`, cavité, portes, 10 000 `sol_sous` et rayons).
- **Valeur prise sur le PC Windows** (2026-12-09, créneau cargo de Boss) : `0xe7a6e046dcbd6846` ; la CI Linux
  vérifie la même.
- **Fuzzing** : cible `glb_collisions`, graines dans `mcf/fuzz/graines/glb_collisions/` (modèle valide, en-tête
  faux, version 1, bloc JSON de longueur énorme, longueur totale énorme, accesseur hors bornes, indice hors bornes,
  NaN, pas énorme, boucle). Condition de Boss avant la fusion : un tour d'au moins 30 min sans plantage.

### Mesures de l'étape b (PC Windows, 2026-12-09, profil de test, `mcf_monde` seule)

- **Grands triangles** (test ignoré `mesure_grands_triangles`, 20 000 requêtes) : 10 000 → `sol_sous` 23,4 µs,
  rayon de 100 m 92,4 µs ; 1 000 → 2,2 µs et 9,3 µs ; 256 → 0,62 µs et 2,59 µs. Au-delà de 10 µs avec la limite de
  10 000 : **limite baissée à 256** (`Limites::grands_triangles`). Une carte normale n'en a aucun.
- **Carte du jeu, 13 bâtiments modélisés** (test ignoré `carte_du_jeu`, `MCF_MODELES_JEU` = catalogue de
  l'éditeur) : 4 604 triangles fixes, 0 grand, 68 portes et volets (5 258 triangles, hors index), 4 modèles en bloc
  (les maisons « Panics », sans `-col`), index ≈ 0,97 Mo. `depuis_carte` avec modèles 61,6 ms (55,9 ms sans,
  lecture des 7 `.glb` comprise). Autour des 13 bâtiments : 26 000 `sol_sous` à 0,60 µs, 26 000 rayons de 100 m
  vers le bâtiment à 4,33 µs. Les 9 bâtiments avec `-col` donnent leur dalle sous le centre (0,16 à 0,53 m au-dessus
  du terrain) et des murs dans les 8 directions (0,5 à 16 m) ; aucune cavité (terrain non troué).
- Pas mesuré : mémoire réelle du processus (seulement l'estimation de l'index), carte avec beaucoup de bâtiments
  modélisés.

### Étape c : ce qui est fait (2026-12-09, `SolMonde` sur `rayon`)

- `SolMonde::lancer` (sol des véhicules, `mcf_vehicule::Sol`) appelle `Monde::rayon(o, d, longueur,
  Roles::ROUES)` au lieu de marcher sur la hauteur du terrain. La conduite voit les sols posés : toits et dalles des
  bâtiments, sols des grottes et des tunnels ; les ponts entreront à l'étape 4 de E-8 sans autre changement. Le rayon
  part de la roue vers le bas : un tablier, une dalle ou le terrain au-dessus de la roue ne sont pas touchés.
- **`Roles::ROUES`** (nouveau, décision Engine) : les sols de l'index **et tout le terrain**, même une pente de plus
  de 50° (paroi pour les piétons). Avec `Roles::SOL` seul, une roue passerait au travers d'une pente raide, alors
  qu'elle la touchait avant l'étape c. Vu d'en haut, le terrain porte toujours. Les parois de l'index (murs) restent
  hors du rayon des roues.
- **`Impact::nature`** (nouveau champ) : nature de la surface touchée. Terrain : `Monde::nature_sol` au point touché.
  Adhérence de `SolMonde` : `Monde::adherence` (routes, peinture, herbe) sur le terrain, `NatureSol::adherence_a`
  ailleurs (béton d'un toit, par exemple).
- Changement de comportement : une roue sous le terrain (dans un tunnel) a maintenant un contact, le sol du tunnel ;
  avant, aucun. Un lancer de plus de 50 000 mailles reste refusé (même borne qu'avant).
- Test `roues_portees_par_les_sols_poses_jamais_par_un_tablier` (`tests.rs`, sur `carte_de_test`) : roue sur la
  dalle d'un bâtiment portée (béton, normale Y) ; sous la dalle, terrain seulement ; roue dans un tunnel enterré
  portée par son sol (terrain 9 m au-dessus) ; pente raide : paroi pour `Roles::SOL`, contact pour la roue. Test
  `sol_des_vehicules` (route, butte, mouillage) inchangé.
- Pas mesuré : temps d'un lancer de roue avec l'index (rien compilé en local, pas de créneau PC).

## Réponses de Remember This Life (2026-12-05) et décisions Engine

API sans rendu acceptée par Game. Compléments décidés :

### Identifiants stables (étape 1, bloquant pour le jeu)

Le serveur de jeu attache des données persistantes aux `Id` (biens achetables, état du décor cassable, points de
récolte). État actuel : les `Id` de `mcf_carte` sont déjà aléatoires sur 64 bits, écrits dans les fichiers et
conservés quand on déplace ou modifie un élément. Règles ajoutées :
1. **Un élément édité garde son `Id`** (déplacement, rotation, changement de modèle, passage d'un bloc à un autre).
   Test de non-régression dans `mcf_carte` pour chaque opération de l'éditeur.
2. **Unicité vérifiée au chargement** : deux éléments de même `Id` (fusion de deux branches Git) = erreur de
   validation explicite, jamais un remplacement silencieux.
3. **Régénération** (bâti procédural, réseau refait, import OSM) : les générateurs réutilisent l'`Id` de l'ancien
   élément qu'ils remplacent (même emprise à plus de 50 %) ; sinon ils écrivent la paire `ancien → nouveau` (ou
   `ancien → supprimé`) dans `carte/correspondances.json` (append-only, horodaté). `Monde` expose
   `correspondance(id) -> Correspondance` ; le serveur de jeu migre ses données au chargement d'une révision.
4. `Monde::empreinte_contenu()` : hachage du projet (déjà prévu pour la connexion).

### Autres compléments

- **Décor dynamique** : `objets_dynamiques_dans(aabb)` : instances `cassable` / `mobile`, `Id` stable, fiche
  `.objet.json` validée (bornes de `objets-dynamiques.md`). Le `Monde` reste immuable ; l'état « cassé » est une
  couche du serveur de jeu.
- **Quartiers** : `quartier_en(p) -> Option<QuartierMonde>` (Id, famille, densité, nom). Adresses : plus tard.
- **Souterrains et étages (ADR-008 du jeu)** : `sol_sous(p, y_max) -> Option<f64>` ; `rayon` et `murs_dans`
  incluent les volumes souterrains et les planchers des bâtiments (étape 2).
- **`nature_sol`** : enum `#[non_exhaustive]`, code `u8` stable (réseau, sauvegardes), jamais réutilisé :
  `Asphalte=1, Beton=2, Paves=3, Gravier=4, Terre=5, Herbe=6, Sable=7, Boue=8, Bois=9, Metal=10, EauPeuProfonde=11`
  (0 = inconnu). Neige : plus tard, avec la météo.
- **Marqueurs** : type (chaîne bornée), `Id` stable, lacet, propriétés clé / valeur bornées (32 au plus, 64 octets
  par clé, 256 par valeur).
- **Zones typées** (étape 2) : polygone, type, `Id` stable, propriétés bornées ; `zone_en(p)`, `zones_dans(aabb)` ;
  base : champ `zones` de `quartiers.json`. Polygones validés (fermés, sans auto-intersection, ≤ 4 096 sommets).
- PNJ : rien. Distribution de la carte au client : sujet du launcher.

## Étape 1 : ce qui est fait (2026-12-05)

API réelle (écarts avec la proposition ci-dessus en gras) :

- `Monde::ouvrir(dossier, &Options)`, `Monde::depuis_carte(&mut Carte, &Options)`. `Options` est vide pour l'instant
  (`#[non_exhaustive]`, `Default`) : collisions des modèles, racine et plafonds arrivent à l'étape 2.
- `hauteur(p)` : sol **affiché** (triangles de `Relief::hauteur_maillage`) ; hors carte, bord prolongé.
  `normale(p) -> [f64; 3]` (**pas de `Vec3`** : la crate n'exige pas Bevy) : normale du triangle sous `p`.
- `eau_en(p) -> Option<Eau>` : mer (niveau de la carte) et rivières (profil de l'eau, largeur du plan d'eau) ; la
  surface la plus haute l'emporte ; `Eau { genre: Mer | Riviere(Id), niveau, profondeur }`.
- `nature_sol(p) -> NatureSol`, dans l'ordre du rendu (`materiau_meteo.wesl`) : peinture manuelle (couverture
  ≥ 0,5), puis revêtement des routes (sans les marquages), puis terrain nu = **herbe** (seul matériau affiché hors
  revêtement aujourd'hui). Eau ≤ 0,5 m : `EauPeuProfonde` ; plus profond : nature du fond. Hors carte : `Inconnu`.
  **Codes ajoutés** : `Dalles = 12`, `PierreQuai = 13` (revêtements peints de `mcf_carte`), codes 0 à 11 inchangés.
- `adherence(p, mouillage)` : route ou herbe, mêlée à la peinture selon sa couverture (comme le rendu).
- `bloc_de(p) -> Option<BlocId>` (**`None` hors carte**, au lieu d'un bloc borné), `blocs_dans(a, b)`,
  `rectangle_bloc(b)` ; bloc = `BLOC_TERRAIN` échantillons (128 m sur la carte du jeu).
- Identifiants : `genre_id(id)`, `nb_ids()`, `correspondance(id) -> Present | Remplace { par, genre } | Supprime |
  Inconnu`. Un élément présent l'emporte sur une ancienne entrée de la table (annulation dans l'éditeur) ; un
  remplaçant final absent de la carte donne `Supprime`.
- Feature `vehicule` (par défaut) : `SolMonde { monde: Arc<Monde>, mouillage }` implémente `mcf_vehicule::Sol`
  (marche à pas de demi-maille puis dichotomie : un rayon qui traverse une butte n'est pas manqué).
- La conduite de l'éditeur passe par `SolMonde` (plus de fenêtre de terrain recopiée). Effet visible : adhérence de
  l'herbe 0,55 au lieu de 1,0 partout.

Changements dans `mcf_carte` :
- `Derive::terrain` devient `Arc<Relief>` : le monde partage le terrain final sans copie (256 Mo sur la carte de
  32 km au pas de 4 m) ; une retouche suivante le recopie une fois si un monde vit encore (copie à l'écriture).
- `Carte::derive_a_jour()` : lecture des dérivés sans recalcul.
- Lecture JSON : **clé en double refusée** dans tout objet (règle 2, fusion Git mal résolue), avant la lecture typée.
- `correspondances.json` : format `mcfcorrespondances` v1 (`correspondances.rs`), facultatif, validé (en-tête,
  ≤ 200 000 entrées, ≤ 16 Mo, horodatage, un seul remplacement par ancien `Id`, pas de boucle). Les générateurs ne
  l'écrivent pas encore (règle 3 : à faire avec le prochain générateur touché).
- Unicité **entre collections** (nœud, tronçon, ligne électrique, quartier, zone, contour, référence, marqueur,
  rivière, grotte, bâtiment, décor) et `Id` nul refusés à la construction du monde, pas à l'ouverture de la carte
  (l'éditeur ouvre toujours une carte ancienne).

Pas fait à l'étape 1 : `empreinte_contenu()` (fait ensuite, voir « B-01 » plus bas), tests de la règle 1
pour chaque opération de l'éditeur, index des rivières (parcours linéaire, peu de rivières aujourd'hui), objets des
calques `.mcfmap`.

Mesures brutes (carte du jeu, 32 × 32 km, pas de 4 m, profil dev `opt-level = 1`, Ryzen 7 3700X) :
`Carte::ouvrir` 128 s (existant de `mcf_carte`, 15 625 tuiles PNG : à mesurer en release, étape 5) ; dérivés
233 ms ; `Monde::depuis_carte` 68 ms ; 340 identifiants, aucun en double ; 4 176 triangles de route ;
160 000 requêtes hauteur + nature en 42 ms (0,27 µs par point). Commande : test ignoré `carte_du_jeu`
(`MCF_CARTE_JEU=<dossier>`).

## Étape 3, partie 1 : ce qui est fait (2026-12-06, PR #107)

- Module `mcf_monde::rendu` (feature `rendu`) : `maillage.rs` (maillages des morceaux, repris de
  `conception/scene.rs`) et `terrain.rs` (terrain grossier sur toute la carte + tuiles fines autour de l'œil, repris
  de `terrain_fin.rs`). **Écart avec la proposition** : pas encore de `McfMondePlugin` ni de `BlocMonde` ;
  `McfTerrainPlugin<S: SourceTerrain>` lit le terrain dans une ressource de l'hôte, qui signale les zones modifiées
  (`TerrainRendu::signaler`) et place l'œil (`TerrainRendu::oeil`). `MondeCharge(Arc<Monde>)` implémente
  `SourceTerrain` pour le jeu. Couches de rendu et matériau : `TerrainRendu::couches`, `TerrainRendu::materiau`.
- L'éditeur dessine sa 3D avec ce module et garde le Plan (stylisé, courbes de niveau, voile). Son matériau (météo +
  revêtement) se branche par `EmpriseTerrain` de chaque morceau.
- Preuve : captures avant / après identiques dans l'éditeur (vue large, ville, ras du sol, Plan) ; clippy
  `-D warnings` et tests de `mcf_monde` (avec et sans `rendu`) et de `mcf_editor` verts.

Partie 2 faite (B-04, section suivante). Texte d'origine : revêtement des routes et peinture du sol dans `mcf_monde::rendu` (tableaux de textures,
tampon des routes par tuile, carte de peinture, matériau `mcf_meteo::MateriauMeteo`), lus depuis `Monde` pour le jeu
et depuis la carte en cours d'édition pour l'éditeur. Grottes : à brancher quand `Monde` les porte (étape 2).

## Étape 3, partie 2 / B-04 : revêtement des routes et peinture du sol (2026-12-09)

- **Données** : `Monde` garde le dessin routier complet (marquages compris) ; `Monde::dessin_routes()`,
  `Monde::peinture()` et `Monde::manifeste()` le donnent au rendu. L'index de la nature du sol garde ses seuls
  triangles de chaussée (indices dans le dessin complet, aucune copie de plus).
- **Module `mcf_monde::rendu::revetement`** : code repris de l'éditeur (`sol_peint.rs`, `routes_peintes.rs`,
  `textures::mipmaps`), maintenant partagé. Tampon des routes d'une tuile (`tampon_routes`, plafond 16 Mio, refus
  explicite), image de peinture (`image_peinture`), tableaux de textures (`tableau_textures`), uniformes des
  couches (`uniformes_sol`). Le shader est celui de `mcf_meteo` (`MateriauMeteo`, `routes_peintes.wesl`) : le jeu et
  l'éditeur dessinent les routes avec le même code de bout en bout.
- **Jeu** : `McfRevetementPlugin` (avec `McfTerrainPlugin<MondeCharge>`, `mcf_meteo::McfMeteoPlugin` et
  `McfMateriauMeteoPlugin`). Toutes les tuiles sont faites une fois par monde (monde immuable). Chaque morceau de
  terrain passe au matériau météo de sa tuile dès son apparition. Réglages : `ReglagesRevetement` (dossier des
  textures, portée du dessin routier : 2 000 m comme l'éditeur).
- **Éditeur** : garde sa mise à jour incrémentale et le Plan ; il appelle les fonctions partagées (aucun
  changement de comportement attendu).
- **Nouvelle dépendance** : `mcf_monde` (feature `rendu`) → `mcf_meteo` (crate du dépôt, déjà dans l'arbre).
- **Exemple** : `cargo run -p mcf_monde --features rendu --example voir_monde -- <carte> --cible x,z --capture f.png`
  (carte en lecture seule, caméra fixe, capture puis sortie).

## Étape 4 / B-05 : bâti et décor (2026-12-09)

- **Données** (`mcf_monde`, sans rendu) : `Monde::batiments()`, `Monde::decor()` (par identifiant croissant),
  `Monde::fiche(id)` (fiches lues avec `Options::racine_modeles`, seulement celles de la carte),
  `Monde::fichier_decor(modele)` et `Monde::modeles_decor_absents()`. Nouvelle option `Options::racine_decor` :
  dossier qui porte `bibliotheque.json` et `bibliotheque/` (la disposition des `assets` de l'éditeur).
- **Module `mcf_monde::rendu::bati`** : pose (`rotation`, `placement_batiment`, `placement_decor`) et géométrie
  des blocs (`geometrie_bloc`, `teinte_facade`), reprises de l'éditeur (`modeles.rs`, `decor.rs`, `scene.rs`) et
  partagées : l'éditeur les appelle, aucun changement de comportement attendu.
- **Jeu** : `McfBatiPlugin` (avec `McfTerrainPlugin<MondeCharge>` et `mcf_meteo::McfMateriauMeteoPlugin`).
  - Blocs de tous les bâtiments, par cases de 512 m (un maillage de toits et un de murs par case), jusqu'à 4 500 m.
  - Modèles `.glb` des bâtiments modélisés jusqu'à 1 400 m, puis leur bloc (fondu de 200 m entre les deux).
  - Modèles du décor jusqu'à 600 m (fondu de 80 m).
  - Les modèles sont créés et retirés autour de l'œil du terrain, quand il change de case (200 m pour le bâti,
    100 m pour le décor), comme dans l'éditeur. Maillages `-col` cachés. Matériaux convertis par `mcf_meteo`.
  - Réglages : `ReglagesBati` (dossiers des modèles et des textures dans les assets de l'hôte, filtre des mesures).
- **Niveaux de détail** : un nœud `…_LOD1`, `…_LOD2` (jusqu'à `_LOD4`) prend sa bande de distance (bandes égales,
  fondu croisé de 10 %). Relevé du 2026-12-09 : 892 `.glb` dans les assets de l'éditeur, seulement deux modèles
  (les maisons Panics) ont un nœud `_LOD0`, aucun n'a de `_LOD1`. Donc aujourd'hui : distance de fin seule.
- **Pas encore dans le jeu** : enseignes personnalisées (l'éditeur dessine le texte avec egui) : le modèle garde son
  matériau d'origine.
- **Exemple** : `voir_monde --assets <dossier> --bati tout|aucun|fiche:<texte>` : compte les triangles (diagnostics
  de rendu, Vulkan et DX12), les maillages visibles et les maillages distincts visibles. Bevy ne compte pas les draw
  calls : les maillages visibles en sont une borne haute.
- **Modèle de permissions** : inchangé. `mcf_monde` lit la carte, la racine des modèles et la racine du décor ; il
  n'écrit rien. Le décor n'a pas de collision : il n'entre pas dans ce que le serveur fait autorité.
- **Menaces et mesures** :

| Menace | Mesure |
| --- | --- |
| Catalogue de la bibliothèque piégé (énorme, chemins hors du dossier) | fichier ordinaire, pas un lien, 8 Mio au plus ; validation de `mcf_carte::Bibliotheque` (bornes, `chemin_sur`) ; refus explicite du monde (`ErreurMonde::Decor`) |
| Modèle de décor qui sort du dossier (lien, jonction, `..`) | chaque segment sous `bibliotheque/` vérifié (pas un lien), chemin résolu confiné ; sinon le modèle est absent (listé), le monde s'ouvre |
| Modèle de décor absent ou inconnu | l'objet n'est pas affiché, l'identifiant est listé (`modeles_decor_absents`) : pas de refus, car le décor n'a pas de collision |
| `.glb` piégé chargé par Bevy pour l'affichage | même lecteur glTF de Bevy que l'éditeur ; les collisions ne passent jamais par lui (`mcf_monde::glb`, plafonné) |

- **Mesures brutes (2026-12-09, PC d'Aroun : Ryzen 7 3700X, RTX 3060 Ti, Vulkan ; `voir_monde` release, 19cff6092)** :
  carte du jeu, place de Kavala (`--cible -11145,8371 --recul 150 --hauteur 70`), image 600, moyenne des 120
  dernières images. Monde ouvert en 0,45 s ; 13 bâtiments (tous modélisés), 303 objets de décor (0 modèle absent).

| `--bati` | Temps d'image | Triangles | Maillages visibles (distincts) | Pic mémoire du processus |
| --- | --- | --- | --- | --- |
| `aucun` | 6,95 ms | 75 933 | 11 (11) | non mesuré |
| `tout` (13 modèles, 303 décors) | 9,22 ms | 354 760 | 1 295 (311) | 512 Mo (relevé toutes les 2 s, sans doute sous-estimé) |
| `fiche:panics` (4 maisons Panics) | 6,94 ms | 197 931 | 296 (144) | 1 955 Mo |

  Limite : 6,95 ms ≈ 144 images/s, la fréquence de l'écran (synchronisation verticale probable) : un coût sous ce
  plafond ne se voit pas (cas `aucun` et `fiche:panics`). Le pic de `tout` (512 Mo) est plus bas que celui de
  `fiche:panics` (1 955 Mo) qui en est une partie : le relevé toutes les 2 s a manqué le pic, chiffre peu fiable.
  Défaut corrigé pendant la mesure : textures `.jpg` du décor refusées sans la feature `jpeg` de Bevy (5f96701b4).

## B-01 : empreinte du contenu (2026-12-09, besoin B-01 du doc 26 du jeu)

- `mcf_carte::empreinte_dossier(dossier) -> EmpreinteContenu { sha256, fichiers, octets }` (module
  `mcf_carte::empreinte`, `sha2` déjà dans l'arbre). `hex()` / `Display` : 64 caractères hexadécimaux minuscules.
- Format v1, le même sur Windows et Linux : tous les fichiers du dossier sauf les dossiers de premier niveau
  `exports/` et `references/` (sans casse ASCII) et les fichiers du système (`Thumbs.db`, `desktop.ini`,
  `.DS_Store`) ; dossiers vides ignorés ; chemin relatif UTF-8 avec `/`, ordre des octets du chemin ; octets hachés :
  `b"mcfempreinte\0v1\0"` puis, par fichier, longueur du chemin (u64 LE), chemin, longueur du contenu (u64 LE),
  contenu. Valeur de référence calculée par un script indépendant et vérifiée par un test (PC Windows et CI Linux).
- Refus explicites : lien symbolique, nom non UTF-8 ou non portable, deux chemins qui ne diffèrent que par la casse,
  plus de 200 000 fichiers, plus de 8 niveaux, plus de 64 Gio, fichier modifié pendant la lecture. Lecture en flux.
- `Monde::ouvrir` (client, serveur) : empreinte calculée **avant et après** la lecture de la carte ; si elles
  diffèrent, `ErreurMonde::CarteModifiee` (éditeur qui enregistre en même temps). `Monde::empreinte_contenu()` :
  `Some` après `ouvrir`, `None` après `depuis_carte` (carte en mémoire, peut différer du disque).
- Condition de Boss (rien d'exclu n'est lu pour le jeu) : `Monde::ouvrir` passe par `Carte::ouvrir_pour_jeu`, qui ne
  touche pas `references/` (calques mis à part comme absents) ; `exports/` n'est lu par aucune ouverture. Test :
  pièges dans `references/` et `exports/` → `Carte::ouvrir` (éditeur) échoue, `Monde::ouvrir` réussit avec la même
  empreinte.
- L'empreinte sert à la **cohérence**, pas à la sécurité (doc 26 du jeu, § 3.2) : le protocole (message d'accueil)
  est côté jeu.

## B-02 : marqueurs de jeu (2026-12-09, besoin B-02 du doc 26 du jeu)

- `paysage.json` passe en **version 2** (v1 toujours lue) : `Marqueur` gagne `type` (champ Rust `genre`), `lacet_deg`
  et `proprietes`, bornés par `mcf_carte::paysage` (`MAX_TYPE` 32 octets, `MAX_PROPRIETES` 32, `MAX_CLE` 64 octets,
  `MAX_VALEUR` 256 octets, identifiants sûrs, pas de caractère de contrôle, lacet dans [0 ; 360[). Refus explicite au
  chargement, jamais de troncature. Une v1 qui porte ces champs est refusée.
- `Monde::marqueurs() -> &[MarqueurMonde]` (ordre des `Id`) et `Monde::marqueurs_de_type(genre)`. `MarqueurMonde` :
  `id`, `genre`, `nom`, `position`, `altitude` (sol affiché, comme `hauteur`), `lacet_deg`, `proprietes`,
  `propriete(clé)`, `direction()` (avant dans le plan `(x, z)`).
- Types proposés par l'éditeur : `mcf_carte::paysage::TYPES_CONNUS` (`apparition_joueur`, `comptoir`, `garage`) ;
  un autre identifiant sûr reste accepté (mods). Le sens des propriétés (`magasin`, `batiment`, `pnj` du comptoir)
  appartient au jeu.
- Éditeur : inspecteur du marqueur, partie « Jeu » : type, lacet, propriétés (modifier, retirer, ajouter ; pour un
  comptoir, boutons `+ magasin`, `+ batiment`, `+ pnj`). Chaque changement est une transaction validée (annulable).

## B-08 : quartiers et zones typées (2026-12-09, besoin B-08 du doc 26 du jeu)

- `quartiers.json` passe en **version 2** (v1 toujours lue) : `nom` facultatif (64 caractères au plus) sur les îlots
  affectés et les zones libres ; `type` et `proprietes` sur les zones libres, avec les bornes des marqueurs
  (validateurs communs `mcf_carte::paysage::valider_genre`, `valider_proprietes`, `valider_nom_facultatif`). Une v1
  qui porte ces champs est refusée. Contours : règles existantes (500 sommets au plus, polygone simple, dans la carte),
  plus strictes que les 4 096 sommets prévus le 2026-12-05.
- `Monde::quartier_en(p) -> Option<&QuartierMonde>` : le **plus petit** contour qui contient `p` (une zone libre
  dessinée dans un îlot l'emporte sur l'îlot ; à aire égale, le plus petit `Id`). Îlot affecté : contour de l'îlot
  qui contient le repère, sur les axes des rues ; une affectation dont l'îlot n'existe plus est ignorée (comme le
  lotissement). `QuartierMonde` : `id`, `origine` (`Ilot` / `ZoneLibre`), `famille`, `densite`, `nom`, `genre`,
  `proprietes`, `contour`, `bornes`.
- Zones typées = zones libres avec un `type` : `Monde::zones_en(p)` et `Monde::zones_dans(a, b)` (par `Id`).
  `Monde::quartiers()` : tous les quartiers.
- Index en grille de 256 m (`CELLULE_QUARTIERS_M`) : une requête ne teste que les quartiers de sa cellule. Mémoire
  bornée contre une carte piégée : un quartier de plus de 64 cellules (`MAX_CELLULES_PAR_QUARTIER`), ou au-delà de
  2 097 152 entrées (`MAX_ENTREES_GRILLE`), va dans une liste « grands » testée à chaque requête ; un îlot ne garde
  que sa première affectation (plus petit `Id`).
- Éditeur : inspecteur du quartier, champs « Nom » et, pour une zone libre, « Type de jeu ». Propriétés des zones :
  pas encore de saisie dans l'éditeur (le format et le monde les portent déjà).

## B-07 : graphe des piétons (2026-12-09, besoin B-07 du doc 26 du jeu, consigne de Boss)

But : le jeu fait marcher ses promeneurs (agents en 1D, doc 26 § 4.2 et § 6.2) sur un graphe que le moteur dérive
du réseau. Le serveur et le client construisent **le même graphe** depuis les mêmes fichiers.

### Périmètre de la v1 (accord de Boss)

- **Dans la v1** : trottoirs des deux côtés des tronçons dont le profil a des trottoirs revêtus (la même règle que
  le dessin des routes, `mcf_carte::routes_peintes::a_trottoir` : ruelle, rue, avenue par défaut) ; coins de
  trottoir aux carrefours ; passages piétons ; plus court chemin ; tirage d'une destination depuis une graine.
- **Hors de la v1** : places et zones piétonnes, sentiers (`sentier`), accotements (route de campagne), requêtes par
  bloc, mobilier du trottoir (lampadaires, bancs : l'évitement local du jeu, B-11, s'en charge).

### Construction

- **Trottoir** : le milieu de chaque trottoir, décalé de `chaussée / 2 + côté / 2` de l'axe rogné du tronçon
  (`mcf_geo::decaler`, mêmes points que l'axe). Un nœud au plus tous les [`PAS_TROTTOIR_M`] = 10 m (subdivision des
  longs segments droits, pour que le Y suive la pente).
- **Y d'un nœud** : profil en long du tronçon (`AltitudesReseau`, lien E-8) à l'abscisse du point, plus le dévers
  au départ d'un carrefour incliné. Sans profil : hauteur du terrain final.
- **Coins** : à chaque nœud du réseau, les bras sont triés par angle de leur direction sortante (`libm::atan2`, puis
  `Id` du tronçon). Entre deux bras voisins qui ont tous les deux des trottoirs, une arête relie les deux bouts de
  trottoir qui se font face. Si la corde touche une chaussée, le coin suit un arc autour du centre (ronds-points) ;
  si l'arc la touche aussi, le coin est retiré et compté. Un bras sans trottoir coupe le coin : aucun piéton ne
  longe une route de campagne ou une autoroute.
- **Passages** : à un carrefour d'au moins 3 bras (ou un rond-point), chaque bras à trottoirs reçoit un passage à sa
  coupe, d'un trottoir à l'autre. Au bout d'une impasse (1 bras), un passage relie les deux trottoirs.
- **Règle de la chaussée** : seules les arêtes `Passage` peuvent couper une chaussée. Toute autre arête qui coupe la
  chaussée d'un tronçon (sentiers exclus) ou d'un carrefour, à moins de 2 m de son altitude (un pont au-dessus ne
  compte pas), est retirée et comptée (`BilanPietons::retirees_chaussee`).
- **Bâti** : aucune arête ne coupe l'empreinte d'un bâtiment de la carte (test 2D) ; une arête qui la coupe est
  retirée et comptée (`BilanPietons::retirees_bati`).
- **Déterminisme** : ordre fixe (tronçons et nœuds dans l'ordre des `Id`), seulement `+ − × / sqrt` et `libm`.
  Valeur de référence du graphe (forme canonique, indépendante des `Id`) vérifiée par un test.

### API (sans rendu)

```rust
impl Monde { pub fn pietons(&self) -> &GraphePietons; }
impl GraphePietons {
    pub fn noeuds(&self) -> &[[f64; 3]];                 // [x, y, z], indice = numéro de nœud
    pub fn aretes(&self) -> &[AretePieton];              // a, b, longueur_m (3D), genre, troncon, carrefour
    pub fn aretes_de(&self, n: u32) -> impl Iterator<Item = u32>;
    pub fn chemin(&self, de: u32, vers: u32, longueur_max_m: f64) -> Option<Chemin>; // A*, borné
    pub fn destination(&self, depart: u32, graine: u64, rayon_m: f64) -> Option<u32>;
    pub fn bilan(&self) -> &BilanPietons;
}
```

- `GenreArete` : `Trottoir`, `Coin`, `Passage`. Les numéros de nœud et d'arête valent pour **ce** monde seulement
  (une retouche de la carte les change) ; le serveur et le client les partagent parce qu'ils lisent les mêmes
  fichiers (empreinte B-01).
- `chemin` : A* (heuristique : distance 3D, admissible), arrêt au-delà de `longueur_max_m` : le coût d'un appel est
  borné par le jeu. Égalités départagées par le numéro de nœud.
- `destination` : nœuds à moins de `rayon_m` de chemin, triés par numéro, départ exclu ; choix par SplitMix64 de la
  graine. Même graine, même départ, même monde → même destination.

### Modèle de permissions

Comme le reste de `mcf_monde` : lecture seule, aucune donnée de joueur. Le graphe est une donnée publique de la
carte (le client l'a aussi). Le serveur reste seul juge des positions des agents (doc 26, option B) : le graphe ne
décide de rien, il répond à des requêtes.

### Menaces et mesures

| Menace | Mesure |
| --- | --- |
| Carte piégée qui fait exploser le graphe (réseau énorme, segments très longs) | plafonds `LimitesPietons` (nœuds, arêtes, longueur totale, entrées des index) vérifiés **pendant** la construction : refus explicite `ErreurMonde::Pietons`, jamais de troncature |
| Bâtiment géant (empreinte sur toute la carte) qui gonfle l'index | au-delà de 1 024 cases, liste « grands » testée à chaque arête, plafonnée (refus au-delà) |
| Requête coûteuse (chemin sur toute la carte, appelé par 1 000 agents) | `chemin` et `destination` bornés par une longueur donnée par le jeu ; numéros hors du graphe → `None` |
| Piéton sur la chaussée hors passage (agent écrasé, désordre) | règle de la chaussée ci-dessus, vérifiée à la construction et par un test sur `carte_de_test` (oracle indépendant : nature du sol) |
| Serveur et client qui divergent | ordre fixe, `libm`, valeur de référence ; numéros liés à l'empreinte du contenu (B-01) |

### Critère de fin

CI verte ; tests sur `carte_de_test` : chemin trouvé entre deux trottoirs opposés par un passage, aucune arête qui
traverse un bâtiment, aucun segment hors passage sur la chaussée (nature du sol `Asphalte`), déterminisme (valeur
de référence), plafonds refusés, chemin borné. Mesures de temps et de mémoire sur la carte du jeu : **pas faites**
(aucun créneau de compilation locale) ; à faire au prochain créneau.

## B-06 : graphe de circulation (2026-12-09, besoin B-06 du doc 26 du jeu, consigne C-2026-12-09-E1 de Boss)

But : le jeu fait rouler ses véhicules PNJ (agents de voie en 1D, doc 26 § 5 et § 6.2) sur des voies que le moteur
dérive du réseau. Le serveur et le client construisent **le même graphe** depuis les mêmes fichiers. Le graphe ne
simule rien : il dit où sont les voies, quels mouvements sont permis aux carrefours et qui a la priorité.

### Périmètre de la v1

- **Dans la v1** : voies par sens (défauts par classe, sens unique et nombre de voies lus dans la carte s'ils y
  sont), courbe 3D de chaque voie, mouvements permis aux carrefours (droite, tout droit, gauche, demi-tour au bout
  d'une impasse ou sur un rond-point) avec leur courbe, priorité par classe et par propriété de nœud, rattachement
  des feux (`feu_tricolore` du décor) à un nœud, `Id` de voie stable, requêtes « voie la plus proche » et « voies
  d'un bloc », plafonds.
- **Hors de la v1** : voies de l'anneau d'un rond-point (un mouvement traverse l'anneau en un arc), voies de
  tourne-à-gauche dédiées, interdictions de tourner posées à la main, stationnement, cycle des feux (le jeu le
  calcule depuis l'heure du monde et l'`Id` du nœud, doc 26 § 5.1 ; le moteur donne seulement les phases),
  saisie du sens unique, du nombre de voies et de la règle de nœud dans l'éditeur (le format les porte déjà).

### Données de la carte (ajouts au format `reseau.json`, version inchangée)

Champs facultatifs, absents par défaut : un fichier écrit avant B-06 se lit tel quel et un réseau sans ces champs
s'écrit à l'octet près comme avant (empreinte B-01 inchangée).

| Champ | Où | Valeurs | Défaut |
| --- | --- | --- | --- |
| `sens_unique` | tronçon | `true` : circulation de `de` vers `vers` seulement | `false` |
| `voies` | tronçon | voies par sens (au total si sens unique), 1 à `MAX_VOIES_PAR_SENS` = 4 | défaut de la classe |
| `regle` | nœud | `stop`, `cedez` | règle par défaut (classes) |

Validation stricte (`Reseau::valider`) : `voies` hors bornes → carte refusée ; règle inconnue → refus de serde.
Une scission de tronçon garde `sens_unique` et `voies` sur les deux moitiés.

### Défauts par classe (`ReglesClasse`, dans `Options::circulation.regles`, à revoir avec Game : G-58)

Les plafonds sont dans `Options::circulation.limites` (`LimitesCirculation`).

| Classe | Voies par sens | km/h | Rang de priorité |
| --- | --- | --- | --- |
| `sentier` | 0 (aucune circulation) | — | 0 |
| `chemin_terre` | 1 | 30 | 1 |
| `ruelle` | 1 | 30 | 2 |
| `rue` | 1 | 50 | 3 |
| `route` | 1 | 80 | 4 |
| `avenue` | 2 | 50 | 5 |
| `voie_rapide` | 2 | 90 | 6 |
| `autoroute` | 2 | 130 | 7 |

Les valeurs du doc 26 (ruelle 30, voie rapide 90) sont reprises ; les autres sont des propositions d'Engine.

### Construction

- **Voies** : circulation à droite. Pour chaque tronçon d'une classe à voies, `n` voies par sens ; largeur d'une
  voie = (chaussée − terre-plein) / voies au total. Rang 0 = la voie la plus à droite (côté trottoir). Courbe = axe
  rogné du tronçon dans le sens de marche, décalé à droite (`mcf_geo::decaler`) ; un point au plus tous les
  `PAS_VOIE_M` = 10 m sur les longs segments ; Y = profil en long + dévers (même calcul que les trottoirs de B-07).
  Sens unique : `n` voies, toutes de `de` vers `vers`, réparties sur toute la chaussée.
- **Mouvements** : à chaque nœud, les bras sont triés par angle (même tri que B-07). Pour chaque bras entrant et
  chaque autre bras sortant, le virage est classé sans trigonométrie (produit scalaire et produit vectoriel des
  directions) : |angle| ≤ 45° → tout droit, sinon droite ou gauche. Nœud de 2 bras : tout droit. Voies reliées :
  droite = rang 0 → rang 0 ; gauche = dernier rang → dernier rang ; tout droit et demi-tour = rang `k` → rang `k`
  pour `k` jusqu'au plus grand des deux nombres de voies, ramené au dernier rang de chaque côté (aucune voie orpheline
  quand le nombre de voies change, ni au bout d'une impasse à plusieurs voies).
  Demi-tour : seulement si le bras entrant n'a aucune autre sortie (impasse, route qui finit sur un sentier, sens
  unique), et sur un rond-point.
- **Courbe d'un mouvement** : courbe de Bézier cubique de la fin de la voie entrante au début de la voie sortante,
  tangente aux deux voies (points de contrôle à 0,4 × la corde), 4 à 32 points ; Y linéaire entre les deux bouts.
  Rond-point : arc autour du centre, au milieu de l'anneau, dans le sens de l'anneau (sens inverse des aiguilles
  d'une montre vu de dessus, nord en haut), `libm` pour les angles.
- **Priorité** (par bras entrant, copiée sur ses mouvements), dans cet ordre :
  1. feux rattachés au nœud → `Feu { phase }` ; les bras à peu près opposés (écart > 135°) ont la même phase ;
  2. rond-point → `Cede` à l'entrée (l'anneau est prioritaire) ;
  3. nœud de 1 ou 2 bras → `Prioritaire` ;
  4. règle `stop` (ou `cedez`) : les bras de classe inférieure à la plus haute classe du nœud ont `Stop` (ou `Cede`) ;
     si tous les bras ont la même classe, `stop` donne `Stop` partout et `cedez` revient à la priorité à droite ;
  5. sinon, par classe : les bras de la plus haute classe sont `Prioritaire` s'ils sont 1 ou 2, `PrioriteADroite`
     s'ils sont 3 ou plus ; les autres bras ont `Cede`. Tous de même classe : `PrioriteADroite` partout.
- **Feux** : un objet de décor dont le modèle est `feu_tricolore` (ou commence par `feu_tricolore_`) est rattaché au
  nœud de 3 bras ou plus le plus proche, à moins de `RAYON_FEU_M` = 30 m (égalité : plus petit `Id`). Sinon, il
  est compté orphelin dans le bilan, sans erreur.
- **Voie orpheline** : voie sans mouvement entrant ou sans mouvement sortant ; comptée dans le bilan (le critère
  sur la carte du jeu est 0).
- **Déterminisme** : ordre fixe (tronçons, nœuds et objets dans l'ordre des `Id`), seulement `+ − × / sqrt` et
  `libm`. Valeur de référence du graphe (forme canonique, indépendante des `Id`) vérifiée par un test.

### Code partagé avec B-07 (module `commun`)

Bras des nœuds et tri par angle, points d'une ligne décalée avec son Y (profil en long, dévers, terrain), index en
grille d'éléments englobés (polygones des piétons, segments des voies, nœuds pour les feux), petites fonctions de
géométrie. Le graphe des piétons garde sa valeur de référence (même calcul, au bit près).

### API (sans rendu)

```rust
impl Monde { pub fn circulation(&self) -> &GrapheCirculation; }
pub struct VoieId { pub troncon: Id, pub sens: Sens, pub rang: u8 }    // stable : ne dépend que de la carte
impl GrapheCirculation {
    pub fn voies(&self) -> &[Voie];               // id, classe, de, vers, largeur_m, vitesse_m_s, points, longueur_m
    pub fn voie(&self, id: VoieId) -> Option<u32>;
    pub fn mouvements(&self) -> &[Mouvement];     // de, vers (voies), noeud, genre, priorite, points, longueur_m
    pub fn sortants(&self, voie: u32) -> impl Iterator<Item = u32>;   // mouvements qui partent de la voie
    pub fn entrants(&self, voie: u32) -> impl Iterator<Item = u32>;
    pub fn carrefour(&self, noeud: Id) -> Option<&CarrefourCirculation>; // regle, feux, phases, priorité par bras
    pub fn carrefours(&self) -> impl Iterator<Item = &CarrefourCirculation>; // ordre des `Id`
    pub fn voie_proche(&self, p: [f64; 3], rayon_m: f64) -> Option<VoieProche>; // voie, abscisse_m, distance_m
    pub fn voies_du_bloc(&self, bloc: BlocId) -> &[u32];
    pub fn bilan(&self) -> &BilanCirculation;
}
impl Voie { pub fn point_a(&self, abscisse_m: f64) -> [f64; 3]; }
```

- Les numéros de voie et de mouvement valent pour **ce** monde (une retouche de la carte les change) ; `VoieId` ne
  change pas tant que le tronçon et son nombre de voies ne changent pas.
- `voie_proche` : distance 3D (un pont et la route dessous restent distincts), rayon borné à
  `RAYON_PROCHE_MAX_M` = 256 m ; égalité : plus petit numéro de voie.

### Modèle de permissions

Comme le reste de `mcf_monde` : lecture seule, aucune donnée de joueur. Le graphe est une donnée publique de la
carte (le client l'a aussi). Le serveur reste seul juge des positions des agents (doc 26, option B) : le graphe ne
décide de rien, il répond à des requêtes. Les nouveaux champs de la carte sont écrits par l'éditeur seulement.

### Menaces et mesures

| Menace | Mesure |
| --- | --- |
| Carte piégée qui fait exploser le graphe (réseau énorme, `voies` énorme, segments très longs) | `voies` borné à 4 par la validation de `mcf_carte` ; plafonds `LimitesCirculation` (voies, mouvements, points, longueur totale, entrées des index) vérifiés **pendant** la construction : refus explicite `ErreurMonde::Circulation`, jamais de troncature |
| Champ inconnu ou règle inconnue dans `reseau.json` | `deny_unknown_fields` et énumération fermée : refus à la lecture |
| Requête coûteuse (voie la plus proche appelée par 1 000 agents) | rayon borné (256 m, au plus 17 × 17 cases de 32 m) ; numéros hors du graphe → `None` ou liste vide |
| Feu posé n'importe où (loin de tout carrefour) | rattachement borné à 30 m, sinon orphelin compté ; aucun effet sur les voies |
| Serveur et client qui divergent | ordre fixe, `libm`, valeur de référence ; `VoieId` tiré de la carte, numéros liés à l'empreinte du contenu (B-01) |

### Critère de fin

CI verte ; tests : carrefour en T de `carte_de_test` et carrefour en X d'une petite carte (mouvements attendus,
priorités), même graphe avec des `Id` neufs (valeur de référence), plafonds refusés, sens unique et nombre de voies
lus dans la carte, feu rattaché, voie la plus proche, voies d'un bloc. Test ignoré `carte_du_jeu_circulation`
(0 voie orpheline, temps de construction) : **pas lancé** (aucun créneau de compilation locale) ; à faire au
prochain créneau.
