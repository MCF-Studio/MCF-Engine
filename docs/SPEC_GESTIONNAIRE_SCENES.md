# Spec — Gestionnaire de scènes (v1)

Demande d'Aroun (2026-12-01) : « un gestionnaire de scènes pour qu'on puisse enfin commencer à créer le jeu ».
Objectif : **v1 vite utilisable, extensible**, qui permette d'attaquer la conversion du jeu Godot
(`I:\game_dev\Godot\mcf-2d-rp-`, 584 `.tscn` sous `scenes/`). Module « Scènes » de la phase 3 (`ROADMAP.md`) et
§ 4.3 / § 5.4 de `MCF_Engine_Specification_Editeur_Scenes_Cartes.md`.

## 1. Périmètre v1

| Fait en v1 | Pour plus tard |
|---|---|
| Format de scène texte versionné `*.mcfscene.json` | Surcharges de propriétés par instance de prefab |
| Arbre d'entités nommées, identifiants stables, transform | Gizmo de déplacement dans la vue (v1 : inspecteur) |
| Modèles 3D par **identifiant de la bibliothèque** | Physique réelle (v1 : formes de collision décrites, pas simulées) |
| Lumière, caméra, collision simple, point d'apparition, comportements nommés | Exécution des comportements (registre Rust côté jeu) |
| Instance d'une scène dans une autre (prefab), cycles refusés | Onglets multi-scènes, vignettes de scènes |
| Crate `mcf_scene` sans éditeur (le jeu la charge aussi) | Format `.bsn` quand Bevy le publiera |
| Éditeur : liste des scènes, hiérarchie (glisser pour reparenter), inspecteur, ajout, annuler / refaire, Ctrl+S, aperçu Ctrl+P | Mode jeu complet (simulation, joueur) |
| Convertisseur `.tscn` → `.mcfscene.json` **partiel** (cas simples) | Scripts GDScript (jamais convertis automatiquement) |

## 2. Choix du format : JSON plutôt que RON

La roadmap prévoyait « le format réflexion de Bevy (RON) ». Décision : **JSON à schéma fermé**, pour trois raisons.

1. **Sécurité** : une scène réflexion RON peut nommer *n'importe quel* type enregistré dans Bevy ; le fichier décide
   alors des composants créés. Ici le schéma est fermé (`deny_unknown_fields` partout) : un fichier ne peut décrire
   que ce que la v1 sait faire, borné et validé.
2. **Stabilité** : le format réflexion change avec les versions de Bevy (noms de types, chemins de modules) ; le
   nôtre ne change que par décision, avec un numéro de version.
3. **Cohérence** : `serde_json` (déjà dans le workspace, avec `float_roundtrip` pour un aller-retour exact) sert
   déjà `.mcfmap`, `carte.mcfcarte.json` et `bibliotheque.json` ; **aucune nouvelle crate**.

Le coût : un convertisseur sera nécessaire vers `.bsn` le jour venu (le schéma fermé le rend simple).

## 3. Format `*.mcfscene.json` (version 1)

```json
{
  "format": "mcfscene",
  "version": 1,
  "nom": "Station-service",
  "entites": [
    { "id": "9f2c41d07a3b5e18", "nom": "Pompe", "parent": null,
      "position": [0, 0, -3], "rotation": [0, 0, 0, 1], "echelle": [1, 1, 1],
      "modele": "pompe_essence" },
    { "id": "0b7d5e31c2a49f60", "nom": "Néon", "parent": "9f2c41d07a3b5e18",
      "position": [0, 3, 0],
      "lumiere": { "genre": "point", "couleur": [1, 0.9, 0.7], "intensite": 800, "portee": 12, "ombres": false } },
    { "id": "51aa0c9e7d3b2f84", "nom": "Caisse", "instance": "props/caisse_bois" }
  ]
}
```

- **Liste plate** avec `parent` (identifiant) : validation simple (pas de récursion), diffs Git lisibles, ordre de
  la liste = ordre des frères. Racines : `parent` absent ou `null`.
- **Identifiants** : 16 caractères hexadécimaux minuscules (64 bits), aléatoires à la création, stables ensuite
  (spec § 12.5). Uniques dans le fichier.
- **Transform** : `position` (m), `rotation` (quaternion x, y, z, w, renormalisé), `echelle`. Repère du projet : Y en
  haut, avant = −Z (identique à Godot). Valeurs par défaut omises à l'écriture.
