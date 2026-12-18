<p align="center"><img src="branding/logo_512.png" alt="Logo MCF Engine" width="256"></p>

# `mcf/` — le code de MCF Studio

Logo du moteur : `branding/` (`logo_source.png` original, `logo_512.png` pour les docs, `icone_256.png` incluse
dans l'éditeur comme icône de fenêtre).

Tout ce qui est propre à MCF Engine vit ici, dans un **workspace Cargo séparé** de celui de Bevy (racine du
dépôt). Ainsi, le `Cargo.toml` de Bevy reste intact (synchronisation amont sans conflit), et on a nos propres
profils de compilation et notre `Cargo.lock`. Bevy est une dépendance par chemin (`..`).

```
mcf/
├── crates/
│   ├── mcf_map      format .mcfmap : lecture, écriture atomique, validation stricte (sans Bevy)
│   ├── mcf_geo      noyau de géométrie de carte (tracés, profils de route, rubans) : seule source du Plan et de la 3D (sans Bevy)
│   ├── mcf_core     briques communes jeu / éditeur / serveur, passage .mcfmap ↔ Transform
│   ├── mcf_meteo    météo et eau (hors feuille de route, voir docs/meteo.md)
│   ├── mcf_bench    mesures : temps par image, 1 % low, parcours caméra rejouable, CSV
│   ├── mcf_big_map  générateur déterministe de la grosse carte du test A (calques .mcfmap par cellule)
│   ├── mcf_editor   éditeur de base : hiérarchie, inspecteur, plan 2D, scène 3D et calques `.mcfmap`
│   ├── mcf_scene    scènes du jeu `.mcfscene.json` : format validé, projet, prefabs, instanciation Bevy (`rendu`)
│   ├── mcf_ui       interfaces du jeu `.mcfui.json` : format validé, projet, images PNG contrôlées, rendu bevy_ui (`rendu`)
│   ├── mcf_godot    conversion partielle `.tscn` (Godot) → `.mcfscene.json`, en ligne de commande
│   ├── mcf_network  🧪 MCF Network (P0) : hôte joueur / invité / dédié, lightyear ; pas pour MCF RP (dédié exclusif), voir docs/adr/ADR-0002
│   ├── mcf_client   jeu (squelette)
│   └── mcf_server   serveur dédié headless (squelette)
├── jeu/scenes/      scènes du jeu (projet ouvert par `cargo editor -- --scenes`)
├── jeu/interfaces/  interfaces du jeu (menus, HUD) et leurs images (projet ouvert par `cargo editor -- --interfaces`)
├── bench/results/   résultats bruts des mesures (non versionnés)
├── bench/maps/      cartes générées par mcf_big_map (non versionnées, régénérables à l'identique)
├── lang/            🅿️ lecture du langage .mcf / .uimcf (garé)
└── docs/
    ├── rendu-lod-objets.md   comment Bevy gère objets / culling / LOD, budgets mid poly
    ├── bancs-essai.md        les deux tests qui décident de la migration
    └── meteo.md              portage de la météo et de l'eau (SkyForge), état des étapes
```

## Travailler

Toutes les commandes se lancent **depuis `mcf/`** (c'est là qu'est `.cargo/config.toml` : linker rapide, alias).

| Commande | Effet |
|---|---|
| `cargo editor` | Lance **MCF Engine** en mode dev (Bevy en bibliothèque dynamique : recompilation rapide) : une fenêtre, un onglet par module (**Carte**, **Scènes**, **Interfaces**) ; chaque module garde son état quand on change d'onglet et n'est chargé qu'à sa première ouverture |
| `cargo editor -- chemin\\vers\\calque.mcfmap` | Lance l'éditeur avec un calque validé, visible simultanément en carte orthographique 2D et scène 3D |
| `Ctrl+S` dans l'éditeur | Réécrit atomiquement le calque ouvert après validation stricte ; aucun fichier n'est écrit tant qu'une destination n'est pas définie |

Depuis la scène de démonstration, le bouton **Créer un calque local** prépare une carte en mémoire. Indiquez ensuite un chemin finissant par `.mcfmap`, cliquez **Utiliser ce chemin**, puis **Enregistrer le calque** : aucune écriture n'a lieu avant cette dernière action explicite.

Pour ouvrir une carte convertie sans relancer l'application, collez son chemin dans **Chargement de carte** puis cliquez **Ouvrir ce calque**. Le fichier est validé avant de remplacer la scène ; si le calque courant a des modifications non enregistrées, l'éditeur demande d'abord de les enregistrer ou de les annuler.

L'éditeur permet de sélectionner un objet dans la hiérarchie, le plan 2D ou la scène 3D, puis de modifier sa position, sa rotation et son échelle. Faites glisser un objet sélectionné dans le plan 2D ou la scène 3D pour le déplacer (avec magnétisme si activé) : un geste complet correspond à une seule annulation `Ctrl+Z`. Dans le plan 2D, un glisser dans le vide encadre les objets ; maintenez `Ctrl` pour étendre la sélection. `Ctrl+A` sélectionne tout et `Échap` vide la sélection ; l'inspecteur conserve le dernier objet choisi comme objet principal. Le catalogue visible reprend les références présentes dans le calque et peut en poser de nouvelles instances.

L'inspecteur permet aussi de **verrouiller** l'objet principal : il reste visible et sélectionnable, mais ses déplacements, transformations, duplications et suppressions sont désactivés jusqu'au déverrouillage.

Le bouton **Masquer/Afficher** retire temporairement l'objet de la scène 3D, du plan 2D et des sélections, sans supprimer sa donnée de carte.

Caméra 3D : `WASD` pour se déplacer, `Shift` pour accélérer et clic droit maintenu pour regarder autour. Plan 2D : flèches pour le panoramique, `Q`/`E` ou la molette au-dessus du plan pour le zoom. La conception de carte 2D ↔ 3D est spécifiée dans [`../docs/SPEC_CONCEPTION_CARTE_2D_3D.md`](../docs/SPEC_CONCEPTION_CARTE_2D_3D.md).

Les routes se tracent par points et courbes, avec les classes et largeurs de `mcf_geo`. Leur revêtement est
dessiné directement dans le matériau du terrain, en Plan comme en 3D, sans maillage superposé ni terrassement.
L'inspecteur propose **Revêtement peint** (classe ou matériau choisi) et **Marquages au sol** (rives continues,
séparations discontinues de 12 cm). Ces traits vectoriels gardent leur précision indépendamment de la grille de
peinture manuelle de 50 cm. Le pinceau peut retoucher le résultat. Les trottoirs et bordures se placent comme
objets. Les routes restent sélectionnables sur leur chaussée ; leur tracé s'enregistre et s'annule normalement.

