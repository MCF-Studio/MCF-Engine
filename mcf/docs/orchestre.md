# Tableau des chantiers — orchestre MCF

Écrit par la session **Engine** seulement. Les autres sessions le lisent au début de session.
Règles d'équipe : skill `mcf-equipe`. Méthode du chef : skill `mcf-chef-orchestre`.
Règle d'exclusion : un seul agent par zone.

Dernière mise à jour : 2026-12-05 vers 11 h 45 (Engine). Feu vert d'Aroun : intégration de Codex (Engine) et Character Studio à faire avancer vite (tool character, autonome sur ses essais visuels).

Relais des passations : `mcf/tools/orchestre/relais.ps1` (processus caché, journal `I:\Aa_MCF_Studio\orchestre\relais\relais.log`). Une session écrit son prompt de reprise dans `I:\Aa_MCF_Studio\orchestre\relais\<Nom>.prompt.md` ; le relais la relance à vide (skill `mcf-equipe` § 3).

Plantage des terminaux : `mcf/tools/orchestre/relancer-equipe.ps1` relance les sessions absentes (reprise de leur conversation) et le relais (skill `mcf-orchestre-terminaux`). Dernière relance : 2026-12-05 vers 9 h 50 (Game, tool character, app-rtl ; blender laissé en congé ; rien de coupé). Avec `powershell -File`, `-Sauf A,B` arrive comme un seul nom : appeler le script par `&` pour exclure plusieurs sessions.

## Sessions

