# Passation à Claude — cartographie Kavala

L’équipe demande que Claude reprenne le moteur ; Codex continue la conception de la carte.
Ce fichier est notre point de coordination local. Ne pas modifier le projet de carte en parallèle.

Mis à jour après la composition de la place, à la demande de l’équipe : ce fichier rassemble les soucis
rencontrés et les pistes de reprise. Les constats se rapportent à cette session ; vérifier les éventuels
changements intervenus depuis. Les propositions ci-dessous ne sont pas toutes des défauts démontrés.

## Correctif moteur déjà présent

Commit local `57aa1dc84`, branche `codex/routes-carrefours-kavala` : rubans routiers adaptés au profil
vertical (tolérance 2 cm), coupes réelles partagées avec les carrefours, enveloppe convexe de repli des
centres invalides. Pas de nouvelle dépendance ni modification de Bevy.

Lire [le correctif et les mesures](correctif-voirie-2026-12-03.md) et
[le diagnostic reproductible](diagnostic-routes-intersections-kavala-2026-12-03.md) avant de refaire ces travaux.
122 tests passent ; clippy ciblé noyau et éditeur passe. Ces vérifications précèdent les changements de Claude.
L’ancien maillage était moins coûteux mais incorrect sur relief : ne pas annoncer un gain de FPS.

## Points restant à traiter côté moteur

1. **Conformité terrain/chaussée** : le profil longitudinal peut être exact et les triangles du terrain à 4 m
   affleurer entre stations ou sur les bords. Un sondage local a encore trouvé environ 5 cm avant la reprise
   périphérique du relief. Étudier une solution locale aux emprises, mise en cache ; pas de raffinement global
   de l’île de 32 km, ni de surélévation arbitraire de tout le réseau.
2. **Routes sur flanc de montagne** : le terrassement impose le profil sur l’emprise, puis crée des talus.
   Exposer profil source/final, pente longitudinale et transversale, déblai/remblai. Ne pas écrêter les pentes
   aveuglément. Une partie des anciennes tranchées venait de notre nivellement cartographique à 12 m ; c’est
   documenté et repris depuis la sauvegarde, pas un défaut moteur démontré.
3. **MCP** : pose/transformation de décor, marqueurs, zones et calques de référence manquent. Réutiliser les
   transactions validées et annulables de `Carte`, lecture par identifiant et filtres d’emprise paginés.
   Pour une composition de mobilier, il faut actuellement passer par l’interface ou rouvrir après un outil
   ponctuel de carte. Priorité utile pour le travail en cours.
4. **Surfaces de places/quais** : les dalles décoratives sont soumises à la portée de 600 m des petits objets.
   Une vraie surface de place adaptée au relief et visible au survol serait préférable à l’assemblage de
   dalles. Conserver LOD, partage des maillages et limites de portée ; ne pas augmenter toutes les portées.
5. **Bibliothèque** : le bouton de pose arme bien l’outil mais la fenêtre n’a pas toujours disparu lors de
   nos essais. Fermeture manuelle du panneau utilisée. À reproduire à la souris avant de conclure.
6. **Captures** : synchroniser la capture avec une image rendue après application de la caméra ; les captures
   immédiates après changement de vue peuvent être transitoires. Voir les limites du constat dans le retour.

## Édition de carte : autres difficultés concrètes

### Lecture et pose par MCP — confirmé dans le code

- `lister` renvoie les 200 premiers éléments par catégorie, sans pagination ni filtre spatial. Sur plus de
  16 000 bâtiments, le contenu local recherché n’est souvent pas accessible. Les routes renvoient leurs
  extrémités et le nombre de points, mais pas leur tracé complet ; les zones renvoient le nombre de sommets,
  mais pas leur contour. Il manque une lecture complète par identifiant et une recherche dans une emprise.
- `etat` indique un nombre de conflits bâtiment/route, sans liste exploitable des objets concernés. Proposer
  un diagnostic paginé donnant identifiants, localisation et nature de chaque conflit. Distinguer pente,
  chevauchement routier et chevauchement entre bâtiments ; un compteur seul ne suffit pas à corriger la carte.
- Pas de lecture du catalogue de mobilier et de ses dimensions par MCP. Les catalogues JSON ont dû être lus
  sur disque ; les encombrements des modèles ont parfois été vérifiés dans les accessors glTF. Une recherche
  de catalogue avec identifiant, dimensions mesurées et disponibilité faciliterait une pose à la bonne échelle.
- La pose groupée du mobilier a nécessité sauvegarde, fermeture, outil ponctuel utilisant `Carte`, puis
  réouverture. Ce contournement casse la continuité de la session et de l’historique d’édition en mémoire.
  Préférer des commandes de lot bornées, atomiques et annulables : tout valider avant de modifier, une étape
  d’historique pour une composition, plafond d’objets et résultats par identifiant. Ne pas exposer d’écriture
  arbitraire de composants ou de chemins de fichiers.

