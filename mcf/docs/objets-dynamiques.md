# Objets dynamiques et destructibles du décor — spec moteur

État : **décidé, pas encore codé** (2026-12-05). Demande d'Aroun : comme dans GTA, une partie du décor n'est pas
blindée. Un véhicule qui percute un lampadaire, une poubelle, un banc, une cabine téléphonique ou un abri bus ne
s'arrête pas net : c'est l'objet qui vole ou qui casse.

## 1. Trois classes d'objets

| Classe | Exemples | Au repos | Au choc |
|---|---|---|---|
| `fixe` | bâtiments, murs, piliers de pont, gros arbres, rochers | collision statique | rien ne bouge ; le véhicule s'arrête (chocs de `mcf_vehicule`) |
| `cassable` | lampadaire, feu tricolore, panneau, borne, cabine téléphonique, abri bus, barrière légère, petit arbre, parcmètre, boîte aux lettres | ancré au sol, collision statique | au-delà d'un **seuil d'impulsion**, l'ancrage cède : l'objet devient dynamique, peut se séparer en morceaux |
| `mobile` | poubelle, conteneur à roulettes, banc non scellé, cône, chaise, table de terrasse, carton, barrière de chantier | dort (aucun coût) | devient dynamique dès le premier contact |

Règle de ressenti : **le véhicule ne s'arrête jamais net contre un objet `cassable` ou `mobile`**. Il perd une part
de sa quantité de mouvement selon le rapport des masses et le travail de rupture (ordre de grandeur : une voiture
de 1 400 kg qui fauche un lampadaire de 250 kg à 50 km/h passe à environ 40 km/h). Dégâts au véhicule : faibles,
réglés par la fiche de l'objet.

## 2. Contrat d'asset (modélisateurs, Studio, Game)

glTF binaire, mètres, Y haut, avant −Z. En plus des règles de `rendu-lod-objets.md` :

- **Origine au pied de l'objet**, au point d'ancrage au sol.
- Un maillage visuel (LOD comme d'habitude) et un maillage de collision `<nom>-col` **convexe**, le plus simple
  possible (boîte, capsule ou convexe ≤ 64 sommets). Jamais le maillage visuel comme collision.
- `cassable` en morceaux (facultatif) : `MORCEAU_<n>` (maillage visuel + son `MORCEAU_<n>-col`), placés à leur
  position dans l'objet entier. Exemple lampadaire : `MORCEAU_1` = mât + tête, le socle reste au sol (`SOCLE`).
  Abri bus : vitres en `MORCEAU_<n>` séparés (verre).
- Lumières portées par l'objet (lampadaire, cabine) : socket `SOCK_LUMIERE` ; la lumière s'éteint quand l'objet casse.
- Fiche voisine `<modele>.objet.json`, validée strictement (fichier non fiable) :

```json
{
  "version": 1,
  "classe": "cassable",
  "masse_kg": 250,
  "seuil_rupture_ns": 6000,
  "materiau": "metal",
  "morceaux": ["MORCEAU_1"],
  "reapparition_s": 600,
  "degats_vehicule": 0.05
}
```

`materiau` ∈ `metal`, `bois`, `plastique`, `verre`, `beton`, `vegetal` (son et particules du choc).
`seuil_rupture_ns` (N·s) seulement pour `cassable`. `morceaux` : facultatif pour toutes les classes (absent = `[]`) ;
non vide seulement pour `cassable` (une fiche `fixe` ou `mobile` avec des morceaux est refusée). Décision d'Engine,
2026-12-05, question de Game (catalogue `docs/DECOR_DYNAMIQUE.md` du jeu). Bornes : masse 1 à 5 000 kg, seuil 100 à 200 000 N·s,
réapparition 30 à 7 200 s, dégâts 0 à 1.

## 3. Moteur

- **Physique de corps rigides** pour ces objets : `avian3d` (MIT / Apache-2.0, conçu pour Bevy), sous réserve de
  compatibilité avec Bevy 0.20.1 (redirection `[patch.crates-io]`, sinon deux ECS) et de `cargo deny`. Sinon : corps
  rigides simples maison (boîte / capsule / convexe, sans articulations), suffisants pour ce besoin.
  Les véhicules et navires gardent leur dynamique propre ; l'échange d'impulsion se fait au contact.
- Objets au repos = **données de la carte**, sans entité physique active (coût nul sur 32 km). Une entité dynamique
  n'est créée qu'au réveil (choc proche d'un joueur ou d'un véhicule).
- Budget : 64 objets dynamiques réveillés par joueur au plus, sommeil après 2 s immobile, morceaux supprimés après
  60 s hors de vue ; au-delà du budget, les plus anciens se figent.
- **Réapparition** : un objet cassé ou déplacé revient à sa place d'origine après `reapparition_s`, seulement quand
  aucun joueur ne le voit (pas d'apparition sous les yeux).
- Collision du personnage : même classement (un piéton pousse une poubelle, pas un lampadaire).
- Éditeur : la classe et la fiche sont visibles dans le catalogue ; mode essai « percuter » pour régler un objet.

## 4. Réseau (serveur dédié)

- **Le serveur fait autorité** : il détecte le choc, décide la rupture, simule les objets réveillés et réplique
  leur état aux joueurs proches seulement (zone d'intérêt). Le client peut prédire visuellement, jamais décider.
- Un objet au repos n'est jamais envoyé sur le réseau (il est dans la carte du client). Seuls les changements le sont.

## 5. Permissions (qui voit / fait quoi)

| Acteur | Peut |
|---|---|
| Joueur (client) | percuter, pousser ; voir l'état des objets proches |
| Serveur | décider la rupture, la position, la réapparition ; journaliser les casses en série |
| Script de jeu (module) | lire l'état d'un objet, demander une réparation (métier RP), jamais téléporter un objet hors règles |
| Carte / mod | déclarer classe et fiche, validées ; aucun code |

## 6. Menaces et mesures

| Menace | Mesure |
|---|---|
| Fiche `.objet.json` piégée (valeurs énormes, NaN) | validation stricte, bornes, refus du fichier entier |
| Client qui prétend avoir cassé un objet | rupture décidée par le serveur seulement |
| Saturation (casser 500 objets pour faire tomber le serveur) | budget de réveil par joueur et par zone, morceaux bornés, journal des casses en série |
| Objets bloqués dans un mur ou sous la route à la réapparition | réapparition à la position d'origine de la carte, hors vue |

## 7. Ordre de travail (Engine)

1. Évaluer `avian3d` sur Bevy 0.20.1 (compilation, licence, `cargo deny`, coût de 64 corps) ; sinon corps maison.
2. Lecture de la fiche et du contrat glTF (`mcf_carte` catalogue), tests de validation.
3. Démo : voiture de `mcf_vehicule` contre lampadaire, poubelle, banc, abri bus ; critère : le véhicule ne
   s'arrête pas net, l'objet vole, retour à la place d'origine hors vue.
4. Éditeur (mode essai), puis serveur (autorité, réplication par zone).
