# Passation — session Nature (2e agent moteur)

Consigne en cours : **C-2026-12-15-N1** (Boss). Spec : `mcf/docs/vegetation.md` § 9 à 12.
Worktree : `G:\MCF-Engine-wt\nature`, branche locale `nature/n1` (base `origin/main` c00851821). Ne jamais changer
la branche de `G:\MCF-Engine` (Codex et d'autres sessions y travaillent).

## État au 2026-12-15 (cinquième relais)

**Sur `main`** (`f7292852a` + mesure) : onglet Nature complet (étape 6, pinceau + gomme, densité globale, neige,
aperçu 160 m / 4 000, pont `nature` / `neige` / `etape`). Preuves : test `mcf_editor --features remote` 178/178,
clippy -D warnings mcf_editor + mcf_carte avec et sans `remote`, fmt. Captures + mesure faites (créneau de Boss) :
`mcf/docs/mesures/2026-12-15-nature-n1.md` ; forêt de 1 km² en 1,2 s par le pont ; aperçu ≈ +1,1 ms à 200 m.
Critère N1 rempli sauf : exe d'Aroun non refait (Engine / Boss) et essai à la main non fait.

## Prochaine action (sans cargo jusqu'au prochain créneau de Boss)

1. Défaut 1 : aperçu à 0 plante sans message quand `assets/bibliotheque` manque → compter les modèles introuvables
   dans `nature::apercu` et l'afficher dans le panneau (« N modèles introuvables : bibliothèque absente ? »).
2. Défaut 2 : bord du fondu de la neige en points au pixel, neige unie (aspect plâtre) → `materiau_meteo.wesl` :
   fondu doux (smoothstep sur `fondu_m`, bruit de plaques à basse fréquence), légère variation de teinte / normales.
3. Défaut 3 (à voir) : arbres de l'aperçu très sombres, sol nu sous la forêt.
4. Au créneau suivant : clippy + test, push, captures avant / après des défauts 1 et 2.
5. Suite : temps GPU au pont (`RenderDiagnosticsPlugin`, lecture déjà dans `mcf_bench/src/metrics.rs`) ; actions
   `nature` / `neige` / `etape` dans `mcf_mcp` (pour l'instant : client Python, voir Pièges).
6. Reste de l'onglet (§ 12) : vignettes des biomes, outil zone, glisser-déposer d'un modèle dans un biome.
7. Streaming : brouillon `mcf/docs/brouillon-streaming-vegetation.md` (réponses d'Engine dedans : un `Flux` par
   couche ; hystérésis réglable demandée). V4 / V5 attendent la section d'Engine dans `streaming-bati.md`.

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
