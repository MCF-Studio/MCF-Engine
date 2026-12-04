# Marquages routiers nets à proximité — 2026-12-04

## Défaut reproduit

Signalement : lignes et marquages dégradés même juste devant la caméra ; augmenter les distances
d’affichage ne corrige pas leur qualité. La lecture de la vue du jeu a été suivie d’une reproduction
dans une instance séparée, sur une carte de contrôle. La carte de travail de l’utilisateur n’a pas
été modifiée ni enregistrée par cette vérification.

Le dessin est vectoriel dans le matériau du terrain. Les traits font 12 cm de large ; leur précision
ne dépend pas de la grille de peinture manuelle. L’ancien shader recevait un scalaire : la plus grande
longueur des deux dérivées de position au sol. À angle rasant, un pixel peut être très long dans l’axe
de la route mais étroit dans sa largeur. Appliquer ce grand rayon à tous les bords dilue les traits
proches, avec des halos et des pointes visibles le long des triangles des pointillés.

## Correction limitée

`mcf_meteo/src/routes_peintes.wesl` reçoit les deux dérivées vectorielles de position. Pour une normale
de bord `n`, la demi-largeur de filtrage devient :

```text
aa = clamp(0,5 × (abs(dot(n, dpdx(position))) + abs(dot(n, dpdy(position)))), 0,001 m, 0,5 m)
```

La longueur du pixel parallèle au trait ne floute plus sa largeur. Les dérivées sont calculées dans
les fragments appelants, hors des branches et de la boucle sur les triangles, puis projetées sur les
normales déjà précalculées côté CPU. Les appels du matériau météo 3D et du Plan sont mis à jour ensemble.
Le plafond de 50 cm reste compatible avec la marge de l’index spatial existant. Les distances
d’affichage, la largeur physique des lignes, les données de carte et les collisions ne changent pas.

## Vérification réalisée

- Carte neuve créée par l’exemple existant :
  `cargo run -p mcf_carte --example mesurer_routes_peintes -- target/validation-route-proche`.
  Terrain plat de 8 192 m, route courbe de 302 points de forme.
- Deux exécutables avant/après, mêmes assets et même carte ; pilotage MCP local en lecture seule,
  avec profil utilisateur isolé. `BEVY_ASSET_ROOT` pointe vers `mcf/crates/mcf_editor` pour le lancement
  direct de l’exécutable (Cargo règle normalement la racine des assets).
- Vue 3D : cible `[0, 0]`, distance 25 m, lacet −140,5°, tangage 4° (œil à environ 1,74 m),
  capture sans réduction de 920 × 765 pixels. **Avant : rives floues et pointes sur les tirets ; après :
  rives nettes et pointillés réguliers.** Les captures utilisent les mêmes distances de rendu.
- Vue Plan : même cible, 0,05 m par pixel ; chaussée et traits affichés correctement après correction.
- Captures locales : `mcf/target/routes-proches-avant.png`, `routes-proches-apres.png`,
  `routes-plan-avant.png`, `routes-plan-apres.png` (artefacts non versionnés).
- GPU : RTX 3060 Ti, Vulkan. Aucune erreur de compilation/validation des shaders des deux vues ;
  avertissement Vulkan historique de la couche TikTok absente, sans rapport avec ce correctif.
- Build de l’éditeur `dev,remote`, clippy tous targets `-D warnings` et format réussis.
- Build autonome sans liaison dynamique (`--features remote`) réussi. Installation locale remplacée après
  vérification SHA-256 ; ancien exécutable conservé dans
  `G:\MCF-Engine-exe\mcf\crates\mcf_editor\MCF Engine avant compteur et marquages 2026-12-04-175329.exe`.
  Nouveau binaire : SHA-256 `222BDF2E414D3C62E118083B18696135B8FC8A260A07788545CF7F965CDEDEC5`.
  Consultation `--temps` vérifiée sur l’exécutable installé dans le profil isolé.

## Limites et retour arrière

La netteté a été vérifiée sur une scène de contrôle ; l’ancienne session ouverte conserve son shader
jusqu’au redémarrage avec le nouvel exécutable. Les traits qui deviennent réellement plus petits
qu’un pixel restent filtrés. La météo, les angles extrêmes et tous les tronçons de la carte réelle
n’ont pas fait l’objet d’une campagne exhaustive. Le coût GPU avant/après n’a pas été mesuré : ce
changement corrige un défaut visuel et ne revendique pas de gain de FPS.

Retour arrière : rétablir ensemble `routes_peintes.wesl`, son appel dans `materiau_meteo.wesl` et
celui de `mcf_editor/src/conception/plan_peint.wesl`, puis reconstruire l’éditeur. Les cartes n’ont
besoin d’aucune migration.
