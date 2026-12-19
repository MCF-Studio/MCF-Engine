# Destruction du décor — audit (lot 0) et plan du lot 1

État : **lot 0 fait (audit, sans build), lot 1 proposé, pas codé**. Consigne C-2026-12-19-F1 (Boss). Session Fable,
branche `fable/destruction`, base `2e065abc5`.

Documents liés :
- Mandat d'Aroun (copie inchangée) : [`destruction-mandat-aroun.md`](destruction-mandat-aroun.md).
- Décision d'Aroun du 2026-12-05, qui **prime** sur le mandat : [`objets-dynamiques.md`](objets-dynamiques.md).
- Collisions des véhicules : [`vehicule-collisions.md`](vehicule-collisions.md). Monde : [`mcf-monde.md`](mcf-monde.md).

Ce document étend `objets-dynamiques.md`. Il ne le contredit pas. Chaque écart avec le mandat est écrit au § 3,
avec une proposition. Aucune mesure n'est faite dans ce lot : le § 8 dit ce qui reste à mesurer.

## 1. Cartographie du dépôt (`fichier:ligne`, base `2e065abc5`)

Chemins relatifs à `mcf/crates/`.

### 1.1 Versions et moteur physique

| Sujet | Constat | Preuve |
|---|---|---|
| Bevy | 0.20.1, fork local, dépendance par chemin | `mcf/Cargo.toml:18` |
| wgpu, naga | 30.0.2 | `mcf/Cargo.lock` (`name = "wgpu"`, `name = "naga"`) |
| Réseau | lightyear 0.31.0, features `std`, `replication`, `netcode`, `udp`, `crossbeam` | `mcf_network/Cargo.toml:20-26` |
| Rapier | absent du dépôt | aucune entrée dans `Cargo.lock` ni dans les `Cargo.toml` |
| avian | **dans `Cargo.lock` seulement** (`avian2d`, `avian3d` 0.8.0, `parry3d` 0.31.1), tiré par les crates facultatives `lightyear_avian*`. Aucune crate MCF ne l'active : pas compilé | `mcf/Cargo.lock:602`, `:631`, `:4847`, `:4873` ; aucun `avian` dans `crates/*/Cargo.toml` |
| Physique | la nôtre : `mcf_vehicule` (véhicules, chocs), `mcf_monde` (collisions du monde), `mcf_navire`, `mcf_vol` | § 1.2, § 1.3 |

Le mandat cite Rapier (§ 2, § 4). Il ne s'applique pas : il n'y a pas d'événement de solveur à lire. La seule
source d'impulsions est `ChocVehicule`.

### 1.2 Pas fixe, physique et chocs (`mcf_vehicule`)

| Sujet | Constat | Preuve |
|---|---|---|
| Pas fixe | simulation dans `FixedUpdate`, ensemble `SimulationVehicules` | `mcf_vehicule/src/lib.rs:93-109` |
| Sous-pas | 1/500 s, nombre calculé par pas fixe | `mcf_vehicule/src/physique.rs:23`, `:1191` |
| Serveur du moteur | squelette : 30 ticks/s (`MCF_TICK_RATE`), aucune simulation, aucun réseau, aucun monde chargé. `Time<Fixed>` n'est pas réglé (défaut de Bevy : 64 Hz) | `mcf_server/src/main.rs:13`, `:39-52` |
| Entrée commune | `avancer_monde(dt, entrees, sol)` : tri par identifiant, mêmes sous-pas pour tous, ordre fixe | `mcf_vehicule/src/physique.rs:1181-1236` |
| Monde vu par le véhicule | trait `Sol` : `lancer` (terrain) et `plans_contre_boite` (décor solide, 16 plans au plus, tri par `id`) | `mcf_vehicule/src/sol.rs:45-57` ; plafond `physique.rs:48` |
| Obstacle du décor | `PlanDecor { point, normale, adherence, id: u64 }` : **masse infinie**, rien ne cède | `mcf_vehicule/src/sol.rs:33-42` |
| Résolution | impulsions, 4 passes, restitution 0,1, frottement 0,6 | `mcf_vehicule/src/physique.rs:56-61`, `:1512` |
| Événement de choc | `ChocVehicule { point, normale, impulsion_ns, autre }`, le plus fort du pas fixe, par obstacle ; `AutreChoc::{Decor(u64), Vehicule(u64)}` ; message ECS `ChocSimule` | `mcf_vehicule/src/physique.rs:272-293`, `:1238-1281` ; `lib.rs:122-128` |
| Déterminisme | empreinte bit à bit `0x681c4d39dcf556bc` sur Windows ; Linux **non mesuré** | `mcf/docs/vehicule-collisions.md` § 9 |
| Coût mesuré | 23,6 µs par véhicule et par pas fixe (release, un passage) | `mcf/docs/vehicule-collisions.md` § 9 |
| Pièces, dégâts | aucun système de dégâts, aucune pièce détachable, aucun corps rigide libre | recherche de `cassable`, `MORCEAU_<n>`, `objet.json`, `ObjetCasse` : 0 résultat dans `mcf/crates` |

### 1.3 Collisions du monde (`mcf_monde`)

| Sujet | Constat | Preuve |
|---|---|---|
| Monde | **immuable** après construction, partagé par `Arc<Monde>` | `mcf_monde/src/vehicule.rs:18-23` ; `mcf/docs/mcf-monde.md:488-490` |
| Index | triangles `f64` par bloc puis cellule de 16 m ; sources : terrain, grottes, bâti en bloc, `-col` fixes des bâtiments modélisés | `mcf_monde/src/collisions.rs:1-14`, `:37` |
| Requêtes | `sol_sous`, `rayon`, `collisions_bloc`, `portes` | `mcf_monde/src/monde.rs:664`, `:683`, `:705`, `:724` |
| Source `Decor(Id)` | déclarée, **jamais produite** | `mcf_monde/src/collisions.rs:146` (seule autre occurrence : clé de tri `:1840`) |
| Décor | **aucune collision** : « le décor n'a pas de collision » | `mcf_monde/src/decor.rs:5-9` ; `mcf/docs/mcf-monde.md:612` ; étape b « pas fait » `mcf-monde.md:422` |
| Vitres | **vitres = murs** (décision de Boss, 2026-12-10) : les primitives en verre d'un bâtiment deviennent des triangles fixes de l'index | `mcf_monde/src/glb.rs:9-13`, `:184` ; test `mcf_monde/src/tests.rs:1712` |
| Portes | modèle à suivre pour une pièce à état : une boîte orientée par porte, hors de l'index fixe, état tenu par le jeu | `mcf_monde/src/portes.rs:60-71`, `:292` ; `mcf_monde/src/vehicule.rs:57-79` |
| Lecteur glTF | lecteur maison borné (pas la crate `gltf`), plafonds `LimitesGlb` | `mcf_monde/src/glb.rs:1-26`, `:57-91` |
| Sol des véhicules | `SolMonde` : terrain et sols par `Monde::rayon`, portes par `plans_contre_boite`. Murs des bâtiments : fournis par le jeu, pas par le moteur | `mcf_monde/src/vehicule.rs:138-176` |

### 1.4 Placement des objets (`mcf_carte`)

| Sujet | Constat | Preuve |
|---|---|---|
| Objet posé | `ObjetDecor { modele, position, cap_deg, echelle, decalage_y_m, tangage_deg, roulis_deg, verrou }` | `mcf_carte/src/decor.rs:46-71` |
| Fichier | `decor/c_<x>_<z>.json`, format `mcfdecor` v1, 500 000 objets au plus, champs inconnus refusés | `mcf_carte/src/decor.rs:1-31`, `:127-136` |
| Identité | `Id` : 64 bits aléatoires, 16 caractères hexadécimaux, stable à l'édition, unicité vérifiée au chargement | `mcf_carte/src/ids.rs:10-14` ; `mcf/docs/mcf-monde.md:471-484` |
| Catalogue | `Objet { id, nom, fichier, mots }` : **aucune classe, aucune fiche physique** | `mcf_carte/src/bibliotheque.rs:73-85` |
| Pose | `Carte::poser_objet(modele, position, cap_deg)` | `mcf_carte/src/carte.rs:2241` |
| Axe avant | décor : avant du modèle = **+Z** | `mcf_carte/src/decor.rs:53` |
| Fiche `.objet.json` | **absente du code** (décidée, pas codée) | `objets-dynamiques.md` § 2 |
| Monde | `Monde::decor()`, `Monde::fichier_decor(modele)` : données pour le rendu seulement | `mcf_monde/src/monde.rs:529`, `:556` |

### 1.5 Réseau (`mcf_network`, `mcf_server`)

| Sujet | Constat | Preuve |
|---|---|---|
| État | P0, preuve de concept ; le protocole du moteur est une scène de cubes | `mcf_network/src/lib.rs:3-6` ; `mcf_network/src/protocole.rs:1-52` |
| Règles | seuls les types enregistrés circulent ; identifiant réseau à nous ; le client envoie des demandes | `mcf_network/src/protocole.rs:3-6` |
| Canal fiable | `CanalEvenements`, ordonné et fiable | `mcf_network/src/protocole.rs:15-16`, `:40-44` |
| Pertinence | grille XZ, paliers 32 / 96 / 250 m, périodes 1 / 3 / 6, caché au-delà ; par entité (`PointPertinence`) | `mcf_network/src/pertinence.rs:1-22`, `:54-77` |
| Quantification | `PositionReseau` (7 octets) | `mcf_network/src/quantification.rs:21` |
| Manques | pas de prédiction, pas d'interpolation (features de lightyear non activées) | `mcf_network/Cargo.toml:15-16` |
| Serveur du jeu | hors de ce dépôt (`G:\MCF-Remember-this-life`, protocole du jeu). **Non audité** : zone de Game | `mcf/docs/orchestre.md` (G-28, protocole v10) |

### 1.6 Lumières des lampadaires

| Sujet | Constat | Preuve |
|---|---|---|
| `SOCK_LUMIERE` | **absent du code**. Seul `SOCK_LUMIERE_ATTERRISSAGE` existe (hélicoptère) | `mcf_vol/src/rendu.rs:221` |
| Lampes du décor | table codée en dur dans l'**éditeur** : 6 modèles, positions mesurées sur les `.glb` (les `.glb` n'ont ni lumière ni émissif) | `mcf_editor/src/conception/lampes.rs:1-12`, `:50-102` |
| Pose | lumières enfants du modèle, `LumiereLocale` + `AllumageDeNuit::Lampadaire`, fondu 80 → 120 m | `mcf_editor/src/conception/lampes.rs:116-188` ; appel `mcf_editor/src/conception/decor.rs:280` ; commit `88905abdd` |
| Gestion | `LumiereLocale`, `BudgetOmbres` (2 / 4 / 8 ombres), allumage de nuit | `mcf_ambiance/src/lumieres.rs:146-160`, `:214-245`, `:273-282` |
| Chemin du jeu | `McfBatiPlugin` ne pose **aucune** lampe sur le décor | `mcf_monde/src/rendu/bati.rs:1027-1039` (aucun appel de lampe) |

### 1.7 Rendu par lots et instances

| Sujet | Constat | Preuve |
|---|---|---|
| Streaming | `Flux` + `Index`, chunks de 128 m, file triée par distance | `mcf_monde/src/flux.rs:1-17` |
| Décor du jeu | une scène glTF par objet posé, créée et retirée autour de l'œil ; 32 créations et 1 ms par image au plus ; fin à 600 m | `mcf_monde/src/rendu/bati.rs:953-957`, `:962-1045`, `:1057-1080` ; `mcf_monde/src/rendu/bati.rs:60` |
| Fusion | par fichier `.glb`, les primitives de même matériau sont **fusionnées** en un maillage. Les instances partagent les maillages : Bevy les regroupe en lots sur le GPU | `mcf_monde/src/rendu/fusion.rs:1-36` |
| Frontières | nœuds gardés à part : `-col`, extras glTF, ouvrants, `…_LOD<n>`, `PHARE_*`, racine. **`MORCEAU_<n>`, `SOCLE`, `SOCK_*` n'y sont pas** : ils sont fusionnés dans l'objet entier | `mcf_monde/src/rendu/fusion.rs:16-22`, `:447` |
| Nœuds | `NoeudModele(indice)` sur chaque entité de nœud : une pièce se retrouve par son indice glTF | `mcf_monde/src/rendu/bati.rs:1142-1209` |
| Lots instanciés | `LotInstances` : végétation lointaine seulement, pas le décor | `mcf_monde/src/rendu/instances.rs:1-19` |

## 2. Chemin d'un lampadaire, de l'éditeur au GPU

1. **Éditeur.** Aroun choisit `street_lamp_single_arm6m` dans la bibliothèque (`mcf_editor/assets/bibliotheque.json`).
   `Carte::poser_objet` crée un `ObjetDecor` avec un `Id` neuf (`mcf_carte/src/carte.rs:2241`, `ids.rs:31`).
2. **Disque.** `Ctrl+S` écrit `decor/c_<x>_<z>.json` (`mcf_carte/src/decor.rs:127-150`). Le fichier porte le modèle, la
   pose et l'`Id`. Il ne porte ni classe, ni masse, ni lumière.
3. **Monde (client et serveur).** `Monde::ouvrir` lit la carte. Le lampadaire est dans `Monde::decor()`
   (`mcf_monde/src/monde.rs:529`). Il n'entre pas dans l'index des collisions (`mcf_monde/src/decor.rs:5-9`).
4. **Serveur.** Aucune entité, aucun collider, aucun état. Un véhicule traverse le lampadaire.
5. **Client, entité.** `synchroniser` crée une racine quand le chunk entre dans le rayon : `placement_decor` donne la
   transformation, `ModeleAFusionner` charge le `.glb` (`mcf_monde/src/rendu/bati.rs:1027-1039`, `:121-129`).
6. **Client, GPU.** La fusion fait un maillage par matériau, partagé par toutes les poses du fichier
   (`mcf_monde/src/rendu/fusion.rs:8-13`). Bevy dessine ces maillages par lots. `VisibilityRange` coupe l'objet à la
   fin de sa catégorie.
7. **Lumière.** Dans l'éditeur seulement : `lampes::poser` ajoute un `SpotLight` enfant
   (`mcf_editor/src/conception/lampes.rs:121`). Dans le chemin du jeu : aucune lumière.

Qui possède quoi aujourd'hui :

| Donnée | Propriétaire |
|---|---|
| Transformation | la carte (`ObjetDecor`), recopiée par `placement_decor` côté client |
| Collider | personne |
| Émission lumineuse | la table de l'éditeur (`lampes.rs`) ; rien dans le jeu |
| Copie distante | aucune : l'objet disparaît à 600 m, sans proxy |

Coût du quartier intact : **non mesuré** dans ce lot (pas de build). Référence existante : E3
(`mcf/docs/mesures/2026-12-15-e3-apres.md`).

## 3. Écarts entre le mandat et le dépôt

`objets-dynamiques.md` prime. La colonne « Proposition » dit ce que le lot 1 fait. Les lignes marquées **À TRANCHER**
attendent la décision de Boss.

| N° | Mandat | Dépôt ou décision | Proposition |
|---|---|---|---|
| E1 | Lire les contacts et les impulsions du solveur (Rapier ou équivalent) | Pas de moteur de corps rigides. Seul `ChocVehicule` existe | La rupture part de `ChocVehicule`. Les piétons et les balles : lots suivants |
| E2 | `AssetId + version`, `ObjectId`, `PartId`, `BondId` | `Id` de carte (64 bits, stable), modèle = identifiant du catalogue, pièces nommées `MORCEAU_<n>` | `ObjectId` = `Id` de la carte (Q-E3). `PartId` = le `n` de `MORCEAU_<n>` (1 à 32). Pas de `BondId` au lot 1 : la seule liaison est l'ancrage `SOCLE` ↔ morceaux |
| E3 | Définition en graphe (`parts`, `bonds`, `power_path`) | Fiche `<modele>.objet.json` v1 : `classe`, `masse_kg`, `seuil_rupture_ns`, `materiau`, `morceaux`, `reapparition_s`, `degats_vehicule` | Lot 1 : fiche v1 **telle quelle**. Le graphe d'appuis vient au lot 3, dans une version 2 de la fiche, écrite et validée avant le code |
| E4 | Usure sous le seuil gardée | Q-E14 : un seul choc, pas d'usure cumulée | Q-E14 gardé. Aucun état d'usure |
| E5 | Mât « plié au pied », flexion limitée puis chute | Fiche v1 : un seul seuil, intact ou cassé | Lot 1 : intact → cassé. État « plié » : **À TRANCHER** (champ facultatif `seuil_pli_ns`, un état de plus à répliquer) |
| E6 | Vitrine : éclat, fissure, panneau ouvert | Vitres = murs (10/12). `objets-dynamiques.md` ne couvre que le décor posé, pas les pièces d'un bâtiment | **À TRANCHER** : « panneau cassable » d'un bâtiment, sur le modèle des portes (§ 4.4). Lot 1 : deux états sûrs (intact, ouvert). État « fissuré » : visuel, facultatif |
| E7 | Persistance sur disque, journal, migration | Q-E11 : table du serveur, 20 000 entrées, tout revient au redémarrage (décision d'Aroun, G-35) | Q-E11 gardé. « Persistance » du lot 1 = l'état survit au déchargement du chunk et à la reconnexion. Pas d'écriture sur disque |
| E8 | Réparation = transaction avec droits, coût, clé d'opération | Q-E8 : `remettre(id)`, le moteur refuse si la place n'est pas libre. Droits et coût : le jeu | Moteur : `remettre(id)` idempotent, contrôle de place libre, génération + 1, événement neutre. Clé d'opération, coût, droits : jeu RTL |
| E9 | Aucun retour automatique | `reapparition_s` : retour hors de vue | Les deux existent. Le moteur donne `echeance(id)` et `visible_par_un_joueur(id)`. Le jeu décide quand (Q-E9) |
| E10 | Delta avec révision de base et révision cible | Rien n'existe | Lot 1 : un message porte l'**état complet** de l'objet (≤ 32 octets visés). Règle : (génération, révision) plus grande gagne, le reste est ignoré. Vrais deltas : lot 3 (bâtiments) |
| E11 | Interpolation des poses des groupes mobiles | Pas d'interpolation dans `mcf_network` | Lot 1 : le serveur envoie les poses des morceaux réveillés ; le client les lisse (150 ms, Q-E6). La pose finale part par le canal fiable |
| E12 | Lumière : couper direct, émission, halo, volumétrie ; invalider les ombres | `SOCK_LUMIERE` absent. Lampes en table dans l'éditeur | Lot 1 : lumière lue sur `SOCK_LUMIERE`, retirée à la rupture, reposée à la remise. Cache d'ombres de Bevy : **à vérifier** avant de dire qu'il n'y a pas de silhouette fixe |
| E13 | Vecteurs de mouvement, DLSS, sondes de reflets | Rien de spécifique | Hors du lot 1. Lot 4 |
| E14 | Navigation, portails de visibilité, pluie, réverbération | Graphe des piétons statique | Hors du lot 1. Événement `CollisionChangee` émis : le jeu ou le lot 3 s'en sert |
| E15 | Build release pour les mesures | Règle du PC : profil dev seulement, `-j 2` | Mesures en dev, notées « dev ». Mesures release : demande à Boss (créneau ou CI de mise en prod) |
| E16 | Contrat d'asset : avant −Z (`objets-dynamiques.md` § 2) | Le cap du décor suppose avant = +Z (`mcf_carte/src/decor.rs:53`) | Sans effet sur la rupture (repère local du modèle). À signaler aux modélisateurs : le contrat et le code ne disent pas la même chose |
| E17 | Lampes des modèles livrés | Les 6 lampadaires de la bibliothèque n'ont ni `SOCK_LUMIERE`, ni `-col`, ni `MORCEAU_<n>` vérifiés | Lot 1 sur des **fixtures générées par le code**. La table de l'éditeur reste. Liste des données à fournir : § 9 |

## 4. Plan du lot 1 — rue de nuit, sur une fixture

But : un lampadaire `cassable` et une vitrine, de bout en bout, sans la carte d'Aroun. Le serveur décide. Deux clients
voient le même obstacle. Un troisième arrive après le choc et voit le bon état.

### 4.1 Architecture

Nouvelle crate **`mcf_destruction`**, sans rendu par défaut (serveur Linux), feature `rendu` pour le client.

```
mcf_destruction
├── fiche       lecture stricte de <modele>.objet.json (v1 de objets-dynamiques.md)
├── definition  fiche + contrat glTF (-col, MORCEAU_<n>, SOCLE, SOCK_LUMIERE) → boîtes, masses, sockets
├── etat        EtatObjet, table bornée du serveur, génération et révision, événements neutres
├── obstacles   décor solide et cassable vu par les véhicules (enveloppe du trait Sol)
├── corps       corps rigides simples (boîte), chute, sommeil, budget
├── reseau      messages sérialisables, règles de fusion côté client, file bornée par client
└── rendu       (feature) pièces masquées ou déplacées, lumière coupée, débris visuels
```

Dépendances : `mcf_carte` (`Id`), `mcf_monde` (`Monde`, `Obb`, lecteur `glb`), `mcf_vehicule` (`Sol`, `PlanDecor`,
`ChocVehicule`), `serde`, `serde_json`, `thiserror`. **Aucune crate externe neuve.** `mcf_network` : seulement en
dépendance de test (lightyear, transport en mémoire). Depuis l'étape 5 : `mcf_vehicule` sans sa feature `rendu`, et
`bevy` avec les mêmes features que lui (`std`, `bevy_log`) pour `Vec3`, `Quat` et le journal. Bevy était déjà dans
l'arbre par `mcf_vehicule` : aucune crate de plus, pas de rendu.

Principes :
- **Le monde reste immuable.** L'état cassé est une couche à part (`mcf-monde.md:488-490`).
- **Au repos, un objet est une donnée**, sans entité (`objets-dynamiques.md` § 3). Une ligne de la table est créée à
  la première modification.
- **Une seule publication par pas fixe** : état, collision et fonctions changent ensemble, après le pas des véhicules.
- **Ordre fixe** : objets triés par `Id`, morceaux par numéro, `BTreeMap` partout, `bevy::math::ops`.
- **Arrêt par famille** : `ReglagesDestruction { cassables, mobiles, panneaux }`. Une famille coupée se comporte
  comme `fixe`.

### 4.2 Le véhicule ne s'arrête pas net (changement dans `mcf_vehicule`)

Problème : un `PlanDecor` a une masse infinie. La caisse s'arrête contre le lampadaire, puis l'objet casse au pas
suivant. C'est le contraire de la règle de ressenti.

Proposition : une méthode de plus sur le trait `Sol`, avec un corps par défaut. Aucun code existant ne casse, le
jeu compris.

```rust
/// Impulsion normale (N·s) que l'obstacle `id` peut rendre pendant un pas fixe avant de céder.
/// Par défaut : infinie (obstacle fixe).
fn impulsion_max_ns(&self, id: u64) -> f32 { f32::INFINITY }
```

Le solveur borne la somme des impulsions normales de cet obstacle à cette valeur sur le pas fixe. Au-delà, le
contact ne pousse plus. Le véhicule perd donc au plus `seuil / masse` : 6 000 N·s contre 1 400 kg = 4,3 m/s. Une
voiture à 50 km/h repart à environ 34,5 km/h. `ChocVehicule.impulsion_ns` atteint le seuil : c'est le signal de rupture.

Critères : l'empreinte `0x681c4d39dcf556bc` ne change pas (obstacles infinis : même calcul). Les tests existants
de `mcf_vehicule` restent verts. Changement petit et isolé, signalé dans la PR, relu par Engine.

**Précisions de l'étape 4 (2026-12-19, validées par Boss)** :

- **Empreinte de référence** : `0xfaad3498460f780b` depuis E7 (frottement statique, `tests/collisions.rs`). La valeur
  `0x681c4d39dcf556bc` de ce document date d'avant E7. Le critère est : le test
  `six_cents_pas_avec_chocs_deux_fois_bit_a_bit` reste vert.
- **Budget par (véhicule, obstacle)** sur le pas fixe, comme `ChocVehicule` : tous les points, tous les sous-pas.
  Un obstacle a cédé quand la somme atteint 99,99 % de son maximum (les sommes sont arrondies). Il ne donne alors
  plus ni point de contact ni sortie d'enfoncement à ce véhicule jusqu'à la fin du pas.
- **Signal de rupture** : `Vehicule::decor_cede`, la liste des chocs des obstacles qui ont cédé pendant le pas.
  `Vehicule::choc` garde seulement le choc le plus fort : une voiture qui touche un mur et un poteau au même pas
  perd sinon le signal. L'impulsion d'un choc de cette liste vaut au moins le maximum de l'obstacle. Tampon
  réutilisé, 8 chocs au plus par pas, compteur `decor_cede_ignores` au-delà (conditions de Boss ; Engine relit).
- **Valeurs non fiables** de `impulsion_max_ns` : pas un nombre = obstacle fixe ; nulle ou négative = le plan de
  l'obstacle est retiré.
- **`PlanDecor`, `ChocVehicule`, `EtatDynamique` ne changent pas.** Obstacle infini : aucun budget n'est créé, le
  calcul est le même au bit près.
- **Limites connues**, à traiter à l'étape 5 :
  1. le seuil se compare à la somme d'**un** pas fixe. Un choc à cheval sur deux pas (contact anticipé au dernier
     sous-pas) est partagé entre eux : un choc juste au-dessus du seuil peut ne pas casser ;
  2. un obstacle est un **plan** pour la caisse (modèle existant) : un poteau étroit agit sur les coins de la caisse ;
  3. table pleine pendant le pas : l'obstacle a déjà cédé pour la physique, mais la rupture est refusée. Le module
     `obstacles` doit donner un maximum infini **avant** le pas, en comptant les ruptures en attente.

