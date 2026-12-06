# Refonte visuelle de l'éditeur (E-21) — Carte, Scènes, Interfaces

Demande d'Aroun, 2026-12-06 : « l'éditeur n'est pas beau du tout, on peut faire bien mieux ». Même pour un outil
interne, les gens qui travaillent avec doivent avoir plaisir à l'ouvrir. Points cités : sections de couleurs
différentes « pas clean », pinceaux de peinture du sol rangés dans le relief, beaucoup de petites incohérences.
L'éditeur d'interfaces « fait 2008 » : il demande une vraie refonte. Les trois modules sont concernés.

État (2026-12-06) : U1 et U2 faits, coques communes de U3 (Scènes) et U4 (Interfaces) faites ; reste U3 (inspecteur en cartes) et U4 (canevas mis en scène, inspecteur en sections). Avis d'Aroun sur les captures : « c'est bien mieux comme ça ». Décisions prises par Engine (Aroun délègue).

## Constat (audit du code, 2026-12-06)

1. **Pas de système de style** : le thème tient en 15 lignes (`moteur.rs::styler`), et 47 couleurs sont écrites en
   dur dans les modules (`Color32::from_rgb` dans `ui.rs`, `outils.rs`, `main.rs`, `notifications.rs`…).
2. **Arc-en-ciel des étapes** : chaque étape de la carte a sa couleur (bleu, vert, orange, violet, bleu, turquoise),
   en gros blocs pleins. Le regard ne sait plus où aller.
3. **Rangement** : l'étape Relief mélange quatre métiers (sculpter, peindre le sol, eau et grottes, marqueurs).
4. **Deux barres en haut** (onglets du moteur + barre du module) et une barre de module en `horizontal_wrapped` de
   ~20 boutons : elle passe sur deux lignes selon la largeur, boutons avec ou sans icône, sans groupes.
5. **Textes cassés** : bulles d'aide avec ~20 espaces au milieu (continuation de ligne sans `\`), noms différents
   pour la même chose (« MCF Editor · … » dans les modules, « MCF Engine » dans la barre), apostrophes mélangées
   (’ et ').
6. **Aide toujours affichée** : longs paragraphes gris sous chaque outil, qui poussent les réglages vers le bas.
7. **Réglages** : curseurs egui avec le libellé à droite, largeurs variables : les colonnes ne s'alignent pas.
8. **Interfaces et Scènes** : même structure brute (titres `heading`, boutons texte en vrac, cases à cocher dans la
   barre), canevas sans mise en scène (pas de fond, pas de règle, pas d'ombre de l'écran).

## Décisions

### Système de style unique : `mcf_editor/src/theme.rs`
- **Jetons** (une seule source, aucun `Color32` en dur dans les modules après la refonte) :
  - fonds : `fond_app` (le plus sombre, derrière les panneaux), `panneau`, `surface` (cartes, champs),
    `surface_haute` (survol), `bord` (traits fins) ;
  - texte : `texte`, `texte_doux`, `texte_faible` ;
  - **un seul accent** : le **cyan du moteur** (#53DDF2), celui du logo `mcf/branding/icone_256.png` et du thème du
    prototype 2D (`mcf-2d-rp-/resources/themes/main_theme.tres`), sur des neutres bleu nuit ; l'ancien orange de
    l'éditeur n'avait pas de lien avec l'identité du moteur (l'orange reste celle du logo du studio) ;
  - sélection de texte et curseurs remplis : cyan sourd (`SELECTION`), pour garder le texte clair lisible ;
  - sens : `succes`, `info`, `attention`, `erreur` (repris des notifications, qui sont déjà soignées).
- Contrastes vérifiés par un test (`theme::tests`) : texte ≥ 7:1, texte doux ≥ 4,5:1, texte faible ≥ 4:1.
- **Typographie** : Mona Sans (déjà embarquée). **Constat** : l'axe `wght` de Mona Sans vaut 200 par défaut, donc
  tout l'éditeur s'affichait en extra-fin. Texte courant à 420 ; titres en demi-gras (620) par l'axe `wght`
  (egui 0.36 : `FontTweak::coords`), famille `FontFamily::Name("titre")`. Corps 14, petit 12, titres de section
  11,5 en capitales espacées (`texte_faible`), titre de panneau 16 demi-gras. Chiffres en Fira Mono.
- **Espacements** : échelle 4 / 8 / 12 / 16 ; rayons 4 (champs, boutons), 6 (cartes), 8 (fenêtres) ; ombres
  douces seulement sur les fenêtres et menus flottants.
- **Composants partagés** (fonctions du module `theme`) :
  - `barre_titre_panneau` : titre de panneau + actions à droite ;
  - `section` : titre en capitales + contenu, repliable si utile, aide dans une bulle « ? » au lieu d'un
    paragraphe permanent ;
  - `reglage` : ligne alignée « libellé (colonne fixe) | contrôle | valeur », pour tous les curseurs ;
  - `tuiles` : grille d'outils (icône + libellé, taille fixe, état actif à l'accent) ;
  - `segmente` : contrôle segmenté (choix exclusif court : vue, pinceau / zone) ;
  - `bouton_outil` : bouton d'icône de barre d'outils avec bulle et raccourci ;
  - `pastille` : petit rond de couleur (revêtements, familles), à la place du texte coloré.

- **Icônes** : police **Lucide** 1.88.0 (ISC, `assets/polices/lucide-ISC.txt`), le même jeu de dessins que les
  icônes du prototype 2D (`resources/icons/menu`, trait de 2 px sur 24 px), mais complet (≈ 1 500 icônes, dont
  annuler, calques, aimant, hélicoptère…). Constantes dans `icones.rs`. Les emoji restent en secours seulement ;
  4 emoji de l'éditeur (⛰ 🧲 🪄 🪑) n'existaient dans aucune police embarquée et s'affichaient en carré vide :
  remplacés.
