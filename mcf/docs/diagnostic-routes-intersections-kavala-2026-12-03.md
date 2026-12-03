# Kavala — diagnostic des routes et intersections, 3 décembre 2026

**Mise à jour : correction prise en charge à la demande de l'équipe.** Voir le
[correctif, ses tests et ses mesures sur la grande carte](correctif-voirie-2026-12-03.md).
Le diagnostic initial et ses essais sont conservés ci-dessous.

Demande de l'équipe : trouver les causes et proposer une correction **optimisée pour une île de 32 km et le
multijoueur**, sans développer les fonctionnalités moteur pendant la session cartographie.

Résultat : un défaut de maillage longitudinal reproduit sur une carte synthétique ; deux incohérences de
géométrie de carrefour relevées sur le réseau enregistré de Kavala. Aucun correctif moteur n'est appliqué ici.
Le diagnostic ne modifie aucun fichier de carte. L'éditeur conserve les modifications non enregistrées de
l'utilisateur ; les statistiques du réseau ci-dessous concernent la dernière version enregistrée sur disque.

## 1. Routes — la chaussée ne suit pas le profil qui terrasse le terrain

### Cause reproduite

- `mcf_carte/src/relief.rs` calcule `ProfilLong` avec `PAS_PROFIL_M = 2.0`.
- `mcf_geo/src/trace.rs::discretiser` conserve seulement les deux extrémités d'une droite sans point de forme.
- `mcf_carte/src/geometrie.rs::GeoTroncon::abscisses_rognees` renvoie les stations des sommets de cet axe.
- `mcf_editor/src/conception/scene.rs` utilise seulement ces stations pour les altitudes passées à
  `mcf_geo::maillage_bande`, tandis que le terrassement consulte le profil en long à l'intérieur du tronçon.

Le terrain suit donc une bosse que les deux triangles de la chaussée ne peuvent représenter. La route est
partiellement sous le terrain, ou peut passer au-dessus d'un creux : les coupures visuelles ne prouvent pas
une déconnexion du graphe.

### Reproduction et résultat brut

Carte isolée de 512 m, relief à 4 m, rue droite de 400 m traversant une bosse gaussienne de 8 m. Fonctions
actuelles de `mcf_carte` et `mcf_geo`, sans Bevy et sans modifier la carte du jeu.

| Mesure | Résultat |
|---|---:|
| Échantillons du profil en long | 201 |
| Points de l'axe rendu | 2 |
| Sommets de la chaussée actuelle | 4 |
| Terrain au milieu | 19,9102 m |
| Chaussée actuelle au milieu | 12,1314 m |
| Chaussée attendue au milieu, surélévation de 10 cm comprise | 20,0102 m |
| Chaussée enfouie sous le terrain au milieu | **7,7788 m** |

Un maillage d'essai qui reprend les stations du profil donne 402 sommets et retrouve exactement la cote
attendue au milieu. Ce maillage d'essai n'a pas été branché dans le moteur.

### Solution proposée, avec budget géométrique

Ne pas ajouter systématiquement un sommet tous les 2 m sur toutes les routes de l'île. Préserver les données
de tracé éditables et produire une **géométrie dérivée** :

1. Conserver les sommets nécessaires à la courbe horizontale, les coupes des carrefours et les changements de
   profil. Ne pas simplifier ces points au détriment de l'exactitude Plan/3D.
2. Sur les portions droites entre ces stations obligatoires, ajouter les stations nécessaires pour suivre le
   profil vertical avec une tolérance bornée, plutôt qu'un pas fixe partout.
3. Construire toutes les bandes d'une route avec les mêmes stations et altitudes. Partager exactement les
   sections de raccord avec le carrefour.
4. Mettre le résultat en cache et ne recalculer que les tronçons affectés par une modification du tracé,
   du profil, du relief ou des carrefours voisins. Aucun nouveau calcul de géométrie à chaque image.

Essai de sélection adaptative sur le profil droit de la reproduction : **39 stations, 78 sommets** contre
402 pour l'essai uniforme, avec une erreur verticale maximale de **0,016670 m** aux stations de référence,
pour une tolérance de 0,02 m. Soit environ **81 % de sommets en moins que le maillage uniforme**, sur ce cas.
Cela ne mesure ni les FPS, ni le coût CPU/GPU, ni le budget de toute l'île. La tolérance de production reste
à décider et à mesurer. La représentation utilisée pour la collision doit aussi être contrôlée si elle
diffère de celle du rendu.

## 2. Intersections — centres absents et sections de raccord différentes

### Analyse du réseau enregistré

Le diagnostic ne charge que `reseau.json` et le manifeste ; il calcule `geometrie::calculer`, sans construire
le relief de 64 millions d'échantillons ni lancer un second éditeur.

Échantillon : nœuds de degré au moins deux reliés à au moins un tronçon nommé `Kavala…`.

| Contrôle | Résultat |
|---|---:|
| Nœuds examinés | 99 |
| Chaussée centrale vide malgré un recul positif des bras | **9** |
| Nœuds avec écart entre coupe théorique et extrémité effective du bras supérieur à 1 cm | **17** |
| Écart maximal de ces centres de section | **4,297733 m** |

Les deux catégories peuvent concerner le même nœud : ne pas les additionner comme des cas distincts.
Les valeurs sont des mesures de géométrie dérivée, pas un jugement sur chaque détail visuel de l'éditeur.

