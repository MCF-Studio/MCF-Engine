# Passation — session Nature (2e agent moteur)

Consigne en cours : **C-2026-12-15-N1** (Boss). Spec : `mcf/docs/vegetation.md` § 9 à 12.
Worktree : `G:\MCF-Engine-wt\nature`, branche locale `nature/n1` (base `origin/main` c00851821). Ne jamais changer
la branche de `G:\MCF-Engine` (Codex et d'autres sessions y travaillent).

## État au 2026-12-15 (quatrième relais)

**Sur `main`** (`2fcc02237`) : données N1 (biomes, densité, neige, palettes) ; **neige d'altitude dans le shader**
(`NeigeAltitudeRendu`, test `abris` 9/9) ; clippy -D warnings propre (tunnel.rs, paysage.rs corrigés).

**En local, NON poussé** (commit `Nature : onglet Nature de l'éditeur…`, branche `nature/n1`) : étape Nature
(touche 6), `nature.rs` (palettes, pinceau + gomme, densité globale + compteur, neige, aperçu des plantes 160 m /
4 000), `Carte::peindre_nature` (1 geste = 1 annulation), `io::lire_palettes`, pont distant `nature` / `neige` /
`etape`. Preuves : clippy -D warnings mcf_carte + mcf_editor (avec et sans `remote`) ; 183 tests mcf_carte.
Le test de l'éditeur (`cargo test -p mcf_editor --features remote -j 2`) a été **tué par manque de mémoire** :
pas relancé, remonté à Boss.

## Prochaine action

1. Attendre : a) les commits d'Engine sur `conception/mod.rs` et `ui.rs` (panneau CONTRÔLE) → `git fetch` +
   `git rebase origin/main` (conflits possibles dans mod.rs / ui.rs) ; b) le signal de Boss pour le test de
   l'éditeur. Puis fmt + clippy + test → `git push origin HEAD:main`.
2. Au créneau suivant : build de l'éditeur avec `remote`, captures par le pont distant (skill `mcf-essai-ecran`) :
   pinceau, forêt (campagne), désert, sommet enneigé (`neige`) ; mesure brute images/s et ms GPU.
3. Reste de l'onglet (§ 12) : vignettes des biomes, outil zone, glisser-déposer d'un modèle dans un biome.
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
- PC 16 Go : aucun cargo sans le signal de Boss ; jamais la cible d'Engine (`moteur-dev`).
- Fichiers en CRLF dans le worktree : éditer avec Python en mode texte ou avec l'outil Edit.
- Rendu V4 / V5 : pas de second système de chunks ; attendre la section « Clients du streaming : végétation »
  de `streaming-bati.md` (Engine, après le bâti), cœur `mcf_monde::flux`.