**Précisions de l'étape 5 (2026-12-19, décisions de Boss appliquées)** :

- **Limite 1 traitée : épisode de choc.** Le seuil se compare à la somme des impulsions d'une paire (véhicule,
  objet) sur 6 pas fixes au plus (`EPISODE_PAS`, 0,2 s à 30 Hz), pas sur un seul pas. Le module `obstacles` garde
  les impulsions des 5 derniers pas de chaque paire. Avant un pas, il donne au moteur « seuil − impulsions déjà
  reçues » comme maximum de l'objet pour ce véhicule. L'épisode se réarme à la séparation (caisse à plus de 10 cm
  de la boîte), quand ses impulsions sortent de la fenêtre, et quand le véhicule n'est plus dans la liste du pas.
  1 024 épisodes au plus ; au-delà, un nouveau choc n'a pas de mémoire (règle de l'étape 4), et il est compté.
- **Méthode de plus sur `Sol`** : `impulsion_max_vehicule_ns(&self, id: u64, vehicule: u64) -> f32`. Le moteur lit
  celle-ci, avec `EntreeVehicule::id` (0 pour `Vehicule::avancer`). Son corps par défaut rend `impulsion_max_ns(id)` :
  le jeu ne change rien, le calcul est le même, l'empreinte `0xfaad3498460f780b` ne change pas. Sans elle, le décor
  ne sait pas quel véhicule demande, et un épisode « par paire » n'est pas possible. Engine relit.
- **Limite 3 traitée : réserve.** L'enveloppe du `Sol` lit `TableEtats::ruptures_possibles()` avant le pas (lignes
  libres, et place dans les événements en attente). Pendant le pas, elle donne un maximum fini à ce nombre d'objets
  au plus, dans l'ordre des demandes du moteur (véhicules par identifiant, plans par identifiant). Un objet de plus
  a un maximum infini pour tout le pas. Un obstacle ne cède donc jamais sans ligne dans la table
  (`Obstacles::anomalies()` reste à zéro : contrôlé par les tests).
- **Limite 2, toujours là, et sa conséquence pour le socle.** Un obstacle est un plan pour la caisse. Un socle bas
  arrête donc le véhicule comme un mur, juste après la rupture : le contraire de la règle de ressenti. Choix de
  cette étape, **confirmé par Boss (décision A, 2026-12-19)** : un socle de 0,5 m de haut au plus
  (`SOCLE_FRANCHI_M`) n'est pas un obstacle pour la caisse d'un véhicule. La table garde sa boîte
  (`CollisionChangee`, pour le piéton). Un socle plus haut reste un obstacle fixe. La règle est dans le contrat
  d'asset (`objets-dynamiques.md` § 2, « Hauteur du `SOCLE` »).
- **Limite nouvelle : un seul choc non cédé par véhicule et par pas.** `Vehicule::choc` garde le choc le plus fort
  du pas. L'impulsion d'un objet cassable qui n'a pas cédé n'est pas vue quand un autre obstacle reçoit un choc
  plus fort au même pas (mur et lampadaire ensemble, deux lampadaires côte à côte). Elle manque alors à l'épisode :
  un choc juste au-dessus du seuil peut ne pas casser. Piste, dans `mcf_vehicule` : donner aussi les chocs des
  obstacles à maximum fini qui n'ont pas cédé (le moteur les connaît : ce sont ses budgets). **Traitée par la
  décision B** (ci-dessous).
- **Allocations (condition de Boss : aucune par pas).** Le tampon `budgets` du solveur est maintenant réutilisé :
  le premier véhicule de la liste triée le prête au pas fixe (vidé, pas recréé ; test
  `physique::tests::tampon_des_budgets_reutilise`). **Non changés, zone d'Engine** : dans `avancer_monde`, `points`
  et `chocs` suivent le même modèle que l'ancien `budgets` (un `Vec` local, une allocation par pas dès qu'il y a un
  contact), `commandes` et `corps` font une allocation à chaque pas, et `enfonces` (dans `points_decor`) une par
  plan et par sous-pas. Côté `obstacles` : le tampon des ruptures est réutilisé ; l'enveloppe alloue seulement
  quand un véhicule est près d'un objet cassable intact (liste de la réserve), comme l'ancien `budgets`.

