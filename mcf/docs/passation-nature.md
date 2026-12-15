# Passation — session Nature (2e agent moteur)

Consigne en cours : **C-2026-12-15-N1** (Boss). Spec : `mcf/docs/vegetation.md` § 9 à 12.
Worktree : `G:\MCF-Engine-wt\nature`, branche locale `nature/n1` (base `origin/main` c00851821). Ne jamais changer
la branche de `G:\MCF-Engine` (Codex et d'autres sessions y travaillent).

## État au 2026-12-15 (troisième relais)

**Tout est sur `main`** (`6b5c40577`) : `mcf_vegetation` (biomes, image de densité, neige, densité globale),
`mcf_carte` (`nature/<biome>.densite`), spec, catalogue (+47 modèles nature), outils `mcf/tools/nature/`.
Preuves (PC, créneau de Boss) : `cargo fmt --check` sans écart ; clippy -D warnings propre sur les deux crates ;
29 tests `mcf_vegetation` + 181 tests `mcf_carte` verts.

Hors git (fait) : GLB × 3 LOD + vignettes des modèles des palettes dans
`G:\MCF-Engine\mcf\crates\mcf_editor\assets\bibliotheque\props\07_Campagne_Nature\…` ;
`I:\game_dev\assets\MCF-Asset-library\nature_biomes\PROVENANCE.md` écrit.
`givre.png` (origine non documentée) : sapins blanc / trapu / nain et genévrier **retirés** des palettes, du
catalogue et de la bibliothèque (décision de Boss) ; biome montagne = épicéas du pack `nature` + mélèze.

Mesure brute : biome campagne sur 1 km² = 108 567 instances (7 145 arbres, 21 921 sous-bois, 79 501 herbes) en
180 ms (PC, profil dev, 1 cœur), calcul seul, sans rendu.

## Prochaine action

Ces deux tâches tirent Bevy : **attendre le créneau de Boss** (après le test de l'éditeur d'Engine).
1. Neige dans le shader : **code écrit (troisième relais), NON compilé, NON commité**, dans le worktree
   (`git diff` : 5 fichiers). Contenu : `UniformesSurface::neige_altitude: Vec4` (début, fondu, pente max, 1 si
   active ; à la fin de la struct Rust et WGSL) ; ressource `NeigeAltitudeRendu(Option<ReglageNeigeAltitude>)`
   (`mcf_meteo`, feature `rendu` ; `uniforme()` coupe la neige si une valeur est non finie ou hors bornes) ;
   `appliquer(…, neige_altitude: Vec4)` ; shader l. ~618 : `couche = max(couche_meteo, couche_altitude)`, même
   formule que `NeigeAltitude::couverture` (pente = tangente tirée de `n.y`), × `expose` ; éditeur
   `conception/meteo.rs` : système `synchroniser_neige_altitude` (carte → ressource) ; test
   `tests/abris.rs::neige_altitude_renvoyee_au_gpu`. `rustfmt` passé (sans cargo).
   Au créneau : `cargo clippy -p mcf_meteo --features rendu --tests -j 2`, `cargo test -p mcf_meteo --features
   rendu --test abris -j 2`, puis `cargo check -p mcf_editor -j 2` ; capture d'un sommet enneigé ; mettre à jour
   `vegetation.md` § 10 (ressource `NeigeAltitudeRendu`) ; commit.
   Reste hors Nature : le jeu (`mcf_monde/src/rendu/revetement.rs`) doit aussi poser `NeigeAltitudeRendu` →
   le dire à Engine / Boss dans le compte rendu.
2. Onglet Nature de l'éditeur : `mcf_editor/src/conception/mod.rs` (`enum Etape` l. 147 : ajouter `Nature` entre
   `Sol` et `Quartiers` ; `enum Outil` l. 242), `ui.rs` (`barre_outils` l. 98, `Etape::Sol => sol_outils` l. 515).
   **Prévenir Engine par SendMessage avant de toucher la barre d'outils.** Modifs de carte par
   `Carte::remplacer_vegetation` / transaction `tx.vegetation()` (une étape d'historique = un geste).
En attendant sans compiler : préparer le code de ces deux tâches dans le worktree, sans le commiter non testé.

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
