# Passation — session Nature (2e agent moteur)

Consigne en cours : **C-2026-12-15-N5** (Boss) : le jeu doit afficher la nature de la carte. Plugin générique
`McfNaturePlugin` hors de l'éditeur, même rendu dans l'éditeur. Critère : clippy et tests ciblés verts ; test
`MinimalPlugins` sans panique ; empreinte de Poisson identique ; capture avant / après identique ; sha à Boss ET Game
(Game prépare son branchement, ~150 lignes, et attend le sha). Consigne N4 : faite (voir vingtième relais). **N5 : faite** (vingt-deuxième relais).

**Accord avec Engine (15/12)** : Engine réserve, jusqu'à son commit du crépuscule (après E6-2), `mcf_ambiance/src/cycle/lumiere.rs`,
`mcf_ambiance/src/cycle/rendu.rs`, `mcf_editor/src/conception/heure.rs`, et `Tonemapping` / `Exposure` de
`mcf_editor/src/conception/camera.rs` (exposition, tonemapping, couleur du soleil et du ciel par heure). Le reste est
à Nature : soleil (disque, halos, bloom), brume volumétrique, rayons. Toucher un fichier réservé : écrire à Engine
d'abord. Étalonnage par heure : seulement après le sha du commit du crépuscule envoyé par Engine.

## État au 2026-12-15 (vingt-deuxième relais) : créneau N5 FAIT, POUSSÉ

- Empreinte de l'ancien code (`fe5daf39d`, test collé dans un worktree temporaire, `--bin mcf_editor` : la crate
  n'a pas de `--lib`) : `(12593708927027257919, 15839)` → `EMPREINTE_AVANT_N5`. `empreinte_de_poisson_identique`
  vert : le plugin tire les mêmes plantes que l'éditeur, bit à bit.
- `cargo test -p mcf_monde --features rendu --lib nature` : 18 verts (dont `plugin_sans_rendu_sans_panique`).
- clippy `-p mcf_monde -p mcf_editor --all-targets` (features `mcf_monde/rendu,mcf_editor/remote,mcf_editor/trajet`) :
  0 avertissement (`field_reassign_with_default` corrigé dans `nature_flux.rs`).
- Release : 1re build `-j 4` arrêtée par Claude Code (mémoire basse) ; relance `-j 2` en processus détaché
  (`tmp/release_n5.ps1`, journal `tmp/release_n5.log`) : 127 min 47 s (Bevy refait en release).
- Captures 13 h, vue l270 (`h5.sh`, `n7.py`) : `captures/nature-n5-2026-12-15/n5_avant_l270_v2.png` (exe de 20 h 04)
  et `n5_apres_l270_v2.png` (exe N5). Arbres, rochers, fougères identiques ; 1,2 % des pixels diffèrent de plus de 8
  (`n5_difference.png`) : herbe (vent) et bords des nuages seulement.
- Suite : attendre la consigne de Boss. Game branche le plugin dans le jeu avec ce sha.

## État au 2026-12-15 (vingt et unième relais) : N5 écrit SANS cargo, commit local `96487c72d` NON COMPILÉ, NON poussé

