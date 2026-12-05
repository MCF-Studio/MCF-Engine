# Convention de modélisation des véhicules — MCF Engine

Pour les modélisateurs : comment préparer un véhicule (voiture, camion, remorque, moto) pour qu'il soit reconnu
automatiquement par le moteur. Format d'export : **glTF binaire (`.glb`)**.

## 1. Repère, échelle, origine

- **Y vers le haut**, **avant du véhicule vers −Z**, droite vers +X.
- **Mètres**, échelle 1:1, échelles appliquées (scale = 1 sur tous les objets).
- **Origine du modèle au sol**, sous le milieu des essieux (au centre de l'empattement, au milieu de la largeur).
- Modèle au repos : roues posées au sol, suspension à sa hauteur normale.

## 2. Objets obligatoires

| Nom de l'objet | Contenu |
|---|---|
| `Carrosserie` | La caisse : **un seul maillage**. |
| `ROUE_<essieu>_<G\|D>` | Une roue par objet (pneu + jante). |

**Roues :**
- Essieu 1 = l'essieu avant, puis 2, 3… vers l'arrière. `G` = gauche, `D` = droite (vu du conducteur).
  Exemple pour une voiture : `ROUE_1_G`, `ROUE_1_D`, `ROUE_2_G`, `ROUE_2_D`.
- Moto (une roue par essieu) : `ROUE_1`, `ROUE_2`.
- Roues jumelées d'un camion : modélisées comme une seule roue (un objet par côté).
- **Origine de chaque roue exactement au centre de la roue**, axe de rotation le long de X.
- Les roues sont **séparées** de la carrosserie : le moteur les fait tourner, braquer et suivre la suspension.

## 3. Objets facultatifs

| Nom de l'objet | Contenu |
|---|---|
| `Cabine` | Camions : cabine séparée du châssis (elle est suspendue : elle plonge au freinage, roule en virage). |
| `<nom>-col` | Maillage de collision simplifié (jamais affiché). Peu de faces, **normales vers l'extérieur**, fermé. |

## 4. Feux

Chaque feu est un **maillage séparé**, enfant de `Carrosserie`, avec **son propre matériau** (le moteur l'allume
et l'éteint). Un feu absent est simplement ignoré.

| Nom | Feu |
|---|---|
| `CLIGNOTANT_AV_G`, `CLIGNOTANT_AV_D` | Clignotants avant |
| `CLIGNOTANT_AR_G`, `CLIGNOTANT_AR_D` | Clignotants arrière |
| `CLIGNOTANT_LAT_G`, `CLIGNOTANT_LAT_D` | Répétiteurs latéraux (facultatifs) |
| `PHARE_G`, `PHARE_D` | Phares (codes et pleins phares) |
| `FEU_POSITION_AR_G`, `FEU_POSITION_AR_D` | Feux de position arrière |
| `FEU_STOP_G`, `FEU_STOP_D` | Feux stop |
| `FEU_STOP_CENTRE` | Troisième feu stop (facultatif) |
| `FEU_RECUL_G`, `FEU_RECUL_D` | Feux de recul |

## 5. Points d'accroche (sockets)

Objets **vides** (Empty), placés et orientés là où il faut. Leur axe −Z indique la direction « avant ».

| Nom | Usage |
|---|---|
| `SOCK_SIEGE_CONDUCTEUR` | Position du bassin du conducteur |
| `SOCK_SIEGE_1`, `SOCK_SIEGE_2`… | Places passagers |
| `SOCK_PORTE_G_1`, `SOCK_PORTE_D_1`… | Points d'entrée / sortie, côté et numéro de porte |
| `SOCK_VOLANT` | Centre du volant (mains du conducteur) |
| `SOCK_GUIDON` | Moto : centre du guidon |
| `SOCK_LUMIERE_PHARE_G`, `SOCK_LUMIERE_PHARE_D` | Lumière réelle des phares la nuit (spot vers −Z) |
| `SOCK_SELLETTE` | Tracteur routier : centre de la sellette d'attelage |
| `SOCK_PIVOT` | Semi-remorque : pivot d'attelage (cheville ouvrière) |
| `SOCK_BEQUILLE` | Semi-remorque : pied des béquilles |

## 6. Ce qui ne va PAS dans le modèle

Les réglages physiques (masse, moteur, boîte, suspensions, pneus, freins) ne sont **pas** dans le glTF : ils sont
dans un fichier séparé `<modele>.vehicule.json`, rempli par l'équipe moteur / jeu. Il suffit au modélisateur de
fournir les **dimensions réelles visées** (longueur, largeur, hauteur, empattement, voie, diamètre des roues) et
le type de véhicule.

## 7. Liste de contrôle avant livraison

- [ ] Avant du véhicule vers −Z, Y en haut, mètres, échelles appliquées.
- [ ] Origine au sol, au centre du véhicule.
- [ ] `Carrosserie` en un seul maillage.
- [ ] Chaque roue séparée, nommée `ROUE_<essieu>_<G|D>`, origine au centre de la roue.
- [ ] Feux en maillages séparés avec leur propre matériau, aux bons noms.
- [ ] Sockets (Empty) des sièges, portes, volant, et attelage pour les camions.
- [ ] Collision `-col` simplifiée et fermée (facultatif).
- [ ] Faces invisibles supprimées, normales correctes, pas de faces en double.
- [ ] Dimensions réelles notées et transmises avec le fichier.
