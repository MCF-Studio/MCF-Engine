
## Découpage de F2 (Engine, 2026-12-12)

- **F2 a** (fait) : `mcf_monde::fondations` : `sol_batiment` (même règle que le rendu et les collisions) et `jupe`
  (géométrie pure, 8 tests : pente de 15 %, coupe à 12 m, sens des triangles, entrées piégées, plafond).
- **F2 b** : déblai dérivé dans `mcf_carte::relief`, après le terrassement des routes. Le terrain final dépend de
  `mcf_carte` seulement (`Derive::terrain`) : la règle du sol (`sol_batiment`) passe donc dans `mcf_carte`, et
  `mcf_monde::fondations` la réexporte (une seule source). Points durs :
  - `y0` se calcule sur le terrain **d'avant** le déblai (sinon le bâtiment s'enfonce de 5 cm à chaque calcul) :
    `Derive` garde `y0` par bâtiment avec fondation, et le rendu et les collisions lisent ce `y0`, pas le terrain ;
  - déblai = `h = min(h, y0 − 0,05 + d × pente)`, `d` = distance hors de l'empreinte (0 dedans), portée ≤ 12 m :
    il ne fait que creuser, donc il agit seulement côté amont ;
  - mise à jour partielle (`terrain_final_partiel`) : un bâtiment avec fondation ajouté, déplacé ou retiré marque
    les blocs de terrain de son empreinte élargie (ancienne et nouvelle position).
- **F2 c** : rendu (un maillage de béton par bâtiment) et collisions de la jupe.
