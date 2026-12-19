# MCF Engine | Destruction du décor et rendu des dégâts

**Mandat technique pour Fable · 19 décembre 2026 · v1.0**

Projet pilote **Remember This Life**. Rust et Bevy, monde de 32 × 32 km chargé par secteurs, serveur dédié de 60 à 80 joueurs, rendu mid/high poly. Ce document complète `MCF_Engine_Rendu_Eclairage_Fable.md` et peut être utilisé seul. Les structures, seuils et budgets proposés sont à confronter au dépôt et au matériel. Aucun benchmark MCF n’a été réalisé pour cette étude.

## 1. La scène qui doit convaincre

De nuit, sous la pluie, une voiture frôle une poubelle, heurte un lampadaire et termine contre une boutique. La poubelle roule puis se couche. Le mât se plie au pied, la lampe s’éteint et le faisceau du phare gauche disparaît quand son optique casse. Le pare-brise blanchit au point de choc. La vitrine cède par panneaux. Une partie de son cadre reste fixée. Le conducteur sort par la porte libre et traverse la baie dégagée. Les deux clients voient l’obstacle sur la chaussée, même si l’un affiche beaucoup moins d’éclats.

Un troisième joueur arrive après le choc. Il retrouve la bonne voiture, la boutique ouverte et le mât au sol, sans réentendre l’accident. Après déchargement du quartier, retour en hélicoptère puis réparation, aucune copie intacte ne réapparaît dans le décor distant. **Cette séquence sert de démonstration et de test de régression.** Enregistrer entrées, caméra, météo et état initial.

### À faire dès l’ouverture du dépôt

1. Lire les consignes du projet, le workspace Cargo, les versions verrouillées de Bevy, wgpu et du moteur physique. Repérer le pas fixe, les systèmes de dégâts, les identifiants persistants, l’import, le batching, les collisions, le réseau, les sauvegardes et le rendu distant.
2. Tracer le chemin d’un lampadaire déjà placé, de l’éditeur au serveur puis au GPU. Relever quel système possède sa transformation, son collider, son émission lumineuse et sa copie distante. Mesurer le coût du quartier intact.
3. Réutiliser les interfaces existantes. Conserver le serveur sans rendu, audio ni SDK de constructeur. Implémenter d’abord le lampadaire et la vitrine de bout en bout, avec deux clients et reconnexion. Étendre ensuite aux autres familles selon §11.
4. Si les assets finaux manquent, construire des fixtures simples et reproductibles dans une scène de test. Documenter les données à fournir aux artistes. Éviter de modifier toutes les cartes pour valider un prototype.

## 2. Ce que la recherche change pour MCF

| Référence vérifiée | Principe utile | Décision proposée |
|---|---|---|
| Epic Chaos Destruction et Fields [1, 2] | Hiérarchie de fragments, groupes rigides et ancrages pilotés localement | Préparer les fractures dans l’éditeur. Garder un seul ensemble au repos et libérer des groupes au choc |
| NVIDIA Blast [3, 4] | Graphe de support et liaisons. Une extension répartit les efforts sur les liaisons | Résoudre la connectivité dans un premier temps. Réserver les contraintes avancées aux bâtiments qui en ont besoin |
| Epic Chaos Modular Vehicles [5] | Composants amovibles pendant la simulation | Séparer l’état mécanique, les attaches et l’habillage |
| BeamNG JBeam [6] | Structure flexible par masses et liaisons | Étudier la déformation locale. Garder un châssis rigide dans le premier prototype réseau |
| Rapier [7] | Contacts, contraintes et impulsions du solveur | Si Rapier est présent, adapter ses événements. Sinon lire les équivalents du backend déjà intégré |
| Interpolation de snapshots [8] | Tampon temporel pour adoucir les mouvements distants | Interpoler les grosses pièces mobiles entre les mises à jour serveur |
| Bevy, Epic et dlss_wgpu [9–11] | Vecteurs de mouvement, bornes d’invalidation des ombres et reconstruction | Traiter les changements de topologie explicitement, avec un chemin sans DLSS |