| Session | Dépôt | Branche au 2026-12-04 |
|---|---|---|
| Engine | `G:\MCF-Engine` | `codex/editeur-enseignes-paysage-marin` (branche de Codex, à intégrer) |
| Game | `G:\MCF-Remember-this-life` | `vehicule/b1-etape2-serveur` (2026-12-05 : B1 étape 2, code commité 6a59d5f, build dans le créneau Game à -j 4) |
| tool character | `I:\Aa_MCF_Studio\MCF Character Studio`, `I:\Aa_MCF_Studio\MCF-Tissu` | `feat/squelette-mixamo` (2026-12-05), `main` |
| app-rtl | `I:\Aa_MCF_Studio\MCF-app-RTL` | `main` (local, pas de distant) — rejoint l'équipe le 2026-12-05 |
| blender | (Blender, assets) | **en congé** (Aroun, 2026-12-05 vers 9 h ; consigne C-2026-12-05-B3) — rejoint l'équipe le 2026-12-05 ; décisions : Engine, gameplay : Game |
| carte | `G:\MCF-Remember-this-life` (dossier `carte/` seulement ; ne change pas de branche, ne commite pas : Engine décide) | rejointe le 2026-12-05 vers 11 h 15 (demande d'Aroun) ; relief d'abord, pose d'objets ensuite |
| Codex (externe) | `G:\MCF-Engine` | `codex/*` — processus encore ouverts le 2026-12-04 au soir |

## Chantiers

| Id | Session | Zone | Branche / PR | État | Critère de fin | Blocage |
|---|---|---|---|---|---|---|
| E-1 | Engine | `mcf/` (éditeur, navire, météo, core, carte) | PR #61 à #64 | **fait** (fusionnées le 2026-12-05) | CI verte, relecture sans bloquant | — |
| E-3 | Engine | suite de Codex : sillage (copie par image, budget), options d'affichage, son « bulle » du bateau retiré | PR #65 fusionnée | **fait** (exe refait le 2026-12-05 à 4 h 15 sur 9feec7f3b, SHA vérifié) | CI verte, exe refait en release | — |
| E-4 | Engine | routes visibles au-delà de 2 km (vue d'hélico / d'avion) | — | à faire | routes lisibles à 5 km et plus sans coût notable | — |
| E-5 | Engine | décor dynamique et destructible (`mcf/docs/objets-dynamiques.md`) | — | à faire | démo : voiture contre lampadaire, poubelle, banc, abri bus ; le véhicule ne s'arrête pas net | évaluer avian3d |
| E-6 | Engine | personnage jouable : contrôleur 3D (planchers, étages), portes, monter / descendre, caméras 3e / 1re personne (`mcf/docs/personnage-jouable.md`) | — | à faire (après E-3) | entrer, monter à l'étage, ouvrir une porte, conduire et ressortir, sans traverser de sol | base physique partagée avec E-5 |
| E-7 | Engine | nuages : halo autour des objets au premier plan (mât, voiles) — composition en demi résolution sans tenir compte de la profondeur | PR #67 fusionnée | **fait** ; exe d'Aroun refait (9feec7f3b) | plus de liseré autour d'un mât sur fond de nuages (capture avant / après) : fait dans `demo_navire` | coût GPU non mesuré |
| E-2 | Engine | `mcf_monde` (nouvelle crate) + `mcf_carte` (terrain en `Arc`, clés JSON en double refusées, `correspondances.json`) | `monde/etape-1`, PR #72 | étape 1 **en revue** (tests 122 + 11, clippy propre ; monde de la carte du jeu en 68 ms) ; puis étape 2 (murs, collisions) | étape 1 : sol, `nature_sol`, Id stables (unicité, correspondances) | CI ; essai de la conduite sur l'exe refait |
| E-8 | Engine | `mcf_carte` : outil pont (tablier, piles, raccord aux routes) | — | à faire | pont de 2 km sur le détroit de l'île nord-est, praticable en voiture | après E-2 étape 1 |
| E-9 | Engine | ambiance : lumière, particules, feu, ville de nuit (`mcf/docs/ambiance.md`, décision d'Aroun 2026-12-05 : priorité de premier rang) | `ambiance/a1-demo`, PR #84 (brouillon) | **en cours** : A1 codé (crate `mcf_ambiance`, `demo_ambiance` S1 / S2, `--tonemap`, `--mesure`) ; build local en cours (11 h 27), puis captures × 3 tonemaps et coûts bruts | scènes S1 feu de camp et S2 rue de nuit sous la pluie validées par Aroun, coût GPU mesuré par effet | choix du système de particules (A2, par mesure) |
| C-1 | carte | `carte/relief/` : redonner du volume (massifs, cols, collines, vallées, plaines) ; carte aplanie par l'ancien système de routes (C-2026-12-05-C1) | — (copie dans `I:\Aa_MCF_Studio\orchestre\carte\`) | en cours : mesure de l'état puis plan avec images, validé par Aroun avant toute écriture sur l'original | part de surface plate avant / après, pente max par route (≤ 10 %, ≤ 12 % en col), côtes inchangées, captures avant / après | aucune pose d'objet ; île nord-est exclue (G-7) |
| G-1 | Game | `carte/` du jeu | non commité | **décidé** (Aroun, 2026-12-05) | suppression des 1 315 bâtiments VOULUE : on refait la carte, l'ancien bâti ne servait plus | Game commite la suppression (skill mcf-carte, sauvegarde avant) |
| G-2 | Game | `assets/vehicles_plan/Aurex/Aurex_SM690R/` | non commité | en revue | validation artistique d'Aroun, puis livraison (`mcf-livraison-asset`) | — |
| G-3 | Game | carte déménagée | `carte/demenagement`, PR #17 du jeu | fait | PR fusionnée | — |
| G-4 | Game | `docs/` du jeu | PR #18 du jeu | fait | `docs/SUIVI_PROJET.md`, PR fusionnée | — |
| G-5 | Game | `docs/17_JALON_2_PROPOSITION.md` | — | à faire | IP du VPS retirée du dépôt (lignes 7 et 144) | feu vert d'Aroun |
| G-6 | Game | `docs/` du jeu | PR #27 du jeu (empilée sur #25) | en revue ; besoins E-5 : PR #28 du jeu (Q-E1 à Q-E15 pour Engine) | réponse d'Aroun à Q1 (forme du monde) inscrite, docs dépassées corrigées, liste des noms venus d'autres jeux | #25 attend Aroun (R1-R6) ; capture d'Arma 3 à sortir de git |
| G-7 | Game | `carte/` : île nord-est | plan papier `docs/20_ILE_NORD_EST_PLAN.md` (PR #27 du jeu) | plan en revue ; tracé après E-8 | île remodelée (contour, routes, quartiers), 2-3 clins d'œil à GTA IV seulement, aucun calque | G-1 décidé |
| G-9 | Game | VPS : surveillance (c7) | site main | **fait** (timer actif, alerte Discord testée) | — | — |
| G-10 | Game + Engine | VPS : copie des sauvegardes chez Aroun, mode tiré (C-2026-12-05-G4, G9) | site PR #58 fusionnée | **fait** (nouvelle clé, décision d'Aroun vers 10 h) : site par Game (ancien destinataire retiré, sauvegarde 57 tables) ; bot Discord par Engine (même inode, sauvegarde du 09 h 53 Z, SHA identiques, 15 tables) ; aucune action sur la base ni les membres du site | — | restes : copie des sauvegardes du bot hors VPS (Game, après 4c) ; image backup en age ≥ 1.4 (post-quantique) ; 2e copie hors ligne de la clé privée (Aroun) |
| G-11 | Game | Discord du jeu : présentation puis avancement au fil des étapes (C-2026-12-05-G7, demande d'Aroun) | webhook hors git (`I:\Aa_MCF_Studio\orchestre\secrets\`) | **en cours, permanent** : message 1 envoyé (id 1578618248738381864, texte et image vus par Aroun) | un message par étape terminée, image vue par Aroun avant l'envoi | — |
| G-12 | Game | C-2026-12-05-G8 (Aroun) : `aurex_s9r.glb` sorti de git, Q-A1 à Q-A5 du doc 22 vers le doc 13, plan de l'île nord-est (doc 20), docs dépassées | une PR par point | à faire | PR ouvertes, compte rendu | — |
| E-10 | Engine | Dépôt d'assets hors git (demande d'Aroun 2026-12-05) : point de téléchargement des assets lourds (GLB, textures, .blend) pour l'équipe et, plus tard, pour qui télécharge le moteur | — | à faire : spec d'abord (`mcf/docs/depot-assets.md`) | spec validée : stockage objet chiffré (R2 / S3), manifeste versionné + SHA-256, URL signées courtes, accès par rôle, outil `assets pull` ; licences des assets tiers vérifiées avant toute diffusion publique | coût du stockage : accord d'Aroun |
| B-1 | blender | Aurex H-5 Sparrow, hélicoptère civil fictif (`G:\MCF-Remember-this-life\assets\vehicles_plan\Aurex\Aurex_H5_Sparrow`) | C-2026-12-05-B2 : référence MD 500E / Hummingbird (cotes seulement, aucune géométrie Bohemia ; p3d binarisé non importé) | livré (8 h 05) : `assets\vehicules\aurex_h5_sparrow\aurex_h5_sparrow.glb`, LOD0-4 = 37 331 / 19 936 / 9 166 / 2 866 / 672 tris, qa_check pass ; 9 choix à valider par Aroun (rapport § 7) ; reste à Engine : essai moteur + E-12. blender en congé | .glb livré selon `convention-vehicules.md` § 8, QA Blender, dimensions réelles | — |
| G-8 | Game | `docs/` du jeu | PR #26 du jeu fusionnée | **fait** (52 types, 5 fiches, règles R1-R6 à valider par Aroun) ; ancien critère : | catalogue du décor classé (fixe / cassable / mobile) + règles RP (réapparition, dégâts, amendes, métier de réparation) dans les décisions ouvertes | — |
| T-1 | tool character | casquette, tissu, couture | — | **gelé** (Aroun, 2026-12-05) | — | — |
| T-A | tool character | Studio : squelette Mixamo 52 os + clips Mixamo du jeu | C-2026-12-05-T2, `feat/squelette-mixamo` (local) | A3 à A7 ✅ ; IK des pieds close (piste C retenue, mesures A / C ; blocage du pied par contact = E-6, note dans la spec, PR #87) ; reste : planche des 7 clips (créneau après Engine) ; push : attend l'accord DIRECT d'Aroun dans le volet tool character | planche de poses des 7 clips (mannequin, perso_civil_h) | — |
| T-5 | tool character | Studio : corrections de la relecture de la PR #1 (import GLB sans garde contre les cycles, drapé non borné, validation glTF, front) — C-2026-12-05-T5 | `fix/relecture-pr1` depuis main b2b9623 ; push : la permission de la session tool character le refuse, il faut l'accord direct d'Aroun dans ce volet | **validée par Engine** (PR #2 du Studio, 516ecf2) ; attend la fusion par Aroun ; ensuite rebase de `feat/squelette-mixamo` puis A2 | PR ouverte, tests Rust + vitest + vue-tsc verts, sortie brute dans la PR | — |
| T-0 | Engine | Studio : PR #1 `feat/character-morphology` (21 588 lignes) | PR #1 du Studio | **fait** (relue par zone, fusionnée le 2026-12-05, merge b2b9623 ; tests sur dc48f5f : 105 + 48 Rust, 39 vitest, vue-tsc 0) | — | dépendance `path` vers MCF-Tissu : aucun clone propre ne compile (décision à prendre) |
| T-B | tool character | Studio : tenue de base (t-shirt, pantalon, chaussures), skinnée seulement | C-2026-12-05-T2 | à faire (priorité 3) | aucune peau visible en idle, marche, course | T-A |
| T-C | tool character | Studio : génération de personnages (base MPFB, homme et femme, visage, peau, cheveux, « Surprends-moi ») | C-2026-12-05-T2 | **plan validé** (Engine, 11 h 40) : phase 1 = générateur Blender -b + MPFB par graine, tenue de base MakeHuman, 25 000 à 45 000 triangles, assets CC0 seulement ; phase 2 (Rust/WASM, aperçu en direct) plus tard | 10 personnages crédibles et différents à la suite, même graine = même résultat, captures au niveau de `perso_civil_h` | après la planche T-A |
| T-D | tool character | Studio : export sans interface + livraison | C-2026-12-05-T1 | à faire | .glb + manifeste livrés (`mcf-livraison-asset`) | T-A, T-B |
| R-1 | app-rtl | M0 : essai des plugins (diagnostic.rs, EssaiPlugins.vue) | 256d397, PR #1 fusionnée | **fait** | `cargo test -p rtl_compagnon`, `types:gen` sans écart, commit | créneau de build (après l'exe) |
| R-2 | app-rtl | M0 : APK debug sur téléphone, démarrage à froid, tableau des plugins | doc 07 | **fait** (S24 : association, Keystore, biométrie OK ; froid 269-289 ms en debug ; vibration à confirmer par Aroun) | APK qui démarre chez Aroun, mesures notées | R-1, téléphone d'Aroun |
| R-3 | app-rtl | A-17 : vérificateur TLS de la plateforme sur Android | PR #2 fusionnée | **fait** (S24 : mcfstudio.fr accepté, auto-signé refusé) ; A-18 empreintes Gradle en M1 | `rustls-platform-verifier` initialisé (JNI), test contre un certificat invalide = refus | avant l'environnement `test` |
| R-5 | app-rtl | M0 : FLAG_SECURE sur APK release (clé de test hors dépôt) | PR #3 fusionnée | **fait** (capture manuelle refusée chez Aroun, screencap noir, froid release 103-166 ms ; vignette du sélecteur non vérifiée, iOS à faire) | capture refusée, doc 07 | — |
| R-6 | app-rtl | M0 : push FCM, plugin maison, jeton gardé par le cœur Rust (C-2026-12-05-R6) | `m0/push-fcm` | en cours | notification reçue sur le S24 en arrière-plan et appli fermée, confirmée par Aroun | message test envoyé par Aroun (console Firebase) |
| R-7 | app-rtl | M1 : finitions (bande du haut, bande du bas sous la barre de navigation Android) | `m1/finitions` | en cours : bande du haut ✅ (capture S24), correctif du bas 8634845, APK compilé (127 s, -j 2) ; puis capture du bas, push et PR M1 (accord direct d'Aroun) | captures S24 haut et bas | — |
| R-4 | app-rtl | A-14 : dépôt `MCF-Studio/MCF-app-RTL` + CI ; Firebase (fichier fourni par Aroun) | PR #1 | **fait** ; push FCM : étape à part après A-17 | — | — |

## Demandes d'Aroun non attribuées

- Très grosse mer (creux ≥ 10 m), vagues sur le pont, tsunami qui emporte le navire (Aroun le demandera).
- `todo.md` du moteur : gestionnaire de scène (Ctrl+Z, déplacer, gizmo) ; éditeur d'UI (polices, contour, liste
  déroulante, souligné, copier la couleur) ; rivière creusée à travers un relief ; cascade déplaçable et ajustable ;
  collision du terrain à l'entrée d'un souterrain ; fonds marins (sol, lumière, faune et flore — début par Codex).
- Restes connus : collisions voiture / bâti / eau, navire / côte, navire / navire ; poids de l'eau embarquée.
