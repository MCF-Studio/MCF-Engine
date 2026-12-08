# Ponts — doc de conception (E-8, consigne E-33)

État : **conception**, aucun code. Demande d'Aroun du 2026-12-09 (« le moteur a-t-il des ponts ? »), consigne
E-33 de Boss. Cette doc prépare l'outil pont E-8 (`mcf/docs/orchestre.md`). Elle se relit avant le code.

Repère du projet : Y en haut, nord = −Z, mètres. Les chiffres d'ouvrage d'art ci-dessous sont des **ordres de
grandeur de génie civil réel**, adaptés au jeu. Ils sont des valeurs par défaut, réglables, pas une norme.

## 1. Ce qui existe aujourd'hui (main, 2ac41b3ca)

- **Pont provisoire sur la mer** : `mcf_carte::relief::poser_ponts` (PR #89). Dans le profil en long d'un tronçon,
  chaque passage sur l'eau (relief à moins de `SEUIL_EAU_M` = 0,5 m au-dessus de la mer) devient un plat à
  `eau + DEGAGEMENT_PONT_M` (4 m), avec une rampe depuis chaque rive à 90 % de la pente max de la classe.
  `ProfilLong::ponts` garde les intervalles `[rive, rive]`. Le terrassement et les talus sont coupés sous ces
  intervalles (pas de digue). Un carrefour dans l'eau est posé à la hauteur du tablier.
- **Limites** du pont provisoire :
  - pas de tablier, de piles, de culées, de garde-corps : seule la chaussée est en l'air ;
  - mer seulement : une **rivière** ou un **vallon** sous la route ne donne pas de pont ;
  - gabarit fixe de 4 m : un navire à mât ne passe pas ;
  - **sol physique sans pont** : `Monde::hauteur` (sol des véhicules, `mcf_monde::vehicule::SolMonde`) et la
    promenade lisent le **terrain** seulement (une hauteur par point x, z). Sur le pont provisoire, ce sol est le
    fond de la mer. Conséquence attendue : une voiture tombe à l'eau. Pas vérifié à l'écran ;
  - aucun croisement dénivelé de deux routes : deux tronçons qui se croisent font un carrefour.
- Sur la carte du jeu (mesure du 06/12) : 1 pont provisoire de 28 m sur 102 tronçons.

Conclusion : l'outil pont doit apporter **trois choses absentes**, pas seulement un modèle 3D :
la structure (tablier, piles, culées), le **sol à plusieurs niveaux** (dessus et dessous du pont), et le
**croisement dénivelé** dans le réseau.

## 2. Types de pont et domaine d'emploi

La **portée** est la distance entre deux appuis (pile ou culée). La portée principale décide du type.

| Type | Portée principale | Terrain favorable | Hauteur de tablier | Remarques pour le jeu |
|---|---|---|---|---|
| **Dalle / poutres** (béton précontraint, poutres préfabriquées) | 10 – 45 m | tout : passage supérieur, petite rivière, viaduc bas | L/20 (poutres), L/30 (dalle) | le plus courant ; module répétable, le moins cher en triangles |
| **Caisson** (béton, construit en encorbellement) | 45 – 250 m | vallée profonde, rivière large, viaduc haut, mer peu profonde | L/18 sur pile, L/40 à mi-portée (hauteur variable) | piles hautes possibles (jusqu'à ≈ 150 m) |
| **Arc** (béton ou acier, tablier dessus ou dessous) | 50 – 300 m | gorge en V à flancs rocheux (appuis pour la poussée) | arc de flèche L/5 à L/8 | rare, pour un lieu marquant ; refusé si les flancs manquent |
| **Haubané** | 150 – 1 000 m | grande rivière, estuaire, détroit | 2 – 3 m (tablier mince) | 1 ou 2 pylônes de hauteur ≈ L/4,5 au-dessus du tablier |
| **Suspendu** | 500 – 2 000 m | détroit large et profond | 3 – 4 m (caisson profilé) | 2 pylônes ≈ L/10 au-dessus du tablier, flèche des câbles ≈ L/10, 2 massifs d'ancrage à terre |

Domaine par situation :

| Situation | Type par défaut | Choix |
|---|---|---|
| **Passage supérieur** sur une route | dalle / poutres, 1 à 3 travées de 15 – 35 m | une travée si la route dessous fait moins de 25 m d'emprise, sinon pile au terre-plein central |
| **Passage supérieur** sur une voie ferrée | dalle / poutres, 1 travée | voie ferrée absente du moteur : prévu dans le format, pas dans la v1 |
| **Pont sur une rivière** | poutres si largeur < 40 m ; caisson si 40 – 200 m ; haubané au-delà | pas de pile dans le lit si le lit fait moins de 40 m |
| **Viaduc sur un vallon** | poutres si piles < 30 m ; caisson si piles 30 – 150 m ; arc si gorge en V étroite | travées de 40 – 80 m, piles sur les pentes |
| **Pont sur la mer** (chenal, détroit) | viaduc d'accès en caisson + travée principale haubanée ou suspendue au-dessus du chenal de navigation | le chenal décide de la portée principale (§ 3.1) |
| **Passerelle piétonne** (classe `sentier`) | poutre acier légère, 10 – 60 m | tablier 3 m, gabarit piéton seulement |

## 3. Règles géométriques

### 3.1 Gabarit sous le tablier (tirant d'air)

Le **gabarit** est la hauteur libre entre le dessous du tablier et ce qui passe dessous, sur une largeur donnée.

| Dessous | Hauteur libre par défaut | Largeur libre |
|---|---|---|
| Route, rue | 5,0 m (réel : 4,75 m en France) | emprise de la route + 1 m de chaque côté |
| Voie ferrée électrifiée (plus tard) | 6,5 m | 4 m par voie + 2 m |
| Chemin, sentier | 3,0 m | emprise + 0,5 m |
| Rivière non navigable | 2 m au-dessus de l'eau | lit entier (pas de pile dans un lit < 40 m) |
| Rivière navigable, petite navigation | 7 m | chenal donné à la main ou lit entier |
| **Mer, chenal de navigation** | **valeur de la carte** ; défaut 45 m | chenal donné à la main ; défaut 200 m |

Pour la mer, le défaut de 45 m couvre un voilier de croisière, un ferry et un caboteur. Les grands ponts réels
donnent 50 – 65 m. Le tirant d'air réel se règle par pont. Les navires du moteur (`mcf_navire`) ne déclarent pas
de hauteur aujourd'hui : elle se lira dans la boîte englobante du modèle (à ajouter, étape 9). Le contrôle passe
alors le plus haut navire du catalogue sous chaque pont marin.

### 3.2 Profil en long

- **Pente en long max** du tablier : `min(pente_max de la classe, PENTE_MAX_PONT)`. `PENTE_MAX_PONT` = 6 %
  (5 % pour `autoroute` et `voie_rapide`). Un tablier plus raide se refuse ou s'allonge (rampe plus longue).
- **Raccord vertical** (sommet ou creux) : parabole de rayon ≥ 1 500 m (route, rue), ≥ 4 000 m (autoroute,
  voie rapide), ≥ 400 m (ruelle, chemin). Un sommet anguleux se ressent au volant et lance la voiture en l'air.
- Le profil du pont **remplace** le profil du terrain sur l'intervalle du pont : il ne suit plus le relief.
  Il part de l'altitude de la culée amont et arrive à celle de la culée aval, en passant au-dessus du point
  haut imposé par le gabarit (§ 3.1) le plus contraignant.

### 3.3 Tracé en plan et dévers

- **Rayon en plan** : au moins le rayon min de la classe. Poutres préfabriquées : tablier droit par travée
  (polygone qui suit la courbe), donc rayon ≥ 300 m. Caisson : courbe continue, rayon ≥ 150 m.
  Haubané, suspendu, arc : **droits en plan** (v1 : refus en courbe).
- **Dévers** : profil en toit à 2,5 % en alignement, jusqu'à 7 % en courbe, comme la route d'accès. Le tablier
  tourne autour de son axe : les piles restent verticales, seul le chevêtre (tête de pile) suit la pente.

### 3.4 Raccord aux routes : culées, remblai, talus

- **Culée** : mur de front + murs en retour + dalle de transition de 5 m (pas de marche entre la route et le
  tablier). Elle se pose sur le terrain, à la rive ou en haut du talus.
- **Remblai d'accès** : la route d'accès monte en remblai jusqu'à la culée. Talus au 1/3 (`TALUS`, déjà utilisé
  par le terrassement des routes). Hauteur max du remblai : `REMBLAI_MAX_M` = 10 m. Au-delà, le pont **s'allonge**
  d'une travée de rive au lieu d'un remblai plus haut (moins de terre, plus réaliste). C'est la suite logique de
  `TALUS_MAX_M` (`relief.rs:827`, « un ouvrage d'art sera alors le bon outil »).
- **Détection d'un pont nécessaire** sur un tronçon : portion où le profil voulu passe à plus de `REMBLAI_MAX_M`
  au-dessus du terrain, ou au-dessus d'eau, ou au-dessus d'une autre route (croisement dénivelé). L'éditeur
  signale ces portions, comme il signale déjà `trop_raide`.

### 3.5 Piles

| Type | Espacement des piles | Forme de pile |
|---|---|---|
| Dalle / poutres | 15 – 45 m | 1 fût par file de poutres ou pile-marteau ; 2 fûts si tablier > 14 m |
| Caisson | 45 – 250 m, travées de rive à 0,6 – 0,7 × la travée voisine | fût unique creux, ou 2 voiles minces si pile > 60 m |
| Arc | pas de pile sous l'arc, piles d'appui du tablier tous les 15 – 30 m sur l'arc | poteaux |
| Haubané | pylônes à la portée principale ; travées de rive 0,4 × la portée principale, piles d'ancrage dans les travées de rive | pylône en A, en H ou en Y inversé |
| Suspendu | pylônes à la portée principale, travées de rive 0,25 – 0,4 × la portée | pylône en portique (H) |

Règles de pose :

- **Pile dans l'eau** : permise si la profondeur d'eau est < 40 m (`PROFONDEUR_PILE_MAX_M`). Semelle avec
  avant-bec (forme d'étrave) dans le sens du courant. **Aucune pile dans le chenal de navigation**, ni à moins
  de 10 m de son bord. Plus profond que 40 m : la portée s'allonge jusqu'au fond permis, ou le type change.
- **Pile sur une pente** : la pile part du terrain réel sous son axe, fondation 2 m sous le terrain (pas de pied
  visible en l'air). Si la pente sous la semelle dépasse 100 % (45°), la pile se déplace le long de l'axe, au
  plus de 25 % de la travée, vers un point moins raide.
- **Pile sur un obstacle** : jamais dans l'emprise d'une route, dans le lit d'une rivière < 40 m, ni dans un
  bâtiment. La pile se déplace dans la marge de 25 %. Sinon, la travée s'allonge. Sinon, le pont se refuse avec
  un message clair (pas de géométrie fausse).
- Hauteur de pile max : 150 m (caisson), 30 m (poutres). Au-delà : changer de type.

## 4. Données d'entrée et choix automatique du type

### 4.1 Ce que le moteur lit dans la carte

- **Relief** : terrain final (après rivières et grottes) et relief source, sous l'axe et sous chaque pile.
- **Eau** : niveau de la mer (manifeste), lit et niveau d'eau des rivières (`paysage::ProfilRiviere`).
- **Réseau routier** : axe, classe et emprise du tronçon porteur ; tronçons croisés dessous (gabarit route).
- **Bâti et décor** sous l'emprise : obstacle pour les piles, avertissement pour le tablier.
- **Navires** du catalogue : hauteur de mât max, pour le contrôle du gabarit marin.

### 4.2 Choix automatique

L'outil calcule la **portée libre minimale** demandée par le site :

1. largeur du chenal de navigation + 2 × 10 m (mer, rivière navigable) ;
2. largeur du lit si le lit est < 40 m (aucune pile dedans) ;
3. portions où l'eau est plus profonde que `PROFONDEUR_PILE_MAX_M` ;
4. emprise de la route ou de la voie croisée + marges (§ 3.1).

Puis la **hauteur des piles** (profil du tablier moins le terrain sous les piles). La règle de décision :

| Portée libre minimale | Piles hautes (> 30 m) ? | Type choisi |
|---|---|---|
| ≤ 45 m | non | dalle / poutres |
| ≤ 45 m | oui | caisson (travées 45 – 80 m) |
| 45 – 250 m | — | caisson ; arc si gorge en V et flancs à moins de 1,5 × la portée |
| 250 – 1 000 m | — | haubané (travée principale) + viaduc d'accès en caisson ou poutres |
| 1 000 – 2 000 m | — | suspendu + viaduc d'accès |
| > 2 000 m | — | refus (borne, § 8) |

Un pont long se compose de **plusieurs parties** : viaduc d'accès (travées répétées) + travée principale. Chaque
partie a son type. Le choix automatique est déterministe : mêmes données = même pont, sur le client et le serveur.

### 4.3 Forçage à la main

Dans l'éditeur, chaque pont a un champ **type** : `auto` (défaut) ou un type explicite, par partie. Les champs
forçables : type, nombre et position des piles, tirant d'air, chenal (centre, largeur), forme des pylônes,
garde-corps. Un choix forcé **hors domaine** (§ 2) donne un avertissement, pas un refus : Aroun peut vouloir un
arc court pour le décor. Un choix forcé **hors bornes** (§ 8) se refuse toujours.

## 5. Rendu mid poly

### 5.1 Modules

Le pont se fabrique à partir de modules **paramétrés et partagés**, pas d'un maillage unique par pont :

| Module | Fabrication | Partage |
|---|---|---|
| **Tablier** | extrusion d'une **section 2D par type** (dalle, poutres en I, caisson, caisson profilé) le long de l'axe 3D, découpée en morceaux de 64 m | un maillage par morceau, matériau partagé |
| **Pile** | fût + chevêtre + semelle ; le fût s'étire en Y (échelle), UV en coordonnées monde pour ne pas étirer la texture | **même maillage pour toutes les piles d'un type** : instancing Bevy |
| **Culée** | module du catalogue (mur de front + murs en retour), 3 largeurs | instancing |
| **Garde-corps** | module de 2,5 m répété (béton, métal, barrière autoroute) | instancing |
| **Corniche, bordure, trottoir** | partie de la section du tablier | dans le tablier |
| **Pylône** | modèle paramétré par forme (A, H, Y inversé), hauteur | un maillage par pont |
| **Câbles** | haubans et suspentes : cylindre fin instancié ; câble porteur : extrusion le long de la chaînette | instancing |
| **Éclairage** | lampadaires du mobilier urbain existant, tous les 30 m | instancing, sans ombre |

### 5.2 Budgets (référence : `rendu-lod-objets.md`)

| Partie | LOD0 (triangles) | LOD1 / LOD2 / fin |
|---|---|---|
| Tablier, par morceau de 64 m | 1 500 – 4 000 | 150 / 400 m / 2 000 m (dessin simplifié : la silhouette se voit de loin) |
| Pile | 500 – 2 000 | 100 / 300 / 1 500 m |
| Culée | 1 000 – 3 000 | 80 / 200 / 800 m |
| Garde-corps, par module | 100 – 400 | 30 / 80 / 200 m (LOD2 = bande pleine) |
| Pylône | 5 000 – 15 000 | 300 / 800 m / toujours visible (repère du paysage) |
| Câbles | 6 côtés LOD0, 3 côtés LOD1 | 150 / 400 / 1 500 m ; au-delà, seuls les pylônes restent |

Ordre de grandeur du pont de 2 km : ≈ 32 morceaux de tablier, ≈ 30 piles, 2 pylônes, ≈ 200 haubans. À LOD0
complet ≈ 250 000 triangles, mais le joueur voit au plus 300 m en LOD0 : **≈ 40 000 triangles affichés**,
le budget de quelques bâtiments. **Estimation, pas une mesure** : le banc de l'étape 7 (§ 10) la vérifie.

Pas d'alpha (ni garde-corps grillagé en transparence) : coût de tri et de surdessin. Pas de meshlets.

### 5.3 Matériaux

Poly Haven (bibliothèque locale, `I:/game_dev/assets/MCF-Rp/materials/polyhaven/`), copiés **seulement** s'ils
sont utilisés : béton brut (piles, culées, caisson), béton lisse (corniches), acier peint (garde-corps, pylônes
métalliques, câbles), enrobé de la route (le même que la chaussée). 1 à 2 matériaux par module. Salissure et
usure par masque de hauteur (coulures sous la corniche), réutiliser les états de surface existants.

## 6. Collision, conduite, navires, piétons

### 6.1 Sol à plusieurs niveaux (le vrai chantier)

Aujourd'hui, `Monde::hauteur(p)` rend **une** hauteur : celle du terrain. Un pont demande deux niveaux au même
point (x, z) : le tablier dessus, le terrain ou l'eau dessous. Proposition :

- les **surfaces d'ouvrage** (dessus du tablier, dalles de transition) vont dans un index spatial par cellule
  (la grille de `mcf_carte::grille`) ;
- `Sol::lancer` (véhicules) et la hauteur de la promenade cherchent le **premier contact sous le point de
  départ** : tablier si le point est au-dessus, terrain sinon. Un véhicule sous le pont ne voit pas le tablier
  comme un sol ;
- le dessous du tablier, les piles et les pylônes sont des **obstacles** (boîtes orientées ou capsules) pour les
  véhicules, les navires, les piétons et la caméra ;
- les garde-corps arrêtent un véhicule : collision par boîte, à hauteur de 1 m (voiture) et 1,3 m (camion, barrière
  haute sur autoroute). Une voiture ne tombe pas du pont en roulant normalement.

Ce point touche `mcf_monde`, `mcf_vehicule` (trait `Sol`) et la promenade. Il se fait **avant** le rendu
détaillé : un beau pont où la voiture tombe est un défaut visible.

### 6.2 Conduite

- Dalle de transition : aucune marche > 1 cm entre la route et le tablier (test automatique).
- Joint de dilatation tous les 500 m sur un long pont : petit choc sonore et vibration (option, étape tardive).
- Vent latéral sur un pont haut (> 40 m) : force latérale sur les camions et les motos (plus tard, `mcf_meteo`).
- Adhérence : celle de l'enrobé de la route ; le tablier gèle avant la route (plus tard, météo).
- Camions : rayon et pente du tablier compatibles avec un semi-remorque (§ 3.2, § 3.3).

### 6.3 Navires

- Piles et semelles = obstacles pour la physique des navires (`mcf_navire`).
- Le pilote auto des navires évite les piles et passe dans le chenal.
- Le tirant d'air se contrôle à la validation (§ 3.1) : un navire du catalogue trop haut donne un avertissement
  dans l'éditeur. En jeu, un mât qui touche le tablier = choc (pas de passage à travers).

### 6.4 Piétons

- Trottoir de 1,5 m minimum sur les ponts urbains (classes `rue`, `avenue`, `ruelle`) : il vient du profil en
  travers de la classe. Pas de trottoir sur autoroute et voie rapide : refus de la promenade sur ces tabliers
  (même règle que sur la route).
- Garde-corps piéton : 1,1 m. Le personnage ne peut pas le franchir en marchant (escalade : décision de Game).
- Escalier ou rampe de la rive vers le quai sous le pont : option, catalogue.

## 7. Format dans `mcf_carte`

### 7.1 Fichier

Nouveau fichier **optionnel** `ponts.json` dans le dossier de la carte, comme `paysage.json`. Absent = aucun
pont : les cartes actuelles restent lisibles, sans changement de version du manifeste.

On stocke **les intentions**, pas la géométrie. La géométrie (tablier, piles, câbles) se **calcule** dans le
moteur à partir des données bornées. Avantages : fichier petit, aucun maillage injecté par la carte, même résultat
sur le client et le serveur.

```json
{
  "ponts": {
    "12": {
      "nom": "Pont du détroit",
      "troncon": 4815,
      "debut_m": 120.0,
      "fin_m": 2210.0,
      "parties": [
        { "debut_m": 120.0, "fin_m": 760.0, "type": "auto" },
        { "debut_m": 760.0, "fin_m": 1560.0, "type": "haubane",
          "pylones": "y_inverse", "piles_m": null },
        { "debut_m": 1560.0, "fin_m": 2210.0, "type": "auto" }
      ],
      "tirant_air_m": 45.0,
      "chenal": { "centre_m": 1160.0, "largeur_m": 200.0 },
      "garde_corps": "beton",
      "eclairage": true
    }
  }
}
```

- `troncon`, `debut_m`, `fin_m` : abscisses le long du tronçon porteur. Le pont suit le tronçon : si Aroun
  déplace la route, le pont suit. Si le tronçon disparaît ou devient trop court, le pont est **signalé
  orphelin** (gardé dans le fichier, pas affiché), jamais supprimé en silence.
- `type` : `auto`, `poutres`, `dalle`, `caisson`, `arc`, `haubane`, `suspendu`, `passerelle`.
- `piles_m` : `null` = automatique, ou liste d'abscisses forcées.
- Croisement dénivelé : un champ `croise` (liste de tronçons qui passent dessous) se calcule, il ne se stocke
  pas. Le réseau ne crée **pas** de carrefour entre un tronçon et un tronçon qui porte un pont au point de
  croisement. Ce changement touche `reseau.rs` (étape 5, § 10).

### 7.2 Validation stricte (la carte reste non fiable)

Même méthode que les autres fichiers de `mcf_carte` :

- lecture bornée en octets (`lire_json` avec une taille max), `deny_unknown_fields` (test du champ piège, comme
  `profil.rs:339`) ;
- chaque nombre fini (NaN et infini refusés), dans sa plage (§ 8) ;
- `debut_m < fin_m`, dans la longueur du tronçon ; parties contiguës, sans trou ni recouvrement ;
- deux ponts sur le même tronçon ne se recouvrent pas ;
- `troncon` existe dans `reseau.json` (sinon : orphelin, pas une erreur de lecture) ;
- `nom` : `texte_valide` (longueur max, aucun caractère de contrôle) ;
- piles forcées : triées, dans la partie, espacement ≥ portée min du type ;
- aucune donnée n'est exécutée ni interprétée comme un chemin de fichier.

## 8. Menaces et bornes

Le fichier de carte est non fiable (`ROADMAP.md`, « Menaces »). Une carte malveillante ou cassée ne doit ni
planter, ni geler, ni saturer la mémoire du client ou du serveur.

| Menace | Mesure |
|---|---|
| Pont de 50 km | `LONGUEUR_MAX_PONT_M` = 5 000 m (le pont de 2 km tient avec marge) ; refus à la lecture |
| 10 000 piles sur un pont | portée min par type (10 m) → au plus 500 piles par pont (`MAX_PILES_PONT`) ; refus au-delà |
| 10 000 piles sur la carte (beaucoup de petits ponts) | `MAX_PONTS` = 2 000 ponts ; `MAX_PILES_CARTE` = 10 000 piles calculées ; la génération s'arrête et signale au-delà |
| Fichier énorme | `ponts.json` ≤ 1 Mo (lecture bornée, comme `catalogue.rs`) |
| Piles de 5 km de haut | hauteur de pile ≤ 150 m, pylône ≤ 300 m, tablier ≤ 200 m au-dessus du terrain |
| Milliers de haubans | haubans espacés de ≥ 8 m : ≤ 4 × (portée / 8) par travée, borne `MAX_CABLES_PONT` = 2 000 |
| Nombres faux (NaN, infini, négatifs) | refus à la validation (§ 7.2) |
| Explosion de triangles | avant de générer, le moteur **estime** les triangles à partir des bornes ; refus si l'estimation passe le budget du pont (500 000 au LOD0) |
| Temps de génération (gel de l'éditeur, du serveur au chargement) | génération en O(longueur + piles), bornes ci-dessus ; test de fuzz avec temps max (§ 11) |
| Pont qui coupe le chenal ou bloque la mer | aucune pile dans le chenal : vérifié à la validation, pas seulement à la génération |
| Désaccord client / serveur (pont présent chez l'un, absent chez l'autre) | géométrie déterministe, calculée par le même code depuis les mêmes données ; le serveur décide des collisions. Aucun contrôle de version de carte entre client et serveur n'existe aujourd'hui : à prévoir (hors E-8, signalé à Boss) |
| Recouvrement de deux ponts, pont dans un bâtiment | refus (recouvrement), avertissement (bâtiment), jamais de panique |

Toutes les bornes sont des constantes publiques de `mcf_carte::ponts`, avec un test qui les franchit d'une unité.

## 9. Ce qui est hors v1

- Voie ferrée (pas de rail dans le moteur) : le gabarit est prévu, pas l'objet.
- Pont mobile (levant, basculant, tournant) : plus tard, objet dynamique synchronisé par le réseau.
- Tunnel : outil séparé (les grottes de `paysage.rs` ne sont pas des tunnels routiers).
- Échangeur complet (bretelles en boucle) : se compose de tronçons + ponts de la v1, pas d'outil dédié.
- Destruction du pont : non.

## 10. Découpage d'E-8 en étapes

Chaque étape : une branche, des tests en profil dev ciblés (`cargo test -p mcf_carte --lib -j 6`), un commit,
une PR. Pas d'étape suivante sans la preuve de la précédente.

| Étape | Contenu | Critère de fin (preuve) |
|---|---|---|
| **1. Format** | `mcf_carte::ponts` : types, lecture et écriture de `ponts.json`, validation, bornes ; aucune géométrie | tests : aller-retour, champ piège, chaque borne franchie d'une unité, NaN ; `ponts.json` ajouté à la cible de fuzz `carte_dossier` (`mcf/fuzz`) |
| **2. Profil du tablier** | profil en long du pont (culées, gabarit, raccords verticaux, pente max) ; remplace `poser_ponts` quand un pont existe ; détection des portions à ponter (§ 3.4) | tests : gabarit respecté sur tout le chenal, pente ≤ max, raccord vertical ≥ rayon min, aucune marche à la culée |
| **3. Piles et type auto** | choix du type (§ 4.2), pose des piles (eau, pente, obstacles, chenal) | tests : aucune pile dans le chenal ni dans un lit < 40 m, piles sur le terrain, même pont deux fois de suite (déterminisme) |
| **4. Sol à plusieurs niveaux** | index des surfaces d'ouvrage ; `Sol::lancer` et la promenade : premier contact sous le point ; obstacles piles et garde-corps | tests : voiture sur le tablier ne tombe pas, voiture sous le pont roule sur le terrain, garde-corps arrête une voiture à 90 km/h |
| **5. Croisement dénivelé** | pas de carrefour entre un tronçon et un pont qui le croise ; gabarit route contrôlé | test : passage supérieur sur une avenue, deux réseaux séparés, gabarit ≥ 5 m |
| **6. Rendu mid poly** | modules (§ 5.1), LOD, matériaux ; dalle / poutres et caisson d'abord | capture de l'éditeur (pont sur une rivière, viaduc sur un vallon) ; triangles mesurés par morceau |
| **7. Haubané et suspendu** | pylônes, câbles, massifs d'ancrage | capture ; banc : FPS et triangles affichés sur le pont de 2 km, valeurs brutes |
| **8. Outil de l'éditeur** | tracer un pont sur un tronçon, champs forçables, avertissements, annuler / refaire | essai à l'écran (skill `mcf-essai-ecran`) : poser, forcer un type, annuler |
| **9. Navires et piétons** | piles = obstacles pour `mcf_navire`, chenal pour le pilote auto, trottoir et garde-corps piéton | test : navire auto passe sous le pont sans toucher ; mât trop haut = avertissement |
| **10. Cas critère** | le **pont de 2 km du détroit de l'île nord-est** sur la carte du jeu (G-7, avec Game et Aroun, skill `mcf-carte`) | voiture et camion traversent sans tomber ni à-coup ; navire passe sous la travée principale ; capture + mesure de FPS brute |

Ordre proposé : 1 → 2 → 3 → 4 → 5, puis 6 → 7 → 8 → 9 → 10. Le sol (4) passe avant le rendu (6) : c'est le
risque principal et il ne se voit pas sur une capture.

Cas critère, données de départ (à confirmer sur le plan G-7 du jeu, `docs/20_ILE_NORD_EST_PLAN.md`) :
longueur ≈ 2 000 m, mer au niveau du manifeste, chenal de 200 m au milieu (proposé), tirant d'air 45 m (proposé).
Avec ces valeurs, le choix auto donne : viaduc d'accès en caisson (travées ≈ 80 m) + travée principale haubanée
de 400 – 500 m (portée libre 220 m, piles hors du chenal et dans moins de 40 m d'eau, à vérifier sur le relief).

## 11. Plan de tests (résumé)

- **Unitaires** (`mcf_carte`) : validation, bornes, profil, piles, déterminisme.
- **Fuzz** : `ponts.json` dans la cible `carte_dossier` de `mcf/fuzz` (déjà en place pour les autres lecteurs) ;
  cible de la génération (données valides au hasard → temps max et triangles max respectés, pas de panique).
- **Physique** (`mcf_monde`, `mcf_vehicule`) : contacts sur et sous le tablier, garde-corps.
- **Bancs** : pont de 2 km, FPS et triangles affichés, valeurs brutes même mauvaises (`bancs-essai.md`).
- **À l'écran** : captures par le pont distant de l'éditeur, sans prendre la souris d'Aroun.

## 12. Questions ouvertes (pour Boss et Aroun)

1. Tirant d'air et chenal du détroit : 45 m et 200 m conviennent-ils ? (défauts proposés ici)
2. Style visuel par défaut : béton moderne partout, ou style local (pierre pour les petits ponts de village) ?
3. Voie ferrée : prévue dans le jeu ? Si oui, elle entre dans le réseau avant les passages supérieurs ferroviaires.
4. Ponts mobiles : utiles pour le RP (port) ? Hors v1 dans cette doc.
