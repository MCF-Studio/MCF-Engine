# Fondations des bâtiments

État : **spec, à valider par Boss avant le code** (consigne C-2026-12-12-E4, point 5, 2026-12-12).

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

- Nouveau bâtiment modélisé posé dans l'éditeur : `Fondation { Jupe, escaliers: true, rampes: true }`.
- Bâtiments déjà posés : bouton « Fondations » dans l'inspecteur, et « Fondations sur toute la sélection ».
- La géométrie est **dérivée** (recalculée à partir du terrain), jamais stockée dans le fichier.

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

1. **F1** : donnée `Fondation`, validation, lecture et écriture, tests de bornes.
2. **F2** : jupe (géométrie, rendu, collisions) et déblai dérivé côté amont.
3. **F3** : escaliers aux portes.
4. **F4** : rampes aux portes de garage.
5. **F5** : talus (option).
6. **F6** : éditeur : inspecteur, sélection multiple, avertissements.

## Critère de fin

Un bâtiment modélisé (banque centrale ou maison du catalogue) posé sur une pente de 15 % sans aplanir :

- aucun vide visible sous la dalle, aucun terrain dans le rez-de-chaussée (captures 3D de 4 côtés) ;
- chaque porte atteinte à pied dans la promenade, garage atteint en voiture (essai à l'écran) ;
- tests unitaires de la géométrie (hauteurs, nombre de marches, pente de rampe, bornes).

## Questions pour Boss

1. Défaut des bâtiments déjà posés : sans fondation (proposé, aucun changement visible sans geste d'Aroun) ou
   jupe pour tous ?
2. Le jeu doit-il lire `fondation` dès F2 (contrat avec Game), ou seulement l'éditeur d'abord ?
