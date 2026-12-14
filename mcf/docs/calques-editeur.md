# Calques de l'éditeur (lot S1)

Consigne C-2026-12-13-E7, lot S1 (décision de Boss, `pistes-sig-audit.md`). État : **S1 a, S1 b, S1 c faits** (PR #237, #238, S1 c). Code : étapes S1 a à
S1 c ci-dessous, une PR par étape.

## But

Dans le panneau **Affichage** existant : pour chaque catégorie, un **œil Plan**, un **œil 3D** et un **cadenas**.
- Œil fermé : la catégorie n'est plus dessinée dans cette vue.
- Cadenas fermé : la catégorie ne se sélectionne plus (clic, Ctrl+clic, rectangle), dans les deux vues.
- Une catégorie cachée dans une vue ne se sélectionne pas **dans cette vue** (on ne choisit pas ce qu'on ne voit
  pas). Elle reste sélectionnable dans l'autre vue si son œil y est ouvert.

## Décisions (Engine)

- **État local à l'éditeur**, ressource Bevy `Calques`. Rien dans la carte, rien dans le format, aucune migration.
- Pas enregistré entre deux lancements en S1 : chaque lancement part de « tout visible, rien verrouillé ». Donc
  aucun fichier lu, aucune nouvelle entrée non fiable. (Si Aroun le demande plus tard : même méthode que
  `affichage.txt`, lecture bornée, écriture atomique.)
- Le cadenas de catégorie ne remplace pas le `verrou` par objet (bâti, décor, tronçons) : les deux s'ajoutent.
- La sélection déjà faite reste quand on verrouille ou cache sa catégorie ; elle se vide seulement si l'objet
  disparaît. Raison : pas d'effet surprise sur l'inspecteur ouvert.
- Les outils de création (tracer une route, poser un objet) ne sont pas bloqués par le cadenas : il protège de la
  sélection seulement.
- Végétation : pas dans l'éditeur de `main` à ce jour (branches `vegetation/*`). Elle prendra une ligne quand elle
  arrivera.

## Catégories (ordre du panneau)

| Catégorie | Sélection concernée | Plan | 3D |
|---|---|---|---|
| Routes | `Selection::Troncon`, poignées | peinture du Plan (`sol_peint`) + repères | revêtement dans le shader du terrain (`mcf_monde::rendu::revetement`) |
| Réseau électrique | `Selection::LigneElectrique` | gizmos (`outils::dessiner`) | gizmos |
| Bâti | `Selection::Batiments` | maillages `Partie::Bati` (`scene.rs`) | blocs `Partie::Bati` + modèles (`modeles.rs`) |
| Décor | `Selection::Objets` | marques (`decor.rs`) | modèles (`decor.rs`) |
| Quartiers | `Selection::Quartier`, sommets de zone | voile `Partie::Quartiers` | — |
| Rivières et grottes | `Selection::Riviere`, `Selection::Grotte`, points | eau du Plan (`paysage.rs`) | eau, rideaux, parois (`paysage.rs`) |
| Marqueurs | `Selection::Marqueur` | piquets (gizmos) + noms | piquets + noms |
| Peinture du sol | — (outil Pinceau) | aplats du Plan (`sol_peint`) | revêtements peints (`revetement`) |

## Méthode d'affichage

- **Entités** (bâti, décor, quartiers, eau) : composant `Calque { categorie, couche }` posé à la création, à côté de
  `RenderLayers::layer(couche)`. Un système remet `RenderLayers` à `layer(couche)` ou à `none()` quand `Calques`
  change ou quand une entité `Calque` arrive (`Added`). Il ne touche pas `Visibility` (déjà pilotée par les portées
  et `VisibilityRange`). Les enfants des scènes glTF reçoivent `Calque` au même endroit que leur `RenderLayers`.
- **Gizmos** (marqueurs, réseau électrique, repères de sélection) : la fonction de dessin lit `Calques` et saute la
  catégorie cachée dans la vue (Plan : `GizmosPlan*`, 3D : `Gizmos*`).
- **Routes et peinture du sol** : dessinées dans le shader du terrain. Étape S1 b (fait) : **aucun changement de
  shader**. Les deux shaders (Plan : `plan_peint.wesl`, 3D : `mcf_meteo` `materiau_meteo.wesl`) ont déjà un drapeau
  d'activité : `routes_zone.w < 1` → routes ignorées ; `peinture.w ≤ 0,5` → peinture ignorée. `sol_peint.rs` met ce
  `w` à 0 dans les matériaux de la vue dont l'œil est fermé et garde les vraies valeurs dans la tuile. Le masque est
  repris seulement quand l'œil des routes ou de la peinture change (les autres catégories ne renvoient rien au GPU).
  `mcf_meteo`, `mcf_monde` et le jeu ne changent pas : coût nul dans le jeu.

## Méthode de sélection

- Une fonction pure `Calques::selectionnable(categorie, vue) -> bool` = cadenas ouvert **et** œil ouvert dans la vue
  du clic.
- `selectionner`, `selectionner_au_sol` et `fin_rectangle` (`outils.rs`) reçoivent la vue du clic et sautent les
  catégories non sélectionnables. Les poignées d'un tronçon, les sommets de zone et les points de rivière suivent la
  catégorie de leur objet.
- Le rectangle garde son ordre (bâti avant décor) : un bâti verrouillé laisse passer le décor.

## Permissions et menaces

- Qui voit quoi : état local à la session de l'éditeur, jamais écrit, jamais envoyé (ni carte, ni réseau, ni pont
  distant en lecture seule).
