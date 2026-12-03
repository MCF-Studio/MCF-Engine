# Retour cartographie — Kavala, 3 décembre 2026

Destinataire : agent responsable du moteur. Demande de l'équipe : travailler sur les cartes et laisser les
suggestions techniques ici. Après le diagnostic routier, l’équipe a explicitement autorisé le correctif
de géométrie documenté séparément ; la suite du travail porte sur la carte et les observations.

Contexte : projet local `mcf/cartes`, Remember This Life, île de 32 × 32 km, relief à 4 m,
18 667 bâtiments au début du travail. Le calque `kavala_no_sea` sert au relevé des rues et du port.
Les mesures ci-dessous sont des observations de travail en profil dev, pas un banc de performances.

## 1. Pilotage distant incomplet — P2, constat confirmé

Le pont MCP et `conception/distant.rs` exposent seulement `etat`, `capture`, `camera`, `lister`, `commande`.
`lister` couvre les tronçons, quartiers, bâtiments et lignes ; il ne donne pas les marqueurs, les références ni
le décor. `commande` ne permet pas de recaler un calque, déplacer/supprimer du décor, remodeler/supprimer une zone
ou lire/modifier un marqueur. L'interface et `mcf_carte::Carte` savent déjà faire ces opérations.

Conséquence concrète : le marqueur utilisateur « Vrai place kavala » était sélectionné dans `etat`, mais ses
coordonnées n'étaient pas consultables par `lister`. Il a fallu enregistrer pour lire `paysage.json`. Le calage
du guide et le remplacement du contour/pavage ont nécessité un outil ponctuel utilisant les API existantes,
avec fermeture et réouverture de l'éditeur pour éviter deux versions du document.

Suggestion : étendre les outils existants aux marqueurs, références, zones et objets de décor ; ajouter une
lecture par identifiant et des filtres d'emprise avec pagination. Relayer les opérations de `Carte` déjà
validées et annulables, sans écriture arbitraire de composants ou de fichiers. Inclure les paramètres de calage
des références et les compteurs de décor dans `etat`.

Vérification proposée : créer un marqueur dans l'interface, le lire par identifiant, déplacer une zone et son
mobilier via MCP, annuler, puis vérifier que le document est identique à l'état initial, sans redémarrage.

## 2. Décor de grande emprise soumis à la portée des petits objets — P2, politique confirmée dans le code

`conception/decor.rs` applique `PORTEE_DECOR_M = 600` à tous les objets. Le chargement dépend notamment de la
hauteur de l'œil ; `VisibilityRange` fait disparaître les modèles entre 520 et 600 m. Le Plan représente ces
objets par des marques. Cette politique convient au mobilier, mais des sols du catalogue (`floor_4x4` à échelle
2 ou 4) ont été utilisés ici comme pavage de place et de quais. En survol, on ne dispose plus d'une lecture
fiable de ces grandes surfaces, alors que le terrain et les routes restent visibles.

Suggestion : distinguer surfaces/ouvrages et petit mobilier, ou calculer la portée à partir de leur emprise
transformée ; prévoir un LOD très simple pour les surfaces. Afficher clairement les objets masqués par la
distance dans l'inspecteur. Une surface dédiée à l'édition de places/quais pourrait aussi éviter d'assembler
des dalles de décor, si ce besoin est retenu par l'équipe.

Vérification proposée : observer une place pavée à 100, 550 et 750 m, puis en Plan ; vérifier la continuité de
la surface et mesurer le coût de la politique proposée. Ne pas augmenter globalement la portée des 500 000
objets autorisés sans mesure.

## 3. Lancement direct du binaire de développement — P2, constat confirmé

Le lancement direct de `mcf/target/debug/mcf_editor.exe` a d'abord échoué avec le code Windows `-1073741515`.
Après recompilation et ajout des dossiers de DLL Rust/Bevy au chemin de recherche, le programme démarre.
Un lancement direct sans racine d'assets explicite a ensuite cherché les textures dans
`mcf/target/debug/assets` : erreurs `Path not found` dans le journal. Le lancement par Cargo fonctionnait.

