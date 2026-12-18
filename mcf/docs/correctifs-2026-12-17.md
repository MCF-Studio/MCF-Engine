# Correctifs moteur du 17 décembre 2026

Branche `codex/correctifs-moteur-1712` issue de `bba1a0a51`. Essais Windows en développement,
sans compilation release. Amont Bevy consulté jusqu’à `d27c313cf`. Les
[patchs isolés](amont/patchs-bevy.md) sont à réexaminer lors de la prochaine synchronisation.

## Précision et contrôle GPU

Le premier patch soustrayait la caméra après avoir ajouté les sommets aux coordonnées absolues.
À −11 110 m, le demi-côté de 50 mm du repère était déjà arrondi à 49,805 mm. Le nouveau calcul
soustrait la caméra à la translation du modèle puis applique la base au sommet local. Il est identique
en profondeur et en couleur. Les projections orthographiques conservent leur matrice stabilisée.

Sur Vulkan, 1 280 × 720, sans MSAA, lacet de 0,2° par image, 600 images de chauffe et 60 paires.
Origines (0, 0) et (−11 110, 8 349) m. Chaque saut est la norme de la variation de l’écart
des barycentres blancs entre deux images consécutives. Les deux premières lignes viennent des PNG
archivés de la recette R4, relus avec le même script. Les autres sont de nouvelles captures.

| Version | Distance | Moyenne (px) | Maximum (px) |
|---|---:|---:|---:|
| Avant | 3 m | 0,28621 | 1,12785 |
| Patch précédent | 3 m | 0,10170 | 0,50031 |
| Branche | 1 m | 0,00000 | 0,00000 |
| Branche | 3 m | 0,00000 | 0,00000 |
| Branche | 3,1415 m | 0,00517 | 0,05737 |
| Branche | 10 m | 0,00000 | 0,00000 |

À 3 m, 0,00143 % des pixels de la scène complète diffèrent en moyenne de plus de 24 niveaux de gris.
Le seuil de 0,05 px est atteint sur le repère à 3 m. À 3,1415 m, le maximum dépasse encore 0,05 px.
Une translation ou une simulation déjà arrondie en `f32` reste arrondie. Les six commits de Renfort sont
intégrés et compilés. Les murs passent au repère local avant conversion. Les fondations, le recentrage
en jeu et la migration des outils de l’éditeur restent dans le [chantier d’origine](origine-rendu.md).

Pour reproduire depuis `mcf/`, compiler l’exemple `saut_pixels` de `mcf_monde` avec la fonctionnalité
`rendu` sur un créneau autorisé. Lancer deux fois avec `MCF_ORIGINE` valant `0,0` puis `-11110,8349`,
`MCF_DISTANCE=3`, `MCF_IMAGES=60`, et deux dossiers vides distincts dans `MCF_DOSSIER`.
Lancer `python bench/saut_pixels.py origine loin --seuil 0.05` avec NumPy et Pillow.
Le seuil du script concerne la moyenne. Le maximum est aussi affiché.

## Ombres et plantes

Pour la seconde scène, choisir `MCF_ORIGINE=0,0`, `MCF_IMAGES=3` et successivement
`MCF_LOD=1`, `2`, `3` dans les sous-dossiers correspondants. Lancer `python bench/ombres_lod.py dossier`.
La caméra du plan porte explicitement `ShadowLodOrigin`. À 5 km et à proximité, les trois paires
d’images sont identiques. Désactiver l’ombre du cube change respectivement 734, 758 et 780 pixels
de plus de 24 niveaux sur au moins un canal. Le carré vert à mi-fondu laisse passer 512 pixels bleus
sur 1 024 dans chaque image. Le rapport Bevy reste inédit. Le chargeur Vulkan signale des fichiers
de couche TikTok absents sur ce PC. Aucune erreur de shader dans ces captures.

L’herbe dense et les imposteurs en sortie finale utilisent une permutation fixe des 16 seuils par carré.
Sur une grille théorique de 1 280 × 720 à mi-fondu, la correspondance avec le pixel situé quatre colonnes
plus loin passe de 100 % à 50,40 %, avec 460 800 pixels conservés. Les fondus croisés restent complémentaires
de Bevy. Refaire la recette visuelle des trois grilles dans l’éditeur, y compris en mouvement.

## Mémoire

- Sur le plan de la carte de recette de 8 001 échantillons par côté au pas de 8, les positions,
  normales, couleurs et indices représentent 69 198 760 octets. Les 24 copies de textures des huit
  matériaux avec leurs mipmaps RGBA représentent 67 108 832 octets. Ces données peuvent sortir du
  monde principal après extraction. Environ 130 Mio de données CPU sont concernés. La mémoire privée
  du processus et son pic restent à remesurer sur la même carte.
