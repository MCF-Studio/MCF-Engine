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

Précisions du lecteur (`mcf_destruction::fiche`, C-2026-12-19-F1, 2026-12-19). Elles ne changent aucune fiche
valide déjà écrite :

- **Champs obligatoires** : `version`, `classe`, `materiau` pour toutes les classes. `masse_kg`, `reapparition_s`,
  `degats_vehicule` pour `cassable` et `mobile` ; facultatifs pour `fixe` (un bâtiment n'en a pas besoin), mais
  vérifiés s'ils sont présents. `seuil_rupture_ns` : obligatoire pour `cassable`, refusé pour les autres classes.
- **Morceaux** : noms `MORCEAU_<n>`, `n` de 1 à 32, sans zéro devant, sans double. 32 morceaux au plus par objet
  (l'état réseau tient les morceaux détachés sur 32 bits).
- **Refus** : fichier de plus de 16 Kio, champ inconnu, champ en double, type faux, nombre hors bornes, racine qui
  n'est pas un objet JSON, version autre que 1. La fiche est refusée en entier, avec le champ en cause dans le
  message. Une fiche présente mais fausse n'est jamais remplacée par `fixe` en silence.
- **Champ facultatif `lumiere`** (décision de Boss, 2026-12-19), pour toutes les classes :

```json
"lumiere": { "lumens": 9000, "portee_m": 30, "demi_angle_rad": 1.0, "chaude": false }
```

  `lumens` : flux envoyé, 100 à 200 000 lm (dans le cône pour un spot). `portee_m` : 1 à 150 m. `demi_angle_rad` :
  demi-angle extérieur du cône, 0,05 à π/2 rad ; absent = lumière ponctuelle (globe). `chaude` : facultatif, `false`
  par défaut (LED froide), `true` = sodium ou ampoule. La place et l'axe de la lampe viennent du modèle
  (`SOCK_LUMIERE`), pas de la fiche. Les mêmes réglages servent à chaque `SOCK_LUMIERE` du modèle. Sans champ
  `lumiere`, le moteur prend les valeurs par défaut de la table des lampadaires de la bibliothèque (une seule
  source pour l'éditeur et le jeu).

Précisions du lecteur de modèle (`mcf_destruction::definition`, C-2026-12-19-F1, 2026-12-19). Le `.glb` est un
fichier non fiable, comme la fiche. Le moteur vérifie la fiche et le modèle **ensemble** :

- **Pièce d'un nœud** : son nom (`SOCLE`, `MORCEAU_<n>`, ou ces noms suivis de `-col` / `-colonly`), sinon son
  ancêtre le plus proche qui est une pièce. Le `-col` d'un morceau est donc `MORCEAU_<n>-col`, ou un `-col` de nom
  libre rangé sous `MORCEAU_<n>`. Un nœud hors de toute pièce appartient à l'objet entier.
- Une pièce n'est jamais sous une autre pièce. Un nom de pièce n'est porté que par un seul nœud.
- Un nœud dont le nom commence par `MORCEAU_` doit être un nom valide : `MORCEAU_1.001` (doublon de Blender) et
  `MORCEAU_1_LOD1` sont refusés. Le LOD fait main d'un morceau n'est pas encore décrit par ce contrat.
- **Les pièces ne comptent que pour `cassable`.** Un objet `mobile` bouge en entier. Pour `fixe`, les `-col` ne sont
  pas lus par ce lecteur (la collision fixe est celle du monde).
- **Mêmes morceaux dans la fiche et dans le modèle**, ni plus ni moins.
- **Un `-col` par pièce** : objet entier (obligatoire pour `cassable` et `mobile`), chaque morceau (obligatoire),
  socle (facultatif : sans lui, rien ne reste en collision après la rupture).
- **Hauteur du `SOCLE` (décision de Boss, 2026-12-19)** : la hauteur est celle de la boîte du `SOCLE-col`, mesurée
  sur l'axe Y du monde, objet posé (échelle et rotation comprises).
  - **0,5 m au plus** : le socle n'est pas un obstacle pour la caisse d'un véhicule. Après la rupture, le véhicule
    passe et ne s'arrête pas. La boîte du socle reste une collision pour le piéton.
  - **Plus de 0,5 m** : le socle est un obstacle fixe. Après la rupture, le véhicule s'arrête contre lui.
  - Règle pour le modélisateur : un objet qu'un véhicule renverse sans s'arrêter (lampadaire, panneau, borne) a un
    socle de 0,5 m au plus. Raison : pour la caisse, un obstacle est un plan ; un socle bas arrête le véhicule
    comme un mur (`destruction.md` § 4.2).
- **Un `-col` est une boîte au lot 1.** Le moteur vérifie que le maillage est convexe (64 sommets différents au
  plus) et mesure sa boîte **sur les axes du nœud `-col`**. Orienter ce nœud le long de la pièce donne une boîte
  serrée. Côté de la boîte : de 1 cm à 50 m.
- **Masse d'un morceau** : `masse_kg` de la fiche, partagée selon le volume des boîtes des morceaux et du socle
  (0,1 kg au moins). Sans morceau, l'objet part entier avec `masse_kg`. Un objet posé à une autre échelle : la
  masse d'une pièce suit le volume (× échelle³).
- **Pièce couchée et véhicules** : une pièce endormie est un obstacle pour la caisse d'un véhicule, qui la pousse.
  La caisse touche seulement une pièce plus haute que le bas de caisse (0,9 × le rayon de roue). Une pièce plus
  basse, une fois couchée, ne touche pas la caisse : le véhicule passe dessus sans effet (limite du lot 1).
- **Lampes** : nœuds `SOCK_LUMIERE` ou `SOCK_LUMIERE_<suffixe>`, noms différents, 8 au plus. Le faisceau part vers
  −Z du nœud. La lampe suit la pièce qui porte le socket. Une fiche avec `lumiere` et un modèle sans socket : refus.
- Modèle d'un objet `cassable` ou `mobile` : 2 000 nœuds au plus.
- **Refus** : modèle illisible ou incohérent avec la fiche = définition refusée en entier. Le message donne le
  modèle et la pièce (`modèle « abri.glb » : pièce « MORCEAU_2 » : maillage de collision -col absent`). L'objet est
  alors `fixe`, avec un avertissement.

### Panneau cassable d'un bâtiment (vitrine) — extension décidée par Boss le 2026-12-19

Une vitrine est une pièce d'un bâtiment, pas un objet posé. Elle n'a pas de fiche à elle.

- Un nœud du `.glb` du bâtiment est un **panneau cassable** s'il porte l'extra glTF `mcf_cassable` :
  `{ "materiau": "verre", "seuil_rupture_ns": <N·s> }`. Mêmes bornes et même validation stricte que la fiche.
- Un nœud par panneau. Le cadre est une pièce à part, avec son `-col` fixe.
- Le moteur sort le panneau de l'index fixe des collisions et le liste à part (`Monde::panneaux()`), comme les
  portes : une boîte orientée par panneau, identité = (`Id` du bâtiment, indice du nœud), nombre plafonné.
- États : `Intact` (solide), `Ouvert` (pas de collision). Le serveur décide.
- **Sans l'extra, la règle « vitres = murs » reste entière** : aucun modèle déjà livré ne change.

Contrat codé à l'étape 8 du lot 1 (`mcf_monde::glb`, `mcf_destruction::vitrine` ; détail dans `destruction.md`
§ 4.4) :

- **Extra** : un objet JSON avec deux champs exacts, `materiau` (`"verre"`) et `seuil_rupture_ns` (nombre fini, de
  100 à 200 000 N·s). Champ en plus, champ absent, autre type : le panneau est refusé.
- **Collision du panneau** : les nœuds `-col` et les vitres placés **sous** le nœud du panneau. Leur boîte, mesurée
  sur les axes du nœud, est la boîte du panneau. Un panneau sans `-col` ni vitre sous son nœud est refusé : son
  maillage visuel seul ne suffit pas.
- **Taille** : les deux grands côtés de 0,05 m à 6 m, épaisseur de 0,3 m au plus. Une vitre plane (épaisseur nulle)
  reçoit une épaisseur de 0,02 m.
- **Place dans l'arbre** : pas une porte animable, pas sous une porte, pas sous un autre panneau. Le modèle garde
  au moins un `-col` fixe hors des panneaux (le cadre). Sinon tous ses panneaux sont refusés (codé à l'étape 9a :
  une vitre ou un `-col` de porte ne compte pas comme `-col` fixe).
- **Nombre** : 64 panneaux par modèle, 100 000 par monde. Les premiers du parcours sont gardés.
- **Un panneau refusé reste un mur**, avec un avis (nœud, raison) : `Monde::panneaux_refuses()`.
- **Option** : le monde liste les panneaux seulement avec `Options::panneaux_cassables` (faux par défaut). Le
  serveur et les clients prennent la même valeur. Sans l'option, les panneaux sont des murs fixes.
- **Pas de morceau** : le panneau ouvert disparaît. Les éclats sont un effet du client, sans collision.

## 3. Moteur

- **Physique de corps rigides** pour ces objets : `avian3d` (MIT / Apache-2.0, conçu pour Bevy), sous réserve de
  compatibilité avec Bevy 0.20.1 (redirection `[patch.crates-io]`, sinon deux ECS) et de `cargo deny`. Sinon : corps
  rigides simples maison (boîte / capsule / convexe, sans articulations), suffisants pour ce besoin.
  Les véhicules et navires gardent leur dynamique propre ; l'échange d'impulsion se fait au contact.
- Objets au repos = **données de la carte**, sans entité physique active (coût nul sur 32 km). Une entité dynamique
  n'est créée qu'au réveil (choc proche d'un joueur ou d'un véhicule).
- Budget : 64 objets dynamiques réveillés par joueur au plus, sommeil après 2 s immobile, morceaux supprimés après
  60 s hors de vue ; au-delà du budget, les plus anciens se figent.
  **Corrigé par Boss le 2026-12-19 (lot 1, `mcf_destruction::corps`)** : une pièce n'est jamais supprimée par le
  budget ni par le temps. Elle part seulement par `remettre(id)`. Au-delà du budget (64 par véhicule auteur, 1 024
  pour le serveur), le corps éveillé le plus ancien presque au repos est endormi sur place (un appui, et 3 coins
  portés au moins ou des vitesses sous les seuils du sommeil ; un corps qui pivote sur un coin n'est pas choisi).
  Sans un tel corps, le budget déborde jusqu'à 2 × sa valeur ; au-delà, le plus ancien est endormi même en l'air,
  et le cas est compté (`destruction.md` § 4.3).
- **Pièces détachées (lot 1)** : boîtes pleines simulées par le serveur, 4 sous-pas par pas fixe, sans contact
  entre deux pièces. La pose d'une pièce est la pose du repère du modèle de l'objet, porté par la pièce : le rendu
  applique « pose × placement⁻¹ » au nœud `MORCEAU_<n>`. Une pièce endormie est un obstacle des véhicules, avec une
  impulsion maximale de « masse × 4 m/s » par pas fixe ; l'identifiant de son plan est le mélange SplitMix64 de
  l'`Id` de l'objet et du numéro de la pièce (`identifiant_plan`), le même sur le serveur et sur le client.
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
| Q-E11 zone déchargée | L'état des objets modifiés (cassé, position, orientation) est gardé dans une table du serveur et rendu au rechargement de la tuile. Un objet en mouvement est mis en sommeil à sa dernière position. Table bornée à 20 000 entrées ; au-delà, les plus anciennes reviennent à l'état de la carte. Au redémarrage, tout revient (décision d'Aroun, G-35 du jeu). **Corrigé par Boss le 2026-12-19** : table pleine, toute nouvelle rupture est refusée (l'objet se comporte comme `fixe`), avec un avertissement au journal et un compteur. Aucune entrée ne revient seule à l'état de la carte : seulement par `remettre(id)`, place libre vérifiée (`destruction.md` § 4.3). |
| Q-E12 budget | Un objet réveillé compte **une fois**, attribué au joueur qui l'a réveillé. Budget global du serveur en plus : 1 024 corps réveillés. Un objet **n'est jamais figé en l'air** (défaut visible) : on endort d'abord les objets posés et lents les plus anciens, les morceaux hors de vue sont supprimés en premier, un objet en vol finit sa chute. L'état endormi est répliqué comme un sommeil normal. **Corrigé par Boss le 2026-12-19** : aucun morceau n'est supprimé, même hors de vue ; budget par véhicule auteur ; règle complète au § 3 et dans `destruction.md` § 4.3. |
| Q-E13 scène de recette | Modèles **fournis par le jeu** (porte qualité, lampadaire v0 remis au contrat). Engine monte la scène de recette dans une démo du moteur, avec des boîtes de remplacement tant que les modèles manquent. |
| Q-E14 seuil de rupture | v1 : **un seul choc** (impulsion d'un contact, cumulée sur la durée de ce contact). Pas d'usure cumulée entre chocs (pas d'état de plus à répliquer). Un lampadaire heurté trois fois à 15 km/h ne casse pas. |
| Q-E15 morceaux | Corps dynamiques : collision avec les véhicules et les piétons. Un véhicule les pousse selon leur masse (fiche, répartie entre les morceaux). Le piéton pousse avec une force bornée (300 N) : un mât de 7 m reste presque en place, le piéton l'enjambe s'il fait moins de 0,35 m (marche) ou le contourne. Morceaux supprimés 60 s après la sortie de la vue. **Corrigé par Boss le 2026-12-19** : un morceau part seulement par `remettre(id)`. Lot 1 : un morceau endormi est un obstacle des véhicules (impulsion maximale « masse × 4 m/s ») ; un morceau éveillé ne touche pas encore les véhicules ni les piétons. |