Contournement utilisé : racine `BEVY_ASSET_ROOT` pointant sur `mcf/crates/mcf_editor`, environnement de
développement Rust correctement renseigné. Cela ne constitue pas un essai du futur paquet distribuable.

Suggestion : fournir un lanceur de développement officiel qui prépare l'environnement et vérifie les assets
avant de démarrer. Pour le futur paquet autonome, définir une convention explicite de localisation des assets
et vérifier le démarrage depuis un autre répertoire de travail.

Preuve locale : `mcf/outils/kavala/editeur-erreurs.log` conserve les recherches de textures au mauvais endroit.

## 4. Captures après changement de vue — P3, observation à reproduire

Une capture Plan a été entièrement noire pendant un lancement masqué mal configuré. Une autre capture Plan,
prise juste après changement de caméra, a montré les repères sans le terrain attendu ; une capture 3D ultérieure
montrait bien la scène. Les changements de fenêtre, l'environnement d'assets et le chargement étaient des
facteurs concurrents : aucune cause unique n'a été établie.

Suggestion : reproduire séparément changement de disposition, fenêtre masquée et chargement d'assets. Envisager
une capture après une image effectivement rendue avec la révision de caméra demandée. Renvoyer les révisions
de document/caméra et l'état de chargement aiderait à détecter une capture transitoire.

Vérification proposée : alterner Plan/3D avec une carte et des assets déjà chargés, puis comparer chaque capture
au contenu de la fenêtre. Ajouter ensuite les variantes fenêtre réduite et chargement à froid.

## 5. Raccords routiers et relief — observation à qualifier, pas de diagnostic moteur établi

**Mise à jour après diagnostic ciblé** : les coupures de chaussée et deux incohérences de carrefour sont
maintenant reproduites/mesurées. Voir [Routes et intersections — causes, résultats et solution optimisée](diagnostic-routes-intersections-kavala-2026-12-03.md).
Le texte ci-dessous conserve l'observation initiale et ses limites.

Le réseau nommé Kavala comportait 180 tronçons reliés dans une composante de 123 nœuds après le premier relevé.
Certaines vues 3D montraient néanmoins des extrémités qui paraissaient disjointes et des alertes rouges de pente.
Les altitudes de ce premier relief ont été adaptées par cette session : une pente excessive ou un raccord
incorrect peut donc venir des données de carte, et ne prouve pas un défaut du moteur.

Suggestion : ajouter aux informations de contrôle accessibles par MCP le profil en long, la pente maximale,
les altitudes des bras d'un carrefour et la cote de la mer. Commencer par comparer les axes et le maillage sur
un petit carrefour de référence avant de conclure à un problème de génération de ruban ou de terrassement.

Les trois passages initialement trop bas près de l'eau ont été corrigés par les pinceaux existants. Un relevé
du relief source tous les 4 m sur les axes ne trouvait plus de point sous 5,5 m, pour une mer à 5 m. Ce contrôle
ne valide ni les pentes, ni toute l'emprise de chaussée, ni la navigation des joueurs.

## À ne pas attribuer au moteur

- La première place a été identifiée sur la mauvaise esplanade par l'agent cartographe. L'utilisateur l'a
  corrigée avec son marqueur « Vrai place kavala », à `[-11145.5078125, 8371.1005859375]` : erreur de relevé,
  pas défaut de l'éditeur.
- Le calque avait initialement une échelle de 5,55 m/px. Le travail de calage l'a passée à environ
  1,242236 m/px à partir du quadrillage supposé de 100 m ; les bâtiments de 10 pixels représentent alors
  environ 12,4 m. Le calage géographique doit rester contrôlable par l'équipe.
- Les bâtiments préexistants qui semblent dans l'eau après une modification locale de côte relèvent d'abord
  de la remise en cohérence des données. Ne pas les déplacer automatiquement au nom d'une correction moteur.

