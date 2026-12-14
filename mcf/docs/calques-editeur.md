# Calques de l'éditeur (lot S1)

Consigne C-2026-12-13-E7, lot S1 (décision de Boss, `pistes-sig-audit.md`). État : **spec**. Code : étapes S1 a à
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
| S1 c | mesure brute du temps de sélection au clic et au rectangle sur une copie de la carte d'Aroun (journal `info!` en ms, 20 clics, 5 rectangles) | tableau brut ici ; `rstar` seulement si la grille est trop lente (décision de Boss) |

## Ce qui n'est pas vérifié

- Écrit par lecture du code de `main` (a42974e4f), sans build ni essai.
- Le point « enfants glTF » de `decor.rs` et `modeles.rs` est à confirmer dans le code avant S1 a.