Ce sont des références de conception. Aucun de ces SDK externes n’est requis pour démarrer. Les règles de jeu et algorithmes ci-dessous sont des propositions MCF.

## 3. Répartir le travail au bon endroit

| Classe | Exemples | Autorité et durée |
|---|---|---|
| Surface | Rayure, éclat de peinture, petit impact | Décal local borné. Conserver un paramètre compact si la marque doit survivre |
| État de pièce | Vitre absente, ampoule cassée, latte manquante | Serveur, état discret et masque de pièces. Collision et interaction dérivées |
| Objet mobile utile | Poubelle poussée, mât couché, portière bloquante | Serveur, corps physique éveillé puis pose finale compacte au repos |
| Structure | Façade ouverte, balcon détaché, dalle effondrée | Serveur, graphe et groupes détachés. Répliquer la topologie puis les poses utiles |
| Débris visuels | Poussière, petits éclats, papier, copeaux | Client, durée et quantité adaptatives. Aucun dégât, obstacle ou changement de visibilité compétitive |

Une pièce qui permet de se couvrir ou bloque un passage reste commune à tous les profils. Un petit élément décoratif peut rebondir localement contre un sol simplifié. Il ne pousse jamais un joueur. Les nuages de poussière purement visuels doivent rester assez transparents pour ne pas devenir un avantage en qualité basse.

### Identité et données

- `AssetId + version` identifie une définition immuable. `ObjectId` est attribué au placement, ou à la création persistante d’un véhicule. `PartId` et `BondId` sont stables à travers les exports. Les identifiants ECS, index de triangles et positions dans un tableau ne conviennent pas aux sauvegardes.
- `DamageProfile` décrit matériau, seuils de réaction, accumulation, variantes, sons, poussière et politique de réparation. `PartDef` relie géométrie, collision, masse, pivot, sockets et fonctions. `BondDef` relie deux pièces ou une pièce au monde et précise résistance, axe et mode de rupture.
- `ObjectState` porte génération, révision, état compact des pièces, liaisons cassées et groupes mobiles. Stocker l’usure sous le seuil lorsqu’elle influence le prochain choc. Garder les objets intacts sous forme de données partagées. Allouer un état détaillé à la première modification.
- Le moteur produit des événements neutres de rupture, de changement de collision et de fonction. RTL décide des conséquences sur les commerces, les réparations, les assurances ou les zones protégées.

### Exemple de définition à adapter au format existant

```json
{
  "asset": "street_lamp_03",
  "version": 1,
  "parts": [
    {"id": 10, "role": "base", "anchor": true, "shape": "base_box"},
    {"id": 20, "role": "mast", "shape": "mast_capsule"},
    {"id": 30, "role": "head", "shape": "head_box", "socket": "light_0"}
  ],
  "bonds": [
    {"id": 1, "a": 10, "b": 20, "profile": "steel_foot_bend"},
    {"id": 2, "a": 20, "b": 30, "profile": "light_bracket"}
  ],
  "power_path": [1, 2],
  "repair": "replace_assembly"
}
```

Les profils nommés sont à créer et calibrer. Le circuit est choisi à l’instance. La tête éclaire seulement si le circuit est alimenté, l’ampoule valide et le chemin électrique continu. Une rupture du pied coupe ce chemin dans cet exemple. Une panne de quartier ne répare aucune ampoule au retour du courant.

## 4. Du contact à la rupture

### Ordonnancement sur pas fixe

