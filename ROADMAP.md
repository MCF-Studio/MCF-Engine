# MCF Engine — feuille de route

> Moteur de MCF Studio, construit sur **Bevy 0.20.1** (MIT / Apache-2.0), pour **un seul projet** : le jeu
> RP 3D de MCF Studio (île, ville, multijoueur sur serveur dédié), visé en **mid poly** et **le plus optimisé
> possible**.
> Une phase n'est terminée que lorsque son **critère de fin** est vérifié (test automatique ou démonstration
> enregistrée). Les cases ✅ ne sont cochées qu'avec la preuve associée.

## Essais moteur du 17 décembre 2026

Sur `codex/correctifs-moteur-1712`, les six commits de Renfort sont compilés. Le repère à 3 m passe de 0,28621 à
0,00000 px de saut moyen sur 60 paires de captures. Le recentrage dynamique reste à faire.
[Mesures, correctifs Bevy, tests et limites des sept chantiers](mcf/docs/correctifs-2026-12-17.md).

Le 18 décembre, mesure de la [courbe du soir sur GPU](mcf/docs/correctifs-2026-12-17.md#soir-du-jour-172)
et du [serveur UDP local](mcf/docs/mesures/2026-12-18-udp-windows.md). À 256 bots en foule dense sur
30 secondes, le tick tient 30 Hz. À 60 Hz, le p99 reste hors budget même avec des envois espacés.

[Cible de 80 à 100 joueurs](mcf/docs/mesures/2026-12-18-udp-windows.md#cible-de-80-à-100-joueurs).
Sur quatre cœurs à 30 Hz, le banc réduit à 100 bots tient le budget sur 901 ticks en `f32`.
Le serveur du jeu reste à mesurer sur Linux. Le [relevé de mémoire](mcf/docs/correctifs-2026-12-17.md#mémoire)
sépare désormais la mémoire engagée des pages résidentes.

## Cap (décisions d'Aroun, 2026-11-18)

- **Objectif final : migrer le jeu RP** de Godot vers MCF Engine. **Sans précipitation** : on travaille le moteur
  d'abord, la transition vient ensuite.
- **Ce sont les tests qui décident.** Les deux points qui feront basculer ou non : **la gestion d'une grosse
  carte** et **le réseau**. On les mesure donc **tôt** (phase 2), avant d'investir lourdement dans le reste.
- Il faut une **vraie interface** : gestion des scènes, des scripts, des animations, et l'éditeur de carte.

| Phase | Objectif | État |
|---|---|---|
| 0 | Fondations : fork, dépôt, règles, synchro amont | ✅ fork 0.20.1, dépôt privé, CI amont retirée |
| 1 | Squelette MCF, CI légère, builds rapides, outils de mesure | ✅ fenêtre, CI verte (Windows compris), recompilation ≈ 1,8 s |
| 2 | **🎯 Bancs d'essai décisifs : grosse carte + réseau** (comparés à Godot) | 🟡 générateur de la grosse carte |
| — | **Décision : on continue vers la migration, on réoriente, ou on arrête** | ⬜ |
| 3 | **Éditeur MCF** : scènes, scripts, animations, carte | ⬜ |
| 4 | Terrain, sol, routes, végétation | ⬜ |
| 5 | Monde ouvert de production : streaming, LOD, HLOD, occlusion | ⬜ |
| 6 | Réseau de production et serveur dédié | ⬜ |
| 7 | Briques RP (personnages, véhicules, intérieurs, voix) | ⬜ |
| 8 | 🧪 La petite folie : lecture du langage `.mcf` / `.uimcf` | 🟡 prototype fusionné (PR #2) : `mcf_lang_bridge` affiche un `.uimcf` (clic, saisie, survol) ; licence D67 tranchée ; pas branché au jeu (voir `mcf/lang/`) |
| 9 | Production : pipeline d'assets, packaging, launcher | ⬜ |
| 10 | **Transition du jeu** Godot → MCF Engine | ⬜ |

**Édition des routes (2026-12-14)** — Verrouillage global et fusion à la demande sur une chaîne ou
sur la carte. Tests dans `mcf_carte` pour les courbes, les sens uniques, les carrefours, les réglages,
l’annulation, le rétablissement et la sauvegarde. Commandes dans [le guide de l’éditeur](mcf/README.md).

**Tunnels routiers (2026-12-14)** — Portails ouverts, terrain découpé selon la voûte, collisions,
suivi caméra, béton et chaussée en asphalte. Les phares utilisent les optiques du modèle si les points
d’attache manquent. Contrôle hors écran sur une colline d’essai avec l’Aurex, comparaison à position
identique feux éteints et feux de route. Tests de traversée dans les deux sens, de conservation du terrain
sur la montagne et de relecture des profils. Procédure dans [le guide de l’éditeur](mcf/README.md).

Documents de référence :
- **Banque centrale de Tolosa (2026-12-06, Codex, intégrée par Engine)** : bâtiment original 64 × 44 m, quatre
  niveaux à −12 / −6 / 0 / +7 m, trois escaliers en U, collisions séparées, 83 658 triangles visuels. Fiche au
  catalogue des bâtiments. Binaires hors git (`I:/game_dev/assets/batiments/banque_centrale_tolosa/`).
  **Non mesuré** : coût en jeu (≈ 2 700 nœuds visuels, 796 collisions, 40 lumières), promenade, pose dans le
  terrain, LOD. Détail : [`mcf/creation_assets/banque_centrale/README.md`](mcf/creation_assets/banque_centrale/README.md).
- **Ambiance (décision d'Aroun, 2026-12-05)** : lumière, particules, feu et ville de nuit sont de premier rang
  (« l'ambiance va compter énormément »). Spec, scènes de recette et étapes : [`mcf/docs/ambiance.md`](mcf/docs/ambiance.md).
- **Cycle jour / nuit + brume (2026-12-12)** : lots 3a à 3d et brume volumétrique ≤ 1,5 ms GPU (2 `[bevy-patch]`)
  fusionnés (#193 à #199, main dfc93192c). En revue : #200 (2 `[bevy-patch]` : viewport de la brume, lumières
  volumétriques d'abord), #201 (lot 3e, `QualiteAmbiance { Haut, Bas }`), #202 (densité de la brume de
  l'éditeur, défaut 0,4). Spec du jeu : [`mcf/docs/cycle-jour-nuit-jeu.md`](mcf/docs/cycle-jour-nuit-jeu.md).
  **Non mesuré** : coût GPU des 2 patchs de #200 seuls, rendu à la densité 0,4 sur la vraie carte.
- **Marche à bord (2026-12-04)** : depuis la navigation, P place le personnage sur le château arrière du
  voilier ; marche / course animées dans le repère du navire, entraînement par ses mouvements, escaliers,
  obstacles et maintien au bord. P / Échap reprend le poste. Index géométrique construit une fois ;
  outils de carte neutralisés à bord. Tests de pont / escalier, 36 tests navire et 92 tests éditeur réussis,
  clippy propre ; contrôle visuel du personnage sur le pont arrière en mer agitée.
- **Ambiance du bateau (2026-12-04)** : mixage abaissé, clapot discontinu et petites gouttes espacées,
  impacts distincts, vent et craquements atténués. Régression audio : fond discret à l'arrêt, impact audible,
  toile serrée silencieuse ; 7 tests `mcf_core` réussis. Son de la voiture conservé.
- **Passage des vagues (2026-12-04)** : suppression du couplage parasite entre freinage vertical et déplacement
  horizontal, amortissement du rebond dans les crêtes ; 33 tests navire réussis. Cas de régression et limites :
  [`mcf/docs/correctif-navigation-vagues-2026-12-04.md`](mcf/docs/correctif-navigation-vagues-2026-12-04.md).
- **Navigation, effets d'eau et audio (2026-12-04)** : manette pour les voiliers, sillage intégré à l'océan,
  gerbes d'étrave, gouttes et sons du véhicule piloté. Bruit de toile nul à voiles serrées ; fond marin réservé
  explicitement au sol. 141 tests réussis, clippy sans avertissement ; essais graphiques des deux navires et
  du post-traitement des gouttes. Essai sur une manette physique encore à faire. Détails et limites :
  [`mcf/docs/navire.md`](mcf/docs/navire.md), [`mcf/docs/vehicule.md`](mcf/docs/vehicule.md).
- [`mcf/docs/audit-optimisation-2026-12-04.md`](mcf/docs/audit-optimisation-2026-12-04.md) : audit initial
  de la nouvelle architecture grands mondes ; lot 0 partiel, mesures représentatives encore à réaliser.
- **Mesure CPU du terrain (2026-12-04)** : comparateur `bench/terrain.ps1` et feature éditeur
  `mesures`, sans fenêtre ni écriture de carte. Référence figée, égalité complète des maillages contrôlée,
  essais alternés sur le terrain réel. Candidat : ne pas fabriquer le Plan pour les tuiles fines exclusivement
  3D : **28 à 31 % de temps CPU en moins**, trois passages sur douze tuiles réelles, maillages identiques.
  Chemin activé ; 85 tests éditeur et clippy réussis. Ce n’est pas un gain de FPS mesuré ni une validation A/B.
  Protocole, bruts et limites : [`mcf/docs/optimisation-terrain-2026-12-04.md`](mcf/docs/optimisation-terrain-2026-12-04.md).
- [`mcf/docs/rendu-lod-objets.md`](mcf/docs/rendu-lod-objets.md) : comment Bevy gère objets, culling, LOD,
  scènes ; budgets mid poly.
- [`mcf/docs/bancs-essai.md`](mcf/docs/bancs-essai.md) : protocole et seuils des deux tests décisifs.

---

## Principes

1. **On ne réécrit pas Bevy, on l'étend.** Notre code vit dans `mcf/`. On ne modifie `crates/bevy_*` que pour une
   optimisation **mesurée**, en commit isolé préfixé `[bevy-patch]`, si possible proposée en amont. Objectif :
   suivre les versions de Bevy en quelques heures, pas en semaines.
2. **Une seule vérité pour les coordonnées.** Bevy et Godot ont le même repère (Y vers le haut, main droite,
   avant = −Z, mètres) : aucune conversion entre l'éditeur, le jeu actuel et le futur jeu.
3. **Les fichiers de carte sont des données, jamais du code** (voir « Menaces »).
4. **Mesurer avant d'optimiser.** Toute optimisation part d'un scénario reproductible (`mcf/bench/`) et se
   termine par le chiffre avant / après.
5. **Mid poly bien fait > high poly mal géré.** Budgets par catégorie, LOD systématiques, maillages et matériaux
   partagés (c'est ce qui permet à Bevy de regrouper les objets automatiquement).

---

## Phase 0 — Fondations ✅

- Dépôt privé `MCF-Studio/MCF-Engine`, branche `main` partie du tag `v0.20.1`, remote `upstream` =
  `bevyengine/bevy` (historique complet pour les fusions).
- CI de Bevy retirée (`.github/workflows`, `dependabot.yml`, `FUNDING.yml`) : énorme, et payante en dépôt privé.
- Présentation : `.github/README.md` (le `README.md` de Bevy reste intact). Règles IA : `CLAUDE.md` / `AGENTS.md`.

**Mise à jour vers une nouvelle version de Bevy** (à scripter en phase 1) :

```sh
git fetch upstream --tags
git switch -c sync/bevy-0.21 main
git merge v0.21.0
# conflits « modify/delete » sur la CI amont : on garde notre suppression
git rm -r --cached .github/workflows .github/dependabot.yml .github/FUNDING.yml 2>/dev/null
cargo check --workspace && cargo test -p mcf_*   # puis PR vers main
```

---

## Phase 1 — Squelette MCF ✅

| Livrable | Détail |
|---|---|
| `mcf/crates/mcf_core` | Plugins communs jeu + éditeur + serveur (catalogue, calques, identifiants stables) |
| `mcf/crates/mcf_map` | Format `.mcfmap` (lecture, écriture, **validation stricte**), sans dépendance au rendu |
| `mcf/crates/mcf_bench` | Diagnostics (temps CPU/GPU par image, 1 % low, mémoire, appels de dessin), export CSV, parcours caméra rejouable |
| `mcf/crates/mcf_editor`, `mcf_server`, `mcf_client` | Binaires (vides au départ) |
| CI `mcf-ci.yml` | `fmt`, `clippy -D warnings`, tests `mcf_*`, `cargo deny`, build Windows, **seulement** nos crates |
| Builds rapides | `opt-level` 1 pour nous / 3 pour les dépendances, `bevy/dynamic_linking`, linker `rust-lld`, essai Cranelift |

Critère de fin : `cargo run -p mcf_editor` ouvre une fenêtre, la CI est verte, une recompilation après
modification d'un fichier de `mcf_editor` prend **< 10 s** sur le PC d'Aroun (chiffre noté ici).

**État (2026-11-18)** :
- ✅ Workspace `mcf/`, crates `mcf_map` / `mcf_core` / `mcf_bench` / `mcf_editor` / `mcf_client` / `mcf_server`.
- ✅ `.mcfmap` porté de l'éditeur Godot à l'identique (mêmes champs, bornes, messages) ; 32 tests au total.
- ✅ CI verte (PR #1) : format, clippy `-D warnings`, tests Linux, `cargo deny`.
- ✅ Serveur headless : 59,1 ticks/s mesurés pour 60 visés (première fenêtre de 10 s, démarrage compris).
- ✅ Recompilation en mode dev (Bevy en bibliothèque dynamique) : **≈ 1,8 s** après modification du contenu de
  `mcf_editor/src/main.rs` (3 essais : 1,88 / 1,80 / 1,80 s, `-j 6`). Première recompilation après le build
  complet : 11,2 s. Build complet initial : 11 min 45 s, réussi après redémarrage du PC (17 Go de mémoire
  virtuelle libre, contre ~9 Go lors des deux échecs précédents).
- ✅ `cargo editor` ouvre la fenêtre « MCF Editor » (RTX 3060 Ti, Vulkan). Erreurs Vulkan sans conséquence au
  démarrage : couche Vulkan de TikTok LIVE Studio déclarée mais introuvable sur le disque.
- ✅ Scène de calibrage exécutée (`cargo bench-scene`, réglages par défaut, commit `56de9fb11`, 2026-11-18) :
  100 000 objets (20 modèles, 8 matériaux), 200 lampes sans ombre, zone de 2 km, soleil sans ombre, 1920×1080,
  sans vsync, 40 s de parcours après 5 s de chauffe. Ryzen 7 3700X, 16 Go, RTX 3060 Ti (pilote 610.88, Vulkan).
  | Mesure | Moyenne | p99 | Pic |
  |---|---|---|---|
  | Image (ms) | 5,59 (179 FPS) | 9,06 | 13,4 |
  | Rendu GPU (ms) | 3,83 | 7,54 | 8,27 |
  | Triangles | 21,9 M | 40,7 M | 41,0 M |
  | Mémoire du processus (Gio) | 0,68 | 0,69 | 0,69 |
  1 % low : 103,7 FPS ; 0 image au-delà de 33 ms. Build `bench-release` complet : 11 min 55 s (`-j 6`).
  Lecture honnête : ordre de grandeur seulement (formes simples, **aucun LOD**, d'où jusqu'à 41 M triangles).
  Le « rendu CPU » relevé (0,07 ms) ne couvre que l'encodage des passes de rendu, pas tout le monde de rendu :
  il ne faut pas le lire comme le coût CPU du rendu. CPU système jusqu'à 97 % pendant la mesure : d'autres
  programmes tournaient, à refaire machine au repos pour le test A. Appels de dessin non exposés par Bevy 0.20.1.
- ✅ PR #1 fusionnée dans `main` (`25ea93547`) ; CI de `main` verte, **Build Windows compris** (exécution
  44341704135). Critère de fin vérifié : phase 1 terminée le 2026-11-18.
- Constaté : erreur Windows 1455 (« fichier de pagination insuffisant ») avec 16 compilations en parallèle →
  infos de débogage de Bevy réduites dans le profil `dev`, et `-j 6` conseillé sur 16 Go.

---

## Phase 2 — 🎯 Bancs d'essai décisifs

Protocole complet, scènes, paliers et seuils : [`mcf/docs/bancs-essai.md`](mcf/docs/bancs-essai.md).

- **Test A — grosse carte** : île générée de 4 × 4 km (jusqu'à 8 × 8), 800 bâtiments, 80 000 objets,
  30 000 arbres, 2 000 lampes, 100 personnages animés ; parcours caméra rejoué ; même scène sous Godot 4.7.
  On y prototype déjà la **génération de LOD**, le **HLOD par cellule**, l'**occlusion culling** et un
  **streaming** simple, car ce sont eux qui feront la différence.
- **Test B — réseau** : serveur dédié headless + 32 → 256 bots, réseau dégradé simulé ; `lightyear` contre
  `bevy_replicon` + `renet` ; comparaison avec le réseau actuel du jeu Godot.

**2026-12-13 — Test A** : rues exportées en `roads` par cellule, manifeste v2. Les deux paliers ont été
générés en `bench-release`. Raccords vérifiés pour quatre tailles de cellule, 11 tests du générateur réussis.
Le chargement et la comparaison graphique restent à faire.

**État (2026-11-18)** : générateur déterministe de la grosse carte (`cargo big-map`) fait et testé, détail dans
`bancs-essai.md`. Suivant : terrain, chargeur Bevy des calques + modèles mid poly, parcours caméra du test A.
À fixer par Aroun : la machine de référence (et une config « joueur moyen » si disponible).

Critère de fin : les deux rapports sont écrits dans `bancs-essai.md` (bruts + conclusion), et Aroun prend la
**décision** : continuer, réorienter ou arrêter.

---

## Phase 3 — Éditeur MCF (la vraie interface)

**Marquages proches (2026-12-04)** : filtrage analytique calculé perpendiculairement à chaque bord de route,
au lieu de la plus grande dimension du pixel projeté au sol. Reproduction des rives floues et des pointes sur
les pointillés à angle rasant, puis comparaison avant/après à caméra et distances identiques : corrigé sur
la scène de contrôle. Plan également affiché et vérifié ; shaders validés sur GPU, build et clippy éditeur
`dev,remote` réussis. Coût GPU non mesuré, aucune promesse de gain FPS. Détail et protocole :
[`mcf/docs/correctif-marquages-proches-2026-12-04.md`](mcf/docs/correctif-marquages-proches-2026-12-04.md).

**Temps d’utilisation (2026-12-04)** : ressource `mcf_core::utilisation::TempsUtilisation`, cumuls locaux
séparés Éditeur / Jeu, session courante, menu commun du moteur et consultation `--temps` sans fenêtre.
Écritures périodiques sur worker borné, verrou interprocessus, remplacement atomique et sauvegarde à la fermeture
normale ; serveur et benchmarks exclus. Le client principal et `scene_test` comptent le temps de jeu ; les aperçus
restent du temps d’éditeur. Tests du noyau et clippy noyau/éditeur/client tous targets réussis, format vérifié.
Menu vérifié à l’écran dans un profil de test séparé ; fermeture normale puis `--temps` : 40 secondes
conservées, jeu à zéro. Exécutables de développement et autonome reconstruits ; installation locale mise à jour
(`G:\MCF-Engine-exe\mcf\crates\mcf_editor\MCF Engine.exe`), ancienne version conservée en sauvegarde.
Les sessions déjà ouvertes doivent être redémarrées après enregistrement du travail.
Libellés précisés ensuite : **Total d’utilisation**, **Éditeur (cumul)**, **Jeu (cumul)** et **Cette session**.
Reprise vérifiée à l’écran dans le profil isolé : total 4 min 46 s pour une session de 2 min 16 s.

**Pose en ligne (2026-12-04)** : bouton « Tracer une ligne… » dans la fiche des objets de décor ; segment
par glisser ou deux clics, aperçu des boîtes, validation explicite, une annulation pour toute la rangée.
Mesure des maillages de collision avec leurs transformations, repli visuel annoncé si absents ; axe automatique
ou X/Z, inversion du côté, objets jointifs ou espace libre réglable en mètres. Taille des modèles conservée,
reste en fin de trait annoncé, 500 objets au plus par rangée, format de décor existant. Tests : noyau et éditeur
verts, contrôles clippy ciblés sans avertissement ; essai visuel d'une clôture de ferme (4 m), quatre éléments
jointifs, annuler/refaire de la rangée vérifiés. Espacement saisi de 2 m vérifié à l'écran et sur les positions
de trois clôtures de 4 m (pas de 6 m). Exécutable installé mis à jour, ancienne version conservée ; redémarrage
nécessaire pour une session déjà ouverte. Détail : spec §6.6 et `mcf/README.md`.

**Installation Windows (2026-12-04)** : bâtiments remplacés par des blocs à courte distance dans
`G:\MCF-Engine-exe` : jonctions sur les sous-dossiers de `assets/batiments` refusées par le contrôle de confinement.
Installation corrigée avec une jonction sur le dossier complet, catalogue compris ; contrôle de sécurité conservé.
Reproduction puis vérification visuelle sur la supérette et la maison toulousaine surélevée dans une session séparée,
sans enregistrer la carte du jeu. Consigne d'installation ajoutée à `mcf/README.md`.

**Voirie (2026-12-03)** : correction des coupures de chaussée sur le relief par maillage adaptatif vertical
(tolérance 2 cm) et des carrefours par sections de coupe partagées ; repli borné pour les contours non simples.
122 tests du noyau réussis, contrôle clippy noyau/éditeur réussi. Mesures `bench-release` sur les 3 566 tronçons
de la carte de 32 km : géométrie 26,332 → 27,986 ms ; construction des rubans 12,399 → 59,554 ms ; 570 014 sommets
contre 3 271 550 en densification uniforme. Coût de construction, pas par image ; GPU/FPS non mesurés.
Résultats et limites : [`mcf/docs/correctif-voirie-2026-12-03.md`](mcf/docs/correctif-voirie-2026-12-03.md).

Bevy n'a **pas d'éditeur** (l'équipe Bevy en prépare un, pas prêt). On construit le nôtre, utilisable par des
personnes **sans connaissance technique** pour la carte, et assez complet pour les devs.

**Outillage IA** (demande d'Aroun, 2026-11-24) : un **MCP `mcf-engine`** qui donne accès au moteur en cours
d'exécution (état exact, capture d'une vue, caméra, commandes annulables de l'éditeur, mesures), en local avec un
jeton, feature `remote` absente des builds distribués ; et un **LSP** (rust-analyzer limité à `mcf/` tout de suite,
puis un `mcf_lsp` pour les fichiers de carte). Spec, permissions et menaces :
[`docs/SPEC_MCP_LSP_MOTEUR.md`](docs/SPEC_MCP_LSP_MOTEUR.md). **État (2026-11-25)** : étapes 2 et 3 faites
(`etat`, `capture`, `camera`, `lister`, `commande` annulable, testé et démontré sur l'éditeur réel) ; étape 1
configurée (plugin `mcf-rust-lsp`), à vérifier après redémarrage de Claude Code ; étape 4 à faire.

**État gestionnaire de scènes (2026-12-01)** : v1 livrée (spec, permissions, menaces :
[`docs/SPEC_GESTIONNAIRE_SCENES.md`](docs/SPEC_GESTIONNAIRE_SCENES.md)). Format `*.mcfscene.json` à schéma fermé
(JSON plutôt que RON réflexion : voir § 2 de la spec), crate `mcf_scene` partagée jeu / éditeur (`rendu` pour Bevy),
`cargo editor -- --scenes [projet]` (projet par défaut `mcf/jeu`) : liste des scènes, hiérarchie avec glisser-déposer,
inspecteur, modèles de la bibliothèque, prefabs, annuler / refaire, Ctrl+S, aperçu Ctrl+P. Convertisseur partiel
`cargo run -p mcf_godot -- --godot <jeu Godot> --dependances res://…tscn` : 419 scènes 3D du jeu → 478 converties
(avec prefabs), 0 échec, 692 `MeshInstance3D` et 196 modèles (véhicules, exclus de la bibliothèque) non repris.
Vu à l'écran : ouverture, rendu des modèles et du prefab converti, gizmos, sélection et inspecteur. Pas vu à l'écran :
glisser-déposer, aperçu, renommer / supprimer (testés hors écran seulement). Surcharges par instance : à faire.

**État éditeur d'interfaces (2026-12-01)** : v1 (spec, permissions, menaces :
[`docs/SPEC_EDITEUR_INTERFACES.md`](docs/SPEC_EDITEUR_INTERFACES.md)). Format `*.mcfui.json` à schéma fermé (panneau,
texte, bouton, image PNG du projet, barre), crate `mcf_ui` partagée jeu / éditeur (`rendu` : `bevy_ui`, police Mona Sans
embarquée, boutons → message `ActionUi`, `ValeurBarre`, `EchelleAuto`), `cargo editor -- --interfaces [projet]` (projet
par défaut `mcf/jeu`, exemples `hud` et `menus/principal`). Vu à l'écran : rendu fidèle dans le canevas (bevy_ui dans une
texture à la résolution de référence), ouverture, sélection, glisser, poignée de redimensionnement, annuler, ajout d'un
bouton rangé dans un panneau en colonne, aperçu plein écran (survol, clic → action reçue). Pas vu à l'écran (testé hors
écran ou pas encore) : Ctrl+S, création / renommage d'interface, import d'image, copier / coller, glisser-déposer de la
hiérarchie, magnétisme aux voisins. Polices personnalisées : plus tard (§ 1).
**Contrôles (2026-12-02)** : saisie, case, curseur, liste de choix, onglets, panneau défilant ; message `ValeurUi`
(exemple `menus/options`). Vu à l'écran dans l'aperçu : case, liste de choix, onglets, curseur avec pas, liste défilante
(molette, barre, survol), champ de saisie (clic → focus, frappe avec accents, Entrée → valeur reçue ; frappe envoyée par
messages Windows simulés, pas encore essayée au vrai clavier). Limites : une liste de choix ne se ferme pas par un clic à
côté ; pas de saisie masquée.

**Scènes et Interfaces (2026-12-13)** — Recherche commune dans la hiérarchie du document ouvert.
Ctrl+F filtre les noms, composants de scène et contenus des contrôles. Les parents restent visibles.
Entrée et Maj+Entrée parcourent les résultats. Le bouton cible retrouve la sélection dans l’arbre.
Le filtre et les branches repliées restent locaux à chaque onglet et sont réinitialisés au changement
de document. Aucun changement de format. Les 133 tests éditeur passent, dont la navigation au clavier
dans egui, le panneau de 196 px et le filtrage de 20 000 entités. Voir le [guide de navigation](mcf/README.md#retrouver-un-élément-dans-scènes-ou-interfaces).

**MCF Engine unifié (2026-12-02)** : `cargo editor` ouvre une seule fenêtre avec une barre d'onglets Carte / Scènes /
Interfaces (`mcf_editor/src/moteur.rs`). Un module n'est préparé qu'à sa première ouverture ; en changeant d'onglet,
ses systèmes s'arrêtent, ses entités sont masquées et ses caméras éteintes, puis rétablies à l'identique (document,
sélection, caméra, lumière ambiante). `--scenes` / `--interfaces` choisissent l'onglet de départ. Vu à l'écran : les
trois onglets, aller-retour Carte → Scènes → Interfaces → Carte sans perte ni fuite visuelle. Limites : la météo de la
Carte (plugins `mcf_meteo`) continue de tourner hors de son onglet ; style egui commun (polices des Scènes et
Interfaces +0,5 à 2 px). Le `.mcfmap` ouvre toujours l'ancien éditeur de calque, à part.

### Technique retenue

- Interface : **`bevy_egui` + `egui_dock`** (panneaux ancrables, onglets, mise en page sauvegardée), versions
  compatibles Bevy 0.20 et entre elles (egui 0.36, vérifié le 2026-11-18). Inspecteur générique inspiré de
  `bevy-inspector-egui` (réflexion de Bevy : tout composant enregistré est éditable sans code d'UI).
- L'éditeur fait tourner **le vrai moteur** dans la même fenêtre : ce qu'on voit est ce que le jeu affiche.
- L'interface **du jeu** n'utilise pas egui : `bevy_ui`, puis `.uimcf` (phase 8).

### Modules

| Module | Contenu |
|---|---|
| **Scènes** | Arborescence des entités, inspecteur de composants, **modèles d'objets** réutilisables (prefabs) avec surcharges, onglets multi-scènes, navigateur d'assets avec vignettes. Enregistrement au format réflexion de Bevy (RON) aujourd'hui, **`.bsn`** quand Bevy publiera le format de fichier |
| **Scripts** | Le gameplay est en Rust : chaque comportement est un composant enregistré, **ajouté et réglé depuis l'inspecteur**. Bouton « ouvrir dans VS Code ». Rechargement du code à chaud (feature `hotpatching` de Bevy, expérimentale : à valider). Plus tard, petits scripts `.mcf` pour les non-devs (phase 8) |
| **Animations** | Visionneuse de clips avec timeline (lecture, défilement image par image), éditeur de **graphe d'animation** (`AnimationGraph` de Bevy : mélanges, transitions), événements d'animation (pas, son), animations simples créées dans l'éditeur (portes, barrières, ascenseurs) |
| **Carte** | Façon Eden Editor, cahier des charges repris de `MCF-Map-Editor/EDITEUR_DE_CARTE.md`, format `.mcfmap` v1 conservé : caméra libre + carte 2D, catalogue avec vignettes et recherche, poser collé au sol, gizmo déplacer / tourner / échelle avec magnétisme, annuler / refaire illimité, calques, fiche de l'élément, sauvegarde auto, budget de performance affiché par calque |
| **Conception de carte 2D ↔ 3D** | Vue Plan dans l'éditeur (pas d'outil séparé, ADR-0001) : relief, réseau routier dessiné (7 classes), îlots et quartiers, bâti en blocs qui « pousse », exports plan stylisé / satellite / minimap. Noyau `mcf_geo` partagé, exactitude 2D = 3D testée. Spec et jalons J0–J8 : `docs/SPEC_CONCEPTION_CARTE_2D_3D.md`. Recoupe la phase 4 (terrain, routes) : les deux suivent cette spec |
| **Essayer** (Ctrl+P) | Jouer immédiatement la scène / la carte, puis revenir exactement à l'état d'édition (instantané du monde) |

**État conception 2D ↔ 3D (2026-11-23)** : `cargo editor` ouvre la vue Conception branchée sur `mcf_carte` (carte de
test par défaut, `cargo editor -- <dossier>` pour un projet ; un `.mcfmap` ouvre l'ancien éditeur de calque). Plan
orthographique + 3D sur les mêmes maillages, étapes Cadre / Relief (5 pinceaux) / Réseau (tracé, poignées, 7 classes) /
Quartiers (îlots, zones libres) / Bâti (lotir, déplacer, verrou, niveaux) / Export (aperçu, tuiles, minimap, graphe).
Lancé une fois sur le PC (scène reconstruite en 116 ms, mode dev) ; outils pas encore essayés un par un à la main, budgets
du §12 pas encore mesurés en `bench-release`.
2026-11-24 : vue 3D avec ciel physique (`Atmosphere`), soleil en lux réels et textures Poly Haven ; calques de référence
(J7, partie « calques image » : import PNG validé, calage par distance, déplacement, enregistrés). Compilés et testés,
**pas encore vus à l'écran**.
2026-11-24 : relevé assisté sur un calque calé (eau → relief creusé et niveau d'eau, taches → zones libres, routes →
tracés), chaque proposition validée ou rejetée à la main ; noyau `mcf_carte::releve` testé, essayé sur `map_1.png`
(détail dans `todo.md`). Corrigé : l'éditeur paniquait au démarrage (sonde du ciel de Bevy 0.20.1 sans vue 3D
active) ; il tourne maintenant, **interface toujours pas vue à l'écran**.
2026-11-26 : carte `ma_carte` (32 km) peuplée depuis la carte couleurs (`peupler_carte`) : massif à 1 289 m, lacs en
eau, 4 093 routes, 1 209 zones, 169 009 blocs ; scène reconstruite en **209 s** et image à **283 ms** en vue rapprochée
(mode dev) : le bâti en blocs à cette échelle demande chunks / LOD. Bibliothèque d'assets : 1 029 modèles du jeu (sauf
véhicules) copiés, catalogue `bibliotheque.json` en français (15 sections, 206 familles), fenêtre « Bibliothèque » (B) par
section et famille avec recherche sans accents et vignettes faites par le moteur (`cargo editor -- --vignettes`), vue à
l'écran. Pas encore posable sur la carte.
2026-11-26 (suite) : blocs retirés, **23 466 bâtiments de la bibliothèque** posés le long des rues (`peupler_carte …
bati`, catalogue des bâtiments modélisés porté à 23 fiches mesurées). Bâti en morceaux de 512 m + portée de 4,5 km,
modèles chargés par zone autour de la caméra (1,4 km, bloc au-delà en fondu), conflits indexés (`mcf_carte::grille`).
Cause des 170 ms par image trouvée : l'Inspecteur recomptait les carrefours (nœuds × tronçons) à chaque image. Mesuré
(mode dev) : **≈ 16 ms par image** en vue d'ensemble et en ville (283 ms avant), scène en ≈ 10 s (200 s avant).
Profileur ajouté : `cargo editor-profil` (Tracy) et `cargo editor-trace` (Perfetto).
Terrain fin : tuiles de 512 m à pleine résolution (4 m) autour de la caméra (1,5 km), terrain grossier (32 m) et
calque de référence drapé (250 m) seulement au-delà : routes posées dans le vrai terrain, pieds au sol en promenade.
Morceaux recentrés (le fondu GPU de `VisibilityRange` mesure depuis l'origine de l'objet). Routes lissées (Chaikin)
à l'extraction, 4 097 / 4 097 tracées. Promenade : collisions avec les empreintes des bâtiments (C pour couper),
essayé à l'écran (arrêt contre un mur, traversée physique coupée).
2026-11-26 (soir) : **retouche de route locale** : seuls les profils en long et les blocs de terrain de 128 m autour
de ce qui a bougé sont recalculés, résultat identique bit à bit au calcul complet (test). Mesuré (release, ma_carte,
nœud déplacé) : **8 263 ms → 57 ms** ; l'affichage ne refait plus que les morceaux de 512 m touchés (terrain, routes,
bâti, tuiles fines). Le temps d'affichage après retouche reste à mesurer à l'écran (le pont MCP transmet mal les
listes de points). Promenade : murs = coupe des maillages `-col` des modèles à 0,9 m (portes exclues), glissade le
long des murs et des coins. **Décor** : la bibliothèque se pose sur la carte (« ✋ Poser » ou double-clic ; un
bâtiment du catalogue se pose avec son empreinte, le reste en décor `decor/c_<x>_<z>.json`), sélection, glisser,
R, Suppr, inspecteur (position, cap, échelle, hauteur, verrou), annulable.
2026-12-03 (retours d'Aroun et de la cartographie) : **inclinaison du décor** (tangage / roulis ±90°, anneaux du
gizmo en 3D et inspecteur) ; **presse-papiers** Ctrl+C / X / V (collé sous la souris) / D (dupliqué à côté), une
annulation par collage ; **glisser-déposer** d'une vignette de la bibliothèque sur la carte (posé et sélectionné) ;
aide **⌨ Raccourcis (H)** ; **collisions du décor en promenade** (emprise des parties à hauteur du corps, 0,2 à
1,8 m ; les dalles restent franchissables) ; **MCP** : toute la bibliothèque (`lister` bibliotheque / fiches),
décor listé avec emprise `autour` + `rayon_m` et pagination `debut` (aussi les bâtiments), `poser_objet`,
`poser_objets` (lot de 500, tout validé avant d'écrire, une annulation), `transformer_objets`, `supprimer`.
**Peinture du sol** (étape Relief, branche `editeur/peinture-sol`) : 8 revêtements Poly Haven (bitume, gravier,
dalles, pavés, béton, terre battue, sable, pierre de quai) peints sur le terrain au **pinceau** (rayon, dureté,
débit, Ctrl+clic = pipette, gomme) ou par **zone** (contour cliqué, Entrée, fondu du bord) : drapés sur le relief
et les terrassements, visibles à toute distance, mouillés / enneigés par la météo selon leur porosité ; Plan en
aplats. Données `mcf_carte::peinture` (grille creuse à 0,5 m, blocs de 64 m, `peinture/p_X_Z.png` validés),
annulable, MCP `sol` / `sol_zone`. Suite (2026-12-03, branche `editeur/peinture-sol-2`) : **mélange par hauteur**
(à la jonction, les pavés entiers ressortent et le gravier remplit les joints ; relief réglé par revêtement),
**projection de côté** sur les pentes au-delà de ~42° (plus d'étirement sur les talus ; passage dessus / flanc choisi
par hauteur), **anti-répétition** (textures sans motif égalisées par `tools/textures_polyhaven.py`, relues tournées
par plaques ; sable remplacé par `dense_sand`, l'ancien dessinait une grille de 3 m), pinceau qui **ne découvre plus
le terrain** en repeignant un revêtement par-dessus un autre (bascule texel par texel, tirage déterministe), et
**surface lue par le jeu** : `Surface::adherence` / `adherence_mouillee` / `son`, `Peinture::adherence` (mêlée au
terrain selon la couverture). Coût mesuré (RTX 3070, écran plein de peinture) : 7,3 ms par image contre 7,1 ms sur
l'herbe (médianes). Reste : brancher `Peinture::adherence` dans le sol réel des véhicules (étape 2 de
`mcf_vehicule`) et les sons de pas.

**Voirie (2026-12-13)** — Enrobé fin sans fissures sur les chaussées en bitume, en coordonnées monde.
Le pinceau conserve son ancien bitume. Les bords communs de même surface sont soudés sur les coudes et
aux carrefours, trottoirs compris. Les limites de chaque triangle bornent le fondu des lignes blanches
avec une marge liée au pixel. Tests sur les coupes d’un coude, d’un angle droit et d’un T.
Contrôle GPU isolé sur RTX 3060 Ti, Vulkan, avec les triangles d’un T oblique et les fonctions du shader
`lire_routes` et `enrobe_fin` : couverture complète sur les échantillons de l’axe principal aux neuf
orientations testées, de 0 à 180°. Rendu complet sous la météo du jeu et coût GPU à vérifier.

**Routes peintes (2026-12-04)** : tracés et courbes conservés, chaussées / carrefours / lignes dessinés dans le
matériau du terrain, suppression des maillages routiers et du terrassement automatique. Revêtement par tronçon,
marquages activables, rives et séparations de 12 cm, retouches au pinceau par-dessus ; trottoirs et bordures en
objets. Index spatial par tuile, contours vectoriels indépendants des 50 cm du pinceau. Tests : relief identique
après tracé / déplacement / annulation, continuité courbes / carrefours, ancien réseau lu et options conservées
après scission. Les performances de ce dessin routier restent à mesurer sur une carte reconstruite ; les
mesures historiques de peinture ci-dessus ne constituent pas une mesure de cette évolution.

**Longues routes (2026-12-04)** : verrouillage sauvegardé / annulable (poignées et aides désactivées, axe conservé
en cache), options de portée 3D / terrain détaillé / dessin routier avec fondu et sauvegarde locale. L'index
rejette les tuiles et cellules que le triangle ne touche pas : sur une diagonale de 32 km, **187 tuiles contre
3969** par simple rectangle englobant (`mesurer_routes_peintes`). Les distances aux trois bords sont normalisées
une fois côté CPU au lieu de trois racines carrées / divisions par triangle et fragment. Ce comptage ne constitue
pas une mesure du gain de FPS sur la carte de production.

**Enseignes et paysage (2026-12-04)** : enseigne par instance de bâtiment (texte / couleurs / original),
extensible par les noms de matériaux déclarés dans le catalogue. Rivières : creusement limité au lit et alerte
de contre-pente ; cascades posées : réglages A/B en distance et altitude. Promenade : seuil des tunnels
franchissable sans collision avec le terrain au-dessus, sans téléporter sous terre un personnage sur le toit.
Fonds marins : sable / roche, lumière filtrée et caustiques, brume / bloom, herbiers et poissons décoratifs locaux
désactivables. Contrôles : aller-retour disque / annulation des enseignes, borne de creusement sur une colline,
cascade A/B et lecture historique, entrée de tunnel / maintien sur le toit, distribution marine reproductible.
Enseigne, rétablissement / annulation, déplacement A/B avec une seule annulation et ambiance marine vérifiés
à l'écran sur une carte dédiée (exécutable installé contrôlé) ; coût GPU
marin à mesurer. Validation automatisée : **318 tests réussis, 1 ignoré** (carte, éditeur et météo, rendu actif),
Clippy sur toutes leurs cibles sans avertissement. La collision latérale des souterrains reste une limite de
la v1 (`docs/SPEC_PAYSAGE.md`).

Critères de fin :
- une personne qui n'a jamais vu l'outil pose, déplace et enregistre 20 objets en moins de 10 minutes avec la
  seule aide intégrée (test fait avec un vrai contributeur) ;
- un dev crée un modèle d'objet « porte animée » (scène + comportement + animation) sans quitter l'éditeur,
  sauf pour écrire le code Rust du comportement.

---

## Phase 4 — Terrain, sol, routes, végétation

Bevy n'a **pas de terrain**.

- Heightmap en tuiles, LOD par **clipmap** (GPU), sculpture dans l'éditeur (monter, creuser, lisser, aplatir).
- Peinture du sol : splatmap (jusqu'à 16 matériaux Poly Haven), mélange par hauteur, triplanar sur les pentes.
- Collision dérivée de la heightmap : **le serveur charge la collision, pas les visuels**.
- Routes sur spline : tracé en quelques clics, revêtement peint sans déformer le terrain, carrefours, marquages.
- Végétation : herbe en instancing GPU avec densité peinte, arbres en instances + imposteurs.

Critère de fin : l'île actuelle (heightmap exportée de Terrain3D) rechargée à la même échelle, mêmes routes,
avec les performances validées en phase 2.

---

## Phase 5 — Monde ouvert de production

Industrialiser ce que la phase 2 a prototypé (détail dans `rendu-lod-objets.md`) :

- **LOD automatiques** à l'import (simplification `meshopt`, LOD faits main prioritaires), composant `McfLod`
  qui pose seul les `VisibilityRange` selon la catégorie du catalogue.
- **Imposteurs** pour bâtiments et arbres lointains ; **HLOD par cellule** généré à l'enregistrement de la carte.
- **Streaming par cellules** (ex. 128 m) : chargement asynchrone, priorité selon distance et direction, budget
  mémoire.
- **Occlusion culling** activé là où il est mesuré utile (ville, intérieurs) ; portails pour les intérieurs.
- Budgets affichés dans l'éditeur, alerte si un calque les dépasse.
- **`mcf_monde`** (`mcf/docs/mcf-monde.md`) : une seule construction carte → monde pour l'éditeur, le client et le
  serveur. Étape 1 faite le 2026-12-05 (sol, nature du sol, eau, blocs, identifiants stables, sol des véhicules ;
  la conduite de l'éditeur l'utilise). Étapes 2 à 5 : collisions, rendu par blocs, bâti et décor, serveur.

---

## Phase 6 — Réseau de production et serveur dédié

La bibliothèque est choisie par le test B.

- Serveur **autoritaire** et headless (`MinimalPlugins`, aucune dépendance GPU), Docker, config par variables
  d'environnement, de 1 à N instances sans changement de code.
- **Interest management** par cellules : un client ne reçoit que ce qui est proche (bande passante, anti-triche,
  discrétion RP).
- Prédiction pour le joueur et les véhicules, interpolation pour les autres.
- Authentification avec les comptes existants (rp.mcfstudio.fr) par jeton court signé, révocable côté serveur.
- Persistance (personnages, inventaires, biens) en **PostgreSQL**, migrations versionnées, backups testés.
- **Contrat d'exploitation et d'administration** (avec MCF Server Manager) : `mcf/docs/serveur-dedie.md`
  (PROPOSITION du 2026-12-02 : image Docker par digest, config par environnement, `/healthz`, journaux JSON,
  console HTTP locale à jeton personnel et rôles admin / moderation, audit en base, `mcf_server migrate`, codes de
  sortie 0 / 75 / 78). Points ouverts pour Aroun : § 12.

**MCF Network** (module générique, spec `docs/MCF_Network_Specification_v0.2.md`, 2026-12-01) : sessions hôte
joueur / invité / serveur dédié, lobbies, LAN, pour d'autres jeux (premier consommateur : Dead or Alive
Paintball). **MCF RP reste exclusivement sur serveur dédié** (§1.1) : le module n'est branché ni à `mcf_client`
ni à `mcf_server`, et la feature `listen_host` ne sera jamais compilée pour le jeu RP. État : **P0 fait** sur
la branche `reseau/p0` (crate `mcf/crates/mcf_network`, lightyear 0.31.0, 10 tests verts : hôte + invité, même
validation, pas de double simulation, dédié, protocole refusé, profil dédié exclusif, module désactivé par
défaut). ADR : `docs/adr/ADR-0002-reseau-backend-mcf-network.md` (proposée). Suivant : P1 (façade, sessions,
lobby, jetons de connexion).

---

## Phase 7 — Briques RP

- Personnages : skinning GPU, **LOD d'animation** (mise à jour moins fréquente au loin), vêtements en couches,
  morph targets du visage.
- **Couche « après l'animation »** (crate `mcf_anim`, 2026-12-17, demande de Game pour tenir les armes) : solveur
  IK à deux os analytique (`resoudre_deux_os`, pôle, poids, bout orienté ou non), composant `IkDeuxOs`, visée
  répartie sur la colonne `ViseeColonne`, sets `McfApresAnimSet::{AvantIk, Ik, ApresIk}` entre `AnimationSystems`
  et la propagation, masques depuis un os (`masque::masque_depuis_os`, `trouver_os`, `bit_masque`). Mesuré (profil
  dev) : écart main / cible 0,09 mm au pire, solveur 195 ns, système ECS ~570 ns par chaîne. Masque vérifié sur
  une hiérarchie nommée comme un glTF Mixamo (pas encore sur un vrai `.glb` chargé).
- **Tissu des vêtements** : solveur commun avec MCF Character Studio, crate `mcf-tissu` (dépôt **local**
  `G:\MCF-Tissu`, pas de distant pour l'instant, décision d'Aroun du 2026-11-24 ; prendre au moins le tag `v0.1.1`, durci contre les données `tissu.v1` piégées). Intégration :
  `mcf-tissu = { git = "file:///G:/MCF-Tissu", tag = "…", features = ["glam"] }` (glam 0.33, comme Bevy 0.20.1),
  plugin Bevy mince `mcf_tissu_bevy` qui appelle `AnimatedCloth::step` (le même pas que le précalcul du Studio),
  contrat `tissu.v1` validé par `ClothAssetV1::validate()` de la crate. Coût mesuré par le Studio : ~3 µs par
  particule et par pas sur un cœur (jupe de 1 566 particules ≈ 4,5 ms) → LOD obligatoire (simulation près de la
  caméra, skinning seul au loin, repli en morph targets), plafond de tissus simulés à l'écran, rien côté serveur.
  À trancher à l'intégration : une dépendance `file://` ne passe pas dans la CI GitHub du moteur (vendoring ou
  dépôt distant le moment venu).
  **Profil jeu v1, fixé par le moteur** (Aroun, 2026-11-24 : « que ça suive les mouvements, bon rendu, pas de
  réalisme ») et imposé au Studio, qui prévisualise et exporte dans ce profil pour un rendu identique : 30 pas/s
  fixes (jamais plus, rendu interpolé), 4 sous-pas, auto-collision désactivée, ≤ 600 particules par vêtement et
  ≤ 1 000 par personnage, rayons de liberté ≤ 0,10 m (≤ 0,20 m pour les pans libres), corps collisionneur
  simplifié ≤ 1 500 triangles, sol activé. En jeu : 6 personnages simulés au plus, à moins de 12 m de la caméra,
  skinning seul au-delà ; budget total 2 ms par image sur un thread de travail. Un vêtement hors profil est refusé
  au chargement. Si le coût mesuré dépasse le budget, on baisse le plafond de particules, pas la fréquence.
  **Profil jeu v2** (2026-11-24, après mesure du Studio : ~1,85 µs par particule et par pas, et non 0,7) : la plupart
  des vêtements ne sont **pas simulés** (skinning pur : casquette, haut, pantalon, chaussures) ; seuls les pans libres
  (jupe, robe, cape, manteau long) le sont, **un seul par personnage**, via un **maillage de simulation allégé
  ≤ 350 particules** qui pilote le maillage de rendu (lien calculé dans `mcf-tissu`, identique Studio / moteur).
  6 × 350 × 30 × 1,85 µs ≈ 1,95 ms par image. Attendu : `mcf-tissu` v0.3.0 (`GAME_PROFILE_V2`).
  **Disponible** (2026-11-24) : `mcf-tissu` v0.4.0 (minimum relevé ensuite à v0.6.0) (collisions après la flexion : la robe ne
  rentre plus dans le corps, résultats différents des 0.3.x ; ~1,3 µs par particule et par pas). Le proxy s'applique
  au rendu skinné par `render_offsets` (v0.3.1) : skinning au GPU, seuls les décalages sont transmis.
  **Capsules de repoussement** (feu vert d'Aroun, 2026-11-24) : contre les traversées restantes du rendu (ourlet /
  tibia ~31 mm, avant-bras / flancs ~35 mm), les sommets de rendu sont repoussés hors de capsules des membres
  (≤ 16, 8 visées), **dans le vertex shader** après skinning + décalages ; le CPU ne pose que les extrémités depuis
  les os. Fonction CPU de référence dans `mcf-tissu` (Studio, tests ; 45 ns par sommet avec 8 capsules sur un cœur,
  trop cher pour le jeu), test de concordance WGSL ↔ référence avec tolérance. Capsules dans un bloc versionné du
  contrat, validées strictement ; vêtement sans capsules valide ; correctif visuel seulement, appliqué aussi aux
  personnages seulement skinnés. Consigne d'Aroun : tout ce qui peut tourner sur la carte graphique y tourne, rendu
  semi-réaliste, 60 à 80 joueurs sur une carte.
  **Livré** : `mcf-tissu` v0.5.0 (contrat `tissu.capsules.v1`, bloc `skins[0].extras.mcfTissuCapsules` du `.glb`,
  0 à 16 capsules, spécification à porter en WGSL dans `docs/CAPSULES.md` du dépôt, jeu de référence à 1e-5 m ;
  2 × vec4 par capsule, 256 octets par personnage pour 8). Mesuré par le Studio sur la robe : traversées tibia
  31 → 5,3 mm, avant-bras 35 → 5,6 mm. Côté moteur : à porter en phase 7. Les capsules s'appliquent à tous les
  maillages du skin 0 (vêtements simulés ou skinnés), **sauf** les nœuds marqués `extras.mcfTissuRole == "body"`
  (le corps, que le Studio marque à l'export). Le Studio en écrit 11 (membres, mains, une capsule de torse
  horizontale) : nombre et ordre lus dans le bloc, jamais supposés. Robe sur la marche : pire traversée 25,6 → 5,2 mm.
  **Coutures** qui s'ouvraient (jusqu'à 2 cm) : corrigé dans `mcf-tissu` **v0.6.0, minimum à prendre** (refermées
  après les collisions : 0 ouverte). **Tache claire sur le devant des robes** : la cuisse avant traverse la robe
  (vérifié à l'écran par le Studio, poids d'os), pas la main ni les coutures ; le proxy (espacement 6,3 cm) laisse passer la
  cuisse entre ses particules. Corrigé par une **marge de collision du proxy** = espacement² / (8 × rayon de cuisse
  minimal), ≤ 15 mm, **seulement pour les vêtements dont le proxy est traversé** (robe : 8,2 mm ; proxy traversé
  5 393 → 0, tache disparue à l'écran ; coût en jeu inchangé). Champ facultatif `proxy.collisionMarginM` du bloc
  tissu.v2, validé strictement (borne haute : rayon de membre minimal 4 cm). **Minimum à prendre : `mcf-tissu`
  v0.8.0** (2026-11-25). **Jupe traversée en course** : le corps fait 8 à 11 cm par pas en course. La parade est
  le « côté mémorisé » des particules libres, en profil v2, activé seulement au-dessus de 1,5 m/s (5 cm par pas)
  et maintenu 0,5 s. Résultat sur la jupe : rendu 50 → 18 mm, idle et marche identiques au bit près, +34 % de coût
  pendant la course seulement. Écartées après mesure : cibles projetées hors du corps (aucun effet) et corps
  interpolé aux sous-pas (pire). Sous 5 mm seulement avec une règle de contenu, « genou à 80 % en course pour les
  tenues amples » : **décision d'Aroun en attente**. La décision d'Aroun « bras écartés » (2026-11-24) reste en réserve, sans besoin
  mesuré ; mesure prête (`min_arm_abduction_deg`).
  À trancher en phase 7 : les décalages du proxy déplacent les positions, pas les normales (normales du skinning →
  éclairage faux là où le tissu s'écarte) ; décalage de normale par sommet ou normales recalculées.
- **Véhicules terrestres** (demande d'Aroun 2026-12-02 : « la conduite il ne faut pas la louper », public d'Euro Truck
  Simulator pour les camions) : crate `mcf_vehicule`, une base commune voitures / camions + remorques / motos réglée
  par données (`<modele>.vehicule.json`, validé strictement). Dynamique propre comme `mcf_navire` (pas d'avian /
  rapier pour le véhicule : ressenti et déterminisme pour la réconciliation), physique sans rendu en FixedUpdate,
  rendu en feature. Ordre : 1 voiture complète (roues par lancer de sphère, suspensions, antiroulis, pneu à courbes
  de glissement, moteur à courbe de couple, embrayage, boîte AUTO ou MANUELLE au choix du joueur, différentiel,
  frein moteur) + démo jouable + banc et tests ; 2 sol (`hauteur`, maillages `-col`, collision reprise du jeu dans
  une crate `mcf_collision`) ; 3 poids lourd (essieux multiples, cabine suspendue, ralentisseur, semi-remorque
  articulée, attelage / dételage) ; 4 moto (inclinaison, chute) ; 5 chocs, monter / descendre, caméra, réseau.
  Convention d'asset : `Carrosserie`, `Cabine`, `ROUE_<essieu>_<G|D>`, sockets `SOCK_*`.
- **Décor dynamique et destructible** (demande d'Aroun 2026-12-05) : lampadaires, poubelles, bancs, cabines,
  abris bus ne bloquent pas un véhicule : l'objet vole ou casse, le véhicule ne s'arrête pas net. Classes `fixe` /
  `cassable` / `mobile`, fiche `<modele>.objet.json`, morceaux `MORCEAU_<n>`, réapparition hors vue, serveur qui
  fait autorité. Spec : `mcf/docs/objets-dynamiques.md`. Physique de corps rigides : `avian3d` à évaluer.
- **Personnage jouable** (remontée d'Aroun 2026-12-05 : sol traversé dans les bâtiments, portes traversées et
  impossibles à ouvrir ; demandes : monter / descendre d'un véhicule, vues 3e et 1re personne). La promenade de
  l'éditeur est un prototype 2D (terrain seul, murs coupés à hauteur de hanche, portes exclues). À faire :
  contrôleur capsule 3D (terrain + `*_Shell-col`), portes interactives (extras glTF), entrée / sortie de véhicule,
  caméras 3e / 1re personne. Spec : `mcf/docs/personnage-jouable.md`.
- **Intérieurs visitables** : portes animées, portails d'occlusion, lumières intérieures sans ombres par défaut.
- Cycle jour / nuit : atmosphère de Bevy, budget de lampes à ombre la nuit.
- Audio : `bevy_audio` est trop simple → `bevy_kira_audio` (compatible 0.20) ou équivalent (bus, réverbération,
  spatialisation) ; **chat vocal de proximité** (Opus, spatialisé), absent de Bevy, indispensable au RP.

---

## Phase 8 — 🧪 La petite folie : lire du `.mcf`

**Garé** tant que le compilateur (`MCF-Studio/MCF-MyLangage`) n'est pas abouti. Usage visé : les **interfaces du
jeu** en `.uimcf` (HUD, téléphone, inventaire, menus), puis de petits scripts `.mcf`. Conditions, intégration et
vigilance (dont la **licence GPL-3.0**) : [`mcf/lang/README.md`](mcf/lang/README.md).

---

## Phase 9 — Production

- Pipeline d'assets : traitement d'assets de Bevy → textures **KTX2/Basis**, LOD générés, fichiers `.meta`
  versionnés ; export Blender en glTF selon les règles du studio.
- Packaging Windows (serveur Linux), intégration au `mcf-launcher`, mises à jour différentielles.
- Rapports de crash (avec consentement), logs structurés côté serveur, métriques, alertes.

---

## Phase 10 — Transition du jeu

Préparée pendant les phases précédentes, lancée seulement quand le moteur est prêt :

- Import des cartes : les `.mcfmap` passent tels quels ; outil de conversion des scènes `.tscn` de l'île
  (positions identiques, même repère).
- Réimport des modèles (glTF depuis Blender) avec LOD, au budget mid poly.
- Portage du gameplay GDScript → Rust, système par système, en gardant le jeu Godot jouable jusqu'au bout.
- Bascule des serveurs quand la version MCF Engine fait au moins aussi bien sur les bancs d'essai.

---

## Hors feuille de route — Météo et eau (`mcf_meteo`)

Portage de SkyForge (C++ / DX12) en plugin Bevy, en petites PR. Ne passe pas devant la phase 2. Plan et état :
[`mcf/docs/meteo.md`](mcf/docs/meteo.md).

- ✅ Étape 1 : état météo, préréglages, transitions, tests.
- ✅ Étape 2 : champ de vent sur le CPU (couche limite, rafales, turbulence), tests.
- ✅ Étape 3 : pluie et neige sur le GPU, démo `demo_meteo` (coût GPU pas encore mesuré).
- ✅ Étape 4a : pas de pluie sous les abris (`AbriPrecipitations`).
- ✅ Étape 4b : sol mouillé, flaques et neige au sol (`SurfacesMeteo`, `MateriauMeteo`).
- ✅ Étape 5a : océan (houle de Gerstner, flottaison, rendu), démo `demo_ocean`.
- ✅ Étape 5b : océan FFT sur le GPU (3 cascades JONSWAP, écume).
- ✅ Étape 6 : vagues de bord (levée, déferlement, jet de rive, écume), démo `demo_plage`.
- ✅ Étape 7 : nuages volumétriques traversables (coût GPU pas encore mesuré).
- ✅ Étape 8 : ambiance sonore synthétisée (mer, ressac, vent, pluie, tonnerre) et éclairs.
- ✅ Étape 9 : banc d'essai GPU `bench_meteo` + temps GPU par passe (`passes.csv`). Mesuré sur RTX 3070 le 2026-11-28 (voir plus bas).
- ✅ Étape 10 : flottaison sur la mer du vent (réplique CPU des cascades FFT, vérifiée contre le GPU).
- ✅ Étape 11 : hauteur des vagues calée sur la météo (Hs à ±5 %, au lieu de ×2,2 en tempête).
- ✅ Étape 12 : pluie et neige éclairées par la scène (elles sortaient noires sous un soleil physique).
- ✅ Étape 13 : écume calée sur la loi de Monahan (14,4 % mesurés pour 14,5 % en tempête, 0,68 % pour 0,69 % à 9 m/s).
- ✅ Étape 14 : reprojection temporelle des nuages (marche des nuages ÷ 3 sur llvmpipe : ~31 → ~10 ms + 1,2 ms de reconstruction).
- ✅ Étape 15 : ombre des nuages au sol et sur la mer, sur tous les matériaux (1,8 ms sur llvmpipe ; feature Bevy `pbr_light_textures`).
- ✅ Étape 16 : nuages dans les reflets et la lumière ambiante (mer de tempête grise au lieu de bleue, 2,2 ms sur llvmpipe).
- ✅ Étape 17 : sable mouillé par les vagues de bord (bande sous la hauteur du jet de rive, matériau météo).
- ✅ Étape 18 : nuages compatibles avec le MSAA (il n'est plus coupé sur la caméra ; marche des nuages inchangée).
- 📏 Mesure sur vrai GPU (RTX 3070, 1080p, tempête) : module météo ~0,9 ms GPU sur 4 ms de budget, 341 FPS tout allumé (détail dans `mcf/docs/bancs-essai.md`).
- ✅ Étape 19 : grille du rivage reconstruite en tâche de fond (à-coups de 13–16 ms tous les 128 m mesurés au banc ; après correction, pire image 6,8 ms tout allumé).
- ✅ Étape 20 : éclaboussures de la pluie là où les gouttes touchent (sol, objets, mer), trouvées dans le tampon de profondeur ; +0,03 ms GPU mesurés (RTX 3070).
- ✅ Étape 21 : ronds d'impact de la pluie sur la mer et sur tout sol mouillé, ruissellement sur les faces raides ; coût invisible au banc (à isoler au ras du sol).
- ✅ Étape 22 : gouttes de pluie plus fines (2,5–4,5 mm, tête nette, traînée), ajoutées en lumière au lieu de masquer.
- ✅ Étape 23 : son d'ambiance moins fort (×0,2) et limiteur transparent sous 0,6 : plus de saturation mesurée, validé à l'écoute.
- ✅ Étape 24 : écume du rivage en réseau de rubans blancs + bourrelet au front, exposition adaptée au ciel couvert (RTX 3070 : coût moyen dans le bruit, complet 2,39 → 2,42 ms).
- ✅ Étape 25 : sable mouillé moins sombre, écume du large recalée sur la mesure RTX 3070 (remesurée : −16 % à +22 % de la cible, contre +13 à +43 % avant).
- ✅ Étape 26 : embruns des vagues qui cassent au rivage (aspect et coût à mesurer sur GPU réel).
- ✅ Navires : quille porteuse (dérive ∝ 1 / vitesse) et équipage qui prend des ris au-delà de 13 m/s de vent
  apparent et choque dès 12° de gîte. Mesuré sur les vrais modèles (démo, `MCF_MESURE=60`, tempête) : gîte
  37–54° → moyenne 10°, maximum 21° ; dérive au travers ±28° → ±4° (pointes à 17° au près lent).
- ⬜ Navires dans la très grosse mer (demande d'Aroun, 2026-12-03) : épouser des creux de 10 m et plus voiles
  dehors, vagues déferlantes qui tombent sur le pont, **vague exceptionnelle (tsunami)** qui emporte le navire.
  Vérifier d'abord la grille d'eau sous la coque (5 × 3) et la portance des tranches sur ces longueurs d'onde.
- 🚧 Étape 27 : rouleaux près du bord (vagues qui ralentissent et se resserrent selon le fond, hauteur gardée jusqu'au bord, masse d'écume sur la crête, maillage ×4, embruns fins) : mur visible en capture logicielle, aspect et coût à juger sur GPU réel.

---

## Ce qui mérite d'être optimisé (liste de travail)

Classé par impact estimé pour un RP 3D multijoueur mid poly. Chaque ligne = un ticket avec sa mesure.

| # | Sujet | État dans Bevy 0.20.1 | Pourquoi c'est critique | Piste |
|---|---|---|---|---|
| 1 | Grosse carte : streaming | Chargement asynchrone seulement | Une île entière ne tient pas en mémoire GPU | Cellules + budgets (phases 2, 5) |
| 2 | Réseau / réplication | Absent | Le RP est multijoueur | `lightyear` ou `replicon` + interest management (phases 2, 6) |
| 3 | LOD | `VisibilityRange` manuel, pas de génération, pas propagé aux enfants | Ville = des dizaines de milliers d'objets | LOD auto à l'import, `McfLod`, imposteurs |
| 4 | HLOD | Possible, aucun outil | Réduire les appels de dessin au loin | Fusion par cellule à l'enregistrement |
| 5 | Occlusion culling | Existe, désactivé par défaut, incompatible rendu différé | Ville dense, intérieurs | Activer et mesurer ; rester en rendu *forward* |
| 6 | Éditeur | Absent | Personne d'autre qu'un dev ne construit le jeu | Phase 3 |
| 7 | Terrain | Absent | Toute l'île en dépend | Clipmap GPU (phase 4) |
| 8 | Physique | Absente | Personnages, véhicules, collisions serveur, décor destructible (`objets-dynamiques.md`) | `avian3d` / `rapier` |
| 9 | Chat vocal spatial | Absent | Cœur du RP | Opus + spatialisation |
| 10 | Compression glTF | Pas de meshopt / Draco / quantization | Taille du jeu, temps de chargement | Pré-traitement d'assets dans notre format |
| 11 | Textures | KTX2/Basis disponibles, pas branchés par défaut | Mémoire GPU, chargement | `compressed_image_saver` dans le pipeline |
| 12 | Animation de foule | Correcte, sans LOD d'animation | Places publiques bondées | LOD d'animation, mises à jour échelonnées |
| 13 | Lampes la nuit | Clustered forward OK, ombres coûteuses | Ville éclairée | Lampes sans ombre par défaut, `ShadowLodOrigin` |
| 14 | Temps de compilation | Longs | Productivité quotidienne | Dynamic linking, lld, Cranelift, crates découpées |
| 15 | Audio | Basique | Ambiances, véhicules, intérieurs | `bevy_kira_audio` ou équivalent |
| 16 | UI du jeu | `bevy_ui` fonctionnel mais verbeux | Téléphone, inventaire, HUD | Composants maison, puis `.uimcf` |
| 17 | Serveur headless | Possible (`MinimalPlugins`) | Coût d'hébergement, nb de joueurs | Collision seule côté serveur |
| 18 | Meshlets (façon Nanite) | Expérimental, coût de base élevé | — | **Écarté** : pensé pour le très haute densité, pas le mid poly |

---

## Capacités moteur exigées par le jeu

Le game design vit dans [`docs/jeu/`](docs/jeu/README.md), **séparé** du moteur. Ici, seulement ce que le moteur
doit savoir faire pour lui, sans gameplay. Ces points sont à prévoir dans les phases indiquées, pas avant.

| Capacité | Phase | Exigée par |
| --- | --- | --- |
| Plusieurs zones par serveur (repère local chacune), transfert de joueurs / véhicules décidé par le serveur | 6 | [Centre spatial](docs/jeu/CENTRE_SPATIAL.md) |
| Ciel à l'échelle (*scaled space*) : caméra de fond pour objets célestes lointains | 7 | Centre spatial |
| Planète vue de l'espace (sphère + atmosphère vue de l'extérieur + nuages), depuis l'export satellite de la carte | banc à prévoir | Centre spatial |
| Gravité par zone, contrôleur de personnage en apesanteur | 7 | Centre spatial |
| Plafond d'altitude par type de véhicule, vérifié par le serveur | 7 | Centre spatial |
| Trajectoires mises en scène (véhicule sur chemin serveur, passagers à bord) | 7 | Centre spatial |

---

## Modèle de permissions (qui voit / fait quoi)

| Acteur | Peut | Ne peut pas |
|---|---|---|
| Aroun (admin) | Tout : code, intégrer un calque, publier | — |
| Dev (Joaquine…) | Code, éditeur complet, branches + PR | Pousser sur `main` sans PR, publier |
| Contributeur de carte (personne de confiance) | Utiliser l'**exécutable** de l'éditeur en mode carte, créer / ouvrir des `.mcfmap`, les envoyer à Aroun | Accéder au code, au serveur, aux comptes ; intégrer lui-même un calque |
| Joueur | Lancer le client, jouer | Recevoir les données d'autres joueurs hors de sa zone (interest management) |
| Serveur de jeu | Lire / écrire la base de son instance | Accéder aux autres instances (une base / un rôle SQL par serveur) |

L'éditeur **ne se connecte jamais** à un serveur de production : il ne travaille que sur des fichiers locaux.

## Menaces principales et mesures

| Menace | Mesure |
|---|---|
| Fichier `.mcfmap` piégé ou abîmé (code, chemins `../`, valeurs extrêmes) | Format de **données** uniquement ; validation stricte à l'import (schéma, version, identifiants du catalogue connus, bornes de position / échelle, taille max) ; aucune référence de fichier libre |
| Fichier de scène (RON / `.bsn`) piégé | Seuls les types enregistrés et autorisés sont désérialisés ; scènes externes validées comme les `.mcfmap` |
| Script `.mcf` / `.uimcf` malveillant (phase 8) | Bac à sable : aucune API fichier / réseau / processus par défaut, capacités explicites, limites de temps et mémoire |
| Client modifié (triche) | Serveur autoritaire, validation de chaque action côté serveur, interest management |
| Vol de session joueur | Jetons courts signés + renouvellement, révocables côté serveur, transport chiffré |
| Dépendance Rust compromise | `cargo deny` (failles + licences) en CI, `Cargo.lock` versionné, revue avant ajout de crate |
| Fuite de secrets | Aucun secret dans le dépôt ; variables d'environnement et gestionnaire de secrets côté serveur |
| Divergence avec Bevy amont (dette) | Code isolé dans `mcf/`, `[bevy-patch]` rares et documentés, synchro à chaque version |