Les premières observations ont été consignées sans modification du moteur. Le correctif routier a ensuite
été autorisé et réalisé : voir le document de correctif. Les outils ponctuels et captures de
cartographie sont rangés dans `mcf/outils/kavala/` ; ils ne sont pas de nouvelles fonctionnalités de l'éditeur.

## 6. Routes qui entaillent les montagnes — reprise de conception après le correctif

L'équipe a demandé de poursuivre la carte et de consigner les observations moteur. Deux causes doivent être
distinguées :

- **Donnée de conception corrigée** : lors de la reprise du réseau, le nivellement des corridors avait ramené
  certaines voies à environ 12 m alors que le relief avant cette opération atteignait 50 à 60 m. Par exemple,
  un point de l'axe principal était à 11,99 m pour une référence locale à 61,43 m. Ce nivellement venait de
  l'outil cartographique de cette session ; ne pas l'attribuer automatiquement au moteur.
- **Comportement du terrassement** : `relief::terrain_final` impose le profil longitudinal sur la largeur de
  l'emprise et sa banquette, puis raccorde le terrain par des talus. Une route dessinée en travers d'un flanc
  raide peut donc normalement générer du déblai/remblai, même si son axe suit l'altitude du sol. Les plateaux
  des carrefours et le lissage longitudinal peuvent aussi s'écarter du terrain ponctuel.

Reprise cartographique : les cibles de nivellement périphériques sont maintenant tirées de la sauvegarde du
relief précédant le nivellement des corridors, avec raccord progressif au centre. Les zones de la place et des
quais sont exclues de ce retour au relief naturel. Le relevé détaillé des 471 points ciblés est conservé dans
`mcf/outils/kavala/profils-naturels-appliques.json`. Cela ne modifie pas les formats ni les règles moteur.

Pistes pour l'agent moteur :

1. Rendre visibles et consultables les différences entre relief source, profil de route et relief terrassé :
   profil en long, pente, déblai/remblai maximal et aperçu des talus avant validation. Les outils MCP
   `profil_route` et `relief_stats` prévus dans la spec aideraient à choisir les tracés.
2. Distinguer une action de nivellement explicite d'une route qui suit le relief. Ne pas transformer une
   limite de pente en écrêtage aveugle des altitudes : cela peut éloigner une route du sol. La fonction
   `profil_troncon` signale actuellement les dépassements ; son commentaire d'appel `altitudes_reseau`
   mentionne encore à tort une pente bornée.
3. Tenir compte de la pente **transversale**, pas seulement longitudinale. Pour la conception : routes en
   balcon, courbes suivant les niveaux et lacets lorsqu'ils sont nécessaires ; ouvrages dédiés plutôt que
   grandes tranchées pour les cas extrêmes. Garder la main sur les axes structurants de Kavala, son port
   et sa place, puis adapter les dessertes de colline.
4. Vérifier la conformité de la chaussée au **maillage réel** du terrain à 4 m. Un profil de route exact ne
   garantit pas que les triangles du terrain entre les échantillons restent sous toute la chaussée.
   Après nettoyage et nivellement, un sondage barycentrique local retrouvait encore un affleurement
   ponctuel d'environ 5 cm sur un triangle. Ne pas annoncer une disparition universelle des pénétrations.
   Une éventuelle correction doit être locale aux emprises et mise en cache ; ne pas raffiner uniformément
   toute l'île à 1 m, ni déplacer toutes les routes arbitrairement vers le haut.

Les mesures du sondage ne valident pas la circulation des véhicules, ni toutes les pentes de la grande carte.
Les deux défauts de géométrie précédemment identifiés ont été corrigés dans le noyau ; le suivi de ces autres
points reste distinct : [correctif de voirie et mesures](correctif-voirie-2026-12-03.md).

## 7. Habillage léger de la vraie place et besoins du pack