- **Logo** : `mcf/branding/icone_48.png` (réduit de `icone_256.png`) dans la barre du haut.

### Coque commune aux trois modules
- **Barre du haut du moteur** (38 px, la plus sombre) : logo + « MCF Engine » + onglets des modules (Carte, Scènes,
  Interfaces) soulignés d'accent ; à droite, temps de la session (menu : cumuls).
- **Barre d'outils du module** (40 px) : nom du document + point « non enregistré », annuler / refaire /
  enregistrer en icônes, puis les groupes du module séparés par un trait fin ; sous 1 600 px de large, les boutons
  gardent l'icône seule (la bulle donne le libellé et le raccourci). Une seule ligne, jamais de retour à la ligne.
- **Barre d'état** (24 px) : message avec icône de sens, coordonnées et temps en Fira Mono à droite.

### Carte
- **Rail des étapes** (colonne de 64 px à gauche) : icône + nom court, une couleur (l'accent) pour l'étape active,
  barre de 3 px à gauche de l'étape active. Le contenu de l'étape va dans le panneau voisin, sous son titre.
  Fin des blocs de couleur.
- **Étapes rangées par métier** (8 au lieu de 6, touches 1 à 8) :
  1. Cadre — créer, ouvrir, calques de référence ;
  2. Relief — pinceaux de sculpture seulement ;
  3. Eau — rivières, cascades, grottes et souterrains ;
  4. Réseau — routes, lignes électriques ;
  5. Sol — peinture du sol (pinceau, zone), après les routes et le terrain ;
  6. Quartiers ;
  7. Bâti — bâtiments, objets, **marqueurs** (un marqueur se pose à côté du lieu qu'il désigne) ;
  8. Exporter.
- **Barre d'outils** : groupe Vue (contrôle segmenté Plan | Plan + 3D | 3D, Recentrer, Affichage) ; groupe Aimant ;
  groupe Essais (Se promener, Naviguer, Conduire, Piloter : icônes + raccourcis) ; à droite Météo, Bibliothèque,
  Raccourcis.
- **Inspecteur** : en-tête avec le type et le nom de la sélection ; sections ; statistiques et historique
  repliés en bas ; état vide explicite (« Rien de sélectionné » + astuce).
- Revêtements du sol : pastille de couleur + nom, gomme en dernier, en tuiles.

### Scènes
- Même coque. Panneau gauche : scènes du projet (liste avec recherche) puis hiérarchie (icônes alignées, indentation
  à guides fins). Inspecteur : composants en cartes repliables (Transformation, Modèle, Lumière…), en-tête avec
  icône et nom modifiable. Menu « Ajouter » en tuiles par genre.

### Interfaces (refonte complète)
- Même coque. **Palette d'éléments** en tuiles dans le panneau gauche (Panneau, Texte, Bouton, Image, Barre, puis
  Contrôles), au-dessus de la hiérarchie : fin de la rangée de boutons dans la barre.
- **Canevas mis en scène** : fond sombre à motif discret, écran de référence posé dessus avec une ombre, règles en
  haut et à gauche (graduations en px), guides d'accroche à l'accent, poignées de redimensionnement carrées
  blanches bordées d'accent, cadre de sélection net.
- Grille, magnétisme, contours, zoom : contrôles compacts en bas à droite du canevas (comme Figma), pas dans la
  barre du haut. Ligne d'aide des gestes : dans la bulle « ? » du canevas.
- Inspecteur en sections (Position et taille avec champs X / Y / L / H côte à côte, Ancre en grille 3 × 3 cliquable,
  Apparence, Texte, Action).

### Ressources à reprendre ensuite (proposées par Aroun, 2026-12-06)
- Vignettes réelles des revêtements de l'étape Sol (bitume, gravier, dalles…) tirées des matériaux Poly Haven
  (`I:/game_dev/assets/MCF-Rp/materials/polyhaven`, CC0), réduites à 64 px, à la place des pastilles de couleur.
- Tuiles 2D `I:/game_dev/assets/2D_RP/Textures` (64 et 128 px : bois, eau, herbe, métal, neige, roche, routes, sols
  urbains, terre) : trop petites pour le sol 3D ; utiles pour le Plan, la minimap et les vignettes. Licence à noter
  avant usage.

## Modèle de permissions et menaces

Sans changement : la refonte ne touche que l'affichage. Aucune lecture ni écriture de fichier nouvelle, aucun accès
réseau. Les textes affichés venant d'une carte, d'une scène ou d'une interface restent des données (pas
d'interprétation). Risque principal = **régression de fonction** (un outil devient introuvable) : chaque étape garde
toutes les fonctions et leurs raccourcis, vérifiés par la liste ci-dessous et les tests existants.

## Étapes et critères de fin

- **U1** — `theme.rs` (jetons, polices, style egui complet, composants) + coque commune (barre du haut unique,
  barre d'état). Critère : captures avant / après des trois modules, clippy `-D warnings` et tests de `mcf_editor`
  verts.
- **U2** — Carte : rail des étapes, étapes rangées (Relief / Eau / Sol / marqueurs dans Bâti), barre d'outils
  groupée, réglages alignés, aides en bulles, textes corrigés, inspecteur. Critère : captures de chaque étape,
  toutes les fonctions présentes (liste des outils comparée avant / après), raccourcis 1 à 8.
- **U3** — Scènes. Critère : captures, fonctions présentes.
- **U4** — Interfaces : palette, canevas mis en scène, inspecteur. Critère : captures, glisser / redimensionner /
  aperçu essayés à l'écran.

Après chaque étape : exe d'Aroun refait, avis d'Aroun sur les captures avant l'étape suivante si possible.
