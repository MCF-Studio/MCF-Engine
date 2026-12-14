# Aimant géométrique de l'éditeur (lot S2)

Consigne C-2026-12-14-E8, lot S2 (décision de Boss, `pistes-sig-audit.md`). État : **S2 a** (PR #240), **S2 b** (PR #241) et **S2 c** faits. Code : étapes S2 a à
S2 c ci-dessous, une PR par étape.

## But

Le bouton 🧲 du bandeau existe déjà (`gizmo.rs::Aimant` : crans de position, hauteur, rotation). S2 lui ajoute
l'accroche **géométrique** : un point posé ou glissé saute sur la géométrie proche de la carte.
- Priorité : **sommet > intersection > segment** (arête la plus proche). Sinon le point reste libre.
- Tolérance en **pixels**, convertie en mètres selon le zoom de la vue du geste (même calcul que
  `outils.rs::marge_ecran_m`). Défaut : 10 px.
- **Repère visuel** sous le curseur : carré (sommet), croix (intersection), triangle (segment), dans le Plan et la 3D.
- Alt tenu ou 🧲 coupé : aucune accroche (comportement actuel).

## Décisions (Engine)

- **Rust pur** dans `mcf_editor` (module `conception/accroche.rs`, fonctions pures + tests). Pas de crate `geo` :
  calcul en `f64`, ordre de parcours fixe (identifiants triés), donc résultat identique au bit près d'une machine à
  l'autre.
- **Cibles** : empreintes du bâti, zones libres (quartiers), points des rivières et des grottes, lignes électriques.
  Les routes gardent leur accroche à elles (`reseau.rs::Ancre`) : l'outil Tracer ne change pas.
- **Calques** (S1) : une catégorie cachée dans la vue du geste n'attire pas (on n'accroche pas ce qu'on ne voit
  pas). Le cadenas ne change rien : il protège de la sélection, pas de l'accroche.
- **Index** : grille régulière existante `mcf_carte::grille::Grille` (cases de 64 m), refaite seulement quand les
  révisions de la carte changent (`Carte::revisions`). Pas de `rstar` : la mesure S1 c dira si la grille suffit.
- **Rien dans la carte, rien dans le format** : l'aimant change seulement la valeur du point avant la commande
  habituelle (`ajouter_zone`, `tracer_riviere`, `remodeler_zone`…). Toutes les validations restent (polygone simple,
  bornes, nombre de points).
- Réglage de tolérance : état local à l'éditeur, pas enregistré en S2 (même règle que les calques).

## Gestes concernés

| Étape | Geste | Point accroché |
|---|---|---|
| S2 a | clic des outils Zone libre, Zone de sol, Rivière, Grotte, Ligne électrique | le point posé |
| S2 a | glisser d'un sommet de zone libre (`CibleGlisse::SommetZone`), d'un point de rivière ou de grotte | le point glissé |
| S2 b | glisser direct du bâti et du décor, flèches X / Z et carré libre du gizmo | le sommet de l'empreinte (ou la position de l'objet) le mieux accroché ; il passe avant les crans de grille ; sur une flèche, seule la composante de son axe ; pas de repère dessiné (le bâtiment saute visiblement) ; sélection de plus de 2000 points : crans seuls |

## Permissions et menaces

- Qui voit quoi : état local à la session de l'éditeur, jamais écrit, jamais envoyé (ni carte, ni réseau, ni pont
  distant).
- Menace : un point accroché crée un polygone invalide (sommets confondus, bords qui se croisent). Mesure : les
  validations actuelles de `mcf_carte` restent la seule porte d'écriture ; un point accroché égal au point
  précédent est refusé avant l'envoi (test). Le clic sur le dernier point qui termine le tracé compare le point
  **brut**, pas le point accroché (sinon une accroche au point précédent terminerait le tracé par surprise).
- Menace : coût par image sur une grande carte (169 000 bâtiments en cible). Mesure : grille indexée, recherche
  limitée à la boîte de tolérance, calcul seulement quand le curseur bouge ; temps mesuré en S2 c (journal `info!`).
- Aucune nouvelle entrée de fichier.

## Étapes

| Étape | Contenu | Preuve |
|---|---|---|
| S2 a | `accroche.rs` (sommet, intersection, segment, priorité, tolérance), index par grille, branchement aux points posés et glissés, repère visuel | tests purs (priorité, tolérance, déterminisme, point égal au précédent, calque caché) ; CI verte ; essai court |
| S2 b | accroche du gizmo de déplacement (bâti, décor) : sommet de l'empreinte vers cible | tests de la translation accrochée ; CI verte ; capture |
| S2 c | réglage de la tolérance (px) dans le bandeau de l'aimant ; mesure brute du temps d'accroche sur une copie de la carte d'Aroun | tableau brut ici |

## Mesure S2 c (2026-12-14, brute)

Éditeur release du PC (LTO coupé), commit 90cad05ce + commit d'essai temporaire (rejeu de gestes, journal toutes
les 20 accroches au lieu de 300 ; jamais poussé). Copie de la carte d'Aroun (`ma_carte` : 73 bâtiments, index de
**292 segments de bâti**, 0 de quartiers). Plan à 0,6 m/px, tolérance 10 px (6 m). 18 glissers de bâtiments,
dont 60 images avec accroche calculée (index compris). Journal `mcf_editor::mesure_aimant` :

| Lot | Accroches | Moyenne (ms) | Max (ms) | Segments examinés au plus |
|---|---|---|---|---|
| 1 | 20 | 0,048 | 0,477 | 13 |
| 2 | 20 | 0,042 | 0,335 | 12 |
| 3 | 20 | 0,028 | 0,082 | 22 |

Lecture :
- Sur cette carte, une accroche coûte moins de 0,5 ms par image (budget 16,7 ms à 60 i/s).
- Vu à l'écran : les bâtiments glissés se collent aux sommets et aux bords des voisins (capture
  `s2-apres-18-gestes-plan.png`). Le déplacement obtenu n'est pas un multiple du cran de 0,1 m : c'est l'aimant
  géométrique qui l'a fixé. Exemple : bâtiment 9800acf9…, déplacé de (+7,30 ; +10,59) m.
- Constat : plusieurs bâtiments accrochés empiètent sur une route (contour rouge). L'aimant ne contrôle pas les
  routes ; l'avertissement existant le signale. Le contrôle de la carte (S4) couvre ce cas.
- **Pas mesuré** : la carte cible (169 000 bâtiments, environ 700 000 segments). Le temps de reconstruction de
  l'index après une modification du bâti n'est pas mesuré non plus.

## Ce qui n'est pas vérifié

- Écrit par lecture du code de `main` (7091c83d1), sans build ni essai.
- Liste exacte des sources de segments pour les zones de sol : la peinture du sol est un raster, sans polygone
  gardé ; elle n'est donc **pas** une cible.
