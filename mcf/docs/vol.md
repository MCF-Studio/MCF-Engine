# Vol : hélicoptère d'abord, avions ensuite (`mcf_vol`) — spec

> **Statut : proposé le 2026-12-05 par Engine** (demande d'Aroun : « commencer à créer la physique pour le vol en
> hélicoptère et prévoir les avions »). Rien n'est codé. Chantier **E-12** du tableau.
> Modèle de départ : Aurex H-5 Sparrow (chantier B-1, session blender), cotes de référence MD 500E.

## 1. Cap

- Visée du projet : **semi-réaliste, entre GTA IV et GTA V**. Un joueur sans expérience décolle, vole et se pose
  en une minute avec les aides. Un joueur qui coupe les aides retrouve les vrais effets : couple du rotor, effet de
  sol, portance de translation, anneau tourbillonnaire, autorotation.
- Physique **dans le moteur**, réglée par données, comme `mcf_vehicule` : une fiche validée par modèle, des
  `Commandes` bornées, simulation en `FixedUpdate`, utilisable **sans rendu** par le serveur dédié (preuve du même
  type qu'E-11).
- **Une crate, un noyau commun** : corps rigide 6 degrés de liberté + atmosphère + liste d'**effecteurs** (rotor,
  aile, gouverne, moteur, train). L'hélicoptère et l'avion sont deux assemblages d'effecteurs, pas deux physiques.

## 2. Architecture

```
mcf_vol
├─ corps        corps rigide 6 DDL (masse, tenseur d'inertie, centre de gravité), sous-pas de 2 ms
├─ atmosphere   densité ISA selon l'altitude, vent (lu dans mcf_meteo quand il existe), rafales bornées
├─ effecteurs   trait Effecteur : force + moment au point d'application, selon l'état et les commandes
│  ├─ rotor     rotor principal et rotor de queue (poussée, couple, effet de sol, translation, anneau)
│  ├─ fuselage  traînée par axe, dérive et stabilisateur (girouette), portance de la cellule
│  ├─ moteur    turbine + gouverneur du régime rotor, limite de puissance, panne, autorotation (roue libre)
│  ├─ patins    contacts ressort-amortisseur + frottement sur le sol (trait `Sol` de mcf_vehicule)
│  ├─ aile      (avions, plus tard) portance / traînée selon l'incidence, décrochage
│  └─ gouverne  (avions, plus tard) profondeur, ailerons, direction, volets
├─ aides        stabilisation (assiette, maintien du stationnaire, coordination du lacet), par niveau
├─ fiche        <modele>.vol.json : validation stricte, bornes, taille max, champs inconnus refusés
├─ entree       (feature rendu) clavier, manette, plus tard joystick / palonnier → Commandes
└─ rendu        (feature rendu) rotors qui tournent, net / flou selon le régime, feux, poussière au sol
```

- Dépendance : `mcf_vehicule` sans `rendu`, pour le trait `Sol` (patins et train d'avion sur le même sol que les
  voitures ; `SolMonde` de `mcf_monde` sert les deux). Si un troisième utilisateur arrive, `Sol` passe dans
  `mcf_core`.
- Pas de moteur physique tiers à cette étape (même choix que `mcf_vehicule`). Les collisions avec le bâti et le
  décor viennent avec E-2 étape 2 et E-5 (base physique partagée).

## 3. Modèle de l'hélicoptère (étape 1)

| Effet | Modèle | Remarque |
|---|---|---|
| Poussée du rotor principal | théorie de Froude simplifiée : `T = C_T(collectif, flux) · ρ · A · (Ω R)²`, flux induit résolu par itération bornée | ρ selon l'altitude : moins de poussée en montagne (2 500 m sur la carte) |
| Cyclique | inclinaison du disque, retard du 1er ordre (≈ 0,1 s), bornée par la fiche | donne tangage et roulis |
| Couple du rotor | `Q = P / Ω`, appliqué à la cellule en sens inverse de la rotation (sens dans la fiche) | sans palonnier, le nez tourne |
| Rotor de queue | poussée latérale selon le palonnier, puissance prise sur la turbine | panne de rotor de queue : étape 3 |
| Effet de sol | Cheeseman-Bennett : `T_es / T = 1 / (1 − (R / 4z)²)`, borné pour z / R ≥ 0,25 | moins de collectif près du sol |
| Portance de translation | gain de rendement entre ≈ 8 et 20 m/s de vitesse air | la « marche » sensible en prenant de la vitesse |
| Anneau tourbillonnaire | perte de poussée si descente > ≈ 0,7 v_h à faible vitesse air | aides : alerte ; sans aides : chute à corriger par la vitesse |
| Fuselage | traînée quadratique par axe, dérive (stabilité en lacet), stabilisateur (stabilité en tangage) | vitesse max par la puissance et la traînée |
| Turbine | gouverneur qui tient Ω, plafond de puissance (fiche), inertie du rotor | régime affiché, son, flou des pales |
| Patins | 4 points de contact ressort-amortisseur + frottement de Coulomb | posé stable sur une pente bornée par la fiche |

Données de départ du H-5 (cotes MD 500E, **relevées de mémoire, à vérifier** avant de figer la fiche) : rotor
principal 8,05 m, 5 pales, ≈ 490 tr/min ; rotor de queue ≈ 1,4 m ; masse à vide ≈ 700 kg, masse maxi ≈ 1 360 kg ;
turbine ≈ 280 kW ; vitesse de croisière ≈ 250 km/h, vitesse à ne pas dépasser ≈ 280 km/h.

## 4. Commandes et aides

`Commandes` bornées (le serveur les reborne) : collectif [0, 1], cyclique [−1, 1]², palonnier [−1, 1],
turbine marche / arrêt, frein rotor (au sol), feux.

