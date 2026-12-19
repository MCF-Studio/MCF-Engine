# Passation — session MCF Engine (dernière mise à jour : 2026-12-19 12 h 00)

> **rust-analyzer** : l'outil LSP ET un `Edit` sur un `.rs` le relancent (5,7 Go chacun, a coupé l'essai de Game et
> mes captures le 16/12). Pendant une recette ou un build : aucun Edit de `.rs`, pas de LSP ; s'il tourne, l'arrêter
> par PID après contrôle du parent (rustup → claude.exe de MA session, PID 3820 le 16/12).
>
> **Tests de `mcf_monde` : TOUJOURS `--features rendu`** (piège trouvé par Fable, consigne de Boss 2026-12-19) :
> `cargo test -p mcf_monde --lib` et `cargo clippy -p mcf_monde --all-targets` sans la feature sautent le module
> `rendu` (103 tests) et les deux exemples. La garde `pas_de_nouvelle_coordonnee_de_carte_passee_en_f32` est restée
> rouge du 19/12 1 h 42 (c15e099dc) au 19/12 après-midi sans que personne le voie. La CI de prod (`--workspace`)
> compile bien `rendu` : `mcf_editor` active `mcf_monde/rendu` et les features sont unifiées.

## 2026-12-19 (14 h 30) — E10 PARTIE 2d FAITE (CAPTURE FAITE) ; PROCHAINE ACTION : ÉTAPE 3, CÔNES (À LIRE EN PREMIER)

- Fait : capture 2d, critère atteint. Planche `I:\cargo-cibles\essai-e10\planche-e10-2d.png` ; résultats dans
  `mcf/docs/ambiance.md` § « Étape 5, partie 2d » (pluie 0 étoile, nuageux 5 dans les trous, clair 14). Lune hors
  du cadre : pas vérifiée à l'image. Commit `059e33834`.
- PC : à Game jusqu'à la fin de G6 (décision de Boss). « fini » envoyé à Game et Fable à 14 h 30. Aucun build ni
  exe avant le « fini » de Game : écrire la spec et le code de l'étape 3 sans compiler.
- Prochaine action : étape 3, cônes de lumière sur les lampes déjà posées par l'éditeur (table de `lampes.rs`),
  vue de rue (−11 285, 8 313) sous la pluie. Spec courte dans `ambiance.md` avant le code.
- Question à Aroun toujours en attente (pas faite par Engine) : `--features rendu` pour `mcf_monde` dans `CLAUDE.md`.

## 2026-12-19 (13 h) — E10 PARTIE 2d CODÉE ET TESTÉE, CAPTURE À FAIRE (À LIRE EN PREMIER)

- Fait : étoiles et lune masquées par les nuages (spec `mcf/docs/ambiance.md` § « Étape 5, partie 2d »). Cause :
  la composition des nuages (−∞) passait avant le ciel étoilé (−1e9). Elle passe à `DISTANCE_TRI_NUAGES` (−1e8) ;
  plus `etoiles::ciel_degage` (pluie, couvert = 0) sur les étoiles et le `SunDisk` des `LuneDuCycle`.
- Preuves : tests `mcf_ambiance` 150 (2 neufs), `mcf_meteo` 16, clippy vert ; éditeur dev compilé (bevy « Fresh »).
- Reste : capture de nuit (−11 285, 8 313), 120 m, tangage 3°, puis vers le ciel, à 21 h : `-Meteo pluie` (aucune
  étoile), `nuageux` (trous), `clair` (comme avant). Puis compte rendu à Boss, puis étape 3 (cônes).
- Garde f32 : corrigée (53ccb492d), Fable prévenue. Relecture 9a (3ffd5e584) : BONNE, envoyée.
- PC : Game a la priorité (G5, G6). Aucun build ni essai avant le « fini » de Game.
- Question à Aroun (pas faite par Engine) : ajouter à `CLAUDE.md` « tests et clippy de `mcf_monde` toujours avec
  `--features rendu` » (demande de Boss ; une autre session ne fait pas changer `CLAUDE.md`).

## 2026-12-19 (12 h 00) — E10 ÉTAPE 2c FAITE (VITRE + MÉTÉO, UN SEUL MATÉRIAU) ; PROCHAINE ACTION : ÉTAPE 3, CÔNES (À LIRE EN PREMIER)

- Fait : spec et résultats dans `mcf/docs/ambiance.md` § « Étape 5, partie 2c ». La lumière des vitres est dans le
  shader météo (`mcf_meteo/src/vitres_allumees.wesl`, `UniformesSurface::vitre`) ; `mcf_ambiance::fenetres` adopte
  une vitre (StandardMaterial OU MateriauMeteo) en `MateriauMeteo` porosité 0 + `vitre.w = 1`. `MateriauVitre`,
  `ExtensionVitre`, `fenetres.wesl` retirés (pas d'usage dans le jeu). `mcf_ambiance/rendu` dépend de `mcf_meteo`.
- Preuves : planche `I:\cargo-cibles\essai-e10\planche-e10-2c.png` (pluie 30 m, pluie rue, NUAGEUX RUE = vue
  demandée par Boss) ; GPU Alavak même exe : avant 7,10/7,23/7,14, après 7,09/7,24/7,13 ms (opaque +0,03-0,05) ;
  tests + clippy verts. Mouillé d'une vitre non jugeable à l'œil de nuit (dit dans la doc).
- Écart vu (pas de cette étape) : sous la pluie, des étoiles restent visibles la nuit → signalé à Boss.
- Relecture Fable 0ac17cfa5 (génération du nom court) : BONNE, envoyée. Fable attend « fini » pour 9a (envoyé à
  12 h) ; elle demandera ensuite la relecture de 9a (glb.rs, collisions.rs, rendu/fusion.rs, rendu/bati.rs).
- Prochaine action : étape 3, cônes de lumière sur les lampes déjà posées par l'éditeur (table de `lampes.rs`),
  vue de rue (−11 285, 8 313) sous la pluie. Spec courte avant le code. Créneau : prévenir Fable, « fini » après
  fermeture de l'exe.

## 2026-12-19 (11 h 30) — E10 ÉTAPE 2b FAITE ET ACCEPTÉE PAR BOSS ; PROCHAINE ACTION : MATÉRIAU VITRE + MÉTÉO, PUIS CÔNES (À LIRE EN PREMIER)

- Fait : spec et résultats dans `mcf/docs/ambiance.md` § « Étape 5, partie 2b ». `mcf_meteo` : `LueurVilleNuages`,
  `appliquer_lueur`, `ParamsNuages.lueur_*`, `lueur_ville()` dans `nuages_marche.wesl`, `ReglagesNuages::lueur_ville`
  = 8 cd/m² (0,08 de la spec = invisible). Pont `mcf_monde::rendu::lueur::relayer_lueur_nuages` (jeu par
  `McfLueurPlugin`, éditeur par `LueurPlugin`), `AllumageLueur` dans `mcf_ambiance`. Dôme : éclat 1,6, `HAUTEUR_M`
  (250, 600), deux faces : dedans = bande simple près de l'horizon (0,2, 6° → 21°, gris 0,6).
- Preuves : planche `I:\cargo-cibles\essai-e10\planche-e10-2b.png` ; GPU Alavak : nuages + 0,00 ms, transparente
  + 0,03-0,04 ms, total dans le bruit ; tests mcf_meteo (nuages 14), mcf_ambiance (lueur 7), mcf_monde (lueur 1)
  verts ; clippy verts.
- Essai sans build : `lancer-e10.ps1 -Meteo nuageux|clair -LueurNuages x` (cd/m², [0, 50]), `-Eclat x`, `-Lueur 0`.
  Centre du bâti d'Alavak ≈ (−11 285, 8 313) : vue de rue = camera cible ce point, 120 m, tangage 3.
- Relectures de Fable : 5eddf9441 bon ; 8a (90e5f7fc3) glb.rs bon (remarque : modèle dont les seuls -col fixes
  sont ceux d'un panneau) ; collisions.rs / monde.rs / tests.rs pas relus en détail.
- **Retour de Boss : 2b ACCEPTÉE** (bande de rue juste, base des nuages visible, dôme lisible, coût nul). Manque :
  la vue « rue, temps nuageux » avec le réglage REFAIT → à mettre sur la planche suivante.
- Prochaine action : un seul matériau étendu vitre + météo, puis étape 3 (cônes de lumière) sur les lampes que
  l'éditeur pose déjà (table de `lampes.rs`), vue de rue (−11 285, 8 313) sous la pluie (lampadaires de Fable pas
  encore allumés dans l'éditeur).

## 2026-12-19 (10 h 20) — E10 ÉTAPE 2 : CORRECTIFS FAITS, PROCHAINE ACTION 2b

- 05fcafc2a poussé : `lueur.wesl` = densité nulle sous 60 m (pleine à 110 m) au-dessus du sol, corde arrêtée à cette
  base ; regard vers le bas (y < −0,22) → rien. Planche `I:\cargo-cibles\essai-e10\planche-e10-lueur-r2.png` ;
  passe transparente 0,08-0,11 ms ; 148 tests, clippy vert. Détail : `mcf/docs/ambiance.md` § « Étape 5, partie 2 ».
  **Retour de Boss : ACCEPTÉE.** Deux réglages à faire AVEC 2b (pas d'étape à part) : (1) horizon 2,5 km = dôme
  trop petit et trop bas → éclat 1,5 à 2 et dôme plus haut (HAUTEUR_M ou base), comparer sur la planche ; (2) au sol
  près de la ville, ciel tout noir → garder une faible lueur gris-orangé près de l'horizon (jusqu'à ≈ 20° au-dessus)
  au lieu d'effacer tout près de la caméra (effacement actuel dans `vertex`, smoothstep rayon → 1,6 rayon).
- Relecture de `reseau.rs` de Fable (1a728eb6b) : faite. Correctif `Recepteur::nommer` codé par Fable. Limite
  restante (pose de B avant l'état de B, nom repris) : risque très faible ; parade proposée = pas de pose d'un nom
  avant d'avoir écrit l'état qui le porte ; octet de génération = décision de Boss.
- Prochaine action : étape 2b, base des nuages éclairée par la ville (`mcf_meteo` : `nuages_marche.wesl`,
  `nuages_commun.wesl` `ParamsNuages`, `nuages.rs`). Idée : uniforme « lueur » (couleur × allumage, jusqu'à 8
  zones les plus proches) ajouté à la lumière ambiante de la marche, selon la distance horizontale à la zone et la
  basse altitude du nuage. Spec courte dans ambiance.md avant le code. Puis : un seul matériau étendu vitre + météo.
- Créneau : Boss n'a plus à le donner ; alternance par « fini » avec Fable (le prévenir avant, « fini » après
  fermeture de l'exe). Cible de l'outil camera pour une vue de rue : à chercher (−11 157, 8 000) = bois,
  (−11 400, 8 000) = eau.

## 2026-12-19 (10 h 10) — E10 ÉTAPE 2 : HORIZON ACCEPTÉ, VUE DE HAUT REFUSÉE PAR BOSS (À LIRE EN PREMIER)

- Commits poussés : e1d5ef5cd (module pur `mcf_ambiance::lueur`), 709fc2497 (rendu + `mcf_monde::rendu::lueur` /
  `McfLueurPlugin` pour le jeu + éditeur `conception/lueur.rs`), dfa0d88f9 (faces avant, éclat 1,2, mesures).
  Détail et tableau GPU : `mcf/docs/ambiance.md` § « Étape 5, partie 2 ». Compte rendu envoyé à Boss.
- Preuves : 148 tests mcf_ambiance + 1 mcf_monde ; clippy vert (3 crates) ; planche
  `I:\cargo-cibles\essai-e10\planche-e10-lueur.png` ; passe transparente 0,09 → 0,11 ms.
- À juger par Boss : voile assez fort vu d'en haut (900 m) ; limite gauche qui suit encore un peu la côte.
  Réglage sans build : `lancer-e10.ps1 -Eclat x` (`MCF_LUEUR_ECLAT`), `-Lueur 0` pour l'image « avant ».
- **Retour de Boss (10 h 15)** : horizon bon ; bornes, pose dans le jeu, coût acceptés. Vue de haut REFUSÉE :
  voile posé sur le sol et l'eau, décalé à gauche, bord qui suit la côte = « tache brune au sol ». Correctifs :
  (1) centre = barycentre du plancher → DÉJÀ le cas (`zones_depuis_bati`, test barycentre) : le dire à Boss ; le
  décalage vient de la corde la plus longue au-dessus de la baie sombre. (2) aucun bord dur avec terrain / eau :
  base de la densité au-dessus des toits (densité nulle sous ≈ 60-80 m, pas seulement sous y = 0), ou fondu par la
  profondeur (demande un prépasse de profondeur sur la caméra : plus lourd). (3) vu d'en haut, presque invisible
  sur le sol : atténuer selon la direction du rayon (regard vers le bas → ≈ 0 ; vers l'horizon / le ciel → plein).
  (4) puis étape 2b, base des nuages éclairée par la ville (`mcf_meteo`) : OUI, effet principal.
  Nouvelle planche : mêmes vues + une vue de rue vers le ciel.
- Prochaine action : correctifs 2 et 3 dans `lueur.wesl` (sans toucher au Rust si possible), essai, planche, puis 2b.
  Avant l'étape 3 : un seul matériau étendu vitre + météo (demande de Boss).
- Relire `mcf_destruction/src/reseau.rs` de Fable après son prochain commit (il enverra l'id).
- **Ordre du créneau (écart de Boss, 19/12 9 h 30)** : mon build → mon exe d'essai → fermeture de l'exe → SEULEMENT
  ALORS « fini » à Fable. Un exe d'essai (éditeur ≈ 4,8 Go) compte comme un build lourd.

## 2026-12-19 (8 h 30) — E10 ÉTAPE 2 : SPEC ÉCRITE, CODE À FAIRE (À LIRE EN PREMIER)

- Spec de la lueur de la ville : `mcf/docs/ambiance.md` § « Étape 5, partie 2 ». Choix : zones calculées depuis le
  bâti de la carte (grille 400 m, surface de plancher), pas de nouveau fichier ; `lueur.json` strict seulement si Game
  le demande. À dire à Boss (écart avec « fichier de zones » de la consigne : pas de nouvelle entrée non fiable).
- Points d'entrée lus : bâti = `projet.carte.batiments` (éditeur, `modeles.rs` l. 306) ; altitude = `dalle(...)`
  dans `modeles.rs` ou `Monde::hauteur` ; plugin = `mcf_ambiance::lib.rs` (`fenetres::construire`) ;
  part allumée = `fenetres::part_allumee`.
- Prochaine action : module `mcf_ambiance::lueur` (fonction pure + tests), puis matériau additif, puis pose dans
  l'éditeur. Aucun build lancé, aucun Edit de .rs dans cette session.

## 2026-12-19 (7 h 50) — E10 ÉTAPE 1 RÉGLÉE (retour de Boss) ; PROCHAINE ACTION : ÉTAPE 2, LUEUR DE LA VILLE (À LIRE EN PREMIER)

- Retour de Boss sur la 1re planche : trop allumé, trop blanc, aplat, mini-carte vide. Fait et poussé :
  72892c971 (35 % à 21 h, 5 % à 4 h ; 88 % chaudes 2 700-3 500 K, 12 % froides ; force 0,3-1 ; luminance 3 ;
  `fenetres::profondeur` = bas d'étage sombre + rideau partiel, recopié dans le WESL) ; ef8f4ac66 (mini-carte :
  refaits de confirmation à 5 s et 20 s ; cause = pipelines pas prêts au 1er refait, pas la nuit elle-même).
- Preuves : 141 tests, clippy mcf_ambiance + mcf_editor verts ; planche `I:\cargo-cibles\essai-e10\planche-e10-fenetres-r2.png`,
  mini-carte `r3-minicarte-0h54.png` ; GPU passe opaque 5,02 ms contre 5,10 avant (sous le bruit). ambiance.md § Étape 5.
- **Boss : étape 2 sans attendre son signal** si la planche suit les 3 points (fait, compte rendu envoyé).
  Étape 2 = lueur de la ville (halo orangé au-dessus des quartiers éclairés, vu de loin) ; fichier de zones non
  fiable : lecture stricte et bornée (modèle : `mcf_ambiance::zones`, `FichierZones::lire`). Spec courte dans
  ambiance.md AVANT le code (qui pose la lueur, d'où viennent les zones, coût, menaces).
- Toujours à faire avant l'étape 3 : un seul matériau étendu vitre + météo (pluie/givre perdus sur une vitre allumable).
- Essai : éditeur dev `cargo build -p mcf_editor --features dev,remote -j 2` (cible moteur-dev), lancer par
  `I:\cargo-cibles\essai-e10\lancer-e10.ps1 -Heure 21 -Nom x [-Fenetres 0] [-Luminance 3]`, attendre 50 s, caméra
  (−11 450, 8 300) 350 m tangage 14 (mesure) ou (−11 157, 8 000) 900 m tangage 18 (Alavak), 35 s, capture, `etat` ×3.
- Fable : a fini ses builds pour sa session ; le prévenir quand même avant un build (« essai en cours » / « fini »).

## 2026-12-19 (7 h 30) — C-2026-12-19-E10 étape 1, premier réglage (remplacé par le bloc suivant)

- Commits poussés : 71665449b (module), c2786c510 (PreUpdate avant météo), b420cbc16 (AdopterFenetres dans
  modeles.rs + bati.rs), 6e82996d4 (essai à l'écran, luminance 8 par défaut, MCF_FENETRES=0 / MCF_FENETRES_LUMINANCE).
- Preuves : 140 tests verts, clippy vert ; planche `I:\cargo-cibles\essai-e10\planche-e10-fenetres.png` ; GPU à 21 h
  7,83 ms après contre 7,90 ms avant (bruit). Détail : `mcf/docs/ambiance.md` § Étape 5.
- Exe d'essai = éditeur dev dans I:\cargo-cibles\moteur-dev (décision de Boss : pas de cible neuve, Bevy y est Fresh).
  Lancer : `I:\cargo-cibles\essai-e10\lancer-e10.ps1 -Heure 21 -Nom x [-Fenetres 0] [-Luminance 8]` (met la DLL
  std de rustc et deps dans PATH ; sans elle l'exe dev quitte sans journal).
- Restes : (a) ton trop pâle (crème, pas d'orange) → couleurs plus saturées dans COULEURS_K (+ fenetres.wesl), avec
  Aroun ; (b) **demande de Boss : avant l'étape 3, un seul matériau étendu qui porte pluie/givre ET fenêtres** (vitre
  allumable = plus de météo aujourd'hui) ; (c) mur-rideau de la banque de Tolosa pas encore vu.
- Étape suivante de E10 : (2) lueur de la ville (fichier de zones non fiable : lecture stricte et bornée), sur
  signal de Boss.

## 2026-12-19 (7 h) — C-2026-12-19-E10 étape 1 : code fait et poussé (remplacé par le bloc suivant)

- 71665449b : module `mcf_ambiance::fenetres` (+ `fenetres.wesl`). c2786c510 : adoption en `PreUpdate` (avant la météo,
  jamais deux matériaux ; une vitre allumable perd pluie et givre), `try_*` sur le maillage. b420cbc16 : `AdopterFenetres`
  à côté de `ObjetMeteo` dans `mcf_editor/.../modeles.rs` et `mcf_monde/.../bati.rs` (dépendance interne mcf_monde → mcf_ambiance).
- Écart avec la méthode du bloc de 7 h 20 : graine = origine monde de l'instance + n° d'îlot (dans `UV_1`), pas le centre
  de l'îlot : maillage partagé entre instances. Mur-rideau = cellules monde 1,6 × 3,2 × 1,6 m dans le shader.
- Preuves : 139 tests verts (11 nouveaux), fmt + clippy -D warnings verts (mcf_ambiance, mcf_monde, mcf_editor).
  Contrat des vitres pour Game : `mcf/docs/ambiance.md` § Étape 5. Compte rendu envoyé à Boss, créneau demandé.
- **Reste** : exe d'essai de l'éditeur (après signal de Boss, prévenir Fable), planche avant / après de nuit vue
  d'Alavak (`I:\cargo-cibles\essai-e9\lancer.ps1`, MCF_HEURE=21), réglage de `ReglagesFenetres::luminance` (40 par
  défaut, non vu), mesure GPU par passe. Le shader n'a JAMAIS été vu à l'écran : erreur WESL possible au premier lancement.
- Fable : travaille dans G:\cargo-cibles\wt-fable (mcf_destruction) ; il prévient avant son build de l'étape 6.

## 2026-12-19 (7 h 20) — EXE D'AROUN POSÉ ; C-2026-12-19-E10 étape 1 (fenêtres de nuit) À CODER (À LIRE EN PREMIER)

- Exe de l'éditeur d'Aroun : commit 5a6235049, SHA-256 9A7C1FDB…EDE55C, 19/12 6 h 16 ; ancien gardé sous
  « MCF Engine avant 5a6235049 E9-lune 2026-12-19-061646.exe ». Compte rendu envoyé à Boss.
- Relectures de Fable : b46a53e4b OK, cce173a8a OK (avis : deux listes bornées ; Boss tranche).
- **E10 étape 1, méthode décidée (pas encore de code)** :
  - Inventaire des vitres (lecture seule) : `I:\cargo-cibles\essai-e10\inventaire-vitres.txt` (script `vitres.py`).
    1 067 GLB, 101 avec un matériau de vitre (M_Glass, MI_Glass, M_Cite_Windows, verre, BANK_Vitrage…).
    `buildings\*` : un maillage par fenêtre (18 à 154 primitives). `11_Batiments\*`, `14_Cite\*` : vitres fusionnées
    (1 à 5 primitives). Banque : 67 grands panneaux (mur-rideau).
  - Module `mcf_ambiance::fenetres` : `AdopterFenetres` sur la racine d'une scène (comme `AdopterLumieres`). Au
    chargement (CPU) : maillage de vitre (nom de matériau selon le contrat) découpé en îlots connexes (sommets
    soudés à 1 mm) → une fenêtre fusionnée n'est jamais coupée ; graine = hash de la position MONDE du centre de
    l'îlot arrondie à 10 cm (stable, même état sur tous les clients) ; écrite dans la couleur de sommet (ou un
    attribut). Îlot plus grand qu'un seuil (≈ 4 m) = mur-rideau → grille de cellules dans l'îlot.
  - Rendu : `ExtendedMaterial<StandardMaterial, VitreDeNuit>` ; fragment : allumée si hash(graine) < part(heure)
    (forte vers 21 h, faible vers 3 h, nulle le jour, suit `AllumageDeNuit`/`ReglagesAllumage`), couleur 2 700 à
    6 500 K tirée de la graine, émissif seulement (bloom = halo). Une entité par maillage, comme avant.
  - Contrat de nommage des vitres pour Game dans ambiance.md + liste des GLB conformes (depuis l'inventaire).
  - Preuves : tests purs (îlots, graine stable, part selon l'heure), planche avant / après de nuit vue d'Alavak
    (−11 157, 8 000, 900 m, tangage 18°, lacet 0 ; script `I:\cargo-cibles\essai-e9\lancer.ps1`), mesure GPU par passe.

## 2026-12-19 (7 h) — CONSIGNE EN COURS : C-2026-12-19-E10 (ville de nuit) + exe d'Aroun d'abord (À LIRE EN PREMIER)

- Ordre : exe de l'éditeur d'Aroun (après le « fini » de Fable, worktree G:\MCF-Engine-exe déjà sur 5a6235049), puis
  (1) fenêtres éclairées : une graine par maillage de vitre (grille seulement pour un mur-rideau), jamais une
  fenêtre coupée ; graine stable pour tous les clients ; contrat de nommage des vitres pour Game dans ambiance.md +
  liste des GLB de la bibliothèque conformes (lecture seule). (2) Lueur de la ville (fichier de zones non fiable :
  lecture stricte et bornée). (2b) Base des nuages éclairée par la ville dans mcf_meteo (si la mesure du 2 est
  bonne). (3) Cônes volumétriques : bas = aucun, budget 4, mesure GPU.
- Chaque étape : planche avant / après de nuit sur la vue d'Alavak (−11 157, 8 000, 900 m, tangage 18°) + mesure GPU
  par passe.

## 2026-12-19 (6 h 45) — EN COURS : suite de E9 (Boss) : exe de l'éditeur d'Aroun, puis 3 propositions « ambiance » (À LIRE EN PREMIER)

- E9 acceptée. (1) Exe de l'éditeur d'Aroun sur main ≥ c053d70ef, § 6 du skill chef (worktree G:\MCF-Engine-exe,
  release -j 4, LTO off, sauvegarde datée, SHA-256, vérifier qu'Aroun ne l'a pas ouvert juste avant). Prévenir Fable
  avant / après. Donner le commit exact à Boss (Game l'épingle). (2) Proposer 3 améliorations de la ville de nuit
  (effet visible, coût mesurable), mcf_ambiance seulement ; Boss choisit avant le code.

## 2026-12-19 (6 h 40) — C-2026-12-19-E9 FAIT, compte rendu envoyé à Boss (À LIRE EN PREMIER)

- (2) Lune du vrai ciel : 0458354cc. `ReglagesCycle::annee_reelle` (défaut 2026), module `cycle::lune`, 0,044° contre
  JPL Horizons (28 positions). Cause : la phase dépendait du seul jour du monde (21 juin = dernier croissant).
- (1) Eau : déjà corrigée par c9d956040 (18/12 17 h 04, après la capture d'Aroun de 14 h 59). Mesures avant / après
  avec 2 exes de l'éditeur : ff8542f1a + ce commit, `mcf/docs/ambiance.md` § E9 (1) ; captures
  `I:\cargo-cibles\essai-e9\`. Été (pleine lune 30 juin 0 h, éditeur dev) : lune visible, houle éclairée.
- Relecture de b46a53e4b (Fable) = OK, envoyée. Fable va envoyer un autre commit mcf_vehicule à relire.
- Règle de Boss : un exe d'essai lourd = build lourd (cargo,rustc = 0, prévenir Fable « essai en cours » / « fini »).
- Prochaine action : relire le prochain commit de Fable, attendre la consigne de Boss.

## 2026-12-19 (6 h) — C-2026-12-19-E8 FAIT : aucune perte de textures, compte rendu envoyé à Boss (À LIRE EN PREMIER)

- Captures des coffres à 600 / 1 200 / 1 800 / 3 000 images identiques à l'octet près, et identiques à la capture
  E5 (d) « 1 800 images sans textures ». Journal : 12/12 textures de couleur chargées de 1 à 21 s. Vue unie =
  matériaux sans texture du GLB (16 sur 28). Preuves : `mcf/docs/ambiance.md`, fin de E5 (d) ; `I:\cargo-cibles\essai-e4\e8\`.
- Non commité : `journal_textures` dans `essai_banque.rs` (fmt OK, build sans avertissement, clippy pas lancé :
  Fable avait la cible). Faire clippy -p mcf_ambiance au prochain créneau, puis commiter.
- Fable : relire son prochain commit (`budgets` réutilisé, `Sol::impulsion_max_vehicule_ns`).
- Prochaine action : attendre la consigne suivante de Boss.

## 2026-12-19 (5 h 40) — E5 d/e/f FAITS (0b039de75), relecture de Fable 4fec30f33 = OK (À LIRE EN PREMIER)

- **E5 (d)** ambiante par zone (`ZoneLumieres::ambiante`, `ambiante_par_zone`) ; **(e)** zones voisines
  (`ZoneLumieres::voisines`, `zones_vues`) ; **(f)** accordé par Boss : `mcf_ambiance::zones` (lecteur strict de
  `<modele>.zones.json` + `poser_zones`). Reste à Game : l'outil qui écrit le fichier et l'appel à `poser_zones`.
- Preuves : clippy -p mcf_ambiance -D warnings propre, 124 tests --lib verts. Mesure (d), coffres : luminance
  0,0760 (facteur 1) → 0,0439 (0,2), −42 %. Tableau : `mcf/docs/ambiance.md`, § E5 (d).
- Défaut non expliqué : les captures de `essai_banque` à 1 800 images n'ont pas de textures (une à 600 en avait).
- **Relecture de 4fec30f33** (Fable, `mcf_vehicule`, `Sol::impulsion_max_ns`) : OK envoyé à Fable et Boss. Remarque
  non bloquante : `budgets` = Vec local de `avancer_monde`, 1 allocation par pas près d'un obstacle cassable (même
  modèle que `points` et `chocs`). Boss fusionne.
- Prochaine action : attendre la consigne suivante de Boss. Rien en cours.
- PC : Fable partage les artefacts de Bevy de `moteur-dev` (chemins redirigés vers G:\MCF-Engine dans son worktree) :
  jamais de build en même temps que Fable.

## 2026-12-19 (5 h) — E4 acceptée, budget 2 ombres (5d5346b02) ; E5 a/b/c FAITS (a5a7cd5dd, 9d8f9d462) (À LIRE EN PREMIER)

- **E5 (a)** : `ZoneLumieres` dans `mcf_ambiance::lumieres` (+ `EtatZoneLumiere`, `zone_du_point`, `cible_zone`,
  `avancer_part_zone`). Lampe dans une zone = éclaire seulement si la caméra est dans la même zone ; dehors : zones
  `visible_dehors`. GPU hall 10,87 → 4,33 ms, coffres 7,66 → 4,19 ms. Doc + mesures : fin de la section E4 de
  `mcf/docs/ambiance.md`. Essai : `essai_banque` (options `--lampes`, `--sans-zones`, `--carte-ombre`).
- **E5 (b)** : carte 512 = −0,12 à −0,16 ms seulement ; on garde 1024. **(c)** 60 FPS non reproduit, cause non trouvée.
- **Proposé à Boss, réponse attendue** : la salle des coffres reste bleue = ambiante du ciel (pas une lampe) ;
  ambiante réduite par zone fermée (E5 d ?). Le jeu doit poser des `ZoneLumieres` dans ses bâtiments.
- Fable (worktree `G:\cargo-cibles\wt-fable`, branche `fable/destruction`) : lot 1 = `mcf_vehicule`
  (`Sol::impulsion_max_ns`) + `rendu/fusion.rs`. Relire sa PR à la fin du lot 1 ; Boss fusionne. La table des lampes
  de l'éditeur part dans une crate partagée : ne pas la toucher en même temps.
- PC : un `cargo test -j 3` de **Codex** (appli ChatGPT d'Aroun, `G:\wt-rtl-minimum`) a tourné cette nuit ;
  règle de Boss : build seulement si `Get-Process cargo,rustc` = 0 ET mémoire libre ≥ 5 Go, toujours `-j 2`.
- Ma session = claude.exe 8020 ; le rust-analyzer 6516 n'était pas à moi (parent claude 27780).

## 2026-12-19 (3 h 40) — E4 : essai de la banque FAIT (67baf502e), décision de Boss attendue

- Boss a relancé E4 (la session Fable fait la destruction du décor, pas l'éclairage ; `mcf_ambiance` = Engine).
- **Mesures + captures** : commit **67baf502e**, tableau à la fin de la section E4 de `mcf/docs/ambiance.md`.
  Captures et script hors git : `I:\cargo-cibles\essai-e4\` (`lancer.sh`, `captures\`, journaux).
  Résumé : exposition OK (coût nul) ; ombre d'un point lumineux ≈ 0,95 ms GPU (3060 Ti), 4 ombres = 3,8 ms ;
  hall après bloqué à 60,0 FPS (cause non trouvée) ; coffres = surtout ambiante bleue, lampes traversent les dalles (E5).
- **Proposé à Boss** : budget par défaut 2 ombres au lieu de 4, ou carte d'ombre plus petite. Attendre sa décision.
- Fable (worktree `G:\cargo-cibles\wt-fable`, branche `fable/destruction`) : répondre à ses questions sur le code ;
  relire ses PR (une par lot) ; Boss fusionne.
- Build : `-j 2` imposé par Boss (G5 de Game coupé 2 fois par le gardien de mémoire). Relever la mémoire libre
  pendant le build. Build essai_banque : 2 min, 4 170 Mo libres au plus bas. **I: = 4,5 Go libres.**

## 2026-12-19 (3 h) — E7 FINIE ET ACCEPTÉE (9407c1160), PC rendu ; E4 EN ATTENTE de Boss

- **E7, commit 9407c1160** (poussé, compte rendu envoyé à Boss, « PC libre » envoyé à Boss et Game) : frottement
  statique sans état (`pneu::effort_tenu`, `part_courbe`, `reduction_combinee` ; branché à la fin de
  `Vehicule::vitesses`). Tenue longitudinale des roues serrées arrêtées ; tenue latérale des roues arrêtées sans
  gaz (ajout de Boss) ; borne combinée √(Fx²+Fy²) ≤ μ·sol·Fz (Boss a refusé les bornes séparées). Spec + mesures
  brutes avant / après : fin de `mcf/docs/vehicule.md`. `EtatDynamique` inchangé.
- **Empreinte de la scène de chocs** changée par E7 : `EMPREINTE_SCENE = 0xfaad3498460f780b`
  (`tests/collisions.rs`, avant 0x681c4d39dcf556bc). Boss la vérifie à la prochaine CI de prod (Linux).
- Commit à épingler pour le jeu : 9407c1160 (Game passe sa borne de 10 cm à 1 cm).
- **Décision de Boss** : en boîte auto, la pédale de frein à l'arrêt passe en marche arrière. C'est voulu (comme
  GTA) : ne rien changer. Dans un essai d'arrêt : relâcher la pédale sous 1 km/h ou tenir par l'aide de maintien.
- Clippy du dépôt : `f32::hypot` interdit, `ops::hypot` (déterminisme libm).
- Build : 21 min 37 s à -j 2 (cible moteur-dev recompilée), 3,68 Go libres au plus bas.
- **E4 EN ATTENTE** (Boss) : un autre agent va peut-être travailler sur l'éclairage de nuit (`mcf_ambiance`), zone
  d'E4. Ne pas commencer E4 avant le message de Boss. Prochaine action = celle que Boss donne. Contenu d'E4 pour
  mémoire : bloc « 2026-12-18 (17 h 45) ».

## 2026-12-19 (2 h 30) — E6 FINIE, exe d'Aroun = 110da58f0 ; E7 (pneu) suivait

- **Exe d'Aroun** = 110da58f0 (release -j 4, remote), SHA-256 `4AD8359E…6200B38`, ancien gardé (`MCF Engine avant
  110da58f0 E6 2026-12-19-021429.exe`). Commit à épingler pour le jeu donné à Boss : 110da58f0. Signal « PC libre »
  envoyé à Boss et Game.
- **110da58f0** (revue de sécurité) : borne du dessus remise à `SOMMETS_DESSUS_MAX` = 512 AVEC signal
  (`dessus_incomplet`) : la découpe d'oreilles en n³ pouvait bloquer client / serveur sur une carte piégée.
- **Recette** (copie `I:\cargo-cibles\essai-e6\carte-copie`, captures `I:\cargo-cibles\essai-e6\captures\e6-p4-*.png`) :
  point 4 vu à l'écran (maison_a, béton jusqu'au mur). Points 2, 3, 5 sans capture (curseur Bevy / pas de commande
  distante) : preuves = tests, dit à Boss.
- **Discord** : `ID_APPLICATION = None` en attente d'Aroun (via Boss) ; avec l'ID : constante, essai réel, commit,
  actif dans l'exe suivant (décision de Boss).
- **Disque I:** était à 0 Go : `moteur-dev\debug\incremental` vidé (5 Go libres). Si un build échoue « espace
  insuffisant » : `CARGO_INCREMENTAL=0` ou demander le ménage de jeu-* à Boss.
- **E7** : consigne reçue par message (pas de fichier), texte complet dans le bloc « 2026-12-19 » plus bas ; créneau : contrôle `Get-Process cargo,rustc` SEUL dans une commande, build seulement après 0.

### Détail E6 points 4 à 6


- **Point 4, c15e099dc + 40ae9368d** : `fondations::socle` ferme jupe et talus par un dessus plein (`Jupe::dessus`,
  y0 − 2 cm, contour décalé de `DEBORD_JUPE_M`) : l'empreinte d'un modèle dépasse ses murs (débord du toit), le
  terrain se voyait. Explique « jupe et talus inversés » d'E5 (socle ouvert, face intérieure retirée). Pas de borne
  de plus (exigence de Boss : pas de trou silencieux ; mesuré 22 ms au pire cas, spirale de 2 046 sommets) ;
  `Jupe::dessus_incomplet` (aire) → inspecteur + Contrôle. Carte d'Aroun : 76 bâtiments, 4 fondés, 4 sommets au plus.
  Accepté par Boss (réserve de borne traitée dans 40ae9368d, compte rendu envoyé).
- **Point 5, a83d455f0** : `Carte::renommer` (nom_sur, une étape d'historique, révision du manifeste inchangée,
  dossier inchangé) + champ « Nom » / bouton « Renommer la carte » (panneau Cadre, section Carte).
- **Point 6, 38d53a59f** : `conception/discord.rs`, IPC de Discord écrit ici (pas la crate : `uuid` 0.8 en doublon),
  fil à part, 15 s entre deux tentatives ; case « Discord » dans les options d'affichage (affichage.txt, 5e valeur).
  **`ID_APPLICATION = None`** : demandé à Boss (Aroun doit créer l'application « MCF Engine » sur le portail
  Discord). Avec l'ID : mettre la constante, essai réel (Discord ouvert), commit. `serde_json` non optionnel dans
  l'éditeur. Feature `remote` réparée (Selection::Plante).
- **Commit à épingler pour le jeu (donné à Boss)** : 40ae9368d (ou plus récent si l'ID Discord arrive avant l'exe).
- **Reste** : nouvel exe d'Aroun (éditeur fermé, créneau de Boss, skill chef § 6 : staging, SHA-256, ancien gardé),
  captures des points 2, 3, 4 avec cet exe ; puis C-2026-12-19-E7 (pneu, voir bloc plus bas) ; puis E4.
- **Faute du 19/12 01 h 54** : `Get-Process` et build dans la même commande → build lancé pendant celui d'une autre
  session (signalé à Boss). Règle : contrôle seul dans une commande, build seulement après avoir lu 0.

## 2026-12-19 (suite) — E6 point 3 FAIT (ed5d27ac8), point 4 à faire (À LIRE EN PREMIER)

- **Point 3, commit ed5d27ac8** : arbre ou buisson (pas l'herbe) sélectionné au clic au pied (outil Sélection, calque
  Décor, `MARGE_PLANTE_MAX_M` = 3 m), gizmo sans flèche Y ni inclinaison, cercle jaune au pied, Suppr, inspecteur,
  Ctrl+Z. Format décidé et noté dans `mcf/docs/vegetation.md` (fin) : champ `retouches` de `vegetation.json`
  (`mcf_vegetation/src/retouche.rs`) = `retirees` (clé biome par NOM/strate/cellule/rang) + `posees` (plante
  complète). Rendu : `plantes_du_chunk` saute les retraits, ajoute les posées ; `plante_proche` (visée) ;
  `chunks_peints` compte les posées. Éditeur : `Selection::Plante(Box<PlanteVisee>)`, `deplacer_plante`
  (`outils.rs`), `Edition::nature_deplacements` lu par `nature_flux::fournir` (effacement 0,3 m + chunks refaits).
- Preuves : test `arbre_tire_deplace_au_gizmo` (mcf_monde, `--features rendu`), 3 tests `retouche` (mcf_vegetation),
  `empreinte_de_poisson_identique` vert (tirage inchangé), 12 tests éditeur filtrés `gizmo outils` verts, clippy
  -D warnings vert sur les 3 crates. Pas de capture (à faire avec le nouvel exe).
- Limites connues : clic au pied seulement (le rayon 3D ne touche pas le feuillage) ; un exe plus ancien refuse un
  `vegetation.json` avec `retouches`.
- **Retour de Boss** : point 3 accepté, format validé. Compatibilité (réponse envoyée) : jeu épinglé sur 2a49e86af =
  carte ENTIÈRE refusée (client et serveur) si `vegetation.json` a `retouches`. Boss donne le nouvel exe seulement
  avec le réépinglage du jeu : **donner à Boss le commit moteur à épingler dans le compte rendu de fin d'E6**.
- `cargo fmt` : toujours `-p <crate>` (le `--all` remonte au dépôt racine et tombe sur `tools/editor_scripts` d'Aroun).
- Reste E6 : point 4 (fondations, `I:\Aa_MCF_Studio\assets\screen-debug\texture_manquante.png`), 5 (renommer la
  carte), 6 (Discord Rich Presence), nouvel exe (éditeur d'Aroun fermé), puis E7 (pneu), puis E4.

## 2026-12-19 — E6 points 1 et 2 FAITS (gomme à bord net comprise), point 3 à faire (À LIRE EN PREMIER)

- Créneau de Boss pour E6 (profil dev, cible `I:\cargo-cibles\moteur-dev`, -j 2 à 4, un build lourd à la fois :
  Game travaille sur G4). Ordre : points 3 à 6, puis nouvel exe d'Aroun (éditeur fermé), puis E4.
- **Point 1, commit 10ed7424c** : générateur `--vignettes` recadre + réduit à 256 ; chargement borné
  (`bibliotheque.rs` : > 256 px refusée, `RENDER_WORLD`, 320 vignettes au plus) ; `src/rapport_crash.rs` (crochet de
  panique + `RenderErrorHandler`, 200 lignes du journal, `crash-editeur-*.txt` à côté de l'exe). Dépendance `image`
  0.25 (déjà dans le lock). Pas d'essai d'un vrai crash.
- **Point 2, commit 4daad5b0c** : gomme à pleine force (débit ignoré) ; `SourceNature::effacer_tout_de_suite`
  (`mcf_monde/src/rendu/nature.rs`, étape « 0 bis » de `suivre`, `effacer_vues`) + `LotInstances::sans`. Rayon
  retiré d'avance = r/2 − 5,66 m (`rayon_vide_gomme`, `mcf_editor/src/conception/nature.rs`). Capture à faire avec
  le nouvel exe.
- **Reste de Boss sur le point 2, commit 5800f6f19** : retrait au rayon ENTIER du disque, tous rayons (fait).
- **Retour de plantes corrigé, commit d58b5f6ab** (décision de Boss, piste a) : gomme sans fondu, texels à 0 jusqu'à
  r + `MARGE_GOMME_M` (5,66 m) ; test `gomme_aucune_plante_ne_revient_dans_le_disque` (3 m et 30 m) vert ;
  `EMPREINTE_PEINTE_V1` mise à jour (densité d'entrée changée, tirage non). Compte rendu envoyé à Boss.
- **Cercle de la gomme, commit 82d1541e3** (exigence de Boss) : cercle plein = rayon réglé, cercle clair =
  `nature::portee_gomme` (r + `MARGE_GOMME_M`). Deux cercles au lieu d'un : choix expliqué à Boss, sa réponse peut
  demander un seul cercle.
- **Consigne suivante reçue : C-2026-12-19-E7** (Boss, après E6, avant E4) : frottement statique du pneu dans
  `mcf_vehicule` (`pneu.rs`, `CourbePneu::efforts` : effort selon vx / VITESSE_PLANCHER, dérive 6,2 cm en 60 s sur
  pente 5 % au frein). Roue freinée ou bloquée : sous ~0,3 m/s, l'effort annule vx, borné par μ·Fz ; au-delà, elle
  glisse ; pas de saut d'effort. Tests : immobile pentes 5 % et 15 % au frein à main (< 1 cm en 60 s), glissement
  au-delà de l'adhérence, pas de vibration. Ne pas changer la tenue en roulage (mesurer avant/après sur un essai de
  virage existant). Prévenir Boss avec le commit (Game passera sa borne de 10 cm à 1 cm).
- Piège PC : Game compile (`rtl_vehicule`, G4) ; vérifier `Get-Process cargo,rustc` JUSTE avant chaque build et
  attendre 0 (deux chevauchements le 19/12, signalés à Boss).
- **Point 3 (à faire)** : sélectionner + déplacer au gizmo un arbre posé au pinceau. Les plantes viennent d'un
  tirage déterministe sur la densité (`mcf_vegetation`), pas d'une liste : il faut décider un format (ex. liste
  d'« exceptions » dans la végétation de la carte : plante tirée retirée + plante posée à la main), noter la décision.
- Comptes rendus des points 1 et 2 envoyés à Boss.

## 2026-12-18 (23 h) — E6 point 1 : cause des crashs trouvée, correctif de données posé ; code à faire (À LIRE EN PREMIER)

- **Preuves** : `%LOCALAPPDATA%\MCF-Engine\sante-editeur-2026-12-18-205116.csv` et `-211754.csv` (noms en heure UTC) :
  processus 1,8 → 6,5 Gio, système 94-96 %, `images_gpu` +441, images de 5 à 28 s à la fin. Aucun événement
  Windows de l'éditeur ; la fin de 22:15:17 coïncide avec un crash de `dwm.exe` (22:15:22, RTX 3060 Ti 8 Go).
- **Cause** : 1074 vignettes sur 1087 (`assets/bibliotheque/_vignettes`, régénérées le 18/12 à 17 h) en 1584×861
  au lieu de 256×256 (le générateur `--vignettes` a eu une fenêtre pleine taille). 5,2 Mio RAM + 5,2 Mio VRAM
  chacune, poignées fortes gardées toute la session (`bibliotheque.rs` `charger_vignettes`) : toutes = 5,5 Gio,
  une recherche (240) = 1,3 Gio. Bevy 0.20 : toute erreur de rendu (hors mémoire, périphérique perdu) fait
  `AppExit::error()` sans panique ni trace (`crates/bevy_render/src/error_handler.rs`, `RenderErrorHandler`).
- **Fait (hors git)** : vignettes recadrées au centre + réduites à 256 (`I:\cargo-cibles\essai-e6\reduire_vignettes.py`),
  originaux dans `I:\cargo-cibles\essai-e6\vignettes-1584x861`. 261 → 27 Mo. L'exe d'Aroun lit ce dossier par
  jonction : correctif actif sans nouvel exe. Remontée envoyée à Boss.
- **Reste point 1 (code, aucun .rs touché)** : a) générateur `vignettes::avancer` : recadrer + réduire l'image
  capturée à `COTE` avant `save_to_disk` (taille de fenêtre non garantie) ; b) `charger_vignettes` : refuser ou
  réduire une vignette > 256, `RenderAssetUsages::RENDER_WORLD` seul ; c) module `rapport_crash.rs` : crochet de
  panique (message, lieu, `Backtrace::force_capture`, version, dernières lignes du journal via
  `LogPlugin::custom_layer`) + `RenderErrorHandler` propre qui écrit le même rapport (type + description) avant
  de quitter ; fichier `crash-editeur-AAAA-MM-JJ-HHMMSS.txt` à côté de l'exe, sinon `%LOCALAPPDATA%\MCF-Engine`.
- **Point 2 (gomme), piste** : `nature_flux::fournir` attend `PAUSE_GESTE_S` (0,25 s) pendant le geste, puis
  `SourceNature::retoucher` (`mcf_monde/src/rendu/nature.rs:1481`) refait les chunks touchés par des tâches
  (`TACHES_EN_VOL` = 2 dans l'éditeur) ; les anciennes instances restent visibles jusqu'à la fin des tâches.
  Correctif proposé : pour la gomme, retirer tout de suite les instances dans le disque du coup (même image),
  puis laisser la régénération.

## 2026-12-18 (soir) — C-2026-12-18-E6 reçue ; E4 captures toujours en attente

- **Consigne en cours : C-2026-12-18-E6** (Boss) : texte complet dans
  `I:\Aa_MCF_Studio\orchestre\chef\consignes\C-2026-12-18-E6.md`. Commencer par le point 1 (crashs de l'éditeur :
  gomme de la nature ou recherche dans la bibliothèque). Puis : gomme à affichage immédiat, déplacer un arbre posé
  au pinceau, dessus de fondation non dessiné (`texture_manquante.png`), renommer la carte, Discord Rich Presence.
- Aroun utilise l'éditeur : ne pas le fermer, ne pas remplacer l'exe sans signal de Boss.
- **E4 (captures banque)** : pas faites. Créneau PC refusé pour le moment (Aroun, puis Game G3, puis Engine).
  Décision de Boss : **pas de `--release`**, profil dev, `-j 4`, chiffres indicatifs. Commande :
  `cargo run -p mcf_ambiance --example essai_banque -- --vue hall|coffres --mode avant|apres [--mesure --duree 20]`
  (cible `I:\cargo-cibles\moteur-dev`, `--position -4000,0`, `MCF_CAPTURE=<png>`). Rien compilé dans cette session.

## 2026-12-18 (17 h 45) — E5 FAITE, exe d'Aroun = 88905abdd, E4 : captures à faire

- **E4 (code)** : commit **1f1bb8ab9** (exposition adaptative bornée par volumes, ombres des N lampes proches,
  exemple `mcf_ambiance/examples/essai_banque.rs`, profil dev `line-tables-only`, `tools/menage-cible.ps1`).
  **Reste E4** : captures hall + salle des coffres avant/après et coût GPU avec `essai_banque` (GLB de la banque
  hors git, chez le jeu). Découpe des lumières par pièce = E5 « plus tard » (Boss).
- **E5 faite** : commits **c9d956040** + **88905abdd** (B0004 des lampes). Causes : 1 mer de nuit = écume en
  luminance de jour + reflet de l'ambiante « nuit lisible » (`mcf_meteo::lumiere_ciel`) ; 2 gomme : test de
  streaming vert, cause côté rendu NON trouvée ; 3 lune = vrai ciel, ligne « Lune visible » ; 4 lampadaires sans
  lumière (`conception/lampes.rs`) ; 5 jupe/talus : pas d'inversion dans le code, sol plat à l'écran = non jugé ;
  6 export : décor absent du catalogue du jeu (`completer_catalogue_decor`). Captures :
  `I:\cargo-cibles\essai-e5\captures\` (lanceur `essai-e5\lancer.ps1` ; `MCF_HEURE` est en HEURES).
- **Exe d'Aroun** = 88905abdd, SHA-256 `977608FE…D9AAAA`, ancien gardé (`MCF Engine avant 88905abdd E5 …exe`).
- **Bibliothèque vidée à 16 h 28 par Boss** (`git worktree remove` a suivi une jonction) puis restaurée (1 088/1 088,
  scripts dans `I:\cargo-cibles\essai-e5\`). Protection : `mcf/tools/retirer-worktree.ps1` (28b28a0ca).
  9 créations MCF réparées (`tools/bibliotheque/reparer_scenes_vides.py`, bd2a09571) ; originaux
  `.avant-reparation` dans `I:\game_dev\assets\nature_rp_mcf`. Banque V1 : refusée par Bevy, laissée (V2 de Codex).
  Les copies du dépôt du jeu (`assets/props/07_Campagne_Nature/{Beach/Seaweed_Patch_MCF,GroundCover/MCF}`) ont
  le même défaut : signalé à Boss.
- Mini-carte : 2 lancements sur 4 avec une image vide ou sans couleurs (caméra hors écran, une seule image au
  début) : défaut ancien probable, non traité.
- Ménage : `moteur-dev` 74,1 → 44,9 Go ; PDB des binaires de test /2 (`mcf_editor` 594 → 277 Mo).

## 2026-12-18 (12 h 30) — C-2026-12-18-E3 FAITE, E4 à faire

- **E3 fait** : crate `mcf_apparence`, commit **6829f018c** poussé. Tests `--lib` 9 verts, fmt + clippy verts.
  Spec `mcf/docs/apparence-joueur.md` § 7 (choix, format `apparence.json` v1, mesures dev, LOD proposé).
  Essai hors git : `I:\cargo-cibles\essai-apparence\` (GLB d'essai, `apparence.json`, captures `deux-*.png`,
  mesures `mesures\`, script Blender dans le scratchpad de la session, perdu possible).
- Reste ouvert E3 : hausse mémoire +0,25 Gio de « sans Apparence » à « avec Apparence » non expliquée.
- **E4 reçue (Boss)** : essai de la banque de Game (`docs/mesures/2026-12-18_essai_banque_g2.md` du jeu).
  1. Exposition adaptative bornée (EV100 ≈ 8 à 14, transition 1 à 2 s, zone forcée par volume intérieur).
  2. Ombres des points lumineux : N lampes les plus proches de la caméra (N réglable, 4 à 8), les autres sans ombre
     et coupées hors de leur pièce si possible. 3. LOD bâtiments : rien côté moteur.
  Critère : captures hall + salle des coffres avant/après, mesures brutes, coût GPU, commit sur main.
  Code et tests d'abord, sans build ; **créneau PC à demander à Boss** (Game passe après E3).
- Piège mémoire : un rust-analyzer de 4,7 Go d'une autre session claude (PID 23148) : ne pas l'arrêter ;
  relance -j 2 si un build est tué.

## 2026-12-18 — C-2026-12-18-E1 / E2 (À LIRE EN PREMIER)

- **E1 fait** : `codex/correctifs-moteur-1712` fusionnée (merge commit **9d203c76e**, poussé). Tests dev verts :
  monde 124, core 18, network 24, anim 7, ambiance 108, éditeur `--bins` 190 (`mcf_editor` n'a pas de lib).
  `cargo fmt --all` échoue sous Windows (os error 206) : fmt crate par crate.
- **G:\MCF-Engine sur main**. `stash@{0}` = todo.md d'Aroun (8 tâches éditeur) + catalogue.json (déjà dans main) :
  le laisser (décision de Boss). Sauvegarde des 2 fichiers retirés : `G:\MCF-Engine-sauvegardes\2026-12-18-avant-main\`.
- `codex/banque-centrale` : ne pas fusionner, ne pas supprimer (Boss). Codex refait la banque sur `codex/banque-centrale-v2`,
  relecture par Engine.
- **E2 fait** : exe d'Aroun = 9d203c76e, SHA-256 `20EE25D9…ADFFE7`, 3 sauvegardes gardées, capture
  `I:\cargo-cibles\essai-e3\captures\exe-9d203c76e-2026-12-18.png`. Incremental de `moteur-dev` vidé.
- **E2 point 4 FAIT : PR #204 fusionnée** (merge commit **463233704**, main à jour). Essai au créneau de Boss :
  fmt, clippy, `cargo test -p mcf_meteo` (tout vert), `demo_ambiance` s2 (dev). Captures dans
  `I:\cargo-cibles\essai-e3\captures\` : `pr204-s2.png`, `pr204-s2-sol-meteo.png` (300 images : chaussée encore
  presque sèche, mouillage 0,08/s), `pr204-s2-sol-meteo-1500.png` (25 s : reflets + ondes visibles). Lignes ERROR
  du journal = messages du chargeur Vulkan, aucune erreur de shader. **Coût GPU NON mesuré.** Worktree
  `G:\MCF-Engine-wt\eclaboussures` sans target, supprimable.
- (Historique) Attente du signal « PC libre » pour la PR #204 : Worktree `G:\MCF-Engine-wt\eclaboussures`, fusion de main
  commitée en local **c520ab920, NON poussée** (conflit du shader résolu : projection relative R4 gardée). Lancer le
  script `pr204.sh` (scratchpad de la session, sinon refaire : fmt + clippy `-p mcf_meteo -p mcf_ambiance --all-features`,
  `cargo test -p mcf_meteo`, build dev de `demo_ambiance --features rendu`, puis `--scene s2 --hors-ecran` avec et
  sans `--sol-meteo`, `MCF_IMAGES=300`, `MCF_CAPTURE`). Rendu bon → pousser, retirer le brouillon, fusionner (merge
  commit, `--repo MCF-Studio/MCF-Engine`). Coût GPU non mesuré : le dire.

## 2026-12-17 (soir) — collisions : ÉTAPE 3 faite (À LIRE EN PREMIER)

- `ChocVehicule` / `AutreChoc` dans `Vehicule::choc`, message `ChocSimule` du plugin, test
  `choc_contre_un_mur_de_face`, exemple `cout_collisions` (release : 13 min de compilation à -j 4).
- 74 tests OK, clippy propre, empreinte inchangée. Mesures brutes : spec § 9. Cibles du § 6 : mur 5,0 µs tenu,
  paire sans contact tenue ; paire en contact 24,6 µs (cible 5) et 100 véhicules 2,40 ms (cible 2) NON tenus
  (physique existante ≈ 2,3 ms à elle seule). Suite = décision de Boss (profil de la paire, sous-pas réduits loin
  des joueurs, îlots sur plusieurs cœurs). Essai à l'écran dans le jeu : Game (GameFixe).

## 2026-12-17 (après-midi) — collisions : ÉTAPE 2 c847ed592

- **c847ed592** : `sous_pas` coupé en `vitesses` / `positions` ; `avancer_monde(dt, &mut [EntreeVehicule], sol)`
  (tri par id, même sous-pas) ; `Vehicule::avancer` = `avancer_monde` à un véhicule. Résolution commune
  (`Corps`, `PointContact`, `resoudre`) : décor + caisse contre caisse (`points_entre_caisses`, paires proches une
  fois par pas fixe). Plugin : `avancer_monde` + composant `IdVehicule` (sinon bits de l'`Entity`).
- Tests `tests/collisions.rs` (7) OK, tous les tests de `mcf_vehicule` OK (73), clippy propre. Mesures : spec § 9
  (A pousse B : recouvrement 0,0 m ; scène de chocs bit à bit, empreinte `0x681c4d39dcf556bc` Windows).
- **SUIVANT = étape 3** (après accord de Boss) : événement `ChocVehicule { point, normale, impulsion_ns, autre }`
  (impulsion la plus forte par pas fixe), mesure du coût (release, sans mur / mur / N véhicules), note dans
  `vehicule.md`. Linux : empreinte à vérifier à la CI de mise en prod (si ≠ → feature `libm`, décision de Boss).
- Piège vu : une fois, l'édition de liens de l'exemple `demo_vehicule` a échoué (rust-lld) pendant les builds de
  Game ; relancé à `-j 2` PC libre : OK. Les véhicules `PiloteExterne` ne passent pas par le plugin : le jeu doit
  appeler `avancer_monde` lui-même avec tous ses véhicules pour qu'ils se touchent.

## 2026-12-17 (midi) — collisions des véhicules : spec 26f0b3343 + ÉTAPE 1 ea4fecf90 (À LIRE EN PREMIER)

- Spec `mcf/docs/vehicule-collisions.md` validée par Boss (le chef s'appelle maintenant « Boss »). § 9 = mesures.
- **ea4fecf90** : `Sol::plans_contre_boite` (défaut vide), `Boite`, `PlanDecor`, `plan_boite_contre_boite` (SAT),
  exemple `SolAvecBoites` ; `Vehicule::lire_decor` (1 fois par pas fixe, boîte gonflée) + `contacts_decor` (dans
  `sous_pas`, entre vitesses et positions ; impulsions, frottement, contact anticipé, sortie bornée). Tests
  `tests/collisions.rs` (5) OK, clippy propre. Compte rendu envoyé à Boss.
- **SUIVANT = étape 2** : couper `sous_pas` en vitesses / positions, `avancer_monde(&mut [EntreeVehicule], sol)`
  (tri par id réseau stable, même sous-pas pour tous), OBB contre OBB entre véhicules (réutiliser
  `plan_boite_contre_boite` + coins, 2 corps dynamiques), plugin `lib.rs:118` passé à `avancer_monde` ; tests 4
  (A pousse B, recouvrement ≤ 2 cm) et 5 (600 pas avec chocs ×2 = bit à bit, empreinte écrite dans le test).
  Décision de Boss : si Linux ≠ Windows sans libm → feature `libm` de bevy_math pour tout le moteur, coût noté.
- GameFixe implémente `plans_contre_boite` sur `MondeCollision` (forme envoyée) ; épinglage : Boss.
- Créneau : avant chaque cargo, `Get-Process cargo,rustc` vide (Game et GameFixe compilent aussi).

## 2026-12-17 (matin) — IK livrée à Game (68714f4a6) ; SUIVANT : collisions des véhicules (À LIRE EN PREMIER)

- Boss coordonne (session « Coordination équipe jeu et animations »). Priorités du 17/12 : 1) IK = FAIT ;
  2) collisions des véhicules (retour d'Aroun : la caisse traverse bâtiments et véhicules).
- **68714f4a6** : crate `mcf_anim` (IK deux os `resoudre_deux_os`, `IkDeuxOs`, `ViseeColonne`, sets
  `McfApresAnimSet`, `masque::*`). 12 tests, clippy propre. Écart 0,09 mm, solveur 195 ns, ECS ~570 ns/chaîne
  (dev). API envoyée à Game, état à Boss. Reste : masque pas vérifié sur un vrai `.glb` Mixamo (Game le verra).
  Les anciennes tâches du 16/12 (courbe 18-21 h, mémoire éditeur, Renfort) attendent derrière les collisions.
- **Collisions véhicules** (remontée de GameFixe) : `mcf_vehicule/src/physique.rs` ~l. 37 et 794 : seuls roues et
  coins de caisse touchent le `Sol` ; un coin enfoncé au-delà du seuil = « mur » et ne fait rien. À faire : caisse
  (boîte ou `-col`) contre décor statique et véhicule contre véhicule, impulsion + frottement, DÉTERMINISTE (serveur
  juge, client conducteur prédit avec le même code, bit à bit). Côté jeu : `MondeCollision` (OBB, maillages `-col`,
  plan) via `SolDecor` (rtl_vehicule) : il faut une requête « boîte contre décor » (trait `Sol` étendu ou trait à
  part). Critère : voiture contre mur = arrêt ou glissement sans traverser ; deux voitures se poussent sans se
  traverser ; test + coût mesuré. Aucun contournement côté jeu. Spec courte d'abord.
- Worktree de travail sur main : `G:\MCF-Engine-wt\main-direct` (détaché, à jour). Cible `I:\cargo-cibles\moteur-dev`.

## 2026-12-16 (20 h) — C-2026-12-16-E8 FAIT (À LIRE EN PREMIER)

- main **3a39d97d3** : aae2e9040 (fondus des plantes), 570bef976 + 158fddd11 (`saut_pixels`, `MCF_DISTANCE`),
  **3a39d97d3 = revert de 6327c18f2 (c)** : à 20 h la scène devenait presque noire, plus sombre qu'à 0 h
  (`...\recette-2026-12-16\editeur\planche-heures.png`). 20 h rose délavé = CONNU. Décision de Boss : (c) refait
  avec une courbe continue mesurée de 18 h à 21 h par pas de 15 min.
- Exe d'Aroun : 3a39d97d3, SHA-256 `80EEC0EC44F41318F9844CB2A2056FCFC5075C2BA4D944613C65F5463E6F371C`, sauvegarde
  « MCF Engine avant 3a39d97d3 plantes 2026-12-16-195314.exe ».
- Recette (`I:\Aa_MCF_Studio\orchestre\captures\recette-2026-12-16\editeur\`, scripts
  `I:\cargo-cibles\essai-e3\recette.ps1` + `vues-recette.sh`, copie de carte `carte-recette`) : 0 erreur, brique sans
  moiré à 70 m, nuages OK, plantes 3 grilles de points au lieu de 6 (CONNU), publication non essayée (pas d'option à
  blanc ; code inchangé depuis 79d685f27). Mémoire privée de l'éditeur 9,5 à 10,2 Go, comme l'ancien exe : À REGARDER.
- **[bevy-patch] 7dcbb945e mesuré, NON intégré** : saut à 3 m 0,286 → 0,102 px (max 1,13 → 0,50), à 1 m 0,49 → 0,10
  (max 2,03 → 0,50) ; critère < 0,05 px non atteint par cette mesure (reste = bord net sans MSAA ?) ; profondeur et
  ombres OK ; coût dans le bruit (CPU). Chiffres, planche et diff envoyés à Boss (issue Bevy = décision de Boss).
  Images : `I:\cargo-cibles\essai-e3\patch\{sans,avec}`, script `I:\cargo-cibles\essai-e3\saut2.py` (repère gris 196
  après tonemapping : `saut.py` de Renfort, seuil 245, ne le trouve pas) et `mesure-patch.ps1`.
- **Retour d'Aroun sur l'exe 3a39d97d3** : « les nuages ne bougent plus » quand la caméra tourne, « les couleurs sont
  cool ». Ciel et couleurs actuels = RÉFÉRENCE à ne pas dégrader ; témoin pour (c) : `planche-heures-final.png`.
  R8 passe APRÈS le lot 1 des reprises Bevy.
- En attente (demain, ordre de Boss) : (c) courbe 18 h-21 h ; mémoire de l'éditeur ; étape 1 de Renfort
  (`renfort/origine-etape-1`, 6 commits, compile + tests) ; R8 nuages en mouvement (`renfort/nuages-mouvement`,
  worktree `G:\MCF-Engine-wt\renfort-nuages-mouvement`, 5 commits, outil `mesurer_nuages` + options une par une).
- Pièges : `cargo` se lance depuis `mcf\` (espace séparé) ; PowerShell 5.1 lit un .ps1 sans BOM en ANSI (scripts en
  ASCII) ; le PC peut se mettre en veille (build arrêté 2 h 40 le 16/12) ; l'ombre des vues « plantes » : viser
  (−11186,6 ; 8403) à 30 m, lacet 0.

## 2026-12-16 (17 h) — brique et nuages RÉGLÉS (8b7e0838c) ; (a)(b)(c) préparés SANS cargo (À LIRE EN PREMIER)

- Poussé : E5 (astre enfant signalé), MCF_DIAG_MIP, E6 A+B, **cause finale de la brique** (bfb5ac801) :
  `let _ = assets.get_mut(id)` n'émet PAS `Modified` (`AssetMut`, `crates/bevy_asset/src/assets.rs:665-686`) ; il
  faut `into_inner()`. Nuages R3 et particules R4 de Renfort intégrés ; `demo_ocean` : `MCF_CAPTURE_IMAGE=1500`
  (à l'image 90 les shaders ne sont pas prêts sur ce PC). Mesure nuages : origine contre 90 km, écart 2,68 → 0,30.
- Exe d'Aroun : 8b7e0838c, SHA-256 `96227FBE4845313B25653B87B638D9D41230AF72AE6938E34D3107168BB9B5F7`.
- Commits LOCAUX (worktree `G:\MCF-Engine-wt\main-direct`), non compilés : aae2e9040 fondus des plantes ≤ 3 m ;
  6327c18f2 E7 (soleil sous l'horizon suit `intensite_environnement` si `couleur_par_le_ciel`, environnement à 1) ;
  570bef976 exemple `saut_pixels` (mesure du [bevy-patch] 7dcbb945e, script `I:\cargo-cibles\essai-e3\saut.py`).
- Ordre de Boss au prochain créneau : (a) mesure du patch (origine puis −11110,8349, sans puis avec patch ;
  critère < 0,05 px à 3 m, pas de trou de profondeur, ombres ponctuelle et spot, coût) ; (b) + (c) compilés,
  captures avant / après (plantes ; jeu ou éditeur à 19 h, 19 h 30, 20 h) ; puis étape 1 de l'origine de rendu
  (branche `renfort/origine-etape-1`, b44a4142d c8088caf8 f294385d4 : fmt, clippy, tests, test de référence des
  maillages de l'éditeur inchangé, écran : raccord de l'herbe, entrée de tunnel).
- **R7 de Renfort** (reçu 16/12) : la branche `renfort/origine-etape-1` a 6 commits (c4dcd0c05 b44a4142d c8088caf8
  f294385d4 e5302a109 cacf82ac6), non compilés. Test de garde `pas_de_nouvelle_coordonnee_de_carte_passee_en_f32`
  (plafonds par fichier) : le relancer APRÈS `cargo fmt`. Échec ou erreur de compilation → sortie brute à Renfort.
  Défaut pour l'étape 2 : `mcf_ambiance/src/lumieres.rs:312-314` et `416`, clé des lampadaires arrondie au mètre
  → passer par `vers_monde`.
- Pièges : la capture de `demo_ocean`/`saut_pixels` à l'image 90 est vide ; pas de fenêtre réduite pour les démos ;
  `$v` après `\\` dans bash est refusé (utiliser `/`) ; exe d'Aroun = build dans `G:\MCF-Engine-exe\mcf`.

## 2026-12-16 (14 h) — E2 + E3 POUSSÉS (main 79d685f27), exe d'Aroun posé ; E4 = côté jeu (À LIRE EN PREMIER)

- **E2** (3977ac4e7) : « Publier sur le jeu » livre tous les fichiers de la carte (plantes + LOD, modèles des fiches
  → `assets/batiments/`, décor → `assets/bibliotheque/`, textures des blocs → `assets/textures/bati/`, fichiers
  externes des GLB) ; un absent = refus. Refus si `main` du jeu a un changement de `carte/` que le disque n'a pas ;
  changé des deux côtés = confirmation. Base = `G:\MCF-Remember-this-life\.git\mcf-publication-derniere`
  (f27d71be écrit le 16/12 sur ordre de Boss ; ensuite réécrit à chaque publication directe).
- **E3** (79d685f27) : gigue des nuages attachée à la direction (`nuages_marche.wesl`, `gigue_direction`). Shader
  vérifié à l'exécution (0 erreur, nuages visibles). Rotation sur place PAS mesurée : `mcf.camera` tourne en orbite.
  Brique : pas de cause trouvée ; `MipmapsModeles::nb_sans_donnees` + avertissement ajoutés ; attendre les précisions
  d'Aroun (maison, scintillement ou échelle).
- **E4** : éditeur à 19 h 30, jour 172, latitude 43,6 : ÉCLAIRÉ (`I:\cargo-cibles\essai-e3\captures\planche-apres-1930.png`).
  Le noir du jeu vient du jeu : remontée faite à Boss (GlobalAmbientLight::NONE, composants de caméra, nuages).
- Exe d'Aroun : 79d685f27, SHA-256 `3FD2B00A1FB26FEA11C0FDDF6E45021028C50A11A1F93FAF151706EFD3DA4268`.
- Tests : glb 10/10, publication 16/16 ; clippy 0 (mcf_editor 2 variantes, mcf_monde, mcf_meteo).
- Pièges : captures en tâche de fond coupées par Claude Code (mémoire basse) → lancer l'éditeur au PREMIER PLAN ;
  un lancement = une heure (`MCF_HEURE` lu au démarrage seulement) ; minicarte blanche sur les captures (non cherché).

## 2026-12-16 (midi) — C-2026-12-16-E1 FAIT ; E7 retiré ; E8 plantes PRÉPARÉ sans compiler (À LIRE EN PREMIER)

- Exe d'Aroun posé sur **74d2626fe** : `G:\MCF-Engine-exe\mcf\crates\mcf_editor\MCF Engine.exe`, SHA-256
  `310BD2CF86976CD8FD4DA15B6335630FAB4820E6D0F272F2999E7E0291156B94`, sauvegarde « MCF Engine avant 74d2626fe E7 E8 N5
  2026-12-16-110235.exe ».
- **E7 : défaut d'origine NON REPRODUIT le 16/12.** Planches `I:\cargo-cibles\essai-e3\captures\planche-e7-2026-12-16.png`
  et `planche-e7-partagee-2026-12-16.png` : ombres au sol présentes, `ShadowLodOrigin` retiré ou non (écart 0 /
  0,12 %, arbres au vent), Plan actif compris. La capture AVANT date d'avant f8713c00e : elle ne mesure pas le patch.
  Décision de Boss : patchs retirés (commit `ef68c3025`, `crates/bevy_render` = état d'avant 6c521234a). Issue Bevy
  non publiée. Si Aroun revoit une ombre manquante : rouvrir avec sa capture. `ShadowLodOrigin` reste sur la caméra 3D.
- `fdac2f409` : import `ChunkNature` inutilisé (avertissement du build) corrigé.
- **E8 plantes** `012eea1ab` (publication.rs) : plantes des biomes ajoutées au catalogue du jeu si absentes, GLB +
  LOD copiés dans `<dépôt du jeu>/assets/props/07_Campagne_Nature/` (hors git). 3 tests.
- Les 3 commits (+ celui-ci) sont **LOCAUX** dans `G:\MCF-Engine-wt\main-direct` (HEAD détachée sur 74d2626fe),
  **NON COMPILÉS, NON POUSSÉS**. Au signal cargo de Boss (cible `I:\cargo-cibles\moteur-dev`, -j 4) :
  `cargo test -p mcf_editor --bins -j 4 publication`, `cargo test -p mcf_carte --lib -j 4 bibliotheque`,
  `cargo clippy -p mcf_editor -p mcf_carte -j 4`, `cargo check -p bevy_render`, puis
  `git push origin HEAD:main` et exe d'Aroun refait (§ 6 du skill chef).
- Scripts de capture : `I:\cargo-cibles\essai-e3\essai-ombres-p.ps1` / `bat30p.sh` (disposition partagée) ;
  `lancer-capture.ps1` pointe maintenant les assets sur `G:\MCF-Engine-exe`. Piège : `powershell -File` avec
  `-Noms a,b` passe UN seul nom : un nom par appel.

## RÈGLE PERMANENTE (Boss, 2026-12-15) — plugins du moteur sans rendu ni glTF

- Tout plugin du moteur doit tourner **sans panique** dans une appli sans rendu ni glTF (`MinimalPlugins` +
  `AssetPlugin`, comme les tests du jeu et un serveur). **Un test minimal de ce type est obligatoire** pour chaque
  plugin. Un système qui lit une ressource d'un plugin facultatif (`Assets<Gltf>`, `Assets<WorldAsset>`, rendu…)
  prend `Option<Res<…>>` ou `run_if(resource_exists::<…>)` : Bevy 0.20 panique sur un `Res` absent.
- Cause : 2 pannes le même jour (feux, puis fusion d0f6c2ce7 : `McfBatiPlugin` → `McfFusionPlugin` →
  `Res<Assets<Gltf>>` ; CI prod du jeu rouge, prod-2026-12-15-7). Exemple : `bati.rs`,
  test `appli_minimale_sans_rendu_ni_gltf`.

## 2026-12-15 (21 h 15) — C-2026-12-15-E7 + E8 POUSSÉS sur main `488a6aaf4` ; captures E7 À FAIRE (À LIRE EN PREMIER)

- Poussé sur ordre de Boss (choix a) : `6c521234a` [bevy-patch], `f446b6901`, `6eb2c3fdb` (E8), `488a6aaf4`
  [bevy-patch] (test sans hypothèse sur l'ordre des numéros d'entité : l'assertion `map_camera < camera_3d`
  échouait, l'ordre des bits d'`Entity` ne suit pas l'ordre de création ; le patch ne dépend pas de cet ordre).
- Preuves : `cargo test -p bevy_render --lib lod_view_world_position` 2/2 ; `cargo test -p mcf_editor --bins
  publication` 10/10 (dans `mcf/`, cible `I:\cargo-cibles\moteur-dev`) ; clippy `-p bevy_render` et
  `-p mcf_editor` sans avertissement dans notre code (2 avertissements amont dans `bevy_ecs`, pas touché).
  Aucun push réel sur le jeu.
- Build release des captures (`I:\cargo-cibles\essai-e3\build-profil.sh`, -j 4) ARRÊTÉ par le manque de mémoire
  à 20 h 52 (1er arrêt). Cargo orphelin arrêté par PID.
- Exe d'Aroun : PAS par Engine. Le script de Boss `I:\Aa_MCF_Studio\orchestre\publier-maj\` le refait sur
  origin/main.
- RESTE (créneau de Boss, après Nature N5 et Game G5) : build release `build-profil.sh` en -j 2 ; captures
  `essai-ombres-2.ps1` avec une variante `MCF_ESSAI_OMBRES=sans-lod-origine` (à ajouter au tableau
  `$variantes`), lacet 220 ; avant = `captures\AVANT-bat30-l220.png` (exe sans correctif) ; si bon : issue Bevy
  (`mcf/docs/amont/bevy-issue-ombres-lod.md`), puis passation.
- Erreur du jour : test lancé à la fin d'un PID de Nature, sans signal : sa release a été tuée. Attendre le mot
  « CRÉNEAU » de Boss.

## 2026-12-15 (21 h) — C-2026-12-15-E8 : « Publier sur le jeu » en commit direct, PRÉPARÉ sans compiler (À LIRE EN PREMIER)

- Consigne de Boss : Aroun veut au retour « l'engine prêt à bosser » et « un export pour le jeu directement ».
- `90e0df3d5` sur la même branche LOCALE `moteur/e7-ombres-lod` (après E7) : `publication.rs` pousse sur `main`
  du jeu (`pousser_direct`) ; validation inchangée ; si `main` a bougé : fetch, refus si `carte/`,
  `assets/batiments_col` ou `assets/bibliotheque.json` ont changé depuis la base validée, sinon rebase (3 envois
  au plus), rien de forcé. Message : SHA + « la mise à jour du serveur se fait avec publier-maj (Boss) ».
  Voie PR seulement avec `MCF_PUBLICATION_PR=1`.
- Tests (à lancer au créneau, binaire) : `cargo test -p mcf_editor --bins -j 2 publication` (cible moteur-dev) :
  `voie_directe_par_defaut`, `message_de_fin_et_refus`, `voie_directe_sur_depot_nu_temporaire` (dépôt nu
  temporaire, 3 cas : envoi, rebase, refus). AUCUN push réel sur le dépôt du jeu pendant les essais.
- Ordre au créneau : tests E7 + E8, clippy `-p bevy_render -p mcf_editor`, captures E7, fusion sur main, push,
  exe d'Aroun (E7 + curseurs + Nature + E8), passation.

## 2026-12-15 (20 h 30) — C-2026-12-15-E7 : patch Bevy des ombres PRÉPARÉ sans compiler (À LIRE EN PREMIER)

- Consigne de Boss (décision avec Aroun) : corriger dans le fork la recherche de la caméra d'une vue d'ombre
  directionnelle (`prepare_view_uniforms`), garder `ShadowLodOrigin` sur la caméra 3D.
- Branche LOCALE `moteur/e7-ombres-lod` (worktree main-direct), NON poussée, NON compilée :
  `566556ab1` `[bevy-patch]` (`bevy_render/src/view/mod.rs` : table `MainEntity` → position des vues caméra,
  fonction `lod_view_world_position`, 2 tests `lod_view_world_position_tests`) ;
  `1b81267db` option `MCF_ESSAI_OMBRES=sans-lod-origine` (trajet.rs), `mcf/docs/amont/patchs-bevy.md`
  (liste des 6 patchs), issue mise à jour (« fix applied in our fork »).
- Au créneau de Boss : `cargo test -p bevy_render --lib lod_view_world_position -j 2` (cible moteur-dev, racine
  du dépôt) ; clippy `-p bevy_render` ; `cargo test --bins` filtré de mcf_editor si trajet.rs le demande ;
  puis essai à l'écran (feature `trajet`, `MCF_ESSAI_OMBRES=sans-lod-origine`, avant = main sans patch /
  après = branche) avec captures ; puis fusion rapide sur main, push, exe d'Aroun (patch + curseurs + Nature).
- Le test unitaire prouve le choix de la position, pas l'ombre à l'écran : la preuve d'ombre = captures.
- Décision d'Aroun (via Boss, 20 h 40) : correctif dans le fork d'abord ; l'issue Bevy (avec la solution) est
  publiée SEULEMENT si les captures sans-lod-origine avant / après sont bonnes. Boss envoie le signal après Nature.

## 2026-12-15 (19 h 50) — curseurs egui sur le thème POUSSÉS, exe d'Aroun refait (À LIRE EN PREMIER)

- Consigne de Boss : les 27 `egui::Slider` bruts passent par `theme::curseur` / `theme::curseur_options`
  (pas, décimales, format, lecture, largeur du champ, `valider_a_la_fin`). Commit `29eb71579`, poussé sur main.
  Tests `theme::` 4 verts (dont `aucun_curseur_brut_hors_du_theme` et `curseur_ne_deborde_jamais_de_sa_ligne`),
  clippy `-p mcf_editor --all-targets` propre, `-j 2`. mcf_editor = binaire : `cargo test --bins`, pas `--lib`.
  egui 0.36 : `Context::run_ui`, les panneaux prennent un `&mut Ui`. Non vérifié : que le test de débordement
  échoue avec un `Slider` brut ; rendu à l'écran des panneaux modifiés.
- Exe d'Aroun refait depuis `7b2e9d746` (étalonnage, nuages dorés, herbe dense ; SANS les curseurs), release
  `-j 2` en 5,3 min, SHA 44298A87…7907EB36B, ancien « MCF Engine avant etalonnage nuages herbe dense
  2026-12-15-193158.exe ». Les curseurs iront dans l'exe suivant.
- 1er essai de test arrêté pour mémoire (rust-analyzer 23040 d'une autre session, ≈ 3 Go) ; relance `-j 2`
  accordée par Boss, passée. Ménage : `moteur-dev\debug\incremental` (3,2 Go).
- E3 étape 2 : toujours EN ATTENTE de Boss (mesure avec modèles impossible tant que la mémoire est juste).

## 2026-12-15 (18 h 40) — E3 étapes 0 et 1 FAITES, exe d'Aroun refait, ménage fait (À LIRE EN PREMIER)

- Étape 0 mesurée sur la carte d'Aroun **sans modèles** (décision de Boss après 2 arrêts pour mémoire), survol
  seul : mini-carte = scène Plan 35,3 i/s ; Plan inactif 60,0 i/s. Script `I:\cargo-cibles\essai-e3\mesure-leger.ps1`
  (retire les modèles du worktree pendant la mesure, puis les remet dans un `finally` ; si le shell est tué,
  vérifier `assets\batiments` (7 dossiers + catalogue) et la jonction `bibliotheque`, garage `assets\..\hors-e0`).
- Étape 1 : `99d080171` (`minicarte.rs`), poussé. Mesure e1 : **60,0 i/s** avec la vignette affichée (critère de
  Boss ≥ 59). Tableau dans `mcf/docs/e3-terrain-lointain.md`. Capture : `I:\cargo-cibles\essai-e3\captures\
  e1b-minicarte.png`. Piège vu : 2 images actives au 1er refait = image vide (pipelines en compilation) → caméra
  en HDR + 60 images au 1er refait. Non vérifié à l'écran : refait après un geste d'édition.
- Exe d'Aroun refait sur `99d080171`, SHA D329ACB7…8E7B22, ancien « MCF Engine avant minicarte image … ».
- Ménage : `G:\cargo-cibles\rtl-lot2` (21 Go), `I:\cargo-cibles\wt-s4`, `moteur-dev\debug\incremental`
  supprimés. Pas touché : `nature-dev` (27 Go, Nature), `jeu-dev` (Game), `G:\cargo-cibles\wt-*` (worktrees
  avec sources et assets, pas des caches).
- Étape 2 (macro-morceaux) : EN ATTENTE, décision de Boss après une mesure avec modèles (serveur ou PC libéré).

## 2026-12-15 (18 h 20) — exe d'Aroun REFAIT, mesure E3 arrêtée une 2e fois (mémoire) (À LIRE EN PREMIER)

- Exe d'Aroun posé sur main `e265b61b7` (crépuscule, slider, perso, Nature N4), SHA 791B8C1C…D70EE6817, ancien
  « MCF Engine avant crepuscule slider perso nature 2026-12-15-*.exe ». Pas d'essai à l'écran.
- Build `trajet` (`build-profil.sh`) fait sur `e265b61b7`. Mesure `e0-avec` arrêtée par le manque de mémoire,
  6 s après le lancement du 1er trajet (2e arrêt). Pas de relance sans accord de Boss. Cible `G:\cargo-cibles\mcf-exe`
  gardée pour la mesure ; ménage après la mesure.

## 2026-12-15 (17 h 35) — C-2026-12-15-E6 FAITE, mesures E3 étape 0 ARRÊTÉES (mémoire) (À LIRE EN PREMIER)

- Correctif CI prod : `6b231c919` (fusion : deux `run_if`), poussé, clippy + test `appli_minimale` verts.
- E6-1 perso : `perso_joueur_std.glb` du jeu (empreinte 28f525d9…, source `G:\cargo-cibles\wt-civil\assets\
  personnages\perso_joueur_std`) copié dans le worktree ET dans `G:\MCF-Engine-exe` (ancien gardé :
  `perso_joueur_std.avant_2026-12-15.glb`). Commit `bdea296b5` (`.sha256`). **Piège** : dans `G:\MCF-Engine-exe`,
  le `.sha256` est modifié localement : faire `git checkout -- <fichier>` avant de mettre ce worktree à jour.
  Pas de capture en marche : la marche demande le focus clavier (interdit). À faire : déclencheur d'essai, ou
  contrôle visuel d'Aroun.
- E6-3 crépuscule : `f4203baa8`. Cause : `AtmosphereEnvironmentMapLight` claire sous l'horizon + EV qui descend à 3 ;
  nuages éclairés par le soleil couché. `intensite_environnement` (mcf_ambiance), `facteur_horizon` (mcf_meteo
  nuages.rs). Planches : `I:\cargo-cibles\essai-e3\captures\planche-crep-*.png`, script `essai-crepuscule.sh`.
  Reste à Nature : 18 h 30 un peu pâle, couleur des nuages au coucher, étalonnage par heure.
- E6-2 slider : `63a72b303` (`theme::curseur`, champ de largeur fixe). Reproduit et corrigé à l'écran
  (`fenetre.ps1` : capture PrintWindow, clic, saisie au pavé numérique). Les 27 curseurs egui bruts : non traités.
- E3 étape 0 : `ebb7711d0` compilé (release + clippy `remote,trajet` verts), poussé. Mesure `e0-avec` arrêtée par
  le manque de mémoire au 1er trajet (17 h 24). Pas de relance sans accord. Prochaine action, avec l'accord de
  Boss : `mesure.ps1 -Phase e0-avec -Essai "repartition"` puis `-Phase e0-sans -Essai "repartition,sans-minicarte"`.
- Exe d'Aroun (`G:\MCF-Engine-exe`) : PAS refait (seul le perso y est copié).
- **Décision de Boss (17 h 45)** : PC rendu à Nature. Ordre ensuite : (1) attendre le message de fin de Nature ;
  (2) rebuild release (`build-profil.sh`, main à jour avec le travail de Nature), les 2 mesures E3, lignes
  REPARTITION, tableau ; (3) exe d'Aroun refait UNE fois avec tout (crépuscule, slider, Nature) ; (4) ménage des
  cibles. Plus tard, pas urgent : passer les 27 curseurs egui bruts sur `theme::curseur`. Perso : contrôle visuel
  demandé à Aroun par Boss.

## 2026-12-15 (16 h 45) — CI prod du jeu rouge : correctif de la fusion POUSSÉ sans compiler

- `810c25501` sur main : `poser_scenes` (fusion.rs) seulement avec `Assets<Gltf>` et `Assets<WorldAsset>` ;
  test `appli_minimale_sans_rendu_ni_gltf` (bati.rs). Poussé SANS test local, décision de Boss (mémoire prise par
  l'éditeur d'Aroun). **À faire au prochain créneau** : `cargo test -p mcf_monde --lib appli_minimale` (dans
  `mcf/`, cible `I:\cargo-cibles\moteur-dev`). Sha envoyé à Boss et à Game (MOTEUR.rev, tag prod-8).
- Règle dans `CLAUDE.md` du moteur : en attente de l'accord direct d'Aroun (pas sur demande d'une session).
- Info de Nature (pour E3, plus tard) : ombres d'arbres nettes à 60 m, aucune à 200 m de biais (fin de cascade
  ou `PorteeOmbres` ?).
- Worktree `G:\MCF-Engine-wt\fix-fusion` : poussé, supprimable.

## 2026-12-15 (16 h) — C-2026-12-15-E3 : étape 0 PRÉPARÉE sans compiler, attente du créneau (À LIRE EN PREMIER)

- Commit LOCAL `a1daa2b91` (worktree `main-direct`, HEAD détachée, 1 commit devant origin/main, NON poussé :
  pas encore compilé). `trajet.rs` (feature `trajet`) : `MCF_ESSAI_OMBRES=repartition` = journal
  `REPARTITION camera <e> vue=… actif=… ordre=… total=… grossier=<entités>/<matériaux> …` toutes les 120 images
  (catégories : grossier, fin, plan_terrain, plan_courbes, plan_autre, bati, modeles, decor, nature, autre ; classées
  par marqueur sur l'entité ou un ancêtre, 12 au plus) ; `sans-minicarte` = caméra Plan inactive hors disposition
  « plan ». Marqueurs `ModeleDecor`, `ChunkNature`, `modeles::ModeleBatiment` passés en `pub(super)`.
- `I:\cargo-cibles\essai-e3\mesure.ps1` : nouveau paramètre `-Essai "repartition"` (copie d'origine :
  `mesure.ps1.avant-repartition`). Comparer `repartition` et `repartition,sans-minicarte` (mêmes journaux des deux
  côtés), phases distinctes (`-Phase e0-avec`, `-Phase e0-sans`).
- Au créneau : build par `build-profil.sh` (vérifier qu'il active `trajet`), clippy
  `-p mcf_editor --features remote,trajet -D warnings`, puis les deux mesures, puis push `HEAD:main`.

## 2026-12-15 (15 h 30) — C-2026-12-15-E3 : spec du terrain lointain ACCORDÉE, attente du créneau (À LIRE EN PREMIER)

- Spec : `mcf/docs/e3-terrain-lointain.md` (`89ecbbcf0`). Constat : 3 969 morceaux de terrain × 3 (3D, Plan,
  courbes du Plan) ; en vue « perspective » le Plan reste actif (mini-carte) et voit toute la carte. Ordre proposé :
  0) mesure de répartition (journal par catégorie et par vue, + mesure sans mini-carte) ; 1) mini-carte en image ;
  2) macro-morceaux 3D au-delà de 3 km.
- **Boss a ACCORDÉ 0 → 1 → 2**, avec des conditions pour l'étape 1 (écrites dans la spec) : éléments mobiles en
  UI par-dessus l'image ; image refaite après un geste (avec un délai) et au clic ; scène Plan et courbes actives
  seulement en vue Plan en grand. Étape 2 désactivée par défaut dans le jeu. Prochain créneau : après Game (G2)
  et Nature (imposteurs), sur signal de Boss. Rien de compilé depuis le rendu du PC.
- Les fichiers `trajet.rs` et `camera.rs` sont commités. Worktree `main-direct` propre (sauf copies hors git des
  modèles et jonction `bibliotheque` : ne pas supprimer avant la fin d'E3).

## 2026-12-15 (15 h) — C-2026-12-15-E3 : OMBRES CORRIGÉES, exe d'Aroun refait (À LIRE EN PREMIER)

- Cause (défaut de Bevy amont) : position de LOD des `VisibilityRange` d'une vue d'ombre du soleil cherchée avec
  une entité du monde principal dans une requête du monde de rendu (`prepare_view_uniforms`, `auxiliary_entity`) :
  échec, repli sur `ShadowLodOrigin` = caméra de fenêtre au plus petit numéro = le Plan, très haut. Tous les
  modèles à portée sortaient des cartes d'ombre. Preuves : avec / sans ombres 0,06 % de pixels changés ; dalle
  témoin sans portée = ombre nette. Variantes standard, sans-ciel, sans-brume, biais0, une-camera : sans effet.
- Correctif `f8713c00e` : `ShadowLodOrigin` sur la caméra 3D (`conception/camera.rs`). Outil d'essai `8369492bc`
  (`trajet.rs`, feature `trajet` : `MCF_ESSAI_OMBRES` = sans-ciel, sans-brume, biais0, standard, une-camera,
  sans-ombres, temoin ; `MCF_ESSAI_SOLEIL_DEG` ; journal `OMBRES`). Scripts : `I:\cargo-cibles\essai-e3\
  essai-ombres-2.ps1 -Noms … -Lacets "220"` + `bat30.sh`. Captures : `captures\AVANT-bat30-l220.png`,
  `o-base-bat30-l220.png` (midi), `o-soleil15-bat30-l220.png` (soleil bas). Le soleil est à 220° : une vue au
  lacet 40 ou 250 a le soleil dans le dos (ombres cachées derrière les objets).
- Exe d'Aroun refait depuis main `8369492bc` (`G:\MCF-Engine-exe`, SHA vérifié, ancien = « avant ombres E3 »).
  Le worktree `G:\MCF-Engine-exe` est passé sur origin/main ; l'ancien commit temporaire reste dans la branche
  `essai/s2-rejeu`.
- Contrôles : clippy `-p mcf_editor --features remote,trajet -D warnings` vert ; tests `trajet` 2/2.
- Ménage : `I:\cargo-cibles\mcf-exe` supprimé. PC rendu à Boss (Game : ShadowLodOrigin dans le jeu ; Nature :
  arbres à 200 m avec ombres).
- À faire : issue Bevy prête en texte, NON publiée : `mcf/docs/amont/bevy-issue-ombres-lod.md` (accord d'Aroun
  avant publication). Puis spec courte du terrain lointain regroupé (sans compiler), puis code au créneau.

## 2026-12-15 (soir) — C-2026-12-15-E3 : ORDRE DE BOSS (À LIRE EN PREMIER)

Décisions de Boss (déjà prises, ne pas redemander), dans l'ordre :
1. **Priorité n° 1 : ombres portées absentes au sol.** Outil prêt, NON commité, NON compilé :
   `mcf/crates/mcf_editor/src/conception/trajet.rs` (`EssaiOmbres`, feature `trajet`) : `MCF_ESSAI_OMBRES` =
   `sans-ciel`, `sans-brume`, `biais0`, `standard` (terrain en `StandardMaterial` gris), combinables ;
   `MCF_ESSAI_SOLEIL_DEG` = hauteur du soleil. Plan : 7 variantes × 4 vues. Au créneau : compiler, faire l'essai,
   trouver la cause, corriger, captures AVANT / APRÈS (bâtiment à midi et au soleil bas, lisière de forêt).
2. Exe d'Aroun refait juste après la correction des ombres, puis ménage des cibles (I: presque plein).
3. Performance ensuite : (1) **terrain lointain regroupé d'abord** (les entités pèsent plus que les lots ; le
   dédoublonnage de 160 matériaux a donné seulement +7 %) ; (2) `MateriauMeteo` « bindless » seulement si (1) ne
   suffit pas.
Créneau PC : Nature l'a (N3-3). Engine passe juste après, sur signal de Boss. Ne rien compiler avant.
Règles de VITESSE (Boss, Aroun trouve trop long) : un seul build à la fois, -j 4 ; pas de suite complète de
l'éditeur (clippy + tests filtrés des modules touchés + essai à l'écran) ; essai des ombres d'abord « standard » et
« sans-ciel », 1 vue (bâtiment à 30 m), les 7 × 4 seulement si besoin ; correction + exe d'Aroun dans le MÊME build
release. Objectif : 45 min après le début du créneau. `debug\incremental` de moteur-dev supprimé par Nature :
1er build dev plus long.

## 2026-12-15 (après-midi) — C-2026-12-15-E3 : pistes mesurées AVEC les modèles (À LIRE EN PREMIER)

Poussé sur main : `8f0e73672` (fusion compilée, tests corrigés, clippy), `f5e4f6ae5` (3 cascades par défaut, mise
en garde des modèles manquants, compteurs du dédoublonnage), puis ce commit (doc). Détail et tableaux : section
« Créneau du 15/12 après-midi » de `mcf/docs/mesures/2026-12-15-e3-apres.md`.
- **Biais trouvé** : toutes les mesures E3 d'avant tournaient SANS modèles (worktree sans assets hors git ; dossier
  des modèles = `CARGO_MANIFEST_DIR`). Corrigé dans le worktree : copies des dossiers `batiments\*` hors git (une
  jonction est refusée par `modele_present`) + jonction `bibliotheque`. Ne pas les supprimer avant la fin d'E3.
- Fusion des sous-maillages : 0 gain (catalogue déjà en un maillage par matériau). Dédoublonnage : +7 %.
  3 cascades : +20 %, adoptées (captures sans perte visible ; mais aucune ombre portée visible au sol dans
  aucune version, AVANT compris : défaut à part, signalé à Boss).
- AVANT / APRÈS avec modèles : carte d'Aroun 8,0–8,4 → 31,6–31,9 i/s ; dense 2,0–2,2 → 6,9–7,2. **< 60 i/s.**
Reste E3 : décision de Boss sur la piste suivante (terrain lointain regroupé, ≈ 10 800 entités ; ou
`MateriauMeteo` « bindless », spec courte d'abord) ; exe d'Aroun refait ; ménage des cibles.
Outils hors git (`I:\cargo-cibles\essai-e3\`) : `pistes.ps1`, `mesure.ps1 -Phase x -Exe y`, `tableau.py`,
`lancer-capture.ps1` + `pont.py` + `captures.sh <étiquette>` (pont en lecture seule, profil isolé : l'outil MCP
mcf-engine ne voit pas ce profil, passer par `pont.py`).

## 2026-12-15 (midi) — C-2026-12-15-E3 : pistes a, b, c PRÉPARÉES sans compiler (À LIRE EN PREMIER)

Commits LOCAUX (2), **non poussés, non compilés** (worktree `G:\MCF-Engine-wt\main-direct`, HEAD détachée) : voir
`git log -2`. Détail et analyse : section « Pistes préparées sans compiler »
de `mcf/docs/mesures/2026-12-15-e3-apres.md`.
- (a) `mcf_monde/src/rendu/fusion.rs` (`McfFusionPlugin`, `ModeleAFusionner`, `ReglagesFusion`, `BilanFusion`) :
  scène fusionnée une fois par `.glb`, branchée dans `bati.rs::poser`, éditeur `modeles.rs` / `decor.rs`.
  `MCF_SANS_FUSION=1` = sans fusion (mesure A/B).
- (b) Lu dans Bevy : 2 bind groups par lot × vue × phase refaits à chaque image ; un lot par matériau, car
  `MateriauMeteo` n'est pas « bindless ». (a) ne réduit pas ce coût. Pistes plus fortes à proposer à Boss.
- (c) `MCF_CASCADES=1..4` (éditeur, `portee_ombres`) ; défaut toujours 4.
- (b1) Décision de Boss : dédoublonnage des matériaux identiques, codé dans `fusion.rs` (`dedoublonner_monde`,
  `cle_materiau`, `cle_image`), mesuré à part : `MCF_SANS_DEDOUBLONNAGE=1`. `ReglagesFusion { fusion, dedoublonnage }`.
  Ensuite, si < 60 i/s : `MateriauMeteo` « bindless » (accordé, spec courte d'abord). `[bevy-patch]` : avec accord.
Au créneau, dans l'ordre : `cargo check -p mcf_monde --features rendu` puis éditeur (cible `I:\cargo-cibles\moteur-dev`,
-j 4) ; corriger ; tests `-p mcf_monde --features rendu --lib fusion` + `--ignored fusion_reelle` (MCF_MODELES_JEU) ; tests `materiaux_identiques_meme_cle` ;
fmt, clippy ciblé ; push `HEAD:main` (rebase avant) ; captures des ombres AVANT / APRÈS (obligatoires) ; une mesure
par piste (`profil.ps1`, sans `profil-fichier`).

## 2026-12-15 (fin de matinée) — C-2026-12-15-E3 EN COURS : causes A et B corrigées

Partage (Boss, décision d'Aroun) : Engine = E3 seulement ; E2/E4 = Nature. Créneau PC donné par Boss (attendre
son signal, même pour un `cargo check`). Règle de Boss : arrêt pour mémoire = 1 relance à -j 2 sans demander,
message seulement au 2e arrêt. Ne pas lancer tous les binaires de test de mcf_meteo (mémoire) : `--lib --test abris`.

Poussé sur main (worktree `G:\MCF-Engine-wt\main-direct`, HEAD détachée, push `HEAD:main`) :
`050ba38bf` bâti sur `flux` + `Flux::avec_marge` ; `6e1ff1bd5` retrait de `retirer` ; `e6f692cc9` abris (B1) ;
`bcc5a6c5a` `PorteeOmbres` (A) ; `ccc3a82a0` diagnostic `trajet` ; `25e4c0e5d` rivage (B2) ;
`be08b6ceb` `MCF_TRAJET_SANS_VSYNC=1`.
Mesures et causes : `mcf/docs/mesures/2026-12-15-e3-apres.md` (à lire). Carte d'Aroun survol 12,3 → 29,0 i/s,
dense 2,3 → 6,0 i/s. **Cible ≥ 60 i/s NON atteinte.**

**Ordre de Boss (après le compte rendu)** : pendant le créneau de Nature, SANS compiler, préparer dans l'ordre :
(a) fusion des sous-maillages par matériau au chargement des bâtiments et du décor (racine du reste), en gardant
hors fusion les nœuds nommés que le jeu utilise (portes, `-col`, PHARE_*, etc. : relire `NoeudModele`,
`pose_dans_racine` dans `mcf_monde/src/rendu/bati.rs`) ; (b) lire dans Bevy pourquoi `prepare_preprocess_bind_groups`
coûte 8 ms ; (c) 3 cascades au lieu de 4, à mesurer. Au créneau : captures des ombres avant / après
(OBLIGATOIRES avant publication par Boss), puis une mesure par piste.

Reste à faire pour E3 :
1. Captures des ombres avant / après (même vue, hauteur d'homme ET 150 m ; condition de Boss : aucune perte de
   près ; pas de bâtiment qui flotte au-delà de 1 200 m). Exe AVANT : `I:\cargo-cibles\essai-e3\exe-avant\
   mcf_editor.exe` (remote, trajet) ; skill `mcf-essai-ecran`.
2. Coût restant (profil `profil-apres`, 34,5 ms) : `write_binned_instance_buffers<Shadow>` 8,3 ms,
   `prepare_preprocess_bind_groups` 8,1, `queue_submit` 6,4, encodage des passes ≈ 11. Croît avec les entités
   maillées (10 809 pour 73 bâtiments + 483 objets : sous-maillages des glTF). Pistes, à mesurer une par une :
   3 cascades au lieu de 4 ; moins d'entités (fusion des sous-maillages par matériau au chargement des modèles) ;
   pourquoi `prepare_preprocess_bind_groups` coûte 8 ms (lire `bevy_pbr/src/render/gpu_preprocess.rs`).
3. Trajet voiture après B2 : non mesuré. Puis exe d'Aroun refait (critère de fin), ménage des cibles.
Jeu : B1/B2 corrigés aussi pour lui (mêmes plugins mcf_meteo) ; A ne change rien au jeu sans la ressource
`PorteeOmbres` (suite pour Game, notée par Boss). Test du jeu sur le flux : fait par Boss (worktree I:\boss-build).
Outils (hors git, `I:\cargo-cibles\essai-e3\`) : `build-profil.sh` (cible `G:\cargo-cibles\mcf-exe`, sans LTO,
features dans le script : en ce moment `remote,trajet,profil-fichier` → retirer `profil-fichier` pour une mesure),
`profil.ps1 -Phase <x> -Cartes aroun,dense -Trajet survol|voiture [-SansVsync]`, `lire_trace.py <trace> <s> <images>`
(trace Chrome de 1 à 2 Go : la supprimer après lecture, disque I: presque plein), `mesure.ps1`.
Après E3 : neige d'altitude dans le jeu (`rendu/revetement.rs` → `NeigeAltitudeRendu`), noté par Boss.

## 2026-12-15 — C-2026-12-15-E1 reprise et FAITE (À LIRE EN PREMIER)

Commits directs sur main (worktree `G:\MCF-Engine-wt\main-direct`, HEAD détachée, push `HEAD:main`) :
- `d52d06524` manette active (`mcf_vehicule::ManetteActive`, `manette::installer`) : conduite, vibrations, vol,
  éditeur (promenade, navires), démo. Pas essayé avec les 2 manettes d'Aroun : à valider par lui.
- `4e4aad0fa` bruit d'air coupé en voiture ; crissement (1,6-3 × pic, 2,5-6 m/s) et fumée (1,6-3 × pic, 4-14 m/s)
  moins sensibles ; adhérence latérale ×1,2 jusqu'à 50 km/h, ×1 à 90 km/h (`pneu::facteur_lateral_ville`).
  Valeurs avant dans le message de commit. Pas essayé en conduite.
- `02ebd6984` `ModeleFeux { vehicule }` + `McfVehiculeFeuxPlugin` (demande de Game : modèle sur un nœud de scène à
  part). Game câble les touches et la réplication (G1).
Contrôle : check éditeur + vol + démo, tests `mcf_vehicule --lib` 44/44, `mcf_core --features son son_mobilite`
11/11, clippy `-D warnings` sur mcf_vehicule, mcf_core, mcf_vol, rustfmt des fichiers. Pas de build release.
Pendant le créneau : builds du Studio lancés par Codex hors équipe (Boss : ne rien arrêter).

## 2026-12-15 — C-2026-12-15-E1 suspendue par Aroun (À LIRE EN PREMIER)

Consigne de Boss (retours d'Aroun sur la conduite, moteur `34af3cf47`), un commit direct sur `main` par point :
1. manette qui ne marche plus (éditeur et jeu) ; 2. retirer le souffle (vent) du son en voiture ; 3. crissement et
fumée des pneus seulement sur gros dérapage ou burn (valeur avant / après) ; 4. plus d'adhérence latérale à vitesse
ville (valeur avant / après) ; 5. clignotants (existent déjà : `mcf_vehicule::feux`, `Clignotant`, touches 1/2/3 et
croix) et phares du pickup à vérifier ; Game câble les touches (G1). Cible `I:\cargo-cibles\moteur-dev`, créneau PC
à demander à Boss, pas de PR ni de CI.

Point faits : aucun. Aucun build lancé.

Point 1 en cours (worktree `G:\MCF-Engine-wt\main-direct`, HEAD détachée = `origin/main` `34af3cf47`) :
- Cause probable : Windows voit 2 manettes chez Aroun (« Manette Xbox One » `VID_045E&PID_02EA` et
  « Contrôleur XBOX 360 pour Windows » `VID_16D0&PID_12F7`). Le code prend `manettes.iter().next()` : il peut lire
  la manette qui ne bouge pas. Ni le code manette (dernier changement 06/12) ni gilrs (0.11.2) n'ont changé.
- Fichier NON commité, NON compilé : `mcf/crates/mcf_vehicule/src/manette.rs` (marqueur `ManetteActive` sur la
  dernière manette qui a servi, `ManetteActivePlugin`, `installer(app)`, 3 tests de `elue`).
- Prochaine action : `#[cfg(feature = "rendu")] pub mod manette;` dans `lib.rs` ; appeler `manette::installer` dans
  `McfVehiculeEntreesPlugin` ; filtrer `With<ManetteActive>` dans `entree.rs` (l. 136, 260), `mcf_vol/src/entree.rs`
  (l. 66 ; ajouter `mcf_vehicule/rendu` à la feature `rendu` de mcf_vol, appeler `installer`), éditeur
  `conception/promenade.rs` (l. 1060, 1260) et `conception/navires.rs` (l. 186, 319) ; démo `demo_vehicule.rs` l. 576.
  Puis check + test `-p mcf_vehicule --lib`, fmt, clippy ciblé, commit, push `HEAD:main`. Prévenir Game : son jeu
  doit filtrer avec `ManetteActive` s'il lit la manette lui-même.

## 2026-12-15, 2 h — Reprise à froid dans un nouvel environnement (À LIRE EN PREMIER)

L'ancien environnement refusait aux agents `git fetch/merge`, `cargo fmt`, `cargo clippy` et `gh` : ces étapes restent à faire.

### État des branches (vérifié avec git le 2026-12-15 vers 2 h, SANS fetch)

- `editeur/tunnels-routes` (worktree `G:\MCF-Engine-wt\brume-viewport`) : poussée, suit `origin/editeur/tunnels-routes`.
  Sur origin : `a26194e8f` (passation, faits seulement) > `586e99036` (Codex : verrouillage global des routes, fusion des
  tronçons compatibles) > `9537405c9` (tunnels routiers : portails, relief, vues, phares) > `9cbb78cec` (#242).
  Le commit de cette passation est local, NON poussé. Base = `codex/tunnels-editeur` (`586e99036`, worktree Codex
  `C:\Users\mcfam\.codex\worktrees\tunnels\MCF-Engine`) : en avance de 2, en retard de 15 sur la ref locale
  `origin/main` (`3e70b02a4`, pas de fetch depuis : refaire `git fetch`).
- `editeur/routes-verrou-fusion` (worktree `G:\MCF-Engine-wt\routes-fusion`) : brouillon `89fd457a8` (non compilé) sur
  origin, REMPLACÉ par `586e99036`. Commit local `6d4503a9f` (`REMPLACEE.md`) NON poussé. Ne pas réappliquer, ne pas
  supprimer.
- `G:\MCF-Engine` : sur `codex/banque-centrale` (`6efea449f`). Ne jamais changer sa branche.
- Tâche `t-ux9w48` (registre de l'équipe, en cours, Engine Dev), intitulée « carte/conception-2d-3d » : la carte est
  dans main (registre) ; la tâche porte maintenant sur l'intégration de `editeur/tunnels-routes`. La branche locale
  `carte/conception-2d-3d` (`fb46cc8fe`) a 1 commit non poussé : ne rien en faire sans décision.

### Reste à faire, dans l'ordre (worktree brume-viewport, branche `editeur/tunnels-routes`)

1. `git fetch origin` puis `git merge origin/main`. Conflit attendu sur l'en-tête de ce fichier (section E10 de
   `a51256d3e`) : garder les deux contenus, sections les plus récentes en haut.
2. Dans `mcf/` : `cargo fmt --all -- --check`.
3. Dans `mcf/` : clippy avec `-D warnings` (commande exacte : `CLAUDE.md` d'origin/main, règle E10).
4. `mcf:check` et `mcf:test` (cargo check / cargo test dans `mcf/`) sur le résultat de la fusion. Référence avant
   fusion, `586e99036` seul : check OK (4 min 08 s), test OK (1197 s, 0 échec).
5. Pousser sans force, puis PR vers main (`gh pr create --base main --head editeur/tunnels-routes` ; lien :
   https://github.com/MCF-Studio/MCF-Engine/pull/new/editeur/tunnels-routes), ou fusion sur main selon E10 (commit
   direct sur main, CI manuelle) si Boss / Aroun le décident.
6. Fermer `t-ux9w48` avec les preuves (sorties des commandes, hashes, lien de la PR).

### Décisions en attente d'Aroun

- Pousser ou non `6d4503a9f` (marqueur « remplacée » de `editeur/routes-verrou-fusion`).
- PR ou fusion directe sur main (E10).

### Standards à respecter (compatibilité entre outils MCF)

- Repère commun : Y vers le haut, main droite, avant = −Z, mètres ; identique à Godot et à `.mcfmap`, aucune conversion.
- `.mcfmap`, `.mcf`, `.uimcf` : non fiables, validation stricte, jamais d'exécution de code venant d'eux. Formats
  versionnés : relire les anciennes versions (ex. `mcfbatiments` v3, v2 écrite s'il n'y a pas de fondation).
- Notre code dans `mcf/` ; Bevy amont seulement en commit `[bevy-patch]` mesuré (chiffre avant / après).
- Avant chaque commit : `fmt --check` + clippy `-D warnings` dans `mcf/` (E10). Nouvelle crate : licence + `cargo deny`.
- Changement d'API qui touche le jeu (`G:\MCF-Remember-this-life`) : prévenir Jess / Game ; ne pas modifier le dépôt du jeu.
- Interdits : push forcé, tag `prod-*`, build release sans accord, changer la branche de `G:\MCF-Engine`, commiter
  `todo.md` ou `cartes_sauvegarde_*`. Français partout (code, docs, commits).

## 2026-12-14 — Routes et tunnels (Codex, branche editeur/tunnels-routes)

- Brouillon `89fd457a8` (`editeur/routes-verrou-fusion`, non compilé) repris et remplacé par `586e99036` :
  verrouillage global des routes et fusion des tronçons compatibles, indexée, testée, accessible dans Réseau.
  Ne pas réappliquer le brouillon.
- Correctif des tunnels routiers (portails, relief, vues, phares) : `9537405c9`.
- Reste : fusionner origin/main dans la branche (conflit attendu sur l'en-tête de ce fichier) avant intégration.

## 2026-12-14 — E10 en place, S3 + S4 a fusionnées (À LIRE EN PREMIER)

- **Règle E10 (accord d'Aroun, 2026-12-14)** : commit direct sur `main`, sans PR ni CI. `mcf-ci.yml` part seulement à la
  main ou sur un tag `prod-*` (Boss le pose) ; `mcf-fuzz.yml` à la main seulement (a16024bdd). Avant chaque commit :
  `cargo fmt --check` + `cargo clippy -p <crate> --all-targets -j 4 -- -D warnings`, dans `mcf/`, **après avoir
  demandé le créneau PC à Boss** (même pour un clippy). Interdits : push forcé, tag `prod-*`, build release local.
  Règle aussi écrite dans `CLAUDE.md` (87e60e5d7).
- Fusionnées sur preuves locales : S3 a/b/c (#243, 1d3cde6b5 : outil Mesurer, cotes, longueur tapée) et S4 a
  (#244, 34f8e55ea : `mcf_carte::controle`). Clippy `mcf_editor` propre (5 min 09 s). Aucun essai à l'écran de S3 :
  il se fera sur l'exe unique.
- Piège : `cargo clippy -p mcf_editor` se lance dans `mcf/` (espace de travail à part), pas à la racine.
- Écran noir « morph + skin » (GLB v17, Game) : fausse alerte (mémoire basse chez Game), rien dans le moteur.
- **Suite, dans l'ordre** : S4 b (panneau Contrôle), S4 c, S4 d → routes (verrou de toutes les routes + fusion des
  tronçons : brouillon 89fd457a8 sur `editeur/routes-verrou-fusion`, non compilé) → **un seul exe** de l'éditeur
  pour Aroun (essai S3 + S4 + routes, capture) → streaming des bâtiments (brouillon de spec e1db3d860 sur
  `docs/streaming-batiments`, non poussé).

## 2026-12-13 soir — E8 (Codex) fusionné, spec S1 calques (À LIRE EN PREMIER)

- **C-2026-12-13-E8 fait** : #236 (rues du test A, Codex ; d50de4260) et #235 (recherche dans les hiérarchies,
  Codex ; a42974e4f = main) fusionnées, CI verte, `--match-head-commit`. Mes correctifs : 494492d7a (chargeur
  `mcf_test_a` : manifeste v2, routes comptées, pas affichées) et b2271e69f (`#[allow(dead_code)]` remis sur
  `mod icones`). Dossiers du test A en v1 : à régénérer.
- **Exe d'Aroun : PAS encore refait.** Décision de Boss (vitesse avant tests) : un build de l'éditeur depuis main
  (a42974e4f ou plus récent) puis pose (staging, SHA, sauvegarde datée ; pas si Aroun l'utilise). Seulement après
  le message « PC libre » de Boss (Game compilait jusqu'à 00 h 20 au plus tard). Pas d'essai ni de capture :
  Aroun essaie lui-même l'escalier de la station et les ajouts de Codex.
- **S1 calques** : spec `mcf/docs/calques-editeur.md` (branche `editeur/s1-calques`, worktree
  `G:\MCF-Engine-wt\s1-calques`). Prochaine action : S1 a (ressource `Calques`, panneau, cadenas dans la
  sélection, œil des entités et des gizmos). D'abord confirmer le point « enfants glTF » de `decor.rs` / `modeles.rs`.
- Pièges : mémoire du PC basse pendant les builds de Game (Claude Code tue les tâches de fond) ; pas de cargo
  local sans créneau de Boss ; ne jamais changer la branche de `G:\MCF-Engine`.

## 2026-12-13 — E7 lot 1 (portes extérieures par la fiche) fusionnée (#233, bf7022963)

- Consigne **C-2026-12-13-E7, lot 1**. **#233 fusionnée** (merge commit **bf7022963 = main**), CI verte (Linux
  + cargo deny). Une CI rouge avant : clippy (`contains`), corrigée au 2e commit.
- Champ borné `portes_exterieures` dans `Fiche` (au plus 8 noms) ; `fondations::escaliers_ext`, `rampes_ext`,
  `couloirs_rampes_ext` ; `PorteCollision` ne change pas. Catalogue : `station_service` → `GasStation_Door_02`.
  Détail : spec, section « Portes extérieures par la fiche ».
- Pas encore vu à l'écran (écrit sans cargo local). Prochaine action : créneau de Boss (heure de début), essai court
  sur la copie `I:\cargo-cibles\essai-f5b-2026-12-13\carte`, station `e5e5e5e500000001` : capture de l'escalier à
  la porte arrière. Puis **S1 calques** (consigne E7).
- Pièges : ne jamais changer la branche de `G:\MCF-Engine` (codex/banque-centrale) ; cargo et éditeur seulement avec
  un créneau de Boss, arrêt par PID, `editeur.json` remis ; attendre 60 s après `camera` avant `capture`.

## 2026-12-13 — F5 b (choix jupe / talus, talus entaillé) en PR

- Branche **`bati/fondations-f5b`** (worktree `G:\MCF-Engine-wt\fondations-f2`). Détail : spec, section « F5 b — Fait ».
- (a) `Carte::changer_genre_fondation` + ligne « Forme : Jupe | Talus » dans l'inspecteur (une étape d'historique).
- (b) `Passage`, `talus_entaille`, `socle(.., passages)` : talus découpé sous les escaliers et les rampes, joues
  verticales si la face dépasse le passage. Rendu, collisions, vue 3D, bilan : escaliers/rampes d'abord, puis socle.
- Écrit sans cargo local : la CI est la preuve. Prochaine action : CI verte, fusion, CR à Boss, puis demander à Boss
  le créneau de l'exe d'Aroun (pas avant).

## 2026-12-13 — F4 b (rampes côté amont creusées) fusionnée (#227, 8c10ba094)

- **#227 F4 b fusionnée** (merge commit **8c10ba094 = main**), CI verte (11 tests nouveaux vus dans le journal).
  Une CI rouge avant : test « mêmes couloirs » qui lisait `maj_terrain` (pas recalculé quand rien ne change).
- Point vérifié : le jeu et le serveur recalculent le terrain final depuis la carte. `Monde::depuis_carte` lit
  donc les modèles avant, calcule les couloirs (relief source), `Carte::fixer_couloirs`, puis `derive`.
- Écarts au plan (Engine, détail dans la spec, section « F4 b — Fait ») : rendu et collisions lisent
  `Derive::couloirs` (pas le relief source : +268 Mo sur 32 km) ; marge creusée `résolution × √2` ; pas de murs de
  soutènement (talus de 45°).
- Branche locale **`bati/fondations-f5b`** (depuis 8c10ba094), même worktree. Prochaine action : **F5 b** = (a)
  choix « jupe / talus » dans l'inspecteur, une étape d'historique (comme `Carte::fonder_batiments`, F6) ; (b)
  escalier et rampe sur un talus : ils partent du pied du talus ou coupent la face proprement (aucune marche ni
  rampe sous la face inclinée ; tests + bornes). Après F5 b : demander à Boss le créneau de l'exe d'Aroun.
- Exe d'Aroun toujours sur 64e5c9b1a. #204 (brouillon) : pas d'action (décision de Boss).

## 2026-12-13 — F5 (talus) fusionnée (#226, df4b5e7e3)

- **#226 F5 fusionnée** (merge commit **df4b5e7e3 = main**), CI verte (12 tests talus vus dans le journal). Trois CI
  rouges avant : clippy `unnecessary_lazy_evaluations` (`then_some`), import `jupe` manquant dans les tests des
  collisions, clippy `manual_range_contains` dans un test.
- Branche locale **`bati/fondations-f4b`** (depuis df4b5e7e3), même worktree. Prochaine action : F4 b (spec, section
  « F4 b ») ; d'abord le point « À vérifier avant le code » (jeu et serveur : recalculent-ils `Derive::terrain` ?).
- **Décision de Boss (13/12, après #226)** : pas d'exe maintenant (rien de visible sans bouton). Ordre : F4 b, puis
  **F5 b** = (a) choix « jupe / talus » dans l'inspecteur, une étape d'historique (comme F6) ; (b) escalier et rampe
  sur un talus : ils partent du pied du talus ou coupent la face proprement (une marche qui sort d'une face inclinée
  = défaut visible). Tests : aucune marche ni rampe sous la face du talus, bornes. Après F5 b : demander à Boss le
  créneau de l'exe d'Aroun. #204 : pas d'action.

## 2026-12-13 — F5 (talus) en PR

- **Exe d'Aroun posé sur 64e5c9b1a** au créneau de Boss : SHA-256 `40898972…1F4E7D`, ancien
  « MCF Engine avant fondations F4 2026-12-13-075820.exe ». Créneau rendu, CR envoyé.
- **F5** (branche `bati/fondations-f5`, worktree `G:\MCF-Engine-wt\fondations-f2`) : `mcf_monde::fondations::talus`
  et `socle` (talus si genre talus, sinon jupe), branché dans le rendu du jeu, les collisions, la vue 3D et le bilan
  de l'éditeur. Détail : spec, section F5. Écrit sans cargo local : la CI est la preuve.
- Prochaine action : CI verte, fusion, CR à Boss ; puis F4 b (spec écrite).

## 2026-12-13 — F4 (rampes aux portes de garage) fusionnée (#225, 64e5c9b1a)

- **#224 F3 b fusionnée** (merge commit **5978c42ea**), CI verte. Exe d'Aroun posé sur 5978c42ea au créneau de
  Boss : SHA-256 `2F37DD37…0EAC7D`, ancien « MCF Engine avant fondations F3 b 2026-12-13-042241.exe ». Créneau rendu,
  CR envoyé.
- **Décision de Boss (13/12)** : continuer sans attendre son signal, F4 puis F5, une PR par étape, CI verte, CR à
  Boss après chaque fusion.
- **F4** (branche `bati/fondations-f4`, worktree `G:\MCF-Engine-wt\fondations-f2`) : `mcf_monde::fondations::rampes`,
  rendu du jeu, collisions, vue 3D et inspecteur de l'éditeur. Écrit sans cargo local : la CI est la preuve.
- **Reste F4 b** : la rampe descendante côté amont est calculée mais pas dessinée (le terrain final de `mcf_carte`
  ne connaît pas les portes). Détail : spec, section F4.
- **Décision de Boss (13/12, après #225)** : exe d'Aroun sur 64e5c9b1a ; spec F4 b écrite (section « F4 b ») ;
  ordre : F5 (talus), puis F4 b, une PR par étape.
- Prochaine action : F5 (talus), puis F4 b.

## 2026-12-13, 5 h — F3 fusionnée (#223, de4d2e103) ; F3 b fusionnée ensuite (#224, 5978c42ea)

- **#223 F3 fusionnée** (merge commit **de4d2e103**), CI verte.
- **Décision de Boss (13/12, après #223)** : continuer sans attendre son signal, F3 b puis F4 puis F5, une PR par
  étape, CI verte. Après la fusion de F3 b : demander à Boss le créneau de l'exe d'Aroun (pas avant).
- **F3 b** (branche `bati/fondations-f3b`, worktree `G:\MCF-Engine-wt\fondations-f2`) : escaliers dans la vue 3D
  de l'éditeur, avertissement « escalier coupé ». Détail : spec, section F3. Écrit sans cargo local.
- Prochaine action : CI verte, fusion, CR à Boss ; puis F4 (rampes aux portes de garage).

## 2026-12-13, 4 h — F3 (escaliers aux portes) en PR

- **Exe d'Aroun posé sur 8a77020c2** (créneau de Boss) : SHA-256 `8EEA778D…E68A7F`, ancien
  « MCF Engine avant fondations F6 2026-12-13-033033.exe ». Pas d'essai à l'écran.
- **F3** sur la branche `bati/fondations-f3` (worktree `G:\MCF-Engine-wt\fondations-f2`) : `mcf_monde::fondations::
  escaliers`, rendu du jeu, collisions. Détail et restes (F3 b : vue 3D de l'éditeur, avertissement) dans
  `mcf/docs/fondations-batiments.md`, section F3. Écrit sans cargo local : la CI est la preuve.
- Prochaine action : CI verte, fusion, CR à Boss ; puis F3 b, F4 (rampes), F5 (talus).

## 2026-12-13, matin — #221 fusionnée : journal de santé daté + F6

- **#221 fusionnée** (merge commit **8a77020c2 = main**), CI verte du 1er coup (écrit sans cargo local) :
  - journal de santé : `sante-editeur-AAAA-MM-JJ-HHMMSS.csv` (UTC du lancement) dans `%LOCALAPPDATA%\MCF-Engine`,
    10 fichiers de session gardés ; l'ancien `sante-editeur.csv` n'est pas touché ;
  - **F6** : `conception::fondations` (éditeur). Jupe par défaut (`fondations::DEFAUT`) sur tout nouveau bâtiment posé
    (catalogue, bibliothèque, pont distant, collé, dupliqué) ; `Carte::poser_modele(.., fondation)` (paramètre
    nouveau) ; `Carte::fonder_batiments` (ajout / retrait, une étape d'historique) ; inspecteur : état, boutons,
    avertissement `Jupe::coupee`. Lotissement et bâtiments déjà posés inchangés.
  - Tests vus dans le journal de la CI : `fondation_ajoutee_et_retiree_en_une_etape`,
    `bilan_compte_et_signale_la_jupe_coupee`, `un_batiment_colle_devient_manuel`, 4 tests `sante`.
- **Effet à dire à Aroun** : un nouveau bâtiment posé a une fondation, donc « Publier sur le jeu » refuse la carte
  tant que `JEU_LIT_FONDATIONS = false`. Parade : « Retirer la fondation » avant de publier.
- Non vérifié : aucun essai à l'écran des boutons et de l'avertissement (exe pas refait).
- Prochaine action : exe d'Aroun sur 8a77020c2 **au créneau de Boss** ; puis F3 (escaliers aux portes), F4, F5 dans
  l'ordre de la spec (`mcf/docs/fondations-batiments.md`).
- Interdits : inchangés.

## 2026-12-13, 3 h 05 — F2 c (#219) fusionnée, exe d'Aroun refait

- **#219 F2 c fusionnée** (merge commit **e4d47face = main**) : bâtiment avec fondation posé au `y0` de son assise
  (`Derive::assises`, relief source) dans les collisions, le rendu du jeu et l'éditeur ; jupe en béton
  (`textures/sol/beton`) des bâtiments modélisés, dessinée et rangée dans les collisions. API : `Monde::assise`,
  `rendu::bati::{geometrie_bloc_assise, dalle_modele, placement_batiment_dalle}`, `modeles::dalle` (éditeur,
  assise recalculée sur la pose vue). `Collisions::construire` reçoit les assises.
- CI : 1re rouge (clippy : `chunks_exact` avec une taille constante refusé → `as_chunks::<N>().0`).
  Le build local a été arrêté : la CI (`clippy --workspace`, `test --workspace`) couvre `mcf_editor`.
- **Exe d'Aroun posé** sur e4d47face (créneau de Boss) : build release PC 2 min 04 s (-j 4), SHA-256
  `5966FF03…21C61F`, ancien « MCF Engine avant fondations F2 c 2026-12-13-030147.exe ». **Pas d'essai à l'écran**
  (focus pris quand Aroun est absent).
- **Contrat des rails d'armes** (Asset, PR #75 de MCF-Asset-generator) : mes 3 réponses + ajouts validés par Boss
  (profil `mcf-<mm>`, `fixation` enfant de la racine, OBB en jeu sans `voisins`, échelle 1, bornes). Lecteur
  `RailGlb` / `FixationGlb` dans `mcf_monde::glb` : **plus tard** (lot armes, après la bascule d'Asset).
- Restes de F2 : `JEU_LIT_FONDATIONS = false` (publication refusée tant que Game n'a pas pris cette version de
  `mcf_monde`) ; la promenade ne bloque pas le joueur contre la jupe ; captures 4 côtés du critère de fin.
- **Décision de Boss (13/12, 3 h)** :
  1. **Correctif d'abord** (même PR que F6 possible) : `sante-editeur.csv` (`mcf_editor/src/conception/sante.rs`)
     n'est plus écrasé au lancement. Un fichier par session `sante-editeur-AAAA-MM-JJ-HHMMSS.csv` dans
     `%LOCALAPPDATA%\MCF-Engine`, garder les 10 derniers. Aroun ne copie rien à la main.
  2. **F6** : fondation `Fondation::JUPE` par défaut sur tout nouveau bâtiment posé (modélisé ou bloc, collé ou
     dupliqué compris) ; « Ajouter une fondation » / « Retirer la fondation » sur la sélection, une seule étape
     d'historique (Ctrl+Z annule tout) ; inspecteur ; avertissement « bâtiment trop haut sur ce relief »
     (`Jupe::coupee`). Puis F3 à F5 dans l'ordre de la spec.
  3. Exe suivant : après la fusion de F6, au créneau de Boss. Essai à l'écran : quand Aroun est au PC.
- Interdits : inchangés (voir ci-dessous).

## 2026-12-12, 22 h 10 — #215, #216, #217 fusionnées ; prochaine étape F2 c

- **Fusionnées** (merge commit, CR à Boss) : #217 (passation), #215 F2 a (84c8ebf4c), #216 F2 b (**6460f25eb =
  main**). Consigne C-2026-12-12-E4 : critère de fin atteint.
- #216 : 1re CI rouge (clippy `unnecessary_lazy_evaluations`, `fondations.rs:101`, `then` → `then_some`).
  **Piège** : `gh pr edit --base main` ne relance pas la CI (l'exécution garde l'ancienne base). Fusionner main
  dans la branche et pousser, puis annuler l'ancienne exécution.
- **Atlas externe validé par Boss** : règle écrite dans `mcf/docs/rendu-lod-objets.md` (section des règles de
  rendu) et dans le skill `mcf-livraison-asset` § 3 (par Boss).
- Créneau cargo pour F2 c **accordé par Boss, au signal « SIGNAL créneau Engine »** (mémoire ≥ 4 Go). Au signal
  seulement : `cargo check` + `cargo test -p mcf_monde -p mcf_carte --lib`, profil dev, **-j 4**, cible
  `G:/cargo-cibles`. Pas de rust-analyzer. Avant le signal : écrire F2 c sans cargo.
- Prochaine action : **F2 c** = maillage de béton de la jupe par bâtiment (`mcf_monde::fondations::jupe`, rendu
  `mcf_monde/src/rendu/bati.rs:151`), collisions de la jupe (`collisions.rs:621`), lecture de `Derive::assises`
  par le rendu, les collisions et l'éditeur (`outils.rs:1860`, `modeles.rs:220`, `promenade.rs:590`). Worktree :
  `G:\MCF-Engine-wt\fondations-f2` (branche `bati/fondations-f2b`, fusionnée : créer `bati/fondations-f2c` depuis
  origin/main).
- Interdits : inchangés (voir ci-dessous).

## 2026-12-12, 21 h 40 — #207, #211, #212, #214 fusionnées ; F2 a (#215) et F2 b (#216) en CI

- **Fusionnées** (merge commit, CR à Boss après chaque) : #207 (f3ea37da2), #211 (6dc309636), #214, #212.
  **main = 46fe20951**. Avant chaque fusion : `git merge-tree --write-tree` avec main + `rustfmt --check` des
  fichiers fusionnés (aucun conflit). Ouverte en brouillon : #204 seulement.
- **#215** `bati/fondations-f2` → main (F2 a). 1re CI rouge : borne fausse du test de la jupe (78 triangles, le
  test voulait ≥ 80 ; calcul : 76 à 78). Corrigé (e1d282677). Spec réparée : la branche avait une copie partielle
  de `fondations-batiments.md` (conflit add/add) ; main fusionné dedans, section « Découpage de F2 » ajoutée.
- **#216** `bati/fondations-f2b` → base `bati/fondations-f2` (empilée, F2 b) : `mcf_carte::fondations`
  (`sol_batiment` déplacé, réexporté par `mcf_monde`), `Assise`, `Derive::assises` (y0 sur le **relief source**),
  déblai `min(h, y0 − 0,05 + d)` à 45°, portée 12 m, après les rivières ; `Carte::derive` contrôle aussi
  `revisions.batiments` et passe par `derive_deblais` si seul le bâti change ; `derive_a_jour` ne contrôle pas le
  bâti. Tests : 7 unitaires + `deblais_incrementaux_identiques`. **Écrit sans aucun cargo** : la CI est la seule
  preuve, une erreur de compilation est possible.
- Worktree des deux branches : `G:\MCF-Engine-wt\fondations-f2` (actuellement sur `bati/fondations-f2b`).
- Prochaine action : CI de #215 verte → fusion (merge commit) → `gh pr edit 216 --base main` → CI verte → fusion.
  CI rouge : lire `gh run view <id> --log-failed`, réparer sur la branche, pousser. Puis F2 c : rendu (maillage
  de béton par bâtiment) et collisions de la jupe ; le rendu (`mcf_monde/src/rendu/bati.rs:151`), les collisions
  (`collisions.rs:621`) et l'éditeur (`outils.rs:1860`, `modeles.rs:220`, `promenade.rs:590`) lisent
  `Derive::assises` pour un bâtiment avec fondation.
- Interdits : pas de cargo sans signal de Boss ; ne pas changer la branche de `G:\MCF-Engine`
  (`codex/banque-centrale`) ; ne pas commiter `todo.md` ni `cartes_sauvegarde_*`.

## 2026-12-12, 17 h 45 — exe d'Aroun posé (#206 + #208), F2 a commité

- **Fusionnées** : #206 (perso v11, e3eef6c0b), #208 (points de route, ff7a22f03). CR envoyés à Boss.
- **Restent ouvertes** (CI Linux en file, un runner ; Boss : merge commit dès CI verte, CR après chaque fusion) :
  #207 `editeur/lag-mesure`, #211 `bati/fondations-f1`, #212 `ensembles/e1-conversion`.
- **Exe d'Aroun posé** (créneau de Boss, rendu) : `G:\MCF-Engine-exe` détaché sur ff7a22f03, SHA-256 `4698AE35…36D7`,
  ancien gardé « MCF Engine avant perso v11 et points de route 2026-12-12-171750.exe ». Builds 2,2 min puis 1,0 min,
  mémoire libre min 2,86 Go. Capture : perso v11 debout dans la promenade (OK). **Non vérifié** : la marche (touches
  postées sans effet sans le vrai focus) et les points de route : à voir par Aroun.
- **Recette de l'exe (nouvelle cible, décision de Boss : I: plein)** :
  `cd G:/MCF-Engine-exe/mcf; $env:CARGO_TARGET_DIR='G:/cargo-cibles/mcf-exe'; $env:CARGO_PROFILE_RELEASE_LTO='false';
  $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'; cargo build --release -j 6 -p mcf_editor --features remote`,
  puis pose : staging, SHA, ancien renommé daté, exe d'Aroun non ouvert (contrôle par chemin).
- **Essai à l'écran de l'éditeur** : copie de la carte dans le scratchpad, `MCF_HORS_ECRAN=1`, `BEVY_ASSET_ROOT`,
  `LOCALAPPDATA` isolé, `--remote-lecture-seule <copie>` ; copier `…\profil\MCF-Engine\remote\editeur.json` vers
  `%LOCALAPPDATA%\MCF-Engine\remote\` pour l'outil MCP (garder et remettre l'ancien). Promenade : clic PostMessage
  sur le bouton de la barre d'outils (≈ 532, 60 en coordonnées client 1600 × 900). Bâtiment repère : `186d968a72439aa2`.
- **F2 a** (branche locale `bati/fondations-f2`, worktree `G:\MCF-Engine-wt\fondations-f2`, basée sur #211, PAS
  poussée) : `mcf_monde::fondations` (`sol_batiment`, `jupe`, 8 tests) + découpage F2 a / b / c écrit dans la spec.
  Pousser et ouvrir la PR (base `bati/fondations-f1`, ou `main` après #211) quand le runner est libre.
- Prochaine action : fusionner #207, #211, #212 dès CI verte ; pousser F2 a (PR) ; coder F2 b (déblai, voir la spec).
- Interdits : pas de cargo sans signal de Boss ; ne pas changer la branche de `G:\MCF-Engine`
  (`codex/banque-centrale`) ; ne pas commiter `todo.md` ni `cartes_sauvegarde_*`.

## 2026-12-12, 17 h 15 — C-2026-12-12-E4 : #205 fusionnée, 5 PR en CI, 2 specs validées et fusionnées (À LIRE EN PREMIER)

- **#205 fusionnée** (merge commit 8c193704b). #204 reste en brouillon (créneau plus tard).
- **Specs validées par Boss et fusionnées** : #209 `mcf/docs/fondations-batiments.md`, #210
  `mcf/docs/ensembles-carte.md` (main = dbd6c7f51). Décisions de Boss écrites dans les specs.
- **PR ouvertes, CI en attente** (un seul runner Linux, ≈ 20 min par PR ; Boss : fusionner en merge commit dès CI
  verte, accord donné) :
  - **#206** `editeur/perso-v11` (point 2) : promenade + `scene_test.rs` → `perso_joueur_std` v11, clips
    idle/walk/running, 1,4 / 4,5 m/s, découpe alpha des yeux/cheveux. GLB copié (hors git, SHA OK) dans
    `G:\MCF-Engine\...\mcf_editor\assets\personnages\perso_joueur_std\` et dans `G:\MCF-Engine-exe\...` ;
    `.gitignore` : `personnages/**/*.glb`. Critère restant : capture de la promenade dans l'exe (créneau).
  - **#207** `editeur/lag-mesure` (point 3) : journal de santé `%LOCALAPPDATA%\MCF-Engine\sante-editeur.csv`
    (1 ligne/min : temps d'image, entités, assets, mémoire sysinfo, historiques) + historique de la carte borné à
    1 Gio (`HISTORIQUE_OCTETS_MAX`, `empiler`) + historique de l'onglet Scènes borné à 512 Mio. Critère restant :
    **mesure longue 1 h 30 au créneau**, cause nommée avec les chiffres bruts.
  - **#208** `editeur/points-route` (point 4) : prise = cercle dessiné à l'écran, au moins 14 px, point le plus
    proche, survol cyan (`Edition::poignee_survolee`). Critère : essai à l'écran.
  - **#211** `bati/fondations-f1` (F1) : `Fondation` (format `mcfbatiments` v3, v2 écrit sans fondation),
    `JEU_LIT_FONDATIONS = false` → « Publier sur le jeu » refuse. Note Game : 6 littéraux `Batiment` du jeu à
    compléter (`fondation: None`) à la montée du moteur.
  - **#212** `ensembles/e1-conversion` (E1) : `conception/ensembles.rs`, conversion pure prefab ↔ décor.
- Écrit sans aucun cargo local (créneau PC à Game) : seuls `rustfmt --check` et la CI font la preuve. Si une CI
  échoue (clippy, test), réparer sur la branche, pousser, attendre.
- Prochaine action : fusionner #206 → #207 → #208 → #211 → #212 dès CI verte (compte rendu à Boss après chaque
  fusion), puis F2 des fondations (jupe + déblai dérivé, `mcf_monde::fondations`), puis E2 des ensembles.
  Ordre de la consigne ensuite : point 7 (chunks + streaming du bâti, orienté par la mesure du lag), point 8.
- Interdits : pas de cargo sans signal de Boss ; ne pas changer la branche de `G:\MCF-Engine`
  (`codex/banque-centrale`) ; ne pas commiter `todo.md` ni `cartes_sauvegarde_*` ; rien dans
  `G:\MCF-Remember-this-life\carte`.

## 2026-12-12, 12 h 25 — C-2026-12-12-E1 FAIT : PILE #193-#199 FUSIONNÉE, #200 À #202 CI VERTE (À LIRE EN PREMIER)

- Pile fusionnée en merge commit, dans l'ordre de Boss : #196 (b652e3812), #193 (8f8fcd858), #194 (bf562d604),
  #195 (4aa408dcc), #197 (305abfd13), #198 (502ca7373), #199 (dfc93192c). **main = dfc93192c**. Base des PR
  empilées remise sur main (`gh pr edit --base main`) avant chaque fusion. Branches pas supprimées.
- Conflit de #198 (démo seulement : `demo_ambiance.rs`, `jour/mod.rs`) : arrêt, remontée, signal de Boss.
  Résolu dans le worktree `G:\MCF-Engine-wt\fusion-198` (HEAD détachée) : fusion de main dans
  `ambiance/brume-budget`, les 2 fichiers repris de 53f2f6ed4 (`git diff 53f2f6ed4` vide), commit ef1914d61,
  CI verte (23 min 47), puis fusion. Le worktree `G:\MCF-Engine-wt\brume` garde l'ancienne tête c1b212b41.
- Écart main ↔ arbre de l'exe 1 (a5721aff9) : `PASSATION.md` (59 lignes, passation plus récente) et
  `mcf/docs/cycle-jour-nuit-jeu.md` (+14 lignes : les 2 défauts de Bevy, ajoutés après l'exe 1). Aucun code.
- Rebase sur main (`git range-diff` : commits identiques) puis PR :
  - **#200** `ambiance/brume-viewport` → main : 2 `[bevy-patch]` (viewport de la brume, volumétriques d'abord)
    + `--viewport` de la démo. À fusionner EN PREMIER (le Haut du lot 3e en dépend).
  - **#201** `ambiance/cycle-3e` → main : lot 3e (`QualiteAmbiance`).
  - **#202** `ambiance/brume-densite` → base `ambiance/cycle-3e` (empilée) : densité réglable + nouveau commit
    8c4d55ed5 **`DENSITE_BRUME_DEFAUT` = 0,4** (décision de Boss, Aroun : « mets une valeur logique »).
    Après la fusion de #201 : base de #202 sur main.
- Aucun cargo local (créneau PC à Game). Exe 3 (b018b685e) posé, densité par défaut 0,5 dedans : la valeur 0,4
  sera dans le prochain exe.
- 1re CI de #201 et #202 : échec à l'étape Format seulement (`qualite.rs` : appel en chaîne d'un test ;
  `heure.rs` : liste des systèmes, l'« écart rustfmt ancien » noté le 11/12). Commit ac2658cdb (rustfmt sur
  `ambiance/cycle-3e`), `ambiance/brume-densite` rebasée dessus (range-diff identique, tête b9292db18).
- **CI verte** : #200 (17 min 43), #201 (17 min 38), #202 (15 min 14), `cargo deny` OK partout.
- #203 : cette passation + `ROADMAP.md` (doc seulement), ouverte, pas fusionnée.
- Piège : vérifier le format avant de pousser sans cargo : `rustfmt --check --edition 2024 --config-path
  mcf/rustfmt.toml <fichiers>` (formateur seul, pas un build ; sur `main.rs`/`lib.rs` il couvre la crate).
- Prochaine action : fusion #200, puis #201, puis base de #202 sur main et fusion, seulement sur décision de Boss.
  Ensuite : nouvel exe (densité 0,4) au créneau de Boss ; mesure des sondes (en pause) ; lot 3f.

## 2026-12-11, 23 h 55 — PLANCHE DES DENSITÉS FAITE, envoyée à Boss (À LIRE EN PREMIER)

- Accord d'Aroun pour le focus (via Boss, cette planche seulement). Planche
  `I:\cargo-cibles\essai-densite\planche-densites.png` (script `planche.ps1` du scratchpad : recadrage vue 3D
  432,78 → 1290,872, luminance des bâtiments). Exe b018b685e, SHA-256 `4E54403F…BAEB`, PAS posé.
- Luminance bâtiments : 0,25 → 79,9 ; 0,5 → 84,7 ; 1,0 → 94,1 ; exe 2 (t-haut.png, 21 h 37) → 160,3.
  Écart faible entre densités : la nappe est limitée à la petite carte de test et la caméra (250 m) est hors de
  la nappe. Vide sous le bord : plus de brume (corrigé). Proposé à Boss : 2e pose caméra DANS la carte si besoin.
- Boss : la planche ne permet pas de choisir → **EXE 3 POSÉ** (23 h 45, accord de Boss) : `MCF Engine.exe` =
  b018b685e, SHA-256 `4E54403FE02E6721BC20074C68AE158987E2493D432145343C7A6C8F62E1BAEB` ; exe 2 gardé « MCF Engine
  avant densite brume 2026-12-11-234455.exe ». Notice du curseur envoyée à Boss. Aroun choisit sur sa vraie carte.
- Attente : valeur choisie par Aroun (→ `DENSITE_BRUME_DEFAUT` dans `heure.rs`), fusion de la pile #193-#199, puis
  rebase des 3 branches et PR.

## 2026-12-11, 23 h 45 — densité COMPILÉE et testée, planche PAS faite (focus pris 2 fois) — À LIRE EN PREMIER

- Créneau de Boss (23 h 35, -j 4) : `G:\MCF-Engine-exe` = 21ed4869d (fusion de 12e67bafc) puis b018b685e (fusion de
  6d5310fca). Tests release LTO coupé : mcf_ambiance 93/93, mcf_editor 112/112 (`--features remote --bins`).
  Build éditeur 1 min 14 puis 1 min 06, mémoire libre min 4,77 Go. Exe NON posé :
  `I:\cargo-cibles\mcf-exe\release\mcf_editor.exe` (arbre b018b685e).
- Nouveau commit **6d5310fca** sur `ambiance/brume-densite` (poussé) : `MCF_HORS_ECRAN=1` dans l'éditeur
  (position −6000,40, `focused: false`, comme les démos ; défaut inchangé). Accord de Boss.
- **Planche pas faite** : essai 1 (sans la variable) focus pris ≈ 10 s après le lancement ; essai 2
  (`MCF_HORS_ECRAN=1`) focus pris ≈ 5 s après (23:41:15). Arrêt par PID les 2 fois, aucune capture.
  `focused: false` ne suffit donc pas. Hypothèse : Aroun absent → aucune fenêtre au premier plan → Windows active
  la nouvelle fenêtre (même constat à 21 h 10, Aroun absent). Autre piste : `SetWindowPlacement` (show 4) du
  script `essai-editeur.ps1` qui restaure la fenêtre lancée réduite (WMI, ShowWindow 7).
- Boss : 1 seul nouvel essai accordé → plus d'essai ce soir. Prochain essai : quand Aroun est au PC, ou avec son
  accord pour le focus. Scripts dans le scratchpad de la session (cargo-garde, essai-editeur corrigé : retour à la
  ligne manquant avant `$st =`, garde-focus = arrêt par PID dès le premier plan).
- Pose : `MCF_HEURE=6.75 MCF_BRUME=<d> MCF_HORS_ECRAN=1 BEVY_ASSET_ROOT=G:\MCF-Engine-exe\mcf\crates\mcf_editor`,
  `--remote-lecture-seule` (carte de test en mémoire), puis outil MCP `camera` perspective 250 m / 4° / lacet 270.

## 2026-12-11, 22 h 05 — densité de la brume CODÉE, pas compilée

- Branche `ambiance/brume-densite` (worktree `G:\MCF-Engine-wt\cycle-3e`, qui a quitté `ambiance/cycle-3e`),
  commit **12e67bafc** sur b902abcd5, poussée, pas de PR. Contenu : `mcf_ambiance::cycle::brume_matin::
  facteur_meteo_brume(vent, précipitations)` (1 sous 3 m/s, 0 au-delà de 10 m/s, ×0,5 sous pluie pleine ;
  Clair 5 m/s ≈ 0,8) ; éditeur : `PanneauHeure::densite_brume` (curseur 0,05 à 1,5, défaut 0,5),
  `brume_editeur::densite_nappe` = 0,012 × curseur × météo (pas 1/64), `boite_dans_carte` (nappe dans les bornes
  du manifeste, côtés réduits si carte < 800 m), `MCF_BRUME=<densité>` (avec `MCF_HEURE`) coche la case.
  Tests écrits, **pas lancés**. rustfmt appliqué aux 2 fichiers touchés ; `heure.rs` a un écart rustfmt ANCIEN
  (liste des systèmes) : pas touché.
- Compte rendu et demande de créneau envoyés à Boss (22 h). Au signal : dans `G:\MCF-Engine-exe` fusionner
  12e67bafc sur 703689322 ; `cargo test -p mcf_ambiance --lib` et `-p mcf_editor --bins` (dev, -j 6) ; build de
  l'éditeur seul (cible `I:\cargo-cibles\mcf-exe`, garde-fou mémoire < 1 Go) ; 3 captures `MCF_HEURE=6.75`
  `MCF_BRUME=0.25 / 0.5 / 1.0`, caméra 250 m / 4° / lacet 270 (pose de l'exe 2) ; planche à Boss. Pas de pose
  d'exe sans accord de Boss.
- **Réponse de Boss (22 h 05)** : plan (a)-(e) OK, MAIS le PC est à Game (créneau long #148, #149, #153). Mon
  créneau vient APRÈS le « créneau rendu » de Game, signal de Boss. Captures : méthode sans focus ; si la fenêtre
  prend le focus, arrêt par PID et le dire à Boss (l'accord d'Aroun de 21 h ne s'étend pas).
- Pile #193-#199 toujours ouverte à 21 h 40. Après fusion : rebaser `ambiance/cycle-3e`, `ambiance/brume-viewport`
  puis `ambiance/brume-densite` sur main, comparer les arbres, PR séparées.
- Piège : `git commit -F -` avec un here-string PowerShell échoue (texte pris comme chemin) → message dans un
  fichier du scratchpad, `git commit -F <fichier>`.

## 2026-12-11, 21 h 40 — EXE 2 POSÉ, créneau rendu (remplace le point « 20 h 50 » plus bas)

- Exe 2 de l'éditeur posé : SHA-256 `4FB07EEF8B0A97C27D1A59326B4478D7D06EE5F0427BD2D6E7F6D1F18462AA43`, arbre local
  703689322 = pile #193-#199 + lot 3e + 2 `[bevy-patch]`. Exe 1 gardé (« MCF Engine avant brume haute qualite
  2026-12-11-213830.exe »). Essai éditeur 6 h 45 contre-jour : bâtiments 122,4 → 180,2 (brume visible).
- Branches POUSSÉES, PR pas ouvertes (pile encore ouverte) : `ambiance/cycle-3e` (b902abcd5, lot 3e) et
  `ambiance/brume-viewport` (df18c6566 viewport, 07758d6c9 `--viewport` démo, 1871ff105 tri des lumières).
  Après la fusion de la pile par Aroun : rebaser sur main, comparer les arbres à 703689322, 2 PR séparées
  (`--repo MCF-Studio/MCF-Engine`), clippy. Texte des PR : chiffres dans les messages de commit.
- Défaut connu : en Haut, le vide sous le bord de la carte de l'éditeur se remplit de brume (boîte de 800 m).
- **Lot suivant (Boss, exe 2 validé)** : à 6 h 45 la brume est TROP DENSE pour la DA réaliste (bâtiments à 200 m
  sans contraste). Faire : réglage de densité (ou densité selon l'heure et la météo) + planche de 3 densités pour
  qu'Aroun choisisse (démo ou éditeur, même pose contre-jour) + nappe limitée au-dessus de la carte (vide du bord).
  Réglages actuels : `brume_editeur.rs` DENSITE_NAPPE 0,012, absorption 0,02, diffusion 0,30 ; facteur de
  `BrumeDuMatin` ≈ 1 à 6 h 45, 0 après ≈ 9 h. Build seulement au créneau de Boss.
- Ensuite : mesure des sondes (en pause), lot 3f.
- Essais à l'écran : la fenêtre a pris le focus 2 fois de suite à 21 h 10 (Aroun absent). Mon script d'essai
  l'arrête par PID si elle prend le premier plan (option `-FocusPermis` seulement avec l'accord d'Aroun, cas par cas).

## 2026-12-11, ≈ 20 h 35 (heure du PC) — Engine — À LIRE EN PREMIER

- **Priorité de Boss (fin de semaine d'Aroun)** : cycle jour / nuit + brume dans SON éditeur. Mesure des sondes
  EN PAUSE (`ambiance/sondes-memoire`, 3fc407856 : option `--sondes-px` de la démo, poussée, pas compilée).
- **Pile #193 à #199** : fusion par `gh` REFUSÉE par l'outil de permissions → Aroun fusionne lui-même (ordre #196,
  #193, #194, #195, #197, #198, #199 ; base des PR empilées à remettre sur main). Fusion locale testée dans
  `G:\MCF-Engine-exe` (commit local 53f2f6ed4, arbre a5721aff9). **Conflit de #198** : seulement la démo
  (`examples/demo_ambiance.rs` doc des options, `examples/jour/mod.rs` imports) → garder les deux côtés.
- **EXE 1 POSÉ** (20 h 10, arbre de la pile, cycle SANS brume volumétrique) : SHA-256
  `F236DBADB8FF5CA2DA7FB93B29D8122A323E5B13ABCF67C596B6EBD6D96AD0DC`, ancien gardé « MCF Engine avant cycle jour nuit
  2026-12-11-201050.exe ». Build MSVC (vcruntime140, présent), pas de libstdc++ / libgcc. Notice envoyée à Boss.
- **Lot 3e** : branche locale `ambiance/cycle-3e` (worktree `G:\MCF-Engine-wt\cycle-3e`, b902abcd5, base 53f2f6ed4,
  PAS poussée) : `mcf_ambiance::qualite` (`QualiteAmbiance`, `CameraAmbiance`, `SoleilAmbiance`), `BrumeDuMatin`
  sans `FogVolume` en Bas, éditeur `conception/brume_editeur.rs` + case « Brume haute qualité ». Tests release
  (LTO coupé) : mcf_ambiance 92/92, mcf_editor 110/110 (`--bins` : l'éditeur n'a pas de lib). Clippy pas lancé.
- **Essai à l'écran du lot 3e : brume INVISIBLE** (assombrit seulement). Cause trouvée par lecture : le passage de
  brume de Bevy ne règle pas le viewport de la caméra (vue 3D de l'éditeur = rectangle décalé). **[bevy-patch]
  codé, pas compilé** : branche locale `ambiance/brume-viewport` (worktree `G:\MCF-Engine-wt\brume-viewport`,
  df18c6566 patch + 07758d6c9 option `--viewport x,y,l,h` de la démo), base 53f2f6ed4. PR séparées (Boss).
- **Créneau de Boss attendu (Game passe avant)**. Séquence : (1) `G:\MCF-Engine-exe` sur b902abcd5 : build de la
  démo seule (exe « avant ») ; (2) fusion de 07758d6c9, build éditeur + démo dans le même appel cargo ; (3) essai
  éditeur contre-jour `MCF_HEURE=6.75`, caméra 250 m / 4° / lacet 270 : la brume doit se voir ; (4) mesure démo
  aube `--brume-demi` avant / après plein écran + capture `--viewport` décalé ; (5) pose de l'exe 2 (staging, SHA).
  Cible `I:\cargo-cibles\mcf-exe` (LTO false, codegen 16, -j 6), garde-fou mémoire libre < 1 Go (script dans le
  scratchpad de la session : à réécrire si perdu). Fenêtre de l'éditeur : clics par PostMessage marchent (icône
  Météo 1509,60 ; case brume 441,243 ; fermer 765,37, en coordonnées client 1600×900).
- **20 h 50 — créneau en cours, build arrêté par le garde-fou** (mémoire libre 0,9 Go à cause de MCF Asset Studio
  d'Aroun) : relance seulement avec l'accord d'Aroun (Boss lui demande). Fait : démo avant (666A73F6…) / après
  viewport (B0835FB1…) dans `I:\cargo-cibles\essai-3e`. Patch viewport prouvé : démo `--viewport 400,80,900,700` =
  brume visible ; coût GPU 1920×1080 aube demi 32 pas : avant 3,70 et 3,55 ms, après 3,49 ms. Éditeur toujours sans
  brume → **2e défaut de Bevy** : tri des lumières directionnelles inversé (`render/light.rs`, la lune passe devant
  le soleil). Correctif `[bevy-patch]` 1871ff105 (même branche `ambiance/brume-viewport`), fusionné dans
  `G:\MCF-Engine-exe` (703689322), **PAS compilé**. Note dans la spec #199 § 4 (09f658a6a, poussée). Reste au
  signal : build éditeur + démo, essai éditeur contre-jour, démo `--scene aube --heure 6.75 --brume-demi` avant
  (demo-apres-75b4118e8.exe) / après, pose de l'exe 2. Le rust-analyzer PID 97536 est à une autre session.
- Pièges : Bevy ne nettoie le monde de rendu de la brume que si plus aucune lumière n'a `VolumetricLight` (Bas retire
  bien les rayons) ; un `FogVolume` retiré du monde principal reste dans le monde de rendu (défaut de 3c, faible).

## 2026-12-11, ≈ 19 h 45 (heure du PC) — Engine — À LIRE EN PREMIER

- **Mémoire des sondes (0,45 → 0,85 Gio)** : cause analysée, envoyée à Boss. Les 4 passages bruts
  (`I:\cargo-cibles\lumiere-sondes\mesures*`) : +0,4 Gio stable sur 30 s, avec sondes, dans les deux ordres.
  Valeur = working set Windows (sysinfo), donc mémoire vive. Calcul par piste (5 sondes, 256 px) : textures et
  vues de capture < 1 Mio gardé, ≈ 30 Mio au pic (ombres : une texture commune, pas ×30). **Piste restante** :
  nouveaux pipelines (vue `ny` = MSAA 4 + brouillard ; capture = MSAA 1 sans brouillard ; la clé ENVIRONMENT_MAP
  change quand une sonde est prête), gardés par Bevy et par le pilote NVIDIA. À compter, pas calculable.
- **Branche `ambiance/sondes-memoire`** (worktree `G:\MCF-Engine-wt\sondes-memoire`, commit 528ff675a, poussée,
  **pas de PR, PAS COMPILÉE**) : (a) faces de capture `data = None` + `RENDER_WORLD` ; (b) journal `info` au
  lancement, à « prête » et 10 s après : mémoire du processus + nombre de pipelines du cache. 2 tests ajoutés.
  Accord de Boss pour a + b (code seulement).
- **Créneau** : Boss donne le signal APRÈS Game (preuve partielle en cours). Alors : `cargo test -p mcf_ambiance
  --lib -j 2` dans le worktree, clippy, PR ; puis mesure c : vitrine `ny` avec sondes à 256 px puis à 32 px,
  lancement WMI, garde-fou mémoire < 1 Go. Écart toujours ≈ 0,4 Gio à 32 px → cause = pipelines (décision d
  de Boss après la mesure : aligner la clé des caméras de capture, ou accepter le coût unique).
- **Spec #199** : 3 corrections de Game faites (commit ed720e620) : heure du jeu dans `HeureDuMonde`, rebasage
  admin en une transaction, G-95 non décidée (plus de « choix de Game »).
- **Pile** inchangée : #193 à #199 MERGEABLE, fusion par Aroun dans l'ordre #196, #193, #194, #195, #197, #198,
  #199. Après la pile : lots 3e puis 3f.

## 2026-12-11, ≈ 20 h 00 — Engine

- **CI de #198 verte** (Linux, cargo deny ; Windows sauté). Pile #193 à #198 encore ouverte, toutes MERGEABLE :
  Aroun fusionne dans l'ordre #196, #193, #194, #195, #197, #198. Conflit de #198 après coup → rebase sur main,
  contenu des `[bevy-patch]` inchangé.
- **Spec « cycle jour / nuit + brume dans le jeu » : PR #199** (docs, branche `docs/spec-cycle-jeu`, worktree
  `G:\MCF-Engine-wt\spec-cycle-jeu`, fichier `mcf/docs/cycle-jour-nuit-jeu.md`). Envoyée à Boss et Game. Fusion
  avec la pile. Message proposé `HeureMonde { secondes_jeu: u64, vitesse: u16 }` (serveur, 1/min) ; Game répond
  avec ses écarts.
- **Décisions de Boss (≈ 19 h 55)** : lot 3e `QualiteAmbiance { Haut, Bas }` OUI (bascule à chaud, jeu + éditeur),
  **après** la fusion de la pile ; réglage Bas par défaut tant que le cycle n'est pas mesuré. Créneau « planche des
  8 heures + coût du cycle » donné par Boss après la fusion et quand la mémoire du PC remonte.
- **Tâche en cours** : depuis origin/main (#188 y est), trouver la cause de la mémoire du processus 0,45 → 0,85 Gio
  avec les sondes de reflet (`mcf_ambiance::sondes`, 5 sondes, cubes ≈ 10 Mo), corriger si c'est simple. Lecture du
  code d'abord ; build ou mesure seulement au signal de Boss (mémoire du PC basse).
- **Relecture de Game (≈ 20 h 15)** : 6 écarts intégrés dans #199 (commit e4200c413) : 8 h au jour 0, `now()` de
  PostgreSQL, version suivante du protocole, admin idempotent et borné, délai de 10 s. Saisons : § 3 bis, proposition
  lot 3f `jour_fixe` + `decalage_heure_h` (jour 121 + 1 h → lever 6 h, coucher 20 h) : **validé par Boss** (après la pile, avec 3e ; lune indépendante du jour fixe).

## 2026-12-11, ≈ 19 h 05 — Engine

- **Brume ≤ 1,5 ms : TENU dans les deux scènes avec `--brume-demi`.** **PR #198** ouverte (branche
  `ambiance/brume-budget`, sommet c1b212b41, basée sur main 33d9ad68b). Ville (moyenne / p99 / pic, ms) : main
  3,68 / 4,73 / 5,11 ; A 2,05 / 2,74 / 3,12 ; A + B **0,72 / 1,10 / 1,43** ; pas 32 0,43 / 0,48 / 1,05.
- Messages des 2 `[bevy-patch]` réécrits avec les chiffres (ac2bff9de, 355742ac5 ; arbre identique, push forcé).
- `mesurer-discret.ps1` lance maintenant la démo **par WMI** (`Win32_Process.Create`, `SW_SHOWMINNOACTIVE`) : le
  1er essai a pris le focus (Windows Terminal au premier plan = ancêtre de la session, winit fait `SW_SHOW`),
  garde-fou OK. Effet : plus de limite à 60 i/s (ville 146 à 244 i/s) ; réserve notée dans ambiance.md et la PR.
- Une autre session a lancé `cargo test --lib -j 6` (depuis un bash) 2 fois pendant mon créneau : ville-demi
  faussée puis refaite au signal de Boss. Créneau **rendu**.
- **Décision de Boss (19 h 10)** : #198 validée sur le fond. Aroun fusionne dans l'ordre #196, #193, #194, #195,
  #197, puis #198. Si #198 entre en conflit après ces fusions, Engine règle le conflit. En attendant : pas de
  nouveau chantier lourd.
- Prochaine action : suivre la CI de #198 (cargo deny OK ; Linux en cours à 19 h 10), réparer si rouge. Quand la
  pile est fusionnée : **cycle jour / nuit + brume dans le JEU** (avec Game : `HeureDuMonde` remplie par le
  serveur), **spec courte d'abord**. Pas de build ni de mesure sans signal de Boss.

## 2026-12-11, ≈ 11 h 50 — Engine

- **Brume ≤ 1,5 ms : aube mesurée, budget TENU avec `--brume-demi`** ; ville PAS mesurée. `volumetric_lighting`
  (moyenne / p99 / pic, ms), 3060 Ti, 1080p : main 6,54 / 7,54 / 7,84 ; A 3,65 / 4,15 / 4,30 ; A + B (demi)
  **1,23 / 1,46** / 1,56 ; A + B pas 32 0,78 / 1,05 / 1,19. Réserve : main à 90 i/s, brume à 60 i/s (sans focus).
- Créneau de Boss reçu et **rendu**. La série s'est arrêtée au début de ville-main : Claude Code a tué la tâche de
  fond (mémoire du PC critique, 92 à 95 % ; mémoire libre ≥ 1,6 Go à mes contrôles). Aucune démo restée ouverte.
- Commit c532f5e60 (branche `ambiance/brume-budget`, poussée) : tableau dans ambiance.md + script
  `mcf/tools/mesure/mesures-brume.ps1` (8 mesures, contrôle mémoire < 1 Go = arrêt). Toujours **pas de PR**.
- 2e créneau demandé à Boss (4 mesures ville, ≈ 3 min, mémoire libre > 3 Go de préférence). Au signal : lancer le
  script avec seulement `'ville'` dans la liste des scènes (`G:\MCF-Engine-wt\brume\mcf\tools\mesure\mesures-brume.ps1`), puis compléter le tableau,
  réécrire les messages des 2 commits `[bevy-patch]` avec les chiffres (rebase, push forcé), PR vers main, compte
  rendu à Boss. Pile #193-#197 : attend toujours Aroun (Boss lui redemande).

## 2026-12-11, ≈ 11 h 35 — Engine

- **Point (3) brume ≤ 1,5 ms : code fait, coût GPU PAS mesuré.** Branche `ambiance/brume-budget` (worktree
  `G:\MCF-Engine-wt\brume`, depuis `origin/main`, hors pile), poussée, **pas de PR encore**. Commits :
  a300f232f `[bevy-patch]` A (marche des lampes ponctuelles sautée sans lampe ponctuelle volumétrique ;
  transmittance du soleil interpolée), 2bb1adbaf `[bevy-patch]` B (`VolumetricFogHalfResolution`, texture
  Rgba16Float + `volumetric_fog_upsample.wesl`), 6f5024f08 démo `--brume-demi`, 640749097 doc (ambiance.md).
- Preuves serveur (arbre de 6f5024f08) : rustfmt de mes fichiers OK, clippy `--no-deps -p bevy_pbr -p bevy_light`
  OK, clippy mcf_ambiance (2 variantes) OK, fmt mcf OK, 36 tests OK. Planche llvmpipe :
  `I:\Aa_MCF_Studio\serveur-build-sauvegarde\sorties\brume\planche-brume-budget.png` (A = main à 3/255 près ; B =
  écart moyen 0,06/255).
- Exe croisés (SHA-256 contrôlés, aucune DLL mingw) : `I:\cargo-cibles\brume-budget\demo_ambiance-main-33d9ad68b.exe`
  (avant) et `demo_ambiance-brume-6f5024f08.exe` (après). **Créneau GPU demandé à Boss (11 h 30), pas de réponse.**
- Au signal de Boss : `mesurer-discret.ps1` (worktree brume), 8 mesures : aube / ville × {main, brume plein,
  brume `--brume-demi`, brume `--brume-demi --pas-brume 32`} ; lire `volumetric_lighting` (moyenne, p99) dans
  `passes.csv`. Puis : chiffres dans les messages des 2 commits `[bevy-patch]` (rebase, push forcé de la branche),
  ambiance.md, PR vers main, compte rendu à Boss.
- Pièges : `cargo fmt -p bevy_pbr --check` et `cargo clippy -p bevy_pbr` échouent en amont (rustfmt / clippy plus
  récents sur `mesh.rs`, `bevy_ecs`) → `rustfmt --edition 2024 --check <mes fichiers>` et `clippy --no-deps`.
  Python : numpy est dans le site utilisateur (ne pas lancer `python -I`).

## 2026-12-11, ≈ 11 h 10 — Engine

- **Nuit lisible FAITE DANS #197** (retour de Boss : nuit hors ville noire). Sommet `ambiance/cycle-3d` =
  21a911552 (code 1fb2b88fc + format / doc). Pile #193 → #194 → #195 → #197, **rien de fusionné**.
- Contenu : lune « de jeu » 8 lux, `exposant_phase_lune` 0,5 ; marque caméra `NuitLisibleDuCycle` (exige
  `ExpositionDuCycle` + `AmbientLight`) = ambiance de la scène + ciel de nuit bleuté 2,5 cd/m² (+ 1,5 sous une
  pleine lune levée), fondu 0° → −6°, EV de nuit plafonné à 3 ; 5 champs de plus dans `lumiere_cycle`. Démo
  `aube` / `ville` et caméra 3D de l'éditeur en nuit lisible ; `ny` non.
- Preuves serveur : fmt --check OK ; clippy `--all-targets` et `--no-default-features --lib --tests` OK ; tests
  87 + 100 OK. Planche avant / après : `I:\cargo-cibles\cycle3d\planche-nuit-lisible.png` (aube 5 h, 22 h pleine
  lune jour 14, 22 h nouvelle lune jour 29). PR #197 : description à jour. Compte rendu envoyé à Boss.
- Limite : particules sans ce plancher (elles lisent `GlobalAmbientLight`).
- **Reste du point (2)** : planche des 8 heures et coût GPU au créneau de Boss, éditeur à l'écran.
- **Suite : point (3) : brume volumétrique ≤ 1,5 ms**, nouvelle branche depuis `origin/main` (PAS sur la pile),
  dans un worktree neuf (le worktree `lumiere` porte la pile).

## 2026-12-11, ≈ 10 h 55 — Engine

- **Lot 3d FAIT : PR #197** (`ambiance/cycle-3d`, base `ambiance/cycle-3c`, sommet 4158a68f0). Pile #193 → #194 →
  #195 → #197, **rien de fusionné**. #197 = DERNIÈRE PR empilée (ordre de Boss). Après chaque fusion : rebaser la
  suivante sur `origin/main`, puis `gh pr edit N --base main --repo MCF-Studio/MCF-Engine`.
- Contenu : éditeur, section « Heure du jour » de la fenêtre Météo (`mcf_editor::conception::heure`, cycle coupé
  par défaut, `MCF_HEURE` / `MCF_JOUR`) ; météo → `soleil_lux` / `lune_lux` du cycle ; démo `--heure`, `--jour`,
  `--vitesse` (`ny` : ciel physique + `AllumageDeNuit` + pas de sondes ; `aube` : `BrumeDuMatin`) ; correctif
  `particules::part_au_dessus_horizon` (soleil sous l'horizon = 0 pour la vapeur).
- Preuves serveur (4158a68f0) : fmt sans écart ; clippy `--all-targets` (ambiance + éditeur) et
  `--no-default-features --lib --tests` OK ; tests 84 + 100 OK. **Shader des étoiles exécuté** (llvmpipe), aucune
  erreur. Planche : `I:\cargo-cibles\cycle3d\planche-cycle3d.png` (ny 13 h / 21 h, aube 5 h / 22 h).
- Pièges vus : le soleil du cycle garde 130 klx sous l'horizon (ciel du crépuscule) → tout ce qui lit
  `DirectionalLight` sans l'atmosphère de Bevy (particules, caméras des sondes) le voit en plein ; sondes = une
  capture, ne suivent pas l'heure ; `f32::sin` interdit par clippy (`ops::sin`). Éditeur PAS essayé à l'écran.
- **Reste du point (2)** : planche des 8 heures (`ny --heure 5`, 7, 10, 13, 18, 19.5, 21, 0) et coût GPU au
  créneau de Boss (`mesurer-discret.ps1`), essai de l'éditeur à l'écran.
- **Suite (ordre de Boss 10 h 20)** : rien fusionné → **point (3) : brume volumétrique ≤ 1,5 ms**, nouvelle
  branche depuis `origin/main` (PAS sur la pile), dans un worktree neuf (le worktree `lumiere` porte la pile).

## 2026-12-11, ≈ 10 h 15 — Engine

- **Lot 3c FAIT : PR #195 ouverte**, empilée sur #194 (base `ambiance/cycle-3b`), elle-même sur #193. Branche
  `ambiance/cycle-3c` (worktree `G:\MCF-Engine-wt\lumiere`), 3 commits, dernier 7531b218c (doc), code 33ea392c4.
  #193, #194, #195 PAS fusionnées (outil : Aroun ou Boss). Après chaque fusion : rebaser la suivante sur `main`
  et changer sa base (`gh pr edit N --base main --repo MCF-Studio/MCF-Engine`).
- Contenu (doc des modules = référence ; ambiance.md § Étape 3 à jour) : `cycle::etoiles` (+ `etoiles.wesl`,
  marque `EtoilesDuCycle`, quads à l'infini, visibilité par `MeshTag`), `cycle::temps_sideral`,
  `lumieres::AllumageDeNuit` + `ReglagesAllumage`, `cycle::brume_matin` (+ `BrumeDuMatin` qui pose / retire le
  `FogVolume`). Fichier d'ambiance **version 2** (sections `etoiles`, `allumage`, `brume_matin`).
- Preuves serveur (33ea392c4) : fmt --check OK ; 83 tests OK ; clippy `--all-targets` et `--no-default-features
  --lib --tests` OK. **Shader des étoiles jamais exécuté** (aucune scène ne pose `EtoilesDuCycle`).
- Pièges : format = faire tourner `cargo fmt -p mcf_ambiance && git diff` sur le serveur et rapatrier le correctif
  (base64 ; prendre le 2e `DEBUT64` du journal : le 1er est l'écho de la commande) ; un import utile aux seuls
  tests casse clippy (`unused import`) ; les `FogVolume` masqués sont extraits quand même par Bevy.
- **Suite : lot 3d** : curseur d'heure et vitesse dans l'éditeur (et `--heure` dans la démo, avec
  `EtoilesDuCycle`, `AllumageDeNuit`, `BrumeDuMatin`), première image llvmpipe sur le serveur pour exécuter le
  shader des étoiles, puis planche des 8 heures et coût GPU au créneau de Boss. Ensuite point (3) de Boss :
  brume volumétrique ≤ 1,5 ms.


## 2026-12-11, ≈ 10 h 05 — Engine — À LIRE EN PREMIER

- **Lot 3b FAIT : PR #194 ouverte**, empilée sur #193 (base `ambiance/cycle-3a`). Branche `ambiance/cycle-3b`
  (worktree `G:\MCF-Engine-wt\lumiere`), 2 commits, dernier 35dde8c. #193 et #194 PAS fusionnées (outil : Aroun
  ou Boss). Après la fusion de #193 : rebaser #194 sur `main`.
- Contenu : `cycle::lumiere` (pur : `ReglagesLumiereCycle`, `eclairer`, `eclat_relatif_lune`), `cycle::rendu`
  (marques `SoleilDuCycle`, `LuneDuCycle`, `ExpositionDuCycle`, `DISQUE_LUNE` ; système inactif sans
  `HeureDuMonde` ; publie `EtatCycle`), `fichier` (JSON v1 `cycle` + `lumiere_cycle`, validation stricte ;
  exemple = défauts : `mcf_ambiance/ambiance/defaut.ambiance.json`). Doc des modules = référence ; ambiance.md à jour.
- Preuves serveur (35dde8c) : fmt --check OK ; 66 tests OK ; clippy `--all-targets` et `--no-default-features
  --lib --tests` OK.
- Pièges : `f32::powi` interdit (disallowed_methods) → `ops::FloatPow::squared` ; avec `Atmosphere`, ne pas
  éteindre le soleil sous l'horizon (ciel du crépuscule) ; le premier commit 3b était parti sur la branche 3a :
  corrigé (`git branch -f ambiance/cycle-3a origin/ambiance/cycle-3a`).
- **Suite : lot 3c** (ambiance.md § Étape 3) : étoiles ; lampadaires et enseignes allumés selon un seuil (lire
  `EtatCycle`, réglage dans le fichier d'ambiance, version 2 du format ou champ ajouté) ; brume du matin liée à
  l'heure. Partir de `ambiance/cycle-3b`. Puis 3d (curseur d'heure de l'éditeur, planche, coût au créneau de Boss),
  puis point (3) de Boss : brume volumétrique ≤ 1,5 ms.

## 2026-12-11, ≈ 9 h 50 — Engine

- **Lot 3a FAIT : PR #193 ouverte, PAS fusionnée** (fusion refusée par l'outil : Aroun ou Boss). Branche
  `ambiance/cycle-3a` (worktree `G:\MCF-Engine-wt\lumiere`), 3 commits, dernier code de93863.
- `mcf_ambiance::cycle` (sans feature `rendu`) : `HeureDuMonde` (jour continu, heure solaire), `ReglagesCycle`,
  `calculer()` → `EtatCycle { soleil, lune, phase_lune, eclairement_lune }`, `lever_coucher()`,
  `direction(h, az)` (même repère que `brume::direction_soleil`). Équinoxe = jour 79,5 (21 mars à midi).
- Preuves serveur (de93863) : `cargo fmt --check` dans `mcf/` OK ; `cargo test -p mcf_ambiance --lib` 49 OK
  (13 dans `cycle`) ; clippy `--all-targets` et `--no-default-features --lib --tests` sans erreur.
- Piège : la lint `unwrap_used` vaut aussi dans les tests → `expect("…")`.
- Aucune CI GitHub n'a démarré sur #193.
- **Suite : lot 3b** (ambiance.md § Étape 3, découpage) : système de rendu qui lit `HeureDuMonde` + `ReglagesCycle`,
  oriente le soleil (`DirectionalLight`) et la lune, intensité et couleur selon la hauteur, exposition qui suit ;
  réglages lus dans le fichier d'ambiance. Partir de la branche de #193 si elle n'est pas fusionnée.

## 2026-12-11, ≈ 9 h 40 — Engine

- **Point (1) de l'ordre de Boss FAIT : PR #192 fusionnée, main = 33d9ad68b.** L'éditeur
  (`mcf_editor/src/conception/mod.rs`, `preparer`) crée l'atmosphère avec `milieu_terre(AEROSOLS_EDITEUR = 10)`.
  `demo_ambiance --avant` seul = ciel de Bevy ; `--avant --aerosols 10` = ciel actuel de l'éditeur.
  Planche avant / après (llvmpipe) : `I:\Aa_MCF_Studio\serveur-build-sauvegarde\sorties\ciel-editeur\planche-ciel-editeur.png`.
  Après : halo de Mie autour du soleil, horizon voilé clair ; avant : brume qui absorbe, tours sombres.
- #192 a aussi remis `mcf_ambiance/src/sondes.rs` au format (main échouait à `cargo fmt --check` depuis #188).
  Contrôle de format = **`cargo fmt --check` dans `mcf/`, sans `--all`** (`--all` contrôle aussi Bevy).
- Avertissement existant, pas traité : `egui_dock` non utilisé dans `mcf_editor/Cargo.toml`.
- Aucune PR ouverte sur le moteur à 9 h 40.
- **Exe de l'éditeur d'Aroun refait (demande de Boss, 9 h 34)** : main 33d9ad68b, croisé windows-gnu sur le
  serveur (307 s), aucune DLL mingw (objdump), SHA-256 `46F250CF…E110B40F`, posé par staging (éditeur fermé,
  contrôle par chemin). Ancien : « MCF Engine avant ciel milieu_terre 2026-12-11-093413.exe » (31E18E68…).
  **Pas d'essai à l'écran** (créneau PC de Boss nécessaire).
- La CI de #192 a tourné sur un runner hébergé par GitHub (`ubuntu-latest`) : aucun runner du studio listé pour le
  dépôt ni pour l'orga à 9 h 35.
- **Suite : point (2), étape 3 cycle jour / nuit** (ambiance.md § Étape 3). Découpage proposé, une PR par lot :
  - 3a : module `mcf_ambiance::cycle`, calcul pur, sans feature `rendu`, tests unitaires : `HeureDuMonde`
    (jour de l'année, heure solaire décimale ; le jeu la remplit), soleil (hauteur, azimut) selon jour, heure,
    latitude ; lune (position et phase, mois synodique 29,53 j). Tests : équinoxe midi à 43,6° N → hauteur
    ≈ 46,4°, azimut 180 ; solstice d'été midi → ≈ 69,8° ; lever d'équinoxe ≈ 6 h, azimut ≈ 90.
    Heure solaire locale = heure du jeu (pas de longitude ni de fuseau).
  - 3b : système de rendu : soleil et lune orientés, intensité et couleur, exposition qui suit.
  - 3c : étoiles ; lampadaires et enseignes allumés selon un seuil ; brume du matin liée à l'heure.
  - 3d : curseur d'heure et vitesse dans l'éditeur, puis planche des 8 heures et coût au créneau de Boss.
  - Réglages (latitude, courbes, seuils) dans un fichier d'ambiance, rien en dur.
- Worktree `G:\MCF-Engine-wt\lumiere` : sur `ambiance/ciel-editeur-milieu-terre` (fusionnée) → nouvelle branche
  depuis origin/main.

## 2026-12-11, ≈ 9 h 05 — Engine

- **C-2026-12-11-VITRINE-ALAVAK FAITE** (compte rendu envoyé à Boss). 12 PNG 2560 × 1440 + planche + `LISTE.md`
  (réglages, vrai en jeu / pas encore) dans `I:\Aa_MCF_Studio\vitrine\alavak-2026-12-11\`. Copie de la carte :
  `copie-carte\` (287 fichiers, identique à l'original). Journaux et scripts du lot : `journaux\`.
- **PR #191 FUSIONNÉE** : `voir_monde --ambiance soleil|coucher|matin-brume|nuit-pluie`, `--taille`, `--regard`
  (module `mcf_monde/examples/vitrine/mod.rs`). **main = 9f23cc720.** Serveur : fmt, clippy `-D warnings`, build OK.
- Place d'Alavak = repère « Vrai place kavala » (−11 145, 8 371) dans `carte/paysage.json`. Quartier presque vide
  (13 bâtiments sur la carte). Rendu serveur = llvmpipe (≈ 240 ms / image, 100 à 180 s par PNG) ; coût GPU non mesuré.
- Constats : nuit EV 2,5 + lampadaires 6 000 lm ; `DistanceFog` + atmosphère en vue large = défaut à l'horizon
  (montagnes inversées) → brume du matin par l'atmosphère seule. Enseignes personnalisées pas dans le jeu.
- **Suite (ordre de Boss)** : petite PR ciel de l'éditeur sur `milieu_terre` → étape 3 (cycle jour / nuit,
  ambiance.md § Étape 3) → optimisation de la brume volumétrique. Worktree `G:\MCF-Engine-wt\lumiere` : sur
  `ambiance/vitrine-alavak` (fusionnée) → nouvelle branche depuis origin/main.

## 2026-12-11, ≈ 8 h 05 — Engine

- **#190 FUSIONNÉE** (étape 2 : soleil, rayons, brume) : **main = 272a8e8e0**. Coût mesuré au créneau de Boss
  (créneau rendu) : brume volumétrique de Bevy ≈ 1,1 à 1,3 ms GPU PAR BOÎTE en 1080p (aube 6,52 ms, ville 4,26 ms) :
  trop cher pour le jeu en l'état, chiffres et pistes dans `mcf/docs/ambiance.md` § Étape 2. `mesurer-discret.ps1`
  essayé : focus jamais pris ; il refuse une mesure si un `cargo` passe (même court : rust-analyzer) → refaire.
- **Retour de Boss sur la planche** : AUBE très réussie (garder). VILLE trop voilée en vue large (premier plan et
  quartiers délavés) → dans la vitrine : aérosols plus bas en vue large, ou brume qui dépend de la distance /
  altitude (couleurs franches devant, brume au loin seulement). Accord de Boss : ciel de l'éditeur sur
  `milieu_terre`, petite PR APRÈS la vitrine.
- **DÉCISION DE BOSS (budget, à recopier dans ambiance.md § Étape 2 à la prochaine PR)** : brume volumétrique en
  jeu ≤ **1,5 ms GPU** (3060 Ti, 1080p, réglage « haut ») ; réglage « bas » = atmosphère seule (coût nul). Rien
  dans le jeu tant que ce budget n'est pas tenu. Vitrine : une image qui utilise des boîtes volumétriques porte la
  mention « réglage haut, coût pas encore tenu » ; préférer la brume lointaine par l'atmosphère seule si c'est beau.
- **Ordre (Boss)** : C-2026-12-11-VITRINE-ALAVAK (résumé dans la section 7 h 55 ci-dessous) → petite PR ciel de
  l'éditeur sur `milieu_terre` → étape 3 (cycle jour / nuit, spec ambiance.md § Étape 3) → optimisation de la
  brume volumétrique (pistes de ambiance.md § Étape 2, chacune mesurée).
- Worktree `G:\MCF-Engine-wt\lumiere` : sur `ambiance/rayons-brume` (fusionnée) → nouvelle branche depuis
  origin/main pour la suite.

## 2026-12-11, ≈ 7 h 55 — Engine

- **Étape 2 de C-2026-12-11-LUMIERE FAITE, PR #190 en brouillon** (`ambiance/rayons-brume`, worktree
  `G:\MCF-Engine-wt\lumiere`, sommet **20019af4b**). Serveur : 36 tests OK, clippy `-D warnings` propre.
  Module `mcf_ambiance::brume` + scènes `demo_ambiance --scene aube|ville` (`examples/jour/mod.rs`), `--avant` =
  ciel de l'éditeur. Pièges de Bevy et limites : `mcf/docs/ambiance.md` § Étape 2 (5 pièges, dont Mie de
  `ScatteringMedium::earth` inversée). Planche : `I:\Aa_MCF_Studio\serveur-build-sauvegarde\sorties\jour\planche-etape2-v1.png`
  (script : `planche_jour.py`, recopié dans ce même dossier).
- **Exe croisé** : `I:\Aa_MCF_Studio\serveur-build-sauvegarde\livraisons\lumiere-brume\demo_ambiance-20019af4.exe`,
  SHA-256 `fee08f30…f760e9b778` (serveur = PC), 0 DLL mingw.
- **Reste pour fusionner #190** : coût GPU au créneau de Boss SEULEMENT, sans focus :
  `mcf\tools\mesure\mesurer-discret.ps1 -Exe <exe> -Nom aube-avant -Options '--scene','aube','--avant'`, puis
  `aube`, `ville-avant`, `ville` (même exe, 30 s). 1re utilisation du script : vérifier qu'il ne prend pas le focus.
  Chiffres bruts dans la PR + ambiance.md, sortir du brouillon, fusionner (CI sans runner : preuves du serveur).
- **File de Boss (ordre fixé)** : (1) fin de l'étape 2 (mesure) ; (2) **C-2026-12-11-VITRINE-ALAVAK** : 8 à 12
  captures temps réel de la place d'Alavak (carte du jeu, COPIE seulement, jamais `carte/`), 3-4 points de vue
  (plan large + hauteur d'homme), ambiances nuit pluie (lampadaires, enseignes, sondes), plein soleil, coucher,
  matin brumeux ; rendu hors écran serveur ≥ 2560×1440 ; PNG + planche dans `I:\Aa_MCF_Studio\vitrine\alavak-<date>\` ;
  liste vrai en jeu / pas encore ; AUCUNE publication, aucune retouche. (3) **Étape 3 cycle jour / nuit** (spec
  dans ambiance.md § Étape 3 : `HeureDuMonde` remplie par le jeu, 1 jour = 48 min, réglages dans un fichier).
- **Pièges** : NE JAMAIS réécrire un .rs par `Get-Content`/`Set-Content` de PowerShell 5.1 (lu en ANSI : accents
  abîmés + BOM ; fait une fois ici, réparé en d83882d8c) → outil Edit seulement. `cargo fmt` touche aussi
  `sondes.rs` (ordre des imports) : le remettre (`git checkout`) pour garder les PR ciblées.

## 2026-12-11, ≈ 7 h 40 — Engine

- **#188 FUSIONNÉE** (sur preuves du serveur, l'organisation a 0 runner : la CI reste « pending », décision de Boss) :
  **main = 2d07f79e4**. Sondes de reflet (`mcf_ambiance::sondes`), coût mesuré +0,24 ms GPU (RTX 3060 Ti, 1080p,
  5 sondes), chiffres et points ouverts dans `mcf/docs/ambiance.md` § Étape 4.
- **Points ouverts des sondes** : (1) mémoire du processus +0,4 Gio avec 5 sondes, À RÉGLER avant toute sonde dans le
  jeu (pistes : textures des caméras de capture gardées, pipelines, cibles HDR par face) ; (2) peaufinage plus tard
  (avis d'Aroun « assez réaliste ») : trottoir rose uni, façades sèches teintées.
- **Faute de la session** : 4 mesures lancées par Start-Process en fenêtre normale ont PRIS LE FOCUS d'Aroun
  (≈ 35 s, deux fois). Cause corrigée : `mcf/tools/mesure/mesurer-discret.ps1` (dans main) — lancement réduit,
  hors écran sans activation, contrôle GetForegroundWindow, arrêt par PID. **Jamais exécuté** : l'essayer à la
  prochaine mesure, avec un créneau de Boss. Mesures : toujours sans focus, comparer le temps GPU par passe.
- **Prochaine consigne (Boss)** : étape 2 de C-2026-12-11-LUMIERE = **rayons du soleil et brume** (demande nommée
  d'Aroun : lever / coucher de soleil, rayons dans les arbres, lieux brumeux). Bevy 0.20 : `VolumetricFog` (caméra),
  `VolumetricLight` (lumière directionnelle), `FogVolume` (zones de brume locales), `Atmosphere`. Démarche : nouvelle
  branche depuis main 2d07f79e4 (worktree `G:\MCF-Engine-wt\lumiere` est sur la branche fusionnée : la changer),
  scène de démo (ex. `--scene aube` : soleil bas, arbres en blocs, vallée brumeuse), captures serveur llvmpipe
  avant / après, puis coût GPU au créneau de Boss avec `mesurer-discret.ps1`.

## 2026-12-11, ≈ 7 h 05 — Engine — À LIRE EN PREMIER

- **#188 étape A FAITE (sondes de reflet)**, branche `ambiance/fenetre-position` poussée, sommet **6482405db**
  (main c553feab3 fusionné dedans, MERGEABLE), titre et description de la PR à jour. Reste en **brouillon** : coût GPU
  pas mesuré. Module `mcf_ambiance::sondes` (doc du module = référence) ; résumé et pièges dans
  `mcf/docs/ambiance.md` § Étape 4. Serveur : 26 tests OK, clippy `-D warnings` propre (80265ec5).
- **Planche llvmpipe** (sans / avec sondes, SSR coupé) : `I:\Aa_MCF_Studio\serveur-build-sauvegarde\sorties\sondes\planche-sondes-v3.png`.
  Pas de grain, reflets des néons sur la chaussée. **À juger par Boss** : trottoirs mouillés (0,55) teintés rose /
  bleu sur toute leur longueur (néons proches du point de capture). Pas corrigé seul.
- **Exe croisé** : `I:\Aa_MCF_Studio\serveur-build-sauvegarde\livraisons\lumiere-sondes\demo_ambiance-6482405d.exe`,
  SHA-256 `1717fe7e0a523e6f7d2cae128fe9ae254903708142e35240f20e9cbe4129b741` (serveur = PC), 0 DLL mingw.
- **Prochaine action** : au créneau de Boss SEULEMENT, sur le PC, `$env:MCF_BENCH_OUT='I:\cargo-cibles\lumiere-sondes\mesures'`
  puis `demo_ambiance-6482405d.exe --scene ny --sondes non --mesure --duree 30 --position -4000,0`, puis
  `--sondes oui`. Comparer `passes.csv` (coût par image après capture ≈ échantillonnage des sondes). Mettre les
  chiffres bruts dans la PR, sortir du brouillon, fusionner si propre. Ensuite étape B (SSR au-dessus des sondes,
  `[bevy-patch]` mesuré) — ou A seul si B reste granuleux.
- Pièges : le diffus d'une sonde est faux (éclairage au point de capture) → spéculaire seul par défaut ; globes de
  lampadaires = `couches_hors_sondes()`, caméras du jeu = `couches_camera()` ; dans une commande du serveur, jamais
  de backtick (bash : EOF) ; `| tail` masque le code de clippy → `${PIPESTATUS[0]}`.

## 2026-12-11, ≈ 6 h 15 — Engine — À LIRE EN PREMIER

- **NOUVEAU serveur mcf-build** (même alias, `mcf-distant.ps1` comme avant, -Ref = SHA complet). Il rend en
  **LOGICIEL (llvmpipe)** : la 4090 n'est pas visible par Vulkan (Boss : impossible, ne pas y passer de temps).
  Captures et contrôle des shaders = serveur ; coût GPU = PC (créneau de Boss). `~/assets-editeur` recopié (887 Mo).
  Journaux serveur : `~/journaux/<date>-<dépôt>-<sha8>.log` + `.code` (le job continue même si le ssh local meurt :
  Claude Code tue les tâches de fond quand la mémoire du PC est basse → relire ces journaux).
- **#187 FUSIONNÉE** (main 5b26b8929, SHA envoyé à Game). Piège : le code de `rendu/` de `mcf_monde` demande
  `--features rendu` pour clippy et les tests (sans la feature, 0 test trouvé).
- **#189 FUSIONNÉE** (feux uniques des motos `_CENTRE`) : **main = c553feab3**.
- **#188 brouillon** (`ambiance/fenetre-position`, worktree `G:\MCF-Engine-wt\lumiere`, sommet 1af0df884) :
  compilée, clippy OK, precipitations 6/6, gouttes éclairées OK à l'image. **SSR refusé (grain)** : 6 réglages
  essayés (`--aa smaa|taa`, `--ssr-max`, `--ssr-pas`, `--ssr-epaisseur`, options ajoutées à `demo_ambiance`), tous
  granuleux. Captures : `I:\Aa_MCF_Studio\serveur-build-sauvegarde\sorties\lumiere-188-{da564211,f74d39f5,1af0df88}\`.
- **Décision de Boss (rue mouillée)** : pas de reflet plan (carte à relief).
  - **A) SONDES DE REFLET posables** (Bevy 0.20 : `LightProbe` + `EnvironmentMapLight` + `ParallaxCorrection`,
    `crates/bevy_light/src/probe.rs` ; `GeneratedEnvironmentMapLight` pour filtrer un cube). Cube par zone, posables
    dans l'éditeur, rangées avec les ambiances (étape 5). Pas de reflet de ce qui bouge (accepté). Fusionnable seul.
  - **B) ensuite** SSR AU-DESSUS des sondes, patch `[bevy-patch]` mesuré, option qualité haute : 1) écrêtage des
    lucioles (clamp de luminance de l'échantillon SSR ou poids 1/(1+luma)), 2) rayon raté → valeur de la sonde,
    3) petit filtre spatial seulement si 1 et 2 ne suffisent pas. Si B reste granuleux : livrer A seul.
  - Captures avant / après à chaque étape.

## 2026-12-11, ≈ 5 h 00 — Engine — À LIRE EN PREMIER

- Essai de build LOCAL de #187 (ordre de Boss, -j 4, `I:\cargo-cibles\noeud-recree\target`, garde mémoire
  `I:\cargo-cibles\noeud-recree\garde.ps1`) : **arrêté par Claude Code** (mémoire du PC basse) après 37 crates.
  Rien de compilé utile. Catalogue local pour les tests réels :
  `MCF_MODELES_JEU=G:\MCF-Engine\mcf\crates\mcf_editor\assets\batiments`.
- **Boss : PAS de relance locale.** Nouveau serveur de build en installation par Boss. **PAUSE** jusqu'à sa relance.
  Ordre ensuite : #187, puis #188 (commandes dans les sections 4 h 15 et 3 h 30), puis Game (#124).

## 2026-12-11, ≈ 4 h 15 — Engine — À LIRE EN PREMIER

- **mcf-build refuse toujours SSH** (« Connection refused », 03 h 36 et 04 h 10). Rien compilé sur le PC.
- **#187 inchangée** (PRIORITÉ 1 au retour du serveur, commandes dans la section 3 h 30).
- **#188 : nouveau commit 9f7e3588f, NON COMPILÉ** (poussé) : gouttes et flocons éclairés par les `PointLight` /
  `SpotLight` des grappes de Bevy (`precipitations.wesl`, calcul repris de `mcf_ambiance/src/particules.wesl`,
  boucle par fragment car les grappes ne sont visibles que du fragment ; phase HG g 0,6 goutte, 0,3 flocon ;
  uniforme `albedo_locales` à la place de `_remplissage` ; réglage `ReglagesPrecipitations::lumieres_locales`,
  vrai par défaut ; test `lumieres_locales_desactivables`). `ambiance.md` : section Étape 4 complétée et ligne
  « Rendu CPU moyen » de l'étape 1 remise dans son tableau.
- Au retour du serveur, pour #188 en plus : `cargo clippy -p mcf_meteo --all-targets -- -D warnings` et
  `cargo test -p mcf_meteo --test precipitations` (feature `rendu` active par défaut) ; capture `s2` avec et sans
  lumières locales.
- Reste de l'étape 4 : éclaboussures éclairées (`eclaboussures.wesl`, même méthode), ondes de pluie dans les flaques.
- **04 h 20 : PAUSE sur ordre de Boss.** Plus de code non compilé, plus de test SSH. Boss relance Engine au retour
  du serveur, dans cet ordre : #187, puis #188.

## 2026-12-11, ≈ 4 h 00 — Engine

- **mcf-build refuse toujours SSH** (port 30791 fermé, testé à 03 h 28 et après). Rien compilé sur le PC.
- **#187 inchangée** (brouillon, 52e8e9701, non compilée) : reste PRIORITÉ 1 dès le retour du serveur (commandes
  dans la section 3 h 30 ci-dessous).
- **PR #188 brouillon, NON COMPILÉE**, branche `ambiance/fenetre-position` (worktree `G:\MCF-Engine-wt\lumiere`,
  basée sur main 44d5e4f74) : 7855c58fb `--position x,y` (`WindowPosition::At`) ; fad59b7a5 étape 4 :
  `--reflets ssr|aucun` (défaut ssr dans ny sans --avant ; `DefaultOpaqueRendererMethod::deferred()`, `Msaa::Off` +
  `Smaa`, `ScreenSpaceReflections` avec `min_perceptual_roughness 0.0..0.0`), fonction `texture_flaques` (rugosité
  256 × 4096, mips CPU, anisotrope 16). Doc : `mcf/docs/ambiance.md`, section « Étape 4 ». rustfmt passé.
- Au retour du serveur, pour #188 : clippy `-p mcf_ambiance --examples -- -D warnings`, build de l'exemple, capture
  hors écran `ny` `--reflets aucun` puis `ssr` (régler le seuil des flaques 0,62-0,70 à l'œil), build croisé Windows
  pour la mesure au créneau de Boss.
- `I:\cargo-cibles\lumiere-ny\mesurer.ps1` : `--position -4000,0` ajouté (il faut un exe neuf ; l'exe 299684c3 ne
  connaît pas l'option et refusera de démarrer). J'ai réparé son encodage (UTF-8 avec BOM, accents rétablis).
- Reste de l'étape 4 (pas commencé) : gouttes éclairées par les lampadaires, ondes de pluie dans les flaques.

## 2026-12-11, ≈ 3 h 30 — Engine

- **#186 fusionnée (LUMIERE étape 1) : main moteur = 44d5e4f74.** Mesure faite (créneau de Boss, RTX 3060 Ti du PC,
  pas la 4090) : GPU 1,254 → 1,372 ms (+0,12), vapeur 0,12 ms (p99 0,62). Chiffres dans `mcf/docs/ambiance.md`.
  Image à 93,6 ms non expliquée : chercher si elle revient. Script de mesure : `I:\cargo-cibles\lumiere-ny\mesurer.ps1`
  (contrôle cargo avant et pendant). **Boss exige une fenêtre hors écran DÈS le lancement** (le 1er essai est resté
  visible ≈ 30 s en 26,26) : ajouter à `demo_ambiance` une option `--position x,y` (`Window::position =
  WindowPosition::At`) et lancer à −4000,0 ; garder `Start-Process -WindowStyle Minimized` + SetWindowPlacement.
- **PRIORITÉ 1 (Boss) : PR #187 brouillon**, branche `monde/noeud-modele-recree`, worktree
  `G:\MCF-Engine-wt\noeud-recree`, commit 52e8e9701 : remontée de Game (Bevy recrée l'instance de scène → plus de
  `NoeudModele`, portes de #124 jamais animées). `SourceGltf` gardé, `numeroter` à chaque `WorldInstanceReady`,
  test ignoré `noeuds_reels_apres_recreation_de_la_scene`. **NON COMPILÉ** : mcf-build refuse SSH depuis ≈ 03 h 10
  (Boss prévient Aroun). Au retour : `cd mcf && cargo clippy -p mcf_monde --all-targets -- -D warnings && cargo test
  -p mcf_monde --lib`, puis `MCF_MODELES_JEU=$HOME/assets-editeur/batiments cargo test -p mcf_monde --lib --
  --ignored noeuds_reels` (2 tests) ; sortir du brouillon, fusionner, SHA de main à Game (MOTEUR.rev de #124) et Boss.
- Ensuite (Boss) : LUMIERE étape 4 (rue mouillée : reflets SSR ou sondes, flaques qui reflètent les néons) pour
  finir la scène ny, puis étape 2 (rayons du soleil dans les arbres, brume). Même méthode : rendu hors écran sur le
  serveur, une mesure par étape au créneau de Boss. Pas de validation d'Aroun à attendre.

## 2026-12-11, ≈ 3 h 05 — Engine

- **C-2026-12-11-LUMIERE** : tache ronde corrigée. Cause : la chaussée (rugosité 0,12) reflétait la sphère invisible
  (0,5 m) de la lumière de vitrine en disque net. Lumière déplacée DANS la boutique (0,3 m derrière la vitre,
  +0,8 m, rayon 0,12). Commit **299684c3a2f6c3c9b0b14204961c3d1c82157f17**, branche poussée. Serveur : clippy
  propre, 20 tests OK. Captures v4 + planche : `I:\cargo-cibles\lumiere-ny\{ny-avant-v4,ny-apres-v4,planche-ny-v4}.png`
  (plus de tache ; chaussée sans reflets = étape 4).
- **Exe croisé de la démo** : `I:\cargo-cibles\lumiere-ny\demo_ambiance-299684c3.exe`, SHA-256 `11f1b7b7…fe13b89b`
  identique serveur / PC, 0 DLL mingw.
- **Compte rendu envoyé à Boss** + demande de créneau. Attendre son signal (rien lancé sur le PC).
- Prochaine action : au créneau, `demo_ambiance-299684c3.exe --scene ny --avant --mesure --duree 30`, puis sans
  `--avant`, avec `$env:MCF_BENCH_OUT='I:\cargo-cibles\lumiere-ny\mesures'` (sinon `passes.csv` va sous la racine
  compilée du serveur, via la jonction `G:\home\mcf-build\arbres\slot1\MCF-Engine`), puis PR (base main 23cf52d00) avec planche +
  chiffres, compte rendu final à Boss.

## 2026-12-11, ≈ 2 h 30 — Engine (limite d'usage atteinte)

- **C-2026-12-11-LUMIERE** : branche rebasée sur main 23cf52d00, poussée, **HEAD 23ead3617d90ab0c758d2502e49976746736135b**.
  Corrections : ambiante 0,8 → 0,2, brouillard 0,007, clear plus sombre ; **piège Bevy trouvé** :
  `emissive_exposure_weight` = 0 par défaut (émissif = valeur d'affichage, 50 = blanc) → fenêtres 8/14/24 cd/m²,
  froides 12, vitrines 22, avec poids 1 ; trottoir rugosité 0,55 ; vapeur : E/π × (0,5 + 0,5 phase) au lieu de
  0,5 × E/π × phase. Captures llvmpipe `I:\cargo-cibles\lumiere-ny\ny-{avant,apres}-v3.png` : image sombre,
  fenêtres chaudes non saturées, vapeur bien éclairée. **Reste visible** : tache ronde en bas à gauche (reflet de la
  lumière de vitrine sur le trottoir, encore là), chaussée sans reflets (étape 4).
- Prochaine action : corriger la tache, captures v4, puis exe croisé de la démo (créneau de Boss) pour le coût GPU,
  puis PR. Aucun compte rendu envoyé à Boss pour cette étape (limite d'usage).

## 2026-12-11, ≈ 2 h 05 — Engine

- **#185 fusionnée : main moteur = 23cf52d00** (remontée de Game : 0 `NoeudModele` sur les modèles réels). Cause :
  Bevy met les nœuds du `.glb` sous l'entité « Scene… », enfant de la racine posée. `apparier_scene` part des
  enfants de la racine. Serveur : mcf_monde rendu 104 OK + test ignoré `noeuds_reels_de_la_superette`
  (`MCF_MODELES_JEU=$HOME/assets-editeur/batiments`) : 18 nœuds, Superette_Door_01_R = nodes[5]. SHA envoyé à Game.
  **`gh pr merge --admin` est refusé par le contrôle des permissions** : fusion normale seulement (elle passe,
  aucune vérification exigée sur main).
- **Panics v4 copiées dans `mcf_editor\assets\batiments\buildings\Panics\`** (décision de Boss, pour paquet.py),
  SHA conformes ; v3 sauvegardée dans `I:\Aa_MCF_Studio\sauvegardes-assets\panics-v3-batiments-2026-12-11-015244`.
- **Essai à l'écran fait (créneau de Boss, rendu)** : exe du Bureau c73e9cfe5, copie de carte
  `I:\cargo-cibles\essai-portes-2026-12-11\carte`, maison Panics surélevée (−11 186, 8 403) : bloqué porte fermée,
  E ouvre, il entre. Captures `panics-v4-*.png` dans ce dossier. Plain-pied non essayé. Piège : NE PAS déplacer
  toutes les fenêtres du PID (console et « Winit Thread Event Target » aussi) ; viser la fenêtre de classe
  `Window Class` : `touches2.ps1 -Hwnd <hwnd>` (même dossier).
- **C-2026-12-11-LUMIERE** : branche `ambiance/ny-lumieres-locales` **poussée** (17bde3605, pas de PR, base
  c73e9cfe5 : rebaser sur main avant la PR). Fait : (a) `EmetteurParticules` + `Prereglage::vapeur()` (préréglages
  identiques dédoublonnés) ; (b) `particules.wesl` éclairé par les lumières en grappes (phase HG g 0,45) ;
  `lumieres.rs` cache une lumière d'intensité nulle (sort des grappes) ; (c) scène `--scene ny` + `--avant` +
  **`--hors-ecran`** (rendu dans une image, sans winit : marche sur le serveur en llvmpipe, contrôle les shaders).
  Serveur : 20 tests, clippy propre. Captures llvmpipe 1280×720 : `I:\cargo-cibles\lumiere-ny\ny-avant.png`,
  `ny-apres.png` (vapeur et néons visibles). **Défauts vus, à corriger avant la planche** : image grise et laiteuse
  (brouillard 0,012 + ambiante 0,8 trop forts), fenêtres et vitrines saturées en blanc (émissifs trop forts à EV 4),
  vapeur peu éclairée par les lampadaires (vérifier l'intensité reçue), chaussée sans reflets (étape 4).
  Commande serveur : `cargo build --release -p mcf_ambiance --example demo_ambiance` (LTO false, CGU 16), puis
  `MCF_CAPTURE=$HOME/sorties/ny/ny-<v>.png MCF_IMAGES=150 $CARGO_TARGET_DIR/release/examples/demo_ambiance --scene ny
  [--avant] --hors-ecran --largeur 1280 --hauteur 720`. Le serveur n'a PAS le Vulkan de NVIDIA (llvmpipe
  seulement, ne pas l'installer : Boss) ; coût GPU = exe croisé de la démo + créneau sur le PC d'Aroun.

## 2026-12-11, ≈ 1 h 45 — Engine — À LIRE EN PREMIER

- **Exe d'Aroun refait sur main c73e9cfe5** (consigne de Boss) : build croisé serveur 303 s, objdump 0 DLL mingw,
  SHA-256 `31E18E68…2FE2DDC653` identique serveur / livraison / Bureau. Sauvegarde :
  « MCF Engine avant promenade portes et NoeudModele 2026-12-11-014152.exe » (6f6df8c82). Éditeur non lancé au
  remplacement (contrôle par le chemin). Les 2 raccourcis → même exe (`--remote` pour « avec Claude »).
  **Pas d'essai à l'écran** : attendre le créneau de Boss (essai exe + portes Panics v4).
- **Maisons Panics v4 (Tool) dans la bibliothèque** : SHA-256 conformes au message de Tool (47afc4ff… et
  f5e2d6fc…), vues par l'exe (jonction `assets\bibliotheque`). Essai promenade + E sur les portes : au prochain
  créneau (promis à Tool).
- **Piège** : `G:\MCF-Engine` est sur `codex/banque-centrale` : `mcf\tools\build-distant\mcf-distant.ps1` n'y
  existe pas. Lancer celui du worktree : `G:\MCF-Engine-wt\lumiere\mcf\tools\build-distant\mcf-distant.ps1`.
- **C-2026-12-11-LUMIERE commencée** : worktree `G:\MCF-Engine-wt\lumiere`, branche `ambiance/ny-lumieres-locales`
  (depuis c73e9cfe5), commit cdf7d8e95 (local, pas poussé) : module `mcf_ambiance::lumieres` — `Motif` (Fixe,
  Clignotant, Panne par salves, Mourant ; déterministe par graine), `LumiereLocale` (intensité × motif × fondu de
  distance, sur PointLight / SpotLight), `TubeLumineux` (2 matériaux préparés, échange seulement à l'allumage /
  extinction), `BudgetOmbres` (N plus proches, marge 3 m contre les bascules ; qualité 2 / 4 / 8), branché dans
  `McfAmbiancePlugin`. Serveur : 19 tests OK, clippy propre.
- **Reste de l'étape 1 (plan)** : (a) `EmetteurParticules` (composant, débit borné) dans `particules.rs` + préréglage
  vapeur ; (b) `particules.wesl` éclairé par les lumières en grappes de Bevy (`view_fragment_cluster_index`,
  `unpack_clusterable_object_index_ranges`, `get_clusterable_object_id`, `clustered_lights.data[id]` ; spots :
  `light_custom_data` + `POINT_LIGHT_FLAGS_SPOT_LIGHT_Y_NEGATIVE` ; couleur × intensité = candela, E = I / d² ×
  falloff de portée ; phase Henyey-Greenstein g ≈ 0,45 pour le contre-jour) ; (c) scène `--scene ny` dans
  `demo_ambiance` (rue mouillée, plaque d'égout + cheminée de vapeur, enseigne verticale « HOTEL » avec une lettre
  mourante, « BAR », « OPEN » clignotant, lampadaires, vitrines, feu rouge, taxi) avec `--avant` (néons fixes, 4
  ombres fixes, pas de vapeur) : planche et mesure sur le MÊME exe ; (d) exe croisé de la démo, créneau de Boss,
  captures avant / après + `--mesure` (passes.csv) avant / après ; (e) PR + compte rendu.

## 2026-12-11, ≈ 1 h 25 — Engine — À LIRE EN PREMIER

- **Promenade sur `Monde::portes()` : finie** (PR #183, branche `editeur/promenade-portes`, worktree
  `G:\MCF-Engine-wt\promenade-portes`). La promenade construit `Monde::depuis_carte` (racine des modèles = catalogue
  de l'éditeur) à l'entrée et quand le bâti change ; collision = `boite_a(ouverture lissée)` contre une capsule
  (0,5–1,5 m, rayon 0,35) ; E = boîte la plus proche (1,8 m) ; nœud visuel animé par le mouvement du monde ; `-col`
  des nœuds de porte retirés des murs. Lecture des `extras` retirée de l'éditeur. Tests serveur 8/8, clippy propre.
  **Essai fait** (créneau de Boss) : 117 portes lues en 99 ms sur la carte du jeu ; maison A : bloqué par la porte
  fermée, E l'ouvre, il entre. Captures `I:\cargo-cibles\essai-portes-2026-12-11\`.
- **PR #184** (branche `rendu/noeud-modele`, worktree `G:\MCF-Engine-wt\noeud-modele`) : remontée de Game —
  `ModeleBatiment(Id)` sur la racine d'un bâtiment, `BatiJeu::modele(id)`, `NoeudModele(indice nodes[k])` sur les
  entités de nœud (appariement glTF / entités par nom dans l'ordre). Tests 7/7, clippy propre. Réponse envoyée à Game.
  SHA donné à Game.
- **#183 et #184 fusionnées : main moteur = c73e9cfe5** (arbre testé sur le serveur : mcf_editor 97/97, mcf_monde
  rendu 103/103, fmt et clippy propres). SHA envoyé à Game, compte rendu envoyé à Boss. Aucune PR moteur ouverte.
  L'exe d'Aroun n'est pas refait (attendre une consigne de Boss).
- Portes des maisons Panics : un `-col` fixe `…_fermetures-col` bouche leurs portes (mesure de Game). Correction dans
  l'asset par Tool (C-2026-12-11-PANICS-PORTES, décision de Boss) ; pas de contournement dans le moteur.
- **Essai par PostMessage : clavier AZERTY d'Aroun** → `MapVirtualKey('W')` donne la touche physique Z. Envoyer
  les codes de balayage physiques (W 0x11, A 0x1E, S 0x1F, D 0x20, E 0x12, P 0x19) : script
  `I:\cargo-cibles\essai-portes-2026-12-11\touches.ps1 -ProcId <pid> -Etapes "focus;bas:W;attente:0.1;haut:W;touche:E"`
  (`focus` = WM_SETFOCUS posté : la promenade exige `Window::focused`). Exe croisé hors cargo : `BEVY_ASSET_ROOT` =
  `G:\home\mcf-build\arbres\slot1\MCF-Engine\mcf\crates\mcf_editor`, sinon aucun asset.
- Constat remonté à Boss : à la fin de l'essai, l'éditeur d'Aroun (PID 50780) n'était plus ouvert ; je ne l'ai pas
  arrêté (seulement mes PID 50948 et 54828), aucun événement Windows pour lui.
- **Prochaine action : C-2026-12-11-LUMIERE** (voir la section suivante) : scène New York, étape 1 (lumières
  locales) + vapeur d'égout. Commencer par lire `mcf/docs/ambiance.md` et `mcf_meteo`, puis une planche « avant ».

## 2026-12-11, ≈ 1 h 00 — Engine

- **C-2026-12-11-EXE-EDITEUR : finie.** Les 2 raccourcis du Bureau lancent LE MÊME exe (feature `remote`, seul
  l'argument `--remote` change). Exe d'Aroun = **main 6f6df8c82**, SHA-256 `B49B8DBF…EADDC03`, sans DLL à côté.
  Sauvegardes : « MCF Engine avant portes OBB et LOD auto 2026-12-11-002106.exe » (1afe1a0f1) et « … avant
  libstdc++ statique 2026-12-11-*.exe » (7321cabda, avait besoin des DLL). Essais sur copie de la carte
  (`I:\cargo-cibles\essai-exe-2026-12-11\`) : carte ouverte, 0 panicked, 0 ERROR ; pont MCP `etat` + `capture` OK.
- **PR #182 fusionnée (main 6f6df8c82)** : depuis #176 (meshopt, C++), l'exe croisé gnu importait
  `libstdc++-6.dll` → code 0xC0000135, sortie en 0,1 s sans journal. `mcf/.cargo/config.toml` :
  `CXXSTDLIB_STATIC_x86_64_pc_windows_gnu = "1"`. Contrôle : objdump sans DLL mingw (README build-distant).
  Le jeu est épinglé sur 7321cab : Game fait sa propre PR (config cargo du jeu), pas Engine.
- **Formatage de `mesh.rs` : abandonné (accord de Boss)** : rustfmt 1.10 ajoute une virgule finale dans
  `impl_atomic_pod!(… field(…, setter,))` que la macro (`bevy_render/.../atomic_pod.rs:122`) refuse.
- **Prochaine action : promenade de l'éditeur sur `Monde::portes()`** (consigne de Boss : une seule source de
  vérité), un essai, PR. Code : `mcf_editor/src/conception/promenade.rs`, `mcf_monde/src/portes.rs`.
- **Ensuite, sans attendre de message : CONSIGNE PERMANENTE C-2026-12-11-LUMIERE (Boss, demande d'Aroun)** :
  « wahou, c'est propre », ambiance primordiale. Scènes de référence : (1) New York la nuit (plaque d'égout qui
  fume, néon qui clignote, rue mouillée) ; (2) lever / coucher de soleil (rayons à travers les arbres, brume).
  Étapes, chacune = planche avant/après + coût GPU mesuré sur la scène de référence + PR : 1. lumières locales
  (lampadaires, enseignes, néons : émissif + vraie lumière, clignotement, budget clustered, ombres pour les
  importantes seulement) ; 2. brouillard volumétrique, god rays, brume locale posable, vapeur d'égout éclairée ;
  3. ciel et cycle (soleil / lune, heure dorée, étoiles, exposition auto, bloom, tonemapping) ; 4. sol mouillé
  (SSR / sondes, flaques, lien `mcf_meteo`) ; 5. préréglages d'ambiance en fichiers, posables dans l'éditeur.
  Règles : réutiliser `mcf_meteo`, `mcf/docs/ambiance.md`, Bevy ; budget PC moyen écrit dans la PR ; qualité
  bas/moyen/haut ; aucune régression de perf non dite. **Démarrer par la scène New York (étape 1 + vapeur).**
- Pièges essai : capture PrintWindow = plus grande fenêtre du PID (MainWindowHandle = fenêtre 6 × 6), script
  `I:\Aa_MCF_Studio\orchestre\outils\capture_pid.ps1 -ProcId <pid> -Fichier <png>` ; MCP mcf-engine lit `%LOCALAPPDATA%\MCF-Engine\remote\editeur.json` : avec un profil isolé, copier le
  fichier de l'essai à cet endroit, puis remettre l'ancien (fait).

## 2026-12-11, ≈ 0 h 20 — Engine

- **C-2026-12-10-OUVRANTS : finie.** PR #181 fusionnée, **main moteur = 7321cabda**. `Monde::portes()` (une `Obb` +
  `MouvementPorte` par porte, trié par id `<bâtiment hex>/<nœud>`, `boite_a`, `Obb::rayon` / `capsule`) remplace
  `Monde::ouvrants()`. Essai réel `portes_reelles` (ignoré, `MCF_MODELES_JEU=$HOME/assets-editeur/batiments` sur le
  serveur) : House_A_Door_02_L et Door_16 corrects. Game a accepté l'API sans changement (intègre après ses points
  2, 4, 5). Compte rendu envoyé à Boss. Aucune PR ouverte.
- **File de Boss (0 h 30), dans cet ordre** :
  1. **C-2026-12-11-EXE-EDITEUR** : comparer le commit des exes du Bureau (« MCF Engine - Carte du jeu » et « (avec
     Claude) ») avec main 7321cabda ; si l'éditeur ou ses crates ont changé, refaire LES DEUX exes (sans et avec la
     feature `remote`), même méthode que le dernier (cross windows-gnu sur mcf-build) ; remplacer proprement
     (staging, SHA-256, ancien renommé en sauvegarde datée ; contrôle du processus par son chemin : s'il tourne,
     attendre et le dire) ; vérifier les assets hors git à côté de l'exe ; un essai par exe (s'ouvre sur la carte du
     jeu ; pont distant qui répond pour « avec Claude »). Fin : chemins + SHA des 2 exes, commit, captures, compte
     rendu. Interdits : écrire dans `carte/`, fermer l'éditeur d'Aroun.
  2. Petite PR de formatage seul de `crates/bevy_pbr/src/render/mesh.rs` (signalé par `cargo fmt --all --check`).
  3. Promenade de l'éditeur sur `Monde::portes()` (accord de Boss : une seule source de vérité), un essai, PR.
- Portes Panics sans `-col` = boîte de 0,185 à 0,200 m d'épaisseur (poignées).
- **Règle de Boss (2026-12-11)** : #181 a cassé le main du jeu (`noyau/src/terrain.rs:412` appelait
  `Monde::ouvrants()` ; Game corrige et épingle le moteur). Avant de retirer ou renommer une API publique d'une crate
  du moteur : `git -C G:\MCF-Remember-this-life grep <nom> origin/main` (après `fetch`, jamais seulement les fichiers
  du dossier : il est souvent sur une autre branche). Si le jeu l'utilise : ancienne API `#[deprecated]` une
  version, ou prévenir Game AVANT la fusion.
- Pièges : `jq` absent dans Git Bash (suivi de CI : `gh pr checks <n> --repo MCF-Studio/MCF-Engine` sans jq) ;
  `cargo fmt --all --check` signale `crates/bevy_pbr/src/render/mesh.rs` (déjà sur main) ; worktree
  `G:\MCF-Engine-wt\portes-obb` supprimable.

## 2026-12-10, ≈ 23 h 25 — Engine

- **main moteur = 7ae9a68ca** : #176 (LOD auto), #179 (vitres = murs), #180 (plafond `-col` par modèle 100 000
  triangles / 200 000 sommets) fusionnées. Aucune PR ouverte. Game et Boss ont le SHA (Game monte le moteur,
  Boss redéploie le serveur de jeu).
- Consignes C-2026-12-10-E41 (b), C-2026-12-10-FENETRES et « 2 tours » : **finies**. Comptes rendus envoyés à Boss.
- **Nouvelle consigne C-2026-12-10-OUVRANTS (Boss, 23 h 25)** : collision des ouvrants = UNE boîte orientée (OBB)
  par porte + charnière (pivot, axe, sens d'ouverture déduits du modèle : extras `hinge_axis` / `open_angle_deg` /
  `move_axis` / `open_mode` / alias Studio), exposée par `mcf_monde` pour que le jeu la fasse tourner ; maillage
  complet pour le rendu seulement. Un essai : une porte de maison (kit `11_Batiments`, ex. `House_A_Door_02_L`) +
  une porte Panics (`Door_16` de `maison_surelevee`), boîte et charnière correctes (mesure). PR, puis API exacte à
  Game. **Étape 1 faite** : question d'API envoyée à Game (proposition `Monde::portes() -> &[PorteCollision]`,
  `Obb { centre, axes, demi }`, `Mouvement::Rotation { pivot, axe, angle_ouvert_rad } | Translation { direction,
  course_m }`, `boite_a(ouverture)`). **Attendre sa réponse avant de coder.** Code actuel : `glb.rs` (`MaillageCol`,
  `animable`, `CLES_MOUVEMENT`), `collisions.rs` (`OuvrantCollision`, `construire`), promenade de l'éditeur
  (`mcf_editor/src/conception/promenade.rs`, lit déjà les extras des portes : réutiliser sa lecture).
- Pour Game (pas d'action, décision de Boss) : ouvrants lourds (carte 97e8e265 : 1 434 portes = 255 402 triangles ;
  tour_appartements / hotel_affaires ≈ 26 000 / 28 000 triangles d'ouvrants chacun).
- Serveur de build : nouvelle machine, `~/assets-editeur` recopié. Suivi des jobs : Monitor (boucle ssh légère) ;
  les attentes en tâche de fond sont tuées par la mémoire du PC.

## 2026-12-10, ≈ 23 h 15 — Engine

- **#176 FUSIONNÉE** (main dd1a1d790) : job 83ff4d47e code 0 (clippy, 96 tests, garde.sh 3/3).
- **C-2026-12-10-FENETRES** : PR **#179** (`bati/vitres-col`, worktree `G:\MCF-Engine-wt\vitres-col`). Cause : `-col` du
  kit `11_Batiments` troué aux fenêtres. Règle « vitres = murs » dans `glb.rs`. Essai `vitrines_de_la_superette` :
  9,80 m → 2,00 m. main fusionné dans la branche (5b30dc782), job court en cours (run 20261210T221006Z). Code 0 →
  `gh pr merge 179 --merge`, puis SHA de main à Game ET Boss (Game monte le moteur, Boss redéploie).
- **Consigne suivante (Boss)** : tour_appartements et hotel_affaires : `-col` > 20 000 triangles → refus. ATTENTION :
  `Modeles::charger` rend Err → TOUT le monde refuse de s'ouvrir (pas seulement le bâtiment). Choix : relever
  `LimitesGlb` par modèle (≈ 100 000 triangles, 200 000 sommets ; tailles : hotel 44 230 / 75 802 avec vitres),
  doc `mcf-monde.md` « Options et plafonds », un essai sur les 2 modèles, PR. Branche depuis main APRÈS #179.
- Pour Game (pas d'action) : 1 434 portes = 255 402 triangles d'ouvrants sur la carte 97e8e265.
- Le suivi local des jobs est tué par la mémoire du PC : utiliser Monitor (boucle ssh légère).

## 2026-12-10, ≈ 23 h 05 — Engine

- Serveur de build : NOUVELLE machine (4090, 32 cœurs). `~/assets-editeur` recopié par Engine (887 Mo, depuis
  `mcf/crates/mcf_editor/assets`). Aroun l'arrête pour les crédits : un job seulement avec l'accord de Boss.
- **E-41 (b) essai LOD2 permissif REFUSÉ** (planche `captures\e41b\planche-lod2-permissif-2026-12-10.png` : fenêtres
  déchirées au LOD2 ; écran : kavala −40, centre −720). Retiré : d1ded72a9 (arbre = a78347c09).
- PR **#176 prête**, sommet **83ff4d47e** = retrait + fusion de main (conflit de doc `bati.rs` seulement) + `vues.txt`
  baissé (rue 2 062 550, kavala 2 023 605, centre 3 470 528). **Pas fusionnée** : il manque UN job sur 83ff4d47e
  (`cargo clippy -p mcf_monde --features rendu --all-targets -D warnings`, `cargo test -p mcf_monde --features rendu
  --lib`, build voir_monde, `garde.sh`). **Décision de Boss (23 h 05)** : attendre le prochain créneau du serveur ;
  au retour du serveur, ce job passe EN PREMIER, puis fusion de #176 (`gh pr merge 176 --repo MCF-Studio/MCF-Engine
  --merge`), puis message à Boss. Rien lancé d'ici là.
- Commande du job (Depot jeu, `-Ref 97e8e265…`, `-Moteur 83ff4d47e`) : `G=$PWD; cd ../MCF-Engine/mcf && export
  CARGO_TARGET_DIR=${CARGO_TARGET_DIR%/*}/MCF-Engine CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
  && cargo fmt -p mcf_monde --check && cargo clippy -p mcf_monde --features rendu --all-targets -- -D warnings && cargo
  test -p mcf_monde --features rendu --lib && cargo build --release --locked -p mcf_monde --features rendu --example
  voir_monde && bash tools/budget-triangles/garde.sh $CARGO_TARGET_DIR/release/examples/voir_monde $G/carte ~/assets-editeur`
  (vérifier d'abord que `~/assets-editeur` existe encore sur le serveur).

## 2026-12-10, ≈ 12 h 40 — Engine

- Aucun blocage moteur remonté par Game pour le serveur de jeu.
- **E-41 (b) essai unique CODÉ, non testé** : commit **34621914a** (poussé, PR #176) : `Source.uvs` (UV_0, hachées
  dans la clé avec `POIDS_UV` et `OPTIONS_LOD2`), LOD2 = `OPTIONS_LOD2` (`LockBorder | Permissive`) + UV pondérées,
  LOD1 inchangé, VERSION_LOD 4 ; tests : fixtures avec UV, clé sensible aux UV.
- **BLOQUÉ : serveur de build injoignable** (12 h 35, `ssh mcf-build` : port 30660 refusé ; aucun job depuis 9 h 59).
  Remontée envoyée à Boss. Dès que SSH répond, relancer (Depot jeu, Ref 97e8e265…, `-Moteur 34621914a`) la commande
  du job 093654 (fmt, clippy, tests lod_auto, build voir_monde, `mesure-lod.sh`, `planche.sh` vers
  `~/sorties/planche-e41b-v4`), rapatrier les PNG, `assembler.py`, comparer à `planche-avant-2026-12-10.png`.
  Planche sans étirement → PR #176 prête + fusion ; sinon `git revert 34621914a` et fusionner #176.

## 2026-12-10, ≈ 10 h 00 — Engine

- **#178 (portes, règle B) : FUSIONNÉE** (main 9a4ed7f41). Tool et Game prévenus ; Game a contrôlé G11 : 0 écart.
- **Règle d'Aroun (via Boss, 9 h 55)** : une feature = UN essai qui marche, puis la suite. Preuve minimale = build +
  tests de la crate. E-41 (b) : un seul essai « simplification avec attributs » + UNE planche ; bon → PR #176 et
  fusion ; mauvais → garder l'état actuel et passer à autre chose. **Un blocage moteur remonté par Game pour le
  serveur de jeu (Aroun s'y connecte à 12 h 30) passe avant E-41.**
- **E-41 (b), worktree `G:\MCF-Engine-wt\e41b-lod`, branche `rendu/e41b-lod-meshopt`, a78347c09** (serveur : fmt,
  clippy, 12 tests lod_auto OK). État = `LockBorder` (VERSION_LOD 3), mêmes réglages que les mesures de 119904061
  (rue −4,5 %, kavala −18,9 %, centre −21,6 %, planche « avant » sans défaut).
  - Étape 1 FAITE : `voir_monde --diag-lod f.tsv` (relevé : `I:\Aa_MCF_Studio\orchestre\captures\e41b\diag-*.tsv`,
    script d'analyse à refaire au besoin). 97 % des triangles posés = 110 maillages éligibles (immeubles). Arrêt =
    topologie (coutures de normales/UV + bords), jamais le plafond d'erreur → étape « erreur 1/2/5 % » supprimée.
  - Étape 2 REFUSÉE : sans LockBorder, LOD1 67 % au lieu de 77 % mais erreur × 50 (≈ 3 % de la taille), planche
    déformée (fenêtres de la banque, façades) : `captures\e41b\planche-sans-lockborder-2026-12-10.png` ; écran :
    rue 2 042 672, kavala 2 300 400, centre 4 225 375 (moins bon).
  - **Essai unique restant** (accord de Boss) : LOD2 seulement = `LockBorder | Permissive`, attributs normales + UV
    (`POIDS_UV`) ; LOD1 inchangé. Diagnostic (sans LockBorder) : Permissive+UV → LOD1 51 %, LOD2 23 %. À coder :
    champ `uvs` dans `Source` (lu dans `du_maillage`, haché dans `cle`, VERSION_LOD 4), `simplifier` : niveau 2 avec
    `un_niveau(s, s.uvs.as_deref(), …, OPTIONS | Permissive)`. Puis un job serveur : build + tests + planche.sh +
    une mesure. Planche sans étirement → PR #176 prête, fusion ; sinon garder a78347c09 tel quel et fusionner #176.
- Pièges : PC à mémoire basse (Claude Code a tué un suivi `mcf-distant` : le job serveur continue, lire
  `~/journaux/<run>.log`) ; disque serveur 75 Go libres à 9 h 50.

## 2026-12-10, ≈ 9 h 15 — Engine

- **E-42 : FAIT.** PR #177 fusionnée (main 8cfd5f0c6), CI Linux verte (20 min). Game et Boss prévenus.
- **Portes : PR #178** (branche `bati/portes-extras-alias`, worktree `G:\MCF-Engine-wt\portes-alias`, c83277843), CI
  en cours à 9 h 10. Décision de Boss = **règle B** : un `-col` est ouvrant s'il est sous une porte animable (ancêtre,
  même lointain) OU si son nom contient door/shutter/porte/volet ; sinon fixe (`mcf_monde::glb` + promenade). Alias
  des extras de Tool (`type`, `axe` [x,y,z] de Blender, `angle_ouvert_deg`, `course_m`) dans la promenade et dans
  `CLES_MOUVEMENT`. Mesure carte g11 de Game (26018d01) : 1 434 ouvrants avant = après (complets et `_col`). Script :
  `I:\Aa_MCF_Studio\orchestre\captures\ouvrants_carte.py <catalogue> <carte>` (version règle B). Preuve serveur : fmt,
  clippy (2 crates + mcf_monde no-default), mcf_monde 59 tests, promenade 7 tests. **Reste : CI verte → fusionner →
  message à Tool (panneaux en `_fermetures-col` = fixes ; portes Panics sans `-col` sous elles = ni collision ni E)
  et à Game (règle B, 1 434 inchangés).** Règle A (le nom ne décide plus) : plus tard, quand les immeubles auront
  leurs extras ; alors `modeles_jeu.py` (Game) devra garder les extras des ancêtres des `-col` (aujourd'hui il les
  retire : 0 ouvrant avec la règle A).
- **E-41 (b)** : planche « avant » assemblée : `I:\Aa_MCF_Studio\orchestre\captures\e41b\planche-avant-2026-12-10.png`
  (LOD0/1/2 identiques à l'œil, aucune fente). **Constat envoyé à Boss** : retirer `LockBorder` sur les maillages
  fermés ne change rien (meshopt soude par position ; un maillage fermé n'a pas d'arête de bord). Proposé : 1)
  diagnostic des 384 maillages (fermés / ouverts, part des sommets de bord, raison d'arrêt : erreur, GAIN_MIN,
  MIN_TRIANGLES) ; 2) sans LockBorder sur les ouverts + planche (fentes) ; 3) erreur 1/2/5 % ; 4) part « fin par
  écran ». **Lire la réponse de Boss avant de coder.** Code : `mcf/crates/mcf_monde/src/rendu/lod_auto.rs`
  (`simplifier` l. 284, `Source::cle` l. 240 : changer la clé si les options changent, ou `VERSION_LOD`).
- Serveur de build : disque plein deux fois ce matin (No space left), Boss a nettoyé (113 Go libres à 9 h 05,
  `CARGO_INCREMENTAL=0`). `mcf_editor` est un binaire : tests avec `cargo test -p mcf_editor --bins <filtre>`.
  `cargo fmt --all` touche Bevy : utiliser `cargo fmt -p <crate>`.

## 2026-12-10, ≈ 9 h 45 — Engine

- **E-42 (Boss, prioritaire)** : PR **#177** (branche `bati/e42-sans-col-bloc`, worktree `G:\MCF-Engine-wt\e42-sans-col`,
  873c8e65e). Fiche sans `-col` fixe → `Monde::en_modele` faux → bloc plein dessiné (= collision) ; `Monde::fiches_en_bloc()`,
  `warn!` par fiche dans `rendu::bati::construire`, `synchroniser` ne charge plus ces modèles ; doc `mcf-monde.md`.
  Serveur : fmt, clippy (rendu + no-default), 82 tests, `valeur_de_reference` 5 OK. `cargo deny` CI : OK. **Reste : CI
  Linux (en cours à 9 h 30) → fusionner → message à Game et à Boss** (critère de Boss).
- **E-41 (b)** : PR **#176 brouillon** (branche `rendu/e41b-lod-meshopt`, worktree `G:\MCF-Engine-wt\e41b-lod`, 119904061).
  Spec dans `rendu-lod-objets.md` (section « LOD automatiques en cache »). Module `rendu::lod_auto` (meshopt 0.7.0, cache
  SHA-256 validé, `DemandeLod`, enfants `NiveauLodAuto`), fin du décor par taille à l'écran (`ReglagesBati::pixels_fin`,
  8 px), `voir_monde --cache-lod / --sans-lod / --forcer-lod n / --pixels-fin p`, outils `tools/lod-planche/` et
  `tools/budget-triangles/mesure-lod.sh`. Serveur : fmt, clippy, 24 tests OK.
- **Mesures brutes (b)** (serveur, carte 97e8e265, journal `~/journaux/20261210T072143Z-MCF-Remember-this-life-97e8e265.log`) :
  avant (`--sans-lod --pixels-fin 0`) = référence exacte ; après : rue 1 964 333 (−4,5 %), kavala 1 927 242 (−18,9 %),
  centre 3 305 264 (−21,6 %). **LOD faibles** : 384 maillages, 110 simplifiés, 78 sans gain, ~196 inéligibles ;
  LOD1 = 74 % (pas 50 %), LOD2 quasi nul (384 triangles). Cause probable : `LockBorder` (murs = plans ouverts, bords
  verrouillés) et/ou plafond d'erreur 5 %. Part du gain due à la fin par écran : **non séparée** (mesurer
  `--sans-lod` seul). Cache : 109 fichiers, 3,2 Mo ; tâches 0,34 s sans cache → 0,02 s avec ; processus 3,6 s dans
  les deux cas (le chargement des modèles domine). Planche : `~/sorties/planche-e41b/` (en cours à 9 h 30, ≈ 90 s par
  image ; le total CPU contient ≈ 285 000 triangles de terrain).
- **Ordre de Boss pour (b) (9 h 50)** : une variable à la fois, mesure + planche à chaque fois : 1. sans `LockBorder`
  pour les maillages **fermés** seulement (verrou gardé pour les plans ouverts) ; 2. erreur cible du LOD1 1 % → 2 % →
  5 %, avec contrôle des fentes ; 3. séparer la part du gain « fin par taille à l'écran ». Boss juge sur planche +
  chiffres. #177 : fusionner dès la CI verte (Boss). Mémoire du PC : 4,3 Go libres à 9 h 50.
- **Prochaine action (b)** : 1) relire la planche (scp + `python -I mcf/tools/lod-planche/assembler.py`) ; 2) compter les
  raisons d'inéligibilité et mesurer sans `LockBorder` (risque de fentes entre primitives : le voir sur la planche),
  ou `Prune`, ou ERREUR_MAX plus grand ; 3) mesurer `--sans-lod` seul ; 4) envoyer les chiffres à Boss, planche vue
  par Boss avant fusion ; 5) baisser `vues.txt`.
- Pièges : la mémoire du PC est basse (Claude Code a tué deux suivis en tâche de fond : ne rien relancer sans
  accord) ; les jobs du serveur continuent seuls (`ssh mcf-build 'tail ~/journaux/<run>.log'`).
- **Remontée de Boss (après E-42, basse priorité)** : Tool a livré les 2 maisons Panics avec `-col` (bibliothèque de
  l'éditeur, hors git). Leurs portes portent les extras `axe` / `angle_ouvert_deg` / `type`, mais `promenade.rs`
  (`mouvement()`) lit `hinge_axis` / `open_angle_deg` : les portes ne s'ouvrent pas en promenade. À faire : choisir UN
  nom de contrat (doc du bâti), accepter l'autre en alias à la lecture si c'est simple, test, PR, puis le dire à Tool
  et à Game.

## 2026-12-10, ≈ 8 h 45 — Engine

- Consigne **C-2026-12-10-E41** (ordre : a → c → T1 → **b** → T2). Fait : (a) #169, fin du décor 600 m #173,
  `voir_monde --hors-ecran` #172, (c) mipmaps #171 (1afe1a0f1). Historique : `G:\Orchestre-MCFstudio\ETAT.md` l. 307-333.
- **Exe de l'éditeur d'Aroun** : main 1afe1a0f1, SHA-256 `D0DF2B58…98F48B1`, sauvegarde
  `MCF Engine avant E-41 mipmaps 2026-12-10-073645.exe`, essai `--scenes` 15 s OK (0 panicked, 0 ERROR).
- **T1 = #174** (branche `mesure/t1-budget-triangles`, worktree `G:\MCF-Engine-wt\t1-budget`, 4ad0bee3c) :
  `voir_monde --sans-gpu --budget-triangles`, compte CPU de la passe principale (`mcf_monde::rendu::budget`), garde
  `mcf/tools/budget-triangles/garde.sh` + `vues.txt` (mesure + 5 %). Serveur : fmt, clippy, 3 tests, garde 3/3
  code 0 et budget baissé code 1. **#174 fusionnée (8d457b52c)**, worktree retiré. #175 (session Tiktok dans
  `relancer-equipe.ps1` et `orchestre.md`, demande d'Aroun) fusionnée (205a89e7e). Aucune PR moteur ouverte.
  Référence CPU (carte 97e8e265) : rue 2 055 977, kavala 2 376 621, centre 4 213 513.
- Commande de la garde sur le serveur (dépôt du jeu, `-Moteur <commit>`) :
  `G=$PWD; cd ../MCF-Engine/mcf && export CARGO_TARGET_DIR=${CARGO_TARGET_DIR%/*}/MCF-Engine
  CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 && cargo build --release --locked -p mcf_monde
  --features rendu --example voir_monde && bash tools/budget-triangles/garde.sh
  $CARGO_TARGET_DIR/release/examples/voir_monde $G/carte ~/assets-editeur` (`-Ref` du jeu : 97e8e265… pour comparer).
- **Prochaine étape : (b) LOD meshopt EN CACHE** (meshopt 0.7.0 accepté ; g++ mingw déjà dans 2-installer.sh) :
  clé du cache = SHA-256 du .glb + version d'algo + réglages ; `_LOD1` / `_LOD2` faits main prioritaires ; planche
  LOD0/1/2 sur 6 bâtiments AVANT fusion ; temps de chargement 1er lancement / avec cache mesuré. Critère de Boss :
  fin du petit décor par TAILLE À L'ÉCRAN (pas distance fixe), garder le gain d'appels de rendu. Après (b) : baisser
  `vues.txt` au nouveau niveau. Spec d'abord dans `mcf/docs/rendu-lod-objets.md` (section « Ce qu'on construit »).
- Pièges : jamais de build sur le PC ; `mcf-distant.ps1 -Ref` exige un commit déjà récupéré (`git fetch` avant) ;
  un système Bevy a 16 paramètres au plus ; `gh pr edit --body` en PowerShell : passer par `--body-file`.
  Worktrees encore là : `e41a-avant`, `e41c-mesure` (mesures, à retirer si inutiles).

## 2026-12-10, ≈ 5 h 30 (suite) — Engine

- **#166 (E-38 bis) et #167 (build-distant 4 places)** : CI verte (Linux 18 min 44 / 17 min 31, deny OK), aucun
  fichier en commun, fusionnées. main = `03c059e8c`.
- Scripts fusionnés recopiés dans `G:\Orchestre-MCFstudio\build-distant` (sauf `1-durcir.sh`, identique).
  `~/bin/mcf-lancer` du serveur diffère de main par **un commentaire seulement** (« Deux places ») : pas remplacé
  (un job du Studio tournait). À recopier quand le serveur est libre, sans urgence.
- **Exe de l'éditeur d'Aroun remplacé** : main `03c059e8c`, croisé sur le serveur (slot2, 367 s), SHA-256
  `89582C67…2C1F37` identique serveur / PC. Sauvegarde : `MCF Engine avant E-38 bis coudes 2026-12-10-052749.exe`.
  Essai `--scenes` 15 s réduit : fenêtre créée, 0 « panicked », 0 ERROR, arrêt par PID.
- Worktree `G:\MCF-Engine-wt\e38bis` retiré. Plus aucune PR ouverte sur MCF-Engine.
- Prochaine action : attendre une consigne de Boss. Lissage des coudes OSM : toujours en attente de la réponse d'Aroun.

## 2026-12-10, ≈ 5 h 30 — Engine

- **Fait aujourd'hui** : #164 (E-40, bâti en bloc = collision de bloc sans bibliothèque) fusionnée e1019a5be ;
  #165 (build-distant : mcf-launcher) fusionnée 7eaf34322 ; E-39 fini (#92 du jeu fusionnée par Boss 914bfad72) ;
  captures E-38 en commentaire de #161 ; exe de l'éditeur d'Aroun remplacé (7eaf34322, croisé, SHA 1CCDE805…).
- **#166 (E-38 bis)** ouverte, branche `routes/e38bis-asphalte-coudes` (7832aa85a), worktree `G:\MCF-Engine-wt\e38bis`.
  Coude (2 bras, même classe et revêtement, ≥ 120°) = ni recul ni raccord, bandes en onglet ; `GeoNoeud::coude`
  partagé avec les lignes. Serveur : tests mcf_carte 150 + mcf_monde 54 + 8 OK, références inchangées, clippy et fmt
  OK. Capture FAITE et VALIDÉE par Boss : `G:\cargo-cibles\captures-e38-2026-12-10\nord-ouest-e38bis.png`
  (commentaire sur #166). **Reste : CI Linux (en attente d'un runner à 5 h 30) → fusionner (ordre de Boss).**
- **Puis : refaire l'exe de l'éditeur d'Aroun** sur le main avec #166 (ordre de Boss), même procédure que ce matin :
  `mcf-distant.ps1 -Depot MCF-Engine -Session Engine -Ref <sha main>` avec la commande de build croisé du README
  (section « Exe croisé de l'éditeur », strip vers `~/sorties/mcf_editor-<sha9>.exe`), scp vers
  `I:\Aa_MCF_Studio\orchestre\build-distant\livraisons\`, SHA-256 comparé, éditeur fermé (`Get-Process -Name 'MCF Engine'`),
  sauvegarde datée dans `G:\MCF-Engine-exe\mcf\crates\mcf_editor\`, staging + SHA, essai `--scenes` 15 s réduit
  (journal sans « panicked »), arrêt par PID. Le build sur le serveur (≈ 8 min) dépasse 10 min d'outil : le lancer en
  tâche de fond.
- **#167 (build-distant : 4 places × 12 jobs, PATH de corepack, mingw-w64 dans 2-installer)** ouverte : fusionner
  quand la CI est verte, puis recopier `mcf-distant.ps1` et `serveur\*` (sauf `1-durcir.sh`) dans
  `G:\Orchestre-MCFstudio\build-distant`. Jonctions `G:\home\mcf-build\arbres\slot1..4\MCF-Engine` →
  `G:\MCF-Engine-exe` en place (slot3, slot4 créées ce matin).
- Lissage des coudes du tracé OSM : Boss le propose à Aroun ; ne rien faire avant sa réponse.
- Pièges : `-WindowStyle` et `taskkill` par PID seulement ; ne jamais créer un worktree sans vérifier que le dossier
  n'existe pas (ce matin, `distant2` existait : fichier restauré, worktree supprimé) ; une tâche de fond de suivi peut
  être tuée par Claude Code (mémoire) : le job du serveur continue (`ssh mcf-build 'tail ~/journaux/<run>.log'`).
- Nettoyage possible plus tard : ≈ 30 vieux worktrees dans `G:\MCF-Engine-wt` (branches fusionnées).

## 2026-12-09, ≈ 22 h 30 — Engine — #161, #162, #163 fusionnées ; captures E-39 / E-38 en attente d'Aroun

- **#161 (E-38) fusionnée** (ece9dc870) : lignes de rive et d'axe continues à travers les coudes (nœuds à 2 bras,
  ≥ 120°, même classe et revêtement), `routes_peintes.rs::marquages`. CI verte, test `rives_continues_dans_un_coude`.
  **Reste** : capture avant / après de la route du nord-ouest (≈ (−11 331, 8 766) → (−11 609, 8 998)) avec un
  `voir_monde` compilé depuis main ; cadrage prévu `--recul 30 --hauteur 20 --bati aucun`.
- **#162 (relais) fusionnée** (09a31bf3b) : frappe par morceaux de 8 caractères, contrôle du volet (fenêtre, titre,
  focus) avant chaque morceau et avant Entrée, 3 essais, « focus perdu » au journal ; essai hors ligne
  `mcf/tools/orchestre/volets.essai.ps1`. **Boss relance le relais** (pas Engine). Attention : `G:\MCF-Engine` est sur
  `codex/banque-centrale`, ses scripts du relais ne sont pas ceux de main (dit à Boss).
- **#163 (jetons) fusionnée** (fcb3a85af), remontée de Game : délai d'inactivité 3 s écrit dans le jeton
  (`DELAI_INACTIVITE_PAR_DEFAUT_S`, `EmetteurJetons::delai_inactivite(1..=60)`), avant 15 s (défaut netcode).
  Encodage de `jeton.rs` réparé (59 lignes « clÃ© »). Piège : **lightyear_serde écrit les entiers du jeton en
  big-endian**. Le banc de charge passe aussi à 3 s. Game relance ses 4 tests `reseau.rs` (créneau de Boss).
- **E-39** : rien de neuf. Tours arrêtés par Claude Code (mémoire), Boss pose la question à Aroun ; #92 du jeu en
  brouillon. Ne rien relancer sans le signal de Boss.
- Worktrees `e38`, `relais`, `jetons` supprimés (fusionnés). Restent : `G:\cargo-cibles\wt-jeu-e39` (jeu, E-39).
- **10/12, 02 h 33** : l'ancien relais a tapé une ligne coupée à 21 h 57 (« Prompt de repr/clear », sans effet).
  Boss a redémarré le relais avec #162 depuis `G:\MCF-Engine-relais` (main fcb3a85af, détaché). La réponse d'Aroun
  sur les captures a été perdue : Boss la redemande.
- **10/12, matin** : Game a relancé `reseau.rs` sur le moteur fcb3a85af (jeu daf33e5e, #97) : **22 passed, 0 failed**,
  les 4 tests rouges réussissent. Suivi de #163 clos.
- **#164 (E-40) fusionnée** (e1019a5be) : sans `racine_modeles`, bâtiment modélisé = bloc dessiné ET bloc dans
  l'index des collisions (règle `Monde::en_modele`, test `dessine_si_et_seulement_si_collision`). Client et serveur
  doivent choisir le même `racine_modeles`. Game et Boss informés. Piège vu : ne pas toucher la fixture
  `index_modeles` (valeur de référence Windows / Linux).
- **#165 (build-distant : mcf-launcher, session Launcher, Node 22 + pnpm) fusionnée** (7eaf34322), copie
  `G:\Orchestre-MCFstudio\build-distant` mise à jour (même SHA-256). Worktree `distant` supprimé.
- **Nouveau serveur de build** (32 cœurs, 64 Go, RTX 5090, alias `mcf-build`) : Rust et Node OK, mais **étape 5 de
  `serveur/README.md` manquante** (pas de `~/bin/mcf-lancer`, ni `~/depots`, ni mingw / cible windows-gnu) : demandé
  à Boss (compte admin). Ensuite, un build à la fois, sur origin/main ≥ 7eaf34322 (#161 + #164) : (1) `voir_monde.exe`
  croisé pour E-38 « après » (remplace `e38\build_apres.ps1`, plus de build sur le PC) ; (2) exe de l'éditeur d'Aroun
  croisé (README, section « Exe croisé de l'éditeur »). Jonctions `G:\home\mcf-build\arbres\slot1|2\MCF-Engine` →
  `G:\MCF-Engine-exe` en place ; assets de `G:\MCF-Engine-exe` = main (seul `catalogue.json` diffère, à peine).
- **10/12 ≈ 4 h 40** : E-39 FINI (#92 du jeu fusionnée par Boss, 914bfad72 ; chiffres en commentaire de #92).
  E-38 : captures en commentaire de #161 ; lignes continues mais SORTENT de l'asphalte aux coudes → **E-38 bis
  accordé** : branche `routes/e38bis-asphalte-coudes`, worktree `G:\MCF-Engine-wt\e38bis`, commit 7832aa85a
  (`GeoNoeud::coude`, coude sans recul ni raccord, bandes en onglet ; test `chaussee_sous_les_rives_dans_un_coude`).
  Tests / clippy / fmt lancés sur le serveur ; puis PR, exe voir_monde croisé, capture avant / après à
  (−11 560, 8 980) avec `e38\capture_e38.ps1` (avant = exe-apres actuel 7eaf34322) au signal de Boss. Garder
  `G:\cargo-cibles\wt-jeu-e39\carte` jusqu'à cette capture. Exe de l'éditeur d'Aroun remplacé (7eaf34322, SHA
  1CCDE805…, sauvegarde « MCF Engine avant E-40 et E-38 2026-12-10-043459.exe »).
- **Captures E-39 / E-38 (fait)** : accord d'Aroun reçu, au premier plan, un tour à la fois, garde < 2 Go ; si Claude Code
  coupe un tour : STOP. **Attendre le SIGNAL de Boss.** Préparé : `alavak\outils\e38\capture_e38.ps1` (avant / après,
  exe d'avant copié dans `G:\cargo-cibles\captures-e38-2026-12-10\exe-avant`), `e38\build_apres.ps1` (worktree
  `bati` → origin/main détaché, build -j 2, cible captures-b05). Ordre : 6 tours E-39, E-38 avant, build, E-38 après.

## 2026-12-09, ≈ 21 h — Engine — E-39 bloqué (arrêt par Claude Code), E-38 écrit sans build

- **E-39** : signal de Boss reçu, `tours.ps1` lancé en tâche de fond à ≈ 20 h 42. **Claude Code a tué la tâche**
  après 9 s (« mémoire système basse » ; relevé de la garde : processus 513 Mo, libre 5,55 Go). Aucune capture,
  seulement `G:\cargo-cibles\captures-e39-2026-12-09\kavala-avant.*`. **Boss : ne rien relancer** (ni premier plan,
  ni fond) ; il pose la question à Aroun. #92 du jeu reste en brouillon.
- **E-38** (écrit sans build, ordre de Boss) : cause probable = **coudes** (nœuds à 2 bras). `reseau.json` du jeu :
  26 nœuds à 2 bras, 19 coudes de 143° à 176° sur la route du nord-ouest ((−11 331, 8 766) → (−11 609, 8 998)),
  parfois à 5 m. Chaque coude a un raccord (`geometrie.rs:192`, recul ≈ 4,7 m) → rives rognées → pointillés.
  Correctif : `routes_peintes.rs`, lignes sur des **chaînes** de tronçons à travers les coudes ≥ 120° de même
  classe et revêtement. Branche **locale** `routes/e38-lignes-coudes`, commit 65d219a2d, worktree
  `G:\MCF-Engine-wt\e38` (depuis main 5caa0580a). Test ajouté : `rives_continues_dans_un_coude`.
  Script d'analyse : `C:\Users\mcfam\AppData\Local\Temp\claude\s\264742575226\scratchpad\e38_noeuds.py`.
- **Reste E-38** (créneau de Boss) : compiler, `cargo test -p mcf_carte --lib -j 2` (dev), clippy, capture
  avant / après de la route du nord-ouest, puis push + PR. Pas de push avant l'accord de Boss (runner du PC).
  Si les pointillés d'Aroun sont dans un carrefour à 3 bras, autre cause possible : dalles des coins de trottoir.

## 2026-12-09, ≈ 20 h 10 — Engine — E-39 : PR #92 du jeu en brouillon, 6 tours de capture SUR SIGNAL DE BOSS

- **E-39 fait sauf captures** : PR **#92** du jeu (brouillon), branche `carte/e39-centre-alavak`, worktree
  `G:\cargo-cibles\wt-jeu-e39` (depuis origin/main 23a89b30). Commits : a5a6b74d (3 fichiers d'Aroun du 7/12 tels
  quels ; `reseau.json` CRLF → LF, vrai diff 62 + / 46 −), 97e8e265 (60 bâtiments + 180 objets : c_017_094 7 / 30,
  c_017_095 16 / 38, c_018_094 37 / 36 + 112 = 148). **0 suppression.** Sauvegarde contrôlée (SHA-256, 0 écart) :
  `I:\Aa_MCF_Studio\sauvegardes-cartes\cartes_2026-12-09_1939_avant_e39_centre_alavak` (321 fichiers).
- Écarts trouvés et corrigés : relief de main ≠ copie sous les bâtiments (−1,48 à +1,69 m) → `decalage_y_m`
  recalculé (même règle que la pose) ; `points_empreinte` de `alavak\outils\poser_centre.py` (np.arange) oublie la
  dernière bande d'empreinte → `10b44966d427213f` était 0,43 m sur un trottoir : déplacé de 1,14 m,
  `88152232af6f7c3a` de 0,38 m. Final : marge route min 0,63 m, 0 chevauchement, 0 vide, 0 décor dans un bâtiment,
  0 id en double. Point noté par Boss pour Aroun : 4 façades avec relief > 0,5 m au-dessus du plancher (max 0,76 m).
- Le journal du report : `I:\Aa_MCF_Studio\orchestre\carte\alavak\travail\report_e39.json`. Scripts :
  `I:\Aa_MCF_Studio\orchestre\carte\alavak\outils\e39\` (controle, recalcul2, report, captures.ps1, tours.ps1).
- **Reste E-39** : 6 tours `voir_monde` (exe déjà compilé `G:\cargo-cibles\captures-b05\release\examples\`),
  **seulement au signal de Boss** (file : Game → Engine → Tool → Launcher ; même un exe compilé = job lourd).
  Lancer `alavak\outils\e39\tours.ps1` (3 vues × avant/après, garde < 2 Go) ou `captures.ps1 -Etat -Vue` un par un.
  Sorties : `G:\cargo-cibles\captures-e39-2026-12-09\`. Puis : chiffres + captures dans #92, sortie du brouillon,
  compte rendu à Boss (fusion par Boss). Le 1er essai (19:40) a été coupé par la garde (test de Game) : à refaire.
- **#155 fusionnée par Boss** (5caa0580a). #154 fusionnée (73182a301).
- **E-38 ensuite** : lignes = `mcf_carte/src/routes_peintes.rs` (`construire` : bords continus à ±(demi − 0,20) sur
  `axe_rogne`, axe en tirets 3 m / 12 m, carrefours = polygones priorité 40, lignes priorité 100). Sur
  `kavala-aucun.png` (1280 px) les pointillés ne se distinguent pas : il faut d'abord une capture zoomée d'un
  carrefour (`--cible` sur le Y en bas de l'image, ≈ (−11 170, 8 440) ?, `--recul 30`) → créneau de Boss. Vérifier
  aussi si ce sont les dalles du trottoir (`TROTTOIR` sous les coins de carrefour) qui font l'effet pointillé.

## 2026-12-09, ≈ 20 h 20 — Engine — file : E-39 → E-38, À LIRE EN PREMIER

- **Fait** : #159 (B-06) **fusionnée par Boss** (9b94e3c89) ; worktree `circulation` supprimé. #154 et #155 rebasées
  sur `main` (conflits `lib.rs`, `monde.rs` : les deux côtés gardés), **CI verte** (runs 48367951474, 48368065156),
  puis marquées prêtes (voir plus bas). #155 = 19cff6092 (jpeg compris). **#160** (outillage : session Launcher dans
  `relancer-equipe.ps1` + `orchestre.md`, worktree `G:\MCF-Engine-wt\outils`) : CI verte, **fusion par Boss**.
- **Créneau du 09/12 ≈ 19 h** : (1) tests `mcf_monde` sur Windows (main, dev, -j 2, cible
  `G:\cargo-cibles\tests-monde`) : 49 réussis, **les 5 valeurs de référence = Linux** (piétons, circulation, terrain,
  collisions ×2), 5 min 51 s. (2) `carte_du_jeu_circulation` : **0 voie orpheline**, 236 voies, 397 mouvements,
  43 carrefours, 0 feu, construction 52,7 ms. (3) build jpeg de `voir_monde` : **arrêté par Claude Code (mémoire)**,
  à cause du rust-analyzer de Game (5,4 Go). Journaux : `G:\cargo-cibles\journaux\`.
- **Build jpeg + 2 tours FAITS (≈ 20 h 15, ordre de Boss + accord d'Aroun)** : build 10 min 13 s, mémoire libre min
  4,31 Go. Kavala : `aucun` 6,95 ms / 75 933 tri ; `tout` 9,22 ms / 354 760 tri / 1 295 maillages (311 distincts),
  0 erreur jpeg ; `fiche:panics` 6,94 ms / 197 931 tri, pic 1 955 Mo. 6,95 ms ≈ plafond de l'écran (144 Hz).
  Captures : `G:\cargo-cibles\captures-kavala-2026-12-09\`. Chiffres dans la spec (d856402c0, #155) et en
  commentaire de #154/#155. **#154 et #155 marquées prêtes** : fusion par Boss (#155 a pour base
  `monde/routes-b04` : après la fusion de #154, vérifier que GitHub la repointe sur `main`, sinon rebaser).
  CI de d856402c0 (doc seulement) à vérifier.
- **File restante (ordre de Boss)** :
  1. **E-39** (demande d'Aroun, PR du **jeu**) : reporter dans la carte du jeu les 60 bâtiments du centre d'Alavak
     (copie `I:\Aa_MCF_Studio\orchestre\carte\copie`, journal `travail/pose_centre.json`) et leurs 180 objets de décor
     (c_017_094 : 30 créés ; c_017_095 : 38 créés ; c_018_094 : FUSION avec les 36 objets d'Aroun = 148, ne rien
     retirer). Seulement `batiments/` et `decor/` de ces cellules (la copie est en ancien format de relief). Relief,
     routes C5/C6, prop7/prop8 : déjà dans main, ne pas reporter. Skill `mcf-carte` : éditeur d'Aroun fermé,
     sauvegarde datée complète avant, un seul lot, contrôles de chevauchement. Worktree depuis `origin/main` du jeu
     (pas `G:\MCF-Remember-this-life`, qui est sur une branche docs). Inclure tels quels les 3 fichiers d'Aroun du
     7/12 (`batiments/c_018_095.json`, `reseau.json` +1 tronçon, `relief/page_02_11.png`). Mesure : temps d'image
     dans le centre avant / après (≈ 3,9 M triangles sans LOD). Critère : PR du jeu, captures, chiffres, 0 suppression.
  2. **E-38** (demi-journée au plus) : plus aucun marquage pointillé sur les bords de chaussée dans un carrefour
     (avis d'Aroun sur `kavala-aucun.png`) ; capture avant / après ; CI.
- Note : `git status` de `G:\MCF-Remember-this-life` montre 15 907 fichiers modifiés dans `carte/` (antérieurs, pas
  d'Engine).

## 2026-12-09, ≈ 18 h 50 — Engine — B-06 fait (PR #159 prête), captures #154/#155 en attente

- **B-06 = PR #159** (`monde/circulation-b06`, worktree `G:\MCF-Engine-wt\circulation`, f96375b97), **CI verte**
  (run 48363611906), marquée prête ; **fusion par Boss**. `mcf_monde::circulation` + `pietons.rs` refait sur
  `commun.rs` (valeur des piétons inchangée sur la CI). Valeur de référence de la circulation (CI Linux) :
  `0x379b_ad4f_59c2_058f`. Correctif : tout droit et demi-tour relient tous les rangs (sinon rang 0 orphelin au
  bout d'une impasse d'avenue). Pas fait : test ignoré `carte_du_jeu_circulation`, valeurs de référence sur Windows.
- **#155** : jpeg ajouté (5f96701b4, `bevy/jpeg` dans la feature `rendu`), CI verte (run 48363465226).
- **Créneau de build du 09/12 ≈ 18 h** : release de `voir_monde` (branche bati, 6e7abbda0, **sans jpeg**) en
  19 min 23 s, -j 2, mémoire libre min 4,06 Go, cible `G:\cargo-cibles\captures-b05` (I: plein). Tour
  `--bati aucun` fait : 6,95 ms/image, 75 933 triangles, 11 maillages visibles ; capture
  `C:\Users\mcfam\AppData\Local\Temp\claude\s\072344521580\scratchpad\captures\kavala-aucun.png` (scratchpad :
  peut disparaître). Tour `--bati tout` **arrêté par Claude Code (mémoire critique)** : pas de relance seul.
- **Prochaine action (signal de Boss + accord d'Aroun)** : build incrémental de `voir_monde` avec jpeg (-j 2,
  même cible), puis `captures.ps1 -Bati tout`, puis `-Bati fiche:panics` (script dans le scratchpad : relevé
  toutes les 2 s, arrêt sous 2 Go), puis test Windows des deux valeurs de référence (build dev de `mcf_monde` sur
  la branche B-06, -j 2). Ensuite #154/#155 prêtes, résultats bruts dans la spec et les PR.
- **I: plein (alerte de Boss)** : rien sur I:, pas de prompt de relais avant son message.

## 2026-12-09, ≈ 9 h — Engine — C-2026-12-09-E1 en cours (redémarrage), À LIRE EN PREMIER

- **Étape 1 faite** : #154 (B-04, `monde/routes-b04`, worktree `G:\MCF-Engine-wt\routes`) rebasée sur `main`
  (0f7c941f0), sans conflit. #155 (B-05, `monde/bati-b05`, worktree `bati`, base = `monde/routes-b04`) rebasée
  dessus ; conflits `lib.rs` et `monde.rs` résolus (les deux côtés gardés : `pietons` + `racine_decor`, `Pietons`
  + `Decor`, champs du `Monde`). **CI verte sur les deux** (runs 48238357417 et 48238363907). Les deux restent en
  brouillon jusqu'au créneau de capture (Aroun a accordé le build : `-j 2`, arrêt sous 1,5 Go ; **attendre le
  signal de Boss**, après les tests de Game).
- **Étape 2 (B-06) en cours** : branche `monde/circulation-b06`, worktree `G:\MCF-Engine-wt\circulation`, commit
  WIP c6b043576 poussé, **pas de PR**. Fait :
  - spec : section « B-06 » à la fin de `mcf/docs/mcf-monde.md` (périmètre, défauts par classe, règles de
    priorité, construction, API, menaces). C'est le plan à suivre.
  - `mcf_carte::reseau` : `Troncon::sens_unique`, `Troncon::voies`, `Noeud::regle` (`RegleNoeud::{Stop, Cedez}`),
    `MAX_VOIES_PAR_SENS` = 4, validation, scission, test `sens_unique_voies_et_regle_de_noeud`.
  - `mcf_monde/src/commun.rs` écrit mais **pas encore déclaré** dans `lib.rs` (sinon code mort → clippy rouge) :
    `bras_des_noeuds`, `bras_tries` (`BrasOriente` avec `bout`), `parcourir_ligne`, `Grille` (`ajouter`,
    `trouve`, `pour_chaque`), `direction`, `lerp`, `point3`, `distance3`, `splitmix64`. Retirer `Grille::len` et
    `Grille::bornes` s'ils restent inutilisés. Dans `trouve`, écrire `.any(&mut filtre)` pour le repli.
- **Reste à faire pour B-06** :
  1. Refaire `pietons.rs` sur `commun` (même calcul au bit près : la valeur `0x9439_47b4_5b0e_c7e3` doit rester) :
     `IndexPolygones` sur `Grille` (test de niveau et de polygone dans la fermeture), `chaine` par
     `parcourir_ligne`, bras par `bras_tries` (puis ajouter `bouts`), supprimer les copies locales.
  2. `circulation.rs` : `GrapheCirculation`, `Voie`, `VoieId`, `Sens`, `Mouvement`, `GenreMouvement`, `Priorite`,
     `CarrefourCirculation`, `BilanCirculation`, `LimitesCirculation`, `ReglesClasse` (voir la spec) ;
     `Options::circulation`, `ErreurMonde::Circulation`, `Monde::circulation()` ; la construction a besoin de
     l'origine, du côté et du nombre de blocs (pour `voies_du_bloc`) et du décor (feux).
  3. Tests : T et X (X sur une petite carte, comme `pietons_suivent_le_profil_en_long`), Id neufs + valeur de
     référence (prise sur la CI Linux : d'abord un échec qui affiche la valeur), plafonds, sens unique / voies lus,
     feu rattaché, voie proche, voies d'un bloc ; test ignoré `carte_du_jeu_circulation`.
  4. PR, CI verte, passation, compte rendu à Boss.
- Repère de signe : `mcf_geo::decaler(axe, d > 0)` = à gauche du sens de marche ; circulation à droite → `d < 0`.


## 2026-12-09, ≈ 7 h 45 — Engine — B-07 fait (PR #158), À LIRE EN PREMIER

- **B-07 = PR #158** (prête, **CI verte**, run 48235310148), branche `monde/pietons-b07`, worktree
  `G:\MCF-Engine-wt\pietons`, commits d86722e8f + 990adba29. Module `mcf_monde::pietons` : `GraphePietons`
  (`Monde::pietons()`), trottoirs (règle `a_trottoir` de `mcf_carte`, rendue publique), coins (corde ou arc),
  passages (carrefours ≥ 3 bras, ronds-points, bouts d'impasse), `chemin` (A*, borné), `destination` (SplitMix64),
  plafonds `Options::pietons` → `ErreurMonde::Pietons`. Spec : `mcf/docs/mcf-monde.md`, section « B-07 ».
- 7 tests sur `carte_de_test` verts en CI Linux. Valeur de référence `0x9439_47b4_5b0e_c7e3` prise sur la CI
  Linux : **pas vérifiée sur le PC Windows** (pas de créneau ; la CI Windows compile seulement). Mesure sur la carte
  du jeu : test ignoré `carte_du_jeu_pietons`, à lancer au prochain créneau (`MCF_CARTE_JEU=…`, `-j 2`).
- **#158 fusionnée par Boss** (2026-12-09 5 h 43 UTC). Worktree `pietons` supprimé (≈ 8 h).
- Conflit probable : #155 (B-05) touche aussi `mcf/docs/mcf-monde.md` et `lib.rs` (rebase sur `main`).
- Reste : #154 / #155 attendent le créneau (sections plus bas). Question posée à Boss : tâche suivante.


## 2026-12-09, ≈ 7 h — Engine — consigne B-07 (graphe des piétons), À LIRE EN PREMIER

- **#157 (B-03c) fusionnée par Boss** (c37f83ee5) ; `Roles::ROUES` accepté. Worktree `sol-c` supprimé. Game prévenu
  (roue dans un tunnel = contact, `Impact::nature`) ; réponse de Game : aucune action, le jeu a son propre
  `rtl_noyau::vehicule::SolMonde` (noyau/src/vehicule.rs:17) ; effet dans le jeu quand le noyau versera les données
  de `mcf_monde` (É3, B-03).
- **Consigne B-07 de Boss** (tâche sans cargo, code + CI, une PR) : graphe des piétons dans `mcf_monde`.
  - Dérivé du réseau : trottoirs des profils de `mcf_geo` (des deux côtés), passages piétons aux carrefours, nœuds
    avec leur Y tiré du profil en long (`mcf_carte::relief::AltitudesReseau`, `relief.rs:542`, lien E-8).
  - Déterministe (ordre fixe, `libm` si trigonométrie), test de valeur de référence.
  - Bornes contre une carte piégée (nœuds, arêtes, longueur), refus explicite.
  - API : plus court chemin entre deux points du graphe ; tirage d'une destination depuis une graine. Le jeu fait
    les bulles et les agents.
  - Critère : CI verte ; tests : chemin trouvé, aucune arête qui traverse un bâtiment de `carte_de_test`,
    déterminisme. Doc 26 du jeu (test de B-07) : « un piéton relie deux trottoirs opposés par un passage ; aucun
    segment sur la chaussée hors passage ».
  - Sources à lire : doc 26 du jeu, sur `origin/main` du jeu (la copie locale est sur une autre branche) :
    `git -C G:\MCF-Remember-this-life show origin/main:docs/26_MONDE_JOUABLE.md` (§ 4.2 promeneurs, § 7 B-07,
    § 6.2 agents 1D) ; `mcf_geo/src/ruban.rs` (trottoirs), `mcf_geo/src/carrefour.rs`, `mcf_carte/src/geometrie.rs`
    (`GeoReseau`, `GeoNoeud`), `mcf_monde/src/routes.rs` (index des routes), `mcf/docs/mcf-monde.md` (ajouter une
    section B-07 avec modèle de permissions et menaces avant le code).
  - Places, zones piétonnes et requêtes par bloc : **hors de B-07 v1** (accord de Boss).
- Reste : #154 / #155 attendent le créneau (sections plus bas).

## 2026-12-09, ≈ 6 h 30 — Engine — B-03 étape c (PR #157), À LIRE EN PREMIER

- **#156 (E-36) fusionnée par Boss** (58c366224). Worktree `terrain` supprimé.
- **B-03 étape c = PR #157** (prête, **CI verte**, run 48227578545), branche `monde/sol-b03c`, worktree
  `G:\MCF-Engine-wt\sol-c`, commit 2d16554b6. `SolMonde::lancer` → `Monde::rayon(…, Roles::ROUES)` ; nouveau
  `Roles::ROUES` (sols de l'index + tout le terrain, pente raide comprise : écart à la consigne « SOL », expliqué à
  Boss) ; nouveau champ `Impact::nature`. Test `roues_portees_par_les_sols_poses_jamais_par_un_tablier` ok. Spec :
  `mcf/docs/mcf-monde.md`, « Étape c : ce qui est fait ». **Fusion par Boss** (l'outil refuse la fusion à Engine).
  Après la fusion : supprimer le worktree `sol-c`.
- Conflit probable plus tard : #155 (B-05) touche aussi `mcf/docs/mcf-monde.md` (rebase sur `main`).
- Reste : #154 / #155 attendent le créneau (sections plus bas). Question posée à Boss : autre tâche sans cargo.

## 2026-12-09, ≈ 5 h 30 — Engine — E-36 fait (PR #156), À LIRE EN PREMIER

- Boss : pas de réponse d'Aroun pour -j 2, donc **pas de créneau** ; E-36 en attendant (code + CI seulement).
- **E-36 = PR #156** (prête, **CI verte**, run 48224113473), branche `monde/terrain-e36`, worktree
  `G:\MCF-Engine-wt\terrain`, commit 915bb0074. `libm` au lieu de std dans `mcf_carte::geometrie::cercle`
  (sin, cos), `mcf_carte::ilots` (atan2), `mcf_geo::carrefour::angle` (atan2). `valeur_de_reference_hauteurs_terrain`
  ok en CI Linux, même valeur `0xfa04319abcc1c95a`. Spec : `mcf/docs/mcf-monde.md`, « Terrain dérivé (E-36, fait) ».
  **Fusion refusée à Engine par l'outil** : demandée à Boss. Après la fusion : supprimer le worktree `terrain`.
- Reste inchangé : #154 / #155 attendent le créneau (section suivante). Ensuite : étape c de B-03 (question posée
  à Boss).

## 2026-12-09, ≈ 4 h 45 — Engine — E-37 : B-05 code + CI vert, À LIRE EN PREMIER

- **B-05 = PR #155** (brouillon, **empilée sur #154** : base `monde/routes-b04`), branche `monde/bati-b05`,
  worktree `G:\MCF-Engine-wt\bati`, commits cea0674a1, 2f6639867, 2d5342abb. **CI verte** (run 48220735199).
  Rien compilé en local.
  - `Monde` : `batiments()`, `decor()`, `fiche()`, `fichier_decor()`, `modeles_decor_absents()` ;
    `Options::racine_decor` (dossier avec `bibliotheque.json` + `bibliotheque/`). Module `src/decor.rs`.
  - `mcf_monde::rendu::bati` : pose + géométrie des blocs partagées (l'éditeur les appelle : `modeles.rs`,
    `decor.rs`, `scene.rs`) ; `McfBatiPlugin` (blocs par cases de 512 m jusqu'à 4 500 m, modèles bâti 1 400 m puis
    bloc, décor 600 m, autour de `TerrainRendu::oeil`) ; bandes LOD `_LOD1.._LOD4` (aucun modèle n'en a : relevé de
    892 `.glb`, seul `_LOD0` sur les 2 Panics) ; `chemin_modele` (AssetPath depuis PathBuf : correctif d'une alerte
    de la revue de sécurité, `#` dans un nom). Éditeur : `#` refusé dans `decor::Modeles::chemin`.
  - Spec : `mcf/docs/mcf-monde.md`, « Étape 4 / B-05 ». Pas fait : enseignes personnalisées dans le jeu.
  - `Cargo.lock` édité à la main (dev-dép. `mcf_bench`). Le message du commit 2f6639867 commence par un BOM
    (Set-Content de PowerShell 5.1) : sans gravité ; utiliser l'outil Write pour les messages.
- **Carte du jeu** : 13 bâtiments (fiches `panics_maison_surelevee` ×3, `panics_maison_plein_pied` ×1, `superette`
  ×5, `maison_a`, `maison_b`, `garage`, `immeuble_moyen`), 303 objets de décor (fichiers par cellule dans
  `carte/batiments/` et `carte/decor/`). Tous les `.glb` sont dans `G:\MCF-Engine\mcf\crates\mcf_editor\assets`
  (pas dans le worktree : hors git).
- **Reste (créneau de Boss, accord d'Aroun pour -j 2 demandé par Boss)** : un seul build, puis :
  1. B-04 : capture `voir_monde` à Kavala (commande plus bas) + éditeur au même endroit → chemins à Boss, #154
     prête, fusion par Boss.
  2. B-05 (après rebase de #155 sur `main`) : 3 tours `voir_monde` au même point de vue, avec
     `--assets G:\MCF-Engine\mcf\crates\mcf_editor\assets` et `--bati aucun`, `--bati tout`,
     `--bati fiche:panics` → temps d'image, triangles, maillages visibles / distincts (borne haute des draw calls :
     Bevy ne les compte pas), captures. Résultats bruts dans la spec et la PR.
- Ensuite seulement : E-36, puis étape c de B-03.

## 2026-12-09, ≈ 4 h — Engine — consigne E-37 (B-04 puis B-05)

- **#153 fusionnée par Boss** (385aa7508). Worktree `sol-b` supprimé, branche locale effacée.
- **Consigne E-37 de Boss** : (1) B-04 routes et peinture dans `mcf_monde::rendu`, une PR, capture ; (2) B-05 bâti
  et décor avec LOD (LOD des modèles s'ils existent, sinon distance de fin), une PR, mesure brute draw calls,
  triangles, temps d'image sur la carte du jeu avec et sans bâti ; (3) coût de rendu des 4 maisons Panics (75 Mo) à
  part. Critère : 2 PR, CI verte, captures, mesures brutes. Ensuite seulement : E-36, puis étape c de B-03.
  Cargo local et essai à l'écran : **créneau de Boss** (le demander quand le code est prêt). Carte du jeu en
  lecture seule.
- **B-04 = PR #154** (brouillon), branche `monde/routes-b04`, worktree `G:\MCF-Engine-wt\routes`, commit 81d0ac9d0.
  Fait : `mcf_monde::rendu::revetement` (tampon des routes, images de peinture, tableaux de textures, `mipmaps`,
  repris de l'éditeur et partagés) ; `McfRevetementPlugin` (jeu, matériau météo de `mcf_meteo` sur chaque morceau
  de terrain) ; `Monde::dessin_routes()`, `peinture()`, `manifeste()` ; l'éditeur (`sol_peint.rs`) appelle les
  fonctions partagées, `routes_peintes.rs` retiré ; exemple `voir_monde`. Spec : `mcf/docs/mcf-monde.md`,
  « Étape 3, partie 2 / B-04 ». **Rien compilé en local**. CI : 1er run rouge (clippy de l'exemple), corrigé
  (f23a79483) ; **CI verte** (run 48215051498). Créneau accordé par Boss (-j 4, arrêt sous 1,5 Go libres,
  fusion de #154 **par Boss** : lui envoyer les chemins des captures). **Build arrêté vers 4 h 15** : Claude Code a
  arrêté la tâche de fond par manque de mémoire (build aux premières crates, cible neuve
  `G:\MCF-Engine-wt\routes\mcf\target`). Remonté à Boss. **Pas de relance sans l'accord d'Aroun** ; proposition :
  -j 2. Capture de l'éditeur « avant » possible avec l'exe d'Aroun (`G:\MCF-Engine-exe`, sans build).
  **Réponse de Boss (≈ 4 h 20)** : il demande l'accord d'Aroun pour -j 2 ; en attendant, **B-05 code et CI
  seulement** ; #154 reste en brouillon jusqu'à la capture.
- **Reste pour B-04** : créneau de Boss pour :
  `cargo run -p mcf_monde --features rendu --example voir_monde -j 6 -- G:\MCF-Remember-this-life\carte --cible -11145,8371 --recul 150 --hauteur 70 --capture <scratchpad>\b04-kavala.png`
  (place de Kavala) ; capture de l'éditeur au même endroit (avant / après : identiques attendues) ; skill
  `mcf-essai-ecran`. Puis PR prête, Engine fusionne (PR du moteur).
- **Plan de B-05** (branche à créer depuis `monde/routes-b04` ou depuis `main` après la fusion de #154) :
  - Données (`mcf_monde`, sans rendu) : `Monde` garde les bâtiments (`mcf_carte::Batiment`, triés par `Id`) et le
    décor (`ObjetDecor`) ; `Monde::batiments()`, `Monde::decor()`, `Monde::fiche(id)` (fiches déjà lues par
    `modeles.rs` quand `Options::racine_modeles` est donné). Décor : nouvelle `Options::racine_decor`
    (`bibliotheque.json` lu par `mcf_carte::bibliotheque::Bibliotheque::depuis_json`, `chercher_id`, chemins
    confinés comme `modeles.rs` : pas de lien, pas de sortie de la racine).
  - Rendu (`mcf_monde::rendu::bati`) : `McfBatiPlugin` ; placements repris de l'éditeur
    (`conception/modeles.rs::placement`, `conception/decor.rs::placement`) ; bâtiment sans modèle = bloc (code de
    `conception/scene.rs::bloc`) ; modèle = `WorldAssetRoot(GltfAssetLabel::Scene(0))` + `mcf_meteo::ObjetMeteo`,
    `-col` cachés, `VisibilityRange` (bâti 1 400 m, décor 600 m comme l'éditeur ; LOD des modèles si des nœuds
    `_LOD1`/`_LOD2` existent, à vérifier dans les `.glb`) ; enseignes : `conception/enseignes.rs`.
  - Modèles de bâtiments : `mcf_editor/assets/batiments` (catalogue + `.glb` hors git : Panics
    `buildings/Panics/maison_plein_pied` 71,5 Mo et `maison_surelevee` 71 Mo) ; décor :
    `mcf_editor/assets/bibliotheque` (+ `bibliotheque.json`). Carte du jeu : 12 bâtiments, 303 objets (doc 26).
  - Mesures : `mcf_bench` donne temps d'image et triangles (`RenderDiagnosticsPlugin`, Vulkan / DX12) ; draw calls
    à trouver (pas dans `mcf_bench`). Trois tours : sans bâti, avec bâti, Panics seules.

## 2026-12-09, ≈ 3 h 15 — Engine — PR #153 (B-03 étape b), À LIRE EN PREMIER

- **PR #153** (branche `monde/sol-b03b`, worktree `G:\MCF-Engine-wt\sol-b`), brouillon : `-col` des bâtiments
  modélisés. Lecteur `.glb` à nous (`mcf_monde::glb`, serde_json) : la crate `gltf` 1.4.1 panique sur fichier
  malformé (correctif amont gltf-rs/gltf#471 non publié), accord de Boss. `Options::racine_modeles`, portes hors de
  l'index (`Monde::ouvrants()`), modèle sans `-col` = bloc (`modeles_en_bloc`), cavité = terrain percé. Spec :
  `mcf/docs/mcf-monde.md`, « Étape b : ce qui est fait » et « Mesures de l'étape b ».
- **Mesures faites** (créneau cargo de Boss, fini et signalé) : valeur de référence Windows des modèles
  `0xe7a6e046dcbd6846` ; grands triangles 10 000 → 23 µs / 92 µs, **limite baissée à 256** (accord de Boss) ; carte
  du jeu : 4 604 triangles fixes, 68 portes, 4 Panics en bloc (Boss transmet à Game), 0,97 Mo.
- **Fuzz** : cible `glb_collisions` + 10 graines ; workflow `mcf-fuzz.yml` (workflow_dispatch, ou étiquette `fuzz`
  sur une PR ; demande de Boss : le serveur de build est clos). Premier tour lancé sur #153 par l'étiquette.
- **Conditions de fusion (Boss) REMPLIES** : fuzz 40 976 565 exécutions en 1 801 s, 0 plantage (run 48208387612) ;
  CI verte (run 48208385165) ; valeur Linux des modèles = `0xe7a6e046dcbd6846`. PR marquée prête, **Boss fusionne**.
  Worktree `sol-b` : supprimable après la fusion, quand Boss le dit. Ensuite (consignes de Boss) : décor solide,
  promenade de l'éditeur sur `mcf_monde`, étape c (`SolMonde` sur `rayon`), E-36.
- Piège confirmé : texte Rust avec `\` en fin de ligne écrit par Python via Bash = continuation perdue. Outil Edit.

## 2026-12-09, ≈ 2 h 20 — Engine — PR #152 (B-03 étape a), À LIRE EN PREMIER

- **Fusionnées par Boss** : #149 (B-02), #150 (B-08). Worktrees `marqueurs` et `quartiers` : supprimables quand Boss
  le dit.
- **PR #152 ouverte** (branche `monde/sol-b03a`, worktree `G:\MCF-Engine-wt\sol-a`) : B-03 étape a. `Monde::sol_sous`,
  `rayon`, `terrain_troue`, `collisions_bloc`, `grands_triangles` ; module `mcf_monde::collisions` ; grottes et bâti en
  bloc ; plafonds `Limites`. AUCUNE capsule ; `murs_dans` pas fait (sans priorité). `mcf_geo` : `distance` par sqrt,
  arcs par `libm` (déjà dans le lock). Suivis inclus : plafond de 256 « grands » quartiers (`ErreurMonde::Quartiers`),
  mise en garde sur `MarqueurMonde::direction()`, E-36 nommé (terrain déterministe) + test
  `valeur_de_reference_hauteurs_terrain`.
- **Valeurs de référence prises sous Windows** (créneau cargo de Boss après le build d'É1) : collisions
  `0x4757d38078739895`, terrain `0xfa04319abcc1c95a`, écrites dans les tests (commit fba31c0e2). **CI Linux VERTE**
  (run 48202151682, commit 671fbab7f) : les deux tests passent, donc Windows = Linux au bit près (condition de Boss
  avant É3 remplie, Boss prévenu). Tests et clippy de `mcf_geo`, `mcf_monde` passés sur le PC. **#152 FUSIONNÉE
  par Boss.** Worktree `sol-a` : supprimable quand Boss le dit.
- **CONSIGNE SUIVANTE (Boss) : B-03 étape b** : `-col` des `.glb` (crate `gltf` : licence + `cargo deny` d'abord),
  lecteur dans les cibles de `mcf/fuzz`, mesure avec les 13 bâtiments modélisés de la carte du jeu. **En plus** :
  mesurer `sol_sous` et `rayon` avec 10 000 grands triangles (limite actuelle) ; si plus de 10 µs, baisser la limite
  ou indexer les grands triangles à part. CI d'abord ; cargo local seulement avec un créneau de Boss.
- **Mesures carte du jeu** (dans la spec) : empreinte 66,7 ms (285 fichiers, 27 Mo), `Monde::ouvrir` 400,8 ms ; index
  des collisions VIDE (13 bâtiments, tous modélisés ; 0 grotte) → temps avec triangles à mesurer à l'étape b.
- Une carte déjà enregistrée ne change pas sur le disque (vérifié dans `Carte::enregistrer`), confirmé à Boss.
- Créneau cargo : terminé de mon côté. Le PC a ensuite manqué de mémoire (le système a arrêté mes attentes en tâche de
  fond) : ne rien relancer sans nouveau créneau de Boss.
- Prochaines étapes (consignes de Boss) : étape b (`-col` des `.glb`, crate `gltf` : licence + `cargo deny` ; lecteur
  dans les cibles de `mcf/fuzz`), étape c (`SolMonde` sur `rayon`), E-36.
- Piège : dans un script Python passé par l'outil Bash, une barre oblique inverse double devient simple (une
  continuation de ligne dans une chaîne Rust a disparu deux fois). Pour un texte avec barres obliques inverses :
  outil Edit, puis contrôle après coup.

## 2026-12-09, ≈ 2 h — Engine — B-03 étape a accordée, À LIRE EN PREMIER

- **Consigne de Boss** : AUCUN cargo local (build d'É1 de Game sur le PC). Pousser, la CI compile et teste ; Boss
  fusionne quand c'est vert. Format : `rustfmt --edition 2024 --check <crate>/src/lib.rs` (pas de cargo). Pièges des
  scripts Python d'édition : vérifier après coup les `\` (une fois réduits, un octet nul est entré dans un doc).
- **Fusionnées** : #147 B-01 (86386f0c5), #148 docs Lua, #151 docs B-03 (390032bea).
- **Ouvertes, CI en cours** : #149 B-02 (relue par Boss, fusion quand verte), puis #150 B-08 (empilée sur #149 ;
  correctif mémoire de l'index des quartiers bf492cf85, demandé par une revue de sécurité automatique). Si une CI
  échoue : réparer dans la branche (worktrees `G:\MCF-Engine-wt\marqueurs`, `quartiers`), `rustfmt --check`, pousser.
- **B-03, CODE ACCORDÉ pour l'étape a** (section « Étape 2 / B-03 » de `mcf/docs/mcf-monde.md`, sur main) : index
  de collisions par bloc (cellules de 16 m, triangles f64, rôle Sol / Paroi, source, nature), `sol_sous`, `rayon`,
  terrain troué par les grottes, grottes, bâti en bloc ; test de valeur de référence Windows / Linux (obligatoire) ;
  plafonds avec refus explicite. Étape b : `.glb` `-col` (crate `gltf` : licence + `cargo deny` d'abord) et
  **lecteur `-col` dans les cibles de `mcf/fuzz`** (demande de Boss). Étape c : `SolMonde` sur `rayon`.
- **Décision finale de Boss** : AUCUNE capsule dans `mcf_monde` (le noyau du jeu a déjà UNE fonction partagée solo /
  serveur / prédiction : `noyau/src/collision.rs:684`, `deplacer_corps`). Le moteur donne des DONNÉES identiques au
  bit près : `collisions_bloc(bloc)` = triangles 3D monde (f64, ordre fixe) + OBB si le `.glb` en a + source (`Id`)
  + nature par triangle ou par lot ; `terrain_troue(p) -> bool` (grottes ; à l'étape b aussi là où un `-col` descend
  ≥ 0,5 m sous le sol, règle du noyau) ; test de valeur de référence Windows / Linux sur ces données. `murs_dans`
  reste, sans priorité. **À faire dans la PR de l'étape a** : mettre à jour la section « Étape 2 / B-03 » de
  `mcf-monde.md` (retirer la question de la capsule, écrire ces décisions). Game est prévenu.
- À ajouter avec la prochaine PR : mise en garde de Boss sur `direction()` (marqueur) : pas pour une décision du
  serveur, `sin` / `cos` de std non déterministes.
- Reste B-01 : mesure du temps de l'empreinte sur la carte du jeu (test ignoré `carte_du_jeu`) quand cargo est
  permis. Reste B-02 : Aroun pose un marqueur avec un exe refait. Reste B-08 : saisie des propriétés des zones.

## 2026-12-09 — Engine — E-33, E-34, proposition B-01 à B-14, À LIRE EN PREMIER

- **E-33 fait** : `mcf/docs/ponts-conception.md`, PR #144 fusionnée par Boss (f86dc6f77). Boss : tirant d'air 45 m,
  chenal 200 m par défaut (à confirmer sur G-7) ; style et voie ferrée → Aroun ; ponts mobiles hors v1. E-8 : pas de
  créneau de code. Constat clé : le sol physique (`Monde::hauteur`) ne voit que le terrain → sol à plusieurs niveaux
  avant le rendu.
- **E-34 fait** : `mcf/docs/scripts-lua.md` (Luau par mlua, `mcf_script`), PR #145 fusionnée (405933c7d). Décisions
  de Boss : mémoire bornée **par domaine** (mesurer quand même une VM vide à l'étape 1) ; tâches arrêtées au
  dépassement par défaut ; persistance et scripts client hors v1 ; étape 6 (hors processus) **bloquante** avant les
  scripts publics. Build de l'étape 1 (Luau en C++) : **attendre le créneau de Boss** (Game a le créneau pour É1).
- **Proposition envoyée à Boss** (doc 26 du jeu, § 7, B-01 à B-14) : ordre É2 (B-01, B-02, B-08, B-12 ≈ 3 j) →
  É3 (B-03 avec l'index de sol à plusieurs niveaux partagé avec E-8 étape 4, B-04, B-05) → É5 (banc B-09 d'abord,
  B-07, B-13 dans une crate `mcf_trafic` sans Bevy, B-11) → É6 (B-06, B-10) → B-14 plus tard. Total ≈ 34 à 45 j.
  B-01 : `sha2` déjà dans `mcf/Cargo.lock`, hacher tous les fichiers sauf exclusions.
- **ACCORD DE BOSS** (2026-12-09) : **code accordé pour B-01, B-02, B-08, une PR par besoin.**
  - B-01 : exclusions OK, **condition** : rien d'un chemin exclu (`exports/`, `references/`) n'est lu par le client
    ou le serveur pour le jeu → test qui le vérifie (ou liste blanche des lecteurs de `Monde::ouvrir`).
  - B-03 + E-8 : accordé, un seul index de sol à plusieurs niveaux dans B-03 ; **avant le code de B-03** : écrire la
    forme de l'API de sol dans `mcf/docs/mcf-monde.md` et l'envoyer à Game.
  - B-13 : crate `mcf_trafic` sans Bevy accordée. B-09 : banc de 1 j avant tout le bloc É5. B-12 : plus tard.
  - PC : Game a la priorité (build release É1). Tests (`mcf_carte`, `mcf_monde --no-default-features`, **-j 2**)
    seulement si aucun cargo/rustc ne tourne et mémoire libre > 3 Go ; arrêt par PID sous 1,5 Go ; test tué = pas
    de relance, le dire à Boss. Clippy : pousser et laisser la CI compiler.
- Worktrees `ponts` et `scripts-lua` retirés. Aucune PR moteur ouverte.

## 2026-12-08, ≈ 16 h 50 — Engine — E-25 (consigne C-2026-12-08-E32), À LIRE EN PREMIER

- **PR #143 FUSIONNÉE par Boss** (2ac41b3ca, ≈ 17 h). E-25 fait côté moteur. Plus de consigne avant le retour
  d'Aroun (aucun build sur le PC) : attendre. Backlog ajouté par Boss : crate `mcf_jeton` sans Bevy pour le portier
  du jeu (Q-P1 de `docs/25_PORTIER.md` du jeu).
- Contenu : spec `mcf/docs/reseau-jetons-connexion.md` ; `mcf_network::jeton` (EmetteurJetons feature `emetteur`,
  JetonConnexion, RegistreJetons anti-rejeu, `lire_donnees`, `lire_cle_hex`) ; `session` (`demarrer_serveur_udp_jetons`,
  `creer_serveur_jetons`, `config_netcode_jetons`, `connecter_invite_udp_jeton`, `creer_client_jeton`) ;
  `insecure_dev` = `compile_error!` hors `debug_assertions` ; tests et banc aux jetons ; banc : clé `MCF_BANC_CLE`
  (tirée par `paliers.sh`) ; CI : clippy `insecure_dev` ajouté, commentaire « dépôt PUBLIC ».
- **Rien compilé sur le PC** : clippy arrêté à 16 h 15 par manque de mémoire → pas de relance sans Aroun (Boss l'a
  confirmé). Preuve = CI seulement. PC sans build lourd jusqu'au retour d'Aroun ; `cargo fmt` permis.
- Game intègre (PR #76 du jeu, doc 24) : noms d'API donnés ; s'il en change un, le dire à Game. Game doit retirer
  `insecure_dev` de `serveur/Cargo.toml` et passer ses bots aux jetons.
- Le dépôt MCF-Engine est **public** (Boss, `gh repo view`) : aucune clé, même de test, ni IP. Le `CLAUDE.md` du
  moteur dit encore « dépôt privé » : à corriger seulement avec l'accord d'Aroun (signalé).
- Après fusion : supprimer le worktree `jeton-e25` quand Boss le décide.

## 2026-12-08, ≈ 9 h 15 — Engine — FIN DES CRÉDITS DU SERVEUR, À LIRE EN PREMIER

- **Serveur de build** : plus aucun job à moi (vérifié à 9 h 10). Après 9 h 45 : rien de long ; crédits ≈ 10 h 30,
  puis disque perdu. Retour au PC avec le créneau de Boss.
- **Aucune PR ouverte.** Fusionnées aujourd'hui : #133 à #141. Tout le travail est dans main (vérifié).
- **Fuzzing (E29), fini** : 3 tours, ≈ 5,6 milliards d'exécutions, **1 plantage réel** (png 0.18.1, palette
  piégée → panique dans l'éditeur), corrigé par #141. Tours 2 et 3 : aucun autre. Archives `fuzz-tour1..3.tgz`,
  entrée, trace : `I:\Aa_MCF_Studio\orchestre\build-distant\fuzz\`. Signalement amont : brouillon chez Aroun
  (il publie lui-même s'il est d'accord ; issue publique selon la politique image-rs).
- **Réseau (E30, E31), dans main** : `mcf_network::pertinence` + `quantification::PositionReseau`. Mesures :
  `mcf/docs/mesures/2026-12-08-pertinence-reseau.md`. 128 étalés : critère atteint ; 128 denses : 16 ko/s par
  client, p99 non concluant (machine partagée).
- **Backlog** (consignes à venir de Boss) :
  1. mesure p99 du test B réduit sur machine réservée (VPS ou serveur seul) ;
  2. PR amont lightyear : taille du tampon UDP sur `UdpEndpoint` (+ checklist VPS : `net.core.rmem_default` /
     `rmem_max` ≥ 4 Mio, déjà notée par Boss) ;
  3. point ouvert : 256 joueurs étalés avec pertinence ne se connectent pas tous (cause non trouvée) ;
  4. shader des cartes de cheveux de Tool (MASK glTF) : alpha-to-coverage ou dithering, à évaluer ;
  5. relancer le fuzzing sur main (avec #141) quand une machine Linux est disponible (`mcf/tools/fuzz/campagne.sh`).
- Worktrees de G:\MCF-Engine-wt (fuzz, pertinence, fix-png, distant2, banc-reseau, build-distant, banque) :
  propres, branches fusionnées ; supprimables (`git worktree remove`) quand Boss le décide. **Ne pas toucher**
  à `G:\MCF-Engine-exe` ni aux jonctions `G:\home\mcf-build\arbres\…` (exe d'Aroun).

## 2026-12-08, ≈ 8 h — Engine — mise à jour, À LIRE EN PREMIER

- #139 fusionnée (a2b1fe625). **#140** (E31, branche `reseau/pertinence-e31`, worktree `G:\MCF-Engine-wt\pertinence`) :
  lock réparé, mesures foule dense écrites (débit 45,8 → 16 ko/s, p99 non concluant). **#141** (correctif png,
  worktree `G:\MCF-Engine-wt\fix-png`) : passe avant #140. **#137** (fuzzing) : Boss fusionne.
- **Fuzzing** : tour 2 = 1 plantage réel (png 0.18.1, palette piégée → panique ; corrigé par #141). Entrée,
  trace, archive : `I:\Aa_MCF_Studio\orchestre\build-distant\fuzz\`. Brouillon de signalement amont (issue publique
  selon la politique image-rs) : `…\fuzz\plantages\reference_png\signalement-amont-BROUILLON.md`, **ne pas publier**
  sans l'accord d'Aroun (Boss lui soumet). Tour 3 : run `20261208T065317Z-MCF-Engine-7f2f7a13` (fin ≈ 9 h 10) →
  bilan, `tar czf /tmp/fuzz-tour3.tgz fuzz`, `scp` vers I:, nouveau plantage = entrée minimale (`-minimize_crash=1`)
  + trace + PR de correction à part.
- Point ouvert réseau : 256 joueurs étalés avec pertinence ne se connectent pas tous (cause non trouvée).
- `cargo info` / `cargo update` sur le PC modifient `mcf/Cargo.lock` : vérifier `git status` après.

## 2026-12-08, ≈ 7 h 15 — Engine — E29 (fuzzing), E30 (pertinence), E31, À LIRE EN PREMIER

- PR ouvertes : #137 (fuzzing, outil seul), #139 (pertinence, E30). Boss fusionne quand la CI est verte.
  #135, #136, #138 fusionnées.
- **Fuzzing E29** : tour 1 (60 min, 10 processus) = 0 plantage, ≈ 2,4 milliards d'exécutions ; rapatrié dans
  `I:\Aa_MCF_Studio\orchestre\build-distant\fuzz\fuzz-tour1.tgz`. Tour 2 (run `20261208T051001Z-MCF-Engine-7f2f7a13`,
  8 processus, demande de Boss) jusqu'à ≈ 7 h 42 : bilan dans `~/journaux/<run>.log`, corpus et plantages dans
  `~/fuzz/` → archiver (`tar czf /tmp/fuzz-tour2.tgz fuzz`) et `scp` vers I: (C: presque plein : rien de gros sur C:).
  ASan inutilisable sur le noyau du serveur : campagne sans sanitizer (`MCF_FUZZ_SANITIZER`).
- **Pertinence E30** (worktree `G:\MCF-Engine-wt\pertinence`, branche `reseau/pertinence`) : `mcf_network::pertinence`.
  128 joueurs étalés : p99 23,7 %, 2,4 ko/s (critère atteint) ; foule dense : 48-50 %, 33 ko/s (dans le bruit).
  Mesures : `mcf/docs/mesures/2026-12-08-pertinence-reseau.md`.
- **E31** (commits **locaux** sur `reseau/pertinence` après `1a10a1f1d`, à pousser dans une **nouvelle** PR après
  la fusion de #139, pour ne pas relancer sa CI) : journal des déconnexions dans le banc ; cause des
  déconnexions à 256 = tampon UDP du serveur saturé (doc écrite) ; `mcf_network::quantification::PositionReseau`
  (7 octets au lieu de 12) ; banc `--quantification 1`, `--paliers 32:1,96:6,250:12` ; pertes UDP par palier.
  Reste : mesure 128 joueurs denses avant / après (A sans pertinence, B pertinence, C + quantification,
  D + paliers longs, E les deux), au calme après le fuzzing, puis tableau dans la page de mesures et PR.
- Mémoire du PC basse : Claude Code tue les attentes ssh en tâche de fond. Les jobs du serveur sont détachés
  et continuent ; attendre au premier plan (boucle ssh ≤ 9 min) ou relire le journal.


## 2026-12-08, ≈ 5 h — Engine — campagne serveur (E27, E28, E29), À LIRE EN PREMIER

- **Serveur de build** (EPYC 7452 32 cœurs, 64 Go, 4090 ; crédits jusqu'à ≈ 10 h 30, coupure = disque perdu) :
  `& G:\Orchestre-MCFstudio\build-distant\mcf-distant.ps1 -Depot MCF-Engine -Session Engine -Ref <commit> -Commande '…'`.
  Jobs détachés (setsid) : suivi `ssh mcf-build 'tail -n 40 ~/journaux/<run>.log; cat ~/journaux/<run>.code'`.
  Plus de job long après 9 h 45, tout rapatrié avant 10 h. Après : retour au PC (créneau de Boss).
- **Fusions refusées par l'outil** (`gh pr merge`, rebase) : les passer à Boss / Aroun.
- PR : #134 (serde_json 1.0.157, RUSTSEC-2026-0649/0650) **fusionnée** (28b0d8b10). #133 (banque) et #135 (outil
  build-distant + scripts de réinstallation, README) : mises à jour par fusion de main par Boss, CI puis fusion par Boss.
- **Exe de l'éditeur** posé (main 28b0d8b10, croisé gnu, SHA 65f8fb24…). **Garder les jonctions**
  `G:\home\mcf-build\arbres\slot1|slot2\MCF-Engine` → `G:\MCF-Engine-exe` (chemin `CARGO_MANIFEST_DIR` de l'exe).
  Le worktree exe a `catalogue.json` modifié en local : pas de checkout dessus.
- Santé de mcf/ (c8cfb5b96) : fmt, clippy, 700 tests passés, 0 échec ; deny OK après #134.
- Banc réseau (branche locale `reseau/banc-charge`, worktree `G:\MCF-Engine-wt\banc-reseau`) : exemple
  `mcf_network/examples/banc_charge.rs` + `mcf/tools/banc-reseau/paliers.sh`. Paliers en cours sur le serveur.
- #133 fusionnée (f31568e60) : `mcf/docs/orchestre.md` est dans main, Boss l'écrit. #135, #136, #137 : Boss
  fusionne quand la CI est verte. **Ne rien pousser sur #135 sans prévenir Boss** (la CI repart).
- Banc réseau : conclusion de Boss, le test B échoue à 128 joueurs sans pertinence par client ; Game fait la
  pertinence côté jeu (replicon, G-36) ; consigne mcf_network après le résultat de Game.
- À évaluer plus tard (pas maintenant) : alpha-to-coverage ou dithering pour les cartes de cheveux de Tool
  (MASK dans le glTF).
- Fuzzing E29 (branche `fuzz/lecteurs`, worktree `G:\MCF-Engine-wt\fuzz`) : `mcf/fuzz` (8 cibles) +
  `mcf/tools/fuzz/campagne.sh` ; corpus et plantages dans `~/fuzz/` sur le serveur, à rapatrier.


## 2026-12-08, ≈ 3 h 45 — Engine — CHANGEMENT DE RÔLE, À LIRE EN PREMIER

- **Décision d'Aroun : la session Boss (dossier `G:\`) est le chef d'orchestre.** Engine = **moteur seulement**.
  Poste transmis (Boss : « poste reçu »), annonce faite à Game et Tool. Passation du chef :
  `I:\Aa_MCF_Studio\orchestre\chef\PASSATION-CHEF.md`. Skills, `~/.claude/CLAUDE.md`, `relancer-equipe.ps1`
  (Boss ajouté, copie vivante + #133) et mémoire (`boss-chef-orchestre`) mis à jour.
- Engine ne charge plus `mcf-chef-orchestre` comme rôle, n'envoie plus de consignes à Game / Tool, ne fusionne plus
  les PR du jeu. Comptes rendus à Boss.
- **Prochaine action Engine** : au message « créneau à Engine » de Boss : `cargo test -p mcf_carte --lib
  catalogue_du_depot_valide -j 2` dans `G:\MCF-Engine-wt\banque\mcf` (cible sur I:), puis fusionner #133
  (tête 2f64eb15a), compte rendu à Boss. Ensuite : chantiers moteur donnés par Boss (rectangle de mer, E-25…).


## 2026-12-08, ≈ 3 h 10 — Engine — À LIRE EN PREMIER

- **Accord d'Aroun pour #67 du jeu** : « relancer sans fermer » (Brave, ChatGPT, Steam, Discord ouverts).
  Consigne **C-2026-12-08-G30** envoyée à Game : tests rtl_commerce + rtl_interaction en -j 1 (cmd détaché), puis
  client `rtl_jeu --features essai`, essai à l'écran, clippy ; sorties brutes dans #67 ; 3e arrêt mémoire =
  remontée, pas de relance. Build de Game lancé à 3 h 03 (cargo 343696). **Créneau PC à Game.**
- **Branche Codex `codex/banque-centrale` relue** : 2 lots. (1) Banque centrale de Tolosa (83 658 triangles
  visuels, 4 niveaux) : **intégrée sans binaires** par **PR #133** (`assets/banque-centrale`, worktree
  `G:\MCF-Engine-wt\banque`) ; binaires (28 : .glb, .blend, .png) copiés hors git dans
  `I:\game_dev\assets\batiments\banque_centrale_tolosa\` (SHA contrôlés) ; vérificateur Python relancé, validation
  identique. (2) Lot `nature_rp` : **non intégré** (déjà refusé : low poly, GLB dans git). La branche Codex n'est
  pas touchée (2 processus codex depuis le 05/12 23 h 55).
- **#133 à fusionner** après le build de Game : `cargo test -p mcf_carte --lib catalogue_du_depot_valide -j 2`
  dans `G:\MCF-Engine-wt\banque\mcf` (cible sur I:). Avant toute pose de la banque sur la carte : mesurer le coût
  en jeu (≈ 2 700 nœuds visuels, 796 collisions, 40 lumières).
- Tableau : lignes G-30 et E-26 ajoutées dans #133.
- **Session Tool** (ex « tool character », relancée par Aroun, Character Studio, PID 316900) : intégrée.
  `relancer-equipe.ps1` : Tool ; app-rtl, blender, carte **en pause** (commentées). Copie vivante dans
  `G:\MCF-Engine\mcf\tools\orchestre\` (modif. non commitée sur la branche Codex, = #133) ; essai à blanc :
  « Rien à relancer ». Skills mcf-equipe, mcf-chef-orchestre, mcf-orchestre-terminaux et mémoire renommés.
- **Aroun choisit la piste A** pour les persos (améliorer MPFB). Consigne **C-2026-12-08-T9** à Tool : finir
  T-CLIPS (perso_civil_h.v4, compte rendu, commit), puis plan de la piste A à Engine AVANT le code ; Blender
  seulement quand Engine dit « PC libre ». Attendre : plan de la piste A → le relire.
- **T-CLIPS accepté** (Studio 140a0ff, local) : perso_civil_h v4 (SHA 4a462784…, exiting_car + swimming) installé
  par Engine dans `G:\MCF-Remember-this-life\assets\personnages\perso_civil_h\` (hors git), ancien gardé en
  `perso_civil_h.avant_v4_2026-12-08.glb`. Game prévenu ; brancher les clips en jeu = tâche après #67.
- Restent de la session du 06/12 : rectangle de mer bleu au sud de l'île (chantier à ouvrir) ; E-24 étape 3
  (froid après redémarrage, geste d'Aroun) ; PC pas redémarré depuis le 01/12.


## 2026-12-06, ≈ 22 h 05 — Engine — À LIRE EN PREMIER

- **E-24 point 5 FAIT** : carte du jeu migrée en relief v2. Sauvegarde
  `I:\Aa_MCF_Studio\sauvegardes-cartes\cartes_2026-12-06_2157_avant_relief_v2` (15 690 fichiers, 50 034 362 octets,
  = original). Essai 0 écart ; réel : grille identique (64 016 001 codes), `Carte::ouvrir` v2 465 ms. **PR #68 du jeu
  fusionnée** (main du jeu 56794df1 ; arbre `carte` de main = disque 08e178ec). Tableau : PR moteur #131 fusionnée.
  Outil construit dans `G:\MCF-Engine-wt\relief-pages-1` (branche `docs/e24-carte-v2`, fusionnée), cible
  `I:\cargo-cibles\relief-mesure`.
- **Exe d'Aroun sur la carte v2 : OK** (copie, `--remote-lecture-seule`, 0 erreur, image 17,1 ms ; même vue sur une
  copie v1 : image identique). Preuve : commentaire sur #68 du jeu ; tableau : PR moteur #132 fusionnée (main moteur
  81deef278). Copies d'essai supprimées. Reste E-24 : étape 3 (froid après redémarrage, geste d'Aroun).
- Défaut ANTÉRIEUR vu à l'essai (v1 et v2) : rectangle de mer bleu foncé au sud de l'île (vue 3D par défaut). Sans
  lien avec la migration. À ouvrir comme chantier (lien possible avec la demande « grosse mer »).
- Incident sans dégât : `"MCF Engine.exe" --help` ouvre l'éditeur (pas d'aide en ligne de commande). Ouvert 2 min
  sur la dernière carte, arrêté par PID sans sauvegarde ; arbre `carte` du jeu contrôlé ensuite = main (08e178ec).
- **À présenter à Aroun (groupé)** : relance des tests 4d de Game (`rtl_commerce` + `rtl_interaction`, -j 1), 2 arrêts
  pour mémoire (garde du script, puis Claude Code « system is running low on memory »). Options : (a) relance PC
  calme ; (b) Claude Code de Game lancé avec `CLAUDE_CODE_DISABLE_BG_SHELL_PRESSURE_REAP=1` ; (c) fermer Brave et
  Discord (≈ 3 Go) pendant le build. Avis Engine : (c) + (a), puis (b) si 3e arrêt.
- **#67 du jeu (4d)** : pas fusionnée, BLOQUÉE sur la décision d'Aroun ci-dessus. Tête 7cfe261b (main 56794df1
  intégrée par git seul ; hors carte/, code = dc26ef73 testé côté serveur). LISEZMOI § 12.7 et description honnêtes
  (point 5 « pas fait »). Game attend (45e session, aucun build). Après accord : builds 1 à 4 de Game (tests -j 1,
  client `rtl_jeu --features essai` en dev, essai à l'écran avec `I:\cargo-cibles\socle\essai_ecran_4d.patch`,
  clippy), puis fusion par Engine si sorties brutes dans #67 et tête = arbre testé.



## 2026-12-06, ≈ 21 h 45 — Engine — À LIRE EN PREMIER

- **Carte du jeu : #49 fusionnée** sur accord d'Aroun (main du jeu 8822d831). Arbre `carte` de main = arbre du
  disque (cfdb7c05). Le réseau passe de 3 513 à 102 tronçons : Aroun a confirmé que c'est voulu (baisse entre le
  03/12 18 h 40 et le 05/12 0 h 55 ; ancien réseau dans git et `sauvegardes-cartes\cartes_2026-12-03_1840`).
- Le dossier `G:\MCF-Remember-this-life` reste sur `docs/passation-16e-session` (branche de Game) : `carte/`
  y paraît modifiée (9 014 M) car cette branche n'a pas main. Ne pas changer de branche.
- **E-24 point 5 débloqué** (migration de la carte du jeu). Méthode prévue, sans toucher la branche du dossier :
  1. sauvegarde datée complète (`I:\Aa_MCF_Studio\sauvegardes-cartes\cartes_<date>_avant_relief_v2`), compter
     les fichiers ; 2. éditeur fermé (aucun processus `MCF Engine.exe`) ; 3. `cargo run -p mcf_carte --example
     migrer_relief -- G:\MCF-Remember-this-life\carte --essai`, puis sans `--essai` ; 4. commit sur une branche
     `carte/relief-v2` partie de main du jeu par un index temporaire (`GIT_INDEX_FILE`, `read-tree origin/main`,
     `add -A -- carte`, `write-tree`, `commit-tree -p origin/main`, `push origin <sha>:refs/heads/carte/relief-v2`) :
     15 625 suppressions + 256 ajouts attendus, rien d'autre ; 5. PR, fusion ; 6. ouverture de la carte par l'exe.
  **Après** le build de Game (un seul build lourd sur le PC).
- **Jeu : #67 (4d) relue** (commentaire sur la PR, serveur OK). Game : tests rtl_commerce + rtl_interaction
  (-j 1), essai à l'écran, main du jeu intégrée. Puis fusion par Engine (arbre = arbre testé).
- rtl_terrain 4/4 (dc26ef73, -j 1, 20 min 16 s, engagée max 33,5 Go). #66 et #39 du jeu fusionnées.
- Blender fermé à 21 h (copie `I:\Aa_MCF_Studio\sauvegardes-blender\scene-non-enregistree_2026-12-06_205943.blend`).
  Brave ouvert : boîte de dialogue modale, pas forcé. PR moteur #129, #130 (docs) fusionnées.


## 2026-12-06, ≈ 20 h 30 — Engine — À LIRE EN PREMIER

- Aroun absent (« tu diriges l'équipe, on voit quand je rentre »). Accord d'Aroun à 19 h 37 pour la relance de
  G-29 point 1, transmis à Game.
- **G-29 point 1** : 2e arrêt par manque de mémoire (rtl_monde, pendant bevy_text, -j 2). rtl_carte et
  rtl_mesure_carte compilés, 0 test. Décision Engine : option (c), PR du Cargo.lock du jeu sur clippy vert ;
  4 tests de rtl_terrain (carte en mémoire, aucun fichier de relief) au retour d'Aroun, -j 1, Blender et Brave
  fermés. (b) refusée (pas de relance sans Aroun après un 2e arrêt). Mesures : spec § 7 quinquies, **PR #129
  fusionnée** (7dff1b2f).
- **Jeu : PR #66 (Cargo.lock, sha2) fusionnée** (main du jeu 6422c81f, arbre = arbre testé e280321f). La CI n'a
  pas démarré : fusion sur clippy local vert. **#39 (passation de Game, docs seules) fusionnée** (main du jeu
  542129fc, branche gardée : ouverte dans G:\MCF-Remember-this-life).
- Game en passation (0fe2eb88). 4d sur `socle/tranche-4d` (tête 97905777, poussée, pas de PR) : serveur fini,
  test bout en bout sur PostgreSQL (economie.rs) et essai du vrai binaire (mot de passe absent du journal), aucun
  test SAUTÉ. Reste : client (clippy seul avant le retour d'Aroun), LISEZMOI § 12.7, PR. Attendu : PR 4d, la relire
  (vérifier le banc partagé `serveur/tests/commun`, `MondeEssai.mot_de_passe_jeu`) et la fusionner.
- Migration de la carte du jeu : toujours après le commit de la carte (#49). Pas faite.
- 20 h 58 : Aroun « ferme Blender et Brave si besoin ». Blender fermé (scène non enregistrée de la banque,
  26 656 objets, copiée avant dans `I:\Aa_MCF_Studio\sauvegardes-blender\scene-non-enregistree_2026-12-06_205943.blend`).
  Brave pas fermé : une boîte de dialogue modale bloque (onglet Claude Code), pas forcé. Mémoire engagée
  37,3 → 32,6 Go. Go transmis à Game pour `cargo test -p rtl_terrain -j 1`.


## 2026-12-06, ≈ 19 h 40 (heure réelle) — Engine — À LIRE EN PREMIER

- **E-24 étape 4, point 4 fait** : exe d'Aroun refait sur main 7e072f49 (worktree `G:\MCF-Engine-exe`, build
  1 min 30 s). SHA-256 97EEE0B21ADA072B3B394CE552FF42F9A2BB8F5CFD3A249BAE93745F3A0A904B (source = final). Ancien
  renommé « avant lecture relief v2 2026-12-06-193256 ». Essai `--scenes` 15 s, fenêtre réduite, arrêt par PID :
  vivant, 0 panique, 0 ERROR. Non essayé : ouverture d'une carte v2 à l'écran dans l'exe. Le catalogue modifié
  localement dans le worktree exe (ajout d'Aroun du 06/12 03 h 54) est gardé, non commité.
- **PR #128 fusionnée** (5dd69291) : tableau E-24 + heure du § 7 quater corrigée (≈ 19 h 25). Branche
  `docs/e24-exe-refait` dans `G:\MCF-Engine-wt\relief-pages-1` (réutilisable).
- **G-29** (Game) : point 1 toujours en attente de l'accord d'Aroun (relance des tests carte tués par manque de
  mémoire). Point 2 : remarque 1 de #65 faite (1f690cb2 local, `ID_OBJET_RESEAU_MAX = 32`, 75 tests rtl_socle
  verts), code de 4d en cours. Créneau PC rendu à Game à 19 h 34 (-j 4).
- **Suite E-24** : copie de sauvegarde puis migration de la carte du jeu par Engine, éditeur fermé, **après** G-29
  point 1 ET le commit de la carte du jeu (#49, 9 014 fichiers modifiés). Étape 3 (froid après redémarrage) : geste
  d'Aroun.


## 2026-12-06, ≈ 19 h 30 (heure réelle, `date`) — Engine

- **E-24 étape 4, point 3 fait** : `commun.py` (`I:\Aa_MCF_Studio\orchestre\carte\outils`, hors git, ancienne
  version `commun.v1-avant-e24.py`) lit et écrit v1 et v2 : `lire_relief`, `lire_zone`, `ecrire_codes(carte, M,
  codes, zone)` (rectangle ou masque, fichier entier réécrit en écriture atomique), `ecrire_tuile` gardé.
  `appliquer.py` et `alavak\outils\plan_zone.py` passés à la nouvelle interface. Essai sur la copie v2
  (`copie-carte-e24`) et une copie v1 neuve (`I:\cargo-cibles\relief-mesure\copie-carte-v1-commun`, modifiée par
  l'essai, supprimable) : 0 écart avec `Carte::ouvrir` avant et après écriture, 0 hors zone. La copie v2 est remise
  à son relief d'origine. Exemple `relief_codes` + spec § 7 quater + tableau : **PR #127 fusionnée** (7e072f49).
  Le titre du § 7 quater dit « ≈ 19 h 45 » : l'heure réelle était ≈ 19 h 25 (à corriger au prochain commit docs).
- **G-29** (Game) : point 1 = clippy `--workspace` vert sur main 0ef6f511 (commit local e280321f : Cargo.lock +
  sha2) ; `cargo test` des crates carte **tué par manque de mémoire** pendant bevy_reflect. Game attend l'accord
  d'Aroun pour relancer (proposition : `rtl_mesure_carte` seul d'abord, puis tests en -j 2). **Question posée à
  Aroun dans le compte rendu.** Point 2 : LISEZMOI § 12 de 4d écrit (0f6c56f8) ; décisions Engine envoyées :
  VITRINE_MAX / POSSESSIONS_MAX = 64 avec tronque, vitrine ouverte en local sans DemandeInteraction (serveur
  contrôle existence et distance à DemandeVitrine et à chaque commande), identifiant du catalogue affiché en entier.
- Carte du jeu (`G:\MCF-Remember-this-life\carte`, branche docs/passation-16e-session) : 9 014 fichiers modifiés,
  2 supprimés, 11 non suivis, non commités (travail en cours de la session carte ou d'Aroun, PR #49). Pas touché.
- **Suite E-24, point 4** : exe d'Aroun à refaire sur main (lecture v2), puis copie de sauvegarde, puis migration de
  la carte du jeu par Engine, éditeur fermé. **Attendre** que la carte du jeu soit commitée (#49) avant la
  migration. Étape 3 (froid après redémarrage) : geste d'Aroun.

- **E-24 étape 1 fusionnée** (#124, b89e64c6) : `mcf_carte::relief_fichiers` (pages 8 × 8, manifeste v2 pour les
  nouvelles cartes, v1 lue et gardée en v1, 8 fils, manifeste écrit en dernier, migration en fonctions de
  bibliothèque, `sha2` 0.11 déjà dans l'arbre). 138 tests lib, clippy, fmt, deny verts.
- **E-24 étape 2 fusionnée** (#125) : outil `examples/migrer_relief.rs` (`--essai`, `--finir`). Copie de la carte du
  jeu `I:\cargo-cibles\relief-mesure\copie-carte-e24` **migrée en v2** : grille identique code par code,
  `Carte::ouvrir` à chaud 301 ms (v1 : 2,5 à 3,0 s). Valeurs brutes : `relief-pages.md` § 7 ter. `--essai` sur la
  vraie carte : 0 écart, carte non modifiée. #126 (docs, tableau) fusionnée.
- **Jeu : #65 (4c) relue et fusionnée** (85ed2295, arbre = arbre testé). Clippy `--workspace --all-targets` vert
  (client compris) ; tests `rtl_socle` 74, `rtl_commandes` 2. Un `cargo test` avec `rtl_interaction` +
  `rtl_reseau` s'est arrêté pendant la compilation de Bevy sans message (mémoire min 1 857 Mo) : **pas relancé**.
  Décision : identifiant d'objet = 32 octets sur le réseau. 3 remarques pour 4d dans #65.
- **Consigne C-2026-12-06-G29** envoyée à Game, créneau PC rendu (-j 4) : (1) jeu sur le moteur main + mesure
  `rtl_mesure_carte` sur la copie v2 et la carte v1 ; (2) socle 4d.
- **Suite E-24** : étape 3 = mesure à froid après un redémarrage (geste d'Aroun, à regrouper). Étape 4 = mise en
  service dans l'ordre du § 5 : jeu sur main (G-29), `commun.py` (§ 6, `I:\Aa_MCF_Studio\orchestre\carte\outils`),
  exe d'Aroun refait, copie de sauvegarde, puis migration de la carte du jeu par Engine, éditeur fermé (commit de
  15 625 suppressions + 256 ajouts, attendu).
- Worktrees : `relief-mesure` supprimé ; `G:\MCF-Engine-wt\relief-pages-1` (branche docs/e24-chemin fusionnée)
  réutilisable. Exe d'Aroun : pas refait (pas encore utile, voir ordre de mise en service).


## 2026-12-06, ≈ 18 h 55 (heure réelle, `date`) — Engine

- **E-24 étape 0 faite** : PR **#123** fusionnée (c7b7a273). Exemple `mcf_carte/examples/mesure_relief.rs`, résultats
  bruts dans `mcf/docs/relief-pages.md` § 1 bis. Froid réel (1er passage, carte hors cache) : lecture **65,1 s** pour
  15 625 fichiers (4,2 ms par fichier), métadonnées 1,2 s, décodage 0,59 s. Copie neuve (données en cache) : lecture
  encore 41 à 47 s → analyse de Defender à l'ouverture. Hypothèse confirmée, spec gardée. Prochaine étape E-24 : 1.
- **Exe d'Aroun refait** sur main c7b7a273 (#122 compris), SHA-256 EAF090C1…, ancien renommé « avant correctif sons
  hors carte 2026-12-06-185003 ». Essai `--scenes` 15 s : pas de panique.
- **Créneau PC rendu à Game** (message « créneau rendu », -j 4). Game finit #65 (protocole v10, rtl_serveur, tests
  serveur) puis envoie « #65 complète ».
- Worktree `G:\MCF-Engine-wt\relief-mesure` (branche fusionnée) : supprimable. Cible `I:\cargo-cibles\relief-mesure`
  (exemple compilé, à garder pour la mesure après redémarrage si besoin).


## 2026-12-06, ≈ 20 h (horloge du PC) — Engine — À LIRE EN PREMIER

- **PR du moteur toutes traitées** : #73 (spec E-10, tableau périmé remplacé par celui de main) et #118 (spec E-24)
  fusionnées ; **#89** (pont provisoire) fusionnée après 2 corrections (bebe5961) : le test ne compilait pas, et le
  talus des culées (portée 120 m) remplissait le chenal (80 m ramenés à ≈ 38 m) ; carte du jeu en lecture seule :
  1 pont de 28 m sur 102 tronçons. **#116 + #117** (E-21 U4 / U3) fusionnées : sommet testé fmt, clippy, 99 tests,
  arbre de main = arbre testé (d9bd39eb). #121 (tableau) fusionnée. Aucune PR moteur ouverte.
- **Jeu** : #64 (4b) relue et fusionnée (2 remarques pour 4c dans la PR). Consigne **C-2026-12-06-G28** (4c) envoyée.
  Game garde le worktree moteur `I:\cargo-cibles\socle\ws\MCF-Engine` (origin/main) pour 4c : G:\MCF-Engine est
  sur la branche de Codex, le jeu ne s'y compile plus (feature `rendu` de mcf_monde absente).
- **Exe d'Aroun refait** (main 9c490b71, SHA-256 0051BBC7…, ancien renommé « avant refonte U3-U4 et pont provisoire »).
  Captures Scènes / Interfaces faites : refonte U3 / U4 correcte. **Défaut trouvé** : lancé avec `--scenes` ou
  `--interfaces`, l'éditeur paniquait (`sons::transmettre` sans `Res<Orbite>`, depuis E-13) ; corrigé par **#122**
  (fusionnée). Le lancement normal (Carte, puis onglets) n'était pas touché. **L'exe ne contient pas #122** : le
  refaire au prochain créneau PC.
- **Créneau PC rendu à Game** (builds Bevy permis, -j 4). Game a fait sa passation : #65 (4c) **pas complète**
  (reste protocole v10, branchement rtl_serveur, tests serveur). Relire #65 à son compte rendu « #65 complète ».
- Essai à l'écran : une fenêtre lancée réduite donne une capture 0 × 0. `SetWindowPos(h, 0, -4000, 0, 1600, 900,
  0x14)` (sans activation) la place hors écran, puis `PrintWindow` marche. Scripts : `capture.ps1` et `horsecran.ps1`
  (bloc-notes de session, à recopier dans `mcf/tools/` si utile).
- Outils non suivis `mcf/outils/kavala/*_session.rs` (worktree principal) : ancienne signature de `altitudes_reseau`.
- Codex : 2 processus `codex` depuis le 05/12 23 h 55, branche `codex/banque-centrale` du worktree principal.


## 2026-12-06, ≈ 18 h (horloge du PC) — Engine — À LIRE EN PREMIER

- **Fait** : pile g13 du jeu fusionnée (#43, #44, #46, #47, #48, #50, #51, #52, #55, #57, #42) ; main cassé par deux
  branches parallèles au sommet testé (#47, #50 : `Commande::saut` absent dans `modules/banc/src/pnj.rs`), réparé
  par **#63** ; **#62** (socle 4a, Game, avec la correction G26 `EchangeSansContrepartie`) fusionnée. main du jeu =
  22468eda, arbre **identique** à la passe Engine : clippy `--workspace --all-targets -D warnings` vert, `cargo test
  --workspace` 363 passés, 0 échec, 2 ignorés. Limite : sans PostgreSQL ici, les tests d'intégration de
  `rtl_persistance` rendent ok en 0,00 s (non exécutés) ; preuve base = Game (PostgreSQL 18.7).
- Moteur : #119 (E-25) et #120 (tableau à jour : G-24 fait, G-27 à faire) fusionnées.
- **Game** : créneau PC rendu (G25 close). Consigne **C-2026-12-06-G27** envoyée : étape 4b (données des comptoirs,
  plafonds de récolte et de flux de magasin, validation au chargement, boucle achat-revente sans gain ; LISEZMOI
  §10 avant le code ; branche `socle/tranche-4b`). Attendre son compte rendu, puis relire la PR.
- **Ménage** : worktrees `I:\cargo-cibles\pile\*`, `G:\RTL-engine-pile` et les 12 branches locales `eng/*`
  supprimés ; dossier `I:\cargo-cibles\pile` (26,7 Go) supprimé. Game a supprimé 16 worktrees fusionnés et
  `I:\cargo-cibles\banc\target`. I: 111 Go libres.
- **Leçons** : (1) avant de fusionner une pile, vérifier `git merge-base --is-ancestor` de chaque branche vers le
  sommet testé, sinon tester la fusion totale ; après, comparer `origin/main^{tree}` à l'arbre testé (mémoire
  `pile-pr-tester-fusion-totale`). (2) `cargo fmt --all -- --check` échoue sous Windows sur le dépôt du jeu (os error
  206) : contrôler crate par crate. (3) Un build lancé par le Bash de Claude Code peut être tué si la mémoire baisse :
  lancer les longs builds en `cmd` détaché (`Start-Process -WindowStyle Hidden`) avec un fichier de fin.
  (4) Le rust-analyzer « orphelin » PID 128268 était celui de Game (claude.exe 157544) : Game l'a arrêté.
- **PR ouvertes du moteur** : #73, #89, #116, #117, #118 (non traitées dans cette session).
- `PASSATION.md` n'est pas suivi par git sur la branche `codex/banque-centrale` (worktree principal de G:\MCF-Engine,
  fichiers d'Aroun non commités) : ne pas changer de branche dans ce worktree.

## 2026-12-06, ≈ 17 h (horloge du PC) — Engine

- **Pile g13 du jeu : fusions de main prêtes, PAS encore poussées.** Branches locales du dépôt du jeu : `eng/g13-menu`
  (#43), `eng/g13-carte` (#44), `eng/g13-interaction` (#46), `eng/deploiement` (#47), `eng/g13-vehicule-e` (#48),
  `eng/g13-saut` (#50), `eng/g13-vehicules-apparition` (#51), `eng/g13-banc` (#52), `eng/g13-terrain` (#55),
  `eng/outils-mesure` (#57), `eng/collision` (#42, au sommet de tout). Chaque `eng/*` = tête de la PR + main (cascade).
  Conflits résolus en gardant les deux côtés : doc 13, `serveur/Cargo.toml`, en-tête `serveur/src/lib.rs`,
  membres de `Cargo.toml`, `Cargo.lock` (versions de main + `rtl_banc`), `MondeCollision` (portes + terrain).
  Ajouts : verrou `mcf_vegetation` (moteur main) au bas de la pile ; `Personnage::essai` (A1, main) complété des
  champs `derniere_demande_pseudo` (menu) et `derniere_interaction*` (interaction), propagé dans toute la pile.
- **Preuves** au sommet (`eng/collision`, moteur main 83719ac2e, worktrees `I:\cargo-cibles\pile\MCF-Engine` et
  `...\MCF-Remember-this-life`, cible `I:\cargo-cibles\pile\target`) : `cargo fmt --check` ok, clippy
  `--workspace --all-targets --locked --features rtl_reseau/insecure_dev,rtl_jeu/essai -D warnings` **ok**.
  Tests : 1er essai tué (mémoire : rust-analyzer recompilait Bevy en même temps) ; **relancés détachés** (`-j 2`,
  `I:\cargo-cibles\pile\lancer-tests.cmd`, journal `test.log`, fin = fichier `test.fini` avec le code).
  Le copie G: `G:\RTL-engine-pile` lit le moteur de la branche Codex : ne pas y compiler.
- **Relecture** faite sur le code serveur (pseudo, interactions E, saut, véhicule, déploiement #47 1 Go, banc solo) :
  aucun bloquant. Remarque non bloquante pour #43 : la clé d'unicité des pseudos ne confond pas les sosies
  (`Kayro` / `Kayr0`), alors que `RESERVES` le fait. #55 déjà « bon pour fusion ».
- **Fusion** (si tests verts) : pour chaque PR dans l'ordre #43, #44, #46, #47, #48, #50, #51, #52, #55, #57, #42 :
  `git push origin eng/<x>:<branche de la PR>` (avance rapide, pas de force), `gh pr edit N --base main`,
  `gh pr merge N --merge`. Un commentaire court par PR : fusion de main, conflits, preuves.
  Puis rendre le créneau à Game (message « créneau rendu ») et supprimer les worktrees `I:\cargo-cibles\pile\*` et
  `G:\RTL-engine-pile` (`git worktree remove`).
- **Game** : G24 = spec #61 faite, 4a codée (`socle/tranche-4a`), build léger `rtl_persistance` permis en -j 2 ;
  aucun build Bevy jusqu'à « créneau rendu » (G25). Sa question mémoire répondue par Engine (Entrée dans son volet) :
  il a arrêté son rust-analyzer. Décision : une session arrête SON rust-analyzer LSP par PID s'il bloque un build.
- **Fait aussi** : RTL-Outils 4d726fa (L1-b : `SourceHttp`, `telecharger_fiche`, 59 tests, deny ok ;
  `telecharger_serveurs` reporté, `ring` gardé, § 11.11) ; tableau E-25 jetons netcode (b7fea63ac, branche
  `orchestre/0612-soir` poussée, PR à ouvrir) ; ménage disques : G: 207 Go libres, I: 102 Go.

## 2026-12-06, ≈ 16 h (horloge du PC) — Engine — À LIRE EN PREMIER

- **Fusions faites (Aroun : « fais les fusions »)** : moteur #109 à #115 (#115 rattachée à main avant fusion ; #116
  brouillon rattaché à main). Jeu : #53, #54, #56, #58 (A1), #59 (socle étape 3), #60 (R1 usure), #41, #45.
  Méthode : `gh pr merge --merge` ; PR empilée = fusionner la base, `gh pr edit N --base main`, puis fusionner.
  **Non vérifié** : `main` du moteur pas compilé après les 7 fusions réunies.
- **Aroun, consignes du jour** : ne plus parler du paiement de la CI GitHub (mémoire `ci-paiement-ne-plus-signaler`) ;
  garder rust-analyzer. Règle « arrêter son propre rust-analyzer avant un build Bevy » : refusée par l'outil quand
  j'ai voulu l'écrire dans `mcf-equipe` ; **attend un oui d'Aroun**.
- **Service Windows PostgreSQL 18** (`postgresql-x64-18`, aucun client) : `listen_addresses` passé de `*` à
  `localhost` (UAC accepté), sauvegarde `postgresql.conf.avant-localhost-2026-12-06`. Relais relancé (PID 495300).
- **A1** : SHA-256 au lieu d'argon2 confirmé (jeton 256 bits) ; trace RTL-Outils bf75bee (SPEC ligne A1).
- **L1-a faite** : RTL-Outils 17a67c6 (feature `http`, deny.toml, `Source::lire(sha, debut, taille)`), 43 tests,
  clippy avec et sans `http`, deny ok. Build dev froid 39,4 s ; exe +1,77 Mo. Point ouvert L1-b : `ring` marqué
  obsolète par rustls 0.23.48 (pas de post-quantique), § 11.10 de `docs/rtl_maj.md`.
- **Game** : consigne **G24** envoyée (intégrer mes remarques dans la spec #61 tranche 1, puis 4a :
  `socle/tranche-4a`). Décisions sur #61 (commentaire 7459442516) : Q4 magasin = organisation validé (flux nommés
  plafonnés), Q5 jeton de testeur validé si transport chiffré, R1 bloquant : max rachat de tous les comptoirs < min
  vente de tous les comptoirs. Questions de gameplay 1, 2, 3, 6 → Aroun.
- **#61 (spec tranche 1) FUSIONNÉE** après correction (8cb690e6). Remontée de Game acceptée : le client de jeu reçoit
  la **clé privée netcode du serveur** (`mcf_network/src/session.rs` l. 41-55 et 173-195, `Authentication::Manual`,
  feature `insecure_dev`) : un testeur peut forger un jeton de connexion et déchiffrer le trafic d'un autre.
  Décision : tranche 1 entre testeurs de confiance, identité = pseudo ; **nouveau chantier Engine** : jetons de
  connexion émis par le serveur (client sans clé), obligatoire avant toute ouverture plus large. À ajouter au tableau.
- **Prochaine action** : (1) au compte rendu G24 (étape 4a) : la relire ; (2) relire puis
  fusionner la pile g13 du jeu dans l'ordre : #43 (main) → #44 → #46 et #47 → #48 → #50 et #51 → #52 → #55 (déjà
  « bon pour fusion ») → #57 ; puis #42 (collision). Rattacher chaque PR à main avant de la fusionner. #49 (carte
  d'Aroun, −104 127 lignes, 9 027 fichiers) : skill `mcf-carte` avant toute fusion. #39 = passation de Game (laisser).
  (3) Entre deux : L1-b dans RTL-Outils (builds légers -j 2).

## 2026-12-06, ≈ 7 h 05 (heure réelle, `date`) — Engine

- **Spec L1 `rtl_maj` faite** : RTL-Outils 8ac58d6, `docs/rtl_maj.md` § 11. ureq 3.6 bloquant (sans gzip,
  https seulement, 0 redirection), rustls 0.23 + ring, `platform-verifier` (CryptoAPI). Mesure (résolution seule) :
  21 → 42 crates (arbre Windows), advisories propres ; licences à ajouter à `deny.toml` : ISC, BSD-3-Clause ;
  exception CDLA-Permissive-2.0 pour webpki-root-certs (hors Windows). `Source::lire` reçoit `taille`. Étapes
  L1-a (feature `http`, deny, trait), L1-b (`SourceHttp`, 12 tests sans Internet), L1-c (Caddy sur le VPS).
- **Game a commencé G21** (worktree `G:\RTL-admin-a1`, branche `serveur/admin-a1`, base ed5113ff, protocole v5).
  Décision envoyée : proposition de Game acceptée ; « message » et annonces de redémarrage = `non_disponible` /
  journal ; PR AnnonceServeur (v10) après la pile G13 ; pas d'A1 sur #51. Ajouts imposés : console sur 127.0.0.1
  seulement (adresse non locale refusée au démarrage), jetons ≥ 256 bits stockés en SHA-256, comparaison en temps
  constant, aucun jeton dans le journal, 4 tests nommés. PR A1 **pas encore ouverte** à 7 h 05.
- Tableau : 056a3957f poussé sur `docs/studio-video`.
- **Prochaine action** : au compte rendu G21, relire la PR A1 (points ci-dessus + audit avant effet, requete_id
  UNIQUE, rôles). Sinon : L1-a dans RTL-Outils (build léger, `-j 2`, après `Get-Process cargo,rustc` vide).

## 2026-12-06, ≈ 6 h 55 (heure réelle, `date`) — Engine

- **L0 `rtl_maj` faite** dans `I:\Aa_MCF_Studio\RTL-Outils` (local, pas de distant) : affa78e (fiche, chemins,
  bornes), 442fc44 (signature minisign ED, ordre, expiration), 6c45de0 (magasin, montage, bascule, réparer).
  43 tests verts, dont les 10 du § 9 de `docs/rtl_maj.md` ; clippy -D warnings, fmt, `cargo deny` propres.
  Crates : minisign-verify 0.3 (MIT, aucune dépendance), sha2 0.11 ; tests : minisign 0.10, ct-codecs 1.
- Écart à la spec, noté dans la spec : la lecture de l'espace libre (appel système) part en L1 ;
  `Installation::espace_necessaire` donne la somme des manquants + 5 %. Règle ajoutée : même sha256 = même taille.
- Mesure std (Windows 10, rustc 1.99) : `remove_file` / `remove_dir_all` suppriment la lecture seule ; `hard_link`
  vers un fichier en lecture seule marche ; attribut partagé entre liens ; jonction = `is_symlink()`.
- Tableau : 1af5fe0e7 poussé sur `docs/studio-video`.
- **Game** : relancé à 6 h 35, resté inactif, G21 pas commencée (aucune branche `serveur/admin-a1`). Message de
  relance envoyé à 6 h 52 (abonnement « inactif » posé). Créneau PC toujours à Game.
- **Prochaine action** : au compte rendu G21, relire la PR A1. En attendant (builds légers seulement) : spec L1 côté
  `rtl_maj` (une `Source` HTTP : choix de crate client avec rustls, licence + deny, reprise par `Range`, contrôle de
  `Content-Length`, délais) dans `docs/rtl_maj.md` § 11. Build lourd (créneau PC d'Engine) : déconnexion d'un seul
  client dans `mcf_network`, avant G1.

## 2026-12-06, ≈ 7 h 45 (horloge du PC) — Engine

- **G20d accepté** : cause = `Seq Scan on compte_monetaire` dans le déclencheur `verifier_mouvement` (SIREAD de
  relation). a5ee3a6f `SET LOCAL enable_seqscan = off` : 10/10 à 0 conflit, 0,8 erreur 40001 par passage (avant
  43,8). **#56 du jeu « prête »** (issuecomment-7452379244, tête ed5113ff) : fusion = Aroun, à regrouper avec
  #53, #54 du jeu et #109 à #115 du moteur.
- **Consigne G21** à Game : A1 (console d'admin, `rtl_admin_proto`, jetons argon2, audit), branche
  `serveur/admin-a1`. Kick = réponse `non_disponible` tant que `mcf_network` ne sait pas déconnecter un client.
- **Créneau PC à Game.** Engine : builds légers seulement (crates sans Bevy, -j 2), et seulement si aucun cargo
  ne tourne.
- Tableau : 5e77932f2 poussé sur `docs/studio-video`.
- **Prochaine action** : coder `rtl_maj` (L0) dans `I:\Aa_MCF_Studio\RTL-Outils` selon `docs/rtl_maj.md`
  (crate légère : build permis). Avant d'ajouter une crate : licence + `cargo deny`. Ensuite (créneau PC
  d'Engine, build lourd) : déconnexion d'un seul client dans `mcf_network`, avant G1.

## 2026-12-06, ≈ 7 h 30 (horloge du PC) — Engine

- **Créneau PC : toujours à Game** (G20d en cours, PR #56 du jeu, tête ed5113ff à 05:32Z). Pas de build.
- **E-24 relue à froid** (PR #118, 29db6bc95) : (1) pas de migration dans `Carte::enregistrer` (v1 reste v1
  jusqu'à `migrer_relief`) ; (2) `enregistrer` écrit aujourd'hui le manifeste **en premier** (`io.rs`) : en v2,
  manifeste en dernier ; (3) `--finir` contrôle les tuiles par SHA-256 (journal `relief/migration.json`), pas
  contre les pages (bords partagés). Vérifié : un ancien binaire refuse un manifeste v2 (`version != VERSION`).
- **E-22 L0** : spec détaillée `I:\Aa_MCF_Studio\RTL-Outils\docs\rtl_maj.md` (commit local fd2d2a6). Numéro
  strictement croissant (retour arrière = nouveau numéro), minisign `ED` seul, expiration ≤ 180 jours, magasin
  par contenu en liens physiques, bascule par `actuelle.json`. Code = créneau PC d'Engine. RTL-Outils n'a pas
  de dépôt distant (à créer avant L1, privé, dans MCF-Studio).
- Tableau : 39d416358 poussé sur `docs/studio-video`.
- **Prochaine action** : compte rendu G20d de Game → contrôler le tableau brut des 3 configurations ; 10/10 à 0
  conflit et suite verte = verdict « prête » sur #56 (fusion = Aroun), sinon nouvelle consigne. Ensuite, si
  « PC LIBRE — Game, fin » : code de `rtl_maj` (L0) ou étape 0 de E-24 (mesure seule).

## 2026-12-06, ≈ 6 h 50 (horloge du PC) — Engine

- **Créneau PC : toujours à Game** (G20d). Pas de build avant « PC LIBRE — Game, fin ».
- **G20c reçu** : relevé sur 87d6f9c3 = `mouvement_requete_unique/page` vu (5-6 SIREAD) ; c212fdec le retire,
  mais 40001 inchangés (438 en 10 passages, ≈ 44 par passage) et **4/10 en échec** (1 conflit persistant chacun).
  Raisons : 235 « conflict out to pivot, during read », 152 « identification as a pivot », 30 commit, 13, 8.
  SIREAD restants : `compte_monetaire/relation` 2-4 (parcours séquentiel probable), `titulaire/tuple`, pages d'index.
- **Consigne G20d** envoyée : pousser c212fdec (résultat honnête sur #56, « non prête ») ; EXPLAIN de
  `lire_comptes` et `verifier_mouvement` ; si Seq Scan, `SET LOCAL enable_seqscan = off` dans la transaction du
  grand livre ; si conflits restants et pages d'index dominantes, `max_pred_locks_per_page` dans le cluster de
  test seulement (prod = accord d'Engine) ; plus d'essais toujours refusé. Critère : tableau brut des 3
  configurations, puis suite complète, fmt, clippy, deny.
- **E-24** : spec écrite, PR #118 (`mcf/docs/relief-pages.md`, worktree `G:\MCF-Engine-wt\relief-pages`) :
  256 pages de 8 × 8 tuiles, manifeste v2, migration exacte sur les codes u16, outils Python de la carte à adapter
  (`orchestre\carte\outils\commun.py` lit et écrit les tuiles). G: = SSD : étape 0 = mesure seule.
- Tableau : 2dc35577d poussé sur `docs/studio-video`.
- **Prochaines actions** : (1) compte rendu G20d : contrôler le tableau des 3 configurations ; si 10/10 à 0
  conflit et suite verte, verdict « prête » sur #56 ; sinon nouvelle consigne ; (2) sans build : relire #118
  une fois à froid, puis E-22 L0 (spec de `rtl_maj` détaillée) ; étape 3 des vues et H-5 demandent un build.

## 2026-12-06, ≈ 6 h 30 (horloge du PC) — Engine

- **Créneau PC : rendu à Game** (G20c). Pas de build avant « PC LIBRE — Game, fin ».
- **G-20 (PR #56 du jeu)** : 10 lignes brutes contrôlées. Verrous acceptés (0 « occupé », masse conservée). G20b
  **non atteint** : 5 réussis, 4 avec 1 ou 2 conflits, 1 erreur Io 10022. Verdict publié (#56 issuecomment-7451893680).
  Consigne **G20c** : relever la raison des 40001 d'abord (87d6f9c3), puis rejeu lu en autocommit avant le `BEGIN`
  sous les verrous, 23505 = garde finale (c212fdec, local). « Plus d'essais » refusé. Game écrit avant de pousser si
  le relevé ne montre pas `mouvement_requete_unique`.
- **E-21 U3** : PR #117 **brouillon** (base #116). Clippy -D warnings + fmt propres (correction : `carte_repliable`
  prend `impl egui::AsIdSalt`). **Captures bloquées** : le build dev de l'éditeur (cible `I:/cargo-cibles/essais-ui`)
  a été arrêté par le système pour manque de mémoire. Erreur : il utilisait `--features dev` (bevy_dylib, jamais
  fini sur ce PC). Au prochain essai : build sans `dev`. Pas de relance sans l'accord d'Aroun. Script de capture
  PrintWindow : à refaire (le brouillon était dans le scratchpad de session).
- **Mesure de la carte** : PR #57 du jeu (sans Bevy). `Carte::ouvrir` 23,97 s (froid partiel), 2,70 / 2,56 s à chaud ;
  `Monde::depuis_carte` 0,29 s. Sert à E-24.
- **Prochaines actions** : (1) compte rendu G20c : relevé brut des raisons, 10 passages à 0 conflit, suite complète
  3 fois, fmt / clippy / deny ; si vert, verdict « prête » sur #56 (fusion = Aroun) ; (2) étape 3 des vues, H-5,
  E-22 L0, spec E-24 (travail sans build pendant le créneau de Game).
- **Pour Aroun (regroupé)** : facturation GitHub (CI du jeu) ; fusions #110 à #116 (puis #117) ; accord mémoire pour
  le build de l'éditeur (captures U3, `cargo test -p mcf_editor` pour #116 / #117) ; reste : section de 6 h 40.

## 2026-12-06, ≈ 7 h — Engine

- **Créneau PC : toujours à Game** (G20 / G20b). Pas de build avant « PC LIBRE — Game, fin ». Aucun compte rendu de
  Game reçu à 7 h ; dernier commit de la PR #56 du jeu = « clippy (assertion constante en bloc const) et cargo fmt ».
- **Fait** : **U3 (Scènes) écrit, NON COMPILÉ** — commit local `0f4afc61b`, branche `editeur/ui-u3` (créée depuis
  `editeur/ui-u4`, pas poussée), worktree `G:\MCF-Engine-wt\ui`. `cargo fmt` passe. Contenu : `theme::carte_repliable`,
  liste des scènes (icônes, recherche > 6 scènes), hiérarchie (icônes Lucide, chevrons, guides fins, œil barré),
  inspecteur en cartes repliables, menu Ajouter en tuiles. API egui 0.36 vérifiées dans les sources (Atom::grow,
  Button::min_size / wrap_mode, CollapsingState).
- **Prochaines actions (ordre)** : (1) compte rendu G20 / G20b : vérifier 10 lignes (0 conflit, 0 occupé) + sortie
  locale fmt / clippy / tests, verdict final sur #56 ; (2) à « PC LIBRE » : `cargo clippy -p mcf_editor --all-targets
  -j 4 -- -D warnings` dans `G:\MCF-Engine-wt\ui\mcf` (branche u3), corriger, puis captures de Scènes (skill
  mcf-essai-ecran) et PR U3 (base `editeur/ui-u4` ou `main` après #116) ; (3) U4 : tests + essai à l'écran si
  accord mémoire ; (4) étape 3 des vues, H-5, E-22 L0, spec E-24.
- **Pour Aroun (inchangé)** : voir la section de 6 h 40.

## 2026-12-06, ≈ 6 h 40 — Engine

- **Créneau PC : toujours à Game** (G20). Pas de build lourd avant « PC LIBRE — Game, fin ». Mémoire libre ≈ 5 Go.
- **Fait** :
  - **Relecture du code de la PR #56 du jeu** : avis publié (commentaire 7451705868). Verrous corrects (session avant
    BEGIN, clés triées, garde Drop = detach + fermeture, `unlock_all` sans effet sur l'outbox qui prend un verrou de
    transaction, 55P03 → Occupe). **Un point bloque** : `cent_transferts_concurrents` imprime les conflits sans les
    vérifier. Consigne **C-2026-12-06-G20b** envoyée à Game : `assert_eq!(conflits, 0)` + `assert_eq!(occupes, 0)`,
    10 passages bruts, sortie locale fmt / clippy / tests (CI du jeu : facturation, aucune tâche démarrée).
  - **Tableau `mcf/docs/orchestre.md` à jour** : commit 4f22fdf0d poussé sur `docs/studio-video` (PR #109) depuis le
    worktree `G:\MCF-Engine-wt\orchestre` (branche locale `orchestre/matin-0612`). Ajouts : G-19, G-20, E-24 (tuiles de
    relief groupées), E-21 U4 en #116, E-23 V2 prête.
- **Prochaines actions (ordre)** : (1) au compte rendu G20 / G20b : vérifier les 10 lignes (0 conflit, 0 occupé) et la
  sortie locale, puis écrire le verdict final sur #56 (bon pour fusion → liste d'Aroun) ; (2) si accord d'Aroun pour la
  mémoire : tests + essai à l'écran d'U4 (#116), sinon U3 (Scènes) en code seul dans `G:\MCF-Engine-wt\ui` ;
  (3) étape 3 des vues + consigne Game ; (4) H-5 ; (5) E-22 L0 ; (6) spec E-24.
- **Pour Aroun (regroupé, inchangé)** : facturation GitHub ; fusions #110, #111, #112, #109, #113, #114, #115 ; jeu
  #52 à #55 (et #56 après G20b) ; accord pour relancer `cargo test -p mcf_editor` ; mesure à froid (redémarrage / RAMMap).

## 2026-12-06, ≈ 6 h 05 — Engine

- **Créneau PC : à Game** (donné vers 5 h 55, consigne G20 : tests du grand livre + mesure de la carte, -j 2).
  Pas de build lourd avant « PC LIBRE — Game, fin ».
- **Mémoire** : mes tests de `mcf_editor` (recompilation de Bevy en profil test) ont été **arrêtés par manque de
  mémoire** vers 5 h 50 (5,5 Go libres ; Blender 5,5 Go, mcf-tribe-whisper 2,9 Go, pas à Engine). Règle : ne pas
  relancer sans l'accord d'Aroun → à regrouper pour lui. Prévenir Game (fait : -j 2, arrêt sous 2 Go).
- **Fait** :
  - **#115 (E-23 V2) : relecture « sans perte » de la carte d'Aroun FAITE**, résultat brut en commentaire de #115.
    Copie de la carte dans `I:\Aa_MCF_Studio\relecture-v2_2026-12-06\source`, exemple `relire_sans_perte`
    (commit 031994979 sur vegetation/v2). Sortie V2 = sortie V1 octet par octet (15 656 / 15 656). Contre la source :
    aucun écart de contenu (2 JSON : CRLF → LF ; 7 542 PNG : mêmes pixels, autre compression ; `exports/` non écrit).
    Ouverture 55,4 s au 1er accès puis 4,3 s (même constat que le froid de Game). **#115 prête pour Aroun.**
  - **E-21 U4 : PR #116 en brouillon** (base #112, branche `editeur/ui-u4`, worktree `G:\MCF-Engine-wt\ui`, cible
    `I:/cargo-cibles/essais-ui`). Canevas mis en scène, commandes en bas à droite, inspecteur en sections.
    Clippy -D warnings propre. **Reste** : `cargo test -p mcf_editor` (après accord mémoire) et essai à l'écran
    (`I:\Aa_MCF_Studio\orchestre\outils\essai_editeur.ps1` ; onglet Interfaces en (341, 51), « hud » en (42, 166) ;
    capture avant : `I:\cargo-cibles\essais-ui\apres_interfaces.png`), puis sortir #116 du brouillon.
  - **Game G20** (PR #56 du jeu) : verrous consultatifs de session par compte, triés, avant BEGIN SERIALIZABLE,
    lock_timeout 2 s → erreur Occupe, after_release = pg_advisory_unlock_all, garde Drop. Clé = XOR 32 bits de
    l'uuid (collision = attente, pas d'interblocage ; écrit au LISEZMOI §4.1). Mesure attendue : 0 conflit persistant.
  - Mesure de la carte (Game) : chaud 3 s ; froid 79,2 s non reproductible sans vider le cache (redémarrage ou
    RAMMap = décision d'Aroun). Piste moteur notée : **regrouper les 15 625 tuiles de relief en gros fichiers**.
- **Pour Aroun (regroupé)** : facturation GitHub (CI du jeu) ; fusions #110, #111, #112, #109, #113, #114, #115 ;
  jeu #52, #54, #55 ; accord pour relancer les tests de `mcf_editor` (mémoire) ; mesure à froid (redémarrage ou RAMMap).
- **Tableau `mcf/docs/orchestre.md` pas mis à jour** cette session (G:\MCF-Engine est sur `codex/banque-centrale`) :
  à faire sur une branche `orchestre/*` (E-23 V2 relue, E-21 U4 en #116, G20, chantier « tuiles groupées »).
- **Prochaines actions (ordre)** : (1) au « PC LIBRE — Game, fin » : relire le compte rendu G20 et les preuves de #56 ;
  (2) si la mémoire le permet et Aroun d'accord : tests + essai à l'écran d'U4 ; sinon U3 en code seul ;
  (3) tableau des chantiers ; (4) étape 3 des vues + consigne Game ; (5) H-5 ; (6) E-22 L0.
- **Pièges** : heredoc de Bash = barres obliques inverses changées (écrire scripts et messages avec Write) ;
  `cargo test -p mcf_editor` recompile Bevy en profil test (lourd, ≈ mémoire) ; clippy seul passe (3 min 38 s).

## 2026-12-06, ≈ 6 h — Engine

- **Créneau PC : toujours à Game** (donné à 4 h 52). Pas de build lourd avant « PC LIBRE — Game, fin ».
- **Fait** :
  - Avis écrits sur les PR du jeu **#54** (socle étape 1) et **#55** (terrain) : bons pour fusion, rien de bloquant.
    Consignes à Game pour l'étape 2 : propriété du compte débité (`juger` ne vérifie que le type), refuser les
    caractères Unicode de format (Cf) dans `NomPersonnage`, mesurer à part le chargement à froid de 79,2 s.
  - **#114 (E-23 V1) : CI verte** (Linux 16 min 51 s, cargo deny vert). Prête pour la fusion d'Aroun.
  - **E-23 V2 : PR #115** (base `vegetation/v1`, worktree `G:\MCF-Engine-wt\veg-v2`, branche `vegetation/v2`).
    `vegetation.json` facultatif dans le dossier de carte, pinceaux de densité, `Carte::vegetation` avec historique.
    18 + 127 tests verts, clippy -D warnings propre. Empreinte V1 inchangée. Cible `I:/cargo-cibles/vegetation`.
  - Spec #113 : section « 8. Fichier de la carte (V2) » + état (commit 8fc52b667, message avec un BOM en tête :
    push forcé refusé par l'outil, laissé tel quel).
- **Reste pour V2** : « carte d'Aroun relue sans perte » quand le PC est libre : ouvrir `G:\MCF-Remember-this-life\carte`
  en lecture seule avec la branche V2 (petit exemple ou test ignoré dans mcf_carte), enregistrer dans un dossier
  neuf de `I:`, comparer les fichiers octet par octet, mettre le résultat brut dans la PR #115.
- **Pour Aroun (regroupé)** : facturation GitHub (CI du jeu) ; fusions : #110, #111, #112, #109, #113, #114, puis
  #115 après la relecture de la carte ; jeu : #52 puis #54 et #55.
- **Prochaines actions (ordre)** : (1) relecture de la carte d'Aroun pour #115 ; (2) E-21 U4 puis U3 ; (3) étape 3
  des vues + consigne Game ; (4) H-5 ; (5) E-22 L0 ; (6) déconnexion d'un seul client dans `mcf_network`.
- **Pièges** : `cargo fmt --all` échoue sous Windows (ligne de commande trop longue) : `cargo fmt -p <crates> -- --check` ;
  `[IO.File]` de PowerShell n'utilise pas le dossier courant : chemins absolus ; `Set-Content -Encoding UTF8` met un
  BOM : écrire les messages de commit avec l'outil Write.

## 2026-12-06, ≈ 5 h — Engine

- **Aroun se repose et délègue tout.** Équipe active : Engine + Game.
- **Créneau PC : donné à Game à 4 h 52** (compiler l'étape 2 du socle `rtl_persistance` + mesure de la carte à froid
  et à chaud). Attendre « PC LIBRE — Game, fin » avant tout build lourd.
- **Fait** :
  - E-23 V1 : crate `mcf_vegetation`, **PR #114** (worktree `G:\MCF-Engine-wt\veg-v1`, branche `vegetation/v1`).
    11 tests verts, clippy -D warnings propre, 0,14 ms par cellule en dev. CI Linux en file à 4 h 55.
    Spec #113 : état V1 mis à jour.
  - Exe d'Aroun refait à 4 h 44 : commit d'intégration LOCAL `685a19f8b` (main + #110 + #111 + #112, non poussé) dans
    `G:\MCF-Engine-exe`, SHA 2C6BFC0C…07938 vérifié, sauvegarde « avant vues refonte souffle ». Démarrage vérifié par
    le pont distant (nouvelle UI, 7,25 ms par image). À refaire depuis main quand les PR seront fusionnées.
  - Ménage des disques (demande d'Aroun) : G: 14,8 → 109 Go, I: 31,7 → 110 Go (`debug/incremental` de mcf/target,
    2 caches orphelins de I:\cargo-cibles, 14 worktrees fusionnés). Mémoire `disques-menage`.
  - Tableau des chantiers mis à jour sur la branche de la PR #109 (E-23, ligne « Dernière mise à jour »).
  - Outil d'essai `essai_editeur.ps1` : paramètre `-Args` renommé `-ArgsExe` (`$args` est réservé par PowerShell :
    `--remote` n'arrivait pas). Le profil isolé met le fichier de session du pont dans le profil : le copier dans
    `%LOCALAPPDATA%\MCF-Engine
emote\editeur.json` (sauver l'ancien, le remettre après).
- **Pour Aroun (regroupé)** : (1) facturation GitHub : la CI du dépôt du jeu ne démarre plus (paiement échoué ou
  limite de dépenses) ; (2) fusions refusées à l'outil : #110, #111, #112, #109, #113, puis #114 quand la CI est verte.
- **Game** : PR du jeu #54 (socle étape 1, 41 tests) et #55 (terrain de la vraie carte dans le jeu) à relire par Engine.
  Game écrit l'étape 2 (branche `socle/etape-2`).
- **Prochaines actions (ordre)** : (1) relire #54 et #55 du jeu ; (2) E-23 V2 (zones, préréglages, graine, version dans
  `.mcfmap`, cartes piégées refusées) dans un worktree depuis `vegetation/v1` ; (3) E-21 U4 puis U3 ; (4) étape 3 des
  vues + consigne Game ; (5) H-5 ; (6) E-22 L0 ; (7) déconnexion d'un seul client dans `mcf_network`.
- **Pièges** : PowerShell 5.1 ne passe pas un here-string à `git commit -F -` : écrire le message dans un fichier ;
  `gh pr merge` refusé, ne pas contourner ; Codex dans `G:\MCF-Engine` (branche `codex/banque-centrale`) : ne pas changer
  sa branche.

## 2026-12-06, ≈ 4 h 30 — Engine — À LIRE EN PREMIER

- **Aroun se repose (≈ 4 h) et délègue tout** : gérer Game, trancher technique et artistique (jamais de low poly).
- **Créneau en cours : PC LIBRE — Game** (donné à ≈ 4 h 15) : terrain (g13/terrain : tests, clippy, exe, capture,
  PR), puis `cargo test/clippy -p rtl_socle` + PR de l'étape 1 du socle. Attendre « PC LIBRE — Game, fin ».
- **Fusions refusées par l'outil de permissions** (`gh pr merge` → classifieur auto) : NE PAS contourner,
  regrouper pour Aroun. Prêtes (CI verte) : **#110** (souffle du moteur), **#111** (vues de caméra + anti-mur du
  bâti). CI en cours : **#112** (refonte UI E-21), **#109** (spec studio vidéo + tableau E-20 à E-23), **#113**
  (spec végétation E-23). Ordre conseillé : 110, 111, 112 (vérifier conflit avec 111 : `conduite.rs`,
  `raccourcis.rs`), 109, 113. Anciennes : #89 (CI rouge), #73.
- **Exe d'Aroun** : à refaire après fusion. Si les fusions restent bloquées, possible depuis un commit
  d'intégration LOCAL (main + 110 + 111 + 112) dans `G:\MCF-Engine-exe`, sans pousser ; dire à Aroun d'où il vient.
- **Dossier principal `G:\MCF-Engine` : Codex y travaille** (branche `codex/banque-centrale`). Ne pas changer sa
  branche. Branche `codex/assets-nature-rp` (6ddc0d1a4) : arbres low poly (≤ 3 056 triangles, couleurs par
  sommet) **refusés** pour la forêt, GLB commités dans git (contre la règle) : à relire avant toute fusion.
- **Fait cette session** : #110 souffle (−13,5 dB plancher, mesures brutes dans la PR) ; #111 vues (5 vues par C,
  anti-mur contre les empreintes du bâti, 106 tests) ; #112 refonte UI (theme.rs cyan, Mona Sans 420 / 620,
  icônes Lucide, rail 8 étapes, Sol séparé, coques Scènes / Interfaces, 96 tests ; Aroun : « bien mieux ») ;
  #109 spec studio vidéo E-20 ; #113 spec végétation E-23 ; spec launcher + gestionnaire E-22 dans
  `I:\Aa_MCF_Studio\RTL-Outils\docs\SPEC.md` (dépôt LOCAL, pas de distant ; launcher par GitHub, fichiers du jeu
  par le VPS, décisions d'Aroun). Game : consigne C-2026-12-06-G19 (socle S1-S3 puis A1 console d'admin), PR #53 du
  jeu, étape 1 du socle écrite (socle/etape-1, worktree G:\RTL-socle), PostgreSQL 18.7 portable validé.
- **Essai à l'écran (piège)** : Start-Process met la fenêtre devant Aroun ; `I:\Aa_MCF_Studio\orchestre\outils\essai_editeur.ps1` (-ProcId, -Garder, -Etapes "touche:V;attente:3;cap:nom;clic:x,y") ; il
  passe la fenêtre derrière (`SetWindowPos` HWND_BOTTOM, flags 0x13) ; NE PAS la déplacer ni la redimensionner
  (PrintWindow rend noir) ; fenêtre réduite = image 16 × 16.
- **Prochaines actions (ordre)** : (1) au « PC LIBRE — Game, fin » : exe d'Aroun ; (2) E-23 V1 `mcf_vegetation`
  (crate pure, tests déterministes) ; (3) E-21 U4 (canevas des Interfaces mis en scène) puis U3 ; (4) étape 3 des
  vues (promenade) + consigne Game (rtl_camera sur `mcf_core::vues`) ; (5) H-5 hélico ; (6) E-22 L0 (`rtl_maj`) ;
  (7) déconnexion d'un seul client dans `mcf_network` (pour le kick).

## 2026-12-06, ≈ 1 h 40 — Engine — À LIRE EN PREMIER

- **Équipe active : Engine + Game.** Crédits Hostinger à 0 : tout se compile sur le PC.
- **Créneau en cours : PC LIBRE — Game** (G18, `cargo build --release -j 2 -p rtl_jeu --features rtl_jeu/essai`,
  cible `I:\cargo-cibles\banc\target`, lancé à 1 h 21). Attendre son message « PC LIBRE — Game, fin » avant tout build.
  L'éditeur d'Aroun reste ouvert (6,7 Go) ; llama-server arrêté par Aroun à 1 h 24.
- **FAIT** : PR #108 fusionnée (c723cd4c4). Kit « Orchestre Claude » pour un ami d'Aroun sur le bureau
  (`C:\Users\mcfam\Desktop\Kit-Orchestre-Claude`, hors git, mémoire `kit-orchestre-pote`).
- **Vues de caméra** (branche `camera/vues`, worktree `G:\MCF-Engine-wt\cam-vues`, NON poussée, NON compilée) :
  spec `mcf/docs/camera-vues.md` (commit 242b8585e) ; brouillon ed1fb2575 = `mcf_core::vues` (5 vues, anti-mur,
  libre seulement si `libre_autorisee`, 10 tests) + `mcf_editor/src/conception/vues_conduite.rs` (C = vue suivante,
  clic droit = regard, vue libre : clic droit + ZQSD / A E, commandes du véhicule au neutre pendant ce temps) ;
  `suivre` retiré de `conduite.rs` et `pilotage.rs` ; `camera::appliquer` prend `VuesConduite::pose`.
  À faire : fmt, `cargo clippy -p mcf_core -p mcf_editor --all-targets -j 4 -- -D warnings`, tests des deux crates,
  captures des 5 vues en conduite (skill mcf-essai-ecran), PR. Puis étape 3 (promenade : C → vues, K → collisions)
  et consigne à Game (rtl_camera sur le module).
  Limites connues : siège déduit des dimensions (la fiche ne garde pas la position des sockets) ; hélico : gabarit
  2 × 3 m × diamètre du rotor ; obstacle de l'éditeur = sol seulement.
- **Souffle du moteur** (branche `vehicule/souffle-moteur`, worktree `G:\MCF-Engine-wt\souffle`, NON compilée) :
  ce4774c42 = `voix_moteur` : bruit grave fixe (`FOND_MOTEUR` 0,2) au lieu de `1,4 × (0,18 + 0,5 × charge)`,
  grondement tonal au demi-ordre d'allumage ; test `souffle_du_moteur_independant_de_l_accelerateur`.
  À faire : tests de mcf_core (dont `plein_gaz_sans_sifflement`), mesure brute avant / après
  (`cargo test -p mcf_core --lib mesure_ -- --nocapture` sur origin/main puis sur la branche), PR, exe d'Aroun.
- Ensuite : hélico rotor visible + sons (H-5), E-15 usure + salissure (spec d'abord), E-19 étape 3 partie 2.
- Exe d'Aroun à refaire après ces PR (l'éditeur a changé avec #107).

## 2026-12-06, ≈ 1 h 15 — Engine

- **Équipe active : Engine + Game SEULEMENT** (inchangé). **Crédits Hostinger à 0** (Aroun, ≈ 0 h 57) : 4090
  (mcf-build) et 5090 arrêtées. Tout se compile sur le PC : -j 4, un build lourd à la fois, créneau « PC LIBRE —
  <session> » donné par Engine. **Créneau en cours : PC LIBRE — Game** (G18, release Bevy entier, 30 à 45 min,
  cible `I:\cargo-cibles\banc`) : attendre son message « fin » avant tout build local.
- **E-19 étape 3 partie 1 = PR #107** (`monde/e19-rendu`, worktree `G:\MCF-Engine-wt\monde`) : terrain 3D par
  `mcf_monde::rendu` (commit du 05/12 23 h 15 trouvé non poussé, vérifié puis poussé). Preuves : captures avant /
  après identiques (`I:\cargo-cibles\essais-monde\avant_*.png`, `apres_*.png` ; la 1re capture « avant » de la ville
  est prise pendant le chargement des bâtiments, refaite : `avant_2_ville_charge.png`), clippy -D warnings + tests
  verts (mcf_monde avec et sans rendu : 18 réussis ; mcf_editor : 93). CI GitHub du moteur : cargo deny vert, Linux
  en cours à 1 h 15. **Fusionner quand vert**, puis ouvrir la PR de `orchestre/nuit-0612` (tableau E-19 / G-18 +
  § « Étape 3, partie 1 » de `docs/mcf-monde.md`, déjà poussée, worktree `G:\MCF-Engine-wt\soir3`), puis signal à
  Game, puis exe d'Aroun à refaire sur le PC (l'éditeur a changé) après le créneau de Game.
- **Jeu** : PR #51 relue OK. PR du jeu à fusionner par Aroun (CI GitHub du jeu bloquée par la facturation) : #39,
  #41 à #51. Game : G18 codé (branche `g13/banc` 40089754, jamais compilé), build local dans son créneau.
- **Demande d'Aroun (≈ 1 h), hélico H-5 (`mcf_vol`)** — mémoire `helico-pilotage-arma3` :
  1. **Rotor principal invisible en vol** : `rendu.rs` `tourner_rotors` cache les pales nettes au-dessus de
     `SEUIL_FLOU` (0,45) et montre seulement le disque flou du modèle, presque transparent. Piste : garder les pales
     nettes visibles (effet stroboscopique comme sur une vidéo) et rendre le disque plus opaque (alpha minimum
     forcé sur son matériau, ~0,3) ; vérifier à l'écran (`demo_helico`, skill mcf-essai-ecran).
  2. **Sons de l'hélico** (aucun) : profil hélico dans `mcf_core::son_mobilite` (turbine filtrée + battement des
     pales à la fréquence de passage + souffle) ; pas de note pure aiguë ni de saturation (retours sur la voiture).
  3. **Pilotage proche d'Arma 3 en mode standard** (vrilles, 360, backflips) : Aroun a vu ensuite les niveaux
     intermédiaire et réaliste, et a retiré la remarque sur l'assiette bornée (niveau assisté). Le niveau
     intermédiaire tourne à 1,5 rad/s en roulis et 1 rad/s en tangage (≈ 4 s par tour) : à relever (≈ 2,5 / 2 rad/s)
     si Aroun le trouve lent ; garder `tests/ressenti.rs` vert.
- **Demande d'Aroun (≈ 1 h 30), véhicules (E-15)** — mémoire `vehicule-etats-surface-retour` : saleté parfaite (ne
  pas changer) ; **usure = « taches posées »**, à refaire (ternissement, micro-rayures, arêtes, rouille en bas de
  caisse seulement) ; **salissure progressive** en roulant (très lente sur route, plus rapide hors route selon
  `mcf_monde::nature_sol` et la vitesse) ; **caméra libre en conduite** (détacher la caméra, curseurs utilisables,
  pour ses vidéos ; `conduite.rs` : suivi + retour derrière le véhicule). Compléter `docs/etats-surface.md` d'abord.
- **Demande d'Aroun (≈ 1 h 35), son de la voiture** : le souffle est toujours là dès qu'on accélère (exe du 05/12
  22 h 50, qui contient #99). Ce n'est pas un enregistrement : c'est le **bruit du moteur** de
  `mcf_core::son_mobilite` (bruit filtré dont le volume suit l'accélérateur). Action : retirer ce bruit lié à
  l'accélérateur (garder harmoniques d'allumage + grondement grave), écouter en hors écran (sortie WAV d'essai si
  elle existe) ; si la synthèse reste mauvaise, proposer des enregistrements CC0 (licence notée) au lieu de la synthèse.
- **Demande d'Aroun (≈ 1 h 45, redite), caméra** — mémoire `camera-vues-fps-3e` : vues **1re personne**, **3e
  personne proche / moyenne / éloignée** et **caméra libre**, à pied et en véhicule, une touche pour passer de l'une
  à l'autre. Décision Engine : **un seul module de caméra dans le moteur**, partagé par l'éditeur (`conduite.rs`) et
  le jeu (`rtl_jeu`, consigne à Game ensuite). 1re personne en véhicule : repère du siège conducteur dans le modèle
  (contrat à ajouter à `mcf-livraison-asset`), sinon déduit des dimensions de la fiche. Spec courte d'abord.
- **FAIT à 1 h 30** : #107 fusionnée (39cfdadd3), signal envoyé à Game. PR #108 (docs : tableau + spec) ouverte,
  CI en cours : fusionner quand verte.
- **Prochaine action Engine** : (a) fusionner #108 ; (b) module caméra (spec puis éditeur : 1re personne, 3e proche / moyenne / éloignée, libre) et souffle du moteur de la voiture (petits, très visibles pour Aroun), puis hélico points 1 et 2 (branche
  `vol/rotor-son` depuis origin/main), build sur le PC après le créneau de Game ; (c) E-15 usure refaite + salissure progressive ; (d) E-19 étape 3 partie 2
  (revêtement des routes + peinture dans `mcf_monde::rendu`, voir § « Étape 3, partie 1 » de la spec).
- Essais à l'écran : le pont distant lit `%LOCALAPPDATA%\MCF-Engine\remote\editeur.json`. Avec un profil isolé
  (`LOCALAPPDATA` changé pour l'essai), copier ce fichier vers `C:\Users\mcfam\AppData\Local\MCF-Engine\remote\`
  pour l'outil MCP, puis remettre l'ancien. Lancer la fenêtre en mode normal puis `SetWindowPos(HWND_BOTTOM)` :
  en mode réduit, Bevy ne charge pas la carte.

## 2026-12-06, 0 h 40 — Engine

- Pause d'Aroun finie à 0 h 31. **Équipe active : Engine + Game SEULEMENT** (jetons pour le jeu et le moteur ;
  tool character, carte, app-rtl, blender restent arrêtés, ne pas les relancer).
- Game : reprend la PR « véhicules de la scène près de l'apparition sur la carte », puis **C-2026-12-06-G18** = banc
  de charge PNJ + circulation dans rtl_jeu (`--banc pnj=N,vehicules=M`, paliers (0,0) à (100,25), 60 s, CSV temps
  d'image p50/p95/p99, mémoire). Banc complet à l'écran seulement avec l'accord d'Aroun.
- **Prochaine action Engine : mcf_monde étape 3** (feature `rendu` : terrain + routes par blocs, repris de
  `mcf_editor/src/conception/scene.rs` (907 lignes : `reconstruire`, `morceaux_terrain`, `maillage_morceau*`,
  `construire_morceau`, `teinte_terrain`) et `terrain_fin.rs` (219 lignes)). Spec : `docs/mcf-monde.md` § « API
  rendu » et § « Étapes ». Deux clients : l'éditeur (couche 3D, captures avant / après identiques) et le jeu (rtl_jeu
  dessine encore un plan de 2 000 m ; prérequis du banc G18). Bien délimiter : relief nivelé + revêtement des routes
  (shaders `materiau_meteo`, `sol_peint`) = `mcf_monde` ; Plan stylisé, courbes de niveau, voile = éditeur.
- mcf-build (4090) : crédits finis vers 0 h 50 (1 h 55 si Aroun coupe la 5090). Ensuite compiler sur le PC, -j 4,
  un seul build lourd (vérifier Get-Process cargo,rustc ; Game compile aussi).

## Nuit du 2026-12-05 (≈ 23 h 40) — Engine — À LIRE EN PREMIER

- Terminaux plantés, relancés par Aroun. Game relancé ; tool character laissé arrêté (demande d'Aroun) ; carte arrêtée.
- **Report C5/C6 FAIT dans l'original** (demande d'Aroun : « incorpore la carte que l'agent a améliorée ») : éditeur
  fermé, sauvegarde `I:\Aa_MCF_Studio\sauvegardes-cartes\cartes_2026-12-05_2327_avant_report_c5c6` (15 654 fichiers,
  = original). Fusion à trois (base = sauvegarde 1525_avant_prop8, relief de base = travail\prop8_codes.npy) :
  92 tuiles, 0 recouvrement avec Aroun ; 8f5b et 74dc remplacés, chaîne 98121d -> ac46fb supprimée (102 tronçons,
  87 nœuds, 0 orphelin) ; pente_max voie_rapide 0,06, ruelle 0,14. Relu : 0 écart. Script :
  scratchpad de la session (`reporter.py`, recopié dans I:\Aa_MCF_Studio\orchestre\carte\pentes\c6
eporter_engine.py).
  PAS essayé à l'écran. Centre d'Alavak (60 bâtiments + 180 décors) NON reporté (décision prop8 maintenue).
- **PR du jeu #49** `carte/etat-2026-12-05` : tout `carte/` (prop7, prop8, report, travail d'Aroun), commit fait par un
  index séparé (aucun checkout dans le dépôt de Game). Fusion : Aroun (outil d'Engine refusé sur le jeu).
- Exe du moteur : déjà à jour (main f556b7d78 = build de 22 h 50 + une doc).
- **Exe du jeu FAIT (G17)** : base #48 5599238 + moteur f556b7d78 ; rtl_jeu 393e6d2b…, rtl_serveur 276353eb… ;
  lancer.ps1 : RTL_CARTE = carte vivante d'Aroun (lecture seule), option -SansCarte. Essai hors écran : carte chargée
  en 2,8 s (serveur) / 3,2 s (client), pseudo accepté. Défauts : l'Aurex reste en (0, 66, 0), à 13,9 km de
  l'apparition (E inutilisable sur la carte) → accord donné à Game pour une petite PR après le saut ; sol dessiné
  = plan de 2 000 m tant que mcf_monde étape 3 manque (Engine). #42 hors exe (conflits collision.rs, lib.rs,
  monde_physique.rs).
- Jeu : PR #50 (saut, protocole v9, 0,9 m / 0,87 s, provisoire, Q-A8) ; Game fait ensuite la PR « véhicules près de
  l'apparition sur la carte », puis s'arrête. PR du jeu à fusionner par Aroun : #39, #41 à #50 (#49 = carte).
- Prochaine action (avant la demande ci-dessous) : relire le compte rendu G17 ; puis E-19 suite (`mcf_monde` étape 3), voir plus bas.
- **DEMANDE D'AROUN POUR LA SESSION SUIVANTE (prioritaire)** : banc de charge **dans le jeu** (pas dans l'éditeur, qui
  calcule plus) : quelques PNJ sur la vraie carte + un peu de circulation, en réutilisant le même véhicule et le même
  PNJ plusieurs fois. But : voir comment le moteur tient (images/s, temps CPU/GPU, physique des véhicules et des
  PNJ autour du joueur), avec la vraie perception du joueur. À cadrer : qui code quoi (PNJ / circulation côté jeu =
  Game ; manques moteur = Engine), nombre de PNJ et de véhicules par palier, mesures brutes par palier.

## Soir du 2026-12-05 (≈ 23 h) — Engine — À LIRE EN PREMIER

- **#103, #104, #105 FUSIONNÉES** (main 9827ab4bd). Aucun conflit (ligne Tab de camera.rs : `edition.navigation ||
  edition.vol` gardé). Signal « calques corrigés » envoyé à Game.
- **Exe d'Aroun REFAIT** à 22 h 50 sur main 9827ab4bd (4090, 1 min 05 s), SHA 0884371b…, sauvegarde « MCF Engine avant
  vol camera calques 2026-12-05-224951.exe ». Pas essayé à l'écran.
- PR tableau : `orchestre/soir-3` (worktree G:/MCF-Engine-wt/soir3) = E-12 étape 3, E-18, E-19 partie 1 faits.
  Fusionner si verte.
- Équipe :
  - Game : PR du jeu #46 (G13 étape 3, interactions serveur) ; valeurs G-43 acceptées comme provisoires ; étape 4
    (voiture sur E) accordée, en cours (CI équivalente sur mcf-build). Peut activer RTL_CARTE. PR du jeu #39, #41 à
    #46 : fusion par Aroun.
  - carte : C5 FAITE sur la copie (5 tronçons sous le seuil, planches dans I:\Aa_MCF_Studio\orchestre\carte\pentes\).
    Décisions : seuils C5 dans profils.*.pente_max au report ; raccord du port 8f5b = rampe côtière ≤ 6 % (~800 m),
    pas de pont ; 74dc = bout de l'impasse sur le plateau. C6 = ces deux points, session carte suivante. Report dans
    l'original : un lot, par Engine, après validation d'Aroun, éditeur fermé.
- **Prochaine action : E-19 suite = `mcf_monde` étape 3** (feature `rendu` : terrain + routes par blocs, repris de
  `conception/scene.rs` (fn `reconstruire`, `maillage_morceau*`, `construire_morceau`) et `terrain_fin.rs`) ; l'éditeur
  l'utilise pour sa 3D ; captures avant / après identiques. Les routes sont dans le maillage du terrain (relief nivelé
  + revêtement par shader `materiau_meteo` / `sol_peint`) : bien délimiter ce qui part dans `mcf_monde` (3D) et ce qui
  reste dans l'éditeur (Plan, courbes de niveau, voile). Ensuite `empreinte_contenu`, `marqueurs`.

## Soir du 2026-12-05 (≈ 22 h 40) — Engine

- **#102 FUSIONNÉE** (7cd55db2c, E-12 étape 2). Trois PR ouvertes, CI en cours à 22 h 35 :
  - **#103** `vol/e12-modele-editeur` (worktree G:/MCF-Engine-wt/vol) = E-12 étape 3 : `mcf_vol::rendu` (rotors nets /
    flous, feux, disque flou sans ombre, LOD 1-4 cachés), `mcf_vol::entree`, `FeuxVol`, `demo_helico --modele`, éditeur
    `conception/pilotage.rs` (Maj+V, bouton « 🚁 Piloter », tableau de bord, R reposer), pont distant `piloter` /
    `quitter_conduite`. 1re CI rouge (Cargo.lock) corrigée. Critère de fin ATTEINT : H-5 piloté dans l'éditeur, captures
    `I:\cargo-cibles\essais-vol\ed2_*.png`. Tableau E-12 / E-18 / E-19 mis à jour dans cette PR.
  - **#104** `editeur/camera-eden` (worktree G:/MCF-Engine-wt/camera) = E-18, demande d'Aroun (caméra façon Eden) :
    clic droit = regarder sur place, Alt+clic droit = autour du point visé, molette vers le point visé jusqu'à 30 cm,
    ZQSD à la vitesse de la hauteur (Maj ×4, Alt ×¼). Souris NON essayée hors écran : Aroun doit l'essayer.
  - **#105** `carte/calques-absents` (worktree G:/MCF-Engine-wt/calques) = E-19 partie 1 : image de calque absente =
    calque mis à part (`Carte::references_absentes`), gardé à l'enregistrement. Après fusion : signal « calques
    corrigés » à Game (il active RTL_CARTE).
- Prochaine action : fusionner #104, #105, #103 quand vertes (conflit possible dans camera.rs entre #103 et #104 :
  ligne Tab de `raccourcis_vues`), refaire l'exe d'Aroun sur main (procédure 4090, mémoire editeur-exe-aroun ; éditeur
  d'Aroun fermé seulement), puis E-19 suite : `mcf_monde` étape 3 (rendu du terrain et des routes), `empreinte_contenu`,
  `marqueurs` ; ensuite étapes 2 et 4 (bâti).
- Essais hors écran : exe croisés dans I:\cargo-cibles\essais-vol (copie de carte `carte`, profil `local`). Jonction
  créée : G:\home\ubuntu\engine-builds\engine\agents\src\mcf\crates\mcf_editor → G:\MCF-Engine-wt\vol\mcf\crates\mcf_editor
  (CARGO_MANIFEST_DIR des exe construits dans agents/).
- Équipe : Game = G13 étape 3 (système E, option A) en cours ; PR du jeu #42, #43, #44 (G13), #45 (fiche de vol H-5,
  SHA identique) : fusion refusée par l'outil d'Engine → Aroun. carte = C5 (pentes des routes, 5 tronçons sur la copie ;
  montagne sculptée par Aroun au sud du centre, NON copiée). tool character = attend l'accord d'Aroun pour Blender -b.
- À REMONTER À AROUN (regroupé) : facturation des Actions du jeu ; fusion des PR #42 à #45 du jeu ; accord Blender -b ;
  essayer la nouvelle caméra (#104) et Maj+V.

## Soir du 2026-12-05 (≈ 21 h 50) — Engine

- Aroun : « on dispose d'un hélico maintenant, fais le vol dans le moteur ». Spec #75 FUSIONNÉE. **PR #102**
  `vol/e12-noyau-helico` (worktree G:/MCF-Engine-wt/vol) = E-12 étape 2 : crate `mcf_vol` (corps 6 DDL, rotor
  Froude/Glauert, H-5, aides 3 niveaux, fiche stricte, plugin ECS sur SolVehicules), 9 tests de ressenti § 8 TOUS
  verts (mesures dans la PR), demo_helico (blocs, --auto). Fiche H-5 réglée à 340 kW (spec : 280) : à dire.
  CI en cours → fusionner si verte. Ensuite **étape 3** : glb du H-5 (G:\MCF-Remember-this-life\assets\vehicules\
  aurex_h5_sparrow\), rotors net/flou (ROTOR_PRINCIPAL(_FLOU), ROTOR_QUEUE(_FLOU)), feux, mode Piloter dans
  l'éditeur (comme conduite.rs), caméra de poursuite, tableau de bord, fiche aurex_h5_sparrow.vol.json (dépôt du jeu → Game).
- #100 (E-15 S1) et #101 (tableau) FUSIONNÉES. Exe d'Aroun REFAIT à 21 h 45 sur main c9d903e1a, SHA 3176a3ea…,
  sauvegarde « MCF Engine avant etats de surface ». Pas essayé à l'écran.
- PIÈGE exe : `git archive | ssh tar` dans PowerShell abîme l'archive → écrire le tar dans un fichier, scp, puis tar -x.
- À REMONTER À AROUN (regroupé) : (1) CI GitHub du jeu bloquée par la facturation (« payments have failed / spending
  limit ») ; (2) fusion de #42 et #43 du jeu refusée par l'outil d'Engine (CI équivalente verte sur mcf-build, sorties
  brutes en commentaire) ; (3) accord pour Blender -b de tool character (mémoire à 3,6 Go libres, seuil 4 Go).
- Équipe : carte attend (C-4 close). Game fait sa passation. tool character : points 1 et 4 codés (52dd0aa wip),
  attend mémoire / accord d'Aroun, pas de Blender.
- Tableau : ligne E-12 à mettre à jour (étape 2 en revue #102) dans la prochaine PR de tableau.

## Soir du 2026-12-05 (≈ 21 h 30) — Engine

- #99 FUSIONNÉE (a540eb83a). Exe d'Aroun = déjà avec #99 (SHA cf916821…). Éditeur d'Aroun OUVERT (PID 420240) à 21 h 15.
- PR #100 `vehicule/etats-surface-s1` (worktree G:/MCF-Engine-wt/etats-s1) = E-15 S1. Shader lancé et réglé en 3 essais
  (captures + summary.csv dans I:\Aa_MCF_Studio\orchestre\agents-engine\etats-surface\). Coût GPU sous le bruit.
  1re CI rouge (fmt) → corrigé 0e12624a2, CI relancée → fusionner si verte, puis refaire l'exe d'Aroun (éditeur
  fermé seulement). Démo : `demo_effets --scenario vitrine --salete x --usure y`, exe croisé dans I:\cargo-cibles\essais-etats.
- PR #101 `orchestre/soir-2` = tableau à jour → fusionner si verte.
- Équipe :
  - carte : C-4 CLOSE sur la copie (9 rues, 180 objets). Report = un seul lot bâtiments du centre + décor, après
    validation d'Aroun, éditeur fermé, par Engine. Liste dans I:\Aa_MCF_Studio\orchestre\carte\PASSATION.md. carte attend.
  - tool character : verdict C-T8b envoyé (z-fighting cheveux refusé → écart aléatoire ; point bas ≤ 1 cm pose de
    repos ; taille bornée ; push + PR accordés après ces 3 points). Relecture sécu de feat/cheveux-cartes faite (OK).
    Reste à Engine : ouvrir le glb corrigé dans l'éditeur (pas dans celui d'Aroun).
  - Game : C-G15 envoyée. CI du jeu refusée par GitHub (« payments have failed / spending limit ») de 19 h 06 à
    19 h 53 UTC ; CI du moteur OK à 20 h 14. Si le refus revient : sortie brute mcf-build en commentaire, puis fusion.
    Facturation = décision d'Aroun (lui dire une fois).
- Ensuite : E-16 étape 2 (bordure 3D 12-15 cm + collision).
- Build : `ssh mcf-build` + `~/engine-builds/engine/agents/lancer.sh engine-etats <cmd>` (archive
  archives/engine-etats.tar.gz = `git archive HEAD -- . ':(exclude)assets'`, 54 Mo). 20 s en incrémental.
  PIÈGE PowerShell : ne pas nommer une fonction `R` (alias d'Invoke-History).

## Soir du 2026-12-05 (≈ 21 h) — Engine

- Fusionnées : #96 (son, chocs, promenade), #97 (spec E-15), #98 (trottoirs peints E-16 étape 1 + tableau).
- PR #99 `vehicule/son-sifflement` (worktree G:/MCF-Engine-wt/son2) : sifflement à l'accélération (3e retour d'Aroun).
  Aigus > 2 kHz ÷ 4 pied au plancher. CI en cours → fusionner. Exe d'Aroun DÉJÀ refait avec (main 3a012604a + #99),
  SHA cf916821…, remplacé à 21 h. Non écouté.
- E-15 S1 brouillon : branche `vehicule/etats-surface-s1` (worktree G:/MCF-Engine-wt/etats-s1), commit local non poussé.
  `mcf_vehicule/src/surface.rs` + `surface.wesl` : ExtendedMaterial partagé, état dans le MeshTag (6 bits saleté,
  6 bits usure, hauteur en cm). Curseurs Saleté/Usure dans la fenêtre Conduite. Clippy + test OK sur le serveur.
  Shader JAMAIS lancé : prochaine action = options `--salete/--usure` dans `examples/demo_effets.rs`, build croisé
  Windows sur le serveur, capture hors écran (skill mcf-essai-ecran), corriger, puis PR. Rebaser sur main avant.
- Équipe : carte = rues 7 à 9 sur la copie puis arrêt (report dans l'original par Engine seulement, éditeur fermé).
  Game = #42 RTL (pousse quand vert) + #43 menu (capture à venir) → relire/fusionner. tool character = T-8 atelier
  Création fait, lot Blender -b tué par manque de mémoire : attend l'accord d'Aroun ; glb livré dans
  %LOCALAPPDATA%\MCF-Character-Studio\livraison\perso_7ea_04\ (à ouvrir dans l'éditeur). Blender PID 322336 = Aroun.
- Pièges : PC à 45-51 Go engagés sur 54 : compiler sur mcf-build (`agents/lancer.sh`, archive de l'arbre complet sans
  `assets`, sinon la crate `bevy` manque). 16 exe de sauvegarde dans G:\MCF-Engine-exe\…\mcf_editor (2,2 Go).

## Soir du 2026-12-05 (≈ 20 h 30) — À LIRE EN PREMIER
Orchestre relancé par Aroun : Game, carte, tool character. Consignes : G14 (collisions), C-4 (décor d'Alavak),
T8 (persos + cheveux, tissu ARRÊTÉ). Tableau mis à jour dans la PR #96.
- PR #96 (`vehicule/son-et-chocs`) : E-13 son (roulement continu, crissement rare, limiteur linéaire), E-14 chocs
  (butées + caisse amorties au critique, sonde 0,5 m ; tests/chocs.rs), promenade (herbes = VEGETATION_BASSE de
  mcf_carte, dalle des bâtiments, portes E si extras de mouvement). CI en cours à 20 h 30 → FUSIONNER si verte.
- PR #95 (fumée, poussière) FUSIONNÉE (8c9dbeec3). PR #97 = spec E-15 (états de surface) : relire, fusionner.
- Jeu : #40 fusionnée (recul < 1 cm). Plan G13 validé (Q1 pseudo au serveur v6, Q2 apparition près du pâté
  d'Aroun dans l'original, Q3 porte de maison_a). Capture G12 candidate : à montrer à Aroun avant Discord.
- carte : rue 1 validée (copie seulement) ; jusqu'à 3 rues puis compte rendu. Original d'Aroun intouché.
- FAIT 20 h 40 : #96 fusionnée (7faeac62f), exe d'Aroun refait sur la 4090 et remplacé (SHA d1bd44e8…), non essayé
  à l'écran. PR #98 = trottoirs peints (E-16 étape 1) + tableau ; PR #97 = spec E-15. Prochaine action : fusionner
  #97 et #98 quand vertes, refaire l'exe, puis E-16 étape 2 (bordure 3D + collision) ou E-15 S1.
- Assets à faire par blender (en congé) : extras d'ouvrant sur 11 immeubles, -col des 2 maisons « panics »,
  doublon Cite_Tour_Door_01-col ; objets manquants de carte (C4 COMPTE_RENDU.md).

## Fin de session du 2026-12-05 (≈ 16 h 40) — À LIRE EN PREMIER
Aroun a fait ARRÊTER les 5 sous-agents moteur (trop de jetons, rien de visible). Règle : au plus 1 sous-agent, tâche
courte ; refaire l'exe d'Aroun après chaque fusion visible (mémoire agents-paralleles-refuses).

### Fusionné aujourd'hui (moteur, main)
#84 ambiance A1 ; #90 tableau ; #91 souffle constant en voiture supprimé ; #92 aimant coupé au mm (seuil caché de 5 cm,
rayon f64, Maj = mouvement fin) ; #93 mer : pluie ≠ tempête, force de tempête réglable (creux 12,2 m mesuré à force 1),
coque du navire tenue dans les creux ; #94 voiles animées (déploiement, gonflement, faseyement).
ATTENTION : #93 et #94 fusionnées AVANT la fin de leur CI (gh --auto fusionne tout de suite : auto-merge désactivé sur le
dépôt). CI de main (run sur la fusion de #84) à vérifier en premier ; corriger si rouge.
**L'exe d'Aroun N'EST PAS refait** : il ne voit encore aucun de ces correctifs. Prochaine action n° 1.

### Ouvert / non fini (branches poussées, rien de perdu)
- #95 fumée de burn, air chaud au-dessus du capot, poussière selon sol et vitesse : main fusionnée dedans (sans conflit
  selon l'agent), CI à revoir, puis fusion. Captures : I:\Aa_MCF_Studio\orchestre\agents-engine\vehicule-effets\.
- meteo/ciel-orage (2 commits, agent arrêté sans compte rendu) : halo sur ciel d'orage, gouttes à l'écran, éclairs +
  tonnerre. État inconnu : relire avant tout.
- meteo/creux-visibles (2 commits) : rendre les gros creux visibles à l'œil (pas fini).
- navire/toile-ecoutes (4 commits) : toile moins régulière, écoutes qui suivent la voile (pas fini, pas de PR).
- monde/etape-2 : collisions bâti (E-2), brouillon NON compilé (geometrie.rs, gjk.rs). Nécessaire à la démo de Game (G13).
- Worktrees des agents : G:\MCF-Engine\.claude\worktrees\agent-* (tout est commité et poussé ; à supprimer après relecture).

### Équipe (consignes en cours)
- Game : #40 recul (0 ms en jeu : 1,8 / 0,9 / 2,5 cm ; 100 ms à mesurer avec l'essai auto) ; #41 fiches des 20 objets
  d'Alavak ; G13 (demande d'Aroun) : menu de connexion SANS mot de passe (démo), vraie carte dans le jeu, 3 interactions E
  (voiture, distributeur de démo, porte) : plan attendu avant code. G12 : capture jeu pour Discord.
- carte : relief prop8 écrit dans l'original (sauvegardes cartes_2026-12-05_1312 et _1525_avant_prop8) ; centre d'Alavak
  (60 bât. brique) sur la copie seulement ; REMODELAGE.md (4 questions pour Aroun, réponses provisoires d'Engine 1-3) ;
  C3 : rapport des pentes de toute l'île + capture éditeur pour Discord. Commit de carte/ : au retour d'Aroun, branche à part.
- tool character : Studio #3, #4, #5 fusionnées ; perso_civil_h v3 (t-shirt MCF) dans l'éditeur et le jeu ; plan A
  (planche des coiffures) ; T7 capture Studio pour Discord. Wapaca : rien fusionné, questions à Aroun (droits, accès).
- app-rtl : #7 (SHA) puis #8 (icône) et #6 : attendent la CI (facturation). 2 APK debug sur le PC au prochain créneau.
- Discord avancement : captures dans I:\Aa_MCF_Studio\orchestre\discord\ (app-rtl prête ; éditeur, moteur, studio, jeu
  attendues) ; Engine relit puis envoie (mémoire discord-avancement). Capture « moteur » : à refaire par Engine (agent arrêté).

### En attente d'Aroun
Facturation GitHub (CI du jeu et d'app-rtl bloquées) ; runners auto-hébergés : `gh auth refresh -s admin:org` ou étiquettes ;
Wapaca (droits, accès en écriture, réponse) ; blender pour les 5 objets bloquants d'Alavak ; noms d'enseignes ; logo
MCF = œuvre d'Aroun (à confirmer) ; S24 branché.

### Serveur mcf-build
Disque : vidé (125 Go libres à 16 h 25). git + cargo-deny installés (outils/bin), cible wasm32 ajoutée. Ménage
automatique (cron) refusé par la permission : surveiller df à la main.

## Fin de session du 2026-12-05 (≈ 13 h 20) — À LIRE EN PREMIER
Règle d'Aroun (très agacé) : Engine DÉCIDE SEUL. À Aroun seulement : gestes physiques et ce que l'outil refuse,
regroupés en UNE demande. Fusions de PR : autorisées (`Bash(gh pr merge:*)` dans .claude/settings.local.json).

### Fait
- app-rtl #5 fusionnée ; #6 (M2 étape 1) en brouillon ; étape 2 (push sans contenu) codée, tests JVM verts.
- **#33 FUSIONNÉE dans main (b3c17e898, 13 h 40) MAIS NON DÉPLOYÉE** : la CI de main n'a pas démarré (facturation
  GitHub). Après réglage d'Aroun : relancer le run 47520951807 (gh run rerun), puis signal à Game (vérifier le VPS).
- (ancien) Jeu : #38, #36, #35, #34 fusionnées dans leurs bases ; #33 → main : tâche de fond qui attend la CI puis
  fusionne (déploiement VPS). À VÉRIFIER : `gh pr view 33 -R MCF-Studio/MCF-Remember-this-life`. Si fusionnée :
  donner à Game le signal « vérifie le VPS » (santé, ticks, journaux, sha) puis mesure du recul à la descente (≤ 10 cm).
- E-9 A1 : commit 602fcec7f poussé (PR #84 brouillon) : spots convertis (`lumens_spot`), 4 pièges Bevy dans
  ambiance.md. Reste : captures S1/S2 × 3 tonemaps, `--mesure` seul sur le PC, sortir #84 du brouillon, montrer.
- Relief prop7 : OUI donné par Engine. Copie écrite et contrôlée (0 écart, côtes inchangées, voie rapide > 5 % :
  17,0 → 7,7 km), 9 captures avant/après dans I:\Aa_MCF_Studio\orchestre\carte\captures\, sauvegarde
  cartes_2026-12-05_1312. RESTE : feu vert déjà donné → carte écrit l'original (appliquer.py --ecrire --original,
  ~4 min, éditeur d'Aroun fermé).
- app-rtl : #6 brouillon (étapes 1 et 2), CI à revérifier ; essai S24 = APK à refaire sur ec904be.
- Toutes les sessions arrêtées sur ordre d'Aroun (≈ 13 h 25) ; RELAIS ARRÊTÉ (PID 458444) : le relancer avec
  relancer-equipe.ps1 à la reprise. Engine compile les exe sur la 4090.
- PR #89 (brouillon, worktree G:\MCF-Engine-wt\carte-pentes) : pont provisoire au-dessus de la mer. NON TESTÉE :
  `cargo test -p mcf_carte` sur mcf-build d'abord. Reste : exemple CLI `rapport_pentes` (km trop raides par classe,
  liste des portions ; demande de carte), essai sur une copie de la carte.
- Serveur 4090 : mingw-w64 + cible x86_64-pc-windows-gnu installés (exe Windows compilés dessus, demande d'Aroun).
- Studio T-C phase 1 : 10 persos, planche OK. Décisions : licences en registre, PR autorisée, phase 2 = coiffures
  « casque » (afro01, short02 blanc, bob02) à remplacer.

### À regrouper pour Aroun (une seule demande)
1. Changement VPS des sauvegardes du bot (Game) : `powershell -NoProfile -ExecutionPolicy Bypass -File
   "I:\Aa_MCF_Studio\sauvegardes-vps\outils\changement-bot\installer.ps1" -Mode installer` (dans la session Game).
2. Essai S24 d'app-rtl : téléphone déverrouillé et branché.



## Suite du 2026-12-05 (≈ 9 h) — À LIRE EN PREMIER
- #79 fusionnée, G:\MCF-Engine sur main. PR #80 (tableau : blender en congé) en fusion automatique.
- blender **en congé** (Aroun ; C-2026-12-05-B3, compte rendu reçu, aucun processus). Ne rien lui envoyer sans Aroun.
- tool character : B épaules acceptée ; piste C (deltoïde, mannequin.rs dégelé) donnée, code SANS build (C-2026-12-05-T3).
- Game : build des tests 4b (#36) TUÉ par manque de mémoire (3,6 Go libres ; éditeur d'Aroun ≈ 6 Go privés). Relance
  seulement avec l'accord d'Aroun, en -j 2. #35 (CI verte) et #36 sans fusion.
- Clé age : demandée par Aroun dans `I:\Aa_MCF_Studio\MCF RP` → absente (7 691 fichiers texte + 3 zip). Nom prévu par
  le modèle du bot : `cle-privee-sauvegardes.txt`, sur le poste de qui l'a générée.

## Reprise du 2026-12-05 (≈ 8 h, après le plantage de 6 h 45)

### Cause des plantages (mesurée)
Mémoire ENGAGÉE à 47,7 / 59,4 Go (pas la RAM libre). Arrêtés : MySQL + MariaDB (services, UAC accepté par Aroun),
mcf-tribe-whisper ; Blender redémarré. rust-analyzer part tout seul (greffon LSP) quand une session édite un .rs :
Aroun GARDE le greffon ; on demande à la session d'arrêter son rust-analyzer par PID avant un build. Mesure :
`Win32_PerfFormattedData_PerfOS_Memory` (CommittedBytes / CommitLimit). Builds : un seul à la fois, -j 4.

### Fait dans cette session
- Équipe relancée (5 sessions, blender comprise). Session renommée « Engine ».
- Fusionnées : moteur #76 (orchestre), #77 (roues motrices), #78 (tableau) ; Studio #2 ; app-rtl #4 (push FCM).
- **PR #79 moteur** (`vehicule/pilote-externe-etat`, G:\MCF-Engine est sur cette branche) : `PiloteExterne` +
  `Vehicule::etat_dynamique/restaurer` (demande de Game, B1 4a). Tests locaux verts. CI en cours → FUSIONNER, puis
  `git switch main` dans G:\MCF-Engine (Game compile contre ce dossier) et prévenir Game.
- **Exe d'Aroun refait** sur d88b7b490 (main, roues motrices #77) : SHA-256 126B0820950855FD88FD89E757A1FACCA53C455D89F54DE24646973BD746C919, 3 min 27 s à -j 3. Sauvegarde « MCF Engine avant roues motrices 2026-12-05-*.exe ».

### En attente d'Aroun (ne pas relancer)
- Jeu #33 puis #34 (CI verte / en cours) : fusion = déploiement VPS, la permission me la refuse.
- Pushs avec accord direct dans le volet : tool character (`feat/squelette-mixamo`), app-rtl (`m1/finitions`, + S24
  à brancher pour la capture de la barre d'état).
- Clé age (G-10) : expliquée à Aroun pour Joaquine ; proposé que Game lise la clé publique sur le VPS (pas de réponse).

### Agents (état à ~8 h)
- tool character : épaules. Poids b2747b7 (gain mesuré) + décision B d'Engine : clavicule en rotation relative au repos du clip (retarget.rs, comme les pieds), test de pente ≤ ~3°, test perso_civil_h, capture 0,21 s avant/après. PC LIBRE donné à 8 h 05.
- Game : #35 (4a) adaptée à #79, 4b écrite ; créneau APRÈS tool character (tests + essai à l'écran).
- blender : **LIVRAISON H-5 Sparrow reçue** (8 h 05) : `G:\MCF-Remember-this-life\assets\vehicules\aurex_h5_sparrow\aurex_h5_sparrow.glb`, SHA ed3ddcb1…, LOD0-4 = 37 331 / 19 936 / 9 166 / 2 866 / 672 tris, qa_check pass. Rapport `…\Aurex_H5_Sparrow\validation\rapport_production.md` (§ 7 : 9 choix à valider par Aroun). Reste à Engine : essai dans le moteur (LOD, portes, rotors), `.vehicule.json` + physique du vol (E-12, PR #75). Versionnage du dossier = Aroun/Game. blender : consigne B2 finie, en attente.
- app-rtl : M1 prêt (9 commits, clippy Android, A-18 + contrôle rustls dans ci.yml), attend Aroun.

### Prochaine action
1. CI #79 verte → `gh pr merge 79 --merge`, puis G:\MCF-Engine sur main, prévenir Game (sa CI #35 clone main).
2. Exe : FAIT (8 h 04). Après la fusion de #79, le refaire seulement si Aroun le demande.
3. Créneaux : tool character (en cours, épaules) → Game (tests 4a/4b + essai à l'écran). Garder un seul build à la fois.
## Reprise du 2026-12-05 (≈ 6 h 25, horloge du PC) — À LIRE EN PREMIER

### Fait
- **PR #72 fusionnée** (merge e339f5205) : E-2 `mcf_monde` étape 1 = fait.
- **Exe d'Aroun refait** sur e339f5205 : SHA-256 82C5012A5B58BCE8DDF5605A383431F2F3AD7A1940887EB2FB95573801C6D91A
  (source = final). Sauvegarde : `MCF Engine avant mcf_monde etape 1 2026-12-05-055023.exe`. Build release 2 min 30 s.
- **Conduite essayée** sur l'exe refait (copie de carte, `--remote-lecture-seule`, touches par PostMessage, script
  `touche.ps1` du scratchpad) : V pose l'Aurex au nœud (7 546, −9 051) de l'île NE ; 43 km/h en 2e puis 53 km/h en
  3e sur l'herbe, virage à droite tenu, sortie propre (« Conduite terminée »). Mémoire du processus : 1,5 Go (pic 1,7).
  Copie de carte supprimée, éditeur fermé par son PID.
- **PR du jeu #25, #27, #28, #29, #30, #31 fusionnées** (relues : aucun secret, aucune IP ajoutée, capture d'Arma 3 sortie).
- **PR #73** (`docs/depot-assets`) : spec E-10 `mcf/docs/depot-assets.md` (R2 reco, SHA-256, manifeste dans git,
  outil `mcf-assets`, 3 niveaux) + tableau à jour. CI en cours.
- **PR #74** (`vehicule/sans-rendu`) : E-11, `tests/sans_rendu.rs` (600 pas identiques au bit près, égaux à la boucle
  directe, 74,03 m) + clippy `--no-default-features --lib` dans la CI. CI en cours. Résultat envoyé à Game.
- Game (relais des réponses d'Aroun) : **B1 « Conduire l'Aurex à deux » choisi** ; G-37/G-38/G-39 tranchés dans le
  doc 13 du jeu (branche `docs/reponses-aroun-g9`, PR à venir) ; réseau à 97 nœuds de `carte/reseau.json` voulu.
- **Créneau PC donné à Game** (6 h 15) pour l'essai 2-A à deux fenêtres : Engine ne lance aucun build lourd avant
  le message « PC LIBRE » de Game.

### Prochaine action
1. PR #73 et #74 : CI verte → fusionner (merge commit). Puis E-11 « fait » au tableau.
2. Attendre « PC LIBRE » de Game avant tout build lourd. Puis E-9 A1 (`demo_ambiance` + mesure GPU par passe).
3. Relire la PR de Game `docs/reponses-aroun-g9` quand elle arrive.
4. PR T5 du Studio quand elle arrive.

### En attente d'Aroun
- E-10 : fournisseur (R2 reco) et création du compte (§ 11 de la spec). Accord direct du push de tool character (T5).
  Message test Firebase (R-6). Distant MCF-Tissu. G-10 (clé age) en pause : ne plus en parler.

### Pièges
- Branche locale du moteur : `docs/depot-assets`. `todo.md` modifié = fichier d'Aroun, ne pas commiter.
- Une branche créée par `git switch -c X origin/main` suit `origin/main` : pousser avec `git push -u origin X`.

## Reprise du 2026-12-05 (≈ 5 h 50, horloge du PC)

### Fait
- **E-2 `mcf_monde` étape 1** : branche `monde/etape-1`, **PR #72** ouverte (4 commits, CI en cours à 5 h 45).
  Crate `mcf/crates/mcf_monde` (sol affiché, normale, eau mer + rivières, `nature_sol` codes stables + Dalles=12,
  PierreQuai=13, adhérence, blocs, Id uniques entre collections, `correspondance()`, `SolMonde` feature `vehicule`).
  `mcf_carte` : `Derive::terrain` en `Arc<Relief>`, `derive_a_jour()`, clé JSON en double refusée, format
  `correspondances.json`. Conduite de l'éditeur sur `SolMonde`. Tests : mcf_carte 122, mcf_monde 11 (+1 ignoré),
  clippy propre (éditeur avec `remote` compris). Mesure carte du jeu (dev) : ouvrir 128 s (existant), monde 68 ms,
  0,27 µs par requête. Détail : `mcf/docs/mcf-monde.md` § « Étape 1 ».
- Revue de sécurité automatique : boucles des correspondances quadratiques → corrigé (temps linéaire, test 200 000).
- Consignes envoyées : **C-2026-12-05-G8** à Game (G-10 en pause, Aroun ne veut plus entendre parler de la clé ;
  sortir `aurex_s9r.glb` de git, Q-A1..A5, plan île NE, docs). **C-2026-12-05-B2** à blender (Hummingbird / MD 500E
  = référence de cotes seulement ; p3d binarisé, pas de débinariseur ; blockout v2 aux cotes 7,28 m / rotor 8,05 m ;
  stabilisateur oui, 2 + 2 pales ; feux : 1 matériau par feu, hors plafond de 8).
- Demande d'Aroun notée **E-10** : point de téléchargement des assets hors git (spec d'abord, coût à faire valider).

### Prochaine action
1. PR #72 : CI verte → fusionner (merge commit), mettre E-2 « fait » au tableau, refaire l'exe d'Aroun (skill
   chef § 6), essai de la conduite (adhérence de l'herbe 0,55, plus de fenêtre de terrain).
2. Relire et fusionner les PR du jeu, empilées : #25 (base main) → #27 → #28 et #29. R1-R6 de #25 restent « à
   valider par Aroun » dans le texte.
3. E-10 : écrire `mcf/docs/depot-assets.md` (permissions, menaces, R2/S3, manifeste SHA-256, URL signées, licences).
4. E-9 A1 (`demo_ambiance`). 5. PR T5 du Studio quand elle arrive.

### Pièges
- Le message du commit cd7d8a75d commence par un BOM (amend + push forcé refusés par le classifieur : laisser).
- `[IO.File]` ne suit pas le dossier courant de PowerShell : chemins absolus. Messages de commit : fichier
  `-F` sans BOM.

## Reprise du 2026-12-05 (≈ 6 h 30)

### Fait
- **PR #1 du Studio fusionnée** (merge b2b9623) après une relecture en 3 zones (cœur, API + Tauri, front) et des tests
  sur la tête dc48f5f : drapeo-core 105, mcf-studio-api 48, vitest 39, vue-tsc 0. Commentaire de relecture sur la PR.
  Défauts → consigne **C-2026-12-05-T5** (tool character l'a commencée, branche `fix/relecture-pr1`). Push de T5 :
  la permission de la session tool character le refuse, il faut l'accord direct d'Aroun dans ce volet.
- **Discord du jeu** (demande d'Aroun) : consigne C-2026-12-05-G7 à Game. Webhook dans
  `I:\Aa_MCF_Studio\orchestre\secrets\discord-game.webhook` (hors git). Message 1 envoyé, texte et image vus par Aroun.
  Permanent : un message par étape terminée.
- **Nouvelle session `blender`** (hélicoptère Aurex H-5 Sparrow). Engine décide, Game répond pour le gameplay.
  Contrat écrit : `convention-vehicules.md` § 8 (PR #71). Le moteur ne lit pas encore ces noms (support hélicoptère
  à faire dans `mcf_vehicule`).
- PR moteur #70 (tableau) et #71 fusionnées ; main = 0d37efa05.
- tool character : A7 fini (semelles 0,0 mm sur 5 clips, genou d'idle_crouching 4,4 cm sous le sol, à noter).

### Prochaine action
1. **E-2 `mcf_monde` étape 1** (`mcf/docs/mcf-monde.md`) : sol, `nature_sol`, Id stables.
2. E-9 A1 (`demo_ambiance`). 3. Relire la PR T5 du Studio quand elle arrive.

### Points ouverts
- Dépendance `path = "../../../MCF-Tissu"` du Studio : aucun clone propre ne compile, pas de CI possible. MCF-Tissu
  n'a pas de distant. Décision à prendre (dépôt distant privé pour MCF-Tissu ?).
- Session inconnue `mcf-character-studio-ab` vue dans ListAgents à 6 h : demander à Aroun.

## Reprise du 2026-12-05 (≈ 5 h 15)

### Fait
- Exe d'Aroun refait sur 9feec7f3b (contient #67), SHA-256 `45800260…8889F9A` vérifié ; ancien exe gardé
  (`MCF Engine avant nuages sans liseré 2026-12-05-*.exe`).
- PR #68 (spec morceaux) et #69 (tableau + spec ambiance) fusionnées ; main = bd127a45c. PR #3 d'app-rtl (FLAG_SECURE) fusionnée.
- Discord (demande d'Aroun) : message de présentation du moteur + capture `demo_navire` envoyé par webhook,
  texte validé par Aroun (« go »). Id du message 1578610982098567360. L'URL du webhook n'est écrite nulle part.
- **Décision d'Aroun : l'ambiance est de premier rang** (lumière, particules, flammes, ville de nuit, feu de camp).
  Spec `mcf/docs/ambiance.md`, chantier E-9, mémoire `ambiance-premier-rang`.
- Consignes : app-rtl C-2026-12-05-R6 (push FCM, plugin maison accepté, message test envoyé par Aroun dans la
  console Firebase — procédure donnée à Aroun) ; Game G5 puis G6 faites (PR du jeu #27 docs, #28 besoins E-5) ;
  tool character : décisions A7 (semelles = décalage constant par clip qui garde la relation au sol du clip source ;
  t-shirt bras levés → critère de T-B, asset du jeu pas corrigé à la main).
- Nouveau chantier E-8 : outil pont dans `mcf_carte` (île nord-est de Game).

### Prochaine action
1. **Relire la PR #1 du Studio** (`MCF-Studio/MCF-Character-Studio`, `feat/character-morphology`, 21 588 lignes,
   138 fichiers, sans CI, ouverte depuis le 2026-12-02). `feat/squelette-mixamo` part de cette branche
   (26 commits de plus). Relecture par zone ; ajouter une CI légère si possible ; fusionner, puis la branche suivante.
2. E-2 `mcf_monde` étape 1, puis E-9 A1 (`demo_ambiance` S1 feu de camp + S2 rue de nuit, mesure GPU par passe).
3. Répondre aux questions de Game : Q-E1 à Q-E13 (doc 21 du jeu, E-6) et Q-E1 à Q-E15 (doc 22, E-5) au début de ces chantiers.
4. PR du jeu : #25 attend Aroun (R1-R6) ; puis #27 ; puis #28 (petit conflit PASSATION / 00_INDEX, Game le résout).

### En attente
Clé age (Joaquine dort ; G-10) ; validation R1-R6 et G-22 à G-34 par Aroun ; message test Firebase par Aroun ;
accord direct d'Aroun pour le push du Studio (volet tool character).

## Reprise du 2026-12-05 (≈ 4 h 30)

Plantage des terminaux à 2 h 04 : équipe relancée (skill `mcf-orchestre-terminaux`, script
`mcf/tools/orchestre/relancer-equipe.ps1`, relais protégé contre les erreurs, PR #66 fusionnée). Session nommée `Engine`.

### Fait cette nuit
- **E-7 nuages, PR #67 fusionnée** : passe `nuages_agrandissement.wesl` (bilatéral par la profondeur), plus de liseré
  autour des voiles (captures avant / après dans `demo_navire`, qui a maintenant les nuages ; `MCF_NUAGES=0` : sans).
  Piège : WESL = `@if(MULTISAMPLED)` / `@else`, jamais `#ifdef` (shader refusé = nuages invisibles, sans erreur de build).
  Coût GPU de la passe : non mesuré.
- PR #68 ouverte (docs) : `morceaux` facultatif, non vide seulement pour `cassable` + tableau. À fusionner (CI).
- app-rtl : PR #1 et #2 fusionnées (CI, A-17 TLS validé sur S24). Game : PR #26 du jeu (catalogue décor, 52 types) fusionnée ;
  site PR #58 (copie des sauvegardes tirée par le PC d'Aroun) fusionnée, copie quotidienne 9 h 30 active.
- Permissions données sur demande d'Aroun (fichiers `.claude/settings.local.json` ignorés par git) : Game =
  `gh workflow run deploy.yml` ; Studio = deux push exacts + `gh pr create` (tool character attend quand même l'accord
  DIRECT d'Aroun dans son volet, c'est correct).

### Prochaine action
1. **Exe d'Aroun à refaire** sur main (contient #67) quand aucun build ne tourne (app-rtl fait un APK release) ;
   recette `mcf-chef-orchestre` § 6, ne pas remplacer l'exe s'il est ouvert.
2. Fusionner PR #68 quand la CI est verte.
3. Attendre : clé age (ticket #59 du site, Joaquine ; « Jeff » = Joaquine), accord d'Aroun pour le push du Studio,
   validation de la PR #25 du jeu et des règles R1-R6.
4. Suite moteur : E-2 `mcf_monde` étape 1, puis E-4 / E-5 / E-6.

### Pièges
- Relais « mort » à tort : une liste de processus mêlée à d'autres sorties était vide. Vérifier avec `Get-CimInstance Win32_Process … relais.ps1` lancé seul.
- Python en heredoc : les barres obliques inverses des chemins Windows (r, t, nombres) deviennent des caractères de contrôle ; utiliser `chr(92)`.
- Branche de travail courante : `docs/objets-morceaux` (fichiers d'Aroun non commités : `todo.md`, `relief/`, sauvegardes
  de cartes ; ses essais d'UI sont rangés dans `I:\Aa_MCF_Studio\sauvegardes-essais-ui\2026-12-05`).

## Reprise du 2026-12-03 (≈ 20 h 45, après plantage du terminal)

- **PR #58 fusionnée** (CI verte). Dépôt local revenu sur `main` (aaf534db9).
- **Carte déménagée** : `G:\MCF-Remember-this-life\carte` identique à l'ancienne (16 997 fichiers, MD5 vérifiés).
  Raccourcis Bureau basculés dessus. Ancien dossier renommé (pas supprimé) :
  `mcf/cartes_ancienne_avant-demenagement_2026-12-03` → à supprimer seulement sur confirmation d'Aroun.
  Ouverture vérifiée (exe, lecture seule) : 16 533 bâtiments, 3 513 tronçons.
- Côté jeu : `carte/` encore non commitée sur la branche `carte/demenagement` (travail de la session RTL).
- `mcf_monde` : toujours en attente de la réponse de RTL sur `mcf/docs/mcf-monde.md`.

## Suite du 2026-12-03 soir (≈ 20 h 30)

- **PR #57 fusionnée.** **PR #58** (`editeur/jouer-d-ici`) : clic droit sans bouger → menu « jouer d'ici »
  (promenade / conduite / navire au point exact, repère + flèche au sol) ; P/V/N partent du point sous la souris.
  Module `conception/depart.rs`. Essayé à l'écran : voiture et promenade posées au point. + `mcf/branding/mcf_engine.ico`.
- Exe refait à 20 h 28 sur e61e2e4ea (main + #58). Icône des deux raccourcis = logo (`G:\MCF-Engine-exe\MCF Engine.ico`).
- Carte : copie **pas encore faite** (RTL attend le feu vert d'Aroun) → raccourcis pas basculés.
- `mcf_monde` : proposition `mcf/docs/mcf-monde.md` envoyée à RTL, en attente de réponse avant de coder.

## Session du 2026-12-03 soir — À LIRE EN PREMIER

Lire ensuite `ROADMAP.md`, `mcf/README.md`. Les sections plus bas (2026-12-02) sont l'historique.

### Fait et fusionné
- **PR #55** : l'éditeur branchait la météo sans `McfNuagesPlugin` → aucun nuage par temps nuageux / pluie / tempête.
  Plugin ajouté (`conception/meteo.rs`), `NuagesVolumetriques` sur la caméra 3D seule (`conception/camera.rs`).
- **PR #56** : `demo_vehicule` lit la fiche voisine du modèle (`MCF_FICHE`, sinon `<modèle>.vehicule.json`, sinon
  BERLINE). Essai de l'Aurex S9-R fait par la session Remember This Life : OK, plus d'avertissement de roues.

### Ouvert : PR #57 (branche `editeur/mode-conduire`) — CI à surveiller, puis fusionner
1. **Nuages « au ras du sol »** (signalé par Aroun) : `nuages_marche.wesl` et `eclaboussures_calcul.wesl` lisaient la
   profondeur comme si la vue couvrait toute la cible ; dans l'éditeur la 3D est un **viewport** entre les panneaux →
   nuages devant le sol. Lecture décalée / bornée par `view.viewport`. Vérifié à l'écran (46 m d'altitude, nuageux).
   Piège à retenir : tout shader qui lit la profondeur doit passer par `view.viewport`.
2. **Mode Conduire (V)** : `mcf_editor/src/conception/conduite.rs`. Aurex S9-R par défaut
   (`G:/MCF-Remember-this-life/assets/vehicules/aurex_s9r/aurex_s9r.glb`, ou `MCF_MODELE`), source d'assets
   `vehicule://`, fiche via `mcf_vehicule::fiche::fiche_du_modele()` (nouvelle, testée). Sol = terrain final copié par
   fenêtres de 2 km (`meteo::FenetreFond::copier_maillage`, mêmes triangles que le maillage affiché). Pas fixe 120 Hz
   pendant la conduite. Raccourcis de l'éditeur coupés en conduite (`edition.conduite`). Essayé : 61 km/h en 2e.
   **Limites** : aucune collision (bâti, décor, eau).

### Exe d'Aroun
`G:\MCF-Engine-exe\mcf\crates\mcf_editor\MCF Engine.exe`, refait à 19 h 58 sur `editeur/mode-conduire` (contient
#55 + #57). Recette dans la mémoire `editeur-exe-aroun`. **Ne jamais `taskkill` par nom d'image** (Aroun peut avoir
l'éditeur ouvert) : lancer ses essais en tâche de fond, les arrêter par TaskStop. Capture sans gêner Aroun : éditeur
lancé avec `--remote-lecture-seule` + outils `mcf-engine` (capture `fenetre`), touches par PostMessage.

### Décisions prises avec la session Remember This Life (`mcf-remember-this-life-c7`)
- **Carte du jeu = `G:\MCF-Remember-this-life\carte`** (décision d'Aroun, ADR-012 du jeu, PR #16 du jeu fusionnée) :
  JSON + relief + bâti + `decor/` + `peinture/` versionnés dans git (exception assumée par Aroun, contre ma
  recommandation) ; `exports/` et `references/` hors git. Script de copie vérifiée : `tools/carte/demenager_carte.py`
  (côté jeu). **En attente** : la copie se fait quand Aroun a fermé l'éditeur (le 1er essai a refusé : il peignait).
  À ce moment, **à faire ici** : changer l'argument des deux raccourcis Bureau (« MCF Engine - Carte du jeu » et
  « (avec Claude) ») de `G:\MCF-Engine\mcf\cartes` vers `G:\MCF-Remember-this-life\carte` ; l'ancien dossier est
  renommé, pas supprimé, jusqu'à confirmation d'Aroun. Aucun chemin absolu dans les JSON de la carte (vérifié).
- Sauvegarde datée de la carte : `I:\Aa_MCF_Studio\sauvegardes-cartes\cartes_2026-12-03_1840` (identique, 83 Mo).
- **Prochain chantier moteur : crate `mcf_monde`** (nom provisoire), extraite de l'éditeur : « ouvrir un projet de
  carte → terrain, routes, bâti », deux niveaux : sans rendu (hauteur du sol, emprises / collisions, serveur dédié)
  et feature `rendu` (maillages, matériaux, streaming plus tard). L'éditeur passera par elle (un seul chemin de
  construction). **Envoyer l'API proposée à la session RTL avant de coder** ; elle ne duplique rien côté jeu.

### Restes connus
- Routes : pli de pente sur la bissectrice — **traité**, PR #59 fusionnée, exe refait à 21 h 41 : 3 terrassements les plus
  proches fondus sur 8 m ; pente 1,84 → 0,71, cassure 0,76 → 0,25 ; terrain complet 32 km 8,65 s → 1,8 s (8 fils).
- Conduite : collisions avec le bâti (reprendre les murs coupés de `promenade.rs`), l'eau.
- La branche `codex/routes-carrefours-kavala` (travail cartographie, contient `mcf/docs/passation-claude-cartographie-
  2026-12-03.md`) n'est pas la mienne : ne pas la toucher sans demander.

---

À lire en premier par la session suivante (puis `ROADMAP.md`, `mcf/README.md`, `mcf/docs/navire.md`).

## Rôle

Aroun délègue les décisions techniques : la session moteur tranche (visée semi-réaliste, entre GTA IV et GTA V),
donne les consignes à Character Studio et aux jeux, et traite les PR elle-même (relire, réparer la CI, fusionner).
Un défaut visible (peau à travers un vêtement, eau dans une coque) se refuse. Machine : 16 Go, compiler en `-j 6`,
jamais deux builds lourds en parallèle. Toujours chaîner les commits sur la réussite des tests (`&&`).

## Fusionné aujourd'hui

- #40 doc des pièges du paintball ; #41 **MCF Engine unifié** (`cargo editor` : onglets Carte / Scènes /
  Interfaces, `mcf_editor/src/moteur.rs`) ; #42 navires dans la Carte (⛵ N), coques étanches
  (`mcf_meteo::coques`), pavillon / flamme / girouette, navigation simple / experte.

## Ouvert

- #43 (eau embarquée) **fusionnée**.
- **#44 fusionnée** `navires/vidange-visuelle` : chutes d'eau du pont (`mcf_navire/src/chutes.rs`, `dessiner_chutes`) :
  filets des sabords (un tous les 2 m) qui longent le bordé jusqu'à la mer, lame de la vague au pavois, gerbe et
  éclaboussures (`Embruns::ajouter`). Essai à l'écran :
  `MCF_PRESET=clair MCF_EAU_PONT=0.15 MCF_SUIVI=4.71,0.12,13` (de profil ; vu d'en haut la préceinte les cache).
  Piège trouvé : modifier un `StandardMaterial` à chaque image l'empêche d'être dessiné → défiler dans les UV.

## Fin de session du 2026-12-02 (≈ 21 h 45) — À LIRE EN PREMIER

**En cours : véhicules terrestres, étape 1**, branche `vehicules/base` (poussée, **PR #46 ouverte**, CI à surveiller puis fusionner).
Spec : `mcf/docs/vehicule.md` (permissions, menaces, critères). Crate `mcf/crates/mcf_vehicule` :
- `fiche.rs` (`<modele>.vehicule.json`, validation stricte, `part_couple` par essieu), `pneu.rs` (Pacejka simplifié,
  ellipse), `transmission.rs` (moteur, frein moteur, embrayage auto / pédale, boîte auto / manuelle), `sol.rs`
  (trait `Sol`, plan, `SolHauteur`), `physique.rs` (corps rigide, suspensions par rayon, antiroulis, Ackermann,
  ABS, antipatinage, maintien à l'arrêt ; roues + embrayage implicites, sous-pas 2 ms), `rendu.rs` (`RoueVisuelle`),
  `lib.rs` (plugin `FixedUpdate`, `SolVehicules`), `fiches/berline.vehicule.json`.
- Tests `tests/ressenti.rs` (profil dev, ~3 min) : 0-100 8,33 s ; 100-0 38,9 m ; braquage 11,52 m ; immobile plat
  et pente 10 % ; frein moteur 2e/5e ; F1/F2/F3 0-100 = 8,33 / 8,52 / 7,59 s ; 10 min aléatoires sans divergence.
  Clippy `-D warnings` propre (penser `bevy::math::ops`, les fonctions trigo de std sont interdites).
- Démo : `cd mcf && cargo run -p mcf_vehicule --example demo_vehicule --release` (W/S gaz/frein, A/D, Espace frein
  à main, B auto/manuelle, E/Q rapports, F1/F2/F3, H aides, R remettre). `MCF_AUTO=1 MCF_CAPTURE=x.png` pour les
  essais sans clavier. Vérifiée à l'écran (142 images/s, roues visibles, virage au pic d'adhérence).
- Écarts assumés vs fiches RTL : braquage 30° (35° donnait 9,8 m, incohérent avec 11,5 m), adhérence pneu 1,05.

**Demande d'Aroun (fin de session) : remplacer la voiture en cubes de la démo par la vraie berline du jeu**
`G:/MCF-Remember-this-life/assets/vehicules/berline_a/export.glb` (110 Kio). Nœuds actuels (PAS encore renommés par
RTL) : `SM_Berline_A` (caisse), `SM_Berline_A-col` (collision : à cacher), `SM_Berline_A_Roue_FL|FR|RL|RR`,
`SM_Berline_A_SOCK_*` (wheel_FL…, bumper, hood, roof, spoiler, exhaust). À faire en premier : `VehiculeAuto`
(rendu) qui, au chargement de la scène, trouve les roues par nom (accepter les deux conventions : `ROUE_<e>_<G|D>`
et `Roue_FL/FR/RL/RR` → essieu 0/1, G/D), leur met `RoueVisuelle(i)` sous un pivot au centre de roue (vérifier
l'origine des maillages de roue et le sens avant du modèle, −Z attendu), cache `-col` ; démo : `MCF_MODELE` ou ce
chemin par défaut (asset hors du dépôt moteur : le copier n'est pas permis sans accord, le charger par chemin absolu
via `BEVY_ASSET_ROOT` ou un `AssetSource`). Mesurer empattement / voie / rayon sur le modèle et comparer à la fiche.

**Prochaines étapes** : 1) ouvrir la PR `vehicules/base` → main, attendre la CI, fusionner (les PR se traitent
soi-même) ; 2) dire à RTL (session `mcf-remember-this-life-*`) que le schéma n'est pas figé avant les essais d'Aroun ;
3) construction depuis le glTF (`VehiculeAuto` : `Carrosserie`, `ROUE_<essieu>_<G|D>`, `SOCK_*`) + **feux**
(convention validée avec RTL : `CLIGNOTANT_AV/AR/LAT_G|D`, `PHARE_G|D`, `FEU_POSITION_AR_G|D`, `FEU_STOP_G|D`,
`FEU_STOP_CENTRE`, `FEU_RECUL_G|D`, `SOCK_LUMIERE_PHARE_G|D` ; deux matériaux éteint/allumé, échange de handle,
1,5 Hz sur le temps serveur, stop/recul automatiques, annulation du clignotant après virage) ; 4) étape 2 sol réel
(`mcf_collision` repris de rtl_noyau::collision, prévenir RTL avant), puis camion, moto, chocs, réseau.
Interpolation de rendu entre pas fixes à faire (démo en 120 Hz fixe pour l'instant).

**Machine** : le Character Studio et MCF-Tissu sont maintenant dans `I:\Aa_MCF_Studio\` (voisins obligatoires,
chemin relatif). G: avait saturé (18 Go libres après le déplacement) : surveiller l'espace avant un gros build.
Exe renommé `mcf/target/release/examples/demo_navire_ouvert_18h56.exe` : supprimable.

## Soir du 2026-12-02 (20 h 30)

- **#45 fusionnée** `navires/pont-mouille` : eau embarquée dessinée dans le matériau du pont (`PontMouille`, carte
  d'eau en `UV_1`), nappe retirée (elle faisait « calque », remarque d'Aroun) ; bleu océan au large + diffusion
  turquoise des crêtes (`ocean.wesl`, couleur propre `ocean.rs`). À surveiller : une capture au ras de l'eau à
  300 images a montré la mer en aplat marron (shader pas prêt ?), non reproduite à 900.
- Tests : jamais `cargo test --release` (LTO par binaire de test, 40 min) ; profil dev, crate ciblée.
- **Suite décidée** : véhicules terrestres, crate `mcf_vehicule` (voir ROADMAP phase 7 et la spec
  `mcf/docs/vehicule.md`). Fiches de réglages proposées par RTL : `G:/MCF-Remember-this-life/docs/16_VEHICULES_FICHES.md`
  (PROPOSITION, non validée par Aroun). Collision du jeu (rtl_noyau::collision) à reprendre dans `mcf_collision` :
  prévenir RTL avant.
- Demandes notées : navire submersible + vue sous l'eau (`navire.md`) ; `ZoneSouterraine` (soleil + environnement +
  voile atmosphérique baissés selon la profondeur, adaptation de l'œil ~1,5 s) dans `mcf_meteo`.

## Suite (eau et navires, demande d'Aroun : une eau « incroyable », réaliste)

1. ~~Visuel de la vidange~~ (PR #44). Le débordement pont → mer n'est pas dessiné (pont noyé seulement).
2. **Priorité** : par tempête toile pleine, le voilier pirate embarque 60 à 90 m³ et passe sous les crêtes (pont
   noyé, coque masquée) : défaut visible, donc refusé. Poids de l'eau embarquée
   (`ReglagesNavigation::eau_embarquee_pese`, coupé ; activé, le navire chavire et diverge) : inertie de l'eau,
   limite de charge, réduction de toile (l'IA / l'équipage réduit au-delà d'un vent), essais par tempête.
3. Démo : `cargo run -p mcf_navire --example demo_navire --release` **depuis `mcf/`** (workspace séparé),
   `MCF_PRESET=tempete`, `MCF_SANS=eau,coques,pavillons`. Exe sans cargo : `BEVY_ASSET_ROOT` et
   `CARGO_MANIFEST_DIR` = `mcf/crates/mcf_navire`. Disque G: presque plein (saturé une fois pendant un build).

## Character Studio (session `mcf-character-studio-1a`) — terminé

Genou 80 % en course, masque du corps (`mcf.bodymask`), liaison des bords à 6 cm (`mcf.edgebinding`, garde-fous
0,2 m), épaisseur de rendu 4 mm (`renderThicknessM`, mcf-tissu v0.13.0) : critère tenu (pixels isolés 1–4 px).
Ordre d'application en jeu : `I:\Aa_MCF_Studio\MCF Character Studio\docs\ORDRE-EN-JEU.md` (à reprendre tel quel en phase 7).
**Rien n'est poussé côté Studio** (règle d'Aroun, et mcf-tissu n'a pas de dépôt distant) : c'est à Aroun de
décider de la poussée.

Studio (17 h) : ORDRE-EN-JEU.md corrigé (liaison refaite à chaque image, jamais idempotente) ; décision moteur :
vêtement seulement skinné = schéma de l'aperçu du Studio (skinner les sommets liés + coins des triangles du corps,
apply_counted, position liée juste après le skinning, avant les capsules). Référence prête en local (commit Studio 312d577,
non poussé) : `I:\Aa_MCF_Studio\MCF Character Studio\docs\reference-phase7\` (skirt.glb, tank-top.glb hors git, sha256 dans
reference.json, contre-test `cargo test --release -p mcf-studio-api phase7_edge_binding_reference -- --ignored`) ;
attentes (jupe 15/51/86/50/15/60/72/60, débardeur 0) = test d'acceptation de l'étape 5 en phase 7.
Attention : le Studio dit avoir poussé `feat/character-morphology` (51 commits) — à vérifier avec Aroun, sa règle
était « rien n'est poussé ».

## Asset de test des poids lourds (décision d'Aroun, 2026-12-02)

Le bus optimisé `I:\game_dev\assets\camions\Bus_City_A\Bus_City_A.glb` (README à côté) sert aux tests PL de`nmcf_vehicule` (étape 3). Exporté pour Godot : avant en +Z glTF (le moteur veut −Z), roues `Wheel_FL/FR/RL/RR`nà mapper sur `ROUE_<essieu>_<G|D>`, 2 essieux rigides (pas de semi-remorque).



## Coordination cartographie — 3 décembre 2026

Claude reprend le moteur ; Codex continue Kavala. Lire la [passation cartographie](mcf/docs/passation-claude-cartographie-2026-12-03.md) : correctif local `57aa1dc84`, mesures et points restant à traiter. Ne pas modifier `mcf/cartes` en parallèle de Codex.
