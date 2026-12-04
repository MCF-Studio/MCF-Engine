# Passation Codex — optimisation, temps d'utilisation et navigation

État du 2026-12-04. Ce document couvre les travaux de cette conversation, jusqu'au code du commit
`bb56a86a318ec2382b3c5d0bae40ccd91f41b6fd`. Il complète le `PASSATION.md` historique, préexistant à la racine,
qui décrit principalement des sessions antérieures et n'a pas été modifié ici.

## 1. Reprendre le bon état

- Dépôt : `G:\MCF-Engine` ; workspace Cargo : `G:\MCF-Engine\mcf`.
- Branche : `codex/editeur-enseignes-paysage-marin`.
- Base avant mes travaux : `81bbe45ee` ; dix commits de code / documentation ont été ajoutés ensuite.
- Ces commits sont déjà présents dans le checkout courant. Examiner les ancêtres avant de les reporter sur
  une autre branche ; les rejouer sur cette branche les dupliquerait. Aucune PR, fusion ou publication distante
  n'a été effectuée dans cette conversation.
- Lire intégralement `CLAUDE.md`, puis `ROADMAP.md` et `mcf/README.md`. Notre code reste dans `mcf/`.
  Les commandes Cargo se lancent depuis ce workspace, les commandes Git depuis la racine.

### Travail utilisateur à préserver

Au dernier contrôle, les seules modifications suivies encore hors commit étaient :

- `mcf/jeu/interfaces/hud.mcfui.json` ;
- `mcf/jeu/interfaces/menus/principal.mcfui.json` ;
- `todo.md`.

Elles étaient préexistantes et n'ont pas été incorporées à mes commits. Il existe aussi de nombreux fichiers
non suivis préexistants : `PASSATION.md`, `MCF_Engine_Architecture_Optimisation.md`, cartes de sauvegarde,
`mcf/outils/`, `mcf/test/`, `tools/editor_scripts/`, images, documents et un exemple d'import OSM.
Consulter `git status --short` avant toute intégration ; ajouter les fichiers explicitement plutôt que le dépôt entier.

### Commits à examiner, dans l'ordre

| Commit | Contenu |
| --- | --- |
| `e4ba6ebb2` | Compteurs persistants éditeur / jeu et lecture `--temps` |
| `8e7fcf0be` | Audit d'architecture et calibrage exploratoire |
| `6c9387b57` | Distinction total global, cumuls par application et session |
| `221027607` | Filtrage des marquages routiers à angle rasant |
| `729d25f5e` | Comparateur CPU des maillages sur la carte réelle |
| `e3ea4c1ed` | Terrain fin : suppression du maillage Plan fabriqué puis jeté |
| `1759b47a5` | Forces hydrodynamiques et rebond dans les crêtes |
| `2249f117b` | Sillage sur l'océan, embruns, gouttes, manette et sons |
| `25bbb128f` | Mixage bateau discret, clapot discontinu |
| `bb56a86a3` | Marche à bord, château arrière, escaliers et protection des outils de carte |

```powershell
# Depuis G:/MCF-Engine
git log --reverse --oneline 81bbe45ee..bb56a86a3
git diff --stat 81bbe45ee..bb56a86a3
git status --short
```

## 2. Temps d'utilisation

Fichier central : `mcf/crates/mcf_core/src/utilisation.rs`.

- `TempsUtilisationPlugin` et ressource `TempsUtilisation` ; catégories `Usage::Editeur` et `Usage::Jeu`.
- Cumul local dans `%LOCALAPPDATA%\MCF-Engine\utilisation.json`, version 1 : `editeur_secondes`, `jeu_secondes`.
- Session mesurée par horloge monotone ; sauvegarde périodique à 30 s et à la fermeture normale.
- Worker avec file bornée, verrou interprocessus sur fichier séparé et remplacement atomique du JSON.
  Format strict, lecture bornée à 4 Kio ; un fichier corrompu est conservé.
- Interface : total d'utilisation = éditeur + jeu, cumuls séparés et session courante. CLI éditeur / client
  `--temps` lit les cumuls sans ouvrir de fenêtre ni démarrer de session.