- Plan suivi : `nature_flux.rs` déplacé (git mv) dans `mcf_monde/src/rendu/nature.rs` (feature `rendu`) ;
  `mcf_vegetation` ajouté aux dépendances de `mcf_monde` (déjà dans l'arbre par `mcf_carte`) → `Cargo.lock` change
  au 1er build : le commiter.
- Interface (types publics, réexportés par `mcf_monde::rendu`) : `SourceNature` (`remplacer(Option<Instantane>)`,
  `retoucher(inst, zones)`), `Instantane { vegetation, obstacles, relief }`, `obstacles_de_carte(&mut Carte)`,
  `OeilNature` (composant ; `Transform` de la 1re entité marquée ; aucune = tout se retire), `CatalogueNature
  { modeles: HashMap<id, Result<chemin, raison>>, racine_assets }`, `ReglagesNature::selon(imposteurs,
  herbe_dense)` (+ `couches`, `taches_en_vol` 4 par défaut, budget, `couches_rendu`), `NatureSet`, sortie
  `NatureFlux::bilan()` / `manquants()` / `rendu()`, marqueur `PlanteNature`. Réglages changés = tout refait.
- `finish()` du plugin : rendu = `Assets<Mesh>`, `<StandardMaterial>`, `<MateriauMeteo>`, `<WorldAsset>` présents ;
  sinon tirage seul (chunks vivants sans entité), ni `aplatir` ni `cuire_imposteurs`.
- Éditeur : `nature_flux.rs` = branchement seul (`fournir` : instantané + pause geste + catalogue par
  `Modeles::chemin` ; `rapporter` : bilan → `Edition`) ; `CoupsNature` remplace `NatureFlux::coups` ;
  `calques::appliquer` range `PlanteNature` dans Décor / `COUCHE_3D` (pas d'observateur) ; la caméra 3D porte
  `OeilNature`. Différence voulue : l'œil = `Transform` de la caméra (une image de retard, suit la promenade et la
  conduite) au lieu de `camera::oeil(&orbite)`.
- Tests écrits (mcf_monde, `--features rendu`) : `plugin_sans_rendu_sans_panique`, `empreinte_de_poisson_identique`,
  `retouches_cumulees`, + anciens tests (réglages sur les 4 combinaisons).
- **Empreinte** : `EMPREINTE_AVANT_N5 = (0, 0)` à remplir. Fichier hors git
  `I:\cargo-cibles\nature-dev\n5_empreinte_avant.rs` = même carte d'essai pour l'ANCIEN code.

### Créneau N5 (ordre)
1. Worktree temporaire au commit `fe5daf39d` (`git worktree add I:\cargo-cibles\nature-dev\wt-avant fe5daf39d`),
   coller `n5_empreinte_avant.rs` dans `mod tests` de `nature_flux.rs`, puis depuis son `mcf/` :
   `cargo test -p mcf_editor --features remote,trajet --lib empreinte_avant_n5 -j 4 -- --nocapture`
   (CARGO_TARGET_DIR=I:\cargo-cibles\nature-dev). Noter la valeur, retirer le worktree.
2. Écrire la valeur dans `EMPREINTE_AVANT_N5` ; `cargo test -p mcf_monde --features rendu --lib nature -j 4`.
3. clippy `-p mcf_monde -p mcf_editor --all-targets` (features `rendu` / `remote,trajet`), corriger.
4. Captures avant / après : exe de `fe5daf39d` (déjà construit ?) puis release N5, même carte, même vue (`h1.sh`).
5. fmt, commit (Cargo.lock compris), rebase, `git push origin HEAD:main`, sha à Boss et Game.

## État au 2026-12-15 (vingtième relais) : créneau N4 fait, POUSSÉ (`main` = `d324a24be`) ; consigne suivante N5

- Les 3 commits « NON COMPILÉ » du 19e relais (`208399f7e`, `e54ce950c`, `59edb8b81`) SONT compilés et vérifiés :
  clippy `-p mcf_editor -p mcf_monde --all-targets` (features `remote,trajet`, lancé depuis `mcf/`) sans
  avertissement ; tests `passes_de_premier_niveau`, `une_tuile_par_image_apres_l_attente` (`-p mcf_monde
  --features rendu`), `herbe_dense_coupable_par_la_variable` verts ; release 9 min 05 s.
- `gpu_ms` fonctionne (Vulkan). Herbe, prairie à 13 h : herbe dense 3,33 ms GPU à 2 m / 4,06 ms à 15 m ;
  `MCF_HERBE_DENSE=0` (ancienne herbe en entités, 2 284 proches) 5,62 / 5,39 ms (`main_opaque_pass_3d` 1,69 au
  lieu de 0,45). L'herbe dense coûte MOINS que l'ancienne : elle reste, portée inchangée. Coût « herbe contre rien
  du tout » NON mesuré (pas d'option zéro herbe). `image_ms` ≈ 16 ms = plafond vers 60 Hz, sans valeur.
- Imposteurs (`MCF_IMPOSTEURS=1`), cuisson étalée : pire image 85 ms (1er lancement), 194,5 ms (2e lancement
  neuf) ; avant : 309 ms. Toujours > 50 ms. Pendant le pic : `gpu_ms` 2,3, `rendu.cpu_ms` 0,17 → le coût n'est PAS
  dans les passes GPU. 6 cuissons en parallèle (`cuissons 6`) = 6 paires de caméras actives = 12 vues + 6 atlas
  créés dans la même image. Pistes : une seule cuisson à la fois (file globale), puis préchauffer les pipelines
  (matériau sans éclairage + `MateriauNormales`) avant la 1re cuisson. Imposteurs : toujours COUPÉS par défaut.
  Une pose de forêt sans cuisson donne aussi un pic de 61 ms (`uniform_allocation`, `bin_unpacking`).
- 7 h : `d324a24be`, étalonnage 3° (−0,8 EV, temp 0,03, sat 1,12) et 10° (−0,35 EV, temp 0,02), `HALO_ECLAT`
  0,10 → 0,06. Courbe vue à l'écran par `MCF_ETALONNAGE` (`planche_7h_v1.png` : avant / après) : moins sépia,
  moins brûlé, ciel encore blanc près du soleil. `HALO_ECLAT` 0,06 NON vu : la release de contrôle a été tuée
  (mémoire basse, un `cargo test -p bevy_render -j 2` d'une autre session tournait). Point −2° (18 h 30) inchangé ;
  le point 3° touche aussi le coucher (17 h 30 : Aroun juge).
- 13 h en prairie : clair, fleurs lisibles (`planche_13h_prairie.png`). Rayons face au soleil bas : NON refaits.
- Scripts hors git : `heure.sh` passe par `lancer2.ps1` + `</dev/null` + `timeout` (bloquait avant) ; `h1.sh H NOM
  ETALONNAGE` (une vue l270) ; `n5.py poser` affiche cpu / gpu / passes.
- Suite : consigne N5 de Boss (plugin `McfNaturePlugin` générique hors de l'éditeur, pour le jeu).

## État au 2026-12-15 (dix-neuvième relais) : préparation SANS cargo, 3 commits locaux NON COMPILÉS, NON poussés

- `7ebc7a7f2` pont : `mcf.etat` → `mesures.rendu` = `cpu_ms`, `gpu_ms` (somme des passes de premier niveau,
  valeurs lissées), `triangles`, `passes_gpu_ms` (12 passes les plus chères, `[nom, ms]`). Le pont ajoute
  `RenderDiagnosticsPlugin` s'il manque ; agrégation = `mcf_bench::aggregate_render` / `gpu_par_passe` (feature
  `remote` → `dep:mcf_bench`, aucune crate nouvelle). Passe dont la dernière mesure a plus d'1 s de retard sur la
  plus récente : écartée (cuisson finie). `null` si aucun diagnostic `render/` (temps GPU : Vulkan / DX12 seulement).
- `828d2f6b1` imposteurs : cuisson étalée. Une paire de caméras (couleur + normales d'une tuile) active par image :
  tuile 0 jusqu'à textures + pipelines stables (`IMAGES_STABLES`), elle seule efface la sortie ; tuiles 1 à 7 une
  par image, sortie en `Load` (Bevy efface la sortie au 1er passage de l'image : `OutputColorAttachment`). 2 vues
  par image au lieu de 16. Calcul pur `etape` + test. RISQUE : si les 309 ms viennent de la compilation des
  pipelines (et pas des 16 vues), l'étalement ne suffit pas → regarder `passes_gpu_ms` et `rendu.cpu_ms` pendant
  la cuisson (`n5.py`), puis viser une pré-compilation.
- `dc338c8c6` herbe : `MCF_HERBE_DENSE=0` COUPE l'herbe dense (avant : la variable ne pouvait qu'activer, mesure
  « sans » impossible avec `HERBE_DENSE = true`). `1` active, autre : la constante.
- Scripts hors git mis à jour : `n6.py` (`releve` affiche `rendu` cpu / gpu / passes), `herbe.sh NOM 0|1` (mesures
  à 2 m et à 15 m).
- AU CRÉNEAU : clippy `-p mcf_editor -p mcf_monde` (features `remote,trajet`), tests ciblés
  (`une_tuile_par_image`, `herbe_dense_coupable`, `passes_de_premier_niveau`), build release `remote,trajet`, puis
  l'ordre de la consigne : (1) `herbe.sh avec 1` / `herbe.sh sans 0` → `gpu_ms` (> 2 ms d'écart → couper ou
  baisser la portée) ; (2) 7 h ; (3) 13 h prairie ; (4) rayons ; (5) `n5.py` avec `MCF_IMPOSTEURS=1` → pire image.

## État au 2026-12-15 (dix-huitième relais) : 2e créneau fait, POUSSÉ (`main` = `03b2fe947`)

- Étalonnage chaud par heure : `lumiere::ReglagesEtalonnage` + `etalonner` (exposition, température, teinte,
  saturation, contraste selon la hauteur du soleil) ; `rendu::EtalonnageDuCycle` (exige `ColorGrading`), posé par
  l'éditeur avec `NuitLisibleDuCycle`. `MCF_ETALONNAGE="h,ev,temp,teinte,sat,contraste;…"` règle la courbe à
  l'écran sans recompiler. Courbe réglée à l'écran : neutre sous −10°, −1,2 EV à −6° (18 h 30 d'équinoxe = −5,4°).
  Captures : `captures\nature-n4-2026-12-15\planche_heures_l270.png`, `planche_1830_fort.png` (avant / v1 / réglé),
  `planche_19h_rayons.png`. Les captures réglées viennent de la variable (mêmes valeurs que le code poussé, sauf
  −1,3 → −1,2 EV à −6° et neutre dès −10° au lieu de −14°) : exe NON refait après ce dernier réglage.
- Nuages dorés au coucher : `nuages::teinte_soleil_bas` (filtre de la lumière des nuages selon la hauteur), sans
  toucher `facteur_horizon`. Test `nuages_dores_au_coucher`. Effet à l'écran NON jugé (pas de capture dédiée).
- Rayons dans le voile : PAS vus. À 7 h face au soleil : halo doré dans la brume, pas de rayons nets.
- Imposteurs (`MCF_IMPOSTEURS=1`) : AUCUN DeviceLost, 6 imposteurs, forêt à 1 400 m et 2 000 m sans carrés noirs
  (`planche_imposteurs.png`), 16,5 ms. PIRE IMAGE pendant la cuisson : 309 ms. Restent COUPÉS par défaut (à-coup).
- Herbe dense : ACTIVE par défaut (`HERBE_DENSE = true`). Prairie : 16,9 ms avec / 16,4 ms sans (15 m de haut),
  33 552 touffes, 1 204 lots (`planche_herbe.png`). Vent : 2 captures prises, NON comparées.
- CORRECTION : mesures de ce créneau ≈ 16 ms partout = plafond vers 60 Hz, PAS un coût (Engine). Herbe « +0,5 ms »
  et imposteurs « 16,5 ms » NON mesurés. `MCF_TRAJET_SANS_VSYNC=1` met bien `AutoNoVsync` (trajet.rs:96) : cause du
  plafond inconnue (repli Fifo du pilote ? DWM pour la fenêtre hors écran ?). `vis` bas = élimination hors champ.
  Décision de Boss (b) : herbe dense RESTE active ; au prochain créneau, mesurer en PRIORITÉ le temps CPU / GPU
  (`RenderDiagnosticsPlugin`, lecture dans `mcf_bench/src/metrics.rs`) ; herbe > 2 ms → la couper ou baisser la
  portée tout de suite. Puis 7 h presque brûlé : baisser `HALO_ECLAT` et la température du lever (à l'écran avec
  `MCF_ETALONNAGE`) ; capture 13 h en prairie (13 h sombre sous les arbres : ombre de la couronne probable, déjà
  vue avant l'étalonnage). 17 h 30 : Aroun juge.
- Suite : à-coup de la cuisson des imposteurs (309 ms) ; rayons nets (densité du voile, `HALO_*`) ; 17 h 30 peut-être
  trop rouge (à juger par Aroun) ; vent de l'herbe (`mcf_meteo`).

## État au 2026-12-15 (dix-septième relais) : créneau fait, POUSSÉ (`main` = `513b6dcc2`)

- Compilé (release `remote,trajet`, 9 min 23 s), clippy propre (4 crates, `--all-targets`), tests verts :
  `mcf_vegetation` 31, `mcf_ambiance` 103, `mcf_monde` 120, éditeur `nature_flux` 10, `fonds_marins` 1,
  `portee_du_niveau_proche` 1, `brume_editeur` 6. Deux tests faux corrigés : gomme de l'herbe (texels de 4 m :
  seul le cœur de 2 m est vide à coup sûr), disque du soleil (sens de l'EV100).
- Empreinte de Poisson : `EMPREINTE_PEINTE_V1 = 2_087_383_282_803_311_780`, lue sur `7f6dd488d`, identique : preuve.
- Pop-in : promenade de 200 m (100 captures à 0,5 s, `captures\nature-n4-2026-12-15\planche_promenade.png`) :
  aucun arbre ne disparaît ; écart max entre deux images = 2 × la médiane (buisson dépassé). Sous l'eau
  (`planche_sous_eau.png`, 40 captures) : un poisson approche puis sort par le bord, sans disparition.
- `image_ms` (forêt de 1 km², 9 disques) : au sol 32,0 méd. (3 118 arbres proches) ; 200 m 30,5 ; midi + brume
  haute 30,5 ; 18 h 30 + brume 16,3 / sans brume 16,8. « Avant l'avance de 64 m » NON mesuré (même exe).
- Soleil : midi correct. 18 h 30 très pâle (laiteux, rose) AVEC et SANS brume haute : ce n'est pas le voile,
  c'est l'exposition / l'étalonnage par heure. Rayons dans le voile : NON vus (pas de capture face au soleil bas).
- Imposteurs et herbe dense : NON essayés à l'écran, poussés COUPÉS par défaut (`IMPOSTEURS`, `HERBE_DENSE` = false).
- Suite : étalonnage chaud par heure (Engine a libéré `lumiere.rs`, `rendu.rs`, `nuages.rs` ; lui écrire avant de
  toucher `intensite_environnement` ou `facteur_horizon`) ; 18 h 30 pâle ; nuages blancs au coucher ; essais
  imposteurs + herbe dense au prochain créneau. Scripts : `n6.py`, `lancer.ps1` dans `I:\cargo-cibles\nature-dev`
  (piège : `$(powershell lancer.ps1)` en bash bloque, lancer par l'outil PowerShell).

## État au 2026-12-15 (seizième relais) : point 3 (soleil, halo, voile) écrit SANS cargo (`1ad38fe99`, NON COMPILÉ)

- `mcf_ambiance::soleil` (nouveau, hors fichiers réservés) : `intensite_disque` (disque à 40 après exposition au
  lieu de ≈ 48 000 : lu dans `atmosphere/functions.wesl`, `sample_sun_radiance`) ; `HaloSoleil` (caméra) règle le
  `Bloom` : 0,05, + 0,10 face au soleil levé (cône 35°) ; `VoileDeJour` : `FogVolume` posé de jour (soleil > 0°,
  plein à 8°), qualité Haut seulement. 6 tests écrits (3 purs, 3 avec `App`).
- Éditeur : `brume_editeur::regler` pose `HaloSoleil` avec `CameraAmbiance` ; `brume_editeur::voile` (enregistré
  dans `conception/mod.rs`, PAS dans `heure.rs` réservé) : voile `air_humide` 400 × 45 m autour de la caméra si elle
  est à moins de 120 m du sol ; `fonds_marins` retire `HaloSoleil` sous l'eau et le rend à la sortie (`SousMarin::halo`).
- Au créneau, en plus des étapes N3 : `cargo test -p mcf_ambiance --lib -j 4 soleil`, `cargo test -p mcf_editor
  --features remote --bins -j 4 brume_editeur` ; clippy `-p mcf_ambiance` aussi. Captures : lever, midi, coucher
  (case « Brume haute qualité » cochée, cycle actif), forêt dans le voile face au soleil ; `image_ms` avec / sans
  le voile (2e marche de rayon). Régler `LUMINANCE_DISQUE`, `HALO_*`, `DENSITE_VOILE_REFERENCE` à l'écran.
- Reste du point 3 : étalonnage chaud par heure (« Vice City ») = APRÈS le sha du crépuscule d'Engine.

## État au 2026-12-15 (quinzième relais) : pop-in corrigé SANS cargo (`f4823a520`, NON COMPILÉ)

- Arbres, cause lue dans le code (pas mesurée) : le flux proche entrait au moment exact où la plante la plus proche
  du chunk passait sous 60 m (fin de la 1re bande) ; le lot (bande 60 m +) la cachait déjà, l'entité arrivait 1 à
  N images plus tard (tâches, budget de 1 ms partagé, lots lointains servis AVANT le proche). Correction :
  `AVANCE_PRES_M = 64` dans `portee_pres` ; étape « niveau proche » avant « lots » dans `suivre`. Coût à mesurer :
  ~2× plus d'entités proches (rayon ~220 m au lieu de ~155 m) : `image_ms` avant / après au créneau.
- Poissons, cause lue : `fonds_marins::peupler` détruisait TOUTE la vie marine à chaque cellule de 32 m et les bancs
  suivaient le rang `i % 8` dans la fenêtre (ils changeaient d'herbier). Correction : cellules gardées
  (`Local<Peuple>`), banc par hachage `bruit(x, z, k + 200) < 1/8`. Reste possible : poisson caché quand le fond
  est à moins de 1 m sous la surface (`animer`), bord de fenêtre à 64-96 m (brume sous l'eau, à vérifier).
- Au créneau, ajouter aux étapes N3 : `cargo test -p mcf_editor --features remote --bins -j 4 fonds_marins` et
  `portee_du_niveau_proche`, puis essai promenade 200 m en forêt (captures toutes les 0,5 s) et sous l'eau.

Consigne précédente, toujours ouverte : C-2026-12-15-N3 (nature de loin). N2 ACCEPTÉ par Boss (15/12). Spec N3 :
`mcf/docs/streaming-bati.md`, section « Clients du streaming : végétation » (écrite, étapes N3-1 à N3-4).
Worktree : `G:\MCF-Engine-wt\nature`, branche locale `nature/n1` (base `origin/main` c00851821). Ne jamais changer
la branche de `G:\MCF-Engine` (Codex et d'autres sessions y travaillent).

## État au 2026-12-15 (quatorzième relais) : V5 herbe dense ÉCRITE SANS cargo, commits locaux NON poussés

- Commits locaux (après `7f6dd488d`, une cuisson à la fois), tous NON COMPILÉS : `11e6ef1cd` (`mcf_vegetation` :
  `evaluer` coupé en tirage + `retenir`, ordre des tirages gardé ; `Generateur::generer_grille` + test
  `herbe_dense_en_grille`), `fb2a872e1` (`mcf_monde::rendu::instances` : `MateriauLointain::vent`, `bande_englobante`,
  `balancement` dans `instances.wesl` avec `globals.time`), `cfb6a6abb` + `f2fbbf375` (`nature_flux` : herbe dense,
  tests `tuiles_d_herbe_dense`, `densite_et_vue_de_l_herbe_dense`). `rustfmt` passé sur les 4 fichiers (syntaxe lue).
- Coupée par défaut : `HERBE_DENSE = false` ; essai par `MCF_HERBE_DENSE=1`. Détail et écarts v1 à valider par Boss :
  `streaming-bati.md`, section « Herbe (V5) » (touffes tirées sur le CPU, pas de lecture de `mcf_meteo` pour le vent).
- Risques au créneau : WESL (`mesh_view_bindings::{view, globals}` dans un import imbriqué ; `var monde`) ;
  `const _` de la tuile ; le refactor de `evaluer` doit garder les tests de `mcf_vegetation` verts (même sortie).

## État au 2026-12-15 (treizième relais) : créneau fait — 2 défauts des imposteurs corrigés, DeviceLost restant

- Poussé sur `main` : `b021e95f3` (essai `MCF_IMPOSTEURS=1` / `MCF_IMPOSTEUR_PNG`) et `30b93b9bf` (corrections).
  `IMPOSTEURS = false` par défaut : aucun effet sans la variable.
- Corrigé : (1) `imposteurs_normales.wesl` ne compilait pas (`alpha_discard` à 3 arguments dans ce Bevy : `flags`,
  `alpha_cutoff`, couleur) ; (2) caméras de cuisson : `output_mode: Write { clear_color: Custom(NONE) }`. Sans cela,
  l'upscaling efface l'atlas au 1er passage avec la `ClearColor` opaque de l'app : cause probable des carrés noirs.
- **Défaut restant** : avec `MCF_IMPOSTEURS=1`, perte du GPU (`DeviceLost`) ~2 s après le début des 6 cuissons, puis
  plantage. 2 essais, même résultat. Aucun atlas relu. Piste NON MESURÉE : 6 × 16 = 96 caméras, chacune avec ses
  cascades d'ombre (nouveau moteur `f8713c00e`). À faire sans cargo : une cuisson à la fois ; caméras de cuisson
  sans ombres (chercher le composant de Bevy qui coupe les cascades d'une vue, ou lumières hors des calques 29/30).
- Ombres des arbres (`f8713c00e`, sans imposteurs) : nettes à 60 m ; aucune visible au sol à 200 m de biais.
  Captures : `I:\Aa_MCF_Studio\orchestre\captures\nature-n3-imposteurs-2026-12-15\`.
- Build release : 10 min 23 s (-j 4) ; une relance à -j 2 : 13 min 47 s (1 arrêt mémoire du -j 4).

## État au 2026-12-15 (douzième relais) : créneau fait — compilé, essayé, NON poussé (défaut des imposteurs)

- Rebase sur `841b66b48` (conflit `rendu/mod.rs` réglé). fmt : rien. clippy `-p mcf_monde -p mcf_editor
  --features remote,trajet` : propre. Tests : `mcf_monde --lib` 120 ok ; `mcf_editor --features remote --bins`
  191 ok (2e essai à `-j 2`, le 1er arrêté pour mémoire). Build release `remote,trajet` `-j 4` : 7 min 43 s.
- Essai (copie `essai-carte`, bâtiments en blocs : modèles absents du worktree ; forêt gommée puis repeinte
  `campagne`, 9 × 300 m, centre (−870, −1140)). Captures : `I:\Aa_MCF_Studio\orchestre\captures\nature-n3-creneau-2026-12-15\`.
  - `image_ms` médiane sans → avec forêt : 200 m 27,5 → 29,9 ; 900 m 26,9 → 31,2 ; 1 400 m 27,5 → 30,7 ;
    2 000 m 27,8 → 31,7 ; près (25 m) 32,0.
  - Couronne (luminance des pixels à vert dominant) : près 38,6 ; 200 m de biais 31,1 (**81 %**, critère 85 % NON
    atteint, 70 % avant) ; 200 m de dessus 30,9 (80 %, ≈ 52 % avant). Bandes à 200 m : 35,2 / 32,1 / 30,1 / 27,4
    (du fond vers le bas) : pas de saut net à la frontière entités / lots.
  - **Imposteurs : DÉFAUT VISIBLE**. À 1 400 m et 2 000 m, la forêt lointaine = carrés presque noirs (quads
    opaques, sans découpe ni couleur). Piste : atlas de cuisson vide ou noir (risque noté au onzième relais).
    `imposteurs` = 6, `cuissons` = 0 après la cuisson.
  - Pire image pendant la cuisson : NON mesurée proprement (voir défaut du flux ci-dessous ; la cuisson a eu lieu
    hors relevé). Pire image vue ensuite : 46,2 ms. Pose de la forêt : une image de 165,5 ms.
  - Scintillement à 1 400 m (6 captures, zone de la forêt) : 0,35 % des pixels changent de plus de 24.
  - Ombres au sol (info pour Engine) : à 200 m, arbres sans ombre visible sur le terrain, comme Engine l'a vu.
- **Défaut du flux (existait avant N3)** : `Index::construire` (`mcf_monde/src/flux.rs:59`) donne toujours la
  version 1. Après gomme + pose sans bouger la caméra, `Flux::mettre_a_jour` ne recalcule rien : la forêt
  n'apparaît qu'au prochain changement de chunk de l'œil. Correction simple : version unique par construction.

## État au 2026-12-15 (onzième relais) : critère (1) et N3-3 écrits SANS cargo, commits locaux NON poussés

Décision de Boss pour (1) : garder les ombres de la canopée ; normales « sphériques » (70 % vers l'extérieur de la
couronne), calculées une fois à l'aplatissement, pour les entités ET les lots ; même chemin d'éclairage ; pas de
lumière ajoutée. Critère : à 200 m de biais, luminance de couronne ≥ 85 % de celle de près ; pas de saut de teinte
à la frontière entités / lots.
- (1) `mcf_monde::rendu::feuillage` (centre de couronne, mélange, tests) ; `aplatir` copie les maillages du
  feuillage avec ces normales ; `preparer_materiau_feuillage` : transmission 0,4, deux faces SANS retournement
  (`double_sided = false`, `cull_mode = None`), sans carte de normales / occlusion / métal-rugosité en texture.
  Lots : `MateriauLointain::retourner_normale` (uniforme `params2.z`).
- N3-3 : voir la ligne N3-3 de `streaming-bati.md`. Bilan : `imposteurs` (cuits) et `cuissons` (clé `nature`).
Risques au créneau : WESL (`@if(!IMPOSTEUR)` sur des fonctions, `pbr_input_from_standard_material` dans
l'extension des normales) ; caméras de cuisson (effacement par la 1re caméra seulement, viewports sur une image) ;
`centre_meteo` prend la 1re caméra 3D si aucune `CameraMeteo` (l'éditeur en a une) ; la cuisson voit-elle bien
les textures (sinon atlas vide : lots invisibles au-delà de 1 000 m).

## État au 2026-12-15 (dixième relais) : créneau N3 fait — compilé, testé, essayé à l'écran, poussé

- Compilation : 1 erreur (`ShaderDefVal` : `bevy::shader`), fonction morte `bati::retirer` retirée, `as_chunks`.
  Clippy propre (`mcf_monde`, `mcf_editor --features remote` et `remote,trajet`). Tests : `mcf_monde --lib` 120 ok,
  `mcf_editor --features remote --bins` 191 ok.
- Ajouts : `mcf.etat` → `mesures.entites_maillees` / `entites_maillees_visibles` ; `MCF_TRAJET_SANS_VSYNC=1` agit
  aussi sans `MCF_TRAJET` (exe construit avec `--features remote,trajet`).
- Passe des lots avant l'opaque : ciel et effacement CORRECTS à l'écran (aucune correction nécessaire).
- Mesure (exe release `remote,trajet`, sans vsync, RTX 3060 Ti, copie `essai-carte`, forêt `campagne` 9 × 300 m
  centrée sur (−870, −1140), médiane de 10 relevés de `image_ms`) :

  | Vue | image_ms sans forêt | image_ms avec forêt | entités maillées (vis.) sans → avec | arbres : proches / lots / inst. lots |
  |---|---|---|---|---|
  | 200 m | 32,0 | 34,5 | 10 802 (10 781) → 15 746 (10 784) | 1 442 / 2 060 / 26 904 |
  | 900 m | 32,4 | 34,3 | 10 807 (10 780) → 11 023 (10 780) | 58 / 1 520 / 21 088 |
  | près (25 m) | — | 36,6 | → 14 994 (11 045) | 924 / 2 060 / 26 904 |

  Buissons à 200 m : 1 574 proches, 318 lots, 12 549 inst. ; herbe : 1 921 entités proches, 0 lot.
  Temps GPU : non mesuré (le pont ne le donne pas). Le fond de 32 ms vient de la carte (10 800 entités du bâti).
- RVB de couronne (pixels à vert dominant, même méthode pour toutes) : de près 28/38/9 (réf. N2 `chene_pres_t04`
  27/37/9 par cette méthode) ; 200 m de biais 20/26/10 (≈ 70 % de la luminance de près) ; 200 m de dessus 17/22/6.
  Par bande d'image à 200 m : lots du fond 25/31/16, entités proches du bas 16/21/5. **Critère (1) NON atteint** :
  le sombre vient des entités proches vues de dessus (ombres de la canopée), pas des lots ni des mipmaps.
- 900 m : forêt visible ; sa moitié lointaine (≈ 1 100 à 1 400 m de l'œil) s'efface en tramage (fin de la
  dernière bande des lots). 1 400 m : plus aucun arbre. → N3-3 (imposteurs).
- Captures : `I:\Aa_MCF_Studio\orchestre\captures\nature-n3-2026-12-15\` (sans_foret_*, chene_pres, foret_200m,
  foret_200m_dessus, foret_900m, foret_1400m). Scripts hors git : scratchpad de la session (n3.py, rvb.py).

## État au 2026-12-15 (neuvième relais) : rendu de N3-2 refait selon Boss, SANS cargo, commit local NON poussé

Fait (décision de Boss ci-dessous), aucun cargo (Engine a le PC) ; seul `rustfmt` a tourné sur les fichiers touchés :
- `mcf_monde::rendu::instances` (+ `instances.wesl`, embarqué) : `LotInstances` (maillage, `MateriauLointain`,
  instances en octets : 3 lignes de la pose monde + bande `VisibilityRange`), classe de visibilité à elle (calques,
  `Aabb`, `portee_lot` = chunk entier hors bande sauté). Monde de rendu : tampon d'instances par lot (gardé tant que
  le lot vit), groupe matériau refait à chaque image (mipmaps), pipeline = `MeshPipeline::specialize` + shader maison
  (groupe 2 vide, matériau en groupe 3, instances aux emplacements 8 à 11). Dessin : système `Core3d` dans
  `MainPass`, AVANT `main_opaque_pass_3d`, même cible et même profondeur : la passe du ciel (`render_sky`, après
  l'opaque) pose la perspective aérienne sur les lots. Fragment : `apply_pbr_lighting` + brouillard, transmission
  diffuse, tramage du fondu identique à celui de Bevy. Pas d'ombre, pas de normal map, pas de météo sur les lots.
- `nature_flux.rs` : `Aplatis` (scène chargée une fois dans un gabarit caché, lue par l'observateur `aplatir`, puis
  retirée ; `-col` écartés ; matériau météo par `materiau_objet`, feuillage = transmission 0,4) ; `morceaux` (vue
  d'une plante coupée à la fin de la 1re bande : avant = entités, après = lots) ; flux proche par couche
  (`Reglage::portee_pres`, arbres ≈ 157 m) ; étape 5 = lots, étape 6 = entités proches (le plus proche d'abord),
  même budget. `preparer_plante`, `PlanteNature` et `nature::preparer_feuillage` retirés. Bilan : `lots`,
  `instances_lots`, `entites_proches` par couche, `modeles` (clé `nature` de `etat`, panneau Nature).
Risques au créneau : compilation (API Bevy 0.20 lues dans le code, jamais compilées) ; shader WESL (imports
`bevy_pbr::render::…`, `@if` sur les attributs) ; passe avant l'opaque (le 1er usage de la cible fait l'effacement :
à vérifier à l'écran, ciel compris) ; lot vide si la texture n'est pas encore au GPU (attente voulue).

## État au 2026-12-15 (huitième relais) : N3-1 et N3-2 écrits SANS cargo, commits locaux NON poussés

Engine avait le PC : aucun cargo. Deux commits sur `nature/n1`, pas sur `main` (code jamais compilé) :
- N3-1 `4d2a3481a` : `mcf_monde::rendu::mipmaps_decoupe` (couleur moyennée avec l'alpha pour poids ; alpha de
  chaque niveau rééchelonné pour garder la couverture du niveau 0). `mipmaps_modeles` l'applique à la texture de
  couleur de tout matériau `AlphaMode::Mask` (StandardMaterial ou météo) ; image faite sans seuil puis prise par un
  matériau à découpe = refaite depuis le niveau 0 ; compteur `nb_decoupe`. Les textures des plantes avaient DÉJÀ des
  mipmaps (dossier `bibliotheque` dans `DossiersModeles`), mais en moyenne simple : alpha sous le seuil au loin
  (couronne creuse) et texels transparents noirs dans la couleur (couronne sombre). Piste non mesurée.
- N3-2 (commit suivant) : `conception/nature_flux.rs` remplace l'aperçu N1 (retiré de `nature.rs`). Un `Flux<Chunk>`
  par couche (Forêt → arbres 1 000 m, Maquis → buissons 300 m, Herbe → 80 m sans ombre), index = chunks des cellules
  peintes et voisines ; tâche de fond par chunk (2 en vol), création ≤ 1 ms et ≤ 2 000 entités par image, une entité
  par plante et par niveau présent (`_LOD1.glb`, `_LOD2.glb`, sinon bande du niveau précédent),
  `VisibilityRange` par `mcf_monde::rendu::portees_bandes` (rendue publique). Pinceau : chunks du disque + 64 m
  refaits ; autre changement : tous. Observateurs globaux `preparer_plante` et `preparer_feuillage` (filtre
  `PlanteNature`). Bilan `Edition::nature_flux` : panneau Nature + `etat` du pont (clé `nature`).
Risques à voir au créneau : erreurs de compilation (rien n'a tourné), nombre d'entités (1 scène glTF par plante et
par niveau : à mesurer), rendu de `bandes_niveaux` avec un modèle sans LOD (une seule bande 0 à 1 000 m).

### Décision de Boss (15/12, après N3-2) : refaire le rendu de N3-2 AVANT le créneau (sans cargo) — FAIT (neuvième relais)
Profil d'Engine : l'extraction de rendu de Bevy coûte déjà ~70 ms pour 10 800 entités maillées. Une scène glTF par
plante et par niveau ne tient pas. Ordre :
1. Jamais de scène glTF (arbre d'entités) par plante. Aplatir chaque modèle UNE fois : liste
   `(Handle<Mesh>, Handle<Material>)` par niveau de détail.
2. LOD0 (< ~80-120 m) : une entité par primitive (Mesh3d + matériau partagé) : batch automatique de Bevy.
3. LOD1 / LOD2 et imposteurs : UNE entité par chunk et par (maillage, matériau), tampon d'instances (position,
   rotation, échelle) dessiné en un appel : pipeline d'instanciation maison (modèle : exemple Bevy
   `custom_shader_instancing`). Cœur de V4.
4. Ombres : LOD0 seulement ; herbe et buissons sans ombre au-delà de la 1re cascade (`NotShadowCaster`). Engine
   règle la portée des cascades (1 200 m dans l'éditeur).
Mesure obligatoire au créneau : nombre d'entités maillées avec et sans forêt, et images/s. Nature passe après Engine.
Ce qui reste valable dans N3-2 : flux par couche, index des chunks, tâches de fond, pinceau, bilan, `bandes_niveaux`
(à revoir : bandes par entité de chunk), `chemin_lod`. À remplacer : `suivre` étape 5 (création) et `preparer_plante`.

## État au 2026-12-15 (septième relais) : N2 fait, poussé sur `main`

Créneau seul du 15/12 : clippy + tests (mcf_editor 183, mcf_meteo 10) verts, build release remote, essai sur la
copie de carte. Corrigé pendant l'essai :
- `567b07661` : panique wgpu au lancement (`poser_image` écrivait 2 octets dans l'image par défaut de Bevy, 1 × 1
  RGBA8) ; test `poser_image_ne_touche_pas_l_image_par_defaut`.
- `6cac13d44` : transmission du feuillage fixée à 0,4 (réglage d'essai retiré ; couronne RVB 30/37/13 à 0,4,
  27/33/12 à 0,6, 28/35/14 sans ombre reçue) ; pente de la neige d'altitude prise sur la normale géométrique
  (la normale du sol de biome faisait un bord de neige en hachures).
Shader météo : compile au lancement (journal sans erreur). Mesure (vue forêt 200 m, 10 relevés `image_ms`) :
37,3 / 38,9 / 123,1 ms (min / méd. / max ; le max = à-coup de chargement) ; pas de temps GPU au pont.
Captures `_v2` + `planche_n2_avant_apres.png` dans `I:\Aa_MCF_Studio\orchestre\captures\nature-n1-2026-12-15\`.
Points : P1 forêt (−870, −1140), P2 désert (4000, −9000), P3 sommet (−5392, 5972), altitude max 1655 m.

Historique (sixième relais) : code N2 écrit avant le créneau :
- `1bd71e217` : (1) panneau Nature : plantes sans modèle comptées, modèle + chemin attendu listés
  (`decor::Modeles::attendu`, test `modele_manquant_dit_le_chemin_attendu`) ; (2) feuillage (découpe alpha + double
  face) : `diffuse_transmission` 0,4 (`nature::preparer_feuillage`, StandardMaterial ET matériau météo).
- `dffae2e75` : (3) sols des biomes : `conception/sol_biome.rs` (table biome → 2 couches, image 4 m/texel par tuile,
  signature par tuile), branché dans `sol_peint.rs` ; (4) neige : plaques larges + seuil lissé, neige PBR
  (snow_02 / 01 / 05) projetée dessus et de côté sur TOUT le terrain (matériaux de base équipés dans
  `poser_materiaux`), moins sur pente raide, bord de fonte mouillé. `COUCHES_SOL` 16 → 20, `SOLS_BIOME` = 8,
  binding 115 `carte_biomes`, `UniformesSol` + `biomes`, `sols_biome`, `neige` (WGSL aligné, `plan_peint.wesl` 20).
  12 textures JPEG dans `assets/textures/sol/<clé>/` (SOURCES.md). Le jeu garde 8 couches : rien d'actif chez lui.

Analyse des arbres sombres (mesure, pas de cargo) : Blender multiplie aussi COLOR_0 (importeur glTF 5.2) → même
albédo ; feuille du chêne ≈ (0,06 ; 0,09 ; 0,01) linéaire après couleur de sommet ; sur la capture N1 le feuillage
reçoit ≈ 3 fois moins de lumière que le sol. Shader météo neutre par beau temps. Pistes : transmission (faite),
ombres portées des feuilles sur elles-mêmes (variante `sans_ombre` à comparer au créneau).

## Prochaine action (N3)

**Après le quatorzième relais** — Boss a ACCEPTÉ les 3 écarts v1 de V5 (15/12), avec 3 conditions : (1) preuve que
la sortie de Poisson est EXACTEMENT celle d'avant ; (2) `image_ms` avec / sans herbe dans le compte rendu, et si
l'herbe coûte > 2 ms : regrouper par anneau ou baisser la portée AVANT de pousser ; (3) vent de `mcf_meteo` = étape
suivante (notée dans la spec). Ordre des créneaux : CI prod du jeu → release du jeu (Boss) → Engine (E3 étape 0) →
Nature. Attendre le signal. Au créneau, dans l'ordre :
0. Condition (1) : test `tests::empreinte_peinte_avec_neige` (`mcf_vegetation`, commit après `723e6658b`), constante
   `EMPREINTE_PEINTE_V1 = 0` à remplir. Procédure : `git worktree add I:\cargo-cibles\nature-dev\ancien 7f6dd488d`,
   y copier `mcf/crates/mcf_vegetation/src/tests.rs` du worktree nature, `cargo test -p mcf_vegetation --lib -j 4
   empreinte_peinte -- --nocapture` (CARGO_TARGET_DIR partagé ; crate sans Bevy, court) : lire la valeur imprimée
   (l'assertion échoue, c'est normal), la mettre dans la constante, puis `git worktree remove --force` le dossier.
   Dans le worktree nature, le même test doit alors passer : preuve. `empreinte_de_reference` (zones) doit aussi
   passer.
1. `cargo fmt` (déjà fait par `rustfmt`), clippy `-p mcf_vegetation -p mcf_monde -p mcf_editor --features remote,trajet
   -j 4` ; tests ciblés : `cargo test -p mcf_vegetation --lib -j 4` (sortie de Poisson inchangée + grille),
   `cargo test -p mcf_monde --lib -j 4 instances`, `cargo test -p mcf_editor --features remote --bins -j 4 nature_flux`.
2. Build release `--features remote,trajet -j 4`.
3. Essai imposteurs (`MCF_IMPOSTEURS=1`, `MCF_IMPOSTEUR_PNG=I:\cargo-cibles\nature-dev\atlas`) comme prévu ci-dessous.
4. Essai herbe dense : `MCF_HERBE_DENSE=1`, copie `essai-carte`, peindre `prairie` (pas `campagne` seule : son
   herbe est clairsemée), vue de près (2 m et 15 m de haut) et à 60 m ; captures avec vent (2 captures à 1 s) ;
   `image_ms` avec / sans la variable ; clé `nature` de `etat` (herbe : tuiles, lots, instances).
5. Push des commits bons, « créneau rendu » + chiffres bruts à Boss.

**Après le treizième relais** — décision de Boss : une cuisson à la fois, vues de cuisson sans ombres ni passes
globales, limite de vues par image. FAIT sans cargo (commit local NON COMPILÉ, NON poussé) :
`nature_flux::CUISSONS_SIMULTANEES = 1` (16 vues de cuisson au plus par image, au lieu de 6 × 16 = 96).
Lu dans le code (pas mesuré) : le soleil est sur les calques `[0, COUCHE_3D]` (`conception/mod.rs:861`) et Bevy
crée les cascades d'une vue seulement si les calques se croisent (`bevy_pbr/src/render/light.rs:1464` et `:1899`) :
les vues de cuisson (calques 29 / 30) n'ont donc NI ombres NI soleil. Les lots (`instances.rs:458`) suivent la
visibilité de chaque vue : rien dans les vues de cuisson. Si le `DeviceLost` reste avec une cuisson : essayer sans
`MCF_IMPOSTEUR_PNG` (relecture), puis l'atlas couleur seul (8 vues), pour isoler la cause.
Ensuite (consigne de Boss) : V5 herbe dense, préparation SANS compiler. Puis au créneau de Boss : clippy, build release `remote,trajet`, essai avec `MCF_IMPOSTEURS=1` et
`MCF_IMPOSTEUR_PNG=I:\cargo-cibles\nature-dev\atlas`, lire les atlas, forêt à 1 400 m et 2 000 m. Script :
`python -I I:\cargo-cibles\nature-dev\n5.py gomme|poser|avec|scintille`.

**Après le douzième relais** — décision de Boss (C) : pousser ce qui est bon, imposteurs COUPÉS.
Fait sans cargo (commit `4ce8b4604`) : `nature_flux::IMPOSTEURS = false` (arbres : 3 bandes, portée 1 000 m, comme
avant N3-3 ; les tests de bandes lisent `BANDES_ARBRES`, 4 bandes) ; `Index::construire` : version unique (compteur
atomique, pas de 2^32). Créneau COURT (après le message d'Engine « essai des ombres lancé ») : `cargo clippy -p mcf_monde
-p mcf_editor --features remote -j 2`, puis `git fetch` + rebase + `git push origin HEAD:main`.
Ensuite (sans cargo) : cause des imposteurs noirs. Constat : carrés ENTIERS (alpha ≥ 0,5 sur toute la tuile) et
sombres. Pistes : (a) atlas pas effacé (clear seulement par la caméra k = 0 ; caméras k > 0 en `ClearColorConfig::None`
sur des textures principales partagées ?) ; (b) atlas `Rgba8Unorm` + vue sRGB : format écrit par la caméra ;
(c) passes globales (lots, ciel) dessinées dans les vues de cuisson ; (d) éclairage noir par des normales mal décodées.
Méthode : option d'essai qui relit l'atlas cuit, AVANT toute correction. ÉCRITE SANS cargo (commit local après
`6248e5940`, NON poussé) : `MCF_IMPOSTEURS=1` (active la 4e bande à l'essai) et `MCF_IMPOSTEUR_PNG=<dossier>`
(fin de cuisson : `imposteur_<rang>_couleur|normales.ppm` + `.pgm` alpha ; atlas en `COPY_SRC`). Au créneau :
clippy, build release, essai forêt à 1 400 m avec les 2 variables, ouvrir les atlas : vide (alpha 0) / plein opaque /
arbres visibles → choisir la piste (a) à (d).
(Ancien texte, après le onzième relais :) AU CRÉNEAU (signal de Boss, Nature après Engine) : fmt, clippy, tests, build release
`remote,trajet`, essai : peindre la forêt à neuf (la copie de carte garde l'ancienne palette à 1 500 m), RVB à
200 m de biais (≥ 85 % de la luminance de près) et à la frontière ~157 m, forêt à 900 m, 1 400 m et 2 000 m,
`image_ms` avant / après, `imposteurs` / `cuissons`, PIRE IMAGE pendant la cuisson (`image_ms_pire`, relevés
rapides juste après la pose : demande de Boss, le jeu cuit au premier besoin), scintillement à 1 400 m, puis push. (Ancien texte : attendre la décision de Boss sur le critère (1) (pistes : ombre de la canopée plus
claire ou sans ombre propre au loin des entités, même éclairage entités / lots, normales du feuillage vers le haut).
Puis N3-3 (imposteurs, arbres de 1 100 m à 2 000 m). Lancement de l'essai : exe `I:\cargo-cibles\nature-dev\release`
avec `LOCALAPPDATA=I:\cargo-cibles\nature-dev\profil`, `MCF_TRAJET_SANS_VSYNC=1`,
`BEVY_ASSET_ROOT=<worktree>\mcf\crates\mcf_editor`, arguments `--remote I:\cargo-cibles\nature-dev\essai-carte`.


Consigne N3 (Boss, ordre) : (1) forêt à 200 m trop sombre (couronne presque noire vue d'en haut ; critère : teinte
moyenne de couronne à 200 m proche de celle de près) ; (2) V4 arbres au loin sur `flux` (LOD1 / LOD2, imposteurs
8 angles au-delà de ~300 m ; critère : forêt visible à 900 m et à 2 km, sans trou ni saut) ; (3) V5 herbe dense de
près. Mesures : images/s avant / après (forêt 200 m et 900 m) + compteur d'instances.
Créneau : AUCUN cargo, Engine a le PC (matériaux météo + ombres) ; Boss redonne le PC après lui.
1. Fait : section de spec ; N3-1, N3-2 et son rendu refait (lots instanciés) écrits sans compiler, commits locaux.
   AU CRÉNEAU (signal de Boss « Nature : créneau seul »), dans l'ordre :
   `cargo fmt` des 2 crates, `cargo clippy -p mcf_monde -p mcf_editor --features remote -j 4`, tests
   (`cargo test -p mcf_monde --lib -j 4` ; `cargo test -p mcf_editor --features remote --bins -j 4`), build release
   remote, essai forêt 200 m / 900 m (RVB de couronne, `image_ms`, clé `nature` de `etat` : entités proches, lots,
   instances ; mesure avec et sans forêt), puis rebase + push
   `HEAD:main`. Ensuite N3-3 (imposteurs, arbres à 2 000 m).
2. N3-1, piste forte NON MESURÉE : Bevy ne calcule pas de mipmaps pour les images glTF ; l'éditeur en calcule
   seulement pour ses PNG (`conception/textures.rs`, code partagé `mcf_monde::rendu::mipmaps`). Feuillage : mipmaps
   avec couverture alpha conservée (rééchelle de l'alpha par niveau pour garder la part > seuil du niveau 0), sur
   les images des matériaux `est_feuillage` (`nature::preparer_feuillage`). Autres pistes : normales des cartes vues
   de dessus, ombres de la canopée (cascade lointaine). Mesure : RVB de couronne de près / à 200 m
   (`chene_pres_t04_v2` : 30/37/13).
3. N3-2 : client `flux` (arbres, buissons) ; LOD `<nom>_LOD1.glb` / `_LOD2.glb` (présents pour les arbres RTL).
   Commandes (dans `mcf/`, `CARGO_TARGET_DIR=I:\cargo-cibles\nature-dev`) : `cargo test -p mcf_editor --features
   remote --bins -j 4` (pas `--lib`) ; fmt par crate (`cargo fmt -p <crate> -- --config-path rustfmt.toml`).
   Client du pont (hors git) : `python -I I:\cargo-cibles\nature-dev\essai_n2.py`
   (`scenario -870 -1140 4000 -9000 -5392 5972 1655`) ; 1re capture après la pose : attendre ~8 s.
Reste N2 non fait : couche d'herbe du biome visible de près (strate herbe à 900/ha seulement : à juger à l'écran ;
vraie herbe dense = V5 GPU). Alpha des feuilles au loin (mipmaps) non traité.
Gardé de côté : herbe GPU (V5), arbres loin (V4) via `flux` ; temps GPU au pont ; actions `nature` / `neige` /
`etape` dans `mcf_mcp` ; reste du § 12. Streaming : `mcf/docs/streaming-bati.md`, section « Clients du streaming : végétation ».
Pour Engine (jeu) : sols de biome et neige PBR à brancher dans `mcf_monde::rendu::revetement` (tableaux à 20
couches + `sol_biome::completer` / `image`, à déplacer dans `mcf_monde`).

## Plan des captures (pont distant, outils MCP `mcf-engine`)

Carte : une **copie** de la carte de test dans le bac à sable de la session, jamais la carte d'Aroun ; jamais
`enregistrer`. Biomes des palettes : `campagne`, `prairie`, `bord_de_route`, `desert`, `montagne`.

1. `etat` → bornes, altitudes min / max. Choisir P1 (plaine), P2 (zone sèche, loin de P1), P3 (sommet, altitude max).
2. `commande etape {nom: "Nature"}`.
3. Pinceau : `camera` 3D sur P1, `commande nature {biome: "campagne", centre: P1, rayon_m: 60}`, `capture 3d`.
4. Forêt 1 km² : 9 coups `nature {biome: "campagne", rayon_m: 300}` sur une grille 3 × 3 au pas de 333 m centrée
   sur P1 (un disque de 300 m couvre un carré de 333 m). Noter l'heure du 1er coup et de la capture → durée
   (< 60 s visé). `camera` en hauteur, `capture 3d` et `capture plan`.
5. Désert : `nature {biome: "desert", centre: P2, rayon_m: 300}`, `camera` sur P2, `capture 3d`.
6. Sommet enneigé : `neige {altitude_debut_m: altitude max − 150, fondu_m: 60, pente_max: 1.0}`,
   `nature {biome: "montagne", centre: P3, rayon_m: 300}`, `camera` vers P3, `capture 3d`.
7. Mesure : `etat` 10 fois (une par seconde) vue 3D sur la forêt, aperçu actif → `image_ms` brut (min, médiane,
   max) ; images/s = 1000 / image_ms. **Le pont ne donne pas le temps GPU** : le dire tel quel dans le compte rendu
   (pas de mesure GPU sans un outil en plus). Boss (15/12) : OK ainsi ; si c'est rapide pendant le créneau,
   exposer le temps GPU par passe au pont (`RenderDiagnosticsPlugin`, lecture déjà faite dans
   `mcf_bench/src/metrics.rs`, à réutiliser), sinon le noter comme suite.
8. Fermer l'éditeur par son PID, sans enregistrer.
Hors Nature : neige dans le jeu (`mcf_monde` revetement.rs) → Engine, après E3.

## Décisions prises (Aroun délègue, consigne N1)

- Image de densité à 4 m par texel, tuiles de 64 m ; binaire à part (`nature/<id>.densite`) : un JSON de toute la
  carte peinte dépasserait la borne de 16 Mio de `vegetation.json`.
- Densité globale appliquée **après** l'espacement (sinon le curseur n'a presque pas d'effet sur une forêt).
- Palette copiée dans la carte à la pose : le client et le serveur n'ont pas besoin des palettes de l'éditeur.
- `NeigeAltitude` vit dans `vegetation.json` (champ `neige`) : un seul réglage pour le shader et le générateur.
- Catalogue : seulement les modèles des palettes (règle « copier seulement les fichiers utilisés »).
- Aucun modèle texturé avec `givre.png` tant que GPT n'a pas documenté son origine.

## Pièges

- Worktree : branche locale `nature/n1`, poussée par `git push origin HEAD:main` après rebase.
- Serveur `mcf-build` en panne le 15/12 (port 32220 refusé). `mcf-distant.ps1 -Session Engine` en attendant
  (Nature pas encore dans le `ValidateSet`).
- Worktree : `assets/bibliotheque` = jonction vers `G:\MCF-Engine\mcf\crates\mcf_editor\assets\bibliotheque`
  (hors git). Sans elle, aucune plante dans l'aperçu.
- Pont sans `mcf_mcp` : une ligne JSON `{jeton, id, methode, params}` en TCP, port et jeton dans
  `%LOCALAPPDATA%\MCF-Engine\remote\editeur.json`. Carte de test = 256 m : prendre une copie de la carte d'Aroun.
- PC 16 Go : aucun cargo sans le signal de Boss ; jamais la cible d'Engine (`moteur-dev`).
- Fichiers en CRLF dans le worktree : éditer avec Python en mode texte ou avec l'outil Edit.
- Rendu V4 / V5 : pas de second système de chunks ; attendre la section « Clients du streaming : végétation »
  de `streaming-bati.md` (Engine, après le bâti), cœur `mcf_monde::flux`.