Mesures brutes de l'étape 5 (`cargo test -p mcf_destruction -p mcf_vehicule --lib -j 1 -- --nocapture
--test-threads 1`, un passage, profil dev, Windows, pas fixe de 1/30 s, berline ramenée à 1 400 kg, sans commande,
lampadaire d'essai de la fixture) :

| Essai | Résultat |
|---|---|
| Lampadaire de 6 000 N·s à 1 m, 50 km/h | rupture au pas 2, impulsion de l'épisode 6 000,0 N·s ; vitesse 13,163 → **9,007 m/s (32,43 km/h)** : perte de 4,155 m/s pour un seuil / masse de 4,286. Les mêmes chiffres que l'étape 4 : à cet écart, le choc tient dans un seul pas. Le `-col` est sorti au même pas, la voiture passe |
| Choc à cheval sur deux pas | écart de départ 0,87 m (trouvé par balayage de 0,80 à 1,60 m) : contre le lampadaire fixe, 11 536,8 N·s puis 9 046,6 N·s (somme 20 583,5). Seuil de 16 060 N·s, au-dessus de chaque pas : **rupture au second pas de choc**, impulsion de l'épisode 16 060,0 N·s. Avec la règle de l'étape 4 (un seul pas), ce lampadaire ne casse pas |
| Table pleine (1 ligne sur 1), 50 km/h | la voiture s'arrête, enfoncement 0,000 m ; 1 rupture refusée, 1 message de journal ; aucun obstacle cédé sans ligne |
| Une place libre, deux lampadaires côte à côte | 1 rupture (le plus petit identifiant), l'autre reste fixe : 1 refus, aucun obstacle cédé sans ligne |
| Rupture deux fois | état du véhicule et publications identiques, au bit près |

Pas mesuré : coût par véhicule et par pas (cible du § 8 : 10 µs), mémoire par objet, plusieurs véhicules contre le
même objet, lampadaire heurté de biais, Linux.

**Précisions de la décision B (2026-12-19, décision de Boss après l'étape 5)** — elle traite la limite « un seul
choc non cédé par véhicule et par pas » :

- **Sortie de plus dans `mcf_vehicule`** : `Vehicule::decor_touche`, les chocs des obstacles à maximum fini que le
  véhicule a touchés pendant le pas fixe **sans** les faire céder, dans l'ordre de leur premier contact, et
  `Vehicule::decor_touche_ignores`. Même régime que `decor_cede` : tampon créé avec le véhicule, vidé à chaque pas,
  8 chocs au plus, compteur au-delà, aucune allocation par pas. L'impulsion d'un choc de cette liste est la somme
  reçue de l'obstacle pendant le pas : moins que son maximum.
- **Deux listes, pas une seule.** Un obstacle est dans `decor_cede` ou dans `decor_touche`, jamais dans les deux.
  Raisons : un choc non cédé ne prend jamais la place d'un signal de rupture ; chaque choc de `decor_cede` reste
  une rupture (le sens de l'étape 4 ne change pas, `ChocVehicule` ne change pas). Coût : 8 chocs de plus par
  véhicule (une allocation à la création). **Choix confirmé par Boss (2026-12-19)**, avec l'avis d'Engine : dans
  un seul tampon, des chocs sans rupture pourraient chasser un signal de rupture, et ce signal retire l'obstacle.
- **Aucun calcul du solveur ne change** : les listes sont des sorties, écrites après les sous-pas à partir des
  budgets. L'empreinte `0xfaad3498460f780b` ne change pas.
- **`obstacles::apres_pas`** lit trois sources par véhicule : `decor_cede`, `decor_touche`, puis `Vehicule::choc`
  s'il n'est dans aucune des deux listes (objet resté fixe pendant ce pas : table pleine). Un choc présent dans
  `choc` et dans une liste compte une seule fois.
- **Limite qui reste** : un neuvième objet cassable touché sans céder par le même véhicule au même pas manque à
  son épisode. Il est compté (`decor_touche_ignores`).

Mesures brutes de la décision B (mêmes conditions que l'étape 5, un passage) :

| Essai | Résultat |
|---|---|
| Mur fixe à droite + lampadaire devant, au même pas (`obstacles::tests::mur_et_lampadaire_au_meme_pas_rupture`) | berline à 50 km/h vers le lampadaire, glissade de 12 m/s vers le mur, écart de départ 0,88 m (balayage : glissade de 5, 8 et 12 m/s, écart de 0,80 à 1,60 m). Lampadaire resté en place (seuil de 200 000 N·s) : 6 112,9 N·s au premier pas de choc, où le mur est le choc le plus fort, puis 9 741,9 N·s (somme 15 854,8). Seuil de 12 798 N·s, au-dessus de chaque pas : **rupture au second pas de choc**, impulsion de l'épisode 12 798,0 N·s. Avant la décision B, le premier choc était caché par le mur |
| Chocs écrits à la main (`choc_touche_sans_ceder_compte_une_fois_dans_l_episode`) | mur de 20 000 N·s en choc le plus fort, lampadaire de 6 000 N·s : 2 500 puis 1 000 N·s comptés (maximum du pas suivant : 3 500 puis 2 500 N·s), choc présent dans les deux sorties compté une fois, objet inconnu et impulsion non finie ignorés, rupture à 6 000,0 N·s |

### 4.3 Lampadaire (classe `cassable`)

1. **Au repos.** `obstacles` ajoute la boîte du `-col` aux plans du décor, avec un identifiant tiré de l'`Id` de la
   carte, et le seuil de la fiche comme `impulsion_max_ns`.
2. **Choc.** `ChocVehicule` avec `AutreChoc::Decor(id)` et `impulsion_ns ≥ seuil_rupture_ns` → transition
   `Intact → Casse`. Un seul choc compte (Q-E14).
3. **Publication.** La ligne de la table est créée (génération 0, révision 1). Le `-col` entier sort des obstacles.
   Le `SOCLE` reste. Chaque `MORCEAU_<n>` devient un corps libre, avec la vitesse du véhicule au point de contact.
4. **Événements neutres.** `ObjetCasse { id, tick, impulsion_ns, cause, position }` (Q-E7),
   `CollisionChangee { id, boite_avant, boite_apres }`, `FonctionCoupee { id, fonction: Lumiere }`.
5. **Chute.** Le corps libre tombe (boîte, gravité, contact au sol par `Sol::lancer` sur ses 8 coins, frottement).
   Sommeil après 2 s immobile. La pose finale va dans la table.
6. **Obstacle au sol.** Un morceau endormi est un obstacle pour les véhicules, avec une impulsion maximale bornée
   par sa masse. Le véhicule le pousse et ne s'arrête pas net (Q-E15).
7. **Remise.** `remettre(id)` : place libre vérifiée, morceaux retirés, génération + 1, ligne supprimée, événement
   `ObjetRemis`. Un message d'une ancienne génération est ignoré.

Budget (Q-E12) : 64 corps réveillés par joueur, 1 024 pour le serveur. Un objet n'est jamais figé en l'air.

**Précisions de l'étape 3 (module `etat`, 2026-12-19)** — elles corrigent les points 3 et 7 :

- **Génération = compteur de la table**, pas un compteur par objet. Il avance à chaque remise. Une ligne prend sa
  valeur à la naissance. Raison : la ligne est supprimée à la remise ; un compteur par objet demande une mémoire qui
  ne se borne pas. Deux vies du même objet n'ont jamais la même génération. La première rupture du serveur a donc
  la génération 0, les suivantes la valeur du compteur.
- **Comparaison circulaire** (`Version::remplace`) : « plus récent » = écart de 1 à 32 767 sur 16 bits. Génération et
  révision peuvent reboucler. Exact si moins de 32 768 changements séparent les deux versions comparées. Conséquence
  pour l'étape 7 : le client oublie les lignes d'un chunk qu'il quitte, et il ignore une pose sans ligne connue.
- **Objet intact sur le réseau** : version (génération de la table, révision 0). Elle remplace toute ligne passée de
  l'objet ; la ligne suivante la remplace.
- **Le seuil est vérifié dans la table** (`casser` refuse un choc sous `seuil_rupture_ns`) : une seule place décide.
- **Géométrie du monde donnée par l'appelant** (`Rupture.boite_avant`, `boite_apres`) : le module `obstacles` connaît
  la place de l'objet. La ligne garde les deux boîtes ; `remettre` donne la boîte intacte au contrôle de place libre.
- **Pièces** : `Libre`, `Endormi(pose)`, `Retire`. Un objet sans morceau part entier : pièce de numéro 0.
- **Publication** : `publier()` rend les événements du pas et la liste triée des objets modifiés (pour le réseau).
  4 096 événements en attente au plus ; au-delà, rupture et remise sont refusées jusqu'à la publication suivante.
- **Remise** : `ObjetRemis`, `CollisionChangee`, puis `FonctionRetablie` (événement ajouté) si l'objet a une lampe.
- **Table pleine (décision de Boss, 2026-12-19, elle corrige Q-E11)** : 20 000 lignes. Toute nouvelle rupture est
  refusée (`ErreurEtat::TablePleine`). L'objet se comporte comme un objet `fixe` : le véhicule s'arrête. Aucune
  ligne n'est perdue. Une ligne part seulement par `remettre`, place libre vérifiée : un objet ne revient jamais
  sur un joueur ou un véhicule. Les refus sont comptés : `TableEtats::ruptures_refusees()` (total, pour les
  mesures) et `Publication.ruptures_refusees` (par pas).
- **Journal** : `mcf_destruction` n'a pas de crate de journal. L'appelant écrit l'avertissement (un par pas) quand
  `Publication.ruptures_refusees` n'est pas zéro. À brancher à l'étape 5, avec `est_pleine()` : table pleine,
  `obstacles` donne une impulsion maximale infinie aux objets `cassable` intacts. **Fait à l'étape 5** (ci-dessous).

**Précisions de l'étape 5 (module `obstacles`, 2026-12-19)** — elles précisent les points 1 à 3 :

- **Un pas fixe du serveur** : `obstacles.sol(&decor, &table)` rend l'enveloppe du `Sol` du jeu ; `avancer_monde`
  la lit ; `obstacles.apres_pas(tick, &vehicules, &mut table)` lit `Vehicule::decor_cede`, `Vehicule::decor_touche` (décision
  B, § 4.2) et `Vehicule::choc`, puis
  appelle `TableEtats::casser` ; `obstacles::publier(&mut table)` publie le pas. L'état de l'objet vient de la
  table, sans copie : le `-col` sort au même pas fixe, et il revient avec `remettre`.
- **Identifiant du plan** (`PlanDecor::id`) : la valeur de l'`Id` de l'objet sur la carte. **Règle pour
  l'intégration** : le décor statique du jeu ne donne aucun plan pour un objet connu de `obstacles`, ni un plan du
  même identifiant (sinon : double collider).
- **Une seule boîte par objet pour les véhicules** : le `-col` de l'objet entier quand il est intact ; après la
  rupture, la boîte du socle s'il fait plus de 0,5 m de haut (§ 4.2), sinon rien.
- **Rupture** : impulsion = somme de l'épisode (au moins le seuil), cause = identifiant du véhicule, position = point
  du choc. Les obstacles qui ont cédé sont cassés d'abord, puis triés par objet et par véhicule. Deux véhicules qui
  cassent le même objet au même pas : le premier compte.
- **Table pleine** : le choc d'un véhicule contre un objet resté fixe, au-dessus du seuil, est donné à `casser`.
  La table le refuse et le compte (`ruptures_refusees`). Un choc = un refus : l'épisode se réarme.
- **Journal** : `obstacles::publier` écrit un `warn!` (journal de Bevy) par pas quand
  `Publication.ruptures_refusees` n'est pas zéro. Le texte vient de `obstacles::avertissement` (testé).
- **Placement** : `Placement { position, rotation, echelle }` (quaternion unitaire, échelle de 0,1 à 10, coordonnées
  de ± 1 000 km au plus), vérifié. La conversion depuis `ObjetDecor` (cap, tangage, roulis) arrive avec
  l'intégration au serveur. Calcul de la boîte du monde en `f64`, avec `+ − × ÷ sqrt` seulement.
- **Recherche** : grille de cases de 16 m (`BTreeMap`), un objet par case (centre de sa boîte), recherche élargie
  du plus grand rayon d'un objet. 200 000 objets au plus. `retirer(id)` pour un chunk déchargé.
- **Arrêt par famille** : `ReglagesDestruction { cassables, mobiles, panneaux }`. `cassables` à `false` : tous les
  objets sont fixes, aucun épisode. Les deux autres champs ne sont pas encore lus.

**Plan de l'étape 6 (module `corps`, écrit le 2026-12-19 avant le code ; à corriger par la mesure)** — il précise
les points 3, 5 et 6 :

- **Un pas fixe du serveur, avec les corps** :
  `let sol = obstacles.sol(&decor, &table).avec_corps(&corps)` ; `avancer_monde` ; `obstacles.apres_pas(…)` ;
  `corps.apres_pas(tick, dt, &decor, &obstacles, &vehicules, &mut table)` ; `obstacles::publier(&mut table)`.
- **Naissance.** `Obstacles::apres_pas` garde les ruptures du pas dans un tampon réutilisé (`ruptures()` : objet,
  véhicule, point du choc, vitesse du véhicule en ce point). `Obstacles` garde le `Placement` de chaque objet.
  `corps.apres_pas` crée un corps par `MORCEAU_<n>` (ou un seul, pièce 0, avec le `-col` de l'objet entier). Le
  corps reçoit un choc mou au point du choc : ce point du corps prend la vitesse du véhicule (impulsion au point,
  donc vitesse du centre et rotation). Vitesses bornées.
- **Corps** : boîte (demi-tailles du `-col`, à l'échelle), masse de la définition, inertie d'une boîte pleine, centre
  en `f64`, rotation, vitesses. Calcul avec `+ − × ÷ sqrt` seulement (rotation : `q + ½·h·ω·q`, puis norme), ordre
  fixe (`BTreeMap` par `(Id, numéro)`), aucun contact entre corps : même entrée = même résultat au bit près.
- **Pas d'un corps** : 4 sous-pas par pas fixe. Gravité ; contacts des 8 coins avec le sol (`Sol::lancer` vers le
  bas) et avec les plans du décor solide (`Sol::plans_contre_boite`, lus une fois par pas fixe : un morceau ne
  traverse pas un mur) ; impulsions une par une avec cumul (4 passages), contact anticipé, frottement de Coulomb,
  sortie d'enfoncement bornée ; puis positions.
- **Sommeil** : vitesse sous 0,1 m/s et rotation sous 0,2 rad/s pendant 2 s (60 pas), avec un appui → pièce
  `Endormi(pose)` dans la table (`changer_morceau`). Sans appui, un corps ne s'endort jamais.
- **Pose d'une pièce** (`PoseMorceau`) : la pose du repère du **modèle de l'objet**, porté par la pièce. Une pièce
  qui n'a pas bougé a la pose de l'objet. Le rendu applique « pose × placement⁻¹ » au nœud `MORCEAU_<n>`. Pas besoin
  de l'origine du nœud. Un corps se reconstruit depuis (pose, définition, échelle) : reprise après un redémarrage.
- **Budget (Q-E12)** : 1 024 corps éveillés pour le serveur, 64 par auteur de choc (identifiant du véhicule).
  **Décision de Boss (2026-12-19), elle corrige le premier plan** : une pièce n'est **jamais supprimée** par le
  budget (une pièce qui disparaît sous les yeux d'un joueur est un défaut visible). Au-delà du budget, le corps
  éveillé **le plus ancien** (à égalité : le plus loin des joueurs) est **endormi sur place** ; il devient un
  obstacle comme une pièce au repos, et la nouvelle pièce prend sa place. Une pièce part seulement par `remettre()`.
  Test demandé : budget à 2, 3 ruptures, aucune pièce perdue, un corps endormi.
  - Conséquence pour `corps.apres_pas` : il reçoit les positions des joueurs (liste donnée par l'appelant ; vide =
    l'ancienneté seule décide, puis l'ordre `(Id, numéro)`).
  - **Choix du corps à endormir (réponse de Boss, 2026-12-19)** : d'abord le plus ancien corps éveillé **qui a un
    appui** (sol ou plan du décor). Si aucun corps éveillé n'a d'appui : rien n'est figé en l'air, le budget
    déborde un court moment (une chute dure peu), jusqu'à une **borne dure de 2 × le budget**. Seulement au-delà
    de cette borne, le plus ancien est endormi, même en l'air, et le cas est compté. Test demandé : budget à 2,
    3 corps en chute, aucun corps figé en l'air avant la borne dure.
  - **Corps perdu (réponse de Boss, 2026-12-19)** : trois cas, un compteur par cas : valeur non finie, corps tombé
    sous le monde, corps éveillé plus de 20 s sans appui. Chaque corps garde sa **dernière pose valide avec
    appui** (à défaut : sa pose de naissance). Dans ces trois cas, il est endormi à cette pose. Aucune pièce
    supprimée. **Condition** : avant de poser le corps, tester si la place est libre (joueur, véhicule), avec le
    même test que `remettre()` (`place_libre(id, &boite)`, donné par l'appelant). Place occupée : le corps reste
    éveillé, nouvel essai au pas suivant, pendant 2 s au plus (60 pas). Après ces 2 s, il est posé quand même, et
    le cas est compté.
- **Morceau endormi = obstacle des véhicules (Q-E15).** L'enveloppe du `Sol` donne le plan de sa boîte, avec un
  maximum fini : masse × 4 m/s. **Identifiant du plan** : mélange (bijection de SplitMix64) de l'`Id` de l'objet et
  du numéro de la pièce ; le même sur le serveur et sur le client, sans table de numéros. Une collision avec un autre
  plan connu est refusée à l'endormissement (la pièce n'est alors pas un obstacle, comptée). Le véhicule touche la
  pièce (`decor_touche`) ou la fait céder (`decor_cede`) : dans les deux cas la pièce se réveille (`Libre` dans la
  table), avec l'impulsion du choc au point du choc. Éveillée, elle n'est plus un obstacle.
- **Recherche** des pièces endormies : grille de cases de 16 m, comme `obstacles`.
- **Ménage** : un corps dont la ligne n'existe plus, ou d'une autre génération, n'agit jamais (contrôle à chaque
  lecture) ; `corps.retirer_objet(id)` à la remise et au déchargement d'un chunk. 65 536 corps au plus.
- **Limites acceptées au lot 1** : pas de contact entre deux morceaux ; un morceau éveillé ne touche pas les
  véhicules ; les morceaux ne cassent pas d'autres objets.
- **Preuves** (§ 4.7) : 600 pas deux fois = véhicule, table, corps et publications identiques au bit près ; aucun
  corps éveillé au repos, pièce endormie posée sur le sol ; budget à 2 et 3 ruptures = aucune pièce perdue, un corps
  endormi par le budget (décision de Boss) ; morceau endormi poussé
  par une seconde voiture (elle ne s'arrête pas net, la pièce se réveille puis se rendort) ; pas de double collider ;
  10 000 objets intacts = 0 corps, 0 ligne.

**Précisions de l'étape 6 (module `corps`, code du 2026-12-19)** — le code suit le plan ci-dessus ; ces points le
complètent :

- **Appel** : `corps.apres_pas(&PasCorps { tick, dt, decor, vehicules, joueurs }, &obstacles, &mut table,
  &mut place_libre)`. Ordre dans le pas : ménage, réveils, naissances (`Obstacles::ruptures()`), budget, puis chute
  et sommeil. Une pièce naît et avance au pas de la rupture.
- **Appui** : un contact qui porte le corps pendant le dernier sous-pas (impulsion normale positive, normale à
  60° au plus de la verticale). Un mur seul n'est pas un appui. Le corps compte ses coins portés.
- **Corps presque au repos (correction de Boss, 2026-12-19, après le premier code)** : un corps qui pivote sur un
  coin a un appui ; l'endormir le fige penché, c'est un défaut visible. Le budget choisit donc seulement un corps
  **presque au repos** : un appui, et 3 coins portés au moins, ou des vitesses sous les seuils du sommeil
  (0,1 m/s et 0,2 rad/s). Sans un tel corps, la règle du débordement jusqu'à 2 × le budget s'applique. Le sommeil
  normal ne change pas (2 s immobile avec un appui).
- **Décor des corps** : le terrain (`Sol::lancer`), les plans de `decor`, et les objets cassables encore solides
  (intacts, socles hauts), fixes pour un corps. Une pièce ne touche pas le socle de son objet. 16 plans au plus par
  corps et par pas. Un coin à plus de 0,5 m derrière un plan ne le touche pas (le plan vaut près de l'obstacle).
- **Masse d'un corps** : masse du morceau × échelle³ (la masse suit le volume). Inertie d'une boîte pleine.
- **Constantes** : frottement 0,6 × adhérence du sol ; vitesses bornées à 60 m/s et 20 rad/s ; 4 passages de
  résolution par sous-pas ; enfoncement toléré 5 mm ; sortie d'enfoncement 20 % par sous-pas, 5 cm au plus.
- **Pièce née sans corps** (65 536 corps atteints, ou boîte non valide) : `Endormi` à la place de l'objet. Elle
  n'est pas un obstacle. Le cas est compté.
- **Sommeil sous une caisse** : une pièce immobile ne s'endort pas tant que la caisse d'un véhicule touche sa
  boîte. Obstacle, elle pousserait le véhicule à chaque pas.
- **Réveil** : un choc par pièce et par pas (le premier, dans l'ordre des véhicules). Le véhicule devient l'auteur
  de la pièce pour le budget.
- **Corps perdu** : le premier essai de place a lieu au pas de la perte. Plancher du monde réglable
  (`ReglagesCorps::plancher_m`, −1 000 m par défaut) : le jeu donne le point le plus bas de sa carte.
- **Ménage** : les corps éveillés sont contrôlés à chaque pas. Une pièce endormie périmée n'agit pas (contrôle à
  chaque lecture) ; sa mémoire est rendue par un contrôle tournant de 256 pièces par pas, ou par `retirer_objet`.
- **Reprise** : `corps.reprendre_objet(id, &obstacles, &table)` reconstruit les corps d'un objet depuis sa ligne
  (chunk rechargé). Une pièce endormie reprend sa pose et sa boîte, au bit près. Une pièce libre repart de la
  place de l'objet, immobile : sa pose en vol n'est pas dans la table.
- **Compteurs** (`Corps::compteurs()`) : endormis par le budget, figés par la borne dure, perdus (un compteur par
  cas), poses forcées, plans refusés, naissances sans corps.
- **Déterminisme** : `Corps::empreinte()` rend une empreinte de tous les corps, au bit près.

**Mesures de l'étape 6 (2026-12-19, tests de `corps.rs`, profil dev, sol plan, pas de 1/30 s)** — brutes :

| Essai | Résultat |
|---|---|
| Berline de 1 400 kg à 50 km/h contre le lampadaire d'essai | rupture au pas 2 ; le mât (1,4 × 7,7 × 0,3 m) dort au pas 121, couché, centre à 0,150 m, coin le plus bas à −0,2 mm |
| « 600 pas deux fois » (rupture, chute, sommeil, seconde voiture, sommeil) | véhicule, table, corps et 600 publications identiques ; empreinte des corps `0x20eab44f57d4d5a6` les deux fois ; 2 sommeils, 1 réveil, premier sommeil au pas 84 |
| Pièce endormie de 220,6 kg (maximum 882,4 N·s) heurtée à 36 km/h | la voiture passe de 9,256 à 8,621 m/s au pas du choc (perte 0,635 m/s ; maximum / masse = 0,630 m/s) ; la pièce se réveille, avance de 2,43 m, se rendort |
| Budget à 2, 3 ruptures à 15 pas d'écart | au pas de la 3e rupture : 2 corps éveillés, 1 endormi (le plus ancien, posé au sol), 3 pièces sur 3 |
| Budget à 2, 3 pièces lâchées de 30 m au même pas | 3 corps éveillés pendant toute la chute (premier appui au pas 73), 0 corps figé en l'air ; au sol, 1 corps endormi par le budget ; 3 pièces endormies à la fin |
| Budget à 1, un mât qui pivote (1 coin porté, centre à 3,0 m) et une pièce en l'air | le mât reste libre 18 pas avec le budget dépassé (2 pour 1) ; le budget l'endort au pas 79, couché (centre sous 0,2 m) ; 0 corps figé en l'air |
| Budget à 2, 5 pièces en l'air | borne dure (4) : 1 corps endormi en l'air et compté, 4 éveillés, 5 pièces sur 5 |
| Corps sous le monde (pas de sol, plancher à −5 m) | posé au pas 41 à sa pose de naissance, 1 essai de place |
| Même cas, place occupée | 61 essais (un par pas), puis posé quand même et compté |
| Pièce lancée contre un mur à 3,7 m | le centre de la pièce reste à 0,52 m devant la face du mur ; la pièce s'endort |
| 10 000 lampadaires intacts, 30 pas, une voiture à l'arrêt | 0 corps, 0 ligne ; 0,97 ms pour les 30 pas (une mesure, profil dev) |
| Voiture à 36 km/h sur le mât couché (0,3 m de haut ; bas de caisse à 0,309 m) | contact au pas 5 (la caisse plonge un peu), le mât se réveille ; vitesse minimale de la voiture en 2 s : 8,331 m/s |

Limites constatées, à connaître pour la suite :

- **Pièce basse** : le mât couché fait 0,30 m de haut, le bas de caisse de la berline est à 0,309 m. Le contact
  dépend du tangage de la caisse. Une pièce plus basse ne touche pas la caisse : le véhicule passe dessus sans effet.
- **Point du choc d'un réveil** : `ChocVehicule::point` est la moyenne des coins de la caisse enfoncés, pas un
  point de la pièce. La pièce poussée tourne donc un peu plus que dans la réalité.
- **Pièce éveillée** : la voiture qui l'a poussée la traverse (limite du lot 1, déjà écrite).
- **Coût** : non mesuré avec beaucoup de corps éveillés ni sur le terrain du jeu (32 lancers par corps et par pas).
  À mesurer à l'étape 10 (§ 8).

### 4.4 Vitrine (proposition E6, à trancher)

Une vitrine est une pièce d'un **bâtiment**, pas un objet posé. Proposition, sur le modèle des portes :

- Un nœud du `.glb` devient un **panneau cassable** s'il porte des extras `mcf_cassable` (matériau `verre`,
  `seuil_rupture_ns`). Aucun modèle livré n'en a : aucune régression pour le jeu.
- `mcf_monde` sort ce panneau de l'index fixe et le liste dans `Monde::panneaux()` : une boîte orientée par panneau,
  identité = (`Id` du bâtiment, indice du nœud). Plafond comme pour les portes.
- Sans les extras, la règle « vitres = murs » reste entière.
- États du lot 1 : `Intact` (solide), `Ouvert` (pas de collision). `Fissure` : visuel seulement, facultatif.
- Le cadre et les panneaux voisins gardent leur `-col` fixe.
- Passage du joueur : la couche donne `panneaux_solides_dans(boite)` et un `rayon` qui compose le monde et la
  couche. Test : une capsule de piéton passe par le panneau ouvert, pas par le voisin.

Ce point touche `mcf_monde` (`glb.rs`, `collisions.rs`) et le contrat d'asset. Il demande l'accord de Boss, et
l'avis d'Engine et de Game. Sans accord, le lot 1 livre le lampadaire seul et la vitrine suit.

Accord donné par Boss le 2026-12-19 (§ 7.1, décision 1).

#### Plan de l'étape 8 (2026-12-19, validé par Boss, voie A)

Ce plan est codé (2026-12-19). Les écarts avec le plan et les mesures sont dans « Précisions de l'étape 8 » et
« Mesures de l'étape 8 », plus bas.

**Règles.**

1. **Le serveur seul décide.** Un panneau s'ouvre par un choc de véhicule calculé par le serveur. Aucun message du
   client ne parle d'un panneau.
2. **Un panneau refusé reste un mur.** Extra absent, non valide ou hors bornes : la règle « vitres = murs »
   s'applique, avec un avertissement (modèle, nœud). Une erreur de contenu ne fait jamais un trou.
3. **Sans l'extra, rien ne change**, au bit près : même index fixe, mêmes portes (test).

**Contrat de l'extra `mcf_cassable`** (donnée non fiable, validation stricte) :

- Objet JSON avec deux champs exacts : `materiau` (seule valeur du lot 1 : `"verre"`) et `seuil_rupture_ns`
  (nombre fini, bornes de la fiche : 100 à 200 000 N·s). Champ inconnu, champ absent, autre type : refus.
- Un nœud par panneau. Un nœud qui est aussi une porte animable est refusé comme panneau : il reste une porte.
- Boîte du panneau : les `-col` sous le nœud, sinon ses maillages visuels (règle des portes). Bornes : côtés de
  6 m au plus, épaisseur de 0,3 m au plus, aucun côté nul. Un « panneau » de la taille d'une façade est refusé.
- Au plus 64 panneaux par modèle et 100 000 par monde (constantes). Au-delà : refus du panneau en trop, avec
  avertissement.

**Changement dans `mcf_monde`** (zone d'Engine, commit à part, relecture d'Engine) :

| Pièce | Changement |
|---|---|
| `glb.rs` | lecture de l'extra, type `PanneauGlb` (nœud, indice, repère, boîte, seuil, rangs de ses `-col` dans `cols`). Les `-col` du panneau restent dans `cols`, comme des murs fixes : rien ne change pour un appelant qui ignore les panneaux |
| `collisions.rs` | type `PanneauCollision` (bâtiment, indice du nœud, nom du nœud, boîte orientée, seuil), pose dans le monde par la même fonction que les portes. Option « panneaux cassables », fausse par défaut : si elle est vraie, les `-col` des panneaux sortent de l'index fixe et les panneaux sont listés. Forme de l'option à fixer avec Engine (nouveau constructeur, ou réglage existant) |
| `monde.rs` | `Monde::panneaux()` : liste dans un ordre fixe, le même pour le serveur et le client. Vide si l'option est fausse |

**Question pour Boss et Engine.** `Monde::panneaux()` demande que le modèle lu porte ses panneaux. Deux voies :

- **A (proposée)** : un champ `panneaux` dans `ModeleGlb`. `ModeleGlb` a `Default` et `From<Vec<MaillageCol>>`.
  Le jeu ne le construit pas par littéral : `git grep "ModeleGlb {"` sur `origin/main` du jeu ne rend rien
  (contrôle du 2026-12-19). C'est une exception à la règle « pas de champ en plus dans `ModeleGlb` » de l'étape 2.
- **B** : aucun champ. Une fonction à part, `panneaux_poses(...)`, sur le modèle de `portes_posees(...)`. La couche
  de destruction pose les panneaux elle-même. `Monde::panneaux()` n'existe pas : écart avec la décision 1. Et le
  monde ne sait pas quels `-col` retirer : il faut les marquer `ouvrant` à la lecture. Un serveur sans la couche a
  alors un trou à la place de la vitrine. La voie B est moins sûre.

Dans les deux voies : aucun champ en plus dans `MaillageCol`, `PorteGlb`, `PorteCollision` ni `LimitesGlb`
(le jeu construit `PorteCollision` par littéral).

**Dans `mcf_destruction`** (module `vitrine`) :

- **Aucune table en plus, aucun format réseau en plus.** Un panneau est un objet de `TableEtats` à une pièce
  (numéro 1). Intact : pas de ligne. Ouvert : ligne avec la pièce `Retire`, écrite au même pas que la rupture.
  Génération, révision, bornes, `remettre` et événements : ceux de l'étape 3.
- Identité : `Id` du panneau = empreinte FNV-1a 64 bits de (`Id` du bâtiment, indice du nœud). Même calcul au
  serveur et au client. Si l'empreinte est déjà prise (objet posé ou autre panneau), le panneau est refusé : mur.
- Véhicule : même chaîne que le lampadaire (`obstacles`). Impulsion au-dessus du seuil : le panneau s'ouvre, la
  voiture garde sa vitesse moins `seuil / masse`. Au-dessous : mur.
- Piéton : `panneaux_solides_dans(boite)` rend les boîtes des panneaux intacts. `capsule(a, b, rayon)` rend le
  contact le plus profond avec ces boîtes (`Obb::capsule` de `mcf_monde`). Le jeu compose ce contact avec celui du
  monde, comme pour les portes. **À faire par Game** : cet appel dans le déplacement du piéton, au serveur.
- Remise : `remettre`, avec le contrôle de recouvrement de l'étape 3 (un joueur dans l'ouverture : refus).
- Réseau (`reseau`, sans changement) : état d'un panneau ouvert = opération `Etat` à une pièce retirée ; au loin,
  résumé « retiré ». Un joueur tardif reçoit l'ouvert avant d'arriver à la vitrine. Tailles à mesurer.
- Éclats et son : effet de choc du client (`EffetChoc`), à l'étape 9. Aucun corps physique pour le verre.

**Menaces en plus du § 6.**

| Menace | Parade | Test |
|---|---|---|
| Extra piégé (types faux, nombres non finis, champ inconnu, texte énorme) | validation stricte, le lecteur de `.glb` borne déjà la taille du JSON ; refus = mur | oui |
| 10 000 nœuds `mcf_cassable`, ou un panneau géant | 64 par modèle, 100 000 par monde, bornes de taille ; refus = mur | oui |
| Deux panneaux, ou un panneau et un objet, avec la même empreinte | contrôle à la construction ; refus = mur, avertissement | oui |
| Serveur ou outil sans la couche de destruction : panneau traversable | le `-col` du panneau sort de l'index fixe seulement si l'appelant le demande (option fausse par défaut, voie A). Sans la couche : mur | oui |
| Client modifié qui affiche le panneau ouvert | sans effet : le serveur juge le passage (M8) | — |

**Preuves prévues.** Extra valide et 8 extras non valides ; modèle sans extra : monde identique au bit près ;
capsule de piéton : passe par le panneau ouvert, bloquée par le panneau intact et par le panneau voisin ; voiture de
1 400 kg : vitesse après le choc, au-dessus et au-dessous du seuil ; remise ; 2 clients, joueur tardif ; octets
mesurés. Fixture : un `.glb` de façade généré par le code (cadre fixe, 2 panneaux), comme à l'étape 2.

**Builds.** Deux commits. 8a : `mcf_monde` (tests et clippy = build **lourd**, créneau de Boss, `-j 1`, par
`garde-fable.ps1`). 8b : `mcf_destruction` (léger). Un seul passage lourd si possible : 8a et 8b prouvés ensemble.

**Pas dans cette étape.** Rendu du panneau masqué et éclats (étape 9), état « fissuré », balles, piéton qui
casse, verre d'un véhicule.

#### Précisions de l'étape 8 (codée le 2026-12-19)

**8a, `mcf_monde`** (`glb.rs`, `panneaux.rs`, `modeles.rs`, `collisions.rs`, `monde.rs`) :

- **API.** `glb::PanneauGlb` (nœud, indice, centre, axes, demi-côtés, seuil, rangs de ses maillages dans `cols`) et
  `PanneauGlb::boite()`. Champ `panneaux` dans `ModeleGlb`. `glb::lire_modele_panneaux` rend le modèle et les avis de
  refus ; `glb::lire_modele` ne change pas et laisse `panneaux` vide. `Options::panneaux_cassables` (faux par
  défaut). `PanneauCollision` (bâtiment, indice du nœud, nom du nœud, boîte du monde, seuil) avec
  `PanneauCollision::nouveau`. `Monde::panneaux()`, trié par (bâtiment, indice du nœud). `Monde::panneaux_refuses()`.
- **Boîte du panneau : écart avec le plan.** Le plan disait « les `-col` sous le nœud, sinon ses maillages
  visuels ». Le code prend seulement les maillages déjà dans `cols` : les `-col` fixes et les vitres (règle
  « vitres = murs ») placés sous le nœud. Aucune lecture en plus dans le fichier. Un panneau sans `-col` ni vitre
  sous son nœud est refusé (« aucun -col fixe ni vitre ») : il reste ce qu'il était.
- Le panneau prend **tous** les `-col` fixes et toutes les vitres sous son nœud. Sinon une vitre resterait un mur
  dans l'ouverture.
- **Taille.** Les deux grands côtés dans [0,05 ; 6] m. Épaisseur de 0,3 m au plus. Une vitre plane a une épaisseur
  nulle : le code la porte à 0,02 m (`EPAISSEUR_PANNEAU_MIN_M`). Le plan disait « aucun côté nul » : l'épaisseur
  nulle est donc acceptée et corrigée, pas refusée. **À confirmer par Boss.**
- **Refus par la place** : nœud qui est une porte animable, nœud sous une porte, nœud sous un autre panneau, repère
  dégénéré, modèle sans aucun `-col` fixe hors des panneaux (le bâtiment serait un bloc plein).
- **Avis de refus : écart avec le plan.** Un seul champ est permis dans `ModeleGlb`. Les avis ne sont donc pas dans
  le modèle : `lire_modele_panneaux` les rend à part, `Monde::panneaux_refuses()` les donne. 32 avis par modèle
  puis une ligne de total ; 256 par monde. Forme : `panneau cassable refusé, nœud « VITRE » (nodes[5]) : <raison> ;
  il reste un mur`.
- **Plafonds** : 64 panneaux par modèle, 100 000 par monde. Les premiers du parcours sont gardés, les autres
  restent des murs.
- **Option fausse** : l'ancien chemin de lecture, aucun panneau, les mêmes `cols`, le même index (test au bit près).
  Option vraie : les maillages des panneaux gardés sortent de l'index fixe. L'appelant tient alors l'état : sans
  `mcf_destruction::vitrine`, il y a un trou. Le serveur et les clients prennent la même valeur.

**8b, `mcf_destruction`** (`vitrine.rs`, `etat.rs`, `obstacles.rs`, `fixture.rs`) :

- **API.** `id_panneau(batiment, indice_noeud)`. `Vitrines` : `ajouter_monde(monde.panneaux(), &mut obstacles,
  pris)`, `ajouter`, `solide`, `panneaux_solides_dans(table, boite, sortie)`, `capsule(table, a, b, rayon)`.
  `TableEtats::ouvrir_panneau(id, seuil, rupture)` et la constante `PIECE_PANNEAU` (1).
  `ReglagesDestruction::panneaux` est maintenant lu.
- **Table.** `ouvrir_panneau` partage le code de `casser` : mêmes contrôles (seuil, table pleine, publication
  pleine), une ligne à une pièce `Retire`, sans socle ni lampe. Événements : `ObjetCasse`, `CollisionChangee`
  (boîte d'après : aucune). `remettre` ne change pas.
- **Véhicules.** `Vitrines::ajouter` donne le panneau à `Obstacles` : même épisode de choc, même réserve de places,
  rupture au même pas. Un panneau n'a pas de définition : aucun corps ne naît (`Corps` l'ignore). Les panneaux ont
  leur plafond dans `Obstacles` (100 000) : ils ne comptent pas dans les 200 000 objets cassables.
  `Obstacles::retirer` refuse un panneau (son retrait ferait un trou).
- **Famille coupée** (`reglages.panneaux = false`) : un panneau intact est un mur fixe. Un panneau déjà ouvert reste
  ouvert.
- **Un panneau refusé reste un mur.** Seuil hors bornes, empreinte nulle, empreinte déjà prise (`pris`, objet
  cassable, autre panneau) : `Vitrines` garde le panneau comme mur fixe. Il a un autre identifiant de plan
  (empreinte avec un sel), un seuil infini, et il n'entre jamais dans la table. Il bloque les piétons et les
  véhicules. Deux refus ne posent rien : boîte non finie, et plus de 100 000 panneaux. Un monde ne produit ni l'un
  ni l'autre.
- **Ordre d'appel** : ajouter les objets cassables à `Obstacles` **avant** les panneaux. `pris(id)` répond pour les
  autres éléments de la carte.
- **Piéton.** `capsule` rend le contact le plus profond avec les panneaux solides. À profondeur égale : le plus
  petit identifiant. La recherche passe par une grille de cases, comme `Obstacles`.
- **Fixture** : `fixture::facade()`, 5 × 3 m, cadre de 4 `-col` fixes, 2 vitrines de 1,6 × 2,2 × 0,04 m,
  seuil de 800 N·s (`SEUIL_VITRINE_NS`). `NoeudFixture` a un champ `extras`.
- **Limites.** Le chemin d'un piéton de bout en bout (contrôleur du jeu) n'est pas essayé : le test déplace une
  capsule pas à pas. Aucun retrait d'un panneau (monde déchargé) : un `Vitrines` vit autant que son monde.
  Le seuil de 800 N·s de la fixture est une valeur d'essai, pas une valeur de contenu.
- **À faire par Game** : appeler `Vitrines::capsule` dans le déplacement du piéton, au serveur, et composer ce
  contact avec celui du monde ; donner `Options::panneaux_cassables` avec la même valeur au serveur et aux clients ;
  refuser la remise (`remettre`) si un joueur ou un véhicule est dans l'ouverture.

#### Mesures de l'étape 8 (2026-12-19, tests, en mémoire)

| Scénario | Résultat brut |
|---|---|
| Piéton (capsule de 0,3 m de rayon, 1,8 m), panneaux intacts | bloqué à z = 0,30 m de l'axe de la façade, par le panneau gauche, puis par le droit |
| Piéton, panneau gauche ouvert | il passe à gauche (61 positions de z = 1,5 à −1,5 m, aucun contact) ; bloqué à droite par le panneau voisin ; bloqué au milieu par le cadre |
| Remise, piéton dans l'ouverture | refusée (`PlaceOccupee`) ; piéton parti : acceptée, le panneau bloque de nouveau |
| 1 400 kg à 30 km/h contre 800 N·s | ouvert au pas 3 ; vitesse avant le premier pas de choc 7,638 m/s, après la rupture 7,070 m/s (25,45 km/h) ; perte de l'épisode 0,568 m/s (seuil / masse = 0,571) |
| 1 400 kg à 10 km/h contre 20 000 N·s | intact ; après 60 pas : 0,001 m/s, avant de la caisse à 0,000 m de la face |
| Famille coupée, 1 400 kg à 30 km/h contre 800 N·s | intact ; avant de la caisse à 0,012 m de la face |
| Réseau, tick de la rupture, client proche | 35 octets fiables, 0 octet de pose, 33 octets d'effets (avant la génération du nom court : 34) |
| Réseau, client à 600 m | 24 octets fiables (résumé « retiré »), reçus au tick de la rupture |
| Réseau, joueur tardif (100 ticks après) | 41 octets fiables au premier tick, état complet reçu à ce tick (avant la génération du nom court : 40) |
| `.glb` de façade, option fausse et option vraie (`mcf_monde`) | option fausse : mêmes triangles au bit près que le modèle sans extra ; option vraie : 1 panneau, 2 triangles de moins dans l'index, 1 refus (« bois ») gardé comme mur |

Les 7,638 m/s avant le choc viennent du frein moteur sans commande (départ à 8,333 m/s), comme à l'étape 4.
Pas mesuré : coût CPU de `capsule` avec beaucoup de panneaux, vrai transport, contrôleur de piéton du jeu.

#### Voiture à 120 km/h contre un panneau de 0,02 m (retour de Boss, 2026-12-19, commit `2035e5314`)

Question de Boss : la vitre plane portée à 0,02 m (`EPAISSEUR_PANNEAU_MIN_M`) arrête-t-elle une voiture rapide, avec
le pas fixe de 1/30 s et les sous-pas actuels (1/500 s) ? **Oui : elle ne traverse pas.** L'épaisseur minimale de
collision de 0,1 m pour les véhicules n'est donc **pas codée**.

Test `voiture_a_120_km_h_ne_traverse_pas_un_panneau_mince` (`vitrine.rs`) : berline de 1 400 kg à 120 km/h
(33,33 m/s, 1,11 m par pas fixe), sans commande, contre un panneau intact de 1,6 × 2,2 × 0,02 m, seuil de
200 000 N·s (plafond de la fiche). Douze écarts de départ, de 0,5 à 1,6 m par pas de 0,1 m, 60 pas fixes chacun.
Enfoncement : distance de l'avant de la caisse derrière la face du panneau (négatif : devant la face).

| Écart de départ (m) | Premier pas de choc | Plus grande impulsion d'un pas (N·s) | Enfoncement maximal (m) | Enfoncement après 60 pas (m) | Vitesse après 60 pas (m/s) |
|---|---|---|---|---|---|
| 0,5 | 0 | 48 230 | 0,0023 | −0,0070 | 0,000 |
| 0,6 | 0 | 47 364 | 0,0046 | −0,0006 | 0,001 |
| 0,7 | 0 | 47 739 | 0,0014 | −0,0123 | 0,000 |
| 0,8 | 0 | 47 458 | 0,0081 | 0,0029 | 0,001 |
| 0,9 | 0 | 47 983 | 0,0013 | −0,0193 | 0,001 |
| 1,0 | 0 | 46 059 | 0,0014 | −0,0077 | 0,000 |
| 1,1 | 1 | 48 648 | 0,0003 | −0,0082 | 0,000 |
| 1,2 | 1 | 47 367 | 0,0093 | −1,4357 | 0,876 |
| 1,3 | 1 | 47 581 | 0,0012 | −0,0064 | 0,000 |
| 1,4 | 1 | 47 593 | −0,0036 | −2,0577 | 1,334 |
| 1,5 | 1 | 47 195 | 0,0038 | −0,0022 | 0,001 |
| 1,6 | 1 | 47 962 | 0,0024 | −0,0091 | 0,001 |

- **Enfoncement maximal des douze essais : 0,0093 m**, moins que l'épaisseur du panneau (0,02 m). Le test échoue si
  l'avant de la caisse passe derrière le dos du panneau (0,02 m).
- Le panneau ne cède pas : aucune rupture, aucune ligne dans la table, un plan, aucune anomalie. L'élan de la
  voiture (46 667 N·s) est sous le seuil.
- Raison, lue dans le code (`mcf_vehicule/src/physique.rs`, `lire_decor`) : le moteur lit les plans une fois par pas fixe, avec la boîte de la caisse gonflée du trajet du pas. Le
  plan du panneau est un demi-espace : les sous-pas ne peuvent pas le sauter. L'épaisseur de la boîte ne compte
  pas, tant que le centre de la caisse reste devant le panneau.
- Deux essais (1,2 m et 1,4 m) finissent avec la voiture à 1,4 m et à 2,1 m devant le panneau, encore en
  mouvement (0,9 et 1,3 m/s) : elle a rebondi. Les dix autres finissent contre le panneau, à l'arrêt.
- Limites : un seul modèle de voiture, choc de face, sol plan, sans commande. Pas essayé : choc en biais, choc par
  un coin, véhicule plus court que le trajet d'un pas, vitesse au-dessus de 120 km/h, épaisseur au-dessus de 0,02 m.

#### Correctif de l'étape 9a : un modèle garde un `-col` fixe hors de ses panneaux (2026-12-19)

Remarque d'Engine sur 8a, confirmée dans le code : le refus « modèle sans aucun `-col` fixe hors des panneaux »
écrit plus haut n'était **pas codé**. `glb.rs` refusait seulement un modèle sans aucun `-col` fixe. Si les seuls
`-col` fixes d'un modèle étaient ceux de ses panneaux, le modèle passait le contrôle « a un `-col` fixe » (dessiné
en modèle, pas en bloc), ses panneaux étaient acceptés, et avec `Options::panneaux_cassables` il n'avait plus aucun
`-col` dans l'index fixe.

Règle de Boss : un `-col` sort de l'index fixe seulement s'il appartient à un panneau **accepté** ; tout le reste
du modèle garde ses murs. Code :

- **`glb.rs`, `lire_modele_panneaux`** : après le contrôle de chaque panneau et le plafond par modèle, le lecteur
  cherche un `-col` fixe non vide qui n'appartient à aucun panneau accepté. Une vitre (règle « vitres = murs ») et
  un `-col` d'ouvrant ne comptent pas. S'il n'y en a pas, **tous** les panneaux du modèle sont refusés, avec l'avis
  `modèle sans -col fixe hors des panneaux cassables ; il reste un mur`. `cols` ne change pas.
- Un panneau refusé pour une autre raison (extra non valide, taille, plafond) reste un mur : son `-col` compte
  comme `-col` fixe du modèle. Les autres panneaux peuvent alors être acceptés.
- **`collisions.rs`, index** : garde pour un `ModeleGlb` qui ne vient pas du lecteur (ses champs sont publics). Si,
  sans les maillages des panneaux gardés, aucun mur fixe non vide du modèle ne reste dans l'index, tous ses
  panneaux sont refusés : aucun panneau listé, ses maillages restent dans l'index, un avis
  (`Monde::panneaux_refuses()`). Cette garde compte les vitres comme des murs : elle ne sait pas les distinguer.
- Les maillages des panneaux gardés sortent de l'index, et eux seuls. Le plafond du monde ne change pas.

Tests : `glb::tests::panneaux_refuses_si_le_modele_n_a_pas_d_autre_col_fixe` (le cas exact, deux panneaux sans
cadre, vitre et ouvrant seuls hors du panneau, panneau refusé qui sert de mur) ;
`collisions::tests::panneau_refuse_s_il_est_le_seul_mur_du_modele` (modèle construit sans le lecteur : dessiné en
modèle, 0 panneau, 2 triangles dans l'index, rayon arrêté par la vitre à 2 m).

Conséquence pour le contenu : une façade cassable a au moins un `-col` fixe hors de ses panneaux (cadre, mur,
sol). La fixture `facade()` en a quatre.

### 4.5 Réseau

Le moteur donne les types, les règles et les tests. Le branchement dans le protocole du jeu est une tâche de Game.

```text
EtatObjetReseau = id (u64), generation (u16), revision (u16), etat (u8),
                  morceaux_detaches (u32), poses_finales (une par morceau endormi, quantifiées)