1. Avant résolution, capturer vitesse relative au point de contact, normale orientée, identifiants et transformées. Inclure la rotation via `v_point = v_centre + ω × r`. Après résolution, lire les impulsions quand le backend les expose. Conserver les données utiles avant suppression des colliders.
2. Agréger les contacts par paire d’objets et zone pendant le pas. Dédupliquer les événements miroir. Choisir un point représentatif pondéré par les impulsions. Répartir l’intensité entre pièces touchées, sans attribuer le total à chaque triangle.
3. Évaluer une seule réponse par épisode de choc et zone. Utiliser un seuil d’entrée et un seuil de sortie plus bas. Réarmer après séparation ou nouvelle pointe d’impact. Traiter le frottement continu dans un canal distinct pour les rayures. Un véhicule posé sur un banc ne doit pas lui infliger un nouvel impact à chaque pas.
4. Calculer les transitions sur une copie de travail, dans un ordre stable. Retirer les attaches rompues, résoudre les supports, puis publier ensemble le nouvel état, ses colliders et les fonctions. Différer les mutations pendant le solveur. Synchroniser les requêtes spatiales avant les prochains tests de déplacement et de visibilité.
5. Émettre un delta par objet modifié, puis les effets transitoires. Les nouveaux contacts d’une chute peuvent endommager d’autres objets au pas suivant. Borner la file et dédupliquer les épisodes pour empêcher une boucle de cascades.

### Mesure proposée pour le premier réglage

Privilégier l’impulsion normale effectivement résolue, en N·s. Une force moyenne en N doit être multipliée par la durée du pas correspondant, une impulsion déjà intégrée ne doit pas l’être. Vérifier si l’API donne une somme de magnitudes, une résultante ou des impulsions par contact. Ne jamais additionner plusieurs représentations du même choc.

À défaut, prendre un indicateur d’énergie normale `E = 0,5 × m_red × v_fermeture²`, avec `m_red = mA × mB / (mA + mB)` pour deux corps libres et la masse mobile face à un support fixe. Avec une normale A vers B, `v_fermeture = max(0, (vA_point − vB_point) · n)`. C’est une approximation qui ignore notamment l’inertie rotationnelle effective et les contraintes. Séparer les profils en joules de ceux en N·s. Une énergie disponible ne donne pas directement l’énergie absorbée par chaque pièce.

Pour un mât, mesurer aussi le bras de levier via `|r_pied × J|`. Pour une vitre, privilégier la localisation et le type de contact. Pour une glissade, mesurer la vitesse tangentielle. Appliquer la réponse physique du solveur une seule fois. À la séparation, initialiser les pièces depuis la vitesse du parent à leur centre et sa vitesse angulaire. Contrôler masse, centre de gravité et inertie restants. Vérifier qu’aucune énergie artificielle n’est injectée par des colliders qui se chevauchent.

**Calibrage reproductible.** Sur piste fermée, rejouer contacts légers, moyens et forts, de face et en oblique, avec deux masses différentes. Enregistrer par zone vitesse, impulsion, réponse attendue et observée. Refaire à deux fréquences physiques pour détecter les dégâts dépendants du pas. Réserver le CCD aux corps rapides susceptibles de traverser une forme mince, et tester les traversées de vitres au pas maximal.

## 5. Donner une signature à chaque matériau

| Objet | Réponse progressive | Détail qui fait la différence | Conséquence vérifiable |
|---|---|---|---|
| Vitrine | Éclat ponctuel, fissure, panneau ouvert | Orienter les fissures depuis le contact en coordonnées locales. Conserver les joints et panneaux voisins | Le joueur passe uniquement dans une ouverture assez grande |
| Verre latéral trempé | Rupture rapide du panneau, petits grains | Répartir les grains selon le côté du choc et la vitesse du véhicule | Le cadre et le lève-vitre gardent leur propre état |
| Pare-brise feuilleté | Étoile, réseau de fissures, opacité locale | Deux couches visuelles, quelques zones de choc fusionnées. Conserver le film tant que le panneau reste en place | Visibilité conducteur cohérente entre profils |
| Lampadaire | Optique endommagée, pied cintré, arrachement | Pivot au pied, flexion limitée puis chute selon l’impact. Son métallique au second contact | Émission, lumière, interaction et obstacle suivent la pièce |
| Poubelle | Bosse, glissement, bascule, couvercle séparé | Le contenu décoratif suit l’ouverture et l’orientation. Distinguer plastique et métal | La caisse peut rouler. Un inventaire RP ne se duplique jamais |
| Banc | Latte fendue, lattes libérées, fixation arrachée | Échardes orientées dans le fil du bois. Pieds métalliques encore boulonnés | Désactiver les places invalides et libérer proprement un occupant |
| Mur maçonné | Éclats, parement retiré, ouverture locale | Montrer épaisseur, chants et matière interne. Débris lourds en bas, poussière au point de rupture | Collision, visibilité et navigation changent ensemble |