Dans l'inspecteur, **🔒 Verrouiller la route** conserve le dessin mais retire les poignées et aides d'édition.
Le déplacement et la suppression sont refusés jusqu'au déverrouillage ; l'état est sauvegardé et annulable.
Les axes verrouillés inchangés sont réutilisés lors des autres modifications du réseau. Les nouveaux raccords
restent calculés pour permettre de tracer une rue qui rejoint une route verrouillée.

**Options d’affichage** règle la distance maximale de la 3D, la portée du terrain détaillé et celle du dessin
des routes / marquages. Le Plan reste complet. Les routes s'effacent progressivement avant leur limite, puis
leur dessin n'est plus évalué. **Enregistrer ces options** conserve les réglages locaux au prochain lancement.
Le banc `cargo run -p mcf_carte --example mesurer_routes_peintes` compare l'ancien index par rectangle et les
intersections réelles d'une diagonale de 32 km ; un dossier neuf facultatif génère une carte de 8 km avec 300
points de forme pour les contrôles visuels.

En 3D, les routes **Bitume** utilisent un enrobé fin sans fissures. Le grain suit les coordonnées du
monde et reste continu dans les virages et aux carrefours. Les cartes existantes en bénéficient dès
le chargement. Le bitume appliqué avec le pinceau **Sol** conserve sa texture et recouvre les routes
aux endroits retouchés.