PoseMorceau     = id, generation, morceau (u8), tick, position quantifiée, rotation quantifiée
EffetChoc       = id, generation, tick, point local, normale, materiau, graine   (perdable)
```

- `EtatObjetReseau` : canal fiable. `PoseMorceau` : séquencé, remplaçable. `EffetChoc` : non fiable.
- Règle du client : (génération, révision) plus grande gagne. Doublon et ancien message : ignorés.
- **Entrée dans une zone** : le serveur envoie l'état des objets modifiés des chunks entrants, avant les poses.
- **Joueur tardif** : il reçoit l'état, pas l'`EffetChoc`. Il ne rejoue ni le son ni les éclats.
- Le client n'envoie rien pour la destruction. Il n'existe aucun message « j'ai cassé ».
- Prédiction (Q-E6) : le client conducteur voit son choc sans délai par le même code. Hors du lot 1 si le temps
  manque ; noté dans la PR.

**Plan de l'étape 7 (module `reseau`, 2026-12-19)** — il précise et corrige le bloc ci-dessus. Les 4 conditions de
Boss (§ 11) sont les règles 1, 4, 5 et 3 de ce plan.

1. **Le serveur seul décide.** Le client envoie un seul message : `DemandeEtat` (2 octets, sans contenu). Il
   n'existe aucun message de dégât, de rupture ni de pose du client. La fonction du serveur qui lit un message de
   client (`Diffusion::recevoir`) ne reçoit pas la table : elle ne peut pas la changer.
2. **Sans lightyear dans `mcf_destruction`.** Le module donne des **trames d'octets** et leurs règles. Le jeu porte
   chaque trame dans un message de son protocole (tâche de Game). Raisons : aucune dépendance neuve, la preuve
   « serveur sans rendu » ne change pas, le build reste léger, et le lecteur est écrit à la main avec des bornes
   (pas de `serde` sur des données non fiables). Le build de l'étape 7 devient donc « léger », pas « moyen ».
3. **Version** : comme à l'étape 3. Le client garde (génération, révision) par objet connu. Il applique un état
   seulement si `Version::remplace` le dit. Doublon et ancien état : ignorés et comptés. Objet intact : (génération
   de la table, révision 0), gardé comme marque tant que sa cellule est dans la zone.
4. **Trames bornées en taille et en nombre.** Par client et par tick : une trame par canal au plus, 1 200 octets
   au plus par trame (`TRAME_MAX`).

| Trame | Canal demandé au jeu | Contenu | Borne par client et par tick |
|---|---|---|---|
| `Fiable` (serveur → client) | fiable et **ordonné** | opérations : `Zone`, `DebutCellule`, `FinCellule`, `Etat` | 16 états (`ETATS_PAR_TICK`), 64 opérations |
| `Poses` (serveur → client) | non fiable, séquencé | poses des pièces éveillées | 32 poses (`POSES_PAR_TICK`) |
| `Effets` (serveur → client) | non fiable | chocs de rupture du tick (son, éclats) | 8 effets (`EFFETS_PAR_TICK`), le reste est perdu et compté |
| `Demande` (client → serveur) | fiable | rien | 1 message lu par tick, 1 demande acceptée par 150 ticks |

   Tailles prévues (à mesurer) : en-tête de trame 7 octets (type, version du protocole, tick sur 32 bits, nombre) ;
   `Zone`, `DebutCellule`, `FinCellule` 5 octets ; `Etat` intact 18 octets ; `Etat` cassé 19 octets + 2 par pièce
   + 18 par pièce endormie (lampadaire endormi : 39 ; maximum, 32 pièces endormies : 659) ; pose 29 octets ;
   effet 26 octets ; `Demande` 2 octets.

```text
Etat  = id (u64), generation (u16), revision (u16), cellule (2 × i16), etat (u8),
        si cassé : nombre de pièces (1 à 32), puis par pièce, numéros croissants :
        numero (u8), code (u8 : libre, endormi, retiré), pose quantifiée si endormi