Pour une vitre partiellement ouverte, préparer quelques motifs de rupture et des zones de collision correspondantes. Choisir le motif par proximité du contact dans le plan de la vitre. Une texture transparente seule laisse une barrière invisible. Pour une ouverture irrégulière, tester le volume de la capsule du personnage, un rayon de visibilité et le passage d’un petit objet séparément.

**Son et mouvement.** Construire chaque accident avec un premier son de contact, un son de rupture conditionnel puis quelques rebonds localisés. Plafonner les voix par matériau et par zone. Décaler les rebonds selon les contacts réels des gros morceaux. Éviter les dizaines de sons identiques. Par temps humide, atténuer la poussière sèche et conserver les projections d’eau. Les étincelles électriques dépendent de l’état du circuit juste avant la coupure.

## 6. Véhicules | Déformation localisée et fonctions

### Trois couches indépendantes

1. **Châssis et conduite.** Le serveur conserve un corps principal stable et des zones avant gauche, centre, avant droite, flancs, arrière, toit et soubassement. Localiser le choc dans le repère du véhicule. Pondérer les zones voisines selon distance et orientation, normaliser les poids. Une aile froissée ne doit pas réduire automatiquement la puissance moteur.
2. **Pièces fonctionnelles.** Relier chaque roue à sa suspension, chaque phare à sa source et chaque porte à ses charnières, sa serrure et sa sortie. Une pièce peut être déformée, coincée, pendante ou détachée. Le serveur pilote les fonctions. Ne retirer la masse d’une pièce que si elle était comprise dans le corps parent.
3. **Habillage.** Commencer par des variantes ou morph targets par zone, avec paramètres quantifiés et bornés. Mélanger les impacts dans l’espace local, conserver les arêtes des panneaux, limiter la pénétration vers l’habitacle et les roues. Restaurer l’état depuis les coefficients de dégâts sur tous les LOD. Une cage de déformation plus fine est une extension après profilage.

| Cas | Visuel | Simulation et réseau |
|---|---|---|
| Frottement latéral | Rayure suivant la trajectoire, métal révélé | Traces regroupées sur le panneau, coût borné |
| Choc avant gauche | Aile pliée, optique brisée, capot désaligné | Extinction du phare. Tester la roue uniquement si sa zone est atteinte |
| Porte arrachée | Jour visible sur les deux faces et charnières restantes | Désactiver fermeture et verrouillage de cette pièce, recalculer la sortie |
| Roue détachée | Moyeu et passage de roue visibles | Retirer le contact de roue correspondant, conserver un appui simplifié du châssis |
| Épave | Variantes cohérentes avec les pièces déjà absentes | Une entité persistante, un inventaire et une politique de remorquage |

**Cas à tester.** Véhicule occupé, porte bloquée contre un mur, autre sortie disponible puis aucune. Chercher une pose libre par balayage de capsule. En l’absence de pose libre, appliquer la règle RTL d’assistance sans traverser le mur. Tester aussi la réparation au garage après déconnexion, les pièces de tuning et les impacts répétés sur un panneau déjà détaché. Les accessoires héritent des sockets et des changements de parent.

## 7. Bâtiments | De la baie ouverte à l’effondrement

Prévoir un niveau de destruction par prefab et des exceptions par pièce. Le créateur de carte peut autoriser les vitrages seuls, les ouvertures et cloisons, la destruction structurelle partielle ou la ruine complète préparée. Les bâtiments de mission doivent annoncer clairement leurs limites dans l’éditeur. Pour RTL, commencer par une boutique à deux travées et un étage, puis un hangar entièrement destructible.

### Graphe de support

