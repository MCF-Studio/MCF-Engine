# Remontées moteur — ce que le premier jeu (paintball) a fait apparaître

Liste de travail : chaque point dit **ce qui se passe**, **où**, **pourquoi c'est un problème** et **la piste de
correction**. On coche ✅ quand c'est corrigé (avec le commit). Ouverte le 2026-12-01 à la fusion des PR #35 / #36,
d'après la session paintball (`I:/Aa_MCF_Studio/MCF-PaintBall`, dépôt privé `MCF-Studio/MCF-PaintBall`).

Priorité : **P1** bloque ou fait perdre du travail ; **P2** gêne à chaque jeu ; **P3** confort.

Retour cartographie du 2026-12-03 : [Kavala — pilotage distant, décor, lancement et contrôles de rendu](retour-cartographie-kavala-2026-12-03.md).
Observations et suggestions pour l’agent moteur ; le correctif routier a ensuite été explicitement autorisé.
Coordination avec Claude : [passation cartographie](passation-claude-cartographie-2026-12-03.md).

## 1. Dépôt et outillage

| # | Prio | Constat | Piste |
|---|---|---|---|
| 1.1 | P1 | `gh pr list` / `gh pr merge` sans `--repo` visent **le dépôt amont de Bevy** (le fork a `bevyengine/bevy` pour parent) : la liste affichée était celle des PR de Bevy. Une fusion « de toutes les PR » aurait pu partir chez Bevy. | Corrigé sur ce PC : `gh repo set-default MCF-Studio/MCF-Engine`. À faire **sur chaque clone** (Joaquine aussi) : l'ajouter à `mcf/README.md`, section « Début ». |
| 1.2 | P2 | `cargo fmt` (racine et `mcf/`) échoue : le workspace de Bevy inclut `tools/*`, et le dossier local non suivi `tools/editor_scripts/` n'a pas de `Cargo.toml`. | Ranger ces scripts ailleurs (ex. `mcf/outils/`), ou leur donner un `Cargo.toml`. La CI n'est pas touchée (clone propre). |
| 1.3 | P3 | Beaucoup de fichiers non suivis à la racine (`mcf/cartes*`, sauvegardes du 2026-11-26, `relief/`, `relief.png`, `mcf/test/`). Risque de perte, et ils polluent `git status`. | Décider pour chacun : versionner (cartes de référence), ignorer (sauvegardes), ou déplacer hors du dépôt. |

