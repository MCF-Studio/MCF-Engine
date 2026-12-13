# MCF Engine — Pistes SIG inspirées de QGIS

**Document de recherche et d'intégration pour Claude Code — 13 décembre 2026**

## 1. Mission et contraintes

Étudier les fonctionnalités de QGIS et les bibliothèques SIG réutilisables afin d'améliorer l'éditeur de mondes MCF Engine (Rust/Bevy). Ce document est un catalogue de suggestions, non un cahier des charges imposant toutes les fonctionnalités. Claude doit sélectionner les briques pertinentes après inspection du dépôt.

Conserver les outils existants, les vues 2D/3D, le streaming par chunks, les LOD, les terrains, routes, rivières, océan, caves et tunnels. Cible : mondes jusqu'à 32 × 32 km, assets mid/high poly, 60–80 joueurs par serveur pour RTL. Les traitements cartographiques coûteux doivent rester principalement dans l'éditeur ou dans un compilateur hors ligne. Le runtime et le serveur dédié ne doivent pas dépendre de QGIS, d'un service cartographique externe ou d'une connexion Internet pour charger une carte compilée.

Ne pas confondre données géographiques de conception et entités ECS. Ne pas réécrire les systèmes existants sans justification mesurée. Les noms de modules proposés ci-dessous sont indicatifs.

## 2. Références QGIS à explorer

- Site officiel et licence : https://qgis.org/
- Code source : https://github.com/qgis/QGIS
- Documentation utilisateur : https://docs.qgis.org/3.44/fr/docs/user_manual/
- Dépôt de documentation : https://github.com/qgis/QGIS-Documentation
- API C++ : https://api.qgis.org/api/
- Édition vectorielle et snapping : https://github.com/qgis/QGIS-Documentation/blob/master/docs/user_manual/working_with_vector/editing_geometry_attributes.rst
- Guide des traitements : https://docs.qgis.org/3.44/en/docs/training_manual/processing/index.html
- Modeleur graphique : https://docs.qgis.org/3.44/fr/docs/user_manual/processing/modeler.html
- Analyse raster du terrain : https://docs.qgis.org/testing/en/docs/user_manual/processing_algs/qgis/rasterterrainanalysis.html
- Formats supportés : https://docs.qgis.org/3.44/fr/docs/user_manual/working_with_vector/supported_data.html

Les pages de documentation 3.44 sont des références versionnées, pas une affirmation qu'il s'agit de la dernière version. Les pages testing peuvent évoluer. Chercher dans le dépôt QGIS les classes QgsSnappingUtils, QgsSpatialIndex, QgsGeometry, QgsMapLayer, QgsProcessingModelAlgorithm et QgsTask pour comprendre les responsabilités et comportements, sans copier leur implémentation dans MCF.

## 3. Catalogue des fonctionnalités

| Priorité indicative | Fonction | Application MCF |
|---|---|---|
| P0 | Calques hiérarchiques | Terrain, hydrographie, voirie, bâtiments, végétation, gameplay, technique |
| P0 | Index spatial | Sélection, requêtes de voisinage, compilation locale |
| P0 | Géométries vectorielles | Points, polylignes, polygones, multipolygones, trous |
| P0 | Snapping et édition topologique | Connexion des routes, limites communes, déplacement précis |
| P1 | Import GeoTIFF/GeoJSON/GeoPackage | Relief, routes, emprises, parcelles |
| P1 | Analyse du terrain | Pentes, exposition, relief ombré, courbes de niveau |
| P1 | Validation géométrique | Erreurs de géométrie, raccords, références perdues |
| P1 | Compilation incrémentale | Recalcul des seules régions affectées |
| P2 | Génération de quartiers | Parcelles, bâtiments, styles et densités |
| P2 | Hydrologie | Bassins versants, écoulements, lacs |
| P2 | Graphe de traitements | Générateurs procéduraux reproductibles |
| P2 | Cartographie avancée | Étiquettes, styles par échelle, export de plans |

P0 = fondations à examiner en premier, P1 = extension utile, P2 = fonctionnalités avancées. Adapter cet ordre aux systèmes déjà présents.

### 3.1 Calques et attributs

Un arbre de calques avec groupes, visibilité indépendante 2D/3D, verrouillage, opacité, ordre, filtres, styles et sélection. Chaque objet vectoriel possède un identifiant stable, une géométrie et des attributs typés. Une table d'attributs permet les modifications en masse : type de route, matériau, largeur, biome, densité, référence de prefab. Prévoir annulation/rétablissement transactionnels et sérialisation versionnée.

Distinguer calques sources, calques dérivés et caches compilés. Un résultat procédural doit conserver sa provenance et permettre des corrections manuelles sans les écraser au prochain calcul.