Les nœuds sont des ensembles cohérents comme un tronçon de mur, une portion de plancher ou une poutre. Les arêtes structurelles décrivent les attaches. Les éléments décoratifs suivent leur parent sans supporter le bâtiment. Les fondations fournissent des ancrages explicites. Une vitre, une canalisation ou une enseigne ne doit pas maintenir un étage en l’air.

```text
résoudre(structure, ruptures)
    appliquer les ruptures inédites dans l’ordre des identifiants
    partir des ancrages encore valides
    visiter les voisins par les seules liaisons porteuses intactes
    isoler les composantes non visitées encore attachées au bâtiment
    pour chaque composante, dans un ordre stable
        choisir un groupe mobile ou une transition de ruine préparée
        transférer pièces, collisions et fonctions une seule fois
    publier la nouvelle révision avec les changements de support
```

Le parcours complet coûte O(nœuds + liaisons) hors tri. Le limiter à la structure concernée. Une simple connectivité autorise un porte-à-faux irréaliste. Ajouter pour les pièces critiques des règles explicites de supports requis, par exemple deux appuis distincts parmi trois, puis réévaluer les ruptures induites jusqu’à stabilisation. Une arête ne casse qu’une fois par génération. Tester ensuite un solveur de contraintes si les limites de cette approche sont visibles [4].

**Fixture de validation.** Un linteau repose sur trois piliers A, B, C reliés aux fondations. Il exige deux appuis distincts. Briser la vitrine n’affecte aucun appui. Retirer A laisse le linteau en place. Retirer B déclenche la perte de support et emporte l’enseigne fixée au linteau. Le pilier C reste debout. Rejouer A et B dans l’ordre inverse, puis simultanément.

### Chute et état final

- Un ensemble détaché peut tomber comme un seul corps composé, puis se subdiviser lors d’un second choc. Les petites subdivisions sont visuelles. En surcharge, utiliser des étapes et volumes de ruine préparés, conservant les conséquences de gameplay. Ne pas supprimer un plancher sous un joueur avant la transition de son support physique.
- Prévoir un volume de chute, les occupants, les véhicules, les objets déposés, les portes et les escaliers. Détecter les écrasements côté serveur selon les règles RTL. Éviter les expulsions violentes dues au remplacement soudain d’un collider.
- Marquer immédiatement les passages devenus dangereux dans une couche dynamique de navigation. Recalculer les tuiles affectées en tâche de fond et rejeter les résultats de révision périmée. Mettre à jour portails de visibilité, volumes intérieur/extérieur, pluie, réverbération et alimentation électrique.
- Attribuer une seule autorité à un bâtiment traversant plusieurs secteurs. Conserver son graphe même si la moitié des meshes est déchargée. Un ancrage hors champ ou absent du client n’est jamais considéré comme rompu.

## 8. Production des assets et outils d’éditeur

**Chaîne proposée.** Dans Blender ou l’outil d’import habituel, créer le modèle intact, les pièces critiques, les pivots, les faces de coupe et les variantes. Générer les motifs irréguliers hors ligne. Utiliser des fractures radiales pour le verre, des coupes longitudinales pour le bois, des joints pour la maçonnerie et des plis pour la tôle. Éviter une fracture uniforme sur tous les matériaux.

1. Exporter le modèle visuel et un manifeste associé. Préserver les identifiants lors des réexports. Produire un paquet serveur compact contenant formes, seuils, attaches et fonctions, sans textures.
2. Cuire les collisions mobiles en primitives ou enveloppes convexes simples. Réserver les formes détaillées aux éléments statiques lorsque le backend le permet. Vérifier unités, pivots, échelles appliquées, normales, UV intérieurs, masse et inertie.
3. Fournir des variantes distantes compatibles avec les brèches. Séparer les parties modifiables du proxy d’îlot ou créer un masque par segment. Précharger une représentation de secours légère pour éviter un retour à l’état intact pendant le streaming.
4. Dans l’éditeur, afficher ancrages, attaches, groupes, contraintes, collisions, places assises, circuits, coût estimé et LOD. Ajouter un pinceau d’impact avec direction et intensité, lecture au ralenti, réinitialisation et simulation sans effets visuels.
5. Refuser les définitions incohérentes avec un message localisé par asset et pièce. Détecter identifiants dupliqués, lien orphelin, support inaccessible dès le départ, forme manquante, masse invalide et variante sans correspondance. Vérifier que les versions client et serveur proviennent du même manifeste.