Dans l’inspecteur d’une route, **+ Point final** et **− Point final** modifient le tracé (au minimum deux points), régénèrent les rubans 2D/3D, puis sont sauvegardés dans le `.mcfmap` lors de l’enregistrement explicite.
| `cargo editor -- --scenes [dossier]` | Ouvre le moteur sur l'onglet Scènes. Gestionnaire de scènes (projet `mcf/jeu` par défaut) : liste, hiérarchie (glisser pour reparenter), inspecteur, `➕ Ajouter` (modèles de la bibliothèque, lumières, caméra, apparition, zone, prefab), `Ctrl+S`, `Ctrl+Z` / `Ctrl+Y`, `Ctrl+D`, `Suppr`, `Ctrl+P` aperçu. Spec : `docs/SPEC_GESTIONNAIRE_SCENES.md` |
| `cargo editor -- --interfaces [dossier]` | Ouvre le moteur sur l'onglet Interfaces. Éditeur d'interfaces du jeu (projet `mcf/jeu` par défaut) : panneaux, textes, boutons, images, barres, saisies, cases, curseurs, listes de choix, onglets, listes défilantes ; canevas à la résolution de référence rendu par le vrai `bevy_ui`, glisser pour déplacer, poignées pour redimensionner, magnétisme (grille, bords et centre du parent et des voisins), ancres, hiérarchie, inspecteur, `Ctrl+C` / `Ctrl+V`, `Ctrl+Z` / `Ctrl+Y`, `Ctrl+S`, `Ctrl+P` aperçu interactif. Côté jeu : `mcf_ui::rendu` (`McfUiPlugin`, `instancier`, messages `ActionUi` et `ValeurUi`). Spec : `docs/SPEC_EDITEUR_INTERFACES.md` |
| `cargo run -p mcf_godot -- --godot <jeu Godot> [--dependances] [--ecraser] res://scenes/….tscn` | Convertit des scènes Godot dans `mcf/jeu/scenes/godot/` (partiel : rapport de ce qui n'est pas repris ; reconvertir donne le même fichier) |
| `cargo client` | Lance le jeu en mode dev |
| `cargo server` | Lance le serveur dédié (`MCF_TICK_RATE=60 cargo server` pour changer la fréquence) |
| `cargo bench-scene -- --objets 100000` | Scène de calibrage, mesure puis écrit `bench/results/` |
| `cargo big-map -- --palier stress` | Génère la grosse carte du test A dans `bench/maps/` (`depart` par défaut ; `--graine`, `--cellule`, `--sortie`) |
| `cargo test --workspace` | Tous les tests |
| `cargo editor-profil -- <dossier>` | Éditeur profilé en direct dans **Tracy** (voir « Profiler ») |
| `cargo editor-trace -- <dossier>` | Éditeur qui écrit une trace `trace-<horodatage>.json`, à ouvrir dans https://ui.perfetto.dev |

### Retrouver un élément dans Scènes ou Interfaces

Ouvrir un document, puis **Ctrl+F** dans l’éditeur. Les mots se combinent dans n’importe quel ordre,
sans tenir compte des majuscules ni des accents français. La recherche porte sur le document ouvert.

- **Scènes** — saisir `lumiere spot`, un nom de modèle, un prefab, un groupe d’apparition ou un comportement.
- **Interfaces** — saisir `bouton creer`, un nom d’action, un texte affiché, une image ou un titre d’onglet.

Les résultats sont en couleur et leurs parents restent affichés. **Entrée** et **Maj+Entrée** passent
au résultat suivant ou précédent. Dans le champ, **Échap** efface le filtre et retrouve les branches
repliées. Le bouton **cible** efface le filtre et ouvre uniquement le chemin de la sélection, y compris
après un clic dans le canevas ou la vue 3D. Ces actions ne modifient pas le document.

### Profiler

Chaque système (les nôtres et ceux de Bevy) et chaque étape du rendu sont mesurés image par image.

- **Tracy (en direct)** : `cargo editor-profil -- <dossier>`, puis ouvrir l'application Tracy et se connecter. La version
  de Tracy doit correspondre à `tracy-client` (0.19.0 aujourd'hui : `cargo tree -p mcf_editor --features profil -i
  tracy-client`) d'après le tableau de https://github.com/nagisa/rust_tracy_client#version-support-table.
- **Trace dans un fichier** : `cargo editor-trace -- <dossier>`, quelques secondes sur la vue à étudier, fermer, puis
  glisser le fichier dans https://ui.perfetto.dev. Le format est bavard (≈ 1,8 Mo par image) : captures courtes.
  Les fichiers `mcf/trace-*.json` sont ignorés par git.
- Première compilation de chaque variante : Bevy est recompilé avec l'instrumentation (≈ 10 min sur le PC, `-j 6`).

Mesures de référence (2026-11-26, `ma_carte` 32 km, 23 466 bâtiments modélisés, mode dev) : ≈ 16 ms par image en vue
d'ensemble comme en ville ; chargement de la scène ≈ 10 s.
| `cargo clippy --workspace --all-targets -- -D warnings` | Lints (comme la CI) |
| `cargo fmt` | Mise en forme (sans `--all`, qui toucherait aussi Bevy) |

Prérequis : Rust ≥ 1.97.1 (MSVC sous Windows). Linux : `libasound2-dev libudev-dev libwayland-dev
libxkbcommon-dev`.

### Poser des murs et barrières en ligne

Dans la bibliothèque, choisir un objet de décor puis **📏 Tracer une ligne…**. Tirer un segment dans le Plan
ou la 3D (ou cliquer son début puis sa fin), examiner l'aperçu des boîtes, puis **Entrée** ou **Valider la ligne**.
Les objets sont alignés dans le sens du trait et jointifs selon la boîte englobante de leurs maillages de collision,
transformations et origine du modèle comprises. Sans maillage de collision, le panneau annonce le repli sur
l'encombrement visuel. L'axe le plus long est choisi automatiquement ; X/Z permettent de le corriger et **R**
inverse le côté du mur. Les éléments gardent leur taille : le reste en fin de trait est affiché et laissé libre.
Le choix **Jointifs** colle les boîtes ; **Espacés** permet de saisir l'espace libre entre deux boîtes en mètres
(de 0 à 1 000 m). L'aperçu et le nombre d'éléments se recalculent immédiatement.
Au plus 500 objets par ligne ; **Ctrl+Z** annule toute la ligne, **Échap** abandonne le trait puis quitte l'outil.

### Regrouper et verrouiller les routes

Dans **Réseau**, ouvrir **Tracer** ou **Éditer / sélectionner**. Sous **Tracés de route**, sélectionner
un tronçon déverrouillé puis choisir **Fusionner la chaîne sélectionnée** pour réunir les sections
des deux côtés. **Fusionner les tronçons compatibles** applique cette opération à toute la carte.
Les jonctions deviennent des points de forme modifiables. La fusion respecte les verrous, les carrefours,
les ronds-points, les priorités, le sens de circulation et les différences de nom ou de réglages.

Après les retouches, **Tout verrouiller** protège tous les tracés. **Tout déverrouiller** retire aussi
les verrous posés individuellement. **Ctrl+Z** annule chaque opération en une fois.

### Traverser une montagne

Dans **Souterrains**, choisir **Tunnel** et **Entrée et sortie**. Placer les deux extrémités au pied des
versants, sur les raccords de chaussée. Le sol relie leurs altitudes à pente constante. Le mode **Enterré**
garde le tracé sous terre. Sur une ancienne carte, le chargement reconnaît le profil automatique des grottes
à la précision du relief. Si le profil a été réglé à la main, utiliser **Sortie au dernier point** dans
l’inspecteur pour ramener ce point à la surface.

En conduite, **L** passe des phares éteints aux codes puis aux feux de route. **R** remet le véhicule sur
ses roues au niveau de la chaussée du tunnel.

### Enseignes et paysage

Sélectionner une supérette dans **Bâti / Ajuster** : l'inspecteur propose **Enseigne du commerce**, des modèles,
un texte et deux couleurs. **Appliquer l’enseigne** modifie cette instance ; le bouton de rétablissement rend
sa texture d'origine. Ces changements s'enregistrent avec la carte et s'annulent. Pour un futur bâtiment, sa fiche
de catalogue déclare les noms glTF des matériaux concernés dans `materiaux_enseigne` ; aucun chemin libre
n'est accepté. Sans déclaration, le modèle conserve son apparence d'origine.

L'inspecteur d'une rivière signale les passages sous un relief montant : le creusement est limité à la profondeur
du lit. Les cascades posées ont un panneau **Cascade · A / B** pour déplacer le haut et le pied le long du tracé,
ajuster leurs altitudes ou les caler sur le terrain. En promenade, les entrées de souterrains sont franchissables
sans recaler les pieds et la caméra sur le terrain situé au-dessus. La collision des parois reste celle de la v1,
sans obstacle latéral.

Sous la mer : sol sableux / rocheux, lumière filtrée, caustiques animées, brume et bloom modéré. Des herbiers et
poissons décoratifs apparaissent à proximité ; **Options d’affichage / Vie marine** permet de les désactiver.
Ils sont dérivés de la graine et du relief, sans ajout d'objets dans la carte.
Le banc `cargo run -p mcf_carte --example validation_editeur_paysage -- <dossier neuf>` prépare une carte de
contrôle avec deux enseignes, une colline traversée par une rivière, une cascade A/B, un tunnel et des fonds marins.

### Installation locale et bâtiments affichés en blocs

Le catalogue des bâtiments vérifie que chaque modèle reste sous la racine canonique de
`assets/batiments`. Pour partager les assets entre le dépôt et une installation Windows, créer une jonction
sur **tout le dossier `batiments`**, catalogue compris, comme pour `bibliotheque`. Des jonctions sur ses seuls
sous-dossiers font sortir les modèles de cette racine : ils sont refusés et remplacés par des blocs, même de près.
Une copie complète du dossier convient aussi. Relancer l'éditeur après correction : la disponibilité est lue au démarrage.

**Retirer un worktree qui porte une jonction** : d'abord supprimer la jonction (`rmdir` sur la jonction), ensuite
seulement `git worktree remove`. Sinon la suppression suit la jonction et vide la cible : la bibliothèque de
`G:\MCF-Engine` a été vidée ainsi le 18/12 (1 088 modèles restaurés). Le script `tools/retirer-worktree.ps1 -Chemin
<worktree> [-Force] [-Essai]` fait les deux étapes dans cet ordre, sans jamais entrer dans une jonction.

## Temps d’utilisation et temps de jeu

Dans la barre supérieure du moteur, **Temps d’utilisation** affiche le **Total d’utilisation** (éditeur
et jeu additionnés), les cumuls **Éditeur** et **Jeu**, ainsi que la durée de la session en cours.
Les cumuls survivent aux fermetures ; la session repart de zéro à chaque lancement.
Le client principal affiche aussi son temps de jeu.
Consultation sans ouvrir de fenêtre : `cargo editor -- --temps` ou
`cargo run -p mcf_client --bin mcf_client -- --temps`, depuis `mcf/`.

Le compteur commence avec cette fonctionnalité : il ne reconstitue pas les anciennes sessions.
Il mesure le temps pendant lequel l’application reste ouverte, arrière-plan compris, et non le temps
de saisie active. Les aperçus et promenades dans l’éditeur restent du temps **Éditeur** ; le client
et `scene_test` comptent comme **Jeu**. Serveur dédié, benchmarks et génération de vignettes exclus.
Chaque instance ouverte ajoute sa propre durée ; les sessions simultanées sont additionnées.

Les cumuls sont locaux au compte utilisateur, indépendants du projet :
`%LOCALAPPDATA%\MCF-Engine\utilisation.json` sous Windows,
`$XDG_DATA_HOME/MCF-Engine/utilisation.json` ou `~/.local/share/MCF-Engine/utilisation.json` sous Linux.
Sauvegarde toutes les 30 secondes sur un worker, file bornée, puis à la fermeture normale ; après
un arrêt brutal, la partie non sauvegardée peut être perdue. Précision à la seconde entière.
Un verrou interprocessus et un remplacement atomique évitent d’écraser les ajouts d’une autre instance.
Un fichier invalide est conservé et l’erreur signalée dans le menu. Les autres instances sont prises
en compte à la prochaine sauvegarde ; `--temps` lit le dernier état enregistré.

Côté Rust : `mcf_core::utilisation::TempsUtilisationPlugin(Usage::Editeur)` installe la ressource
`TempsUtilisation` (choisir `Usage::Jeu` dans le client) ; `session()`, `totaux()` et `erreur()`
permettent sa consultation.
Ce plugin est explicite et ne s’installe pas automatiquement avec `McfCorePlugin`.

## Mesurer les maillages du terrain sans fenêtre

Depuis `mcf/`, `./bench/terrain.ps1 -Carte <dossier>` construit le profil `bench-release` et effectue
trois passages en lecture seule. La feature de développement `mesures` ajoute la commande
`--mesurer-terrain <dossier>` à l’éditeur ; elle n’ouvre aucune fenêtre et ne compte pas comme une session.
Le comparateur conserve une référence du code antérieur, vérifie l’égalité des maillages Plan/3D,
puis mesure construction et recentrage avec et sans création du Plan. Centre, bords, routes et grottes
de la carte fournissent les tuiles d’essai ; les trois variantes passent dans un ordre alterné.

CSV, empreintes et configuration sont conservés dans `bench/results/terrain-<date>/` (non versionné).
Le script rejette une campagne dont le terrain ou les fichiers principaux ont changé entre les passages.
Les médianes de ce calcul CPU ne mesurent ni le FPS, ni les transferts GPU, ni l’activation ECS.
La référence et le comparateur sont absents des builds ordinaires.

## Profils de compilation

- `dev` : notre code en `opt-level = 1`, Bevy et les dépendances en `3` (compilation rapide, jeu fluide).
- `release` : LTO « thin », 1 unité de compilation.
- `bench-release` : comme `release`, avec les numéros de ligne pour profiler. **Toutes les mesures se font dans ce
  profil**, jamais en `dev`.