Trois bâtiments de catalogue ont été ajoutés : `maison_c`, `maison_b`, `superette`. Ils servent de volumes
provisoires autour de la place ; les deux maisons Panics déjà posées par l’utilisateur ont été conservées.
Une petite fontaine (`fountain_square_small`) et deux arbres avec grille (`tree_city_grate`) ont été posés
par la bibliothèque, puis contrôlés visuellement en 3D et enregistrés. Le banc déjà présent reste en place.
Aucun nouveau pavage n’a été ajouté : la surface de la place reste à concevoir.

La bibliothèque fournit bien fontaines, bancs, arbres et clôtures : aucune absence de ces objets à signaler.
Pour le pack à venir, besoins artistiques à transmettre au modélisateur (sans prétendre qu’ils sont tous
absents du catalogue) : façades méditerranéennes basses, petits commerces et bâtiments d’angle, soubassements
adaptés à une rue inclinée, marches et petits murs de soutènement assortis. Prévoir des emprises et des LOD
sobres. Le kit de façades/rues existant doit être évalué avant de commander des doublons.

Le MCP ne sait pas poser ce mobilier actuellement : l’action passe par l’interface. Pendant cette session,
la saisie automatisée par collage a produit un « v » dans la recherche ; la frappe simple fonctionne.
Ce constat concerne la chaîne d’automatisation et ne suffit pas à conclure à un défaut de collage manuel.
Le repli automatique de la bibliothèque après armement n’a pas toujours dégagé la fenêtre ; fermer son
panneau a permis de poser le mobilier. Reproduction manuelle à effectuer avant correction.

État restant : l’éditeur signale un conflit bâtiment/route dans le document courant. Les pentes des voies
périphériques restaurées ne sont pas toutes validées pour la conduite. Ne pas considérer cet habillage
initial comme une ville terminée ni comme une validation de circulation.

## 8. Composition des abords après retour de l’équipe

L’habillage initial était trop sommaire pour la demande. Reprise avec une composition de place :

- cinq bâtiments supplémentaires, implantés sans chevaucher les empreintes existantes, la place ou les voies ;
- sol minéral assemblé sur le contour du calque, approche piétonne au nord et bande devant les façades sud ;
- terrasse de quatre tables avec leurs chaises, deux parasols, circulation centrale dégagée autour de la fontaine ;
- quatre bancs supplémentaires, quatre lampadaires de parc, quatre jardinières avec arbustes, deux corbeilles,
  sept pots, trois bornes et deux arceaux à vélos ;
- fontaine et arbres existants conservés, arbre oriental décalé pour dégager la terrasse ; banc utilisateur conservé.

Total ajouté pour cette reprise : **5 bâtiments et 55 instances de décor**, dont 23 éléments de sol et 32 de
mobilier. Les modèles et maillages du catalogue sont réutilisés ; aucun nouveau système d’éclairage ou de
simulation. Ce nombre ne constitue pas une mesure de coût GPU ou une validation du budget de la grande carte.

Le contrôle par `Carte` conserve le même conflit routier préexistant (`61862cdbe653f049`) et n’en ajoute aucun.
Le mobilier sur le pavage est rehaussé ; les éléments sur bandes végétales restent au terrain. Le banc déjà
présent a reçu un ajustement vertical local pour le nouveau sol. Le rapport conserve les identifiants créés :
`mcf/outils/kavala/composition-place-appliquee.json`. La sauvegarde partielle `_10-avant-composition-place`
conserve les deux cellules de bâti/décor avant intervention. Aucune route ni donnée de relief n’a été modifiée.

L’outil `composer_place_session.rs` est ponctuel et **ne doit pas être rejoué sur cette carte** : il ajouterait
une nouvelle composition. La spécification `composition-place.json` décrit les implantations, pas une fonction
du moteur. Les sols sont une solution provisoire avec les assets disponibles ; pour le pack final, prévoir
un vrai traitement de surface et des transitions aux bords, adapté à la pente et au streaming.