## 9. Rendu | Améliorations prioritaires

### Un changement visuel local et immédiat

À la rupture, transmettre au rendu les anciennes et nouvelles bornes, la génération, les pièces cachées, les surfaces révélées et les lumières affectées. Retirer l’instance intacte de son lot sans reconstruire la ville entière. Ne jamais afficher à la fois l’instance intacte et sa variante cassée. Préparer les pipelines et matériaux communs avant le premier choc.

| Priorité | Travail proposé | Comment vérifier |
|---|---|---|
| 1 | Masques PBR locaux pour peinture rayée, métal nu, plâtre et bois exposé. Varier rugosité et normales | Tourner autour du choc à midi et sous éclairage rasant |
| 2 | Couper lumière directe, émission, halo et volumétrie d’une lampe hors service. Invalider les ombres sur l’union des anciennes et nouvelles bornes [10] | Filmer une chute au ralenti sur sol humide. Aucune silhouette fixe du mât |
| 3 | Réviser les probes et reflets concernés. Distinguer lumière précalculée permanente et contribution commutable | Ouvrir un mur entre intérieur sombre et rue éclairée, puis couper le secteur |
| 4 | Gérer les vecteurs de mouvement et les surfaces nouvellement visibles [9] | Comparer image native, TAA et DLSS disponible sur verre, phare et portière |
| 5 | Limiter overdraw, poussière, transparence, décalques et ombres des débris | Mesurer le coût GPU juste après dix ruptures simultanées |

**Historique temporel.** Une pièce déjà visible qui se détache hérite de sa transformation monde précédente avant changement de parent. Pour une surface de coupe nouvellement créée, signaler l’absence d’historique ou réduire localement sa confiance si la technique le permet. Pour les morphs, fournir les poids précédents et actuels dans la passe de mouvement. Vérifier le traitement des transparences. Éviter une réinitialisation plein écran à chaque vitre cassée. Tester aussi les déplacements d’origine sur la grande carte.

**NVIDIA.** Vérifier les versions réellement compatibles de Bevy, wgpu, du backend et de l’adaptateur. Le dépôt dlss_wgpu documente un chemin Vulkan [11]. Tester le DLSS Super Resolution uniquement si ce chemin est exploitable. Prévoir le démarrage sans bibliothèque NVIDIA, une option native et la solution temporelle déjà présente. Comparer à résolution de sortie fixe, sans génération d’images. Reporter Reflex et Frame Generation après la validation de la simulation et des temps d’image.

## 10. Réseau, streaming et remise en état

### Contrat de réplication indicatif

```text
Snapshot = objet, version_asset, génération, révision, tick,
           état_pièces, usure, liaisons_rompues, fonctions, groupes_et_poses
Delta    = objet, génération, révision_base, révision_cible, tick,
           pièces_modifiées, ruptures, créations_et_retraits_de_groupes
Pose     = objet, génération, groupe, tick, position, rotation, vitesses
Effet    = événement, objet, génération, tick, point_local, normale, matériau, graine
```