### 3.2 Dessin vectoriel et CAO légère

Points pour objets, lignes pour réseaux, polygones pour zones. Ajouter insertion/suppression de sommets, découpage, fusion, union/intersection/différence, simplification, offsets, buffers, tracé le long d'une géométrie, contraintes de distance et angle. Snapping configurable sur grille, sommet, segment et intersection ; tolérance visuelle en pixels convertie en distance monde. Prévisualiser les changements avant validation.

Pour les routes, séparer axe vectoriel, profil transversal, graphe de connexions et maillage final. Les croisements à niveaux différents (ponts/tunnels) ne doivent pas être connectés automatiquement. Conserver les identifiants de jonctions. Les opérations polygonales doivent gérer trous, anneaux et géométries invalides.

### 3.3 Analyse du terrain

Produire des rasters de pente, orientation, courbure, rugosité, hillshade et altitude. Extraire des courbes de niveau. Combiner les critères via masques pondérés : végétation selon pente/altitude/biome, champs sur zones adaptées, bâtiments sur parcelles compatibles, zones humides près de l'eau. Paramètres ajustables et unités explicites. Distinguer modèle numérique de terrain (sol) et modèle numérique de surface (incluant bâtiments/végétation).

L'hydrologie avancée peut exploiter direction et accumulation d'écoulement, traitement des dépressions et bassins versants. Prévoir des exceptions artistiques, des lacs intentionnels, des ouvrages et une prévisualisation. Ne pas considérer tout écoulement calculé comme une rivière à générer.

### 3.4 Urbanisme et placement procédural

Dessiner voies, îlots, parcelles et emprises en 2D. Associer règles de densité, hauteurs, styles, marges et catalogue de prefabs. Générer bâtiments, trottoirs, mobilier et végétation avec variations déterministes. Respecter les LOD, collisions et budgets de rendu existants. Autoriser les verrouillages et modifications manuelles par objet. Une emprise importée ne garantit ni la hauteur, ni l'intérieur, ni le modèle architectural d'un bâtiment.

### 3.5 Graphe de traitements

Étudier le Model Designer de QGIS pour les entrées/sorties typées, paramètres, dépendances et presets. Commencer par un pipeline Rust sans interface nodale, puis envisager l'interface graphique si nécessaire. Graphe acyclique, validation de types, cache par hash des entrées/paramètres/version d'algorithme, seed stable, annulation et progression. Exemples : terrain → pente → masque de végétation → instances ; axes routiers → jonctions → maillages → chunks.

### 3.6 World Validator

Vérifier géométries invalides, routes non raccordées (avec exceptions), bâtiments superposés, objets sous le terrain, raccords de chunks, références d'assets manquantes, LOD/collisions absents lorsque requis, incohérences de navigation. Résultats classés erreur/avertissement/info, identifiant objet, position, règle et éventuelle correction prévisualisée. Navigation caméra vers le problème. Exécution sur sélection, chunk ou monde entier. Ne jamais corriger silencieusement les données sources.

## 4. Bibliothèques Rust à évaluer

| Projet | Usage | Liens |
|---|---|---|
| GeoRust | Catalogue général | https://georust.org/ |
| geo | Primitives, algorithmes géométriques | https://github.com/georust/geo ; https://docs.rs/geo/ |
| rstar | Index spatial R*-tree | https://github.com/georust/rstar ; https://docs.rs/rstar/ |
| gdal | Bindings raster/vecteur GDAL | https://github.com/georust/gdal ; https://docs.rs/gdal/ |
| proj | Transformations de coordonnées | https://github.com/georust/proj ; https://docs.rs/proj/ |
| geojson | Sérialisation GeoJSON | https://github.com/georust/geojson ; https://docs.rs/geojson/ |
| geozero | Lecture/conversion géométrique | https://github.com/georust/geozero |
| geos | Opérations topologiques via GEOS | https://github.com/georust/geos |
| geo-index | Index spatial alternatif pour données statiques | https://github.com/georust/geo-index |

Références complémentaires à examiner, sans obligation d'intégration : RustGIS (https://github.com/opengeos/RustGIS), GDAL (https://gdal.org/), PROJ (https://proj.org/), GEOS (https://libgeos.org/), GRASS GIS (https://grass.osgeo.org/).

Commencer par geo/rstar/geojson si compatibles avec le workspace. GDAL, PROJ et GEOS peuvent introduire des dépendances natives : tester installation, DLL, packaging Windows, CI et distribution. Envisager un importateur CLI isolé ou des features Cargo optionnelles pour éviter de les imposer au runtime. Ne pas fixer des versions avant lecture du Cargo.lock, du MSRV et de la version Bevy. Vérifier l'activité, les licences et la couverture réelle de chaque API. Les liens complémentaires et les API exactes doivent être revalidés par Claude avant adoption.

