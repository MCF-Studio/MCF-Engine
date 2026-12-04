# Audit d’architecture et préparation des mesures — 2026-12-04

## Périmètre et état

Audit du code local au commit `81bbe45ee1688fa1ad25e5b4bfea0fe76938ae82`, branche
`codex/editeur-enseignes-paysage-marin`, avec un arbre de travail déjà modifié par l’utilisateur.
Référence : `MCF_Engine_Architecture_Optimisation.md`, v1.0, à la racine du dépôt.
Ce rapport distingue le code présent, les résultats historiques et les mesures à réaliser.
Il ne valide ni 80 joueurs, ni 60 FPS sur la carte de 32 km, ni la fin de la phase 2.

## Cartographie vérifiée dans les sources

| Domaine | Existant et preuve | Limite pour la cible |
|---|---|---|
| Version | Bevy local 0.20.1, déclaré dans `mcf/Cargo.toml` et verrouillé dans `mcf/Cargo.lock` | Vérifier les API dans ce fork, pas contre une documentation d’une autre version |
| Monde / IDs | `mcf_carte/src/ids.rs` : IDs 64 bits stables ; `mcf_core/src/lib.rs` : `McfUid` indépendant d’`Entity` ; géométrie de carte en `f64` | Plusieurs conventions existantes à relier explicitement ; le pseudo-type `u128` proposé ne justifie pas une migration |
| Carte / terrain | `mcf_carte`, `mcf_geo`, terrain partagé Plan/3D ; `conception/scene.rs` découpe les maillages et recentre leurs sommets | Le recentrage d’un mesh n’est pas un floating origin complet de la physique et du réseau |
| Terrain proche | `conception/terrain_fin.rs` : tuiles de 128 échantillons, portée configurable, retrait à distance, priorité aux tuiles proches, six créations par image | Construction synchrone dans `Update` ; les reconstructions après édition ne passent pas toutes par la limite de six. Un nombre de tuiles ne garantit pas un budget en millisecondes |
| Modèles / LOD | `conception/modeles.rs`, `decor.rs`, `scene.rs` : assets partagés et `VisibilityRange`, représentation en blocs du bâti à distance | Pas un générateur de LOD par erreur projetée ni une chaîne HLOD de quartier avec dépendances et bascule parent/enfants |
| Chargement test A | `mcf_test_a/src/load.rs` : validation et lecture parallèle ; `plugin.rs` : modèles partagés et créations en lots | Lecture de tous les calques au démarrage puis instanciation ; ce n’est pas un streaming de résidence par domaine |
| Visibilité native | `bevy_camera/src/visibility/range.rs`, `bevy_render/src/occlusion_culling/mod.rs`, `batching/gpu_preprocessing.rs` | Aucun usage explicite de `OcclusionCulling` trouvé dans les sources MCF ; activer et comparer sur une scène réelle avant de décider |
| Météo / eau | `mcf_meteo`, logique sans rendu via features ; `ocean.rs` utilise `AsyncComputeTaskPool` pour la grille de rivage | Réutiliser cette séparation ; un scheduler commun reste à définir après inventaire des tâches |
| Véhicules / navires | `mcf_vehicule`, `mcf_navire` : logique séparée de la feature `rendu`, simulation maison | Ne pas conclure à l’intégration d’un moteur physique général depuis la seule présence d’Avian dans le lockfile |
| Réseau | `mcf_network` : Lightyear **0.31.0**, rôles `client`, `server`, `listen_host` distincts ; tests UDP et hôte/invité | P0 autonome ; `mcf_client` et `mcf_server` n’en dépendent pas. Prédiction/interpolation non activées dans ses features. L’hôte joueur n’est pas le mode retenu pour MCF RP |
| Client RP | `mcf_client/src/main.rs` : caméra et texte ; `src/bin/scene_test.rs` : démonstration distincte | Aucun parcours représentatif de la ville ni protocole RP complet dans le client principal |
| Serveur RP | `mcf_server/src/main.rs` : `MinimalPlugins`, `McfCorePlugin`, boucle à fréquence demandée et journal toutes les dix secondes | Aucun chargement de carte, réseau RP, AOI ni charge de joueurs. Sa fréquence à vide ne mesure pas un budget de simulation |
| Mesures | `mcf_bench` : parcours, CSV images/passes, p99, 1 % low, focus/masquage ; Tracy/Perfetto configurés dans l’éditeur | RAM du processus ≠ VRAM ; temps d’encodage des passes ≠ totalité du CPU de rendu ; métriques absentes à laisser N/D |
| Assets | Bibliothèques et catalogues existants, glTF chargé par Bevy | Cooker runtime, compression/mips systématiques, packages régionaux et génération HLOD non établis par cet audit |
| Intérieurs / simulation | Formats de scènes, prefabs et briques de jeu existants | Graphe rooms/portals, LOD de simulation, navigation tuilée et persistance RP à traiter comme chantiers, pas comme capacités acquises |

