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

## Décisions d'Engine — réponses aux questions de Game (doc 22 du jeu, § 7), 2026-12-05

| Question | Décision |
|---|---|
| Q-E1 modèle sans fiche | Classe **`fixe`** par défaut, avec un avertissement dans le catalogue de l'éditeur et au journal du serveur. Pas de refus : `fixe` est le cas sûr. |
| Q-E2 lieu de la fiche | Fiche voisine du GLB dans la bibliothèque, une par modèle. Une instance de la carte **ne change pas** la classe : une variante = une autre entrée de catalogue (elle peut viser le même GLB). |
| Q-E3 identité réseau | **Oui** : l'identifiant de la carte (`mcfdecor`, 16 caractères hexadécimaux). Il ne change pas quand l'objet change de tuile. `correspondances.json` sert aux renommages d'édition seulement. La position courante est un état du serveur, rattaché à la tuile du moment pour la zone d'intérêt. |
| Q-E4 zone d'intérêt | Fournie par le **moteur** (`mcf_network`) : grille spatiale générique, rayons par catégorie réglés par le jeu. Défauts : personnages et véhicules 500 m, objets de décor 200 m, hystérésis 10 %. Sert aussi aux 32 joueurs. |
| Q-E5 pas de temps | **Oui** : pas fixe au tick du serveur (30 par seconde), avec 2 sous-pas physiques (60 Hz) pour la stabilité des chocs à vitesse de véhicule. Même pas au client. |
| Q-E6 prédiction du choc | Le client **prédit** le choc du véhicule qu'il conduit : l'objet bouge tout de suite chez lui, le conducteur sent le choc sans délai. Le serveur décide ; une correction est lissée sur 150 ms. Les autres joueurs voient l'objet interpolé. |
| Q-E7 événement de casse | `ObjetCasse { id, tick, impulsion_ns, cause: Option<entité réseau>, position }`, horloge = tick du serveur. `cause` = le véhicule ou le personnage. **D'accord** : le jeu retrouve le conducteur depuis le véhicule (le moteur ne connaît pas les rôles RP). |
| Q-E8 réparation | **Oui** : API serveur `remettre(id)` → état de la carte. Permise sous les yeux des joueurs quand le jeu l'appelle (métier). Le moteur refuse si la place n'est pas libre (code d'erreur au jeu). |
| Q-E9 place libre | Vérifiée par le **moteur** (recouvrement de la forme avec personnages, véhicules et objets). Le jeu décide quand. Le moteur expose `nature_sol(x, z)` (`mcf_monde`, E-2) ; la règle « chaussée = retour plus tôt » est au jeu. |
| Q-E10 piéton sur objet | Oui sur un objet dynamique immobile ou endormi (sol valide). Sur un objet qui bouge : pas de transport en v1, le piéton glisse ou tombe. Seuls les véhicules sont des plateformes porteuses. |
| Q-E11 zone déchargée | L'état des objets modifiés (cassé, position, orientation) est gardé dans une table du serveur et rendu au rechargement de la tuile. Un objet en mouvement est mis en sommeil à sa dernière position. Table bornée à 20 000 entrées ; au-delà, les plus anciennes reviennent à l'état de la carte. Au redémarrage, tout revient (décision d'Aroun, G-35 du jeu). |
| Q-E12 budget | Un objet réveillé compte **une fois**, attribué au joueur qui l'a réveillé. Budget global du serveur en plus : 1 024 corps réveillés. Un objet **n'est jamais figé en l'air** (défaut visible) : on endort d'abord les objets posés et lents les plus anciens, les morceaux hors de vue sont supprimés en premier, un objet en vol finit sa chute. L'état endormi est répliqué comme un sommeil normal. |
| Q-E13 scène de recette | Modèles **fournis par le jeu** (porte qualité, lampadaire v0 remis au contrat). Engine monte la scène de recette dans une démo du moteur, avec des boîtes de remplacement tant que les modèles manquent. |
| Q-E14 seuil de rupture | v1 : **un seul choc** (impulsion d'un contact, cumulée sur la durée de ce contact). Pas d'usure cumulée entre chocs (pas d'état de plus à répliquer). Un lampadaire heurté trois fois à 15 km/h ne casse pas. |
| Q-E15 morceaux | Corps dynamiques : collision avec les véhicules et les piétons. Un véhicule les pousse selon leur masse (fiche, répartie entre les morceaux). Le piéton pousse avec une force bornée (300 N) : un mât de 7 m reste presque en place, le piéton l'enjambe s'il fait moins de 0,35 m (marche) ou le contourne. Morceaux supprimés 60 s après la sortie de la vue. |
