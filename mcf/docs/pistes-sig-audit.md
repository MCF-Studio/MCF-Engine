# Pistes SIG (QGIS) : audit de l'éditeur

Consigne C-2026-12-13-E6 (Boss). Étude seulement : aucun code. Source : `mcf/docs/pistes-sig-qgis.md` (document
d'Aroun, copié tel quel). Audit fait sur `origin/main` du 2026-12-13, par lecture du code (`git grep`), sans
exécution ni mesure.

## Cadre (décision de Boss)

- Le document est un catalogue, pas un cahier des charges.
- Une piste entre seulement si elle devient un geste ou un outil de l'éditeur actuel (bouton, mode, panneau
  existant). Pas de nouveau concept sans gain clair. Pas d'interface nodale.
- Rust pur d'abord (`geo`, `rstar`, `geojson`). GDAL, PROJ, GEOS : jamais dans le jeu ni le serveur ; au plus un
  outil d'import à part, plus tard.
- Aucun changement de format de carte sans migration testée.
- Boss choisit les lots. Cette étude ne propose pas de tri final.

## Décision de Boss (C-2026-12-13-E7, 2026-12-13)

Aroun délègue le choix des lots à Boss. Une PR par lot, CI verte, un essai court à l'écran par lot.

1. **Avant S1** : donnée de façade pour la station-service. Champ optionnel et borné `portes_exterieures` dans la
   fiche du catalogue : noms de nœuds `-col` toujours traités comme des portes extérieures (GasStation_Door_02,
   porte extérieure à 2,12 m de l'arête). Test sur la station. Pas de nouvelle limite.
2. **S1 Calques** (≈ 3,5 j) : œil (Plan et 3D séparés) et cadenas par catégorie dans le panneau Affichage. État
   local à l'éditeur, pas dans la carte. Mesure brute du temps de sélection au clic et au rectangle sur une copie
   de la carte d'Aroun.
3. **S2 Aimant** (≈ 5,5 j) : même bouton 🧲 ; priorité sommet > intersection > segment, pour le bâti, les
   contours, les zones et les quartiers ; tolérance en pixels convertie en mètres ; repère visuel. Rust pur, pas de
   `geo` sauf besoin prouvé (déterminisme au bit près).
4. **S3 Mesurer** (≈ 3 j) : outil « Mesurer » (distance, surface, dénivelé) et cotes (longueur, angle) pendant
   un tracé, saisie d'une longueur au clavier.
5. **S4 Contrôle de la carte** (≈ 8 j) : panneau « Contrôle » (vue, sélection ou carte entière), clic = caméra et
   sélection. Règles : chevauchement de bâtiments, objet sous le terrain ou qui flotte, bâtiment sur une route,
   route non raccordée (exception « impasse voulue »), asset absent, polygone invalide, avertissements des
   fondations. Aucune correction automatique dans ce lot.
6. Puis **E2 ensembles** (inchangé).
7. Ensuite : **S5** affichage du terrain (pentes en couleur avec légende en %, courbes de niveau, estompage dans le
   Plan) ; **S6** retouche manuelle protégée d'un objet généré, ligne « Origine », « Sélectionner les mêmes » avec
   critère ; **S7** import : relief PNG 16 bits, puis import / export GeoJSON dans un outil à part (jamais dans le
   jeu ni le serveur).

**Refusé pour le moment** : arbre de calques libre, polygones à trous et multipolygones (format), hydrologie,
interface nodale, GDAL / PROJ / GEOS, GeoPackage, compilateur incrémental. `rstar` seulement si la mesure de S1
montre la grille trop lente.

## Ce que l'éditeur a déjà (résumé)

- **Index spatial** : grille régulière `mcf_carte::grille` (polygones proches d'une boîte). Utilisée par la carte
  (`carte.rs`) et le relevé. Pas de R*-tree. La sélection au clic parcourt ses candidats
  (`outils.rs::plus_proche_dans_rayon`).
- **Aimant** : crans de position, hauteur et rotation pour le gizmo (`gizmo.rs::Aimant`, bouton 🧲, Alt = libre).
  Routes : un point cliqué s'accroche à un nœud, à un tronçon ou reste libre (`reseau.rs::Ancre`), avec une
  distance d'accroche ; chaque croisement crée un carrefour.
- **Annulation** : historique de la carte, 300 étapes et une borne en octets (`carte.rs::HISTORIQUE_MAX`), une
  étape par geste (`outils.rs`).
- **Calques de référence** : images posées sous le Plan et drapées en 3D, jamais source de vérité
  (`mcf_carte::references`, `conception/references.rs`). Relevé assisté par couleur, avec validation un par un
  (`releve.rs`). Conversion d'une image en carte couleurs et relief proposé (`conversion.rs`). Relief tiré d'une
  image en niveaux de gris (`relief_image.rs`).
- **Analyse du terrain** : courbes de niveau et estompage dans le plan exporté (`relief.rs` 1416-1484,
  `export.rs`). Pente utilisée par la végétation (`mcf_vegetation::generation`, `pente_max` par espèce), par les
  carrefours (8 %) et par les fondations.
- **Urbanisme** : îlots dérivés du réseau (`ilots.rs`), quartiers par famille et densité (`quartiers.rs`,
  `gabarits.rs`), lotissement déterministe par graine (`lotissement.rs`), correspondances d'identifiants quand un
  générateur remplace un élément (`correspondances.rs`).
- **Géométrie** : `mcf_geo` (polygones simples : aire, appartenance, intersections, triangulation, retrait ;
  tracés à rayon ; rubans ; carrefours). Calcul identique au bit près sur Windows et Linux (`libm`).
- **Validation** : validation stricte des calques au chargement (`mcf_map::validate`, `mcf_carte::io`) ;
  avertissements ponctuels (fondations : jupe trop haute, escalier ou rampe coupés). Pas de panneau d'erreurs de
  carte.
- **Sélection** : rectangle de sélection, « Sélectionner les mêmes » (`semblables.rs`), copier / coller
  (`copier.rs`).
- **Affichage** : portées d'affichage (distance, détail, routes) et vie marine (`affichage.rs`). Pas d'arbre de
  calques avec visibilité ou verrou par catégorie.
- **Formats** : JSON MCF par cellule, relief en tuiles / pages (`relief_fichiers.rs`), empreinte SHA-256 de la
  carte (`empreinte.rs`), export de tuiles PNG et minimap (`export.rs`). Aucun GeoJSON, GeoTIFF, GeoPackage. Un
  import OSM existe en exemple non suivi dans le dossier principal (`mcf_carte/examples/importer_osm.rs`), pas sur
  `main`.

## Matrice

États : **là** = utilisable aujourd'hui ; **partiel** = une partie existe ; **manque** = rien.
Coût en jours d'Engine, estimation grossière (± 50 %), tests compris, sans essai à l'écran. Gain : pour Aroun
dans l'éditeur. Licences : celles des crates citées (à revérifier avec `cargo deny` avant tout ajout).

### Calques et attributs (§ 3.1)

| Fonction | État (fichier) | Geste proposé dans l'éditeur | Crate | Dépendance | Coût | Gain | Risque | Licence |
|---|---|---|---|---|---|---|---|---|
| Visibilité par catégorie (routes, bâti, décor, végétation, eau, marqueurs, peinture) | manque (`affichage.rs` : portées seulement) | Cases « œil » dans le panneau Affichage existant, Plan et 3D séparés | mcf_editor | aucune | 2 | fort : lisibilité des zones denses | faible (local, pas dans la carte) | — |
| Verrou par catégorie | manque | Cadenas à côté de l'œil : la catégorie ne se sélectionne plus | mcf_editor | aucune | 1,5 | fort : pas de clic sur le mauvais objet | faible | — |
| Verrou par objet (ni déplacé, ni supprimé, ni régénéré) | là (`verrou` du bâti, du décor et des tronçons ; case « Verrouillé » de l'inspecteur, `ui.rs`) | — (option : clic droit « Verrouiller ») | — | — | 0 | — | — | — |
| Opacité par catégorie | manque | Curseur dans le même panneau | mcf_editor | aucune | 1 | faible | faible | — |
| Arbre de calques avec groupes et ordre libres | manque | (aucun geste simple : nouveau concept) | mcf_carte | aucune | 8+ | faible | fort : format de carte, migration | — |
| Table d'attributs et édition en masse | partiel (inspecteur + « Sélectionner les mêmes ») | Inspecteur multi-sélection : une valeur commune s'applique à tous | mcf_editor | aucune | 3 | moyen | moyen (une étape d'historique par lot) | — |
| Filtre de sélection par attribut (classe de route, famille, fiche) | partiel (`semblables.rs` : même type) | « Sélectionner les mêmes » avec choix du critère | mcf_editor | aucune | 1,5 | moyen | faible | — |
| Provenance d'un objet (manuel / généré / importé) | partiel (`origine` du bâti) | Ligne « Origine » dans l'inspecteur, filtre de sélection | mcf_carte | aucune | 1 | moyen | faible | — |
| Retouche manuelle protégée d'un objet généré | partiel (lotissement respecte les bâtiments manuels) | Toute retouche d'un objet généré le passe en « manuel » | mcf_carte | aucune | 2 | fort : un recalcul n'efface plus une retouche | moyen | — |
| Annulation transactionnelle | là (`carte.rs`) | — | — | — | 0 | — | — | — |

### Dessin vectoriel et CAO légère (§ 3.2)

| Fonction | État (fichier) | Geste proposé | Crate | Dépendance | Coût | Gain | Risque | Licence |
|---|---|---|---|---|---|---|---|---|
| Aimant sur grille (position, rotation) | là (`gizmo.rs::Aimant`) | — | — | — | 0 | — | — | — |
| Aimant des routes sur nœud et tronçon | là (`reseau.rs::Ancre`) | — | — | — | 0 | — | — | — |
| Aimant sur sommet (bâti, contours, zones de végétation, quartiers libres) | manque | Même bouton 🧲 : le point posé saute au sommet le plus proche, repère visuel | mcf_editor, mcf_carte | aucune (grille existante) | 2 | fort : limites communes propres | faible | — |
| Aimant sur segment (arête la plus proche) | partiel (routes seulement) | Idem, priorité sommet > intersection > segment | mcf_editor | aucune | 1,5 | fort | faible | — |
| Aimant sur intersection | manque | Idem | mcf_editor, mcf_geo | aucune | 1,5 | moyen | faible | — |
| Tolérance en pixels convertie en mètres selon le zoom | partiel (rayon au clic, `outils.rs`) | Réglage unique dans le bandeau de l'aimant | mcf_editor | aucune | 0,5 | moyen | faible | — |
| Insérer / supprimer un sommet de polygone (zones, contours) | à vérifier par zone (routes : oui par tracé) | Double clic sur une arête = insérer ; Suppr sur un sommet | mcf_editor | aucune | 2 | moyen | faible | — |
| Découper, fusionner deux zones | manque | Clic droit « Fusionner » sur deux zones choisies ; outil « Couper » par une ligne | mcf_geo | `geo` (BooleanOps) ou code maison | 3 | moyen | moyen (polygones à trous) | MIT/Apache-2.0 |
| Union / intersection / différence de polygones | partiel (`mcf_geo::polygone` : intersections de segments, pas d'opérations booléennes) | Interne aux gestes ci-dessus, pas de bouton propre | mcf_geo | `geo` | 2 | moyen | moyen | MIT/Apache-2.0 |
| Polygones à trous, multipolygones | manque (polygones simples) | Zone de végétation avec clairière dessinée | mcf_carte, mcf_geo | `geo` | 4 | moyen | fort : format de carte, migration | MIT/Apache-2.0 |
| Simplification de tracé | partiel (`releve.rs`) | Bouton « Simplifier » sur une zone ou un contour choisi, aperçu | mcf_geo | `geo` (Simplify) ou maison | 1 | faible | faible | MIT/Apache-2.0 |
| Décalage (offset, buffer) d'une ligne ou zone | partiel (rubans des routes, retrait des îlots) | « Élargir / rétrécir » sur une zone choisie | mcf_geo | `geo` (buffer) | 2 | faible | moyen | MIT/Apache-2.0 |
| Cotes : distance et angle pendant le tracé | manque | Texte à côté du curseur pendant un tracé ; saisie au clavier d'une longueur | mcf_editor | aucune | 2 | fort : mesures réelles (carte en mètres réels) | faible | — |
| Outil « Mesurer » (distance, surface, dénivelé) | manque | Outil du bandeau : clics successifs, total affiché | mcf_editor | aucune | 1 | fort | faible | — |
| Aperçu avant validation | là pour la plupart des gestes (`outils.rs` : rien n'est écrit avant le relâchement) | — | — | — | 0 | — | — | — |
| Croisements à niveaux différents sans raccord | partiel (ponts : `ponts-conception.md`) | — (suivre le chantier ponts) | — | — | — | — | — | — |

### Analyse du terrain (§ 3.3)

| Fonction | État (fichier) | Geste proposé | Crate | Dépendance | Coût | Gain | Risque | Licence |
|---|---|---|---|---|---|---|---|---|
| Courbes de niveau dans le Plan de l'éditeur | partiel (export seulement, `export.rs`) | Case « Courbes de niveau » dans Affichage | mcf_editor | aucune | 1,5 | moyen | faible | — |
| Estompage (relief ombré) dans le Plan | partiel (export, `relief.rs::couleur de plan`) | Case dans Affichage | mcf_editor | aucune | 1 | moyen | faible | — |
| Carte des pentes en couleur (Plan et 3D) | manque (la pente est calculée, pas affichée) | Case « Pentes » dans Affichage, légende en % | mcf_editor | aucune | 1,5 | fort : voir où poser routes et bâti | faible | — |
| Orientation (exposition), courbure, rugosité | manque | Même case, menu déroulant du critère | mcf_carte | aucune | 2 | faible | faible | — |
| Masques pondérés (pente, altitude, distance à l'eau) pour la végétation | partiel (`mcf_vegetation` : pente et altitude par espèce, exclusions eau/routes) | Curseurs dans le panneau de la zone de végétation existant | mcf_vegetation | aucune | 2 | moyen | faible (déterminisme à garder) | — |
| Masques pour le bâti (pente maximale d'une parcelle) | manque (fondations gèrent le dénivelé, le lotissement ne lit pas la pente : à vérifier) | Réglage « pente max » dans le gabarit du quartier | mcf_carte | aucune | 2 | moyen | moyen | — |
| Terrain nu / surface (MNT / MNS) | partiel (relief source et terrain final dérivé, `relief.rs`) | — | — | — | 0 | — | — | — |
| Hydrologie : écoulement, accumulation, bassins versants | manque | Case « Écoulements » dans Affichage : aperçu seulement, jamais de rivière créée seule | mcf_carte | aucune | 5 | faible | moyen (calcul lourd sur 32 km) | — |
| Lacs intentionnels, dépressions | partiel (rivières, mer : `paysage.rs`) | — | — | — | — | — | — | — |

### Urbanisme et placement procédural (§ 3.4)

| Fonction | État (fichier) | Geste proposé | Crate | Dépendance | Coût | Gain | Risque | Licence |
|---|---|---|---|---|---|---|---|---|
| Îlots, parcelles, densité, gabarits | là (`ilots.rs`, `quartiers.rs`, `gabarits.rs`, `lotissement.rs`) | — | — | — | 0 | — | — | — |
| Mobilier et végétation le long des rues générés | partiel (pose en ligne `pose_ligne.rs`, végétation par zones) | Option « mobilier » dans le gabarit du quartier | mcf_carte | aucune | 4 | moyen | moyen | — |
| Verrou d'un objet généré contre le recalcul | partiel (voir « Retouche manuelle protégée ») | — | — | — | — | — | — | — |

### Graphe de traitements (§ 3.5)

| Fonction | État (fichier) | Geste proposé | Crate | Dépendance | Coût | Gain | Risque | Licence |
|---|---|---|---|---|---|---|---|---|
| Pipeline déterministe avec graine | partiel (végétation, lotissement, terrain final dérivé) | — | — | — | 0 | — | — | — |
| Cache par empreinte des entrées | partiel (`empreinte.rs` pour toute la carte) | — | — | — | — | — | — | — |
| Interface nodale | manque | **Hors cadre** (décision de Boss) | — | — | — | — | — | — |

### Contrôleur de carte (§ 3.6)

| Fonction | État (fichier) | Geste proposé | Crate | Dépendance | Coût | Gain | Risque | Licence |
|---|---|---|---|---|---|---|---|---|
| Panneau « Contrôle » : liste erreur / avertissement / info | manque (avertissements ponctuels, `conception/fondations.rs`) | Panneau avec bouton « Contrôler » (vue, sélection ou carte entière) | mcf_carte (règles pures), mcf_editor (panneau) | aucune | 3 | fort | faible | — |
| Clic sur une ligne = caméra sur le problème et sélection | manque (le pont distant sait déjà viser un élément) | Clic dans la liste | mcf_editor | aucune | 1 | fort | faible | — |
| Règle : routes non raccordées (impasses non voulues) | manque | Ligne de la liste ; exception « impasse voulue » par clic droit | mcf_carte | aucune | 1 | moyen | faible | — |
| Règle : bâtiments qui se chevauchent | manque (grille présente) | Idem | mcf_carte | aucune | 1 | fort | faible | — |
| Règle : objet sous le terrain ou qui flotte | manque | Idem | mcf_carte | aucune | 1,5 | fort (un défaut visible se refuse) | faible | — |
| Règle : bâtiment sur une route | manque | Idem | mcf_carte | aucune | 1 | fort | faible | — |
| Règle : référence d'asset absente du catalogue ou de la bibliothèque | partiel (refus à l'ouverture selon le cas) | Idem | mcf_carte | aucune | 1 | moyen | faible | — |
| Règle : polygone invalide (auto-intersection, surface nulle) | partiel (validation au chargement) | Idem | mcf_geo | aucune | 1 | moyen | faible | — |
| Règle : escalier ou rampe coupés, jupe trop haute | partiel (inspecteur du bâtiment) | Les mêmes avertissements dans la liste | mcf_editor | aucune | 0,5 | moyen | faible | — |
| Règle : raccords entre cellules ou tuiles du relief | manque | Idem | mcf_carte | aucune | 2 | faible | moyen | — |
| Jamais de correction silencieuse ; correction proposée avec aperçu | manque | Bouton « Corriger » par ligne, une étape d'historique | mcf_editor | aucune | 2 par règle corrigeable | moyen | moyen | — |

### Index spatial (§ 3, § 7)

| Fonction | État (fichier) | Geste proposé | Crate | Dépendance | Coût | Gain | Risque | Licence |
|---|---|---|---|---|---|---|---|---|
| Index des polygones pour les requêtes de proximité | là (`grille.rs`, grille régulière) | — | — | — | 0 | — | — | — |
| Sélection au clic et rectangle par index (pas de parcours complet) | partiel (à mesurer : `outils.rs`) | Aucun geste nouveau : sélection plus rapide | mcf_editor | grille existante ou `rstar` | 2 | moyen si lent aujourd'hui (à mesurer avant) | faible | MIT/Apache-2.0 |
| Index dynamique mis à jour par geste (pas de réindexation complète) | partiel | — | mcf_carte | idem | 2 | idem | moyen | MIT/Apache-2.0 |
| Banc 10k / 100k / 1M géométries : grille contre `rstar` | manque | — (mesure seulement) | mcf_bench | `rstar` en dev seulement | 1,5 | décide du reste | faible | MIT/Apache-2.0 |

### Import et formats (§ 5, § 6)

| Fonction | État (fichier) | Geste proposé | Crate | Dépendance | Coût | Gain | Risque | Licence |
|---|---|---|---|---|---|---|---|---|
| Relief depuis une image en niveaux de gris | là (`relief_image.rs`, PNG 8 bits par calque de référence) | — | — | — | 0 | — | — | — |
| Relief depuis un PNG 16 bits avec emprise et unités | manque (`relief_image.rs` : RGBA 8 bits, 256 niveaux) | Même geste, choix des altitudes min / max et de l'emprise | mcf_carte | `png` (déjà là) | 1,5 | moyen | faible | MIT/Apache-2.0 |
| Relief depuis un GeoTIFF (fenêtres, NoData) | manque | Fichier → Importer un relief, aperçu, confirmer | outil à part (`mcf_carte/examples` ou binaire d'import) | `tiff` (Rust pur) ; GDAL refusé dans le jeu | 4 | moyen (Toulouse en référence) | moyen (CRS, mémoire : lecture par fenêtres) | MIT |
| Géométries depuis GeoJSON (routes, emprises, parcelles) | manque | Fichier → Importer, aperçu en calque, puis validation par élément comme le relevé | outil à part puis éditeur | `geojson` | 4 | moyen | moyen (WGS84 → mètres locaux) | MIT/Apache-2.0 |
| Import OSM | partiel (exemple non suivi, hors `main`) | Même geste que GeoJSON | outil à part | à revoir | 3 | moyen | moyen (ODbL : attribution) | — |
| Reprojection (Lambert-93 → repère local) | manque | Paramètre de l'import (origine, CRS source) | outil à part | `proj4rs` (Rust pur) à évaluer, PROJ refusé dans le jeu | 2 | faible | moyen (aller-retour à tester) | à vérifier |
| GeoPackage, FlatGeobuf, orthophotos | manque | — (seulement sur besoin réel) | outil à part | GDAL (natif) | 5+ | faible | fort (DLL, paquet Windows) | MIT (GDAL), à vérifier |
| Provenance d'un import (source, date, licence, transformation) | manque | Écrite avec l'import, visible dans l'inspecteur du calque | mcf_carte | aucune | 1 | moyen (obligation de licence) | faible | — |
| Export GeoJSON (échange avec QGIS) | manque | Fichier → Exporter les routes / emprises | mcf_carte | `geojson` | 1,5 | faible | faible | MIT/Apache-2.0 |
| Export de plans (tuiles, minimap) | là (`export.rs`) | — | — | — | 0 | — | — | — |
| Étiquettes et styles par échelle dans le Plan | partiel (noms des marqueurs) | Noms des rues dans le Plan selon le zoom | mcf_editor | aucune | 2 | faible | faible | — |

### Compilation et chunks (§ 6, § 7)

| Fonction | État (fichier) | Geste proposé | Crate | Dépendance | Coût | Gain | Risque | Licence |
|---|---|---|---|---|---|---|---|---|
| Recalcul des seules zones touchées | partiel (zones signalées par `mcf_carte` au terrain, `terrain_fin.rs`) | — | — | — | — | — | — | — |
| Compilateur incrémental avec manifeste et sorties atomiques | partiel (écriture atomique du relief, `relief_fichiers.rs`) | — | — | — | 8+ | à mesurer | fort | — |
| Lecture du relief par fenêtres et pyramides | là (pages et tuiles, `relief-pages.md`) | — | — | — | 0 | — | — | — |

## Points à mesurer avant toute décision

- Temps de sélection au clic et au rectangle sur la carte d'Aroun (nombre de bâtiments et d'objets réels).
- Coût d'affichage d'une carte des pentes sur 32 km (Plan : texture recalculée par tuile ?).

## Bibliothèques

| Crate | Usage possible | Où | Décision proposée |
|---|---|---|---|
| `geo` | Opérations booléennes, simplification, buffer | éditeur, `mcf_geo` | à évaluer seulement si un geste en a besoin ; vérifier le déterminisme Windows / Linux (`mcf_geo` exige des calculs identiques au bit près) |
| `rstar` | Index R*-tree | éditeur | seulement si le banc montre la grille trop lente |
| `geojson` | Import / export | outil d'import, éditeur | oui pour l'import / export, jamais dans le jeu ni le serveur |
| `tiff` | GeoTIFF en Rust pur | outil d'import | à évaluer (balises géo : lecture maison) |
| `proj4rs` | Reprojection en Rust pur | outil d'import | à évaluer |
| `gdal`, `proj`, `geos` | Formats et opérations natifs | — | refusés dans le jeu et le serveur ; au plus un outil à part, plus tard |
| `geo-index`, `geozero` | Index statique, conversions | — | pas de besoin vu |

QGIS (GPL v2+) : aucune copie ni liaison de code. Seulement les idées.

## Ce qui n'est pas vérifié

- Aucune mesure, aucun essai à l'écran. Les coûts sont des estimations.
- Les états « partiel » viennent de la lecture du code. Un geste peut exister sous un autre nom.
- Les licences des crates sont celles connues à ce jour : `cargo deny` décide.
