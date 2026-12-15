# Brouillon (session Nature → Engine) — « Clients du streaming : végétation »

Statut : **brouillon à proposer à Engine**, pour la section de `mcf/docs/streaming-bati.md` (Engine, après le
branchement du bâti, consigne C-2026-12-15-E3). Rien n'est codé. Le texte ci-dessous suppose l'interface décrite
dans `vegetation.md` § 11 : `mcf_monde::flux` = `Index` en chunks de 128 m + `Flux` avec hystérésis, budget donné
par l'hôte, générique sur la clé. Si l'interface finale d'Engine change, ce brouillon suit l'interface, pas l'inverse.

## Clients du streaming : végétation

### Principe
- Un seul système de chunks : celui du bâti (`mcf_monde::flux`). La végétation est un **client** de plus, avec sa
  propre clé et son propre budget. Pas de second index, pas de second ordonnanceur.
- Clé : `CleVegetation { chunk: (i32, i32), couche: Couche }`, `couche` ∈ {Arbres, Buissons, Herbe}. Une cellule
  de génération de 64 m (`mcf_vegetation`) = un quart de chunk : un chunk de 128 m regroupe 4 cellules.
- La génération reste **déterministe** (graine de la carte + coordonnées de cellule) : un chunk qui sort puis
  revient redonne les mêmes plantes. Aucun état à garder entre deux entrées.

### Distances (proposition, à valider par les bancs d'essai)
| Couche | Entrée | Sortie (hystérésis) | LOD |
|---|---|---|---|
| Arbres | 1 200 m | 1 300 m | LOD0 < 80 m, LOD1 < 300 m, imposteur au-delà |
| Buissons | 300 m | 340 m | LOD0 < 60 m, LOD1 au-delà |
| Herbe | 120 m | 140 m | un seul niveau, fondu de densité 80 → 120 m |

Les distances viennent de `mcf/docs/rendu-lod-objets.md` (budgets mid poly). Les chiffres ci-dessus sont des
valeurs de départ, pas des mesures.

### Travail par chunk
1. Entrée : tâche de fond (`AsyncComputeTaskPool`) qui tire les plantes des 4 cellules (densité peinte, biomes,
   neige d'altitude, routes et bâtiments écartés) → liste `(modèle, transform)` bornée.
2. Fin de tâche : un lot d'instances par (modèle, LOD) et par chunk. Même chemin d'instanciation que le bâti.
3. Sortie : on retire les lots du chunk. Une tâche encore en cours est abandonnée (résultat ignoré).

### Budgets donnés par l'hôte
- Nombre de tâches de génération en vol (proposition : 2 pour l'éditeur, 4 pour le jeu).
- Plafond d'instances par chunk et par couche (ex. 2 000 arbres, 8 000 buissons, 40 000 brins d'herbe en lots).
- Ordre : distance au joueur d'abord, couche Arbres avant Buissons avant Herbe.

### Collisions (serveur et client)
- Seuls les arbres ont une collision (cylindre du tronc), par chunk, dans le rayon de physique de l'hôte. Même
  tirage déterministe que le rendu : le serveur n'a pas besoin du rendu.

### Éditeur
- L'aperçu actuel (160 m, 4 000 plantes, `conception/nature.rs`) est retiré quand ce client est branché.
- Un coup de pinceau marque **sales** les chunks touchés (bornes du pinceau) : `Flux` les régénère sans attendre
  la sortie. Coût visé : une forêt de 1 km² visible en moins d'une seconde après le geste.

### Menaces
- Densité peinte hors bornes ou carte trafiquée : plafond d'instances par chunk (ci-dessus), tirage borné ; un
  chunk au plafond se coupe et le dit dans les journaux, sans planter.
- Modèle absent du catalogue : plante ignorée, compteur d'erreurs, pas de chargement de chemin venu de la carte.

### Questions pour Engine
1. La clé générique de `Flux` accepte-t-elle une couche en plus du chunk, ou faut-il un `Flux` par couche ?
2. L'hystérésis et les distances sont-elles par client (souhaité) ou communes ?
3. Le chemin d'instanciation du bâti accepte-t-il des lots de 40 000 instances (herbe) sans copie par image ?