## 5. Données géographiques et formats

- IGN RGE (BD TOPO, BD ORTHO, RGE ALTI) : https://www.data.gouv.fr/datasets/referentiel-a-grande-echelle-rge
- Portail IGN : https://geoservices.ign.fr/
- OpenStreetMap : https://www.openstreetmap.org/copyright
- Extraits OSM : https://download.geofabrik.de/
- GDAL formats raster : https://gdal.org/en/stable/drivers/raster/index.html
- GDAL formats vectoriels : https://gdal.org/en/stable/drivers/vector/index.html
- GeoPackage : https://www.geopackage.org/
- GeoJSON (RFC 7946) : https://www.rfc-editor.org/rfc/rfc7946
- Cloud Optimized GeoTIFF : https://gdal.org/en/stable/drivers/raster/cog.html
- Tuilage raster GDAL : https://gdal.org/en/stable/programs/gdal_raster_tile.html

MVP : GeoTIFF altitude et GeoJSON géométries. Ensuite GeoPackage, orthophotos, FlatGeobuf ou autres formats si besoin réel. GeoTIFF préserve les métadonnées spatiales ; PNG 16 bits peut rester un format d'échange de heightmap avec métadonnées annexes. GeoJSON RFC 7946 utilise des coordonnées WGS84 longitude/latitude : ne pas traiter ces valeurs comme des mètres ni écrire des coordonnées locales sous ce format sans transformation appropriée.

Import : sélectionner emprise, CRS source, résolution, unités, datum vertical si disponible, valeur NoData ; reprojeter, découper, rééchantillonner, prévisualiser, puis confirmer. Ne jamais transformer silencieusement NoData en altitude zéro. Enregistrer source, date, licence, attribution, transformation et paramètres. Supporter également les mondes fictifs sans CRS terrestre.

Pour Tolosa, les données de Toulouse peuvent servir de référence de relief et de structure urbaine, avec tracés adaptés artistiquement. Aucun jeu de données réel n'est nécessaire au fonctionnement du moteur.

## 6. Coordonnées, précision et chunks

Le cœur SIG peut conserver les géométries en f64, dans un repère métrique local. Utiliser une transformation explicite entre CRS géographique/projeté et espace MCF, en tenant compte de la convention d'axes du moteur ; confirmer l'orientation existante avant de choisir la correspondance. Pour la France métropolitaine, EPSG:2154 (Lambert-93) est une option d'import, pas le CRS obligatoire des mondes. Tester allers-retours, axes, origines, unités et altitude.

Le rendu peut utiliser des positions f32 locales au chunk ou un mécanisme d'origine flottante si les mesures de précision le justifient. Ne pas changer le repère du runtime sans audit des physiques, du réseau et des sauvegardes.

Pour 32 × 32 km, une grille Float32 brute représente environ 3,81 Gio à 1 m, 0,95 Gio à 2 m, 156 Mio à 5 m et 39 Mio à 10 m (hors bord supplémentaire, métadonnées, caches et compression). Ne jamais supposer que le raster entier tient en mémoire. Utiliser lecture par fenêtres, pyramides de résolution et caches bornés.

Exemple indicatif : chunks de 256 m = 125 × 125 chunks. Ne pas changer la taille actuelle uniquement pour cet exemple. Échantillons de bord communs, halo pour calculs de voisinage, jonctions stables, règles de propriété des objets traversant plusieurs chunks, LOD sans fissures. Les objets traversants doivent être référencés sans double rendu.

## 7. Architecture proposée

```text
Éditeur 2D/3D existant
  → données sources : calques, géométries, attributs, rasters
  → opérations et index spatiaux
  → traitements / import / validation
  → compilateur incrémental + manifeste
  → chunks, meshes, instances, collisions, données de navigation
  → runtime Bevy + serveur dédié (formats MCF uniquement)
```

Responsabilités éventuellement isolables : `mcf_geospatial`, `mcf_gis_import`, `mcf_map_layers`, `mcf_terrain_analysis`, `mcf_world_processing`, `mcf_world_validator`, `mcf_world_compiler`. Préférer des extensions de crates existantes si elles couvrent déjà ces responsabilités.

Un R*-tree indexe les enveloppes des objets ; une intersection d'enveloppes ne suffit pas pour garantir une intersection géométrique. Appliquer le test exact aux candidats. Comparer index global statique, index par chunk et index dynamique pour les objets modifiables. Ne pas réindexer le monde entier à chaque frame. Les requêtes serveur ne doivent pas dépendre des crates SIG d'import.

