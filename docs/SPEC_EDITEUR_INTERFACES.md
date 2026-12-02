# Spec — Éditeur d'interfaces (v1)

Demande d'Aroun (2026-12-01) : « un éditeur pour les interfaces graphiques, qu'on puisse déplacer les textes, poser
des panels, poser des boutons et tout ça, qu'on ait vraiment de quoi éditer les interfaces graphiques avec le
moteur ».

Module de la phase 3 (`ROADMAP.md`), à côté du gestionnaire de scènes (`SPEC_GESTIONNAIRE_SCENES.md`), dont il
reprend la discipline : schéma fermé, fichiers non fiables, crate partagée jeu / éditeur.

## 1. Périmètre v1

| Fait en v1 | Pour plus tard |
|---|---|
| Format texte versionné `*.mcfui.json`, crate `mcf_ui` sans éditeur (le jeu la charge aussi) | Polices au choix (v1 : Mona Sans, OFL 1.1, embarquée dans `mcf_ui` : la police par défaut de Bevy n'a pas les accents) |
| Éléments : **panneau**, **texte**, **bouton**, **image** (PNG du projet), **barre** (vie, chargement) | Saisie masquée (mot de passe : Bevy 0.20 ne la permet pas) |
| Contrôles (2026-12-02) : **champ de saisie**, **case à cocher**, **curseur**, **liste de choix**, **onglets**, panneau **défilant** (liste) | Fermeture d'une liste de choix par un clic à côté |
| Placement par **ancre** (9 points ou libre) + décalage + taille, ou **remplir** le parent avec marges | Animations d'interface (apparition, survol animé) |
| Panneaux « libre », « colonne » ou « ligne » (enfants empilés automatiquement) | Styles partagés (thèmes) entre interfaces |
| Rendu **bevy_ui** identique dans l'éditeur et le jeu (WYSIWYG) | Traductions (textes par clé de langue) |
| Éditeur : canevas à la résolution de référence, glisser, poignées de taille, magnétisme (grille, bords et centre du parent), flèches au pixel, hiérarchie (glisser pour reparenter), inspecteur, copier / coller, annuler / refaire, Ctrl+S, aperçu interactif Ctrl+P | Sélection multiple, alignement de plusieurs éléments |
| Boutons : une **action nommée** que le jeu associe à son code Rust | `.uimcf` (phase 8) : ce format en restera la cible de conversion |

## 2. Format `*.mcfui.json` (version 1)

```json
{
  "format": "mcfui",
  "version": 1,
  "nom": "Menu principal",
  "reference": [1920, 1080],
  "elements": [
    { "id": "9f2c41d07a3b5e18", "nom": "Fond", "remplir": [0, 0, 0, 0],
      "contenu": { "panneau": { "fond": [0.05, 0.06, 0.08, 0.85] } } },
    { "id": "0b7d5e31c2a49f60", "nom": "Titre", "parent": "9f2c41d07a3b5e18",
      "ancre": [0.5, 0.2], "taille": [900, 120],
      "contenu": { "texte": { "texte": "DEAD OR ALIVE", "taille": 72, "couleur": [1, 1, 1, 1],
                              "alignement": "centre" } } },
    { "id": "51aa0c9e7d3b2f84", "nom": "Jouer", "parent": "9f2c41d07a3b5e18",
      "ancre": [0.5, 0.6], "taille": [360, 72],
      "contenu": { "bouton": { "texte": "Jouer", "action": "menu.jouer" } } }
  ]
}
```

- **Liste plate** avec `parent` (identifiant), comme les scènes : validation simple, diffs Git lisibles. L'ordre de
  la liste est l'ordre des frères ; **le dernier frère est dessiné au-dessus**.
- **Identifiants** : 16 caractères hexadécimaux (même type que `mcf_scene::IdEntite`), stables.
- **`reference`** : résolution pour laquelle l'interface est dessinée (320…7680 × 240…4320). Le jeu met l'interface
  à l'échelle de la fenêtre en gardant la hauteur (`EchelleAuto`).
- **Placement** (pixels de la référence, Y vers le bas comme à l'écran) :
  - `ancre` `[ax, ay]` ∈ [0, 1] : point du parent où l'élément est accroché, **et** point de l'élément qui y est
    posé (`[0, 0]` coin haut gauche, `[0.5, 0.5]` centre, `[1, 1]` coin bas droit) ;
  - `position` `[x, y]` : décalage depuis ce point ; `taille` `[l, h]` ;
  - `remplir` `[gauche, haut, droite, bas]` (facultatif) : l'élément occupe tout le parent moins ces marges
    (`ancre`, `position`, `taille` ignorés) ;
  - dans un panneau « colonne » ou « ligne », l'enfant est placé par le panneau (seule sa `taille` compte).
- **Contenu** (exactement un) :
  - `panneau` : `fond`, `bordure` (px), `couleur_bordure`, `arrondi` (px), `disposition` `libre` | `colonne` |
    `ligne`, `ecart`, `marge_interne`, `alignement` `debut` | `centre` | `fin` ;
  - `texte` : `texte` (≤ 2 000 caractères, retours à la ligne permis), `taille`, `couleur`, `alignement`
    `gauche` | `centre` | `droite`, `vertical` `haut` | `centre` | `bas`, `gras` ;
  - `bouton` : `texte`, `taille_texte`, `couleur_texte`, `fond`, `fond_survol`, `fond_appui`, `bordure`,
    `couleur_bordure`, `arrondi`, `action` ;
  - `image` : `image` (nom d'un PNG de `<projet>/interfaces/images/`), `teinte` ;
  - `barre` : `valeur` ∈ [0, 1], `fond`, `couleur`, `arrondi`, `sens` `droite` | `gauche` | `haut` | `bas` ;
  - `saisie` : `valeur`, `indice` (texte grisé quand vide), `taille_texte`, `couleur_texte`, `fond`,
    `couleur_bordure`, `couleur_focus`, `bordure`, `arrondi`, `max_caracteres` (1…1 000, 64 par défaut), `filtre`
    `tout` | `chiffres` | `alphanumerique`, `action` ;
  - `case` : `texte`, `cochee`, `taille_texte`, `couleur_texte`, `couleur`, `action` ;
  - `curseur` : `min`, `max` (±10⁹), `valeur`, `pas` (0 = continu), `fond`, `couleur`, `couleur_poignee`, `action` ;
  - `choix` (liste déroulante) : `options` (1…64 libellés), `choisi`, `taille_texte`, `couleur_texte`, `fond`,
    `fond_survol`, `fond_liste`, `arrondi`, `action` ;
  - `onglets` : `onglets` (1…64 libellés), `choisi`, `hauteur_barre`, `taille_texte`, `couleur_texte`, `fond`,
    `fond_actif`, `fond_page`, `arrondi`, `action`. Le *n*-ième enfant de l'élément est la page du *n*-ième onglet ;
  - `panneau` avec `defilement: true` : contenu défilant (molette, barre de défilement) ; avec la disposition
    `colonne`, c'est une liste.
- **Couleurs** : `[r, g, b, a]` sRGB, chaque composante dans [0, 1]. Valeurs par défaut omises à l'écriture.
- **Identifiant d'interface** : chemin relatif sous `<projet>/interfaces/`, sans extension, segments
  `[a-z0-9_-]` (`menus/principal` → `<projet>/interfaces/menus/principal.mcfui.json`).
- **Action** d'un bouton : 1 à 64 caractères `a-z 0-9 _ - .` (`menu.jouer`, `inventaire.fermer`). Le jeu
  reçoit le message `ActionUi { action, element }` et décide ; **un nom inconnu du jeu ne fait rien**. Les
  contrôles envoient `ValeurUi { action, element, valeur, finale }` (`valeur` : `Booleen`, `Nombre`,
  `Choix { indice, texte }` ou `Texte` ; `finale` est faux pendant le glisser d'un curseur). Une saisie n'envoie sa
  valeur qu'à Entrée. Clic ou Tab donne le clavier à un champ.

## 3. Côté jeu (`mcf_ui`, fonctionnalité `rendu`)

```rust
app.add_plugins(McfUiPlugin);
let interface = projet.lire("menus/principal")?;          // validée
let racine = instancier(&mut commands, &interface, &images, None);
// boutons :
fn actions(mut lus: MessageReader<ActionUi>) { for a in lus.read() { match a.action.as_str() { "menu.jouer" => …, _ => {} } } }
// contrôles :
fn reglages(mut lus: MessageReader<ValeurUi>) {
    for v in lus.read().filter(|v| v.finale) {
        match (v.action.as_str(), &v.valeur) { ("options.volume", ValeurControle::Nombre(x)) => …, _ => {} }
    }
}
// textes et barres par nom :
let score = interfaces.get(racine)?.texte("Score");      // entité Text à modifier
commands.entity(barre).insert(ValeurBarre(0.4));        // barre de vie
```

Les images sont fournies par l'hôte (`ImagesUi` : nom → `Handle<Image>`), comme `CatalogueModeles` pour les scènes :
le fichier ne donne qu'un nom, jamais un chemin.

## 4. Modèle de permissions (qui voit / fait quoi)

| Acteur | Peut | Ne peut pas |
|---|---|---|
| Dev / graphiste (éditeur, PC local) | lire, créer, modifier, renommer, dupliquer, supprimer (corbeille) les interfaces **du dossier projet ouvert** ; importer un PNG dans `<projet>/interfaces/images/` | écrire hors de `<projet>/interfaces/` (et `<projet>/.corbeille/`) |
| Jeu (client) | **lire** les interfaces du projet livré, les afficher, recevoir les actions | écrire une interface, en charger une hors du projet |
| Fichier d'interface | décrire des éléments bornés et des **noms** d'actions / d'images | nommer un chemin, une URL, un type Bevy, du code |
| Serveur | rien : l'interface est purement locale au client | — |

Pas de compte ni de réseau : l'éditeur est un outil local. Une action reçue par le jeu est une **intention du
joueur**, jamais une autorisation : tout effet de jeu en réseau reste validé par le serveur, comme une touche du
clavier.

## 5. Menaces et parades

Les fichiers d'interface et les images sont **non fiables** (dépôt Git, mod, échange entre membres).

| Menace | Parade |
|---|---|
| Fichier énorme (mémoire, gel) | taille vérifiée **avant** lecture (2 Mio), lecture bornée (`take`) |
| JSON très imbriqué (pile) | profondeur mesurée avant l'analyse (≤ 16) |
| Champ inconnu / type détourné | `deny_unknown_fields` partout, `format` et `version` exacts, contenu = enum fermé |
| Traversée de chemin, lien symbolique | aucun chemin dans le fichier ; identifiants `[a-z0-9_-]` résolus sous `<projet>/interfaces/` ; liens et jonctions refusés sur tout le trajet |
| Image piégée (bombe de décompression, faux PNG) | nom `[a-z0-9_-]+.png` seulement, fichier ≤ 8 Mio, signature PNG, dimensions lues dans l'en-tête **avant** décodage (≤ 4096 × 4096) |
| Exécution de code | aucune : une action est un nom ; le jeu l'associe à du code Rust compilé ou l'ignore |
| Bouton « piège » (action sensible déclenchée par une interface modifiée) | l'action n'est qu'une intention ; le jeu ne doit exposer que des actions d'interface, et le serveur valide tout effet |
| Explosion du nombre d'éléments, arbre incohérent | ≤ 5 000 éléments ; parent absent, cycle de parents, doublon d'id refusés |
| Nombres invalides (NaN, ∞, tailles absurdes) | refusés ; bornes : positions ±100 000 px, tailles 0…100 000 px, police 4…512 px, couleurs [0, 1] |
| Textes piégés (contrôles, très longs) | noms ≤ 80 caractères sans contrôle ; textes ≤ 2 000 caractères, seuls `\n` et `\t` permis |
| Saisie du joueur (longueur, caractères) | `max_caracteres` borné à 1 000, filtre `chiffres` / `alphanumerique` appliqué à la frappe ; la valeur reste une donnée non fiable pour le jeu (le serveur revalide un pseudo, un message…) |
| Listes géantes (options, onglets) | ≤ 64 libellés, chacun un nom valide ; `choisi` hors bornes refusé |
| Écriture partielle | validation **avant** écriture, fichier temporaire + renommage atomique |
| Écrasement involontaire | créer / renommer / dupliquer refusent une cible existante ; supprimer = corbeille |

## 6. Isolation

- **Entre projets** : l'éditeur et le jeu n'ouvrent qu'un dossier projet ; tout nom est relatif à celui-ci.
- **Entre interfaces** : une interface ne référence jamais une autre ; le copier / coller duplique avec de nouveaux
  identifiants.
- **Éditeur / jeu** : `mcf_ui` ne dépend pas de l'éditeur. L'éditeur rend l'interface dans une texture à la
  résolution de référence (caméra dédiée, `UiTargetCamera`) : elle ne se mélange ni à egui ni à la vue 3D.
- **Clients tiers** : sans objet (pas de serveur pour les interfaces).

## 7. Critères de fin v1

- Aller-retour disque identique octet pour octet ; fichiers et PNG piégés refusés (tests).
- Dans l'éditeur : créer une interface, poser un panneau, un texte, un bouton, une image, une barre, les déplacer
  et redimensionner à la souris, enregistrer, rouvrir à l'identique ; annuler / refaire ; aperçu où le bouton
  change de couleur au survol et signale son action.
- Contrôles : dans l'aperçu, cocher une case, choisir dans une liste, changer d'onglet, glisser un curseur, faire
  défiler une liste, saisir un texte et valider par Entrée ; chaque geste écrit un `ValeurUi` dans le journal.
- `cargo fmt`, `cargo clippy -D warnings` propres sur nos crates.