Pose  = id (u64), generation (u16), numero (u8), pose quantifiée        (tick dans l'en-tête)
Effet = id (u64), generation (u16), point du choc quantifié, impulsion (f32)
Pose quantifiée (18 octets) = position 3 × i32 en millimètres ; rotation « 3 plus petites composantes »,
        3 × 15 bits + 2 bits
```

   Corrections du bloc du haut : la liste des pièces remplace le masque `morceaux_detaches` (les numéros vont de
   0 à 32) ; l'effet ne porte ni normale, ni matériau, ni graine (le matériau est dans la fiche, la graine se
   calcule depuis l'identifiant et la génération : `graine_effet`) ; la `cause` n'est jamais envoyée à un client.
5. **Limite de débit de l'état complet.** Un client neuf reçoit l'état de sa zone sans le demander. `DemandeEtat`
   sert après une trame refusée. Le serveur lit 1 message par client et par tick, et accepte 1 demande par
   150 ticks (5 s à 30 Hz). Le reste est refusé et compté par client (`refus`, donné au jeu). Une demande
   acceptée relance seulement le parcours des 25 cellules de la zone : son coût par tick reste celui de la règle 4.
6. **Zone d'intérêt** (M14, Q-E4) : cellules de 100 m, carré de 5 × 5 cellules autour du client (200 à 300 m). Le
   jeu donne la position du client (`placer_client`). Un objet est dans la cellule du centre de sa boîte
   intacte. Le serveur envoie `Zone` quand la cellule du client change ; le client oublie alors les objets des
   cellules sorties. Un état hors de la zone annoncée est refusé par le client.
7. **File bornée et fusionnée par `Id`** (M5). Par client : une file de 1 024 identifiants au plus (`FILE_MAX`),
   et un curseur par cellule à parcourir (25 au plus). La file garde des identifiants, pas des états : l'état est
   lu dans la table à l'envoi, le dernier état remplace donc toujours. Cellule entrante : parcours de ses lignes
   par le curseur, les plus proches d'abord. File pleine : elle est vidée et la zone est parcourue de nouveau ;
   rien n'est perdu.
8. **Parcours avec balayage** (demande acceptée, file pleine) : `DebutCellule` marque les lignes du client dans
   la cellule ; chaque état reçu retire la marque ; `FinCellule` supprime les lignes encore marquées (objets
   remis entre-temps). Aucun retour visible à l'intact pendant le parcours.
9. **Règle des poses** : le client applique une pose si la ligne est connue, la génération égale, la pièce
   `Libre`, et le tick plus récent que la dernière pose de la pièce et pas plus ancien que le dernier état de
   la ligne. Sinon elle est ignorée et comptée. Plus de 32 pièces éveillées dans la zone : envoi à tour de rôle.
10. **Lecture stricte** (données non fiables, des deux côtés) : taille vérifiée avant toute lecture, version du
    protocole, codes connus, nombres bornés, numéros croissants de 0 à 32, quaternion de norme 1, aucun octet
    en trop. Une trame non valide est refusée **en entier**, sans effet. Aucune allocation ne dépend d'un nombre
    lu dans la trame. Le client garde 20 000 lignes et 4 096 marques d'objet intact au plus.
11. **Reconnexion** : `retirer_client` puis `ajouter_client` ; le client repart d'un `Recepteur` vide. **Joueur
    tardif** : il reçoit les états par le parcours de sa zone, jamais un effet passé.
12. **Bornes du serveur** : 1 024 clients (`CLIENTS_MAX`). Travail par client et par tick borné par la règle 4
    et par les 25 cellules.

Preuves prévues (tests en mémoire, `reseau.rs`, sans transport) :

- 2 clients dans la zone, rupture, sommeil, remise : les deux `Recepteur` égalent la table (versions égales,
  poses à la quantification près) ;
- reconnexion après des changements, et joueur tardif : même état final, 0 effet reçu par le tardif ;
- client à 1 km : 0 octet ; il entre dans la zone : il reçoit l'état, avant les poses ;
- 500 ruptures au même tick : 16 états et 1 200 octets au plus par tick, tout arrive ; 2 000 ruptures (file
  pleine) : même état final ;
- doublon, trame rejouée, ancienne version : ignorés ; génération près de 65 535 : l'ordre tient ;
- trame coupée à chaque longueur, octets au hasard (graine fixe) : refus sans panique et sans effet ;
- demandes en rafale : 1 acceptée par 150 ticks, refus comptés ; tout autre type de trame vers le serveur : refusé ;
- octets par message et par scénario, mesurés et écrits ici (chiffres bruts).

**Retour de Boss sur le plan (2026-12-19)** : plan validé, avec deux ajouts faits dans la même étape.

1. **Décor distant** : avec la zone proche seule, un client voit au-delà la copie intacte de la carte. Le mandat
   l'interdit. Ajout : un **résumé** pour un rayon plus grand (1 km par défaut, réglable) : identifiant,
   génération, état discret (cassé ou retiré), sans pose ni effet.
2. **Robustesse du lecteur** : 100 000 trames aléatoires ou coupées, graine fixe ; jamais de panique, aucune
   allocation au-delà des bornes, une erreur rendue et comptée.

**Précisions de l'étape 7 (code du 2026-12-19, `reseau.rs`)** — elles corrigent le plan où le code diffère :

- **Deux zones** (corrige la règle 6). Zone proche : carré de 5 × 5 cellules (`RAYON_PROCHE` = 2 ; 200 à 300 m) :
  état complet, poses, effets. Zone du résumé : `RAYON_RESUME` = 10 cellules par défaut (1 000 à 1 100 m),
  réglable de 2 à 20 (`Diffusion::avec_rayon_resume`) : opération `Resumes`. Au-delà : rien, pas un octet.
  L'opération `Zone` porte la cellule du client et le rayon du résumé (6 octets).
- **Résumé** : `Resumes` = cellule, nombre, puis par objet : identifiant (u64), génération (u16), état (u8 : cassé,
  ou retiré quand toutes les pièces sont retirées). 11 octets par objet, 6 par groupe de cellule ; 64 résumés
  par client et par tick (`RESUMES_PAR_TICK`). Le serveur envoie un résumé seulement quand l'objet change **vu
  de loin** : naissance, remise, autre génération, toutes les pièces retirées. Le sommeil d'une pièce ne donne
  aucun octet au loin. La remise d'un objet lointain passe par l'état « intact » (18 octets).
- **Règle du résumé chez le client** : pas de révision. Une génération plus récente remplace ; dans une même
  génération, « retiré » remplace « cassé », jamais l'inverse (une pièce retirée revient seulement avec la
  remise). Un état complet remplace le résumé de la même génération (le client approche). Quand une cellule sort
  de la zone proche, le client garde l'objet et oublie ses pièces. Pour le rendu : `LigneClient::revision` est
  `None`, le client cache la copie intacte et montre la variante simple (socle seul).
- **Balayage global** (corrige la règle 8) : `DebutBalayage` et `FinBalayage` valent pour toute la zone, pas par
  cellule (1 octet chacun, au lieu de 5 par cellule pour 441 cellules). Le serveur parcourt seulement les
  cellules qui ont des objets cassés.
- **Budgets des parcours** : les états complets (16) et les résumés (64) ont chacun leur budget par tick. Un
  budget atteint n'arrête pas l'autre genre. Un objet remis compte comme un état.
- **Client** : `Recepteur::recevoir` lit les 3 trames ; `prendre_effets`, `prendre_modifies` (pour le rendu),
  `pose`, `ligne`, `demande`. Une trame fiable refusée met la demande en attente ; `DebutBalayage` la retire.
- **Effets** : un effet déjà reçu (même objet, même génération) ou d'une vie passée est ignoré. 64 effets en
  attente au plus chez le client.
- **Serveur** : `Diffusion::ajouter_client`, `retirer_client`, `placer_client` (position donnée par le jeu,
  jamais par un message), `apres_pas` (une fois par pas, après `publier`), `trames` (par client),
  `recevoir`, `refus`, `reprendre` (table rechargée). Le coût de `apres_pas` est proportionnel aux changements
  du pas multipliés par le nombre de clients ; sans changement, il ne parcourt aucun client.
- **Limite** : les pièces d'un objet se voient dans la zone proche seulement (200 à 300 m). Au-delà, le client
  n'a pas leurs poses : un mât couché à 400 m n'est pas affiché. À juger à l'écran à l'étape 9.

**Mesures de l'étape 7 (2026-12-19, tests de `reseau.rs`, en mémoire, sans transport)** — brutes. Les octets sont
ceux des trames du module ; l'enveloppe du protocole du jeu (lightyear, UDP) n'est pas comptée. Les valeurs sont
celles du format final, après les deux leviers de débit (plus bas : « Retour de Boss sur l'étape 7 »). Entre
parenthèses : la valeur du premier format (commit `de6beb4e9`), quand elle a changé.

**Mesures refaites le 2026-12-19 avec la génération du nom court** (commit `0ac17cfa5`, plus bas : « Génération du
nom court »). « Sans génération » : la valeur du format à deux leviers, sans l'octet de génération.

| Message | Octets |
|---|---|
| En-tête de chaque trame (type, version, tick, nombre) | 7 |
| `Demande` du client | 2 |
| Trame fiable, `Zone` seule | 13 (7 + 6) |
| Trame fiable, lampadaire cassé, pièce libre | 35 (7 + 28) (sans génération : 34 ; premier format : 28) |
| Trame fiable, lampadaire, pièce endormie | 47 (7 + 40) (sans génération : 46) ; 53 si la pièce est à plus de 32 m de l'objet |
| Trame fiable, objet remis (intact) | 25 (7 + 18) |
| Trame fiable, objet de 32 pièces endormies à plus de 32 m (le plus grand état) | 673 (7 + 666) (sans génération : 672 ; premier format : 666) |
| Trame fiable, résumé d'un objet lointain | 24 (7 + 6 + 11) ; 11 par objet de plus dans la même cellule |
| Trame de poses, 1 pose | 23 (7 + 16 par pose) (sans génération : 22 ; premier format : 36, 29 par pose) ; 32 poses : 519 ; 22 par pose si la pièce est à plus de 32 m de l'objet |
| Trame d'effets, 1 effet | 33 (7 + 26 par effet) ; 8 effets : 215 |

| Essai | Résultat |
|---|---|
| Scénario d'un lampadaire, 152 ticks (rupture, 119 poses de chute, sommeil), client proche | 2 865 octets : 95 fiables (zone, rupture, sommeil), 2 737 de poses, 33 d'effet (sans génération : 2 744, dont 2 618 de poses ; premier format : 4 404, dont 4 284 de poses). Deux clients proches : mêmes octets |
| Même scénario, client à 600 m | 37 octets (zone 13, résumé 24) ; 0 pose, 0 effet ; le sommeil ne donne aucun octet |
| Client à 5 km | 0 octet après sa trame de zone |
| Reconnexion (2 objets cassés, 1 pièce en vol) | 104 octets au premier pas (sans génération : 101 ; premier format : 109) : l'état de la zone et la pose, 0 effet passé |
| Joueur tardif, même monde | 81 octets fiables, 23 de poses, 0 effet (sans génération : 79 et 22 ; premier format : 73 et 36) |
| 500 ruptures au même tick, 1 client proche | état complet en 32 ticks (16 états par tick) ; 14 237 octets fiables (sans génération : 13 737 ; premier format : 10 737) ; plus grande trame 455 octets (sans génération : 439 ; premier format : 343) ; file au plus 484 identifiants ; 8 effets envoyés (215 octets), 492 perdus et comptés |
| 2 000 ruptures en 2 pas dans la zone de 1 km (file pleine, 1 débordement) | état complet en 32 ticks ; 28 019 octets fiables (sans génération : 27 861 ; premier format : 27 165) ; aucun objet connu ne repasse par l'intact ; 4 remises et 1 rupture pendant le parcours : état final égal à la table |
| 100 pièces éveillées dans la zone proche | 32 poses par tick, chaque pièce a sa pose en 4 ticks |
| Quantification, 20 003 poses (monde de ± 16 km) | écart maximal 0,5000 mm et 0,000 131 rad (1,01 mm au bout d'un mât de 7,7 m) |
| Génération de la table de 65 530 à 14 (rebouclage), 20 vies d'un objet | 0 état ignoré, client égal à la table à chaque pas |
| 100 000 trames hostiles (graine fixe : hasard, en-tête valide + hasard, trame valide abîmée, trame coupée) | client : 88 608 refusées (erreur rendue, comptée, état inchangé), 11 392 valides (trames abîmées qui restent bien formées), 0 panique, toutes les bornes tenues ; serveur : 100 000 refusées, table inchangée. Sans génération : 88 704 et 11 296 |
| Demandes en rafale, 10 par tick pendant 300 ticks | 3 acceptées (ticks 10, 160, 310), 3 000 refus comptés |
| 20 pièces éveillées de 20 objets, près de leur objet, 1 client proche | 327 octets par tick (7 + 20 × 16), 9 810 octets/s à 30 Hz (sans génération : 307 et 9 210, soit + 6,5 % ; premier format : 587 et 17 610, soit − 44,3 %) |

Limites des mesures, à connaître :

- **Pas de transport** : les trames passent d'une fonction à l'autre en mémoire. La perte, le retard et le
  désordre d'un vrai réseau ne sont pas essayés ; les règles de version et de tick sont essayées par des rejeux.
- **Poses synthétiques** : les tests donnent des poses écrites à la main. La chaîne véhicule → `corps` →
  `reseau` n'est pas exécutée d'un bout à l'autre (étape 9, démo).
- **Coût CPU non mesuré** avec beaucoup de clients (étape 10). Le coût d'un changement est proportionnel au
  nombre de clients.
- **« Aucune allocation au-delà des bornes »** : prouvé par la forme du lecteur (tableaux de taille fixe, aucun
  `Vec` dimensionné par la trame) et par les bornes vérifiées après chaque trame ; pas par un compteur
  d'allocations.
- **Trames abîmées acceptées** : un octet changé dans une pose ou un identifiant donne une trame bien formée.
  Le module ne peut pas la distinguer. L'intégrité vient du transport du jeu (canal chiffré et authentifié).

**Exigence pour le transport du jeu (décision de Boss, 2026-12-19, à faire par Game).** Le module `reseau` ne
signe rien et ne chiffre rien. Avant de porter les trames, Game doit vérifier, et écrire dans sa doc, que son canal :

- **authentifie chaque paquet** (netcode de lightyear avec jeton de connexion, ou équivalent). Un canal en clair
  qu'un tiers peut modifier sur le chemin ne convient pas : ce tiers pourrait écrire de faux états du décor chez un
  client, ou de fausses demandes au nom d'un autre client ;
- **lie chaque paquet à une session** : `IdClient` vient de la session authentifiée du serveur, jamais d'un champ
  du paquet ;
- **refuse le rejeu** d'un paquet d'une autre session. Dans une même session, les règles de version et de tick du
  module font le reste.

Sans ces trois points, les parades M7, M9 et M18 du § 6 ne tiennent pas contre un attaquant placé sur le chemin.

**Retour de Boss sur l'étape 7 (2026-12-19) et leviers de débit.** Étape acceptée. Boss juge le débit des poses
trop haut pour 60 à 80 joueurs dans une rue (17 610 octets/s par client pour 20 pièces éveillées). Deux leviers
sont codés. Ils changent le format du plan : dans les trames du plan plus haut, lire `Etat` et `Pose` comme ci-dessous.

- **Position relative à l'objet.** L'état d'un objet cassé porte son **origine** : 4 octets (x et z en mètres dans
  la cellule, y en mètres). C'est le centre de sa boîte intacte, ramené au mètre. Une position est écrite en écart
  à cette origine, au millimètre, sur 3 × i16 (± 32,767 m) : 6 octets au lieu de 12. Au-delà, repli en position
  absolue (3 × i32) : code de pièce 3 dans l'état, bit 7 de l'octet du numéro dans la trame des poses. La précision
  ne change pas (0,5 mm au plus).
- **Nom court.** L'état d'un objet cassé porte un nom de 2 octets (0 à 65 534). La trame des poses écrit ce nom
  à la place de l'identifiant et de la génération : 2 octets au lieu de 10. Le serveur donne un nom par **vie** de
  l'objet (identifiant et génération) : une remise puis une rupture donnent un autre nom. Un nom rendu est repris
  après tous les autres (file) : avec 20 000 lignes au plus, il faut au moins 45 535 ruptures avant sa reprise.
  Le client garde le nom dans la ligne, et une table du nom vers l'objet (65 535 entrées au plus). Il applique une
  pose seulement si le nom mène à une ligne qui porte ce nom, connue en détail, avec les règles de tick d'avant.
  Nom inconnu ou périmé : pose ignorée et comptée, sans erreur.
- Pose : nom (2), numéro (1), position (6), rotation (6) = **15 octets** (avant : 29). État cassé : + 6 octets
  (origine et nom), pose d'une pièce endormie − 6. Depuis la génération du nom court (plus bas) : 16 octets par
  pose, et + 7 octets par état cassé.
- **Choix écarté** : la table de correspondance en tête de la trame des poses (proposition de Boss). Elle ne gagne
  rien quand chaque objet a une seule pièce éveillée, ce qui est le cas du lampadaire : 10 octets par objet et
  14 par pose = 24, contre 23. Le nom donné une fois par l'état, sur le canal fiable, gagne dans tous les cas.
- **Défaut trouvé par le test et corrigé** : après `Diffusion::reprendre` (table rechargée), les objets changent de
  nom, mais le client refusait l'état de même version, donc le nouveau nom. Les poses étaient alors ignorées.
  Maintenant, un état de même version, pas plus ancien, donne son nom à la ligne.
- **Coût** : un état de plus sur le serveur (file des noms, 128 Ko au plus) et sur le client (table des noms).
  Les états sont plus gros de 6 octets : une inondation de 500 ruptures passe de 10 737 à 13 737 octets fiables.
- **Limite** : si la trame fiable d'un client a plus de 45 535 ruptures de retard, une pose peut bouger un instant
  la pièce d'un autre objet chez ce client. Le serveur n'est pas touché, et l'état suivant corrige. Non essayé.
- **Correctif après la relecture d'Engine (2026-12-19).** Un nom repris par un autre objet : la ligne de l'ancien
  objet perd son nom chez le client (`Recepteur::nommer`). Sans ce correctif, une pose du nouvel objet pouvait
  être lue avec deux lignes du même nom. Test : `nom_court_repris_par_un_autre_objet`.
- **Limite qui reste** (vue avec Engine, risque très faible) : un nom passe de l'objet A à l'objet B. La trame des
  poses n'est pas fiable : une pose de B peut arriver **avant** l'état de B. Le client a encore le nom chez A : la
  pose bouge un instant une pièce de A, si elle a le même numéro. L'état de B, puis l'état suivant de A, corrigent.
  Le serveur n'est pas touché. Il faut au moins 45 535 ruptures entre les deux usages du nom. Parade possible, non
  codée : un octet de génération du nom dans chaque pose (16 octets au lieu de 15). **Décision de Boss : à coder.
  Fait, point suivant.**
- **Génération du nom court (décision de Boss, codée le 2026-12-19, commit `0ac17cfa5`).** Le nom court a deux
  parties : une **place** (u16, 0 à 65 534) et la **génération de la place** (u8). La génération vaut 0 au premier
  usage de la place, puis avance d'un à chaque reprise de la place par le serveur, modulo 256. L'état d'un objet
  cassé porte les deux (3 octets au lieu de 2) : sans cet octet dans l'état, le client ne connaît pas la génération.
  Chaque pose porte les deux : place (2), génération (1), numéro (1), position (6), rotation (6) = **16 octets**
  (22 en position absolue). Le client garde le nom entier dans la ligne. Une pose dont la place mène à une ligne
  d'une autre génération est **ignorée et comptée** (`poses_ignorees`). Lecture stricte : place absente (0xFFFF)
  avec une génération non nulle = trame refusée.
  - Cas fermé : la place passe de A à B, une pose de B arrive avant l'état de B. La pièce de A ne bouge pas
    (test `pose_d_une_place_reprise_avant_l_etat_du_nouvel_objet`). Contre-épreuve dans le même test : la même pose
    avec la génération de la ligne de A bouge la pièce de A. La génération est donc la seule parade de ce cas.
  - Coût : + 1 octet par pose et + 1 octet par état d'objet cassé (tableaux plus haut) ; sur le serveur, un octet
    par place déjà reprise (65 535 octets au plus). Débit de 20 pièces éveillées : 9 810 octets/s, au-dessus de
    l'hypothèse du mandat (9 600). Levier restant, non codé : poses un tick sur deux.
  - Limite qui reste : la même place reprise 256 fois pendant qu'un client garde la ligne du premier objet, sans
    aucun état reçu entre-temps. Il faut au moins 256 × 45 535 ruptures. Non essayé.
  - Variante non retenue, à connaître : un seul **bit** de génération dans l'octet du numéro (bit 6 libre) garde
    la pose à 15 octets et ferme le même cas pour une seule reprise. Boss a décidé l'octet.
- Levier **non codé**, en attente de l'essai avec un vrai transport (étape 10) : poses un tick sur deux.
- Version du protocole : toujours 1. Le premier format n'a servi à aucun client.

### 4.6 Rendu (feature `rendu`)

- `fusion.rs` : `MORCEAU_<n>`, `SOCLE` et `SOCK_*` deviennent des frontières (petit changement dans `mcf_monde`).
- Rupture : l'entité du nœud `MORCEAU_<n>` de l'instance posée suit la pose reçue. C'est la **même entité** : la
  pièce intacte et la pièce cassée ne sont jamais affichées ensemble.
- Lumière : posée sur `SOCK_LUMIERE`. Elle suit le morceau. À `FonctionCoupee`, l'entité de lumière est retirée.
  `mcf_ambiance` n'est pas modifié.
- Vitrine ouverte : nœud du panneau masqué. Éclats : particules du client, bornées, sans collision.
- Chunk rechargé : l'état reçu est appliqué **avant** que le modèle soit visible. Pas de retour à l'intact.
- Démo `demo_destruction` : rue de nuit, un lampadaire, une vitrine, une voiture, entrées rejouables, `--mesure`.

#### Plan de l'étape 9 (2026-12-19, à valider par Boss)

Aucun build du rendu avant l'accord de Boss sur ce plan. Les points « à vérifier » le sont au début de la
sous-étape, avant le code ; un écart avec ce plan est écrit ici et remonté.

**Règles.**

1. **Le rendu lit seulement l'état du client** (`Recepteur`) : lignes, poses, effets. Il ne lit jamais la table du
   serveur, même dans la démo. La démo prouve donc le chemin d'un vrai client.
2. **Le rendu ne décide rien.** Aucune collision, aucun état, aucun message ne part du module `rendu`.
3. **Une seule entité par pièce.** La pièce cassée est l'entité du nœud `MORCEAU_<n>` de l'instance posée : la
   pièce intacte et la pièce cassée ne sont jamais affichées ensemble.
4. **Pas de retour à l'intact.** L'état connu du client est appliqué dans l'image où les nœuds du modèle
   apparaissent, avant le premier affichage du modèle.
5. **Tout est borné** : éclats par effet et en tout, pièces déplacées par image (pièces éveillées seulement),
   avertissements (un par modèle).
6. **`mcf_ambiance` n'est pas modifié.** Le module se sert de ses types publics (`LumiereLocale`,
   `AllumageDeNuit`).

**Découpage : trois commits.**

| Sous-étape | Contenu | Build |
|---|---|---|
| 9a | `mcf_monde` : frontières de fusion, identité du décor posé (zone d'Engine, relecture d'Engine) | lourd |
| 9b | `mcf_destruction`, feature `rendu` : module `rendu` et ses tests sans fenêtre | lourd |
| 9c | exemple `demo_destruction`, captures, mesures | lourd, puis exe d'essai |

**9a, `mcf_monde`** (deux changements, les plus petits possibles) :

- `rendu/fusion.rs`, `est_frontiere` : les nœuds `MORCEAU_<n>`, `SOCLE` et `SOCK_*` deviennent des frontières.
  Leurs maillages ne sont plus fusionnés dans l'objet entier : chaque pièce garde son entité. Un modèle sans ces
  noms : même fusion qu'avant (test). Coût attendu : un modèle cassable a (pièces + socle + reste) × matériaux
  maillages, au lieu d'un par matériau. Mesuré sur la fixture (entités maillées avant et après).
- `rendu/bati.rs` : la racine d'un objet du décor porte un composant public `ModeleDecor(pub Id)`, comme
  `ModeleBatiment(pub Id)` pour un bâtiment. Sans lui, le module `rendu` ne trouve pas l'entité de l'objet `Id`
  (la table `Id` → entité de `McfBatiPlugin` est privée). Aucun autre changement : `NoeudModele(indice)` existe.
- Aucun champ en plus dans les types que le jeu construit par littéral.

**9b, `mcf_destruction::rendu`** (feature `rendu` = rendu de Bevy, `mcf_monde/rendu`, `mcf_ambiance/rendu` ;
fausse par défaut : le serveur ne change pas, la preuve par `cargo tree` est refaite) :

- `McfDestructionRenduPlugin`, et deux ressources que l'hôte remplit : `EtatClient` (le `Recepteur` : le jeu lui
  donne les trames) et `ModelesCassables` (par modèle : `Definition` déjà validée → nœud de chaque pièce, nœud du
  socle, socket de lampe). Le module ne lit aucun fichier.
- **Objet posé** (`ModeleDecor(id)`) : pièce `Libre` → l'entité du nœud suit la pose reçue (pose du monde ramenée au
  repère du parent) ; pièce `Endormi` → pose finale de l'état ; pièce `Retire` → masquée. Ligne du résumé (sans
  détail, objet à plus de 300 m) : toutes les pièces masquées, socle seul. Objet remis : poses d'origine du modèle,
  pièces visibles.
- **Lissage des poses** : interpolation entre les deux dernières poses reçues, avec 100 ms de retard (3 ticks à
  30 Hz). Sans pose depuis 250 ms : la pièce reste à la dernière pose (pas d'extrapolation). Le sommeil amène la
  pièce à sa pose finale en 100 ms.
- **Lumière** : pour un modèle dont la fiche a `lumiere`, une lumière enfant du nœud `SOCK_LUMIERE`
  (`LumiereLocale`, `AllumageDeNuit::Lampadaire`). Elle suit la pièce qui la porte. Règle du client au lot 1 :
  objet cassé = entité de lumière retirée ; objet remis = lumière reposée. À vérifier à l'écran (E12) : aucune
  ombre fixe du mât après la rupture.
- **Vitrine** (`ModeleBatiment(batiment)` + `NoeudModele(indice)` → `id_panneau`) : panneau ouvert = nœud du
  panneau masqué ; remise = visible.
- **Éclats** : à chaque `EffetChoc` lu (`prendre_effets`), des éclats partent du point du choc. Graine =
  `graine_effet` (même dessin chez tous les clients). 24 éclats par effet, 192 en vie au plus, 1,5 s de vie,
  gravité simple, sans collision, un seul maillage et un seul matériau partagés. Système propre au module (aucun
  changement dans `mcf_ambiance`). Le joueur tardif ne reçoit pas l'effet : aucun éclat.
- **Son** : pas au lot 1. Le module redonne les `EffetChoc` lus à l'hôte (message Bevy) : le jeu jouera le son.
- **Modèle rechargé** (chunk sorti puis rentré) : à l'apparition des `NoeudModele` d'une racine, l'état du client
  est appliqué dans la même image.
- **Erreur de contenu** : nœud de pièce absent du modèle affiché (modèles différents au serveur et au client) →
  un avertissement par modèle, l'objet garde ses autres pièces, jamais de panique.

**9c, `demo_destruction`** (exemple de `mcf_destruction`, `required-features = ["rendu"]`) :

- Scène : rue de nuit, sol, la façade d'essai (2 vitrines), le lampadaire d'essai allumé, une berline. Les
  modèles sont les fixtures générées par le code, écrites dans un dossier temporaire hors du dépôt.
- **Chemin du jeu** : la démo écrit une carte minuscule dans ce dossier (un lampadaire posé, un bâtiment avec la
  façade), ouvre un `Monde` (`Options::panneaux_cassables`) et affiche par `McfBatiPlugin`. Serveur et client dans
  le même processus : pas fixe de 30 Hz, `Vehicule::avancer` contre `SolDestruction` (`Obstacles`, `Vitrines`,
  `Corps`), `publier`, `Diffusion` ; puis les trames en mémoire vers le `Recepteur` du client, que le rendu lit.
  À vérifier au début de 9c : coût d'écriture de cette carte par `mcf_carte`. Repli si ce coût est trop grand :
  la démo pose les deux modèles elle-même, et le chemin `Monde` → `McfBatiPlugin` reste à prouver par Game.
- Entrées : clavier (comme `demo_vehicule`), ou `--rejeu` : scénario fixe (la voiture casse le lampadaire, recule,
  puis ouvre une vitrine), le même à chaque lancement. `--tardif` : un second `Recepteur` naît après les chocs ;
  une touche affiche sa vue (même état, aucun éclat). `--retard <ticks>` : les trames arrivent en retard.
- `--mesure` : avec `--rejeu`, écrit les chiffres bruts et quitte. CPU du pas du serveur par partie (véhicule,
  obstacles, corps, diffusion : moyenne et maximum en µs) ; temps d'image moyen et maximal avant le choc, pendant
  la chute, après le sommeil ; entités maillées et lumières avant et après ; octets par seconde. « Coût GPU » : le
  temps d'image sans synchronisation verticale, en profil dev, noté comme tel (pas de compteur GPU). Mesure
  « avant » : la même scène avec les deux familles coupées (`ReglagesDestruction`).
- Captures réelles (skill `mcf-essai-ecran`, fenêtre en tâche de fond) : rue intacte la nuit ; lampadaire cassé,
  lumière coupée ; vitrine ouverte avec éclats ; vue du joueur tardif.

**Menaces en plus du § 6.**

| Menace | Parade | Test |
|---|---|---|
| Rafale d'effets (8 par tick) : trop d'éclats | 24 par effet, 192 en vie, le reste n'est pas créé | oui |
| État d'un objet dont le modèle n'est pas affiché, ou nœud absent | rien n'est créé pour lui ; avertissement borné | oui |
| Pose hostile (trame valide, position lointaine) | le lecteur borne déjà la position (monde) ; le rendu ne fait que déplacer une entité | — |
| Client modifié qui montre un état faux | sans effet sur le serveur (M8) | — |

**Preuves prévues.** 9a : tests des frontières, fusion inchangée sans les noms. 9b : tests sans fenêtre (monde ECS,
aucun GPU) : état appliqué dans l'image d'apparition, pièce déplacée, endormie, masquée, remise ; résumé = socle
seul ; lumière retirée puis reposée ; vitrine masquée ; plafond des éclats ; `cargo tree` sans rendu pour le
serveur. 9c : captures, sortie brute de `--mesure`, deux lancements de `--rejeu` avec le même état final.

**Builds.** Tous lourds, par `garde-fable.ps1`, `-j 1`, en alternance avec Engine par « fini ». Risque : un jeu de
features de Bevy qui n'est pas déjà dans `moteur-dev` recompile Bevy (27 min, 7 Go). Parade : compiler avec
`-p mcf_monde` dans la même commande (features des artefacts présents) ; si « Compiling bevy » paraît, le
garde-fou arrête et je remonte à Boss. L'exe de la démo est un exe d'essai : « fini » après sa fermeture.
Disque : `I:` à surveiller (seuil de Boss : 6 Go).

**Pas dans cette étape.** Sons, débris contre les roues (lot 2), état « fissuré », allumage des lampadaires
livrés depuis leur fiche et déplacement de la table des lampes de l'éditeur (décision 6 : proposé après le
lot 1, quand les modèles livrés ont une fiche), carte d'Aroun, vrai transport.

**Questions pour Boss.**

1. `ModeleDecor(pub Id)` sur la racine du décor posé (`mcf_monde`, zone d'Engine) : accord ?
2. Démo par une carte minuscule et `McfBatiPlugin` (chemin du jeu), avec le repli décrit : accord ?
3. Éclats par un système propre au module, bornes 24 / 192 / 1,5 s : accord ?
4. Lissage : 100 ms de retard (Q-E6 disait 150 ms) : accord ?
5. Décision 6 (table des lampes) hors de l'étape 9 : accord ?

**Réponses de Boss (2026-12-19) : plan accordé, créneau lourd accordé** (alternance avec Engine par « fini »).
Elles corrigent le plan ci-dessus.

1. `ModeleDecor(pub Id)` dans `bati.rs` : **oui**. Commit à part, relu par Engine.
2. Carte minuscule écrite par le code et `McfBatiPlugin` : **oui**, c'est le chemin du jeu. Repli accepté seulement
   avec une mesure du coût, dite à Boss.
3. Éclats : **oui, avec des niveaux de qualité** : bas = 8 par effet, moyen = 16, haut = 24. Aucune ombre portée
   par un éclat.
4. Lissage : 100 ms par défaut, **réglable**. À vérifier avec `--retard` (gigue et 2 % de perte) : si les pièces
   sautent, 150 ms. Donner la mesure.
5. Table des lampes : le **déplacement** de la table attend la fin du lot 1. Mais le lampadaire doit être **allumé
   par sa fiche** (champ `lumiere`, `SOCK_LUMIERE`) dans la démo **et dans le jeu**, et s'éteindre à la rupture :
   c'est dans l'étape 9. C'est le défaut signalé par Aroun (« un lampadaire ne génère pas de lumière »), et la
   scène du mandat commence par là. Les valeurs par défaut du champ `lumiere` sont celles de la table de l'éditeur.

Conséquences pour le plan : la démo a une option de perte et de gigue des trames, en plus de `--retard` ; le
module `rendu` allume un objet par sa fiche pour tout modèle qui a une fiche avec `lumiere`, par le chemin de
`McfBatiPlugin` (pas seulement dans la démo) ; les valeurs par défaut de `lumiere` sont à comparer à
`mcf_editor/src/conception/lampes.rs` au début de 9b. Disque : arrêter tout build si `I:` passe sous 5 Go.

Comparaison faite le 2026-12-19, sans build (`fiche.rs`, `lampes.rs:50-188`) :

- La fiche d'essai (`FICHE_LAMPADAIRE`) a déjà les valeurs de `street_lamp_single_arm6m` : 9 000 lm, 30 m,
  demi-angle de 1,0 rad, lumière froide.
- Dans la fiche, `lumens` et `portee_m` sont obligatoires ; `demi_angle_rad` absent = globe ; `chaude` absent =
  froide. Il n'y a donc pas de valeur par défaut à aligner pour ces champs.
- Le module `rendu` reprend les réglages de `lampes::poser` : couleur chaude (1,0 ; 0,82 ; 0,6) ou froide (0,92 ;
  0,95 ; 1,0), rayon de 0,15 m (spot) ou de 0,2 m (globe), angle intérieur = 0,4 × l'angle extérieur, conversion
  du flux d'un spot (`intensite_spot`), fondu de 80 à 120 m, lumière candidate au budget d'ombres,
  `AllumageDeNuit::Lampadaire`. La direction et la place viennent de `SOCK_LUMIERE`, pas d'une table.

#### Étape 9a, codée (2026-12-19) : `mcf_monde`

Trois changements, dans cet ordre (décision de Boss : la remarque d'Engine d'abord).

1. **Panneaux** (`glb.rs`, `collisions.rs`) : § 4.4, « Correctif de l'étape 9a ».
2. **Frontières de fusion** (`rendu/fusion.rs`) : `est_piece_cassable(nom)` est vrai pour `MORCEAU_<n>` (des
   chiffres seulement), `SOCLE` et `SOCK_*`, noms exacts en majuscules. `est_frontiere` l'appelle. Les maillages
   sous une pièce sont fusionnés dans la pièce, dans son repère : le nœud de la pièce bouge seul. Une vitrine était
   déjà une frontière (son nœud a des extras). Un modèle sans ces noms : même fusion qu'avant
   (`scene_fusionnee_par_groupe` ne change pas, et le test neuf compare les deux cas).
3. **Identité du décor posé** (`rendu/bati.rs`) : composant public `ModeleDecor(pub Id)` sur la racine d'un objet
   du décor, exporté par `mcf_monde::rendu`. `Id` = clé de `Monde::decor()`. La fonction privée `poser` prend un
   `IdentitePose` (bâtiment ou décor) à la place de `Option<Id>`. Aucun champ en plus dans un type public.

Mesure brute (test `pieces_cassables_gardees_hors_de_la_fusion_de_l_objet`, arbre de `fixture::lampadaire`, un
matériau, monde ECS sans GPU) :

| Lampadaire d'essai | Avant 9a | Après 9a |
|---|---|---|
| Entités maillées hors `-col` | 1 (socle, mât et tête fusionnés sous la racine de la scène) | 2 (une sous `SOCLE`, une sous `MORCEAU_1` : mât et tête) |
| Entités maillées `-col` | 3 | 3 |
| Primitives fusionnées, maillages créés | 3, 1 | 2, 1 |

Règle générale : un objet cassable a (pièces avec un maillage) × (matériaux par pièce) entités maillées, plus le
reste de l'objet, au lieu d'une par matériau. Façade d'essai : aucun changement (ses vitrines étaient déjà des
frontières ; ses piliers sont des `-col`). Pas mesuré : un modèle livré (aucun n'a encore ces noms), le coût GPU.

Preuve du tableau : run du 2026-12-19 avec `--features rendu` (sans elle, le module `rendu` n'est pas compilé, § 11).
Sortie brute du test : `lampadaire d'essai, entités maillées hors -col : 1 avant, 2 après`. La mesure porte sur un
monde ECS construit à la main d'après l'arbre de la fixture, pas sur le `.glb` de la fixture lu par le chargeur
glTF de Bevy : ce chemin reste à voir à l'étape 9c (démo).

#### Étape 9b, codée (2026-12-19) : `mcf_destruction::rendu`

Feature `rendu` de `mcf_destruction` (fausse par défaut) = `bevy/3d_bevy_render`, `mcf_monde/rendu`,
`mcf_ambiance/rendu`. Un fichier : `src/rendu.rs`. Le module lit le `Recepteur` du client et rien d'autre.

**Ce que l'hôte fait** (le jeu, la démo) :

1. Ajouter `McfDestructionRenduPlugin` (avec `McfBatiPlugin`, qui pose les modèles).
2. Donner les trames du serveur à `EtatClient` : `etat.0.recevoir(octets)`. Ne pas appeler `prendre_modifies` ni
   `prendre_effets` : le module les appelle. Le son lit le message `ChocRecu`.
3. Remplir `ModelesCassables` au chargement du monde, avec les mêmes définitions que le serveur :
   `definir(modele, definition)`, `poser(id, modele)` pour chaque objet de la carte qui a une fiche, et
   `poser_vitrines(&vitrines)` (ou `poser_panneau(batiment, indice_noeud)`) pour les panneaux.
4. Régler `ReglagesRenduDestruction` : `retard_lissage_s` (0,1 s par défaut, de 0 à 0,5 s), `eclats`
   (`QualiteEclats::Bas` = 8 par effet, `Moyen` = 16, `Haut` = 24, par défaut `Haut`).

**Ordre dans l'image.** Cinq systèmes, à la suite, dans `PostUpdate`, avant la propagation des poses et de la
visibilité (`RenduDestructionSet`) : relier, appliquer, animer, éclater, faire vivre les éclats. Bevy pose une scène
entre `Update` et `PostUpdate` : l'image où les `NoeudModele` apparaissent est donc celle où l'état est appliqué,
avant le premier affichage du modèle.

**Liaison.** Quand les `NoeudModele` d'une racine apparaissent (`Added`), le module lit les nœuds sous la racine
(16 384 entités au plus) et garde, par objet : l'entité de chaque pièce, sa pose d'origine, la pose d'origine de
son parent dans le repère de la racine, les entités des sockets de lampe. Racine retirée du monde : la liaison est
oubliée. Instance de scène recréée par Bevy : les pièces de l'ancienne liaison reviennent au repos, puis la
liaison est refaite et l'état appliqué dans la même image. `ModelesCassables` changé : les racines affichées et pas
encore reliées sont essayées de nouveau.

**Pose d'une pièce.** La pose reçue `P` est celle du repère du modèle, porté par la pièce, dans le monde. Le module
la ramène au repère de la racine posée (position `p0`, rotation `q0`, échelle `s`) : rotation `q0⁻¹ · q`,
translation `q0⁻¹ · (p − p0) / s`, calcul en `f64`. Ce déplacement `D` donne la pose locale du nœud :
`parent⁻¹ · D · parent · repos`. Une pièce qui n'a pas bougé a `D` nul : le module écrit alors la pose d'origine
exacte.

**Objet qui part entier** (aucun `MORCEAU_<n>`, pièce 0). Les enfants de la racine posée suivent `D`. Le nœud
`SOCLE`, s'il existe, reçoit `D⁻¹` : il reste à sa place. Objet retiré : les enfants de la racine sont masqués, le
socle est forcé visible.

**Lissage (écart avec le plan, accepté par Boss le 2026-12-19).** Le plan disait : « sans pose depuis 250 ms, la
pièce reste à la dernière pose ». Ce seuil n'existe plus. Règle codée : chaque pose reçue est datée par l'horloge
du client ; la pièce est affichée à l'instant « maintenant − retard » ; entre deux poses `a` puis `b`, elle part
de `a` à l'instant `max(a.t, b.t − retard)` et arrive en `b` à `b.t`. Conséquences : la pièce n'est **jamais**
extrapolée ; sans pose neuve, elle attend à la dernière pose ; après un trou plus long que le retard, elle rejoint
la pose neuve en « retard » secondes, sans saut. Raison : une pièce ne part jamais dans une fausse direction, et la
suite des poses affichées est continue par construction, sans seuil à régler. Limite : l'horloge est celle de
l'arrivée des trames, pas le tick du serveur (le `Recepteur` ne donne pas le tick d'une pose) ; la gigue du réseau
change donc la vitesse affichée, pas la continuité. À mesurer à l'étape 9c avec gigue et 2 % de perte.