- Menace : un objet caché ou verrouillé modifié sans le voir. Mesure : la sélection est filtrée à la source
  (clic, rectangle, « Sélectionner les mêmes ») ; « Sélectionner les mêmes » ne prend pas les objets d'une
  catégorie verrouillée (test).
- Menace : un objet oublié caché, pris pour un objet supprimé. Mesure : le bouton Affichage de la barre porte un
  point quand une catégorie est cachée ou verrouillée ; une ligne « Tout afficher, tout déverrouiller ».
- Aucune nouvelle entrée de fichier en S1.

## Étapes

| Étape | Contenu | Preuve |
|---|---|---|
| S1 a | `Calques` + lignes du panneau Affichage ; cadenas dans le clic, le rectangle et « Sélectionner les mêmes » ; œil des entités (bâti, décor, quartiers, eau) et des gizmos (marqueurs, réseau électrique) | tests de `selectionnable` et du filtrage (clic, rectangle) ; CI verte ; Aroun essaie |
| S1 b | œil des routes et de la peinture du sol (drapeau `w` des uniformes du Plan et du terrain, sans changement de shader) | test du tampon / uniforme ; CI verte ; capture avant / après |
| S1 c | mesure brute du temps de sélection au clic et au rectangle sur une copie de la carte d'Aroun (journal `info!` en ms, 20 clics, 5 rectangles) | tableau brut ici ; `rstar` seulement si la grille est trop lente (décision de Boss) — **fait** (2026-12-14), pas de `rstar` |

## Mesure S1 c (2026-12-14, brute)

Éditeur release du PC (LTO coupé, commit 4950b9757 = `main` 7091c83d1 + journal), Ryzen 7 3700X. Copie de la carte
d'Aroun (`ma_carte` : **73 bâtiments, 483 objets de décor, 102 tronçons**), vue Plan + 3D sur la ville
(Plan 0,6 m/px, 3D à 450 m, tangage 50°). Gestes rejoués dans la fenêtre par un commit d'essai temporaire (jamais
poussé), Maj+clic. Journal `mcf_editor::mesure_selection` : le **clic** compte le rayon vers le bâti et
`selectionner` ; le **clic au sol** (clic sans objet, relâché sans bouger) et le **rectangle** comptent
`fin_rectangle`. L'appui qui commence un rectangle compte aussi comme un clic. 4 des 20 clics sont tombés sur le
gizmo de l'objet déjà sélectionné : ce chemin sort avant le journal, donc pas de ligne.

| Geste | Nombre | Médiane (ms) | Max (ms) | Valeurs brutes (ms) |
|---|---|---|---|---|
| Clic (Plan et 3D) | 21 | 0,062 | 1,949 | 1,949 · 0,072 · 0,034 · 0,044 · 0,067 · 0,043 · 0,034 · 0,063 · 0,060 · 0,056 · 1,856 · 0,095 · 0,040 · 0,091 · 0,079 · 0,062 · 0,030 · 0,046 · 0,169 · 0,103 · 0,056 |
| Clic au sol | 8 | 0,086 | 3,610 | 3,610 · 0,092 · 0,138 · 0,063 · 0,038 · 0,085 · 0,086 · 0,057 |
| Rectangle | 5 | 0,109 | 2,109 | 2,109 (32 bâtiments) · 1,907 (rien) · 0,109 (8) · 0,109 (1) · 0,094 (2) |

Lecture :
- Sur cette carte, tout geste reste sous **4 ms** (une image à 60 i/s = 16,7 ms). Les 5 valeurs entre 1,8 et
  3,6 ms : premier clic du Plan, premier clic de la 3D, premier clic au sol, deux premiers rectangles. Cause
  probable : caches dérivés de la carte remplis au premier appel. Pas vérifié.
- **Décision : pas de `rstar`.** La grille suffit pour cette carte.
- **Pas mesuré** : la carte cible (169 000 bâtiments). `candidats_rectangle` parcourt tous les bâtiments et tous
  les objets à chaque rectangle (pas d'index) : le coût grandit avec leur nombre. À refaire sur la carte du banc
  « grosse carte » (`bancs-essai.md`) quand elle aura son bâti. Le journal reste en place pour cela.

## Ce qui n'est pas vérifié

- Écrit par lecture du code de `main` (a42974e4f), sans build ni essai.
- Le point « enfants glTF » de `decor.rs` et `modeles.rs` est à confirmer dans le code avant S1 a.