- Le client et `scene_test` comptent comme jeu ; l'aperçu dans l'éditeur compte comme éditeur.
  Serveurs et bancs d'essai ne sont pas instrumentés.
- Il s'agit du temps d'application ouverte, pas d'une détection d'activité humaine. Les sessions simultanées
  s'additionnent. Les heures antérieures à l'ajout du compteur ne sont pas reconstructibles.

## 3. Optimisation : état réellement atteint

Lire [l'audit](audit-optimisation-2026-12-04.md),
[la mesure du terrain](optimisation-terrain-2026-12-04.md) et [les bancs d'essai](bancs-essai.md).
Le document de recherche fourni par l'utilisateur reste à la racine : `MCF_Engine_Architecture_Optimisation.md`.

### Terrain fin

- `conception/scene.rs` expose un constructeur `maillage_morceau_3d` ; `terrain_fin::fabriquer` l'utilise.
  Il évite la représentation Plan inutilisée et les copies correspondantes. Le constructeur commun conserve
  son chemin Plan + 3D pour les autres usages.
- Comparateur : `mcf/bench/terrain.ps1`, `conception/mesure_terrain.rs`, référence figée
  `mcf/bench/reference_maillage_terrain.rs`, feature éditeur `mesures`.
- Égalité complète des `Mesh` contrôlée avant chronométrage, dont relief incliné, bords, eau et grotte percée.
- Carte réelle de 32 km, grille 8 001², 12 tuiles, 7 essais par tuile, 3 passages alternés :
  **28 à 31 % de temps CPU en moins sur la construction / recentrage / destruction de ces maillages**.
  Aucun gain global de FPS ni économie de VRAM n'est démontré par ce test.
- Bruts locaux ignorés par Git : `mcf/bench/results/terrain-20261204-182128/`.

### Marquages proches

Le filtre de `mcf_meteo/src/routes_peintes.wesl` utilise la projection des dérivées écran sur la normale
de chaque bord. L'ancien filtre isotrope élargissait les lignes à angle rasant. Appelants mis à jour dans
les shaders météo et Plan peint. Comparaison graphique sur une carte contrôlée ;
[détails du correctif](correctif-marquages-proches-2026-12-04.md).

### Suite de l'optimisation

La construction des tuiles reste synchrone. Streaming asynchrone sous budget, charge représentative dense,
HLOD et réseau de production restent à traiter. Les critères A/B ne sont pas validés. Le client et le serveur
de base restent des squelettes ; ne pas annoncer une capacité validée de 80 joueurs.

L'ouverture de la carte a donné 57,352 s puis 2,670 / 2,646 s avec le même code : cache / charge non isolés,
pas un gain d'optimisation. Prochaine mesure utile : séparer lecture des 15 625 petits PNG, décodage,
validation et dérivés. Le calibrage synthétique `audit-20261204-173659/` était exploratoire, avec d'autres
sessions ouvertes ; il ne constitue pas un avant / après propre. Aucune compilation pendant les mesures terrain.

## 4. Navigation, rendu de l'eau et manette

Référence : [navire.md](navire.md). Attention au repère : **navire avant +X**, Y haut, tribord +Z.
Les véhicules terrestres emploient l'avant −Z.

### Mouvement dans les vagues

`mcf_navire/src/physique.rs` : résistance dans le plan horizontal du cap et sur la verticale monde.
L'ancien amortissement vertical, exprimé dans les axes inclinés de la coque, créait une force horizontale
parasite en tangage. Amortissement vertical : 2 700 → 6 000 N·s/m par m³ immergé.

Cas déterministe sans propulsion : vitesse initiale 4 m/s, crête de face de 3 m, simulation 12 s.
Vitesse finale **4,416 → 3,166 m/s**, vitesse verticale maximale **4,325 → 1,498 m/s**.
Aucune vitesse forcée ni correction de position. Régression sous deux caps et tests de flottaison,
gîte, dérive et gouvernail. Voir [le protocole](correctif-navigation-vagues-2026-12-04.md).
Ce cas n'est pas une validation hydrodynamique universelle.

### Sillage, embruns et gouttes

- `mcf_meteo/src/sillages.rs` : masque R8 local de 512², pas de 0,5 m, budget de rasterisation
  1 000 000 cellules / image. Texture conservée et mise à jour par `RenderQueue.write_texture`.
- `mcf_navire/src/rendu.rs` conserve les traces monde (14 s, 512 au maximum / navire), peint l'écume centrale
  et les bras de Kelvin dans ce masque. Le matériau de l'océan le lit : l'ancien ruban relevé de 25 cm,
  qui ne suivait pas la FFT et clignotait, a été supprimé.
- `ImpactEtrave` vient de `Navire::eau_lue`, déjà rempli par la physique. Aucun sondage FFT supplémentaire.
  Dix bouffées par impact, délai minimal 280 ms, réutilisation du pool `Embruns` borné à 2 048.
- `CameraMeteo` permet les embruns externes ; `EmbrunsVagues` ajoute les émissions du rivage.
  Dans l'éditeur, les embruns sont limités à la couche 3D.
- `gouttes.rs` / `gouttes.wesl` : composant de caméra `GouttesObjectif`, huit gouttes maximum, réfraction,
  glissement et disparition en 2 à 4 s. Impacts proches du pont seulement. Pas de passe GPU à sec.
- **Conserver l'ordre explicite après `tonemapping`** : sans lui, les passes échangeaient les mêmes textures
  concurremment et donnaient une image noire. Correctif vérifié en rendu avec gouttes forcées.

### Fond marin sur la coque

Le traitement marin était activé globalement sur les matériaux météo. Désormais `ExtensionMeteo::marin.w`
autorise explicitement le fond marin sur les matériaux de sol. `meteo::preparer_materiaux` pose ce drapeau ;
`sol_peint::portee_routes` le **préserve** en actualisant le niveau de mer. Le shader exige ce drapeau pour
les textures / caustiques du fond. Les matériaux d'objets, dont la coque, gardent `w = 0`.

### Manette à la barre

Adaptateur partagé `mcf_navire::entree::CommandesManette`, branché dans `conception/navires.rs` : stick gauche
barre, RT / LT toile, stick droit caméra, A navire suivant, Y simple / expert, LB / RB border / choquer,
B quitter. Zones mortes et progression analogique ; commandes neutralisées hors focus / saisie UI.
Lecture analogique et boutons testés par manette simulée. Essai matériel réel à confirmer.

## 5. Personnage à bord

- En navigation, **P** ou « Marcher sur le pont » place le personnage au poste virtuel du château arrière.
  ZQSD marche, Maj course, clic droit caméra, molette distance. P / Échap reprend le poste ; N quitte la navigation.
  Manette : X entre / sort de la promenade, B reprend le poste, sticks gauche / droit marche / caméra,
  clic stick gauche course.
- La navigation continue, la toile est conservée et la barre revient au centre pendant la promenade.
  `CommandesNavigation` ordonne les systèmes ; le pilotage ignore ses axes pendant la marche.
- `conception/promenade.rs` réutilise personnage et animations existants. Racine du marcheur enfant du navire,
  pieds stockés dans son repère ; caméra calculée depuis cette position transformée, sans appel au terrain marin.
  Les collisions de bâtiments / décor terrestres sont ignorées sur ce support mobile.
- `mcf_navire/src/pont.rs` : composant réutilisable `PontPraticable`, index XZ de 0,5 m construit une fois depuis
  les triangles. Budget borné, pas sous-divisés de 10 cm, marches, glissement sur obstacles et garde au bord.
- `NavireAuto::mots_passages` reconnaît les surfaces praticables séparément de `mots_pont` pour l'eau embarquée.
  **`Chateau_Arriere` fait partie du plancher du voilier pirate** : il est distinct du nœud `Pont`.
  Le poste réel est environ `(-4,267589 ; 3,05 ; 0,204435)` dans le repère du modèle.
- Un garde dans `outils.rs` neutralise souris / clavier de cartographie quand promenade ET navigation sont actives.
  Un clic de promenade ne doit pas créer un tronçon sous la mer.
- Asset réutilisé : `crates/mcf_editor/assets/personnages/perso_civil_h.glb`, 22 197 876 octets, ignoré par Git.
  Présent et identique dans l'installation locale. Sur un autre checkout, récupérer cet asset autorisé du jeu
  selon `personnage.md` ; les clips attendus sont `idle`, `walk`, `running`.

Limites : contrôleur cinématique de promenade, sans saut hors du bord ni nage. Le corps suit l'inclinaison du
navire. Le test de trajet château arrière → escalier → pont principal est synthétique ; le placement réel et
l'appui dans la houle ont été contrôlés visuellement. La reconnaissance des surfaces d'autres modèles,
les escaliers réels dans toutes les directions et les collisions fines restent à vérifier en recette.

## 6. Sons voiture et bateau

`mcf_core/src/son_mobilite.rs`, feature optionnelle `son`, et adaptateur éditeur `conception/sons.rs`.
Une voix à 48 kHz, blocs de 10 ms, sans allocation dans le rendu audio après initialisation ; entrées lissées
et limiteur doux. Le serveur dédié conserve ses dépendances sans rendu ni audio.

- Voiture : régime réel de transmission, charge à l'accélérateur et bruit lié à la vitesse.
- Voilier : eau, gréement et mouvements de coque, pas de moteur. Le faseyement est pondéré par la surface
  et la toile réellement établie ; nul à voiles serrées, transition lissée.
- Après retour utilisateur sur le bruit de « cascade » : mix bateau abaissé, souffle atténué, clapot discontinu,
  petites gouttes espacées et impacts d'étrave distincts. Synthèse de la voiture conservée.
- Le curseur UI `VolumeMobilite` est commun voiture / bateau ; la réduction spécifique est dans le mix bateau.
  Silence progressif hors focus, en pause, hors module Carte ou à la sortie du mode piloté.

Il s'agit d'une première synthèse procédurale, sans sons enregistrés. Signal dupliqué sur deux canaux,
une seule source pour le véhicule piloté ; spatialisation des autres véhicules et bibliothèque sonore à prévoir.
Tests numériques de silence, bornes, extinction de toile, fond discret et émergence d'impact réussis.
L'appréciation auditive du dernier mixage par l'utilisateur reste à confirmer.

## 7. Vérifications et reprise de validation

Résultats au fil du lot : 7 tests `mcf_core`, 36 tests navire (une mesure de coût ignorée), 92 tests éditeur.
Les 10 tests météo ont aussi passé sur le lot marin précédent. Clippy toutes cibles sans avertissement.
Le dernier garde-clic ajouté dans `outils.rs` a été compilé et clippé après le dernier passage des 92 tests
éditeur ; relancer la suite sur l'état intégré et vérifier un clic à bord avec l'outil Tracer sélectionné.

```powershell
# Depuis G:/MCF-Engine/mcf
cargo fmt --all -- --check
cargo test -p mcf_core -p mcf_navire -p mcf_meteo --features mcf_core/son --lib -j 4
cargo test -p mcf_editor --features remote --bin mcf_editor -j 4
cargo clippy -p mcf_editor -p mcf_navire -p mcf_meteo -p mcf_core --features mcf_editor/remote,mcf_core/son --all-targets -j 4 -- -D warnings
cargo tree -p mcf_server -e features
```

Pour l'audit de dépendances serveur, contrôler l'absence de `bevy_render`, `bevy_audio`, `cpal`, `rodio`.
Pas de nouvelle dépendance tierce : le changement de `mcf/Cargo.lock` ajoute seulement `serde` et `serde_json`,
déjà présents dans le workspace, aux dépendances de `mcf_core`.

### Recette manuelle utile

1. Carte avec mer : N, établir la toile, vérifier que les deux navires avancent sans recul parasite dans les crêtes.
2. P : départ au château arrière, personnage posé sur le pont pendant translation / gîte / tangage.
3. Marcher vers l'escalier à bâbord, rejoindre le pont principal, tester bord, mât, canons et retour.
4. P / Échap reprend le poste sans quitter la navigation ; N nettoie la promenade et revient à l'édition.
5. Cliquer en mode marche avec Tracer sélectionné : pas de point de route ni modification du document.
6. Vérifier le son à toile 0 %, partielle et pleine, puis l'équilibre eau / impacts / toile et le volume de la voiture.
7. Contrôler la coque près du niveau de mer : pas de texture de fond ni caustiques du terrain sur le bois.

## 8. Exécutable installé et artefacts locaux

- Exécutable : `G:\MCF-Engine-exe\mcf\crates\mcf_editor\MCF Engine.exe`.
- SHA-256 vérifié : `C24183C9F991704B901DE9323ED912C516E699334123091DC1C0EE51A7037F1C`.
- Sauvegarde immédiatement précédente :
  `MCF Engine avant marche sur le pont 2026-12-04-232605.exe`, dans le même dossier.
- Construction autonome utilisée : `cargo build -p mcf_editor --features remote -j 4`.
  La feature `remote` est inactive sans option de lancement. Ce binaire sert aux essais internes d'éditeur.
- Pour remplacer l'exe : copier vers un fichier de staging, vérifier son SHA, déplacer l'ancien en sauvegarde,
  déplacer le staging vers le nom courant, vérifier le SHA final. Préserver les sessions / documents utilisateur.
- Pour installer un exe autonome, construire sans feature `dev` ; un build dynamique requiert les DLL Bevy / Rust.
  La première compilation `bench-release` avec LTO a pris environ vingt minutes ; éviter les reconstructions inutiles.

Les essais ont utilisé des profils `LOCALAPPDATA` isolés sous `mcf/target/`, et `BEVY_ASSET_ROOT` pointant sur
`crates/mcf_editor` pour les exécutables lancés directement depuis `target/`. Les compteurs de ces profils
ne sont pas les compteurs personnels de l'utilisateur.

Sessions encore ouvertes lors de la rédaction (photographie, à revérifier avant toute action) :

| PID | Exécutable | Profil local |
| --- | --- | --- |
| 340364 | `mcf/target/validation-navigation.exe` | `target/validation-navigation-profil` |
| 426784 | `mcf/target/validation-pont-final.exe` | `target/validation-pont-final-profil` |

La seconde utilise le même binaire que l'installation finale. L'utilisateur a manipulé ces sessions :
vérifier leur état et leur chemin avant de les arrêter, jamais de fermeture globale par nom de processus.

Captures locales ignorées par Git : `mcf/target/validation-pont-arriere.png`, `validation-pont-mer-agitee.png`,
`validation-gouttes-corrigees.png`, `validation-coque-sans-fond-marin.png`,
`validation-navigation-pirate-finale.png` et `validation-navigation-goelette-finale.png`.
Les captures de démo affichent des FPS exploratoires, pas une comparaison de performance contrôlée.

Pont local d'inspection : `--remote-lecture-seule`, méthodes `mcf.etat`, `mcf.camera`, `mcf.capture`.
Le fichier de session est dans le profil local `MCF-Engine/remote/editeur.json` ; son jeton reste local,
hors documentation et hors Git. Les petits scripts `target/*-api.ps1` et les profils de test sont non versionnés.

## 9. Ordre conseillé pour l'intégration

1. Examiner les dix commits sur cette branche et préserver les modifications utilisateur hors commit.
2. Relancer les vérifications sur l'état retenu, puis la recette de marche / escaliers / manette / audio.
3. Garder les mesures et leurs limites dans les descriptions de revue ; ne pas cocher une phase A/B sur ces seuls travaux.
4. Reprendre ensuite l'optimisation globale à partir de l'audit et des profils réels, notamment les lectures / décodages
   du relief, avant de réorganiser le chargement ou de promettre une capacité multijoueur.

Points connus antérieurs toujours ouverts : collisions navire / côte et navire / navire, état de charge de l'eau
embarquée (poids désactivé par défaut), volumes d'eau parfois excessifs par tempête, ombres des voiles déformées,
absence de collisions voiture / bâti / eau. La marche à bord n'achève pas ces systèmes.