Compilation : tracker les régions sales par dépendances, inclure voisins/halo et objets traversants, produire des sorties atomiques et versionnées. Hash des données et réglages, cache invalidable, jobs parallèles bornés, progression et annulation. Aucun calcul lourd sur le thread UI ou le thread principal de simulation. Éviter la surallocation ECS : instancier uniquement ce qui est nécessaire à la vue ou simulation active.

## 8. Licences et distribution

QGIS est sous GNU GPLv2+ : https://qgis.org/ et https://github.com/qgis/QGIS . Ne pas copier ou lier son code dans MCF sans analyse de compatibilité et validation du responsable du projet. Étudier les concepts et réaliser une implémentation indépendante avec des bibliothèques adaptées. GDAL possède une licence de type MIT ; vérifier aussi les dépendances, pilotes et ressources : https://gdal.org/en/stable/license.html . PROJ : https://proj.org/ . GEOS est sous LGPL, à examiner spécifiquement. Les licences des wrappers Rust et bibliothèques natives peuvent différer.

Les données IGN RGE sont disponibles sous Licence Ouverte pour les produits identifiés : vérifier chaque édition et conserver attribution. OSM utilise ODbL ; distinguer bases dérivées et œuvres produites, documenter attribution et obligations applicables. Ne pas supposer que les tuiles d'un service cartographique public sont librement téléchargeables en masse. Examiner conditions d'usage et licences séparément. Ces indications sont des points de contrôle, pas un avis juridique.

## 9. Plan de travail conseillé à Claude Code

1. Auditer le workspace, crates, formats de carte, gestion des coordonnées, chunks, éditeur 2D/3D, routes, terrain, océan, undo/redo et tâches asynchrones. Localiser les fonctions et tests existants. Ne pas modifier le code durant cet audit.
2. Produire une matrice : fonctionnalité, déjà disponible, manque, emplacement proposé, dépendances, coût, bénéfice, risque et licence.
3. Choisir un POC isolé selon les lacunes : index spatial + sélection/snapping, ou import GeoTIFF/GeoJSON vers les formats existants. Utiliser une petite carte synthétique avec cas limites.
4. Mesurer avant/après, documenter les incompatibilités et proposer des changements incrémentaux. Ne pas installer toutes les bibliothèques de ce document.
5. Ajouter des tests de géométrie, conversion CRS, compilation, raccords, annulation et sérialisation ; réaliser un test de packaging Windows.
6. Étendre ensuite aux calques, analyses et compilations incrémentales selon ce qui manque réellement. Reporter le graphe nodal tant que les primitives ne sont pas stables.

### Critères d'acceptation et benchmarks

- Sélection et snapping corrects sur sommets, segments et intersections, y compris au bord des chunks ; tester plusieurs zooms.
- Cas de géométrie : polygones avec trous, multipolygones, dégénérescences, croisements à altitudes différentes.
- Aller-retour coordonnées et import de raster NoData ; tolérance documentée et adaptée à la résolution.
- Une édition locale ne recompile pas des régions non dépendantes ; résultats incrémentaux identiques à un rebuild complet pour mêmes données/seed.
- Mesurer 10k/100k/1M géométries synthétiques : construction index, mémoire, requêtes p50/p95, coût de mise à jour ; comparer au système existant.
- Mesurer temps d'import, compilation, RAM maximale, frame time éditeur et temps de chargement runtime ; pas de seuil arbitraire avant baseline sur machine cible.
- Test de carte 32 km avec données tuilées ; continuité des bords et chargements bornés.
- Runtime et serveur fonctionnels sans QGIS/GDAL/PROJ installés si l'architecture proposée est retenue.
- Aucun changement des formats existants sans migration explicite et testée.

### Livrables attendus

Rapport d'audit Markdown, tableau des bibliothèques retenues et écartées avec raisons, POC isolé si validé, résultats de benchmarks reproductibles, tests, documentation d'intégration, registre licences/provenance. Toute dépendance native doit avoir une procédure d'installation et de packaging vérifiée.

## 10. Limites de cette recherche

Les références principales QGIS, GeoRust, geo, rstar, gdal, geojson, IGN et le tuilage GDAL ont été retrouvées dans les sources publiques. Les autres liens sont des pistes à vérifier, non des dépendances approuvées. Le dépôt MCF Engine n'a pas été audité pour ce document. Aucun benchmark réel ni test de compatibilité n'a été exécuté. Les modules, priorités et tailles de chunks proposés restent adaptables. Ce document vise à orienter Claude vers les solutions utiles, pas à prescrire une refonte.