## Dépendances MCF principales

Extrait de `cargo metadata --offline --locked --format-version 1 --no-deps` et des manifests.
Les flèches représentent une dépendance déclarée, pas une intégration complète en jeu.

```mermaid
flowchart TD
  editeur[mcf_editor] --> carte[mcf_carte]
  editeur --> core[mcf_core]
  editeur --> meteo[mcf_meteo]
  editeur --> navire[mcf_navire]
  editeur --> vehicule[mcf_vehicule]
  editeur --> scene[mcf_scene]
  editeur --> ui[mcf_ui]
  ui --> scene
  carte --> geo[mcf_geo]
  carte --> map[mcf_map]
  core --> map
  client[mcf_client] --> core
  serveur[mcf_server] --> core
  navire --> meteo
  testA[mcf_test_a] --> core
  testA --> bigmap[mcf_big_map]
  testA --> map
  bigmap --> map
  reseau[mcf_network] --> lightyear[Lightyear 0.31.0]
  bench[mcf_bench] --> bevy[Bevy 0.20.1 local]
```

`mcf_godot` dépend de `mcf_carte` et `mcf_scene`. `mcf_mcp`, `mcf_lang_bridge` et le
remplacement local de `paste` ne sont pas un nouveau runtime de monde. Le lien de développement
`mcf_meteo → mcf_bench` sert aux exemples de mesure, pas au serveur distribué.

## Contrats à préserver et décisions ouvertes

Le projet `mcf_carte` accepte jusqu’à **32 768 m** de côté (`manifeste.rs`), tandis que le format
d’échange de calque `.mcfmap` conserve `MAX_COORD = 5 000 m` (`mcf_map/src/lib.rs`). Ces deux formats
ne sont pas interchangeables pour un monde entier. Un futur manifeste runtime devra définir les
offsets de cellule et les coordonnées globales sans élargir silencieusement les validations existantes.

Le chargement des bâtiments est déjà limité à une zone (`modeles::synchroniser`) et retire les racines
éloignées : il ne faut donc pas le réécrire en partant du principe que tous les modèles sont instanciés.
En revanche, le filtrage parcourt la collection de bâtiments quand la zone change, et le fondu du bloc
lointain est piloté par distance plutôt que par une validation de disponibilité des enfants. Mesurer ce
parcours et vérifier une arrivée rapide à cache froid avant d’introduire index et tickets de résidence.

- Coordonnées : mètres, Y haut, main droite, avant −Z. Garder les données globales distinctes
  des `Transform` de rendu ; ne pas convertir tous les formats pendant ce lot d’audit.
- Identité : réutiliser les IDs existants ; aucune dépendance durable à la valeur d’une `Entity` Bevy.
- Résidence : prévoir rendu, collision, simulation et réplication indépendants. Une portée visuelle
  n’autorise pas le retrait d’une collision nécessaire.
- Direction artistique : la nouvelle doc propose mid/high-poly ; `CLAUDE.md` et les budgets existants
  indiquent mid poly. Conserver les budgets actuels comme référence jusqu’à décision explicite et
  mesure sur les nouveaux modèles. Aucun ratio de simplification universel imposé par cet audit.
- Seuils : la proposition serveur P99 ≤ 80 % du tick ne remplace pas le seuil actuel < 50 % du test B.
  La cible 60–80 joueurs ne supprime pas les paliers officiels 128/256. Comparer les protocoles avant
  de les fusionner ; ne pas assouplir un critère pour déclarer une réussite.
- La comparaison Godot fait encore partie du protocole A/B historique, tandis que
  `serveur-dedie.md` mentionne son abandon pour le jeu. Clarifier ce point avant la campagne décisive.