| Niveau d'aide (choix du joueur) | Comportement |
|---|---|
| **Assisté** (défaut) | le stick commande une **assiette** (relâché = retour à plat) ; collectif relâché = maintien de l'altitude ; lacet coordonné ; aucun anneau tourbillonnaire, couple compensé |
| Intermédiaire | stick = vitesse angulaire amortie ; maintien d'altitude retiré ; anneau signalé |
| Réaliste | commandes directes, tous les effets du § 3 |

Entrées (moteur, pas le jeu) :
- **Clavier** : Maj / Ctrl collectif, Z / S tangage, Q / D roulis, A / E palonnier (positions physiques, comme
  la conduite).
- **Manette** : gâchettes droite / gauche = monter / descendre, stick gauche = tangage et roulis,
  gâchettes hautes = palonnier, stick droit = caméra.
- Plus tard : joystick, palonnier, manette des gaz (profils = fichiers non fiables, valeurs bornées).

## 5. Avions (prévus, pas à cette étape)

Même noyau. Effecteurs à ajouter : `aile` (portance et traînée tabulées selon l'incidence, décrochage, effet de
sol), `gouverne` (profondeur, ailerons, direction, volets, compensateur), moteur à hélice (couple et souffle) ou
réacteur, train roulant (roues sur `Sol`, freins, roulette de nez orientable). Aides : stabilité en roulis,
protection contre le décrochage. Le noyau de l'étape 1 doit donc accepter n'importe quelle liste d'effecteurs.

## 6. Modèle de permissions (qui fait quoi)

| Acteur | Peut | Ne peut pas |
|---|---|---|
| Serveur | simuler, décider de l'état, attribuer la place de pilote, reborner les commandes | — |
| Pilote (client) | envoyer des `Commandes` pour l'appareil où il est pilote | fixer une position, une vitesse, un régime, un niveau de carburant |
| Passager, copilote | rien sur le vol (copilote : plus tard, double commande décidée par le serveur) | envoyer des `Commandes` |
| Fiche `<modele>.vol.json` | décrire l'appareil (données bornées) | exécuter du code, référencer un fichier hors du dossier du modèle |

## 7. Menaces et mesures

| Menace | Mesure |
|---|---|
| Fiche piégée (valeurs énormes, NaN, champ inconnu, fichier énorme) | validation stricte comme `mcf_vehicule::Fiche` : bornes par champ, cohérences (masse, inertie, puissance), champs inconnus refusés, taille max 64 Kio |
| Client qui triche (vitesse, téléportation, poussée infinie) | serveur autoritaire ; le client n'envoie que des `Commandes` bornées ; correction serveur → client |
| État numérique qui diverge (NaN, vitesse absurde) | contrôle à chaque pas : état non fini ou hors bornes physiques = appareil remis à l'état sûr précédent, incident compté (comme `incidents` de `Vehicule`) |
| Coût serveur | budget : ≤ 20 µs par appareil et par pas fixe (mesure dans le banc) ; sous-pas bornés |
| Effecteur ajouté par un mod (plus tard) | liste fermée d'effecteurs dans la fiche ; aucun code venant d'un fichier |

Isolation : un appareil appartient à un seul monde (un serveur = un monde, ADR-013 H du jeu). Aucun état partagé
entre deux mondes.

## 8. Critères de ressenti (étape 1, tests automatiques, cibles provisoires)

1. Posé au repos sur les patins, sur le plat et sur une pente de 8° : immobile 10 s, aucune vibration.
2. Stationnaire **assisté** sans entrée, air calme : dérive < 1 m en 10 s.
3. Effet de sol : collectif du stationnaire à 1 m < collectif à 30 m.
4. Montée verticale à pleine puissance, masse maxi, niveau de la mer : ≈ 8 à 10 m/s.
5. Vitesse max en palier : 260 à 290 km/h, plafonnée par la puissance et la traînée.
6. Réaliste, palonnier au neutre au décollage : le nez tourne dans le sens opposé au rotor.
7. Moins de poussée à 2 500 m qu'au niveau de la mer, à collectif égal.
8. 600 pas sans fenêtre : deux exécutions identiques au bit près (modèle E-11).

## 9. Étapes (une PR par étape, chacune testée et montrée)

1. **Spec validée** (ce document). Fusionnée (#75).
2. **Noyau + hélicoptère** (fusionné, #102) : `corps`, `atmosphere`, `rotor`, `fuselage`, `moteur` (gouverneur), `patins`, `aides`,
   `fiche` (`h5_sparrow.vol.json` de départ). Tests du § 8. Démo `demo_helico` en blocs (sans modèle), feature
   `rendu` optionnelle, CI sans `rendu`.
3. **Modèle et éditeur** (← ici) : le `.glb` du H-5 (convention § 8) : rotors qui tournent, net / flou selon le régime,
   feux de navigation et anticollision. Mode « Piloter » dans l'éditeur, comme la conduite (V), caméra de
   poursuite, tableau de bord (altitude, vitesse air, vario, régime, couple).
4. **Réalisme** : anneau tourbillonnaire complet, autorotation et panne de turbine, panne de rotor de queue, vent
   et rafales, poussière et souffle au sol.
5. **Réseau et collisions** : après B1 du jeu (voiture à deux) ; collisions avec le bâti et le décor après E-2
   étape 2 et E-5 ; amerrissage.
6. **Avions** : `aile`, `gouverne`, moteur à hélice, train roulant, `demo_avion`.

## 10. Hors de cette spec

Carburant, dégâts, licences de pilote, héliports, règles RP : jeu (session Game), sur les crochets du moteur
(régime, couple, incidents, contacts).