- Les chaînes et tableaux de mipmaps réservent leur taille calculée avec vérification des débordements.
  Par lecture GPU des clusters, le décompte statique des références supplémentaires conservées passe
  de 1 à 0. Pour une lampe cachée, le retrait du composant des vues doit libérer les six faces
  d’une ponctuelle ou la vue d’un spot. Les tests amont du workspace Bevy n’ont pas été lancés séparément.
- Le plugin local `mcf-rust-lsp` désactive le préchargement du cache et limite Cargo à deux tâches.
  Aucun processus arrêté. Effet sur les 5,7 Go à contrôler à la prochaine relance avec ce plugin.

Le 18 décembre à 7 h 12, deux sessions de `rust-analyzer` lancées avant les réglages
engagent 5 777,4 et 5 777,0 Mio privés. Leurs ensembles résidents sont alors de 24,4 et
53,2 Mio, pages partagées comprises. Windows indique 4 413 Mio de RAM disponible et
12 427 Mio avant la limite d’engagement. Les 11,28 Gio privés cumulés ne permettent
donc pas de conclure que les deux processus occupent 11,28 Gio de RAM.

Depuis `mcf/`, sous PowerShell 7 sur Windows, le [relevé](../tools/mesure/memoire.ps1)
suit aussi l’éditeur, le client, le serveur et les outils de compilation. Pour comparer
deux ouvertures de la même carte, lancer la commande avant chacune avec des noms de sortie
différents. Comparer les maxima par processus sur les mêmes phases de chargement, en gardant
à l’esprit qu’un pic entre deux relevés peut échapper à la mesure.

```powershell
./tools/mesure/memoire.ps1 -Releves 120 -Intervalle 1 | Export-Csv -NoClobber -Path memoire.csv
```

## Soir du jour 172

Le test `soiree_du_jour_172_par_quart_d_heure` calcule le cycle par défaut avec atmosphère.
La première correction limitée à 0,5 EV laissait encore la ville plus claire à 20 h qu’à 18 h.
Depuis le 18 décembre, la caméra avec nuit lisible et ciel physique rejoint progressivement
l’exposition nocturne entre 0 et −10,5° de hauteur solaire. Cette courbe agit également à l’aube.
Le soleil hors atmosphère reste blanc à 130 000 lux. Le réglage sans ciel garde sa courbe initiale.

| Heure | Hauteur (°) | EV avant | EV après | Ambiante (cd/m²) | Intensité du ciel |
|---|---:|---:|---:|---:|---:|
| 18 h 00 | 15,9120 | 13,5608 | 13,5608 | 0,0000 | 1,000000 |
| 18 h 15 | 13,3382 | 13,2626 | 13,2626 | 0,0000 | 1,000000 |
| 18 h 30 | 10,8025 | 12,9004 | 12,9004 | 0,0000 | 1,000000 |
| 18 h 45 | 8,3095 | 12,5442 | 12,5442 | 0,0000 | 1,000000 |
| 19 h 00 | 5,8642 | 11,9661 | 11,9661 | 0,0000 | 1,000000 |
| 19 h 15 | 3,4719 | 11,1699 | 11,1699 | 0,0000 | 1,000000 |
| 19 h 30 | 1,1380 | 9,7113 | 9,7113 | 0,0000 | 1,000000 |
| 19 h 45 | -1,1316 | 7,6707 | 8,8060 | 0,2332 | 0,826634 |
| 20 h 00 | -3,3307 | 4,4626 | 7,5718 | 1,4559 | 0,231994 |
| 20 h 15 | -5,4529 | 3,0575 | 5,8262 | 2,4414 | 0,026546 |
| 20 h 30 | -7,4913 | 3,0000 | 4,1956 | 2,5000 | 0,000416 |
| 20 h 45 | -9,4386 | 3,0000 | 3,1715 | 2,5000 | 0,000000 |
| 21 h 00 | -11,2873 | 3,0000 | 3,0000 | 2,5000 | 0,000000 |

Sur la scène de référence ville, la [mesure GPU par quart d’heure](mesures/2026-12-18-soir.csv)
ramène la clarté moyenne de la bande urbaine de 166,05 à 75,72 sur 255 à 20 h, pour 39,90 à minuit.
La part du ciel dépassant 245 passe de 45,31 % à 0 % à 20 h. Un léger regain subsiste en ville
entre 20 h 15 et 20 h 30 (65,78 à 67,51). Les écarts absolus RVB moyens restent sous 0,001 niveau
jusqu’à 19 h 30, à 21 h et à minuit. L’éditeur sur carte réelle reste à vérifier.