## Machine disponible et reproductibilité

Inventaire local du 2026-12-04 : Windows x86_64, Ryzen 7 3700X, 17 103 216 640 octets de RAM
physique déclarés, RTX 3060 Ti, pilote Windows `32.0.16.1088`, Rust 1.99.1
(`58cf8f9c3`, LLVM 23.1.1). Machine disponible pour une mesure exploratoire ; le choix de la
configuration joueur de référence reste à confirmer par l’équipe.

`cargo tree --offline --locked -p mcf_server -e normal` ne contient ni `bevy_render`, ni
`bevy_winit`, ni `wgpu` : le graphe normal du squelette est headless. Cela ne constitue pas encore
une preuve d’un serveur RP complet sans assets visuels.

### Mesures à réaliser

| Campagne | Commande depuis `mcf/` | Portée et limites |
|---|---|---|
| Calibrage GPU | `cargo bench-scene -- --objets 100000 --modeles 20 --materiaux 8 --lampes 200 --taille 2000 --duree 40` | Scène synthétique, 5 s de chauffe, 1080p demandé, sans VSync ; aucun gain sur la carte RP ne peut en être déduit |
| Serveur à vide | `cargo run --profile bench-release -p mcf_server` avec `MCF_TICK_RATE=30`, puis 60 | Journal de fréquence seulement ; CPU P99 du tick, AOI, débit et joueurs **N/D** dans le squelette |
| Carte réelle | Parcours rejouable sur la carte 32 km, assets et options gelés | Harness à brancher dans l’éditeur ou le client ; ne pas prétendre que le calibrage couvre cette scène |
| Réseau RP | Paliers du test B, dont 80 concentrés et répartis | D’abord intégrer le protocole et la charge RP ; les tests UDP de P0 ne remplacent pas cette campagne |

Ne jamais mesurer pendant une compilation. Fermer les charges annexes, conserver résolution réelle,
focus, commit, version des assets, empreinte du manifeste, trajet et réglages. Trois répétitions,
froid/chaud séparés ; garder chaque CSV brut. Les résultats météo historiques du
`bancs-essai.md` restent historiques, pas une baseline du présent commit.

## Backlog ordonné sans nouvelles crates imposées

1. **Mesure représentative** : réutiliser `mcf_bench` et ses parcours ; relier une scène réelle au harness,
   enregistrer empreintes et configuration, instrumenter CPU de préparation/activation et mémoire.
2. **Terrain sous budget** : mesurer `terrain_fin::suivre` et les reconstructions après édition ; comparer
   coût par tuile, pics et continuité avant de déplacer le calcul sur les pools existants.
3. **Résidence de modèles** : distinguer masquer un mesh et libérer ses entités/handles ; indexer les demandes,
   borner le travail et les files, ignorer les résultats obsolètes, conserver fallback et hystérésis.
4. **Pipeline d’assets** : inventaire des modèles/matériaux/textures réels, puis prototype hors ligne
   LOD/HLOD incrémental. Comparer qualité visuelle, CPU, GPU et mémoire à contenu identique.
5. **Réseau et serveur** : réutiliser `mcf_network`, dédié exclusif, puis AOI/budgets par connexion et
   charge réellement simulée. Séparer cette campagne de l’optimisation de l’éditeur.
6. **Pistes avancées** : rooms/portals, clipmaps/CDLOD, floating origin, virtual texturing et meshlets
   seulement après diagnostic mesuré. Aucun nouveau gestionnaire central nécessaire pour démarrer.

## État du lot 0

### Campagne exploratoire effectivement exécutée

Script reproductible : `./bench/calibrage.ps1`, depuis `mcf/` ; trois passages successifs, même binaire,
100 000 objets, 20 modèles géométriques synthétiques, huit matériaux, 200 lampes sans ombres, zone de
2 km, 40 secondes après cinq secondes de chauffe, 1920 × 1080 réel, sans VSync. Caches non purgés.
Commit relevé : `e4ba6ebb2a7359c20be22aef2864b5299fb74f6b`, avec modifications documentaires et
interfaces utilisateur non enregistrées dans ce commit (inventaire conservé dans le contexte).
Le binaire mesure des formes synthétiques, pas les interfaces utilisateur ni la carte du jeu.