- Le client envoie une intention de jeu. Le serveur valide les interactions et calcule les impacts physiques. Utiliser le canal fiable existant pour topologie, réparation et pose finale. Les poses intermédiaires sont séquencées et remplaçables. Un effet peut être perdu sans altérer la partie.
- Une graine reproduit un motif visuel. Elle ne synchronise pas une simulation physique complète. Pour les groupes mobiles, interpoler les poses reçues [8]. Ne pas extrapoler à travers une rupture. Une pose reçue avant la création du groupe attend brièvement ou est remplacée par la suivante.
- Ignorer les doublons et anciennes générations. Si la révision de base manque, demander un état complet. Exemple avec l’objet 42, génération 3, révision 7. Un delta 8→9 arrive en avance. Demander le snapshot 9, ignorer ensuite 7→8. Après réparation en génération 4, ignorer tout paquet résiduel de génération 3.
- À l’entrée dans une zone, charger la définition et l’état actuel avant de rendre l’objet interactif. Mettre en tampon les deltas ultérieurs pendant cette opération. Répliquer par intérêt spatial incluant observateurs proches, zone d’arrivée des objets mobiles et occupants. Synchroniser les changements visibles de loin sous forme compacte.
- Pour les objets mobiles qui changent de secteur, transférer l’index spatial sans changer l’identité. Le secteur de départ conserve la suppression du placement initial. Le serveur continue la simulation tant qu’une pièce est active ou choisit une transition finale explicite.

### Persistance et réparation

Sauvegarder les écarts à la carte d’origine, les poses utiles et les fonctions. Journaliser les changements importants puis compacter par snapshots révisionnés. Définir une migration par identifiants pour les réexports. En cas de version inconnue, isoler l’état et journaliser le conflit. Éviter de restaurer silencieusement une boutique intacte avec un inventaire déjà déplacé.

La réparation est une transaction serveur. Vérifier droits, état attendu, volume libre et coût selon RTL. Reporter si un véhicule ou un joueur occupe la zone à reconstruire. Retirer les anciens groupes, restaurer les pièces prévues, recalculer fonctions et caches, incrémenter la génération et sauvegarder le résultat. Utiliser une clé d’opération unique pour éviter la double facturation. Une réparation partielle garde les dégâts des autres composants. Rendre configurables le remplacement municipal, les chantiers et les réparations en garage.

## 11. Performances, tests et livraison

### Expérience de charge

Comparer le quartier intact au même quartier détruit au repos puis en pleine cascade. Exécuter trois parcours de 60 secondes après chauffe et un passage à froid. Fixer build release, commit, matériel, pilote, résolution, météo, pas physique et parcours. Mesurer séparément le serveur dédié et les clients. Les charges suivantes sont des essais proposés.

| Test | Charge | Validation |
|---|---|---|
| Repos | 10 000 placements intacts répartis en secteurs | Aucun corps dynamique éveillé créé pour les objets immobiles au repos |
| Rue | 1, 10 puis 50 ruptures sur une seconde | Files bornées, aucun double collider et retour au repos |
| Structure | Deux travées puis hangar complet | Aucun morceau flottant, nav et collisions cohérentes |
| Réseau | 2 clients puis 20, 60 et 80 clients simulés. Ajouter 100 ms aller-retour, gigue et 2 % de perte | Après resynchronisation, états discrets identiques et poses finales dans la tolérance de quantification |
| Endurance | 100 cycles de casse, sortie de secteur, retour et réparation | Aucune croissance continue des corps, lumières, voix, handles GPU ou entrées de réplication |
| Compatibilité | Client modeste, client RTX, serveur sans GPU | Mêmes obstacles, fonctions et passages. Mesures matérielles manquantes signalées |

**Budgets de départ à éprouver.** À 60 images/s, viser 16,67 ms par image sur la cible moyenne définie avec le studio. Essayer un budget additionnel de 1 ms GPU pour les effets de casse de la scène de rue et 10 % du pas serveur pour la logique de destruction hors solveur. À 30 Hz serveur, ces 10 % valent environ 3,33 ms. Mesurer aussi la hausse du coût du solveur. Ces chiffres ne préjugent ni du tick réel, ni des performances.

Collecter p50, p95, p99 et maximum des temps CPU, GPU et tick serveur. Rapporter séparément les 500 ms suivant chaque choc. Compter contacts, groupes actifs, files, âge de la plus vieille transition, contraintes, changements de colliders, uploads, mémoire, octets par client et resynchronisations. Mesurer les paquets sérialisés. Exemple hypothétique de 20 groupes à 32 octets par pose et 15 envois/s, soit 9 600 octets/s par client concerné avant en-têtes et autres messages.

