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
   coulissante `move_axis`, `travel_m`). **Ce nom est le contrat.** Alias accepté à la lecture (livraisons du
   Character Studio, maisons Panics, 2026-12-10) : `type: "rotation"` + `axe` + `angle_ouvert_deg`,
   `type: "translation"` + `axe` + `course_m`, `axe` = lettre ou vecteur `[x, y, z]` de Blender (normalisé). Si les
   deux formes sont présentes, le contrat gagne. Sans `-col` sous elle, la porte n'a pas de collision et E ne la
   trouve pas (`porte_proche` cherche dans les collisions). Classement d'un `-col` (règle B, Boss, 2026-12-10) :
   mobile s'il est sous une porte animable, ouvrant aussi si son nom contient door / shutter / porte / volet, sinon
   fixe (`mcf-monde.md`). Touche d'interaction **E** près de la poignée : ouvrir / fermer, animation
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

## Décisions d'Engine — réponses aux questions de Game (doc 21 du jeu, § 7), 2026-12-05

| Question | Décision |
|---|---|
| Q-E1 `SOCK_PORTE_*` | Le socket est **sur la caisse** : face extérieure de la porte, à hauteur de poignée (5 cm sous la surface au plus). Le moteur calcule le point d'arrêt du piéton : socket décalé vers l'extérieur (axe latéral du véhicule) jusqu'à une capsule libre, plus 5 cm, posé au sol. Pas de second socket. L'Aurex (socket dans la caisse, B-10) est à corriger côté asset (chantier G-2). |
| Q-E2 porte → siège | Champ explicite de la fiche `.vehicule.json` : `"portes": { "G_1": ["CONDUCTEUR"], "D_1": ["SIEGE_1"] }`. Validé : chaque porte et chaque siège cité existe, sinon fiche refusée. Champ absent : règle par défaut : `G_1` → conducteur, chaque autre porte → toutes les places passagers (le jeu prend la place libre), `G_1` seule → toutes les places. Correction du 2026-12-05 (Game) : le passager de l'Aurex est `SIEGE_2`, une règle « D_1 → SIEGE_1 » ne le trouvait pas. Code : `mcf_vehicule::Fiche::portes`, `Fiche::portes_resolues` (sockets cités et existants, chaque place desservie, sinon erreur). |
| Q-E3 pas rejouable | **Oui, exigence.** `pas(état, commande, &décor, dt) -> état` est une fonction pure : elle lit le décor (requêtes de forme : lancer de capsule, recouvrement) et n'avance aucun monde physique. Les corps dynamiques comptent par leur forme à l'instant lu. Si `avian3d` est retenu, on prend ses requêtes spatiales, pas son solveur, pour le personnage. |
| Q-E4 interface | **Oui.** E-6 livre une crate `mcf_personnage` avec cette forme. `rtl_noyau::marche` devient une couche mince ; le jeu garde `Commande`. |
| Q-E5 pente | Paramètre `pente_max_deg` de la config du contrôleur, borné à 30-60°. Défaut **45°** (réalisme, jeu RTL). Le paintball peut régler 50°. |
| Q-E6 trous du sol | **Repris par le moteur.** Les trous (ADR-008 du jeu) deviennent une donnée de `mcf_monde` (E-2 étape 2), lue par le contrôleur. Le jeu garde son `MondeCollision` jusqu'à la livraison d'E-6, puis le retire. |
| Q-E7 lecture au serveur | Le serveur **ne lit pas les GLB** pour les collisions. Les collisions sont précalculées hors ligne (`mcf_monde`) dans un format binaire borné (formes simples + maillages `-col`), listées dans un manifeste avec SHA-256. Bornes du précalcul (outil, fichiers non fiables) : 64 Mo par GLB, 1 M de triangles de collision, valeurs finies, extensions inconnues refusées. |
| Q-E8 décor par zone | `mcf_monde` charge au serveur les tuiles de collision autour de chaque joueur : rayon 400 m + 4 s × vitesse (véhicules rapides), union des joueurs, compteur de références, hystérésis 10 %. |
| Q-E9 vantail contre joueur | Le vantail **s'arrête** au contact et reprend quand la place est libre. Il ne pousse jamais un joueur et ne passe jamais à travers (anti-blocage et anti-nuisance). |
| Q-E10 véhicule et réseau | Véhicule du conducteur local : **prédit** par le client (même code, réconcilié par l'instantané complet `EtatDynamique`, PR #79). Véhicules des autres : interpolés. Entre la demande d'entrée et la réponse : le client joue la marche jusqu'au point d'arrêt et le début du clip ; aucune commande de conduite n'est envoyée avant la confirmation. Refus : clip interrompu, retour au piéton près de la porte. |
| Q-E11 sortie | **Clip « Exiting Car » fourni** (Mixamo, avec les clips du jeu, par tool character). Clip joué à l'envers refusé : défaut visible (appuis et transfert de poids faux). |
| Q-E12 accroupi | **Oui**, dans l'interface v1 : hauteur de capsule variable (1,8 → 1,2 m). Retour debout refusé sous un plafond bas. Code après le critère de base d'E-6. |
| Q-E13 bâtiment d'essai | **Fourni par le jeu** (asset du jeu, porte qualité `blender-asset-modeling`) : un étage, un escalier, deux portes dont une verrouillable. Engine garde des boîtes de remplacement pour ses tests unitaires. |

## IK des pieds en jeu (note du 2026-12-05, reprise du Studio)

Les clips reciblés par le Character Studio portent une piste `contacts_pieds` par pied (extras glTF
`animations[i].extras.contacts_pieds`, format dans `docs/SCHEMA.md` du Studio). Le Studio met la semelle à la hauteur
de la source sur les contacts (écart ≤ 0,5 cm), mais **il ne bloque pas le pied** : la source Mixamo glisse elle-même
pendant ses appuis (10 à 13 cm par appui en course, jusqu'à 113 cm sur « Firing Rifle »), et le pied Mixamo est environ
3 fois plus long que le nôtre (bassin plus bas de 3,7 à 5,4 cm en course). Mesures : session tool character,
2026-12-05 (pistes A, C ; C retenue).

E-6 fait donc en jeu : IK à deux os sur le vrai sol (pente, marche), **pied bloqué à sa position pendant chaque
contact** (fin du glissement), bassin ajusté avec lissage. Critère : glissement du pied d'appui ≤ 1 cm par appui sur
les clips du jeu, sans à-coup à l'entrée ou à la sortie d'un contact.