- **Composants** (tous optionnels, au plus un de chaque, sauf comportements) :
  - `modele` : identifiant d'un objet de `bibliotheque.json` (jamais un chemin) ;
  - `lumiere` : `genre` `point` | `spot` | `soleil`, couleur, intensité (lumens ; lux pour `soleil`), portée, angle
    (spot), ombres ;
  - `camera` : `fov_deg`, `principale` ;
  - `collision` : `forme` boîte (`taille`) | sphère (`rayon`) | capsule (`rayon`, `hauteur`), `genre`
    `statique` | `declencheur` ;
  - `apparition` : `groupe` (ex. `joueurs`) ;
  - `comportements` : liste de `{ "nom": "porte_coulissante", "parametres": { "vitesse": 1.5 } }` — **un nom**,
    résolu plus tard dans un registre Rust du jeu ; aucun code dans le fichier ;
  - `instance` : identifiant d'une autre scène du projet (prefab) ; ses entités deviennent les enfants de celle-ci.
- **Identifiant de scène** : chemin relatif sous `<projet>/scenes/`, sans extension, segments `[a-z0-9_-]`
  (`props/caisse_bois` → `<projet>/scenes/props/caisse_bois.mcfscene.json`).

## 4. Modèle de permissions (qui voit / fait quoi)

| Acteur | Peut | Ne peut pas |
|---|---|---|
| Dev / level designer (éditeur, PC local) | lire, créer, modifier, renommer, dupliquer, supprimer (corbeille) les scènes **du dossier projet ouvert** | écrire hors de `<projet>/scenes/` (et `<projet>/.corbeille/`) |
| Jeu (client, plus tard serveur) | **lire** les scènes du projet livré, instancier | écrire une scène, charger une scène hors du projet |
| Fichier de scène | décrire des données bornées | nommer un chemin, un type Bevy arbitraire, du code, une URL |
| Convertisseur Godot (CLI) | lire le projet Godot indiqué, écrire dans `<projet>/scenes/godot/` | exécuter du GDScript, écrire ailleurs |

Pas de compte ni de réseau en v1 : l'éditeur est un outil local. Les mods joueurs (§ 13.2) passeront par ce même
validateur, avec en plus une liste blanche de comportements autorisés.

## 5. Menaces et parades