Bruts locaux ignorés par Git : `mcf/bench/results/audit-20261204-173659/` : `contexte.json`,
`bilans.json`, journaux de lancement et, par passage, `frames.csv`, `passes.csv`, `summary.txt`.
SHA-256 du binaire : `23D6D15D1197B3063077FDF1010BBA81D79BAB59E020F69DDACA8F358B5FA4BE`.

| Passage | FPS moyen | FPS 1 % low | Image p99 (ms) | Pire image (ms) | GPU moyen / p99 (ms) | Images > 33 / > 50 ms |
|---|---:|---:|---:|---:|---:|---:|
| `1796402270` | 113,9 | 41,2 | 23,593 | 26,333 | 3,892 / 7,845 | 0 / 0 |
| `1796402317` | 133,8 | 39,4 | 24,605 | 27,128 | 3,627 / 7,972 | 0 / 0 |
| `1796402363` | 145,3 | 34,8 | 25,586 | 48,159 | 3,808 / 7,996 | 8 / 0 |

Médiane des FPS moyens : **133,8** ; pire p99 d’image : **25,586 ms**. RAM du processus au pic :
0,666 / 0,660 / 0,665 Gio. Zéro image sans focus et zéro fenêtre masquée pour les trois passages.
VRAM et appels de dessin : **N/D**.

**Limite déterminante : d’autres sessions installées du moteur étaient ouvertes** (deux fenêtres
repérées avant la campagne ; le contexte des processus est conservé). CPU système moyen :
63,1 / 60,1 / 59,4 %. Aucune compilation pendant ces passages. La machine n’est donc pas au repos :
ces résultats sont exploratoires et ne constituent pas une référence propre ni un avant/après.
L’écart entre temps d’image et GPU mérite une capture CPU/présentation, sans attribution de cause
à partir de ces seuls chiffres. Le critère de 60 FPS en 1 % low n’est pas démontré ; aucune conclusion
sur la carte de 32 km ou les 80 joueurs ne découle de ce calibrage.

### Vérifications du compteur réalisées pendant ce lot

Ressource et intégrations dans le commit `e4ba6ebb2`. Quatre tests du noyau réussis, dont deux pour
la persistance (catégories, reprise, conflit de verrouillage, version inconnue, corruption et fermeture
sans double comptage). Clippy noyau/éditeur/client tous targets avec `-D warnings` et format réussis.
Build de l’éditeur `dev,remote` réussi ; menu ouvert et lu à l’écran via Computer Use, dans un profil
isolé sous `mcf/target/validation-compteur-profil`. Fermeture normale puis lecture `--temps` :
**40 secondes d’éditeur, zéro seconde de jeu** conservées. Pas d’écriture dans le compteur personnel.
Les sessions installées existantes n’ont pas été remplacées ni fermées.

Compilations effectuées avant mesures : banc + squelette serveur `bench-release`, 16 min 45 s ;
éditeur `dev,remote`, 13 min 50 s avec reconstruction de dépendances MCF. Ce ne sont pas des
mesures de recompilation incrémentale comparables à celles de la phase 1.

- [x] Cartographie initiale du dépôt, manifests et lockfile ; dépendances et limites documentées.
- [x] Inventaire de la machine disponible ; contrats et divergences identifiés.
- [x] Calibrage synthétique exploratoire : trois passages et exports bruts ; limites de charge indiquées.
- [ ] Profils qualité et machine de référence approuvés.
- [ ] Baselines GPU et tick sous charge reproductibles, exports bruts comparables.
- [ ] Audit approfondi des assets et des temps d’activation de la carte réelle.

Le lot 0 reste **partiel** tant que les mesures représentatives manquent.

**Suite mesurée du 2026-12-04** : première optimisation du terrain fin, 28–31 % de temps CPU en moins
pour la construction et le recentrage des tuiles, avec égalité des maillages. Activation, protocole,
bruts et limites : [`optimisation-terrain-2026-12-04.md`](optimisation-terrain-2026-12-04.md).
Le jeu de données courant contient six bâtiments modélisés et 57 objets de décor : il ne remplace
pas le scénario de stress d’une ville dense. Pas de validation globale des 32 km / 80 joueurs.

Le lancement exploratoire du squelette serveur n’a pas produit de journal exploitable dans les captures
initiales : cadence et P99 serveur restent **N/D**, aucune capacité réseau n’est validée.
