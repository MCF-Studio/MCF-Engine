# Fondations des bâtiments

État : **spec validée par Boss le 2026-12-12** (consigne C-2026-12-12-E4, point 5). Code : étapes F1 à F6 ci-dessous.

## But

Poser un bâtiment sur un terrain en pente sans aplanir le relief au centimètre. Le moteur génère :

1. une **jupe** : un socle en béton qui descend de la dalle du rez-de-chaussée jusqu'au terrain ;
2. un **escalier en béton** devant chaque porte dont le seuil est au-dessus du terrain ;
3. une **rampe en béton** devant chaque porte de garage ;
4. en option, un **bloc à bords inclinés** (talus) à la place de la jupe verticale.

## Constat actuel (code de `main`, 2026-12-12)

- Sol du bâtiment = terrain sous le centre de l'empreinte + `decalage_y_m` (`mcf_monde::rendu::bati`, l. 151).
- Bloc sans modèle : murs prolongés jusqu'au point le plus bas de l'empreinte − 0,3 m. Pas de vide visible.
- Bâtiment modélisé (`.glb`) : rien sous la dalle. Sur une pente, le côté aval flotte (vide visible), et le terrain
  du côté amont entre dans le rez-de-chaussée. La seule parade est d'aplanir au pinceau.

## Données (fichier de carte)

Champ nouveau dans `mcf_carte::Batiment`, absent = comportement actuel (cartes existantes inchangées) :

```rust
#[serde(default, skip_serializing_if = "Option::is_none")]
pub fondation: Option<Fondation>,

pub struct Fondation {
    pub genre: GenreFondation,      // Jupe | Talus { pente_deg }
    pub escaliers: bool,            // escaliers automatiques aux portes (défaut : oui)
    pub rampes: bool,               // rampes automatiques aux portes de garage (défaut : oui)
}
```

- **Bâtiments déjà posés : aucune fondation** (décision de Boss, 2026-12-12). Rien ne change sur la carte d'Aroun
  sans un geste de sa part.
- **Tout nouveau bâtiment posé** (modélisé ou bloc, collé ou dupliqué compris) reçoit
  `Fondation { Jupe, escaliers: true, rampes: true }`.
- Action **« Ajouter une fondation »** sur la sélection : plusieurs bâtiments à la fois, une seule étape
  d'historique (Ctrl+Z annule tout). Action inverse « Retirer la fondation ».
- La géométrie est **dérivée** (recalculée à partir du terrain), jamais stockée dans le fichier.

### Contrat partagé (éditeur, jeu, serveur dédié), dès F2

- Fichier : `batiments/c_<x>_<z>.json`, format `mcfbatiments`, version **3** (la version 2 se lit toujours, sans
  fondation). Champ facultatif `fondation` d'un bâtiment :
  `{"genre": "jupe"}` ou `{"genre": "talus", "pente_deg": 45}`, plus `"escaliers": bool` et `"rampes": bool`
  (absents = `true`).
- **Champ absent = aucune fondation**, comportement actuel.
- La géométrie vient de `mcf_monde::fondations` (une seule source) : l'éditeur, le jeu et le serveur dédié la
  calculent pareil, au bit près.
- Le contrat est écrit aussi dans la doc du format (doc du module `mcf_carte::batiments`) à l'étape F1.
- Tant que le jeu ne lit pas `fondation` : **« Publier sur le jeu » refuse une carte qui en contient**, avec un
  message clair (« la carte contient N bâtiments avec fondation : le jeu ne les lit pas encore, publication
  refusée »). Sinon le jeu montre un défaut visible (bâtiment qui flotte). Boss prévient Game quand F2 est
  fusionnée.

## Géométrie (pure, dans `mcf_monde::fondations`, testée)

Repère : Y vers le haut, mètres. `y0` = sol du bâtiment (calcul actuel, décalage compris).

### Jupe

- Le long de l'empreinte (rectangle de la fiche tourné du cap, ou polygone du bloc), échantillonnée tous les
  1 m au plus (pas du relief) : mur vertical de `y0` jusqu'à `terrain(p) − 0,3 m`.
- Débord de 5 cm hors de l'empreinte : il couvre le raccord avec les murs du modèle (pas de fente visible).
- Côté amont (terrain au-dessus de `y0`) : **déblai dérivé** sous l'empreinte, plate-forme à `y0 − 0,05 m` et talus
  du côté amont seulement. Le même mécanisme que le terrassement des routes (`relief.rs`) : le relief source ne
  change pas, seul le terrain final change. Sans ce déblai, le terrain reste dans le rez-de-chaussée.
- Hauteur de jupe bornée à 12 m. Au-delà : jupe coupée à 12 m et avertissement dans l'éditeur (« bâtiment trop haut
  sur ce relief »).

### Escalier aux portes

- Portes lues dans le `.glb` (`mcf_monde::glb::PorteGlb`) : mouvement `Rotation` ou `Translation`, porte au rez-de-chaussée
  (bas de la boîte à moins de 1,5 m au-dessus de la dalle).
- Seuil `s` = bas de la boîte de la porte. Hauteur à franchir `d = s − terrain(devant la porte)`.
- `d ≤ 0,15 m` : rien. `d > 0,15 m` : escalier droit perpendiculaire à la façade, vers l'extérieur.
  - Marches de 17 cm au plus, giron de 28 cm, palier de 1,2 m devant la porte.
  - Largeur = largeur de la porte + 0,4 m.
  - Au plus 15 marches (2,5 m). Au-delà : escalier coupé et avertissement.