Les fichiers de scène sont **non fiables** (venus d'un dépôt Git, d'un mod, d'une conversion).

| Menace | Parade |
|---|---|
| Fichier énorme (mémoire, gel) | taille vérifiée **avant** lecture (4 Mio), lecture bornée (`take`) |
| JSON très imbriqué (pile) | profondeur mesurée avant l'analyse (≤ 16) |
| Champ inconnu / type détourné | `deny_unknown_fields` sur chaque structure, `format` et `version` exacts |
| Traversée de chemin (`../../`, `C:\`, lien symbolique) | aucun chemin dans le fichier ; identifiants de scène à segments `[a-z0-9_-]`, résolus sous `<projet>/scenes/` ; fichiers ordinaires seulement (`symlink_metadata`), lien symbolique refusé |
| Modèle arbitraire chargé | `modele` = identifiant de la bibliothèque ; le chemin vient du catalogue (lui-même validé, chemins confinés) |
| Exécution de code | aucune : `comportements` = nom + paramètres scalaires bornés ; le jeu associe le nom à du code Rust compilé |
| Cycle de prefabs (A ⊂ B ⊂ A), explosion combinatoire | cycles détectés, profondeur d'instance ≤ 8, total ≤ 100 000 entités résolues |
| Arbre incohérent (parent absent, cycle de parents, doublon d'id) | refusé à la validation |
| Nombres invalides (NaN, ∞, échelle nulle, valeurs absurdes) | refusés ; bornes : position ≤ 10⁶ m, échelle 10⁻⁴…10⁴, intensité, portée, angles bornés |
| Textes (noms) piégés : caractères de contrôle, très longs | refusés ; noms ≤ 80 caractères, sans contrôle |
| Écriture partielle (coupure, plantage) | validation **avant** écriture, puis fichier temporaire + renommage atomique |
| Écrasement involontaire (renommer / dupliquer sur une scène existante) | refusé ; suppression = déplacement dans `<projet>/.corbeille/`, refusée si la scène est utilisée comme prefab |
| Convertisseur : `.tscn` piégé | même discipline : taille bornée, `res://` seul accepté, `..` refusé, sortie confinée ; rien n'est exécuté |

## 6. Isolation

- **Entre projets** : l'éditeur et le jeu n'ouvrent qu'un dossier projet ; toute référence est relative à celui-ci.
- **Entre scènes** : une scène ne modifie jamais une autre ; un prefab est lu, jamais réécrit par l'instance.
  Renommer une scène met à jour les références des autres scènes du projet, explicitement, et le dit.
- **Éditeur / jeu** : `mcf_scene` ne dépend pas de l'éditeur ; l'éditeur n'ajoute que de l'affichage (gizmos,
  caméras désactivées). Les caméras d'une scène sont créées **inactives** dans l'éditeur.
- **Clients tiers** : sans objet en v1 (pas de serveur). Côté jeu en réseau, le serveur fera foi : un client ne
  pousse jamais de scène au serveur.

## 7. Bevy

- `mcf_scene` (sans fonctionnalité) : format, validation, lecture / écriture, projet (liste, renommer, dupliquer,
  supprimer), résolution des prefabs. Utilisable par le serveur et les outils.
- `mcf_scene` fonctionnalité `rendu` : instanciation dans Bevy. Chaque entité de scène = un **nœud** (`Name`,
  `Transform`, `Visibility`, `EntiteScene`, composants de gameplay `Collision`, `PointApparition`,
  `Comportements`) et, s'il y a quelque chose à afficher, un enfant **contenu** (modèle glTF, lumière, caméra,
  contenu d'un prefab). L'éditeur met ainsi à jour un transform sans recharger le modèle.
- Les modèles sont résolus par une ressource `CatalogueModeles` (identifiant → chemin d'asset), remplie par l'hôte
  (l'éditeur la remplit depuis `bibliotheque.json`).
- **Bibliothèque du jeu** (ajout 2026-12-02, remontée 2.6) : si le dossier `assets` voisin du projet
  (`<projet>/../assets/bibliotheque.json`) contient une bibliothèque au même format, l'éditeur met ses sections en
  tête de celle du moteur. Chemins relatifs à ce dossier `assets`, chargés par la source d'assets `jeu://` (lecture
  seule). Même validation que la bibliothèque du moteur (fichier non fiable : chemins confinés, bornes) ; un
  identifiant déjà pris par le moteur pour un autre modèle fait refuser toute la bibliothèque du jeu (message dans
  la barre d'état), jamais de remplacement silencieux.

## 8. Conversion depuis Godot (`.tscn` → `.mcfscene.json`)

| Godot | MCF | Remarque |
|---|---|---|
| `[node type="Node3D"]`, `Marker3D`, corps (`StaticBody3D`, `Area3D`, `RigidBody3D`, `CharacterBody3D`) | entité | nom, transform |
| `instance=ExtResource(…glb)` | `modele` | via `fichier` de la bibliothèque (`res://resources/models/<fichier>`) ; absent → avertissement |
| `instance=ExtResource(…tscn)` | `instance` | `res://scenes/a/B.tscn` → scène `godot/a/b` (convertie aussi avec `--dependances`) ; identifiants d'entités dérivés du chemin du nœud : reconvertir redonne le même fichier |
| `CollisionShape3D` + `BoxShape3D` / `SphereShape3D` / `CapsuleShape3D` | `collision` | `declencheur` sous un `Area3D`, sinon `statique` |
| `OmniLight3D` / `SpotLight3D` / `DirectionalLight3D` | `lumiere` | `light_energy` converti grossièrement (à recalibrer à l'œil) |
| `Camera3D` | `camera` | `fov`, `current` |
| `script = ExtResource(…gd)` | `comportements: [{nom: <nom du fichier>}]` | le code GDScript est à réécrire en Rust |
| `Transform3D(…)` | position / rotation / échelle | Godot écrit la base ligne par ligne ; décomposition TRS (cisaillement perdu, signalé) |
| Autres (`MeshInstance3D` à maillage intégré, `Label3D`, sons, particules, véhicules, UI 2D…) | entité vide | listés dans le rapport « non converti » |

Le convertisseur est **partiel** et le dit : chaque fichier converti donne un rapport (nœuds convertis, ignorés,
modèles introuvables).

## 9. Critères de fin v1

- Aller-retour disque identique octet pour octet ; fichiers piégés refusés (tests) ; prefab résolu, cycle refusé.
- Dans l'éditeur : créer une scène, y poser un modèle de la bibliothèque, une lumière, un point d'apparition, une
  instance d'une autre scène, enregistrer, rouvrir à l'identique ; annuler / refaire.
- `cargo fmt`, `cargo clippy -D warnings` propres sur nos crates.