Validation proposée : lire un marqueur créé à la souris, retrouver tous les objets d’une emprise contenant
plus de 200 éléments, poser un petit ensemble de mobilier, annuler puis refaire et rouvrir ; comparer les
données. Tester également une requête invalide au milieu du lot : aucune pose partielle attendue.

### Sols, pente et mobilier — limites confirmées, choix de conception à discuter

- Pour le pavage, `floor_4x4` fournit une dalle de 4 × 4 m. L’échelle étant uniforme, agrandir une dalle
  augmente aussi son épaisseur et la taille de sa texture. Le contour irrégulier oblige à assembler des
  dalles de plusieurs tailles et laisse des transitions à traiter. Ne pas présenter ce montage comme le
  système définitif de places/quais.
- Le sol du décor est évalué sous son point d’origine, pas sous toute son emprise. Un grand objet peut
  donc flotter ou s’enfoncer sur une pente malgré une origine bien posée. Ajouter un aperçu des points
  d’appui ou un diagnostic d’assise avant de décider s’il faut déplacer, incliner ou terrasser.
- `ObjetDecor` stocke une position, un cap, une échelle uniforme et un décalage vertical, mais aucun tangage
  ni roulis. Impossible dans ce format d’aligner une dalle inclinée au relief. Les bâtiments modélisés
  possèdent déjà ces angles ; étudier le besoin côté décor avec validation bornée et conservation de
  l’historique. Une surface dédiée drapée sur le terrain reste une autre solution pour les sols.
- Ajouter un pavage ne relève pas automatiquement le mobilier déjà présent. Ici, fontaine, arbres et banc
  ont nécessité des ajustements. Un mode d’alignement explicite et un aperçu du sol fini seraient utiles ;
  ne pas relever silencieusement tous les objets voisins.

Validation proposée : dalle, banc et jardinière sur plat puis pente légère, contrôle des pieds, du dessous
et des bords ; retoucher le relief, annuler, enregistrer et rouvrir. Mesurer les reconstructions locales.

### Bibliothèque et raccourcis — observations à reproduire

Le double-clic sur une vignette et le bouton « Poser sur la carte » ont bien armé `PoserObjet`, confirmé dans
`etat`, alors que le panneau restait parfois ouvert devant la carte. Fermer son panneau avec la croix a permis
de poser normalement. Dans `conception/bibliotheque.rs`, vérifier l’état egui chargé par
`id.with("collapsing")` et sa persistance ; c’est une piste de lecture, pas une cause prouvée.

La saisie automatisée par collage a parfois écrit « v » dans la recherche ; Ctrl+A a parfois ajouté « a ».
Double-clic pour sélectionner le mot puis frappe simple ont fonctionné. **Le collage et les raccourcis
manuels n’ont pas été testés dans les mêmes conditions** : ne pas réparer le moteur sur cette seule base.
Comparer frappe physique et injection avec le même focus, vérifier la réception des modificateurs et la
gestion du presse-papiers dans egui. Aucun diagnostic établi ici sur Ctrl+C/Ctrl+D ou le glisser-déposer.

## Lancement et outillage — séparer moteur et automatisation

- Binaire de développement lancé directement : premier échec Windows `-1073741515` sans les DLL nécessaires
  dans `PATH`, puis textures cherchées dans `target/debug/assets` sans racine explicite. Contournement utilisé :
  dossiers DLL Rust/Bevy dans `PATH`, `BEVY_ASSET_ROOT` et `CARGO_MANIFEST_DIR` vers `mcf/crates/mcf_editor`.
  Prévoir un lanceur fiable ; ne pas conclure sur le futur paquet autonome à partir de ce lancement dev.
- Pour disposer du pilotage, le binaire doit être construit avec `--features dev,remote` et lancé avec
  `--remote`. Une reconstruction `--features dev` seule ne fournit pas nécessairement le pilotage attendu.
  Ne jamais diffuser le jeton du fichier de session ; le lire uniquement dans le client local autorisé.
- L’exécutable Windows est verrouillé pendant son utilisation. Sauvegarder avant fermeture si une
  reconstruction remplace ce même binaire. Les compilations d’autres agents peuvent utiliser un autre
  dossier cible : ne pas arrêter leurs processus pour libérer notre outil.
- J’ai mélangé une invocation Cargo depuis la racine avec une invocation depuis `mcf/`, donc des réglages
  de linker différents et des reconstructions inutiles. Un outil ponctuel a ensuite rencontré `LNK2019` /
  `LNK1120` sur des symboles anonymes LLVM dans le cache incrémental. Une compilation de cet outil avec
  `rust-lld` et un dossier incrémental neuf a réussi. **Incident d’outillage de cette session**, aucune preuve
  d’un défaut du code du moteur. Garder un répertoire de travail et une configuration stables.