- Le pied de l'escalier suit le terrain : la dernière marche descend jusqu'à `terrain − 0,3 m`.

### Rampe aux portes de garage

- Porte de garage = mouvement `Enroulement` (volet roulant), ou nom de nœud qui contient `garage`.
- Rampe droite perpendiculaire à la façade, pente de 12 % au plus (15 % si la place manque), largeur = porte + 0,5 m.
- Terrain plus haut que le seuil (amont) : rampe descendante, creusée dans le déblai dérivé.

### Talus (option)

- À la place de la jupe verticale : tronc de pyramide sous l'empreinte, bords inclinés de `pente_deg`
  (bornée à [30 ; 60]°). Débord au sol = hauteur / tan(pente).
- Pour les petites hauteurs (≤ 2 m) et les bâtiments isolés (pas dans une rue mitoyenne).

## Rendu, collisions, budgets

- Rendu : un seul maillage par bâtiment (jupe + escaliers + rampes), un seul matériau béton (Poly Haven, texture
  déjà dans la bibliothèque si possible). Un appel de dessin par bâtiment, regroupé par chunk au point 7.
- Ordre de grandeur : rectangle de 20 × 12 m = 64 m de périmètre → 128 triangles de jupe ; escalier de 10 marches
  ≈ 120 triangles ; rampe ≈ 12 triangles. Moins de 500 triangles par bâtiment.
- Collisions : jupe, marches et rampes dans `mcf_monde::collisions` (même code pour l'éditeur, le jeu et le serveur
  dédié, sinus et cosinus de `libm`). Marches de 17 cm : sous la marche de 35 cm de `rtl_noyau::marche`.
- Le jeu lit la même donnée par `mcf_monde` : contrat à confirmer avec Game (champ nouveau dans `.mcf`).

## Menaces (fichier de carte non fiable)

| Menace | Mesure |
|---|---|
| Valeur hors bornes (pente, genre inconnu) | Désérialisation stricte (`deny_unknown_fields`, enum fermée), `pente_deg` dans [30 ; 60], refus sinon |
| Géométrie énorme (mémoire, temps) | Jupe ≤ 12 m, ≤ 15 marches, ≤ 8 portes traitées par bâtiment, échantillons de jupe ≤ 4 096 par bâtiment |
| Nombres non finis | Contrôle `is_finite` sur toutes les entrées de la géométrie, bâtiment ignoré sinon |
| Code venant du fichier | Aucun : uniquement des données |

## Étapes (une PR par étape, tests à chaque étape)

1. **F1** : donnée `Fondation`, validation, lecture et écriture (format v3), doc du format, refus de « Publier sur
   le jeu », tests de bornes.
