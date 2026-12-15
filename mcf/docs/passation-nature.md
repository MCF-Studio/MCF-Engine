# Passation — session Nature (2e agent moteur)

Consigne en cours : **C-2026-12-15-N1** (Boss). Spec : `mcf/docs/vegetation.md` § 9 à 12.
Worktree : `G:\MCF-Engine-wt\nature`, branche locale `nature/n1` (base `origin/main` c00851821). Ne jamais changer
la branche de `G:\MCF-Engine` (Codex et d'autres sessions y travaillent).

## État au 2026-12-15 (fin du premier relais)

Commits **locaux, pas encore poussés** sur `main` :
1. `4b1af89c9` + `77d7b8895` — `mcf_vegetation` : `biome.rs` (palettes), `densite.rs` (image de densité, pinceau,
   gomme, zone, annulation, fichier binaire), `neige.rs`, emprise peinte dans `generation.rs`, `fichier.rs`
   (biomes, densité globale, neige). **fmt + clippy -D warnings + 29 tests verts** (PC, créneau de Boss).
2. `30c477437` — `mcf_carte` : `nature/<biome>.densite` lu / écrit, biome hors carte refusé. **181 tests verts**.
   **Clippy de `mcf_carte` PAS encore passé** (pause de compilation demandée par Boss).
3. `5697e0b78` — spec, `bibliotheque.json` (+49 modèles nature), `mcf/tools/nature/importer.py`.

Hors git (fait) : 196 fichiers (GLB × 3 LOD + vignettes, 91,6 Mo) copiés dans
`G:\MCF-Engine\mcf\crates\mcf_editor\assets\bibliotheque\props\07_Campagne_Nature\…` ;
`I:\game_dev\assets\MCF-Asset-library\nature_biomes\PROVENANCE.md` écrit (`givre.png` : origine non documentée).

Mesure brute : biome campagne sur 1 km² = 108 567 instances (7 145 arbres, 21 921 sous-bois, 79 501 herbes) en
180 ms (PC, profil dev, 1 cœur).

## Prochaine action

1. Au signal « Nature : créneau léger » de Boss : `cargo clippy -p mcf_carte --all-targets -j 2 -- -D warnings`
   (cible `CARGO_TARGET_DIR=I:\cargo-cibles\nature-dev`), puis `git push origin HEAD:main` (rebaser sur
   `origin/main` avant).
2. Neige dans le shader : `mcf_meteo/src/materiau_meteo.rs` (`UniformesSurface`, champ `_r1` libre) +
   `materiau_meteo.wesl` ligne ~618 (`couche = meteo.neige * …`) : prendre le max avec la couverture d'altitude.
   Ressource `NeigeAltitude` copiée dans les matériaux par `appliquer`. Tire Bevy : serveur ou créneau de Boss.
3. Onglet Nature de l'éditeur : `mcf_editor/src/conception/mod.rs` (`enum Etape` l. 147 : ajouter `Nature` entre
   `Sol` et `Quartiers` ; `enum Outil` l. 242), `ui.rs` (`barre_outils` l. 98, `Etape::Sol => sol_outils` l. 515).
   **Prévenir Engine par SendMessage avant de toucher la barre d'outils.** Modifs de carte par
   `Carte::remplacer_vegetation` / transaction `tx.vegetation()` (une étape d'historique = un geste).

## Décisions prises (Aroun délègue, consigne N1)

- Image de densité à 4 m par texel, tuiles de 64 m ; binaire à part (`nature/<id>.densite`) : un JSON de toute la
  carte peinte dépasserait la borne de 16 Mio de `vegetation.json`.
- Densité globale appliquée **après** l'espacement (sinon le curseur n'a presque pas d'effet sur une forêt).
- Palette copiée dans la carte à la pose : le client et le serveur n'ont pas besoin des palettes de l'éditeur.
- `NeigeAltitude` vit dans `vegetation.json` (champ `neige`) : un seul réglage pour le shader et le générateur.
- Catalogue : seulement les modèles des palettes (règle « copier seulement les fichiers utilisés »).

## Pièges

- Serveur `mcf-build` en panne le 15/12 (port 32220 refusé). `mcf-distant.ps1 -Session Engine` en attendant
  (Nature pas encore dans le `ValidateSet`).
- PC 16 Go : aucun cargo sans le signal de Boss ; jamais la cible d'Engine (`moteur-dev`).
- Fichiers en CRLF dans le worktree : éditer avec Python en mode texte ou avec l'outil Edit.
- Rendu V4 / V5 : pas de second système de chunks ; attendre la section « Clients du streaming : végétation »
  de `streaming-bati.md` (Engine, après le bâti), cœur `mcf_monde::flux`.