### A. Les bras sont reculés mais le centre est vide

Dans `mcf_geo/src/carrefour.rs::carrefour`, les reculs sont calculés avant le polygone. Si le polygone est
trop petit ou non simple, la fonction interne renvoie `Vec::new()`, mais les reculs positifs restent dans
le résultat. `mcf_carte/src/geometrie.rs::calculer` applique alors ces reculs aux bras. Enfin `scene.rs`
ne dessine pas de chaussée centrale lorsque le polygone est vide : il manque une pièce du carrefour.

Cas pour inspection : nœud `830719bdc7ffbb3e`, degré 3, position `[-11361.0889, 8193.1694]`.
Les deux polygones sont vides ; l'écart de coupe mesuré vaut zéro, donc ce cas permet d'isoler le problème
du centre absent de celui des bras courbes. La caméra a été cadrée sur ce point pendant le diagnostic.

Solution proposée : valider l'ensemble **polygones + sections de coupe + reculs** comme un résultat cohérent.
Une génération invalide ne doit pas raccourcir silencieusement les bras sans remplir le centre. Construire
un raccord robuste à partir des sections effectivement coupées ; à défaut, produire un repli explicite et
signalé, conservant une surface continue. Le choix du repli doit éviter les auto-intersections, les trous
et les recouvrements incontrôlés. Une emprise de trottoir vide et une chaussée non vide méritent également
un contrôle séparé : deux cas de ce type figurent dans le CSV.

### B. Les bras courbes ne finissent pas sur les coupes utilisées par le carrefour

Le carrefour reçoit la direction du premier ou dernier segment de chaque axe. Il place sa coupe selon
`centre + direction × recul`. Le ruban est ensuite coupé par distance **le long de l'axe courbe** dans
`rogner`. Si une courbe commence avant la distance de recul, cette extrémité n'est plus au point calculé
sur la tangente initiale. La normale locale peut également avoir tourné.

Exemple mesuré : nœud `4c34e7b4e4c6eb3f`, position `[-11415.4803, 8394.4002]`, décalage de centre de section
**4,297733 m**. Les polygones centraux existent dans ce cas : il permet d'inspecter un mauvais raccord sans
le confondre avec l'absence de centre.

Solution proposée : une section de coupe calculée une seule fois depuis la polyligne finale, avec ses bords
gauche/droit et son altitude, doit servir **à la fois** au ruban et au polygone central. Ne pas recalculer deux
approximations indépendantes. Les rayons et reculs peuvent devoir être réduits pour les bras très courts.

À vérifier ensuite, sans conclusion chiffrée ici : `Reseau::tracer` recherche les croisements sur les
polylignes de contrôle, alors que le rendu peut être arrondi. Des axes de contrôle qui se coupent et des arcs
dessinés qui se coupent ne sont pas nécessairement les mêmes intersections. Commencer par corriger les deux
incohérences reproduites avant de modifier cette convention.

## 3. Optimisation et critères de réception pour l'agent moteur

- Garder les tracés source compacts : éviter un contournement qui injecte des centaines de points de forme
  dans `reseau.json` et rend l'édition lourde.
- Calculer et mettre en cache le maillage localement, par tronçon/carrefour et cellule ; conserver le
  regroupement des matériaux et les données de collision/navigation séparées du rendu.
- En Plan, conserver l'exactitude horizontale du même noyau. Préserver les sections de raccord à chaque LOD
  pour éviter des fissures entre tronçon et carrefour.
- Tester : longue droite sur bosse et creux ; T/X plats puis inclinés ; largeurs différentes ; angles aigus ;
  bras courts ; courbe commençant dans le recul ; les nœuds réels listés dans le CSV.
- Contrôler que les stations obligatoires sont partagées, que les polygones sont simples et remplis et que
  les bras ne sont pas reculés sans centre valide. Distinguer l'écart voulu de 2 cm entre chaussée du
  carrefour et ruban (`+0,12` contre `+0,10`) d'une vraie marche.
- Avant généralisation : mesures avant/après en `bench-release` sur la grande carte — triangles, RAM/VRAM,
  temps de construction initiale et de modification locale, FPS 1 % low. Aucun gain de FPS n'est démontré
  par les essais présents.

## Pièces jointes locales

- `mcf/outils/kavala/diagnostic_ruban_kavala_session.rs` : programme de reproduction et d'analyse en lecture seule,
  rangé hors des sources du moteur. Il a été compilé comme exemple temporaire de `mcf_carte` puis déplacé ici.
- `mcf/outils/kavala/diagnostic-routes-resultats.txt` : sortie brute de la reproduction et de l'analyse.
- `mcf/outils/kavala/diagnostic-intersections.csv` : identifiants, degrés, coordonnées et écarts des cas relevés.
- `mcf/outils/kavala/routes-diagnostic.png` et `intersection-centre-manquant.png` : captures de l'éditeur.

Le binaire local construit est `mcf/target/debug/examples/diagnostic_ruban_kavala_session.exe`. Son argument
optionnel est le dossier de carte ; il lit le réseau et écrit le CSV de diagnostic dans le dossier de travail
`mcf/outils/kavala/`. Il n'enregistre pas la carte et ne pilote pas l'éditeur.