2. **F2** : jupe (géométrie, rendu, collisions) et déblai dérivé côté amont.
3. **F3** : escaliers aux portes.
4. **F4** : rampes aux portes de garage (fait, #225). **F4 b** : rampes côté amont creusées dans le terrain final
   (après F5, décision de Boss du 13/12 ; détail : section « F4 b » plus bas).
5. **F5** : talus (option) (fait, voir section « F5 »).
6. **F6** : éditeur : jupe par défaut sur tout nouveau bâtiment, « Ajouter / Retirer une fondation » sur la
   sélection (une étape d'historique), inspecteur, avertissements.

## Critère de fin

Un bâtiment modélisé (banque centrale ou maison du catalogue) posé sur une pente de 15 % sans aplanir :

- aucun vide visible sous la dalle, aucun terrain dans le rez-de-chaussée (captures 3D de 4 côtés) ;
- chaque porte atteinte à pied dans la promenade, garage atteint en voiture (essai à l'écran) ;
- tests unitaires de la géométrie (hauteurs, nombre de marches, pente de rampe, bornes).

## Décisions de Boss (2026-12-12)

1. Bâtiments déjà posés : aucune fondation. Nouveaux bâtiments : jupe par défaut. Action sur la sélection.
2. Contrat partagé dès F2 ; « Publier sur le jeu » refuse les fondations tant que le jeu ne les lit pas.

## Découpage de F2 (Engine, 2026-12-12)

- **F2 a** (fait) : `mcf_monde::fondations` : `sol_batiment` (même règle que le rendu et les collisions) et `jupe`
  (géométrie pure, 8 tests : pente de 15 %, coupe à 12 m, sens des triangles, entrées piégées, plafond).
- **F2 b** (fait, sans cargo local : preuve par la CI) : `mcf_carte::fondations` (règle du sol `sol_batiment`,
  `Assise`, `creuser_deblais`), réexporté par `mcf_monde::fondations`. `Derive::assises` garde `y0` par bâtiment
  avec fondation. Choix :
  - `y0` se calcule sur le **relief source** (pas sur le terrain final) : le bâtiment ne s'enfonce pas dans son
    déblai, et le résultat ne dépend pas de l'ordre des bâtiments voisins ;
  - déblai = `h = min(h, y0 − 0,05 + d × 1)` (talus de 45°), `d` = distance hors de l'empreinte (0 dedans),
    portée 12 m. Il ne fait que creuser : il agit seulement côté amont. Au-delà de 12 m de déblai, une marche reste ;
  - ordre : relief source, rivières, déblais (le terrassement des routes ne modifie pas le terrain final) ;
  - mise à jour partielle : une retouche du bâti seul passe par `derive_deblais` (rien d'autre n'est recalculé) et
    refait les blocs de chaque assise changée (ancienne et nouvelle position) ; une retouche du relief refait aussi
    les assises qu'elle change. Test `deblais_incrementaux_identiques` : partiel = complet, au bit près ;
  - `derive_a_jour` ne contrôle pas le bâti : après une retouche, le déblai d'avant reste lisible jusqu'au prochain
    `Carte::derive`.
  Pas encore branché : le rendu, les collisions et l'éditeur calculent encore le sol sur le terrain final. Pour un
  bâtiment avec fondation, ils doivent lire `Derive::assises` (sinon il s'enfonce de 5 cm) : fait en F2 c. Aucun
  bâtiment n'a de fondation aujourd'hui (décision 1), donc aucun effet visible.
- **F2 c** : rendu (un maillage de béton par bâtiment) et collisions de la jupe.

## F6 : éditeur (Engine, 2026-12-13, décision de Boss du 13/12, 3 h)

Fait avant F3 à F5 (ordre de Boss). Module `mcf_editor::conception::fondations` :

- **Jupe par défaut** (`fondations::DEFAUT = Some(Fondation::JUPE)`) sur tout nouveau bâtiment posé : outil
  « Poser » du catalogue, glisser depuis la bibliothèque, pont distant (`poser_modele`, `poser_objet(s)`), collé et
  dupliqué (une fondation copiée, un talus par exemple, est gardée). `Carte::poser_modele` reçoit la fondation en
  paramètre. Le lotissement (bâtiments générés) et les bâtiments déjà posés ne changent pas.
- **« Ajouter une fondation » / « Retirer la fondation »** dans l'inspecteur, sur un ou plusieurs bâtiments :
  `Carte::fonder_batiments`, une seule étape d'historique (un Ctrl+Z annule tout). Bâtiments verrouillés, absents ou
  déjà dans l'état voulu : inchangés ; rien à changer : aucune étape.
- **Inspecteur** : état (« aucune », « jupe en béton », « n avec, m sans »), nombre de bâtiments verrouillés.
- **Avertissement** « bâtiment trop haut sur ce relief » quand `Jupe::coupee` (jupe > 12 m) pour un bâtiment
  modélisé avec fondation (même calcul que le rendu). Bilan gardé en mémoire de l'interface tant que la sélection,
  le bâti, le relief, le réseau et le paysage ne changent pas.
- Conséquence : une carte avec un nouveau bâtiment posé n'est plus publiable sur le jeu tant que
  `JEU_LIT_FONDATIONS = false` (refus déjà en place depuis F1). Pour publier avant : « Retirer la fondation ».

## F3 : escaliers aux portes (Engine, 2026-12-13)

`mcf_monde::fondations::escaliers` (géométrie pure, testée), dessinée avec la jupe par `rendu::bati` (jeu) et rangée
dans `collisions` (jeu, serveur dédié, promenade de l'éditeur). Seulement si `fondation.escaliers` est vrai.

- Entrée : les portes du bâtiment en coordonnées du monde (`PorteCollision`, celles de `Monde::portes`). Résultat
  indépendant de l'ordre des portes : tri par `PorteCollision::id`, puis les 8 premières portes retenues.
- Porte retenue : pas un garage (`porte_de_garage` : volet roulant ou nœud qui contient `garage`, pour F4), valeurs
  finies, bas de la boîte à moins de 1,5 m au-dessus de la dalle, centre à 1 m au plus d'une arête de l'empreinte
  (une porte intérieure n'a pas d'escalier).
- Départ sur l'arête la plus proche, au pied de la perpendiculaire du centre de la porte ; direction = normale
  extérieure de l'arête. `d` = seuil − terrain au bout du palier ; `d ≤ 0,15 m` : rien.
- Nombre de contremarches : `ceil((seuil − terrain sous le pied) / 0,17)`, accordé au terrain sous le pied en 8
  itérations au plus ; hauteur égale pour toutes, la dernière contremarche arrive au terrain. Plus de 15 : 15 marches
  de 17 cm, `maillage.coupee`.
- Un bloc plein par marche (palier compris) : dessus, devant, deux côtés (8 triangles), du dessus jusqu'à
  `terrain − 0,3 m` (point le plus bas sous le bloc). Escalier de 13 marches = 104 triangles.
- Tests : pente de 15 % (13 marches, contremarches ≤ 17 cm, pied au terrain), terrain plat (6 marches), rien sous
  15 cm ni côté amont, coupe à 15, 8 portes au plus et ordre indifférent, portes intérieure / étage / garage
  ignorées, entrées non finies, sens des faces ; collisions : jupe + escalier, `escaliers: false` = jupe seule.

F3 b (Engine, 2026-12-13) : la vue 3D de l'éditeur dessine les escaliers avec la jupe (même maillage béton), et
l'inspecteur avertit « escalier coupé » (plus de 15 marches). Les portes en coordonnées du monde viennent de
`mcf_monde::portes_posees` (même pose et mêmes identifiants que `Monde::portes`, test de l'égalité dans les
collisions) et des portes du modèle lues une fois par fiche (`mcf_monde::lire_portes_modele`, mêmes contrôles que le
monde : chemin confiné, plafonds). Cache dans `conception::modeles::Catalogue::portes` : aucun `Monde::depuis_carte`
à chaque image ; calcul seulement quand une case de bâti est refaite. Fonction partagée vue 3D / inspecteur :
`conception::fondations::escaliers`. 1re lecture d'un gros modèle : un arrêt bref, une fois par fiche (non mesuré).

## F4 : rampes aux portes de garage (Engine, 2026-12-13)

`mcf_monde::fondations::rampes` (géométrie pure, testée), dessinée avec la jupe par `rendu::bati` (jeu) et par la vue
3D de l'éditeur (`conception::fondations::rampes`, même fonction pour l'inspecteur), rangée dans `collisions`.
Seulement si `fondation.rampes` est vrai.

- Portes retenues : garages (`porte_de_garage`), mêmes règles que les escaliers (rez-de-chaussée, façade, valeurs
  finies, 8 au plus dans l'ordre des identifiants).
- Sens : terrain à 0,5 m de la façade comparé au seuil. Écart ≤ 5 cm : rien (une voiture le franchit).
- Rampe droite perpendiculaire à l'arête, largeur = porte + 0,5 m, du seuil jusqu'au terrain : 12 % ; **15 % si la
  place manque**, c.-à-d. si la rampe à 12 % dépasse 10 m (`LONGUEUR_RAMPE_MAX_M`, choix d'Engine : « la place »
  n'avait pas de valeur) ; au-delà à 15 %, rampe coupée à 10 m et avertissement « rampe coupée ».
- Pied trouvé par pas de 25 cm puis dichotomie (20 itérations) : premier point où le dessus rencontre le terrain.
- Maillage : tronçons de 1 m au plus, pleins jusqu'à `terrain − 0,3 m` : dessus incliné, deux côtés, face du pied.
  Rampe de 5 m = 32 triangles ; 10 m = 62.
- **Rampe descendante côté amont** : faite en F4 b (section « F4 b »). Avant F4 b : calculée et testée
  (`Rampe::amont`), mais **ni dessinée ni rangée dans les collisions**. Raison : elle demande un terrain creusé devant la porte, et le déblai dérivé est
  calculé dans `mcf_carte` (`Derive::terrain`), qui ne connaît pas les portes (elles viennent du `.glb`, lu par
  `mcf_monde`). Le talus de déblai à 45° recouvrirait une rampe à 12 % : défaut visible. L'éditeur avertit
  « garage côté amont : rampe descendante pas encore creusée ». F4 b : faire passer les couloirs des rampes amont
  dans le calcul du terrain final (éditeur, jeu, serveur), puis dessiner la rampe et ses murs de soutènement.
- Physique : sur une pente plus forte que la rampe (ex. 15 % vers l'aval, garage face à la pente), la rampe ne
  rencontre jamais le terrain : elle est coupée. Il faut alors tourner le bâtiment ou aplanir.
- Tests : terrain plat (5 m à 12 %, largeur, pied au terrain, pente du dessus), 15 % puis coupe, amont calculée non
  dessinée, rien sous 5 cm, porte ordinaire ignorée et nœud « garage » retenu, garage en étage / intérieur ignoré,
  8 au plus et ordre indifférent, entrées non finies, sens des faces ; collisions : jupe + rampe, `rampes: false` =
  jupe seule, aucun escalier devant un garage ; éditeur : rampe entière, coupée, amont signalées.

## F5 : talus (Engine, 2026-12-13)

`mcf_monde::fondations::talus` (géométrie pure, testée) ; `fondations::socle` choisit le talus si
`fondation.genre = talus`, sinon la jupe. `socle` remplace `jupe` partout : rendu du jeu (`rendu::bati`), collisions,
vue 3D et bilan de l'éditeur (une seule source).

- Tronc de pyramide : haut = contour de la jupe (empreinte + 5 cm) à `y0` ; chaque échantillon (pas de 1 m, même
  plafond de 4 096) descend vers l'extérieur avec la pente `pente_deg` jusqu'à `terrain − 0,3 m`. Pied trouvé par pas
  de 25 cm puis dichotomie (20 itérations) : sur terrain plat, débord = hauteur / tan(pente) ; vers l'aval, le débord
  s'allonge (pente de 15 % et talus de 45° : hauteur / 0,85).
- Aux sommets, le pied part selon l'onglet : arêtiers du tronc de pyramide, aucune fente. Pied de chaque sommet
  calculé une fois, partagé par les deux arêtes.
- `tan` de `libm` (mêmes bits partout) ; sinus et cosinus de la normale tirés de `tan` (racine carrée seulement).
- Pente hors de [30 ; 60]° ou non finie, terrain non fini sur le chemin du pied : `None` (bâtiment ignoré). Hauteur
  bornée à 12 m : talus coupé, même avertissement que la jupe (« bâtiment trop haut sur ce relief »).
- Talus de 30 à 50° : faces de rôle **sol** dans les collisions (praticables à pied) ; de 50 à 60° : rôle paroi.
- **Déblai** (`mcf_carte::fondations`) : inchangé et juste. Il creuse seulement là où le terrain dépasse la dalle
  (amont) ; le talus existe seulement là où le terrain est sous la dalle (aval). Côté amont, le pied du talus est au
  contour (hauteur nulle, morceau omis).
- Inspecteur : « Fondation : talus en béton » pour un seul bâtiment à talus.
- **F5 b** (décision de Boss du 13/12, après F4 b) : (a) choix « jupe / talus » dans l'inspecteur, une étape
  d'historique ; (b) escalier et rampe sur un talus : ils partent du pied du talus ou coupent la face proprement,
  aucune marche ni rampe sous la face inclinée (tests + bornes).
- Restes avant F5 b (faits en F5 b, sauf la règle « petites hauteurs ») : aucun bouton de l'éditeur ne choisit le talus (seulement la donnée du fichier, F1) ; la règle « petites
  hauteurs, bâtiments isolés » n'est pas contrôlée ; un escalier ou une rampe posé sur un talus traverse la face
  inclinée (béton dans béton, pas de vide).
- Tests : débord = hauteur / tan à 30, 45 et 60°, onglet aux coins, pente de 15 % (pied à 0,3 m sous le terrain,
  rien côté amont), sens des faces (rectangle dans les deux sens, pentagone), coupé à 12 m, terrain au-dessus = rien,
  pente bornée et entrées non finies, plafond d'échantillons, même résultat à chaque appel, `socle` (jupe, talus,
  45° par défaut, `None` = jupe) ; collisions : talus = rendu.

### F5 b — Fait (Engine, 2026-12-13, branche `bati/fondations-f5b`)

- **(a) Choix « jupe / talus »** : `Carte::changer_genre_fondation(ids, genre)`, une seule étape d'historique
  (« Fondation en jupe » / « Fondation en talus », annuler / refaire). Talus : pente par défaut (45°) ; jupe : aucune
  pente. Escaliers et rampes gardés. Bâtiments verrouillés, absents, sans fondation ou déjà de ce genre : inchangés ;
  rien à changer : aucune étape. Inspecteur : ligne « Forme : Jupe | Talus » quand la sélection a une fondation.
- **(b) Escalier et rampe sur un talus** : choix d'Engine = **la face est coupée proprement** (le passage part de
  la façade, il ne part pas du pied du talus : la porte serait sinon séparée de son escalier).
  - `Escaliers::passages` et `Rampes::passages` (rampes dessinées seulement) : rectangle au sol de chaque passage
    (`Passage` : départ, normale, direction de la façade, demi-largeur, dessus par marche ou par tronçon).
  - `talus_entaille` (et `socle`, qui reçoit les passages : `fondations::passages(escaliers, rampes)`) découpe chaque
    triangle du talus touché hors des rectangles (Sutherland-Hodgman, au plus 64 morceaux par triangle). Aucune face
    inclinée dans le rectangle d'un passage, donc aucune marche ni rampe sous la face.
  - Le bord coupé est fermé par le béton du passage (plein jusqu'à `terrain − 0,3 m`) là où son dessus est au-dessus
    de la face inclinée (cas normal : seuil au niveau de la dalle). Là où la face est plus haute (porte sous la dalle),
    une **joue verticale** ferme l'entaille, du dessus du passage jusqu'à la face (exacte : coupée à chaque arête de
    triangle traversée).
  - La jupe ignore les passages (murs verticaux au bord de l'empreinte, rien sous les marches).
  - Ordre de calcul (rendu du jeu, collisions, vue 3D et bilan de l'éditeur) : escaliers et rampes d'abord, puis le
    socle avec leurs passages.
- Bornes : au plus 16 passages par talus ; passage aux valeurs non finies, non unitaire, trop large (> 10 m), trop
  long (> 20 m) ou au dessus incohérent : ignoré. Triangles de moins de 0,1 mm de haut pour 1 m omis (sommets
  arrondis en `f32` : rendu et collisions gardent les mêmes triangles).
- **Défaut de F5 corrigé** (trouvé par les tests de F5 b) : `Jupe::quad` prenait le sens du premier triangle. Au
  passage amont / aval d'une arête (hauteur nulle à un bout), ce triangle est plat et le second triangle se
  retournait (trou dans le talus, face cachée). Le sens vient maintenant de la normale de Newell du quadrilatère.
  Test : sens des faces du talus sur la pente de 15 %.
- Limite connue : un triangle de joue plus mince que cette borne est omis (fente de quelques millimètres au plus,
  par exemple au départ d'une rampe dont le seuil est au niveau de la dalle).
- Tests : `mcf_carte` (`genre_de_fondation_change_en_une_etape`) ; `mcf_monde` (escalier sur un talus à 15 % :
  aucun triangle dans le rectangle, aucune joue, surface vue de dessus = talus entier moins sa partie sous
  l'escalier ; porte 0,8 m sous la dalle : deux joues de 0,32 m², aucune au bout ; rampe entaillée, rampe amont
  sans passage ; passages piégés ignorés, 20 fois le même = 1 fois, 40 passages décalés bornés ; `socle` : la jupe
  ignore les passages) ; collisions : talus entaillé + escalier = rendu. Écrit sans cargo local : la CI est la
  preuve.
- Non vérifié : aucun essai à l'écran (exe d'Aroun au créneau de Boss, après la fusion).

### Correctif d'affichage des fondations (Engine, 2026-12-13, branche `bati/fondations-affichage-editeur`)

- **Défaut vu à l'écran** (exe 466cf4b8f, copie de la carte) : aucune jupe, aucun talus, aucun escalier dans la vue
  3D de l'éditeur. Un bâtiment monté de 4,5 m flottait. Journal : « Vertex_Tangent has a different vertex count »
  (0 fois sans fondation, 18 fois avec).
- **Cause** : `Tampon::jupe` (éditeur) et `TamponBloc::jupe` (jeu) donnaient une tangente par groupe de 4 sommets.
  Les escaliers (F3 b), les rampes (F4) et le talus entaillé (F5 b) contiennent des triangles. Le nombre de sommets
  n'est donc pas un multiple de 4, et des tangentes manquent. Bevy tronque alors le maillage, et tout le béton de
  la case disparaît (jeu compris). Les tests de géométrie ne lisaient pas ce chemin.
- **Correctif** : `mcf_monde::rendu::tangentes_par_uv`. Il donne une tangente par sommet, tirée des coordonnées de
  texture des triangles. Il donne toujours autant de tangentes que de sommets, même avec un indice faux ou une
  texture plate. Le jeu et l'éditeur l'utilisent tous les deux.
- **Tests** :
  - `lot_des_fondations_complet_talus_entaille_et_escalier` (éditeur, chemin réel de `scene.rs`) ;
  - `fondations_entaillees_toutes_les_tangentes` (jeu) ;
  - `tangentes_par_uv_quad_et_cas_limites`.
- **Pont distant** : nouvelle commande `selectionner_batiments` {batiments}. Elle change la sélection de
  l'inspecteur seulement. Elle ne modifie pas la carte et ne crée aucune étape d'historique. Elle accepte au plus
  `LISTE_MAX` ids ; les ids inconnus et les doublons sont écartés. Elle permet d'essayer à l'écran le choix
  « Forme : Jupe | Talus » sans la souris.

### Correctif d'affichage, 2e cause : béton jamais prêt (Engine, 2026-12-13, branche `bati/fondations-beton-visible`)

- Après #229, l'exe 86679fee1 ne montre toujours rien. Un journal temporaire indique que la géométrie arrive bien
  dans le lot (case −22,16 : 1146 sommets, 1716 indices). Un essai avec le matériau de façade montre la jupe et
  les escaliers. La cause est donc dans le matériau béton.
- **Cause** : la peinture du sol (`sol_peint.rs`, et `revetement.rs` dans le jeu) charge les mêmes fichiers
  `textures/sol/beton/*.png` en `RenderAssetUsages::MAIN_WORLD`, pour ses tableaux de textures. Bevy partage une
  image par chemin, avec les réglages du premier chargement. L'image du béton n'était donc jamais envoyée au GPU,
  et le matériau n'était jamais prêt. Il n'y avait aucun message. Le défaut existe depuis F2 c, dans l'éditeur, et
  dans le jeu si la peinture charge la première.
- **Correctif** : `mcf_monde::rendu::bati::relier_images_materiaux`. Chaque matériau du bâti (jeu et éditeur)
  reçoit sa copie de l'image chargée : échantillonneur répété, envoi au GPU, mipmaps. La source reste intacte,
  donc les tableaux de la peinture ne reçoivent plus de mipmaps ajoutées en place.
  Test : `materiau_recoit_sa_copie_de_l_image_partagee`.
- **CI** : clippy et tests de `mcf_editor` avec la feature `remote`. Avant, `distant.rs` n'était ni compilé ni
  testé par la CI.

### Finitions visibles E5 (Engine, 2026-12-13, PR #231)

- **Portes en retrait** : l'empreinte d'un modèle suit ses bornes, débord du toit et auvent compris. La façade est donc en retrait de l'arête : 1,12 m pour maison_a (entrée, garage), 1,35 m pour la supérette, 1,72 à 1,75 m pour maison_b (sous l'auvent) et les cités. Avec 1 m, ces portes n'avaient ni escalier ni rampe.
- **Règle** : une porte est en façade jusqu'à 2,0 m de l'arête (`DISTANCE_FACADE_MAX_M`). Au-delà de 1 m, elle doit aussi être parallèle à l'arête. Audit des 26 modèles du catalogue : entre 1 et 2 m, seules des portes d'entrée parallèles ; les portes intérieures proches sont perpendiculaires.
- **Pourquoi pas une empreinte sans débords** : les poteaux d'auvent et les perrons descendent jusqu'au sol, donc des bornes « basses » gardent le même retrait. Un modèle avec une façade à plus de 2 m de ses bornes demandera une donnée de façade dans la fiche du catalogue, pas une nouvelle limite.
- **Escalier et rampe** : ils partent toujours de l'arête (entaille du talus). Le palier de l'escalier et une dalle au seuil du garage vont jusqu'à la porte.
- **Béton** : nouveau rôle de texture `fondation` = Concrete Wall 009 (Poly Haven, CC0), répété tous les 3 m comme la façade. Avant, le rôle était `sol/beton` (dalles de la peinture du sol).

### Portes extérieures par la fiche (Engine, 2026-12-13, C-2026-12-13-E7)

- **Donnée** : champ optionnel `portes_exterieures` de la fiche du catalogue (`mcf_carte::catalogue::Fiche`) :
  noms des nœuds de portes (`PorteCollision::noeud`, le nœud animable) toujours en façade. Bornes : 8 noms au plus
  (`MAX_PORTES_EXTERIEURES`, = `PORTES_ESCALIER_MAX`), 1 à 128 caractères, aucun caractère de contrôle. Absent : rien
  ne change, rien n'est écrit.
- **Effet** (`escaliers_ext`, `rampes_ext`, `couloirs_rampes_ext`) : une porte nommée est en façade quelle que soit sa
  distance à l'arête la plus proche (pas de garde « parallèle à l'arête ») ; son palier ou sa dalle va jusqu'à elle.
  Les autres règles restent : garage ou non, rez-de-chaussée, valeurs finies, 8 portes au plus. Pas de nouvelle
  limite de distance.
- **Station-service** : `GasStation_Door_02` (porte arrière) est à 2,125 m de l'arête arrière, sous le débord du toit.
  Elle reçoit maintenant un escalier. Test `station_porte_exterieure_par_la_fiche` (valeurs lues dans le `.glb`).
- **Contrat avec le jeu** : `PorteCollision` ne change pas (le jeu la construit en littéral). Les fonctions sans
  `_ext` restent, avec une liste vide. Le rendu, les collisions et les couloirs du moteur lisent la liste de la fiche :
  éditeur, jeu et serveur donnent la même géométrie.

## F4 b : rampes côté amont dans le terrain final (spec, Engine, 2026-12-13 ; à faire juste après F5)

### Fait (Engine, 2026-12-13, branche `bati/fondations-f4b`)

- **Point vérifié avant le code** : le jeu et le serveur dédié recalculent `Derive::terrain` depuis le fichier de
  carte (`Monde::ouvrir` → `Carte::ouvrir_pour_jeu` → `Monde::depuis_carte` → `Carte::derive`). Donc
  `Monde::depuis_carte` lit les modèles **avant** le terrain final, calcule les couloirs
  (`collisions::couloirs_batiments`, relief source + assises), appelle `Carte::fixer_couloirs`, puis `derive`.
  Sans bibliothèque de modèles : aucune porte, les couloirs déjà donnés restent.
- `mcf_carte::fondations` : `CouloirRampe` (+ `coupee`, pour l'avertissement), `valide`, `sol`, `borne`,
  `englobant`, `marge_couloir`, `couloirs_retenus`, `blocs_couloirs_changes` ; `creuser_deblais(terrain, assises,
  couloirs, blocs)`. `Carte` : `fixer_couloirs`, `couloirs`, `version_couloirs` ; `Derive::couloirs` (retenus) et
  `Derive::version_couloirs`. Un changement de couloirs refait seulement leurs blocs (chemin `derive_deblais`).
- `mcf_monde::fondations` : `couloirs_rampes` (relief source) et `rampes(.., terrain, couloirs)` partagent le même
  calcul par porte. Une porte dont le couloir est donné (même départ, même normale, même seuil, au bit près) reçoit
  la rampe amont creusée (`Rampe::creusee`), dessinée et rangée dans les collisions ; `Rampes::non_creusees`.
  `Monde::couloirs(id)` ; `Collisions::construire_avec_couloirs`.
- Éditeur : `conception::fondations::{couloirs, fixer_couloirs}`, appelés par `scene::reconstruire` quand le bâti,
  le relief source ou le manifeste change (après la pause du pinceau, avant les dérivés). L'avertissement
  « garage côté amont » reste seulement pour une rampe sans couloir.
- **Écarts au plan, décidés par Engine** :
  - **Le rendu et les collisions lisent les couloirs dérivés**, pas le relief source : `Monde` ne garde que le
    terrain final (garder aussi le relief source = environ 268 Mo de plus sur la carte de 32 km). Après le
    creusement, le terrain final ne montre plus la rampe (écart de 1 cm à 0,5 m de la façade) : c'est le couloir
    qui la donne. Une seule source reste : `couloirs_rampes` sur le relief source.
  - **Marge** : le couloir est creusé avec une marge de `résolution × √2` (5,7 m au pas de 4 m) sur les côtés et aux
    deux bouts, sol prolongé en ligne droite. Les quatre coins de toute maille qui touche la rampe sont donc creusés
    et le terrain interpolé reste sous le sol de la rampe (test aux pas de 1, 2 et 4 m). Sans marge, au pas de 4 m,
    le terrain traverserait la rampe : défaut visible.
  - **Pas de murs de soutènement** : au-delà de la marge, talus de 45° comme le déblai du bâtiment. Un mur devant
    un talus creusé à 45° resterait debout dans le vide (défaut visible). La rampe est une dalle pleine jusqu'à
    `terrain − ENFOUISSEMENT_M`.
- Tests : `mcf_carte` (borne, terrain sous la rampe aux pas de 1/2/4 m, blocs = complet, ordre indifférent,
  `couloirs_retenus` : bornes, nombres non finis, `rampes: false`, sans assise, ancienne pose ; `Carte` :
  `couloirs_incrementaux_identiques`) ; `mcf_monde` (couloir sur le relief source = longueur de la rampe au bit
  près, bornes et ordre, rampe amont creusée : sol à 12 %, terrain dessous, faces ; collisions : rampe amont =
  rendu) ; éditeur (`rampe_amont_creusee_par_l_editeur`). Écrit sans cargo local : la CI est la preuve.
- Non vérifié : aucun essai à l'écran (pas d'exe avant F5 b, décision de Boss).

Décision de Boss (13/12) : une étape à part, une PR, juste après F5 (F5 touche déjà le calcul du terrain).

### Problème

La rampe descendante d'un garage côté amont doit être creusée dans le terrain. Le terrain final
(`Derive::terrain`) est calculé dans `mcf_carte` (`fondations::creuser_deblais`). Mais `mcf_carte` ne connaît pas les
portes : elles viennent du `.glb` du modèle, lu par `mcf_monde` (`lire_portes_modele`, `portes_posees`), et
`mcf_monde` dépend de `mcf_carte`, pas l'inverse.

### Source des portes, sans boucle

- Les portes d'un bâtiment avec fondation sont posées sur son **assise** (`y0` du relief source) : elles ne
  dépendent pas du terrain final. Donc pas de boucle : relief source + assise + `.glb` → couloirs → terrain final.
- Le pied de la rampe côté amont se calcule sur le **relief source**, jamais sur le terrain final (même règle que
  `y0`), sinon la rampe dépendrait de son propre déblai et des voisins.

### Contrat

- `mcf_carte::fondations::CouloirRampe` (donnée pure, dérivée, **jamais écrite dans le fichier de carte**) :
  `depart: P2`, `n: P2` (normale extérieure unitaire), `demi_largeur`, `longueur`, `seuil`, `pente`.
  `borne(p)` = altitude maximale du terrain final : dans le couloir, `seuil + pente × l − 0,05` (`l` = distance le
  long de `n`) ; hors du couloir, talus de 45° comme le déblai ; `None` au-delà de 12 m.
- `creuser_deblais` creuse aussi les couloirs (`h = min(h, borne)`) ; `blocs_changes` compte les couloirs ajoutés,
  retirés ou changés. Ordre indifférent (il ne fait que creuser).
- Calcul des couloirs : `mcf_monde::fondations::couloirs_rampes(assise, portes, relief_source)`, mêmes règles que
  `rampes` (garages, façade, rez-de-chaussée, 8 au plus, 12 % / 15 % / coupe à 10 m). Une seule source.
- Injection : `Carte` reçoit les couloirs par un appel de l'appelant (éditeur, jeu, serveur), par exemple
  `Carte::fixer_couloirs(BTreeMap<Id, Vec<CouloirRampe>>)`, qui refait seulement les blocs touchés. L'éditeur les
  recalcule quand une case de bâti est refaite (portes en cache dans `Catalogue::portes`, comme F3 b).
- **À vérifier avant le code** : le jeu et le serveur dédié recalculent-ils `Derive::terrain` à partir du fichier
  de carte, ou lisent-ils un terrain publié par l'éditeur ? S'ils le recalculent, ils appellent aussi
  `couloirs_rampes` après la lecture des modèles (sinon terrain différent = défaut visible et désaccord réseau).
- Maillage (`rampes`, `Rampe::amont` vrai) : sol de la rampe en béton et deux murs de soutènement, du sol jusqu'au
  relief source + `ENFOUISSEMENT_M`, dessinés et rangés dans les collisions comme les rampes montantes.
  L'avertissement « garage côté amont » de l'éditeur disparaît.

### Menaces

| Menace | Mesure |
|---|---|
| Couloir énorme | Longueur ≤ 10 m, demi-largeur ≤ 4 m, ≤ 8 couloirs par bâtiment, portée ≤ 12 m |
| Nombres non finis | Couloir ignoré (`is_finite` sur toutes les valeurs) |
| Désaccord éditeur / jeu / serveur | Une seule fonction de calcul, sur le relief source ; test d'égalité au bit près |

### Tests

Couloir sur pente montante (sol de rampe à 12 %, terrain final sous le sol de la rampe, murs jusqu'au relief),
blocs refaits = calcul complet, ordre indifférent, couloir retiré quand `rampes: false`, bornes et entrées non
finies, collisions = rendu.

## E6 point 4 (2026-12-19) — dessus du socle

- Défaut vu par Aroun (`I:\Aa_MCF_Studio\assets\screen-debug\texture_manquante.png`) : l'empreinte d'un bâtiment
  modélisé est plus large que les murs du modèle (débord du toit). La jupe et le talus n'avaient que leurs côtés :
  entre le bord du béton et le mur, on voyait le terrain. Vu de dehors, la face intérieure de la jupe est retirée
  (face arrière), donc le socle ouvert ressemble à une tranchée : c'est le défaut « jupe et talus inversés » d'E5.
- Correctif : `socle` ferme la jupe et le talus par un dessus plein (`Jupe::dessus`), sous tout le contour décalé de
  `DEBORD_JUPE_M`, à `y0 − DESSUS_SOUS_DALLE_M` (2 cm : pas de scintillement avec le sol du modèle posé à `y0`).
  Même géométrie pour le rendu du jeu, l'éditeur et les collisions (on marche sur le béton, plus sur le terrain).
- Borne `SOMMETS_DESSUS_MAX` = 512 (découpe d'oreilles en n³ au pire cas : carte piégée ; revue de sécurité du 19/12).
  Triangulation mesurée (profil dev) : spirale de 2 046 sommets 22 ms, peigne 4 ms, cercle 5 ms. Au-delà de la borne,
  ou dessus incomplet (empreinte dégénérée, couverture jugée par l'aire) : `Jupe::dessus_incomplet`, avertissement dans l'inspecteur
  (bilan des fondations) et dans le Contrôle de la carte. Carte d'Aroun (19/12) : 76 bâtiments, 4 fondés, 4 sommets
  au plus.
- Test : `socle_ferme_par_un_dessus_plein` (empreinte en L, jupe et talus : aire couverte = aire du contour, face
  vers le haut).
