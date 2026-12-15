# Passation — session Nature (2e agent moteur)

Consigne en cours : **C-2026-12-15-N2** (Boss). Spec N1 : `mcf/docs/vegetation.md` § 9 à 12.
Worktree : `G:\MCF-Engine-wt\nature`, branche locale `nature/n1` (base `origin/main` c00851821). Ne jamais changer
la branche de `G:\MCF-Engine` (Codex et d'autres sessions y travaillent).

## État au 2026-12-15 (sixième relais)

Consigne en cours : **C-2026-12-15-N2** (Boss), rendu réaliste. Référence : `I:\game_dev\assets\MCF-Asset-library\nature\lisiere.png`.
N1 sur `main` (4e3421805). Branche locale `nature/n1` : **2 commits N2 NON COMPILÉS, NON POUSSÉS** :
- `1bd71e217` : (1) panneau Nature : plantes sans modèle comptées, modèle + chemin attendu listés
  (`decor::Modeles::attendu`, test `modele_manquant_dit_le_chemin_attendu`) ; (2) feuillage (découpe alpha + double
  face) : `diffuse_transmission` 0,4 (`nature::preparer_feuillage`, StandardMaterial ET matériau météo).
  Réglage d'essai TEMPORAIRE `MCF_ESSAI_FEUILLAGE=<t>[,sans_ombre]` (à retirer après le choix).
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

## Prochaine action

1. Attendre « Nature : créneau seul » de Boss (Engine a le PC). Aucun cargo avant.
2. Au créneau, `CARGO_TARGET_DIR=I:\cargo-cibles\nature-dev` : `cargo clippy -p mcf_meteo -p mcf_editor
   --features mcf_editor/remote -j 4 -- -D warnings`, `cargo test -p mcf_editor --features remote --lib -j 4`
   (tests neufs : `sol_biome::tests`, `decor::tests::modele_manquant…`), `cargo test -p mcf_meteo --lib`, fmt
   (`--config-path mcf/rustfmt.toml`). Corriger, commit.
3. Build release remote, essai sur la copie de carte : chêne de près, 3 variantes feuillage (défaut 0,4 ;
   `0.6` ; `0.4,sans_ombre`) → choisir, retirer le réglage d'essai ; forêt (sol forest_ground), désert, sommet
   enneigé. Captures `_v2` + planche avant / après dans `I:\Aa_MCF_Studio\orchestre\captures\nature-n1-2026-12-15\`.
   Client du pont prêt (hors git) : `python -I I:\cargo-cibles\nature-dev\essai_n2.py` (`etat`, `cam`, `cap NOM`,
   `cmd '{json}'`, `mesure N`, `scenario X1 Z1 X2 Z2 X3 Z3 ALT_MAX` = toutes les captures `_v2` + mesure).
   P1 forêt N1 = (−870, −1140) ; P2, P3 et altitude max : lire `etat` d'abord.
4. Rebase + `git push origin HEAD:main`, compte rendu à Boss, « créneau rendu ».
Reste N2 non fait : couche d'herbe du biome visible de près (strate herbe à 900/ha seulement : à juger à l'écran ;
vraie herbe dense = V5 GPU). Alpha des feuilles au loin (mipmaps) non traité.
Gardé de côté : herbe GPU (V5), arbres loin (V4) via `flux` ; temps GPU au pont ; actions `nature` / `neige` /
`etape` dans `mcf_mcp` ; reste du § 12. Streaming : `mcf/docs/brouillon-streaming-vegetation.md`.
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