Pour reproduire, utiliser la version de `lumiere.rs` précédant `bad619fdc` puis la version actuelle.
Lancer `demo_ambiance --scene ville --jour 172 --heure 20 --hors-ecran --largeur 960 --hauteur 540`
en remplaçant l’heure par 0 puis les heures décimales de 18 à 21 par pas de 0,25. Utiliser Vulkan,
`MCF_IMAGES=110` et dans chaque dossier `MCF_CAPTURE=<quart>.png`, avec le numéro du quart depuis
minuit (80 pour 20 h). Depuis `mcf/`, lancer `python bench/soir.py avant apres`. Le script mesure
la clarté sRGB après affichage sur les lignes 0 à 129 (ciel), 215 à 309 (ville) et 420 à 539 (sol).

## Véhicules

À 12 m/s, 80 pas à 64 Hz, volet à z = −8 m. Le centre de la berline termine à −5,856 m
fermé, −5,886 m ouvert à 10 % et −14,270 m ouvert en grand. Les deux premières poses
déclenchent un choc. En conduite dans l’éditeur, les portes gardent leur pose à la prise
du volant. Les boîtes sont triées sur X une fois, les contacts retenus par profondeur
puis ordonnés par identifiant. Le test de recherche garde trois candidates sur 2 001.

Sans état fourni, `SolMonde` traite les portes comme fermées. Un hôte qui anime des portes doit
renouveler l’instantané `avec_portes` ou intégrer `Obb::boite_vehicule` à son propre sol.
Le jeu utilise son propre chemin de collision. Les murs fixes de l’aperçu restent traversables.
La bibliothèque `mcf_vehicule` reste réservée à Engine. Coût de base, contact poteau/angle et
comparaison Linux/Windows restent ouverts. Aucune activation préventive de `libm`.

## Réseau

Au moins 64 observateurs et plusieurs fils disponibles déclenchent la préparation parallèle des vues.
Les modifications Lightyear sont appliquées ensuite dans l’ordre des liens. Les cellules vides sont
évincées et les recherches de très grandes portées se rabattent sur les cellules occupées.

Test `memes_vues_sur_un_et_plusieurs_fils`, avec `MCF_MESURER_VUES=1`. Grille de 256 entités,
rayons 10 et 30 m, 50 préparations par mesure, premier passage puis trois répétitions, en ms par calcul.

| Observateurs | Un fil | Trois fils |
|---|---|---|
| 200 | 1,278 / 1,423 / 1,301 / 1,359 | 0,493 / 0,630 / 0,521 / 0,557 |
| 256 | 1,579 / 1,897 / 1,644 / 1,637 | 0,642 / 0,744 / 0,696 / 0,676 |

Vues, périodes et ensembles de changements égaux pour 0, 1, 65, 200 et 256 observateurs.
Les répétitions ont partagé la machine avec le compilateur. Cette mesure exclut les écritures ECS,
la sérialisation, le chiffrement et les sockets. Le [banc UDP du 18 décembre](mesures/2026-12-18-udp-windows.md) complète ces mesures locales.
Le transport `lightyear_udp` 0.31 garde la socket privée et envoie par datagramme.
L’envoi groupé et le parallélisme du netcode restent à traiter dans cette couche.

## Personnage

Le test facultatif `mixamo` de `mcf_anim` (fonctionnalité `essai-glb`, variable `MCF_MIXAMO_GLB`,
option de test `--ignored`) charge le vrai `perso_joueur_std.glb` via Bevy.
Les 52 cibles du masque sont présentes dans `running`, 43 au-dessus des hanches et 9 dans
le groupe inférieur, sans recouvrement. Le rendu avec une arme relève encore de Game.

Les 8 à 11 cm décrivent le déplacement du corps par pas. La dernière mesure de traversée
consignée dans la feuille de route est de 18 mm. Le solveur se trouve dans le dépôt
distinct `mcf-tissu`. Aucune modification du tissu ou des poids de la jupe ici.

## Vérifications

`cargo fmt --check` et Clippy avec `--all-targets -- -D warnings` passent pour les six crates ciblées
(`mcf_core`, `mcf_monde`, `mcf_editor`, `mcf_ambiance`, `mcf_anim`, `mcf_network`), avec les fonctionnalités
de rendu, de serveur et de recette GLB. Les 387 tests initiaux passent. La seconde passe ajoute un test de transition sur courbe personnalisée et relance les 351 tests de bibliothèque du cœur, du monde, de l’animation et de l’ambiance avec succès.

| Suite | Tests réussis |
|---|---:|
| Ambiance, cœur, monde, animation en bibliothèque | 108 + 18 + 218 + 7 |
| Intégration de l’animation et GLB du joueur | 5 + 1 |
| Modèles réels des maisons et de la supérette | 5 |
| Réseau en bibliothèque, pertinence et UDP local | 24 + 2 |

Le test manuel de la maison surélevée attendait encore un battant sans collision. Lecture directe
du GLB et contrôle de l’enfant `Door_16-col` effectués. Le test vérifie désormais également ses
dimensions (0,665 × 2,115 × 0,060 m). Les autres mesures manuelles de carte et de charge ne sont
pas comprises dans ce décompte.