**Lumière.** Un modèle dont la fiche a `lumiere` reçoit une lumière enfant de chaque nœud `SOCK_LUMIERE`
(`LampeDeFiche`), pour toute classe d'objet. Le faisceau suit −Z du socket. Réglages de `lampes.rs` de l'éditeur.
Objet cassé (une ligne chez le client, avec ou sans détail) : lumière retirée. Objet remis : lumière reposée.
Aucun changement dans `mcf_ambiance`. `intensite_spot` est copiée de l'éditeur (le déplacement de la table des
lampes attend la fin du lot 1).

**Vitrine.** Les panneaux d'un bâtiment sont déclarés par l'hôte (il les lit dans `Vitrines`). Panneau ouvert =
une ligne chez le client pour `id_panneau(batiment, indice)` : nœud masqué. Limite : les panneaux d'un bâtiment
sont à déclarer avant l'affichage de son modèle.

**Éclats.** Suite SplitMix64 de graine `graine_effet(id, generation)` : même dessin chez tous les clients. La suite
avance aussi pour un éclat refusé. 192 en vie au plus, 1,5 s de vie, cubes de 3 à 8 cm, gravité, pas de collision,
`NotShadowCaster`, un maillage et un matériau partagés. Sans `Assets<Mesh>` : aucun éclat, mais `ChocRecu` part.