- Les chargements du projet complet comprennent de nombreuses tuiles PNG et des milliers de fichiers de
  cellules. Les temps ont varié avec plusieurs compilations en parallèle. Le banc documenté isolait
  47,230 s d’ouverture, hors mesure de géométrie ; ne pas extrapoler à un temps de démarrage garanti.
  Un état de chargement et une progression aideraient à distinguer attente normale et panne du pilotage.
- L’automatisation Windows a parfois capturé une fenêtre occluse par une autre application, signalé une
  entrée utilisateur concurrente ou renvoyé une petite capture d’icône 16 × 16 en plus de la grande fenêtre.
  J’ai dû actualiser la sélection et choisir la capture de la vraie surface. Ce sont des difficultés du
  pilotage desktop, **pas des défauts démontrés de l’éditeur**. L’appui physique sur Échap a arrêté ce pilotage,
  conformément à son fonctionnement ; ne pas contourner cette interruption.

## Ce qui venait de ma cartographie, à ne pas corriger dans le moteur

- Première place mal localisée : l’équipe l’a corrigée avec son marqueur. Garder ce repère.
- Échelle initiale du calque inadaptée : le recalage actuel utilise le quadrillage supposé de 100 m.
  Cette hypothèse et les dimensions doivent rester vérifiables ; ce n’est pas une calibration certifiée.
- Corridors trop aplanis à 12 m par mon outil de reprise, d’où certaines tranchées. Les 471 points de reprise
  périphérique viennent de la sauvegarde précédant ce nivellement. Ne pas supprimer tous les déblais du
  moteur pour masquer ce problème de donnée.
- Pentes des voies de colline et assises des bâtiments : encore du travail de conception et de validation
  véhicule. Le correctif de ruban ne rend pas automatiquement tous les tracés praticables.

## Ordre de reprise suggéré et contraintes de coût

1. Lire le correctif déjà livré et conserver ses tests de régression.
2. Ouvrir les opérations MCP de lecture/pose locales manquantes : c’est le principal blocage du travail carte.
3. Reproduire les petits soucis de bibliothèque et de saisie avec la souris/le clavier physiques.
4. Diagnostiquer les affleurements terrain/chaussée et les assises sur pente sur une petite zone témoin.
5. Concevoir les surfaces de places/quais avec une politique de visibilité adaptée.

Conserver le calcul par zones modifiées, les maillages/matériaux partagés, les caches et les LOD. Aucun calcul
de géométrie du réseau entier par image, aucun terrain de 32 km raffiné uniformément à 1 m. Mesurer séparément
CPU de reconstruction, GPU, mémoire et coût au repos ; les chiffres de géométrie ne prouvent pas les FPS.

## État de la carte et précautions de reprise

- Projet `mcf/cartes` non versionné, sauvegardes locales multiples : ne pas remplacer par une ancienne copie.
- Calque `kavala_no_sea`, échelle actuelle 1,242236 m/px ; conserver le marqueur utilisateur
  « Vrai place kavala » à `[-11145.5078125, 8371.1005859375]`.
- La composition des abords est enregistrée et la carte a été rouverte : cinq bâtiments supplémentaires et
  55 instances de décor, dont 23 éléments de sol et 32 de mobilier. Le dernier `etat` après réouverture
  comptait 16 533 bâtiments et 3 514 tronçons. Aucun développement de fonctionnalité en parallèle de Claude.
- Outil ponctuel `mcf/outils/kavala/composer_place_session.rs`, spécification et rapport dans le même dossier.
  Les instances créées sont identifiées dans le rapport pour une reprise sélective.
- Le même conflit bâtiment/route est présent avant et après : `61862cdbe653f049`, aucun conflit ajouté selon
  `Carte::conflits`. Le relevé du mobilier est dans `composition-place-appliquee.json`, avec les retouches de
  hauteur dans `retouches_sol`. Sauvegarde partielle : `mcf/cartes_sauvegarde_2026-12-03_10-avant-composition-place`.
- Ne pas rejouer `composer_place_session.rs` sur la carte courante : cet outil ponctuel n’est pas idempotent.
  Préserver les objets utilisateur et utiliser les identifiants du rapport pour toute reprise sélective.
- Le contrôle visuel final de cette seconde composition par Codex a été interrompu par Échap ; l’équipe
  a ensuite vu le résultat et l’a accepté comme base. Cela ne remplace ni une validation des passages de
  véhicules, ni un banc de performances, ni un contrôle de toutes les assises et transitions du pavage.

Observations détaillées et besoins artistiques :
[retour de cartographie](retour-cartographie-kavala-2026-12-03.md).