En surcharge, réduire dans l’ordre les particules et voix secondaires, les ombres de fragments, les subdivisions cosmétiques et la fréquence des poses distantes. Préserver les transitions autoritaires. Si les gros groupes saturent encore le budget, utiliser les variantes de ruine prévues par le serveur. Tester ce chemin en forçant les limites à un niveau très bas.

### Lots à réaliser et preuve attendue

- **Lot 0 · Audit et instrumentation.** Cartographie des systèmes et versions, scène déterministe, rapport de référence et tests sans GPU.
- **Lot 1 · Rue de nuit.** Lampadaire, vitrine, éclairage, collisions, persistance, réparation et deux clients. Livrer une vidéo ou des captures réelles si possible, plus un test de reconnexion.
- **Lot 2 · Mobilier et véhicules.** Poubelle, banc, carrosserie zonée, vitrages, phares, porte et roue détachables. Tester conducteur, passager, observateur et garage.
- **Lot 3 · Architecture.** Boutique, graphe d’appuis, navigation, visibilité distante et hangar destructible. Exporter la visualisation des liaisons avant et après rupture.
- **Lot 4 · Généralisation.** Import et validation des assets, profils qualité, charge réseau, mesure des effets, vérification DLSS facultative et documentation de production.

### Consigne finale pour Fable

Implémente les lots dans cet ordre avec des changements indépendants et testables. Commence par reproduire le comportement existant. Termine chaque lot par les tests du workspace pertinents, les commandes de reproduction, les résultats observés et les limites encore ouvertes. Continue sur les lots suivants lorsque les dépendances le permettent. Si tu n’as pas de GPU ou de serveur de charge, avance sur les tests de graphe, sérialisation, collision, réparation et migration. Distingue clairement ce qui est implémenté, exécuté, mesuré et encore théorique. Conserve une procédure de désactivation par famille d’assets.

## 12. Sources techniques

1. [Epic Games · Destruction Overview](https://dev.epicgames.com/documentation/en-us/unreal-engine/destruction-overview) — organisation des fragments et groupes rigides.
2. [Epic Games · Chaos Fields](https://dev.epicgames.com/documentation/unreal-engine/chaos-fields-user-guide-in-unreal-engine) — zones d’action, ancrages et contraintes.
3. [NVIDIA Blast · Introduction](https://docs.omniverse.nvidia.com/kit/docs/blast-sdk/latest/docs/api/introduction.html) — pièces, liaisons et familles.
4. [NVIDIA Blast · Stress Solver](https://docs.omniverse.nvidia.com/kit/docs/blast-sdk/latest/docs/api/extensions/ext_stress.html) — distribution des efforts dans un graphe de support.
5. [Epic Games · Chaos Modular Vehicles](https://dev.epicgames.com/documentation/unreal-engine/chaos-modular-vehicles-overview) — assemblage et séparation dynamique.
6. [BeamNG · Introduction to JBeam](https://documentation.beamng.com/modding/vehicle/intro_jbeam/) — principe des nœuds et liaisons pour les véhicules.
7. [Rapier · Advanced collision detection](https://rapier.rs/docs/user_guides/rust/advanced_collision_detection/) — contacts et données du solveur Rust.
8. [Glenn Fiedler · Snapshot Interpolation](https://new.gafferongames.com/post/snapshot_interpolation/) — tampon et interpolation réseau.
9. [Bevy · MotionVectorPrepass](https://docs.rs/bevy/latest/bevy/core_pipeline/prepass/struct.MotionVectorPrepass.html) — données de mouvement disponibles par caméra.
10. [Epic Games · Virtual Shadow Maps](https://dev.epicgames.com/documentation/unreal-engine/virtual-shadow-maps-in-unreal-engine) — caches, invalidation et limites spatiales.
11. [Bevy · dlss_wgpu](https://github.com/bevyengine/dlss_wgpu/blob/main/README.md) — intégration Vulkan à vérifier pour les versions du projet.

Les liens vers les documentations courantes évoluent. Pour les appels Rust, revenir au tag exact retenu dans Cargo.lock avant toute implémentation.
