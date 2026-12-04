# Personnage jouable — contrôleur, bâtiments, portes, véhicules, caméras

État : **décidé, pas encore codé** (2026-12-05). Remontée d'Aroun : dans les bâtiments, le personnage rentre parfois
dans le sol, ne peut pas ouvrir les portes et passe à travers. Demandes : monter et descendre d'un véhicule, vue à
la 3e et à la 1re personne.

## 1. Diagnostic de la promenade actuelle (`mcf_editor/src/conception/promenade.rs`)

La promenade de l'éditeur est un **prototype 2D**, pas un contrôleur de personnage :

| Symptôme | Cause dans le code |
|---|---|
| Le personnage rentre dans le sol | Les pieds se posent **seulement sur le terrain** (`hauteur_pieds`). Les planchers, perrons, marches et étages des bâtiments (`*_Shell-col`) ne sont jamais lus : un plancher plus haut que le terrain met les pieds sous le sol visible. |
| On passe à travers les portes | Les murs sont une **coupe horizontale** des maillages `-col` à hauteur de hanche ; les ouvrants (`door`, `porte`, `shutter`, `volet`) sont **exclus** de cette coupe (`ouvrant`). Rien ne les remplace : pas de collision de porte. |
| On ne peut pas ouvrir les portes | Aucune interaction : les extras des portes (`hinge_axis`, `open_angle_deg`, `*_Handle`) ne sont pas lus par le moteur. |
| Pas d'étage | Une coupe à une seule hauteur ne connaît ni escalier ni étage. |

Conclusion : ce n'est pas un réglage. Il faut un vrai contrôleur 3D, partagé par l'éditeur et le jeu.

## 2. Ce que le moteur fournit (nouvelle brique, crate `mcf_personnage` ou dans `mcf_physique`)

1. **Contrôleur cinématique en capsule** (rayon 0,3 m, hauteur 1,8 m), « collide and slide » contre :
   le terrain, les `*_Shell-col` des bâtiments (murs, planchers, marches, comptoirs), les `-col` du décor, les portes.
   Marches jusqu'à 0,35 m, pentes jusqu'à 45°, gravité, chute, saut simple. Même code au serveur (sans rendu).
   Base physique : la même que le décor destructible (`objets-dynamiques.md`, `avian3d` à évaluer, sinon maison).
2. **Portes** : lues depuis les extras du glTF (convention de `blender-asset-modeling` : origine sur la charnière,
   `hinge_axis`, `open_angle_deg`, enfant `-col`, vide `*_Handle` ; rideau `open_mode="roll"`, `open_scale` ;
   coulissante `move_axis`, `travel_m`). Touche d'interaction **E** près de la poignée : ouvrir / fermer, animation
   0,4 s, la collision suit le vantail. Verrou possible (propriétaire, clé : règle du jeu). État répliqué par le serveur.
3. **Monter / descendre d'un véhicule** : touche **F** près d'une porte (`SOCK_PORTE_<G|D>_<n>`), marche jusqu'au
   socket, animation d'entrée (clip Mixamo « Entering Car » du jeu), personnage attaché à `SOCK_SIEGE_CONDUCTEUR`
   ou `SOCK_SIEGE_<n>`, commandes passées au véhicule ; sortie côté porte, repli sur un point libre si la porte est
   bloquée. Moto : `SOCK_GUIDON`, enjambement. Le serveur valide (véhicule verrouillé, place libre).
4. **Caméras 3e et 1re personne**, touche **V** pour basculer (à pied et en véhicule) :
   - 3e personne : bras de caméra avec recul anti-mur (lancer de sphère), épaule réglable, distance à la molette ;
   - 1re personne : caméra à la tête (os `mixamorig:Head`), corps visible sans la tête (pas de tête dans l'écran),
     en véhicule : vue conducteur depuis `SOCK_SIEGE_CONDUCTEUR` + hauteur des yeux, volant et tableau de bord visibles.

## 3. Ordre de travail (Engine)

1. Base physique (évaluation `avian3d`, partagée avec le décor destructible).
2. Contrôleur capsule sur terrain + `*_Shell-col` : critère = entrer dans un bâtiment visitable, monter à l'étage,
   ressortir, sans jamais passer sous un plancher (essai à l'écran + test automatique sur un bâtiment de référence).
3. Portes : ouvrir, fermer, collision du vantail.
4. Caméras 3e / 1re personne.
5. Monter / descendre (voiture, puis moto), avec les clips du jeu.
6. La promenade de l'éditeur passe sur ce contrôleur ; le prototype 2D est retiré.

## 4. Permissions et menaces (résumé)

- Le serveur décide : position finale du personnage, état des portes, entrée dans un véhicule. Le client prédit.
- Menaces : téléportation par un client (vitesse et collisions vérifiées au serveur) ; porte verrouillée forcée
  (état serveur seulement) ; extras de glTF piégés (angles et courses bornés, valeurs finies, sinon porte ignorée).