| 1.4 | P3 | `cargo build --workspace` échoue sous Windows quand l'éditeur ou le serveur MCP (`mcf_mcp`, lancé par Claude Code) tournent : leur `.exe` est verrouillé (« Accès refusé », os error 5). | Lancer le serveur MCP depuis une copie de l'exécutable (ex. `target/outils/`), pas depuis `target/debug`. |
| 1.5 | P2 | Le dossier de compilation `mcf/target` (partagé avec le jeu) atteint **180 Go** (dont 70 Go de cache incrémental, 94 Go de `deps` avec d'anciennes versions) : le 2026-12-01, disque G: plein (0,4 Go libre), compilation impossible. Cache incrémental supprimé → 65 Go libres. | Nettoyage régulier : `cargo sweep` (outil à vérifier : licence, `cargo deny` non concerné) ou supprimer `target/debug/incremental` chaque semaine ; profil dev avec `incremental = false` pour les crates de Bevy ; ou dossier de compilation sur I: (121 Go libres). |

## 2. Personnage et pipeline d'assets

| # | Prio | Constat | Piste |
|---|---|---|---|
| 2.1 | P1 | Le personnage existe en **trois copies** : générateur `MCF-Remember-this-life/assets/personnages/perso_civil_h/`, éditeur du moteur `mcf/crates/mcf_editor/assets/personnages/perso_civil_h.glb` (**non suivi par git**), jeu. `synchro_assets.py` (jeu) recopie **depuis le moteur** dès que les fichiers diffèrent : un moteur en retard écrase le personnage du jeu (clips accroupis et yeux perdus). Le 2026-12-01 les trois copies ont été alignées à la main. | Une seule source : versionner le GLB du moteur (Git LFS, ~22 Mo) et faire du moteur la référence, ou faire lire `synchro_assets.py` directement dans la sortie du générateur. Ajouter une empreinte (hash) dans le rapport pour détecter un retard. |
| 2.2 | P1 | Générateur `gen_perso_mpfb_v1.py` : le matériau des **yeux** était exporté opaque alors que la texture a une cornée transparente → **yeux tout blancs**. | Corrigé dans le générateur (`alpha=True` sur Eyes) — **modification non commitée dans MCF-Remember-this-life** : à relire et commiter. |
| 2.3 | P2 | Les matériaux « alpha » du générateur (yeux, cils, sourcils, cheveux) sortent en `alphaMode BLEND` alors que le code commente « glTF : alphaMode MASK » (Blender 5.2 + `DITHERED`). BLEND = tri par profondeur, artefacts possibles. Le jeu force `AlphaMode::Mask(0.5)` au chargement (`MCF-PaintBall/src/avatars.rs`, `MATERIAUX_DECOUPES`). | Exporter en MASK depuis le générateur (réglage d'export ou `blend_method`), puis retirer le contournement du jeu ; ou fournir ce réglage dans le moteur (chargeur d'avatar commun). |
| 2.4 | P2 | Clips accroupis ajoutés par Aroun (`idle_crouching`, `crouched_run`, `walk_crouching_*`) : le rapport les marque `boucle: false` (première et dernière image différentes) alors que le jeu les joue en boucle → petit saut à chaque tour possible. `crouched_run` a 1,96 m de déplacement retiré (jeu : vitesse du clip réglée sur la vitesse réelle). | Vérifier à l'œil ; si besoin, fondu de bouclage dans le générateur (comme pour les autres clips en boucle). |
| 2.5 | P3 | Le générateur MPFB ne tourne pas avec `--factory-startup` (l'extension MPFB n'est pas chargée). | Le dire dans `mcf/docs/personnage.md` (la commande documentée est déjà la bonne). |
| 2.6 | ✅ | L'éditeur ne connaissait pas les modèles de la bibliothèque **du jeu** (`assets/bibliotheque/paintball/` : village, bois, épaves, sécurité) : les cartes du jeu étaient retouchées par script. | Corrigé (branche `editeur/bibliotheque-jeu`) : l'éditeur de scènes lit `<projet>/../assets/bibliotheque.json` et met ses objets en tête (source d'assets `jeu://`, lecture seule). Côté jeu : `tools/generer_bibliotheque.py`. |

## 3. Fonctions qui manquent au moteur (le jeu les a faites lui-même)

| # | Prio | Constat | Piste |
|---|---|---|---|
| 3.1 | P1 | **Pas de recherche de chemin.** Les bots marchaient droit vers le drapeau et restaient plantés dans les murs (0 élimination en 4 min). Le jeu contourne par un point libre au hasard (`bots.rs`, `point_libre_proche`) : ça marche, mais sans garantie. | Crate `mcf_nav` : grille de navigation calculée depuis les collisions de la scène (`-col`, boîtes), A* + lissage ; plus tard navmesh. Utile au RP (PNJ). |
| 3.2 | P2 | **Pas de physique générique** : le jeu a ses collisions (boîtes orientées, capsules, sol plan). | Décider : avian3d (vérifier licence + `cargo deny`) ou collisions MCF communes (extraire celles du jeu). |
| 3.3 | P2 | **Pas de système de particules** : gouttes de peinture = petites sphères partagées. | Module de particules simple (instanciation GPU) dans le moteur. |
| 3.4 | P2 | **Animation : pas de couches / masques d'os.** Le jeu impose la pose des bras (tenir l'arme) en écrasant les rotations après l'animation (`tenir_marqueur`), et l'ancien accroupi ajoutait des rotations par-dessus la marche (jambes qui moulinaient). | Graphe d'animation Bevy avec `AnimationMask` (haut / bas du corps) dans un module d'avatar commun du moteur. |
| 3.5 | P1 | **MCF Network : jetons de connexion** absents (P1 de la spec). Le jeu a une clé netcode commune (`insecure_dev`) → interdit de distribuer le jeu. | **Fait (E-25, 2026-12-08)** : jetons émis côté serveur, spec `mcf/docs/reseau-jetons-connexion.md`. Reste au jeu : passerelle d'émission, serveur et bots aux jetons. |
| 3.6 | P3 | Pas de découverte LAN (les parties du réseau local n'apparaissent pas seules) ni d'instantané d'état pour un joueur qui arrive en cours de partie. | Découverte LAN dans `mcf_network` ; instantané segmenté borné (mécanisme générique, contenu fourni par le jeu). |

## 4. Dépendances (éditeur)

| # | Prio | Constat | Piste |
|---|---|---|---|
| 4.1 | ✅ | `cargo deny` rouge : police Ubuntu d'egui (licence hors liste) et `paste` plus maintenue (RUSTSEC-2024-0436). | Corrigé (`51e95d10b`) : polices de l'éditeur à nous (Mona Sans, Fira Mono, Noto Emoji, emoji-icon-font, licences à côté), `paste` remplacée par `mcf_paste`. Aucune exception ajoutée. |
| 4.2 | P3 | Icônes **⛰ 🪄 🪑** utilisées dans l'éditeur mais absentes de toutes les polices (déjà le cas avec celles d'egui) : carré vide à l'écran. | Remplacer ces trois icônes par des symboles présents, ou ajouter une police d'icônes. |
| 4.3 | P3 | egui 0.36 : `has_glyph` répond « absent » pour tout caractère servi par la police du glyphe de remplacement (TODO dans `epaint/src/text/font.rs`). Empêche de tester la couverture des icônes. | Signaler en amont (egui) ; en attendant, couverture vérifiée hors jeu (fontTools). |
| 4.4 | P3 | `mcf_paste` : à supprimer quand egui_dock ne dépendra plus de `paste`. | Surveiller les versions d'egui_dock. |

## 5. Pièges de rendu, de fenêtre et d'interface (session du 2026-12-02)

Trouvés en corrigeant le paintball ; génériques, donc à connaître avant le RP. Plusieurs ne font **aucun bruit** :
ni erreur ni avertissement, seulement un résultat faux à l'écran.

| # | Prio | Constat | Piste |
|---|---|---|---|
| 5.1 | P1 | **Interface sur la mauvaise caméra.** Sans `IsDefaultUiCamera`, Bevy affiche l'UI dans la caméra de **plus haut rang** qui vise la fenêtre, même désactivée. Une caméra ajoutée pour un aperçu (rang 10) a emporté le menu du jeu : plus de menu en la désactivant. | Toute appli à plusieurs caméras marque sa caméra d'interface `IsDefaultUiCamera`. À mettre dans le futur module d'appli commun du moteur. |
| 5.2 | P1 | **Fil principal pour winit.** `WINIT_WINDOWS` est propre au fil principal ; un système ordinaire tourne sur un fil de travail, y trouve une table vide et ne voit jamais la fenêtre (icône jamais posée : petit carré blanc, sans message). | Tout système qui touche `WINIT_WINDOWS` prend `NonSendMarker`. Mieux : un `IconePlugin` commun dans le moteur (le jeu et l'éditeur en ont chacun un). |
| 5.3 | P1 | **Arme / bras vus à la 1re personne** placés dans le monde : ils entrent dans les murs, et la bouche du canon (départ des billes) passe **derrière** un mur collé → tir à travers. | Le jeu réduit les bras et l'arme à 25 % et les rapproche d'autant (image identique, tout tient dans le rayon du joueur), `near` à 0,01. Une seconde caméra « modèle de vue » est l'autre voie (plus coûteuse : éclairage, HDR). À fournir dans le moteur pour le RP (outils tenus en main). |
| 5.4 | P2 | **`ForwardDecal` peint ce qui est devant** : la décalcomanie est dessinée sans test de profondeur et peint toute surface à moins de `1 / inv_depth_fade_factor` du plan, le long de la normale. Un bras près d'un mur peint ramassait la peinture. | Garder `depth_fade_factor` petit (le jeu : 0,06 m) et les objets vus hors de cette portée. À rappeler dans la doc des décalcomanies du moteur (tags, saleté, impacts du RP). |
| 5.5 | P2 | **Superposer une vue 3D à l'interface** (aperçu d'objet, inventaire, atelier) : l'UI est dessinée par-dessus la 3D de sa caméra. Solution qui marche : caméra à part, rang plus haut, `CameraOutputMode::Write` avec `BlendState::ALPHA_BLENDING`, fond `Color::NONE`, une `RenderLayers` dédiée **propagée aux enfants des scènes** (`HierarchyPropagatePlugin::<RenderLayers>` + `Propagate`), ses propres lumières. | En faire un composant « aperçu 3D » du moteur (inventaire, création de personnage du RP). Attention : `regler_soleil`-like (tout `Added<DirectionalLight>`) prend ces lumières pour un soleil ; filtrer. |
| 5.6 | P2 | **Souris capturée / libérée par plusieurs systèmes** (entrée en jeu, pause, salon, bouton) : états contradictoires, souris perdue dans un menu. | Un seul système décide chaque image à partir de l'état (menu, pause, salon, focus). À reprendre tel quel dans le RP (beaucoup de menus). |
| 5.7 | P3 | CI : `clippy::unwrap_used` est en `-D warnings` **aussi dans les tests** (`#[cfg(test)]`) ; la PR #39 a échoué pour 8 `unwrap()` de tests. | Dans les tests : `expect("…")`, comme le reste du dépôt. |
| 5.8 | P1 | **Matériau modifié à chaque image = plus dessiné.** Changer un champ d'un `StandardMaterial` chaque image (ici `uv_transform` pour faire défiler de l'écume) le fait re-préparer en permanence : l'objet n'apparaît plus du tout, sans message (trouvé sur les chutes d'eau des navires, 2026-12-02). | Animer dans le maillage (UV, couleurs) s'il est refait de toute façon, ou dans un shader avec un uniform de temps ; ne modifier un matériau que sur un changement réel (comparer avant d'écrire, comme `embruns.rs`). |