**Bornes.** 4 096 pièces déplacées par image (le reste attend l'image suivante, compté), 32 poses gardées par
pièce, un avertissement par modèle et un par bâtiment. Compteurs publics : `CompteursRendu`.

**Limites connues.** Un nœud sans composant `Visibility` ne peut pas être masqué (le chargeur glTF de Bevy en pose
un sur chaque nœud ; à voir en 9c sur la scène fusionnée). L'échelle d'un objet posé est lue comme uniforme. Pièce
du modèle absente de la ligne reçue (modèles différents) : elle reste à sa place, visible.

### 4.7 Étapes (un commit chacune)

| N° | Étape | Preuve | Build |
|---|---|---|---|
| 1 | Crate `mcf_destruction`, `fiche` (v1), `cargo deny` | tests de validation et de fichiers piégés | léger |
| 2 | `definition` : contrat glTF lu par `mcf_monde::glb`, fixture `.glb` générée par le code | fiche et modèle incohérents refusés avec message (modèle, pièce) | léger pour `mcf_destruction` ; **lourd** pour les tests et le clippy de `mcf_monde` |
| 3 | `etat` : table bornée, génération, révision, événements, `remettre` | tests de la table, des bornes, de l'ordre | léger |
| 4 | `mcf_vehicule` : `impulsion_max_ns` | empreinte inchangée ; 1 400 kg à 50 km/h contre 6 000 N·s : vitesse après choc mesurée | léger |
| 5 | `obstacles` + rupture du lampadaire | la voiture ne s'arrête pas ; le `-col` sort au même pas ; pas de double collider | léger |
| 6 | `corps` : chute, sommeil, budget, morceau poussé | 600 pas deux fois : états identiques bit à bit ; aucun corps éveillé au repos | léger |
| 7 | `reseau` : trames d'octets, règles, file bornée, résumé lointain | 2 clients + reconnexion + joueur tardif en mémoire ; octets par message mesurés | léger (sans lightyear, § 4.5) |
| 8 | Vitrine (E6 accordé) : 8a `mcf_monde`, 8b `mcf_destruction` (**fait**, § 4.4) | capsule : passe par l'ouvert, bloquée par l'intact et par le voisin | **lourd** (`mcf_monde`) : créneau de Boss |
| 9 | `rendu` + `demo_destruction` | captures réelles (skill `mcf-essai-ecran`), coût CPU et GPU avant / après | **lourd** (rendu Bevy) : créneau de Boss |
| 10 | Mesures brutes, mise à jour de ce document et de `objets-dynamiques.md`, PR | commandes de reproduction, résultats, limites | — |

Les étapes 1 à 7 n'ont pas besoin du rendu dans `mcf_destruction`.

**Correction du 2026-12-19 (mesure de l'étape 2, décision de Boss)** : tout test ou clippy `--all-targets` de
`mcf_monde` est un build **lourd**. Ses dépendances de test tirent Bevy avec le rendu (`bevy/3d`,
`mcf_ambiance/rendu`) : 7 Go de disque à froid, et un build tué par manque de mémoire le 19/12. Les étapes 2 et 8
(changement dans `mcf_monde`) et l'étape 9 demandent donc un créneau. Les tests et le clippy de `mcf_destruction`
seul restent légers : permis sans créneau, `-j 2`, aucun `cargo` ni `rustc` en cours, plus de 6 Go de mémoire libre.

**Lot 2, priorité haute (décision de Boss, 2026-12-19, après l'étape 6)** : roues et caisse contre les débris. Au
lot 1, une voiture passe à travers une pièce éveillée, et sur une pièce endormie plus basse que le bas de caisse
sans effet. Un joueur le verra. À faire : contact des véhicules avec les pièces éveillées, et des roues avec les
pièces basses.

Hors du lot 1 : poubelle et banc (`mobile`), carrosserie, piéton qui pousse, balles, navigation, sauvegarde sur
disque, graphe d'appuis, DLSS, essais à 20 clients et plus, assets finaux.

## 5. Modèle de permissions

Extension du § 5 de `objets-dynamiques.md`.

| Acteur | Casser | Remettre | Voir |
|---|---|---|---|
| Joueur (client) | seulement par la physique simulée par le serveur (son véhicule). Il envoie des commandes de conduite, jamais un état | non | l'état des objets modifiés de sa zone d'intérêt ; rien au-delà |
| Serveur (moteur) | décide la rupture, la pose, le sommeil | applique `remettre(id)` et refuse si la place est occupée | tout |
| Jeu RTL (module serveur) | peut demander `casser(id, cause)` (scénario, explosion) dans les règles du moteur | décide **qui** a le droit et **quand** (métier, mairie, délai). Coût, assurance, amende : jeu | lit l'état et reçoit les événements neutres |
| Script Luau (plus tard) | par l'API du jeu seulement, bornée | par l'API du jeu seulement | lecture bornée |
| Carte, mod, asset | déclare classe et fiche, validées. Aucun code | — | — |
| Éditeur | mode essai local (« percuter »), jamais écrit dans la carte | réinitialise l'essai | tout, en local |
| Administrateur du serveur | par la console du jeu, action journalisée | par la console du jeu, action journalisée | tout |

Isolation : la table de destruction ne contient aucune donnée de joueur. `cause` est un identifiant réseau d'entité.
Le lien avec un compte est fait par le jeu. Un client ne reçoit jamais l'état d'un objet hors de sa zone.

## 6. Menaces et parades

| N° | Menace | Parade | Test prévu |
|---|---|---|---|
| M1 | Fiche `.objet.json` piégée : valeurs énormes, NaN, champ inconnu, clé en double, fichier géant | taille bornée avant lecture, champs inconnus refusés, bornes de `objets-dynamiques.md` § 2, refus du fichier entier avec message (modèle, champ) | étape 1 |
| M2 | Modèle piégé : 10 000 `MORCEAU_<n>`, numéros en double, `-col` énorme, `-col` non convexe, socket dupliqué, morceau listé mais absent | lecteur borné existant (`LimitesGlb`), 32 morceaux au plus, 64 sommets par `-col`, noms uniques, cohérence fiche ↔ modèle ; sinon l'objet est `fixe` avec avertissement (Q-E1) | étape 2 |
| M3 | Graphe piégé (lot 3) : cycles, liaisons orphelines, graphe énorme | hors du lot 1. Règle écrite dès maintenant : nœuds et liaisons bornés, identifiants uniques, parcours itératif avec marquage, jamais récursif | lot 3 |
| M4 | Cascade sans fin : un morceau en casse un autre, en boucle | lot 1 : seul un véhicule casse. Un morceau ne casse rien. Une rupture par objet et par génération. Plafond de ruptures par pas (16), le reste attend le pas suivant, file bornée | étape 5 |
| M5 | Inondation de deltas : un joueur casse 500 objets pour saturer le réseau | état complet et compact par objet ; au plus 16 états et 64 résumés par client et par tick, 1 200 octets par trame ; file par client bornée et fusionnée par `Id` (le dernier état remplace) ; les poses passent après les états et sont remplaçables | étape 7 |
| M6 | Saturation du serveur : casses en série | budget de corps réveillés (64 par joueur, 1 024 au total), table de 20 000 lignes (les plus anciennes reviennent à l'état de la carte), journal des casses en série, compteur par joueur donné au jeu | étapes 3, 6 |
| M7 | Client qui ment sur un choc | aucun message de destruction du client vers le serveur. Le serveur simule le véhicule depuis les commandes bornées | étape 7 (le protocole n'a pas ce message) |
| M8 | Client modifié qui affiche l'objet intact ou retiré | sans effet sur le serveur. L'obstacle est jugé par le serveur : le tricheur ne traverse pas | — |
| M9 | Paquet rejoué ou ancien | (génération, révision) : plus petit ou égal = ignoré | étape 7 |
| M10 | Remise dans un joueur ou un véhicule | contrôle de recouvrement avant `remettre`. Refus avec code d'erreur (Q-E8, Q-E9) | étape 3 |
| M11 | Remise demandée deux fois | `remettre` est idempotent : objet déjà intact = succès sans effet, génération inchangée | étape 3 |
| M12 | Valeurs non finies venues d'un choc | impulsion non finie ou négative ignorée et comptée ; corps libre non fini endormi à sa dernière pose valide | étapes 5, 6 |
| M13 | Énergie créée par des colliders qui se recouvrent | les morceaux naissent à leur pose dans l'objet entier, avec la vitesse du parent ; le `-col` entier sort au même pas ; sortie d'enfoncement par pseudo-vitesse plafonnée (règle de `mcf_vehicule`) | étape 6 |
| M14 | Fuite d'information : voir l'état d'un quartier lointain | envoi par zone d'intérêt seulement : état complet à 200–300 m (Q-E4), résumé (identifiant, génération, cassé ou retiré) à 1 km, rien au-delà ; la cause du choc n'est jamais envoyée | étape 7 |
| M15 | Divergence client / serveur des définitions | les deux lisent la même fiche et le même modèle ; empreinte du contenu (`Monde::empreinte_contenu`) à étendre aux fiches | à écrire au lot 1, étape 2 |
| M16 | Débordement de `generation` (u16) | 65 535 remises d'un même objet par session ; au-delà, la génération reste au maximum et la remise est refusée avec journal. Tout revient au redémarrage | étape 3 |
| M17 | Trame réseau piégée, vers le client ou vers le serveur : taille énorme, nombres énormes, codes inconnus, trame coupée | lecteur écrit à la main, taille vérifiée avant toute lecture, aucun nombre lu ne dimensionne une allocation, refus de la trame entière, compteur ; le serveur lit un seul message (2 octets) | étape 7 |
| M18 | Client qui demande l'état complet en boucle | 1 message lu par tick, 1 demande acceptée par 150 ticks, refus comptés par client et donnés au jeu ; une demande acceptée coûte le débit normal des trames | étape 7 |

Étape 7 (2026-12-19) : M5, M7, M9, M14, M17 et M18 ont leur test dans `reseau.rs` (§ 4.5, « Mesures de l'étape 7 »).
M16 : le code de l'étape 3 fait reboucler la génération (comparaison circulaire) ; le rebouclage est essayé avec le réseau.

## 7. Points à trancher par Boss

1. **E6 — vitrine.** Accord pour le « panneau cassable » (extras `mcf_cassable`, `Monde::panneaux()`) ? Il touche
   `mcf_monde` et le contrat d'asset.
2. **E5 — mât plié.** Lot 1 sans l'état « plié » (proposé), ou avec un champ facultatif `seuil_pli_ns` ?
3. **§ 4.2 — `mcf_vehicule`.** Accord pour `Sol::impulsion_max_ns` (méthode par défaut, empreinte inchangée) ? Zone
   d'Engine.
4. **§ 4.6 — `fusion.rs`.** Accord pour ajouter `MORCEAU_<n>`, `SOCLE`, `SOCK_*` aux frontières ? Zone d'Engine (E3).
5. **E10 — réseau.** État complet par objet au lot 1, vrais deltas au lot 3 : d'accord ?
6. **Lumière de la fiche.** Les paramètres de lampe (flux, portée, angle, couleur) ne sont pas dans la fiche v1.
   Proposition : champ facultatif `lumiere` dans la fiche, sinon valeurs par défaut.
7. **Disque I:** 3,7 Go libres le 2026-12-19 (seuil de la consigne : 5 Go). À régler avant le premier build.

### 7.1 Décisions de Boss (2026-12-19) — lot 1 accordé

| N° | Décision |
|---|---|
| 1 | Vitrine : **oui**, panneau cassable (extra `mcf_cassable`, `Monde::panneaux()`, hors de l'index fixe, comme les portes). La scène de démonstration d'Aroun l'exige. « Vitres = murs » reste la règle sans l'extra. Contrat écrit dans `objets-dynamiques.md`. |
| 2 | Mât plié : **pas au lot 1**. À reprendre plus tard (champ facultatif `seuil_pli_ns`). |
| 3 | `Sol::impulsion_max_ns` : **oui**. Méthode par défaut infinie, empreinte `0x681c4d39dcf556bc` inchangée (test). Commit à part, signalé dans la PR. Engine relit. |
| 4 | `fusion.rs` : **oui, seulement pour un objet qui a une fiche `cassable` ou `mobile`**. Sans fiche, la fusion ne change pas, au bit près (test). Aucun coût en plus pour le décor fixe. |
| 5 | Réseau : état complet par objet au lot 1, borné. Vrais deltas au lot 3. |
| 6 | Lampe : champ facultatif `lumiere` dans la fiche. Valeurs par défaut = table de l'éditeur (`lampes.rs:50-102`), déplacée dans une crate partagée : éditeur et jeu lisent la même source. **Le lot 1 allume les lampadaires au runtime depuis la fiche** : `McfBatiPlugin` ne pose aucune lampe, c'est la cause du défaut vu par Aroun dans le jeu (« un lampadaire ne génère pas de lumière »). |
| 7 | Disque : caches `incremental` de `moteur-dev` et `jeu-dev` vidés par Boss, 15,2 Go libres sur `I:`. Builds permis pour les étapes 1 à 7 (`-j 2`). |

Une seule PR à la fin du lot 1, docs du lot 0 comprises. Compte rendu à Boss toutes les 2 ou 3 étapes.

## 8. Budgets à mesurer

Rien n'est mesuré dans ce lot. Les cibles sont des hypothèses de départ, à confirmer ou à corriger par la mesure.

| Mesure | Cible de départ | Où | État |
|---|---|---|---|
| Destruction hors solveur, par pas fixe du serveur | ≤ 10 % du pas (3,33 ms à 30 Hz, mandat § 11) | banc sans rendu | non mesuré |
| Obstacles du décor, par véhicule et par pas | ≤ 10 µs (même cible que `vehicule-collisions.md` § 6) | banc sans rendu | non mesuré |
| Corps libre réveillé, par pas | à établir (64 et 1 024 corps) | banc sans rendu | non mesuré |
| 10 000 objets intacts au repos | 0 corps éveillé, 0 ligne de table, 0 octet réseau | test | non mesuré |
| 1, 10, 50 ruptures en une seconde | files bornées, retour au repos | test + banc | non mesuré |
| Octets par `EtatObjetReseau` | ≤ 32 octets (lampadaire à un morceau) | test de `reseau.rs` | **mesuré (2026-12-19, avec la génération du nom court)** : 28 octets, pièce libre ; 40 octets, pièce endormie (cible dépassée de 8 : origine 4, nom court 3, position 6, rotation 6 ; Boss a accepté 39, puis l'octet de génération) ; 7 octets d'en-tête par trame en plus |
| Octets par seconde et par client, 20 morceaux réveillés | à établir (mandat : 9 600 octets/s en hypothèse) | test | **mesuré** (2026-12-19, test `position_relative_et_repli_absolu`) : 327 octets par tick, 9 810 octets/s à 30 Hz, sans l'enveloppe du transport. **Au-dessus de l'hypothèse de 210 octets/s** (2,2 %), à cause de l'octet de génération par pose (sans lui : 9 210). Premier format : 17 610. Levier restant, non codé : poses un tick sur deux |
| Mémoire par ligne de table | à établir (× 20 000) | test | non mesuré |
| Coût GPU des effets de casse, rue de nuit | ≤ 1 ms (mandat § 11) | `demo_destruction --mesure` | non mesuré |
| Quartier intact, avant / après le lot 1 | pas de hausse mesurable | `demo_destruction --mesure` | non mesuré |
| Empreinte Linux de la physique | égale à celle de Windows | CI de mise en prod | non mesuré (déjà ouvert pour `mcf_vehicule`) |
| 100 cycles casse, sortie de zone, retour, remise | aucune croissance (corps, lumières, lignes) | test | non mesuré |

Limites connues des mesures : profil dev seulement sur ce PC ; pas de serveur Linux ; pas de client « modeste » ; un
seul passage tant que le PC est partagé. Chaque chiffre publié dira son profil et son nombre de passages.

## 9. Données à fournir par les modélisateurs (après le lot 1)

Pour chaque objet `cassable` de la bibliothèque (`objets-dynamiques.md` § 2) :
- origine au pied ; `<nom>-col` convexe (≤ 64 sommets) ;
- `SOCLE` (ce qui reste au sol) et `MORCEAU_<n>` avec leur `MORCEAU_<n>-col`, à leur place dans l'objet entier ;
- faces de coupe fermées (pas de trou visible au pied du mât ni sur le socle) ;
- `SOCK_LUMIERE` sous le morceau qui porte la lampe ;
- fiche `<modele>.objet.json`.

Pour une vitrine (si E6 est accordé) : un nœud par panneau, extras `mcf_cassable`, cadre à part avec son `-col`.

Les 6 lampadaires actuels de la bibliothèque ne suivent pas ce contrat (constat de `lampes.rs:1-12` : ni lumière,
ni émissif ; `-col` et morceaux non vérifiés dans ce lot).

## 10. Ce qui est fait, exécuté, mesuré, théorique

| Niveau | Contenu |
|---|---|
| Fait | cartographie par lecture du code, chemin du lampadaire, écarts, plan, permissions, menaces |
| Exécuté | lot 1, étapes 1 à 8 et les deux correctifs d'avant l'étape 9 : 124 tests de `mcf_destruction` (27 fiche, 24 définition, 16 état, 12 obstacles, 16 corps, 21 réseau, 8 vitrine), 89 tests de `mcf_vehicule` (51 avec `--lib`). Étape 2 : 12 tests `glb::` de `mcf_monde` et clippy de `mcf_monde`. Étape 8 : 134 tests de `mcf_monde --lib` (7 de plus pour les panneaux, 7 ignorés comme avant) et clippy de `mcf_monde`, exécutés le 2026-12-19. **Pas exécuté** : `mcf_destruction` compilée sans le rendu de Bevy depuis l'étape 5 (§ 11, pièges) |
| Mesuré | étape 4 (`vehicule-collisions.md` § 10) : 1 400 kg à 50 km/h contre un poteau de 6 000 N·s → 32,43 km/h après le pas de la rupture (calcul du § 4.2 : 34,5 km/h, sans le frein moteur d'avant le choc). Étape 5 (§ 4.2, tableau) : les mêmes chiffres par le module `obstacles`, choc à cheval sur deux pas, table pleine. Étape 6 (§ 4.3, « Mesures de l'étape 6 ») : chute et sommeil du mât, pièce poussée, budget, corps perdu, sur un sol plan. Étape 7 (§ 4.5, « Mesures de l'étape 7 ») : octets par message et par scénario, quantification, 100 000 trames hostiles ; en mémoire, sans transport. Étape 8 (§ 4.4, « Mesures de l'étape 8 ») : capsule de piéton, voiture au-dessus et au-dessous du seuil, octets du réseau pour une vitrine. Avant l'étape 9 (2026-12-19) : voiture à 120 km/h contre un panneau de 0,02 m (§ 4.4, enfoncement maximal 0,0093 m) ; octets refaits avec la génération du nom court (§ 4.5, § 8) |
| Théorique | le § 4 non couvert par une mesure (architecture, calcul des 34,5 km/h), les cibles du § 8 sans mention « mesuré » |
| Non audité | dépôt du jeu (serveur réel, contrôleur du piéton, protocole), contenu des `.glb` de la bibliothèque, cache d'ombres de Bevy 0.20.1 |

## 11. Passation (session Fable)

- **État au 2026-12-19** : lot 0 commité (`6d4390da3`). Lot 1 accordé par Boss (§ 7.1). **Étape 1 faite** : crate
  `mcf_destruction`, module `fiche` (lecture stricte de `<modele>.objet.json`, champ `lumiere`). Preuves : 27 tests
  verts (`cargo test -p mcf_destruction --lib -j 2`), `cargo fmt --check`, clippy `-D warnings`, `cargo deny check`
  (advisories, bans, licenses, sources : ok). Aucune crate externe neuve. Aucune PR ouverte (une seule à la fin du lot 1).
- **Étape 2 : code écrit, contrôles incomplets** (2026-12-19, 04 h 20). Faits : `cargo test -p mcf_destruction --lib
  -j 2` = 51 tests verts (27 de la fiche, 24 de la définition), `cargo fmt --check` des deux crates. **Pas faits** :
  tests de `mcf_monde` (`glb::tests`, dont les 2 nouveaux `noeuds_*`) et clippy des deux crates. Cause : `cargo test
  -p mcf_monde --lib` recompile Bevy avec le rendu (dépendances de test de `mcf_monde`). Ce build a pris 7 Go sur
  `I:` (12,6 → 5,5 Go libres, seuil 5 Go), puis il a été tué par manque de mémoire à la fin (règle : pas de relance
  sans l'accord de Boss). Remontée envoyée à Boss. **Décision de Boss (19/12)** : le build tué attend l'accord
  d'Aroun, que Boss demande ; ne pas le relancer, ni par Engine. Les builds de `mcf_destruction` seul sont permis
  sans créneau (conditions au § 4.7). Boss s'occupe du disque. À faire dès que l'accord d'Aroun arrive :
  `cargo test -p mcf_monde --lib -j 2 glb::`, puis
  `cargo clippy -p mcf_destruction -p mcf_monde --all-targets -j 2 -- -D warnings`.
- **Contenu de l'étape 2** : module `definition` (fiche et pièces du `.glb` vérifiées ensemble : `-col`, `MORCEAU_<n>`,
  `SOCLE`, `SOCK_LUMIERE` → boîtes, masses, sockets), module `fixture` (lampadaire d'essai écrit par le code),
  `mcf_monde::glb::lire_noeuds` (lecture à part : `lire_modele` ne change pas, ni `ModeleGlb`, ni `MaillageCol`).
  Le contrat précis est dans `objets-dynamiques.md` § 2. Choix de cette étape, à connaître pour la suite :
  - un `-col` est **une boîte** mesurée sur les axes de son nœud ; l'objet entier a un `-col` obligatoire
    (`cassable`, `mobile`), chaque morceau aussi, le socle peut en avoir un ;
  - la masse d'un morceau vient du partage de `masse_kg` selon le volume des boîtes ;
  - les pièces ne comptent que pour `cassable` ; pour `fixe`, les `-col` ne sont pas lus (sockets de lampe seulement) ;
  - le LOD fait main d'un morceau (`MORCEAU_1_LOD1`) est refusé : contrat à écrire avec les modélisateurs (§ 9).
- **Contrôles de l'étape 2 faits** (2026-12-19, 05 h 30, permis par Boss sans l'accord d'Aroun) :
  `cargo test -p mcf_monde --lib -j 1 glb::` = 12 tests verts (2 min 38 s, Bevy « Fresh », mémoire minimale
  5 809 Mo) ; `cargo clippy -p mcf_monde --all-targets -j 1 -- -D warnings` = aucun avertissement (21 s). Rien à
  corriger : aucun commit pour l'étape 2.
- **Étape 3 faite** (2026-12-19) : module `etat` (`EtatObjet`, `Version`, `TableEtats` bornée à 20 000 lignes,
  `casser`, `changer_morceau`, `remettre`, `publier`, événements neutres). Choix écrits au § 4.3 (« Précisions de
  l'étape 3 »). `mcf_destruction` dépend maintenant de `mcf_carte` (`Id`), déjà tirée par `mcf_monde`.
  Étape acceptée par Boss, avec une correction : table pleine = rupture refusée (commit suivant, § 4.3).
  Preuves (commit `7c3991021`, puis correction) : `cargo test -p mcf_destruction --lib -j 1` = 67 tests verts, `cargo fmt --check`,
  `cargo clippy -p mcf_destruction --all-targets -j 1 -- -D warnings` sans avertissement. Ce clippy couvre aussi
  `definition.rs` et `fixture.rs` de l'étape 2 (un avertissement corrigé dans un test).
- **Étape 4 faite** (2026-12-19) : `Sol::impulsion_max_ns`, budget d'impulsion par (véhicule, obstacle) dans le
  solveur, `Vehicule::decor_cede` (8 au plus) et `decor_cede_ignores`, 6 tests dans `tests/decor_cassable.rs`. Choix
  au § 4.2 (« Précisions de l'étape 4 »), mesures brutes dans `vehicule-collisions.md` § 10. Preuves :
  `cargo test -p mcf_vehicule --lib --tests -j 1` = 87 tests verts, empreinte de la scène de chocs inchangée
  (`0xfaad3498460f780b`), `cargo fmt --check`, `cargo clippy -p mcf_vehicule --all-targets -j 1 -- -D warnings`.
  Mesure : 1 400 kg à 50 km/h contre 6 000 N·s → 9,007 m/s (32,43 km/h) après le pas de la rupture. Engine relit.
- **Redirection locale de Bevy (décision de Boss, option D) — JAMAIS commitée.** Dans ce worktree, `mcf/Cargo.toml`
  pointe Bevy vers `G:/MCF-Engine` (42 chemins : `path = ".."` et `path = "../crates/…"`), pour reprendre les
  artefacts de Bevy d'Engine dans `moteur-dev`. Le fichier est protégé : `git update-index --skip-worktree
  mcf/Cargo.toml` (`git ls-files -v mcf/Cargo.toml` rend `S`). Effet mesuré : 66 crates `bevy_*` « Fresh », build de
  `mcf_vehicule --tests` en 3 min 22 s, mémoire minimale 4 981 Mo. Conditions à revérifier avant un build : aucune
  différence hors de `mcf/` entre cette branche et le `HEAD` de `G:\MCF-Engine` (`PASSATION.md` seul le 19/12), et
  aucun build d'Engine en même temps (mêmes artefacts). Pour modifier `mcf/Cargo.toml` pour de vrai : annuler la
  redirection, `git update-index --no-skip-worktree`, modifier, commiter, puis rediriger et protéger de nouveau.
  Avant chaque commit : `git diff --cached --stat` ne doit jamais citer `mcf/Cargo.toml`.
- **Décisions de Boss après l'étape 4 (2026-12-19)** : étape 4 acceptée, Engine relit `4fec30f33`.
  1. Contrôles de `mcf_monde` (étape 2) : **permis sans l'accord d'Aroun**. Avec la redirection, ce n'est plus le
     build coupé (il recompilait tout Bevy).
  2. Étape 5 : **accordée**, pas en même temps qu'Engine.
  3. Limite 1 du § 4.2 : à traiter à l'étape 5 par un **épisode de choc** (mandat § 4.1) : somme des impulsions sur
     l'épisode, par paire (véhicule, obstacle), réarmée à la séparation, avec une borne de durée. Pas un seul pas.
  4. Limite 3 du § 4.2 : table pleine, le maximum est infini **avant** le pas.
  5. Ménage de `moteur-dev` : par Boss, si `I:` passe sous 8 Go.
  Conditions de tout build : `Get-Process cargo,rustc` = 0, 5 Go disponibles, `-j 1`, `cargo -v`, arrêt par PID si
  « Compiling bevy » ou « Dirty bevy » paraît. Coupé par le gardien de mémoire : ne pas relancer, prévenir Boss.
- **Étape 5 faite** (2026-12-19) : module `obstacles` (`Obstacles`, `Placement`, `SolDestruction`,
  `ReglagesDestruction`, `avertissement`, `publier`), `TableEtats::ruptures_possibles`, et dans `mcf_vehicule` :
  `Sol::impulsion_max_vehicule_ns` et le tampon `budgets` réutilisé (condition de Boss, reçue pendant l'étape).
  Choix aux § 4.2 et § 4.3 (« Précisions de l'étape 5 »), mesures au § 4.2. Preuves :
  `cargo test -p mcf_destruction -p mcf_vehicule --lib -j 1` = 77 + 51 tests verts ;
  `cargo test -p mcf_vehicule --lib --tests -j 1` = 88 tests verts, empreinte `0xfaad3498460f780b` inchangée ;
  `cargo fmt --check` ; `cargo clippy -p mcf_destruction -p mcf_vehicule --all-targets -j 1 -- -D warnings` sans
  avertissement. Critère du § 4.7 : la voiture ne s'arrête pas, le `-col` sort au même pas, pas de double collider,
  table pleine = la voiture s'arrête, choc à cheval sur deux pas = rupture. **À relire par Engine** : les deux
  changements de `mcf_vehicule`. **À confirmer par Boss** : le socle de 0,5 m au plus n'est pas un obstacle pour
  la caisse (§ 4.2) ; la limite « un seul choc non cédé par véhicule et par pas » (§ 4.2).
- **Décisions de Boss après l'étape 5 (2026-12-19)** : étape 5 acceptée, contrôles de l'étape 2 acceptés, Engine a
  relu `b46a53e4b` (OK).
  - **A (socle)** : accord. Socle de 0,5 m de haut au plus = pas un obstacle pour la caisse, la table garde sa boîte
    pour le piéton ; plus haut = obstacle fixe. Écrit dans `objets-dynamiques.md` § 2 (« Hauteur du `SOCLE` »).
  - **B (chocs non cédés)** : à faire avant l'étape 6. `mcf_vehicule` donne aussi les chocs des obstacles à maximum
    fini qui n'ont pas cédé, tampon borné (8, compteur de débordement), sans allocation ; `obstacles::apres_pas`
    les lit. Test demandé : mur + lampadaire au même pas, choc juste au-dessus du seuil = rupture. Commit à part
    pour `mcf_vehicule`, relu par Engine. **Fait** : § 4.2, « Précisions de la décision B ».
  - **C (étape 6)** : accordée après B, mêmes conditions de build. Le morceau endormi est un obstacle des véhicules,
    avec un identifiant de plan à choisir.
  - **Serveur sans rendu** : à prouver sans compiler, par `cargo tree`. **Fait**, ci-dessous. La CI de mise en prod
    (Linux) fait la preuve par build.
  - Remarque d'Engine : le commentaire du champ `budgets` de `Vehicule` dit maintenant que le tampon suit le premier
    véhicule de la liste triée (une allocation quand la tête de liste change, pas une par pas).
- **Décision B faite** (2026-12-19) : `Vehicule::decor_touche` et `decor_touche_ignores` dans `mcf_vehicule` (commit
  à part `cce173a8a`, à relire par Engine), lus par `obstacles::apres_pas`. Choix et mesures au § 4.2 (« Précisions de la
  décision B »). Preuves : `cargo test -p mcf_destruction -p mcf_vehicule --lib -j 1` = 79 + 51 tests verts, dont
  `mur_et_lampadaire_au_meme_pas_rupture` ; `cargo test -p mcf_vehicule --lib --tests -j 1` = 89 tests verts,
  empreinte `0xfaad3498460f780b` inchangée ; `cargo fmt --check` ; `cargo clippy -p mcf_destruction -p mcf_vehicule
  --all-targets -j 1 -- -D warnings` sans avertissement. **Relecture d'Engine : OK. Confirmé par Boss** : deux listes
  bornées de 8 chocs (cédés, touchés), chacune avec son compteur. Remarque d'Engine, non bloquante, à faire avec le
  premier build de l'étape 6 : renommer `DECOR_CEDE_MAX` en `DECOR_CHOCS_MAX` (la constante sert aux deux listes).
  **Fait** avec l'étape 6, dans un commit à part pour `mcf_vehicule` (`3b04ac2a3`, renommage seul, aucun calcul
  changé). Relecture d'Engine : OK.
- **Retour de Boss sur le plan de l'étape 6 (2026-12-19)** : A, B et la preuve « sans rendu » acceptés. Plan validé
  (identifiant SplitMix64, maximum = masse × 4 m/s, 64 corps par véhicule auteur, pose du repère du modèle), avec
  **une correction** : le budget ne supprime jamais une pièce, il endort le corps éveillé le plus ancien (§ 4.3,
  « Budget »). Boss a aussi répondu aux deux questions de suite (corps à endormir, corps perdu) : tout est
  décidé, rien n'est « à confirmer ». Boss a vidé
  `moteur-dev\debug\incremental` : `I:` à 20,8 Go, première passe plus lente pour les crates `mcf_*`.
- **Outil de build** (hors git) : `G:\cargo-cibles\garde-fable.ps1 -Nom <nom> -Arguments "<arguments de cargo>"`.
  Il refuse si `cargo` ou `rustc` tourne ou sous 5 Go disponibles, lance `cargo` dans `mcf/` avec la cible
  `moteur-dev`, arrête par PID si « Compiling bevy » ou « Dirty bevy » paraît ou sous 3 Go, puis donne le résumé.
  Journaux : `<nom>.out.log` et `<nom>.err.log` à côté du script. À lancer en tâche de fond.
- **Preuve « serveur sans rendu » (2026-12-19, sans compilation)**, lancée dans `mcf/` :
  - `cargo tree -p mcf_destruction -e features --no-default-features --offline` : code 0, 992 lignes. Lignes avec
    `bevy_render`, `bevy_pbr`, `wgpu`, `winit`, `bevy_core_pipeline`, `bevy_window`, `naga`, `mcf_ambiance` ou
    `mcf_meteo` : **0**. Features de `bevy` : `bevy_log`, `std`. Crates `bevy_*` de l'arbre (20) : `bevy_app`,
    `bevy_derive`, `bevy_diagnostic`, `bevy_ecs`, `bevy_ecs_macro_logic`, `bevy_ecs_macros`, `bevy_input`,
    `bevy_internal`, `bevy_log`, `bevy_macro_utils`, `bevy_math`, `bevy_platform`, `bevy_ptr`, `bevy_reflect`,
    `bevy_reflect_derive`, `bevy_shape`, `bevy_tasks`, `bevy_time`, `bevy_transform`, `bevy_utils`.
  - `cargo tree -p mcf_destruction -p mcf_server -e features --offline` (features du serveur) : code 0, 1 021 lignes,
    **0** ligne de rendu. Features de `bevy` : `bevy_log`, `multi_threaded`, `std`. Les mêmes 20 crates `bevy_*`.
  - `cargo tree -p mcf_destruction -e normal --no-default-features --offline --prefix none` : 169 paquets, **0** de
    rendu.
  - Limites : `cargo tree` prouve les dépendances et les features, pas la compilation. `mcf_server` ne dépend pas
    encore de `mcf_destruction`. Mesure faite avec la redirection locale de Bevy (mêmes crates, autre chemin).
- **Étape 6 faite** (2026-12-19) : module `corps` (`Corps`, `PasCorps`, `ReglagesCorps`, `CompteursCorps`,
  `identifiant_plan`), `Obstacles::ruptures()` et le `Placement` gardé par objet, `SolDestruction::avec_corps`.
  Choix et mesures au § 4.3 (« Précisions de l'étape 6 », « Mesures de l'étape 6 »), contrat mis à jour dans
  `objets-dynamiques.md` (§ 2, § 3, Q-E12, Q-E15). Preuves :
  `cargo test -p mcf_destruction -p mcf_vehicule --lib -j 1` = 95 + 51 tests verts (16 tests de `corps`, correction de Boss comprise) ;
  `cargo test -p mcf_vehicule --lib --tests -j 1` = 89 tests verts, empreinte `0xfaad3498460f780b` inchangée ;
  `cargo fmt --check` ; `cargo clippy -p mcf_destruction -p mcf_vehicule --all-targets -j 1 -- -D warnings` sans
  avertissement. Critère du § 4.7 : « 600 pas deux fois » identique au bit près (véhicule, table, corps,
  publications) ; aucun corps éveillé au repos, pièce endormie posée sur le sol ; tests de Boss sur le budget (2 et
  3 ruptures ; 2 et 3 corps en chute ; borne dure) ; pièce endormie poussée par une voiture qui ne s'arrête pas
  net. Le calcul des corps a d'abord été vérifié par un prototype hors dépôt, puis par les tests.
- **Retour de Boss sur l'étape 6 (2026-12-19)** : étape acceptée (`fe7a2eab7`, `3b04ac2a3`).
  1. Corps endormi penché sur un pivot : **refusé**. Le budget choisit seulement un corps presque au repos (§ 4.3).
     **Fait**, avec le test `budget_un_corps_qui_pivote_n_est_pas_endormi`.
  2. La voiture passe à travers une pièce basse ou éveillée : accepté comme limite du lot 1. **À inscrire au plan
     du lot 2, en priorité haute** (roues et caisse contre les débris) : écrit au § 4.7.
  3. Masse × échelle³, corps contre objet cassable intact = fixe, pièce sous la caisse qui ne s'endort pas : validés.
  4. Coût avec beaucoup de corps : à l'étape 10.
  5. **Étape 7 accordée.** Écrire le plan au § 4.5, l'envoyer à Boss, puis coder sans attendre sa réponse si le plan
     respecte ceci : le serveur seul décide (un client n'envoie jamais un dégât ni une rupture, seulement ses
     entrées) ; messages bornés en taille et en nombre par tick ; un client qui demande un état complet est limité
     en débit ; génération et révision comme à l'étape 3. Mêmes règles de build (`garde-fable.ps1`, `-j 1`,
     prévenir Engine).
- **Étape 7 faite** (2026-12-19) : module `reseau` (`Diffusion` côté serveur, `Recepteur` côté client, `Trames`,
  `Cellule`, `EffetChoc`, `ErreurTrame`, `ErreurReseau`, `graine_effet`). Plan, retour de Boss, précisions et
  mesures au § 4.5. Sans lightyear ni `serde` : trames d'octets, lecteur écrit à la main. Aucune dépendance neuve,
  aucun changement dans `mcf_vehicule` ni `mcf_monde`. Les deux ajouts de Boss sont faits : résumé lointain
  (1 km par défaut, 11 octets par objet) et test de 100 000 trames hostiles. Preuves :
  `cargo test -p mcf_destruction -p mcf_vehicule --lib -j 1` = 114 + 51 tests verts (19 tests de `reseau`) ;
  `cargo fmt --check` ; `cargo clippy -p mcf_destruction -p mcf_vehicule --all-targets -j 1 -- -D warnings` sans
  avertissement. Critère du § 4.7 : 2 clients, reconnexion et joueur tardif en mémoire ; octets par message
  mesurés. **Pas fait** : essai avec un vrai transport (perte, retard), chaîne véhicule → `corps` → `reseau` d'un
  bout à l'autre, coût CPU avec beaucoup de clients. **À faire par Game** : porter les 4 trames dans le
  protocole du jeu (canaux du § 4.5), appeler `placer_client` avec la position du serveur.
- **Incident du 2026-12-19 (étape 7)** : le premier build de tests a été coupé par le gardien de mémoire. Cause
  extérieure : l'éditeur d'essai d'Engine est monté à 4,8 Go pendant le build. Boss a accordé une relance, éditeur
  fermé : 20 s, mémoire minimale 7 207 Mo.
- **Retour de Boss sur l'étape 7** (2026-12-19) : acceptée. Deux leviers de débit codés à sa demande (position
  relative, nom court) : 9 210 octets/s pour 20 pièces éveillées, au lieu de 17 610 (§ 4.5). Exigence
  d'authentification du transport écrite pour Game (§ 4.5).
- **Étape 8, plan validé par Boss** (§ 4.4, « Plan de l'étape 8 ») : voie A, champ `panneaux` dans `ModeleGlb`.
  **Choix d'Engine pour l'option** : champ `pub panneaux_cassables: bool` dans `Options` de
  `mcf_monde/src/monde.rs` (déjà `Default` et `non_exhaustive`), faux par défaut. La lecture remplit `panneaux`
  seulement si l'option est vraie ; sinon les maillages restent dans `cols`. `From<Vec<MaillageCol>>` et le
  `Ok(ModeleGlb { … })` de `lire_modele` sont à mettre à jour. Test demandé par Engine : même `.glb`, option
  fausse = aucun panneau et mêmes `cols` qu'avant ; option vraie = panneaux remplis.
- **Étape 8 faite** (2026-12-19), trois commits : correctif de `reseau.rs` (relecture d'Engine, `Recepteur::nommer`),
  8a `mcf_monde` (à relire par Engine), 8b `mcf_destruction` (module `vitrine`). Choix, écarts avec le plan et
  mesures au § 4.4 (« Précisions de l'étape 8 », « Mesures de l'étape 8 »), contrat dans `objets-dynamiques.md`
  § 2. Preuves, par `garde-fable.ps1`, `-j 1` :
  `cargo test -p mcf_monde --lib -j 1` = 134 tests verts, 7 ignorés (7 tests neufs pour les panneaux) ;
  `cargo clippy -p mcf_monde --all-targets -j 1 -- -D warnings` sans avertissement ;
  `cargo test -p mcf_destruction -p mcf_vehicule --lib -j 1` = 122 + 51 tests verts (7 tests de `vitrine`, 1 test
  de plus dans `reseau`) ; `cargo clippy -p mcf_destruction -p mcf_vehicule --all-targets -j 1 -- -D warnings` sans
  avertissement ; `cargo fmt --check`. Bevy « Fresh » dans les quatre builds. Critère du § 4.7 : la capsule passe
  par le panneau ouvert, elle est bloquée par le panneau intact et par le voisin.
  **À confirmer par Boss** : (1) boîte du panneau depuis les `-col` et les vitres seulement, pas depuis un
  maillage visuel ; (2) épaisseur nulle portée à 0,02 m au lieu d'un refus ; (3) avis de refus hors de `ModeleGlb`
  (`Monde::panneaux_refuses()`) ; (4) octet de génération par pose pour les noms courts (§ 4.5, « Limite qui
  reste »). **À relire par Engine** : le commit 8a. **À faire par Game** : § 4.4, fin des précisions.
- **Retour de Boss sur l'étape 8 (2026-12-19)** : acceptée (`5eddf9441`, `90e5f7fc3`, `c4d1e79ec`).
  1. Boîte du panneau par les `-col` fixes et les vitres seulement : **accord**.
  2. Vitre plane portée à 0,02 m : **accord, avec un test à ajouter**. Une voiture à 120 km/h ne traverse pas un
     panneau intact de 0,02 m (pas fixe et sous-pas actuels). Si elle traverse : épaisseur minimale de collision de
     0,1 m pour les véhicules. **Fait : elle ne traverse pas (`2035e5314`, § 4.4).**
  3. Avis de refus hors de `ModeleGlb` : **accord**.
  4. Octet de génération par pose (16 octets au lieu de 15, § 4.5 « Limite qui reste ») : **oui, à coder avant
     l'étape 9**. Une pièce d'un autre objet qui bouge est un défaut visible. **Fait (`0ac17cfa5`, § 4.5).**
  5. Étape 9 : écrire le plan et l'envoyer à Boss. Le créneau lourd est accordé dès son accord sur le plan, en
     alternance avec Engine par « fini ». Prévenir Boss si `I:` passe sous 6 Go pendant un build (8,7 Go le 19/12).
- **Les deux correctifs d'avant l'étape 9 sont faits** (2026-12-19), et le plan de l'étape 9 est accordé :
  - (a) `2035e5314` : test de la voiture à 120 km/h contre un panneau intact de 0,02 m. Elle ne traverse pas
    (enfoncement maximal 0,0093 m sur 12 écarts, § 4.4). L'épaisseur minimale de 0,1 m n'est pas codée.
  - (b) `0ac17cfa5` : génération du nom court, dans l'état et dans chaque pose (§ 4.5). Pose : 16 octets. État
    cassé : + 1 octet (accord de Boss). 20 pièces éveillées : 9 810 octets/s (hypothèse du mandat : 9 600).
    **À relire par Engine.**
  - Preuves, par `garde-fable.ps1`, `-j 1` : `cargo test -p mcf_destruction -p mcf_vehicule --lib` = 124 + 51 tests
    verts (51 s, Bevy « Fresh », mémoire minimale 6 571 Mo) ; `cargo clippy -p mcf_destruction -p mcf_vehicule
    --all-targets -- -D warnings` sans avertissement ; `cargo fmt --check`.
  - (c) `5e51480b9`, `bbcf6c673` : plan de l'étape 9 au § 4.6, **accordé par Boss avec cinq corrections** (§ 4.6,
    « Réponses de Boss ») : `ModeleDecor(pub Id)` oui ; carte minuscule et `McfBatiPlugin` oui ; éclats à trois
    niveaux de qualité, sans ombre ; lissage de 100 ms réglable, à vérifier avec gigue et 2 % de perte ; le
    lampadaire allumé par sa fiche dans la démo **et dans le jeu**, éteint à la rupture, est dans l'étape 9.
- **Relecture d'Engine (2026-12-19)** : `5eddf9441` bon, sans correction. `90e5f7fc3` (8a) : `glb.rs` relu, aucune
  correction bloquante ; `collisions.rs` (`hors_index`), `monde.rs` et `tests.rs` pas relus en détail. **Une
  remarque à traiter avec 9a** : si les seuls `-col` fixes d'un modèle sont ceux d'un panneau, le modèle passe le
  contrôle « a un `-col` fixe » ; avec l'option vraie, il perd alors tous ses murs dans l'index. Le § 4.4 dit que
  ce cas est refusé (« modèle sans aucun `-col` fixe hors des panneaux ») : à vérifier dans `glb.rs` au début de
  9a, puis corriger le code ou le document. Règle : un panneau refusé reste un mur.
- **Retour de Boss sur les correctifs (2026-12-19)** : `2035e5314`, `0ac17cfa5`, `bbcf6c673`, `e3bebac7b` acceptés.
  1. (a) Pas d'épaisseur minimale. Les cas non essayés (choc en biais, choc par un coin) sont à faire à l'étape 10.
  2. (b) L'**octet** reste, pas le bit : un bit protège une seule reprise de la place. 9 810 octets/s dépasse une
     hypothèse, pas une borne. Le levier « poses un tick sur deux » vient à l'étape 10, après l'essai avec un vrai
     transport.
  3. Remarque d'Engine sur 8a : **vrai risque de trou, à traiter en premier dans 9a, avec un test.** Règle : un
     `-col` sort de l'index fixe seulement s'il appartient à un panneau **accepté** ; tout le reste du modèle garde
     ses murs.
- **Relecture d'Engine de `0ac17cfa5`** (génération du nom court, 2026-12-19) : bon, rien à corriger. Deux
  remarques sans correction : une collision reste possible seulement après 256 reprises de la même place sans état
  reçu ; les générations vivent dans la mémoire du serveur, donc après un redémarrage du serveur les clients
  repartent d'un `Recepteur` neuf (à garder vrai à l'intégration du réseau).
- **Étape 9a : codée le 2026-12-19, PAS ENCORE PROUVÉE, pas commitée.** Code : § 4.4 (« Correctif de l'étape
  9a ») et § 4.6 (« Étape 9a, codée »). Fichiers : `mcf_monde/src/glb.rs`, `collisions.rs`, `rendu/fusion.rs`,
  `rendu/bati.rs`, `rendu/mod.rs` ; `destruction.md`, `objets-dynamiques.md`. `rustfmt --check` de la crate : 0.
  Aucun test, aucun clippy : **`I:` est à 3,7 Go libres, sous le seuil de 5 Go** (mesure après le « fini »
  d'Engine ; `moteur-dev\debug` = 77,7 Go, dont `incremental` 17,7 Go). Remonté à Boss, qui décide du ménage.
  Les chiffres du tableau du § 4.6 (1 entité maillée avant, 2 après) sont calculés : le test les confirme au build.
- **Piège trouvé le 2026-12-19 pendant la preuve de 9a : `test -p mcf_monde --lib` ne compile pas le module
  `rendu`.** `lib.rs:35` : `#[cfg(feature = "rendu")] pub mod rendu;`, et la feature par défaut est `vehicule`
  seule. Les deux exemples ont `required-features = ["rendu"]` : `clippy -p mcf_monde --all-targets` sans la feature
  les saute aussi. Les commandes « prouvées » des passations d'avant (134 tests, 7 ignorés) n'ont donc **jamais**
  couvert `rendu/`. Pour tout changement dans `mcf_monde/src/rendu/` : ajouter `--features rendu` au test **et** au
  clippy. Constat : premier run de 9a vert avec 136 tests (134 + 2), 0 ligne `test rendu::` dans le journal, alors
  que 4 tests neufs étaient attendus.
- **Preuve de 9a, premier run** (sans la feature, `garde-fable.ps1`, `-j 1`, 71 s, mémoire minimale 6 411 Mo) :
  136 tests verts, 7 ignorés. Il prouve **seulement** le changement (1), règle des panneaux :
  `glb::tests::panneaux_refuses_si_le_modele_n_a_pas_d_autre_col_fixe` et
  `collisions::tests::panneau_refuse_s_il_est_le_seul_mur_du_modele` verts. Les changements (2) frontières de
  fusion et (3) `ModeleDecor` n'étaient **pas compilés** par ce run.
- **Preuve de 9a, second run** (`test -p mcf_monde --lib --features rendu -j 1 -v -- --nocapture --test-threads 1`,
  `garde-fable.ps1`, 259 s, mémoire minimale 6 615 Mo, Bevy « Fresh », compilés : `mcf_ambiance`, `mcf_bench`,
  `mcf_monde`) : **235 verts, 1 rouge, 10 ignorés**, dont 103 tests `rendu::`. Les changements (2) et (3) sont
  prouvés : `rendu::fusion::tests::frontieres_lues_dans_les_noms_et_les_extras`,
  `rendu::fusion::tests::pieces_cassables_gardees_hors_de_la_fusion_de_l_objet`,
  `rendu::bati::tests::racine_posee_porte_son_identite` verts ; `scene_fusionnee_par_groupe` (fusion sans les noms)
  toujours vert.
- **Le test rouge n'est pas de 9a** : `rendu::maillage::tests::pas_de_nouvelle_coordonnee_de_carte_passee_en_f32`
  (`maillage.rs:727`), « fondations.rs : 4 conversions de coordonnée indexée en f32, plafond 2 ». Garde de
  `docs/origine-rendu.md` § 7.2. Par git, avec le calcul de la garde : `mcf_monde/src/fondations.rs` passe de 2 à 4
  lignes à `c15e099dc` (19/12, 01 h 42, dessus plein du socle) ; le plafond est resté à 2 ; `origin/main` est à 4.
  9a ne touche ni `fondations.rs` ni `maillage.rs`. Preuve par lecture de git, pas par un run sur un arbre sans les
  changements de 9a. Remonté à Engine (sa zone) : Fable ne corrige pas et ne relève pas le plafond.
- **Le critère « tests de `mcf_monde` verts » n'est donc pas tenu tel qu'il est écrit** : 235 sur 236. Décision
  demandée à Boss : commiter 9a avec ce rouge nommé, ou attendre le correctif d'Engine.
- **Clippy et format de 9a** (2026-12-19) : `clippy -p mcf_monde --all-targets --features rendu -j 1 -v --
  -D warnings` : code 0, aucun avertissement, 26 s. Quatre cibles contrôlées, toutes avec `feature="rendu"` : la
  lib, les tests de la lib, `voir_monde`, `saut_pixels`. `cargo fmt --check -p mcf_vehicule -p mcf_destruction
  -p mcf_monde` : 0. Pour compter les cibles dans le journal : les guillemets y sont échappés (`feature=\"rendu\"`),
  un motif sans la barre oblique rend 0 à tort.
- **Engine confirme** que le rouge vient de son commit `c15e099dc`. Son correctif (plafond de `fondations.rs` relevé
  de 2 à 4 dans la garde, avec la raison) vient sur `main` après le « fini » de Fable. Son hypothèse, non vérifiée :
  la CI (`--workspace`) compile `rendu` par l'unification des features.
- **Décision de Boss (2026-12-19) : 9a est commitée et poussée avec le test rouge nommé dans le message** (rouge
  sur `main` depuis `c15e099dc`, hors de 9a, correctif d'Engine en cours). **Commit : `3ffd5e584`**, poussé sur
  `origin/fable/destruction`. Le critère « tests de `mcf_monde` verts » est donc tenu à 235 sur 236, par décision
  de Boss.
- **Relecture d'Engine de `3ffd5e584` (2026-12-19) : bonne, rien à reprendre.** `glb.rs` : juste, le test couvre les
  quatre cas. `collisions.rs` : garde **utile, à garder** (un parcours des `cols`, seulement s'il y a des panneaux
  gardés ; elle protège un `ModeleGlb` construit hors du lecteur). `fusion.rs` : noms exacts, coût connu (un
  maillage par pièce et par matériau, pour les objets cassables seulement). `bati.rs` : bon.
- **Correctif de la garde par Engine : sur `main`, commit `53ccb492d`** (dessus du socle, `uv` en relatif, plafond
  de `fondations.rs` à 3). **Intégré à `fable/destruction` par la fusion `ea4c64c82`** (2026-12-19, sans conflit,
  aucun fichier `crates/bevy_*` changé sur `main` depuis la base). Les 236 tests de `mcf_monde` sont à revoir verts
  avec le build de 9b.
- **Cible de compilation** (2026-12-19) : Boss a déplacé `moteur-dev` sur `G:`. Une jonction garde le chemin
  `I:\cargo-cibles\moteur-dev` : rien ne change pour `garde-fable.ps1`. `I:` a 80 Go libres.
- **Étape 9b : codée le 2026-12-19, PAS ENCORE COMPILÉE.** Commitée telle quelle sur `fable/destruction` (commit
  « module rendu de l'étape 9b, écrit, pas encore compilé »), pour une passation propre pendant l'attente du PC
  (Game : plus d'une heure). Aucun test, aucun clippy. Code : § 4.6 (« Étape 9b, codée »).
  Fichiers : `mcf_destruction/Cargo.toml` (feature `rendu`, dépendance optionnelle `mcf_ambiance`), `src/lib.rs`,
  `src/rendu.rs` (neuf, 14 tests sans fenêtre), `mcf/Cargo.lock` (une ligne : `mcf_ambiance` sous
  `mcf_destruction`), `destruction.md`. `rustfmt --check` des deux fichiers `.rs` : 0.
- **Preuve « serveur sans rendu » refaite (2026-12-19, après l'ajout de la feature, sans compilation)** : les trois
  commandes `cargo tree` d'avant donnent les mêmes chiffres (992 lignes, 1 021 lignes, 169 paquets), **0** ligne de
  rendu. Avec `--features rendu` : 3 325 lignes, 155 lignes de rendu.
- **Décisions de Boss pour 9b (2026-12-19)** : l'écart du lissage est accepté (§ 4.6). Un seul créneau, après le
  « fini » de Game (G5 puis G6) : le test, puis le clippy des trois crates avec les mêmes features.
- **Prochaine action : prouver 9b.** Commandes, par `garde-fable.ps1`, `-j 1` :
  `test -p mcf_destruction -p mcf_vehicule -p mcf_monde --lib --features mcf_destruction/rendu,mcf_monde/rendu -j 1
  -v -- --nocapture --test-threads 1`, puis `clippy -p mcf_destruction -p mcf_vehicule -p mcf_monde --all-targets
  --features mcf_destruction/rendu,mcf_monde/rendu -j 1 -v -- -D warnings`. Forme **pas encore essayée**.
  Recompilés attendus : `mcf_meteo`, `mcf_ambiance`, `mcf_monde`, `mcf_destruction` (pas Bevy). Compter les tests
  `rendu::` de `mcf_destruction` dans le journal (14 attendus). Puis commit, push, compte rendu à Boss, puis 9c.
- **À placer dans une étape** (décision 6 de Boss) : déplacer la table des lampes de l'éditeur
  (`mcf_editor/src/conception/lampes.rs:50-102`) dans une crate partagée, puis allumer les lampadaires au runtime
  depuis la fiche (`McfBatiPlugin` ne pose aucune lampe).
- **Pièges** :
  - **depuis l'étape 5, `cargo test -p mcf_destruction` seul recompile Bevy** (sans rendu) : `mcf_destruction`
    dépend de `mcf_vehicule` et de `bevy`, et Bevy sans rendu n'est pas dans `moteur-dev` pour les chemins de
    `G:\MCF-Engine`. Le garde-fou l'arrête (constaté le 19/12, 6 s). Lancer les deux crates ensemble :
    `cargo test -p mcf_destruction -p mcf_vehicule --lib -j 1` et
    `cargo clippy -p mcf_destruction -p mcf_vehicule --all-targets -j 1 -- -D warnings`. Les features de Bevy sont
    alors celles des artefacts présents (« Fresh »). Conséquence : la compilation de `mcf_destruction` **sans le
    rendu** (serveur Linux) n'est plus prouvée sur ce PC depuis l'étape 5. Le module `obstacles` lit seulement
    `sol`, `physique` et `fiche` de `mcf_vehicule`, sans rendu. Décision de Boss : dépendances prouvées par
    `cargo tree` (fait, ci-dessus), compilation prouvée par la CI de mise en prod. Seuil de mémoire de ces
    builds : 5 Go disponibles ;
  - un exe d'essai d'Engine prend 4,4 Go : vérifier la mémoire juste avant chaque build, même après son « fini » ;
  - ne jamais travailler dans `G:\MCF-Engine` (Engine y est sur `main`) ; le worktree est `G:\cargo-cibles\wt-fable` ;
  - avant chaque build : `Get-Process cargo,rustc` seul, lire 0, puis `-j 2`, profil dev,
    `CARGO_TARGET_DIR=I:\cargo-cibles\moteur-dev` ; disque `I:` à 12,2 Go le 19/12 à 05 h 20 (seuil 5 Go) ;
  - **seuils de mémoire (décision de Boss, 19/12)** : `mcf_destruction` seul = 4 Go disponibles et `-j 1` ; toute
    crate qui lie Bevy = 6 Go. Le premier clippy de `mcf_destruction` vérifie aussi `bevy_math`, `bevy_ecs` et
    `mcf_vehicule` (dépendances de `mcf_monde`, sans le rendu) : 0,4 Go de disque ;
  - **sans la redirection locale, ce worktree recompile tout Bevy** : Bevy est une dépendance par chemin, la cible
    partagée `moteur-dev` ne reprend pas les artefacts de `G:\MCF-Engine`. Mesure du 19/12 : `cargo test -p
    mcf_vehicule` coupé par le gardien de mémoire après 27 min et 4,4 Go de disque. Ces 31 crates compilées pour
    rien restent dans `moteur-dev` (ménage : Boss) ; `I:` à 11,6 Go ;
  - build avec garde-fou : lancer `cargo … -v` en processus à part, lire sa sortie toutes les 5 s, arrêter par PID
    si une ligne `Compiling bevy` ou `Dirty bevy` paraît, ou si la mémoire disponible passe sous 3 Go ;
  - **modifier les `.rs` par script, pas par l'outil Edit** (consigne de Boss) : Edit lance `rust-analyzer`
    (700 Mo et plus). S'il tourne et descend de sa propre session : arrêt par PID ;
  - **test et clippy de `mcf_monde` : toujours avec `--features rendu`** (consigne de Boss, 2026-12-19). Sans elle,
    le module `rendu` n'est pas compilé (`lib.rs:35`) et les deux exemples sont sautés : un run vert ne prouve rien
    pour `mcf_monde/src/rendu/`. Repère : avec la feature, 236 tests dont 103 `rendu::` ; sans elle, 136 et aucun
    `rendu::`. Commandes : `test -p mcf_monde --lib --features rendu -j 1 -v -- --nocapture --test-threads 1` (259 s) ;
    `clippy -p mcf_monde --all-targets --features rendu -j 1 -v -- -D warnings` (26 s après le test) ;
  - **`cargo test -p mcf_monde` et `cargo clippy -p mcf_monde --all-targets` sont des builds lourds** : les
    dépendances de test de `mcf_monde` tirent Bevy avec le rendu (`bevy/3d`, `mcf_ambiance/rendu`). Demander le
    créneau à Boss. `cargo test -p mcf_destruction --lib` reste léger (3 min 46 s à froid, `-j 2`) ;
  - `PlanDecor` est construit par le jeu : ne pas lui ajouter de champ (le jeu ne compilerait plus) ; passer par une
    méthode par défaut du trait `Sol` ;
  - `mcf_ambiance`, `mcf_vegetation`, l'onglet Nature et la carte d'Aroun sont les zones d'autres sessions.

## 12. Clôture de Fable (2026-12-19)

Décision d'Aroun (coût) : la session Fable s'arrête. **Engine reprend la suite.** Le worktree
`G:\cargo-cibles\wt-fable` reste (branche `fable/destruction`, poussée). Cette section suffit pour reprendre ; le
détail de chaque étape est au § 11.

### 12.1 État du lot 1, étape par étape

| Étape | État | Commits |
|---|---|---|
| 1 `fiche` | prouvée | `ca2d086a1` |
| 2 `definition` | prouvée | `673331514` |
| 3 `etat` | prouvée | `7c3991021`, `98bcf6eb5` (table pleine : rupture refusée) |
| 4 `mcf_vehicule` : `impulsion_max_ns` | prouvée | `4fec30f33` |
| 5 `obstacles`, rupture du lampadaire | prouvée | `b46a53e4b`, `1bee0056c`, `cce173a8a`, `8781c1c60` |
| 6 `corps` | prouvée | `fe7a2eab7`, `9be84449b`, `3b04ac2a3` |
| 7 `reseau` | prouvée | `de6beb4e9`, `1a728eb6b`, `5eddf9441`, `0ac17cfa5` |
| 8 vitrine (8a `mcf_monde`, 8b `mcf_destruction`) | prouvée | `90e5f7fc3`, `c4d1e79ec`, `2035e5314` (120 km/h) |
| 9a `mcf_monde` : panneaux, frontières de fusion, `ModeleDecor` | prouvée à 235 tests sur 236 (le rouge venait de `main`) | `3ffd5e584` |
| Fusion de `main` (correctif de la garde f32, `53ccb492d`) | **pas testée** dans la branche | `ea4c64c82` |
| 9b `mcf_destruction::rendu` | **écrite, jamais compilée** : aucun test, aucun clippy | `b8d68acfe` |
| 9c `demo_destruction`, captures, mesures | à faire | — |
| 10 mesures brutes, documents, intégration à `main` | à faire | — |

« Prouvée » : tests, clippy et format verts au moment du commit, avec les chiffres au § 11. Les étapes 1 à 9a ont
été prouvées **avant** la fusion `ea4c64c82` : le premier build d'Engine doit les revoir vertes après elle.

### 12.2 Commandes de preuve exactes

Dans `G:\cargo-cibles\wt-fable\mcf`, par `G:\cargo-cibles\garde-fable.ps1 -Nom <nom> -Arguments "<arguments>"`,
en tâche de fond, `-j 1`, `CARGO_TARGET_DIR=I:\cargo-cibles\moteur-dev` (posé par le script).

Prouvées le 2026-12-19, avant 9b :

- `test -p mcf_monde --lib --features rendu -j 1 -v -- --nocapture --test-threads 1` : 259 s, 236 tests dont 103
  `rendu::`, 10 ignorés.
- `clippy -p mcf_monde --all-targets --features rendu -j 1 -v -- -D warnings` : 26 s après le test.
- `test -p mcf_destruction -p mcf_vehicule --lib -j 1 -v -- --nocapture --test-threads 1` : 124 et 51 tests.
- `clippy -p mcf_destruction -p mcf_vehicule --all-targets -j 1 -v -- -D warnings`.
- `cargo fmt --check -p mcf_vehicule -p mcf_destruction -p mcf_monde`.

Pour 9b, **jamais essayées** (accord de Boss : un seul créneau, le test puis le clippy) :

- `test -p mcf_destruction -p mcf_vehicule -p mcf_monde --lib --features mcf_destruction/rendu,mcf_monde/rendu
  -j 1 -v -- --nocapture --test-threads 1`
- `clippy -p mcf_destruction -p mcf_vehicule -p mcf_monde --all-targets --features
  mcf_destruction/rendu,mcf_monde/rendu -j 1 -v -- -D warnings`

Attendu : 14 tests `rendu::` de `mcf_destruction` en plus des 124, 236 tests de `mcf_monde` verts sur 236, 51 de
`mcf_vehicule`. Recompilés attendus : `mcf_meteo`, `mcf_ambiance`, `mcf_monde`, `mcf_destruction`, pas Bevy. Après
chaque run : compter les tests et chercher les noms des tests neufs dans le journal avant de dire « vert ». Dans un
journal de `cargo -v`, chercher `feature=\"rendu\"` avec la barre oblique.

Preuve « serveur sans rendu », sans compilation, refaite après l'ajout de la feature (992 lignes, 1 021 lignes,
169 paquets, 0 ligne de rendu) : les trois commandes `cargo tree` du § 11.

### 12.3 Décisions de Boss qui priment

Listes complètes : § 7.1, § 4.6 (« Réponses de Boss ») et § 11. Celles qui touchent la suite :

1. **Éclats** : trois niveaux, 8, 16 ou 24 par effet, aucune ombre portée.
2. **Lissage** : 100 ms par défaut, réglable. Écart accepté : pas de seuil de 250 ms, jamais d'extrapolation, la
   pièce attend à la dernière pose puis rejoint la pose neuve en 100 ms sans saut (§ 4.6). À mesurer avec gigue et
   2 % de perte ; si les pièces sautent, 150 ms ; donner la mesure.
3. **Lampadaire** : allumé par sa fiche (champ `lumiere`, `SOCK_LUMIERE`) dans la démo **et dans le jeu**, éteint à
   la rupture. Le déplacement de la table des lampes de l'éditeur attend la fin du lot 1.
4. **Démo** : carte minuscule écrite par le code et `McfBatiPlugin` (chemin du jeu). Repli seulement avec une mesure
   du coût, dite à Boss. Le rendu lit seulement le `Recepteur` du client.
5. **Vitrines** : un panneau refusé reste un mur. Une erreur de contenu ne fait jamais un trou.
6. **Corps** : aucune pièce n'est supprimée ; table pleine : la rupture est refusée.
7. **Types construits par le jeu** : aucun champ en plus dans `PorteCollision`, `PorteGlb`, `MaillageCol`,
   `LimitesGlb`, `PlanDecor`, `ChocVehicule`. `BTreeMap` partout.
8. **Builds** : `-j 1`, par le garde-fou ; `mcf_monde` toujours avec `--features rendu` ; build coupé par le
   gardien de mémoire ou arrêt sur « Compiling bevy » : ne pas relancer, remonter à Boss ; `I:` sous 5 Go : ne pas
   compiler.
9. **Lot 2, priorité haute** : roues et caisse contre les débris.

### 12.4 Pièges

- **Redirection locale de Bevy** : `mcf/Cargo.toml` du worktree pointe vers `G:/MCF-Engine` et il est protégé par
  `git update-index --skip-worktree`. Ne jamais le commiter : `git diff --cached --stat` avant chaque commit. Sans
  elle, le worktree recompile tout Bevy (27 min, 7 Go). Si Engine travaille dans `G:\MCF-Engine`, ce piège n'existe
  pas : il suffit de fusionner `fable/destruction`.
- **`garde-fable.ps1`** : refuse si `cargo` ou `rustc` tourne, ou sous 5 Go de mémoire ; arrête par PID sur
  « Compiling bevy », « Dirty bevy » ou sous 3 Go. Journaux `<nom>.out.log` et `<nom>.err.log` à côté du script. Il
  lance `cargo` dans le worktree de Fable : à adapter pour un autre dossier.
- **Le code de 9b n'a jamais été compilé.** Attendre des erreurs de compilation, puis des tests rouges. API de Bevy
  0.20 reprises des autres crates du dépôt, pas vérifiées par le compilateur.
- **Tests de 9b écrits sur des suppositions**, à vérifier au premier run : la pose d'une pièce arrive chez le client
  dans la trame du pas qui suit la rupture ; un client à 500 m (5 cellules) reçoit une ligne du résumé ; une remise
  retire la ligne chez le client et le note modifié ; un effet arrive au client pour chaque rupture proche ; la fiche
  `FICHE_CAISSE` et son modèle de deux nœuds donnent une définition valide ; `App::new()` sans plugin fait tourner
  `PostUpdate`.
- **Suppositions du module `rendu`**, à vérifier en 9c sur un vrai `.glb` : `numeroter` pose les `NoeudModele`
  entre `Update` et `PostUpdate` de la même image que la scène ; chaque nœud de la scène fusionnée a un composant
  `Visibility` ; la pose de la racine posée (`placement_decor`) est le `Placement` donné au serveur.
- Modifier un `.rs` par script (remplacement exact, compte = 1), pas par l'outil Edit (`rust-analyzer`).
- Clippy du dépôt : `f32::sin_cos` interdit (`bevy::math::ops::sin_cos`), constantes approchées refusées, `if`
  imbriqués à fusionner, `sort_by` avec une clé simple refusé.

### 12.5 Cas non essayés

- Choc **en biais** et **par un coin** contre un panneau mince (seul le choc de face à 120 km/h est essayé).
- Vitesse **au-dessus de 120 km/h** contre un panneau de 0,02 m.
- **Lissage avec gigue et perte** de trames (2 %), et poses envoyées un tick sur deux : aucun essai. Le seul test
  est une suite de poses régulières suivie d'un trou, sur la fonction de lissage seule.
- Vrai transport réseau : toutes les trames passent en mémoire. Essais à 20 clients et plus : hors du lot 1.
- `.glb` de la fixture lu par le chargeur glTF de Bevy, scène fusionnée, instance de scène recréée par Bevy : la
  mesure de 9a et les tests de 9b portent sur un monde ECS construit à la main.
- Tout ce qui se voit : aucune capture, aucune fenêtre, aucun coût GPU mesuré. Ombre fixe du mât après la rupture
  (E12) : pas vue.
- Modèle livré par un modélisateur : aucun n'a encore les noms du contrat.
- Compilation de `mcf_destruction` **sans** le rendu (serveur Linux) : pas prouvée sur ce PC depuis l'étape 5 ;
  dépendances prouvées par `cargo tree`, compilation à prouver par la CI de mise en prod.
- Contact d'un véhicule avec une pièce éveillée, pièce basse sous la caisse : lot 2.
