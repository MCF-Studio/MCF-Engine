# E-15 — États de surface des véhicules (sale, usé, abîmé)

Demande d'Aroun (2026-12-05) : « des rvmat qui donnent un effet abîmé ou sali à un véhicule ». Dans Arma, un `.rvmat`
décrit un matériau et ses variantes d'état (propre, endommagé, détruit). Ici : un **matériau de véhicule à états
continus**, réglé par quelques nombres, sans dupliquer les textures de chaque modèle.

État : spec. Décisions prises par Engine. Code : après la spec, en trois étapes (S1 à S3).

## 1. Ce que voit le joueur

| État | Effet visible | Réglage |
|---|---|---|
| Saleté | poussière et boue, plus forte en bas de caisse, derrière les roues et sur les vitres arrière ; la pluie la lave peu à peu | `salete` 0 à 1 |
| Usure | peinture ternie, micro-rayures, rouille aux bords et aux bas de caisse (vieux véhicule, épave) | `usure` 0 à 1 |
| Dégâts par zone | rayures profondes, peinture écaillée, tôle enfoncée, phare cassé, vitre fêlée puis brisée | `degats[zone]` 0 à 1, 6 zones |

Zones : avant, arrière, gauche, droite, toit, dessous. Une zone est une boîte dans le repère du véhicule, déduite
des dimensions de la fiche (aucune donnée de plus à livrer par l'artiste en S1 et S2).

## 2. Décisions techniques

1. **Un matériau étendu** : `ExtendedMaterial<StandardMaterial, EtatSurface>` (WGSL), pas de remplacement du PBR de Bevy.
   Les textures du modèle (couleur, normales, ORM) restent celles du `.glb`.
2. **Projection triplanaire dans le repère du véhicule** pour la saleté, l'usure et les rayures : aucune exigence
   d'UV de plus sur les modèles livrés. Échelle fixe en mètres (texel constant d'un véhicule à l'autre).
3. **Masques procéduraux** : hauteur dans la caisse (bas = plus sale), distance aux roues (projections), cavités
   approchées par l'AO du modèle (canal R de l'ORM). Pas de peinture de masque par modèle en S1.
4. **Textures de détail partagées**, CC0 seulement, depuis la bibliothèque Poly Haven locale (règle d'Aroun : ne copier
   que ce qui sert) : 1 boue/poussière, 1 rouille, 1 rayures, 1 vitre fêlée. Résolution 1k, compressées (KTX2),
   chargées une fois pour tous les véhicules. Licence notée dans le registre des assets.
5. **Une instance de matériau par véhicule visible**, modifiée **seulement quand un état change** d'au moins 1/32
   (états quantifiés sur 5 bits). Jamais de `StandardMaterial` modifié à chaque image.
6. **Dégâts liés aux chocs** (S2) : l'énergie d'un contact de la caisse (`mcf_vehicule`, E-14) s'ajoute à la zone
   touchée. Courbe : `degats += energie / energie_ruine`, bornée à 1. `energie_ruine` par classe de fiche.
7. **Déformation** (S3) : déplacement des sommets dans le shader de sommets, par zone, borné à 12 cm, vers
   l'intérieur ; pièces détachables (pare-chocs, rétroviseurs) seulement avec E-5 (décor dynamique).

## 3. Modèle de permissions (qui décide quoi)

| Donnée | Qui l'écrit | Qui la lit |
|---|---|---|
| `salete`, `usure`, `degats[6]` d'un véhicule en jeu | **serveur seul** (chocs simulés côté serveur, lavage, réparation par un métier RP) | tous les clients proches (réseau) |
| Valeurs de départ d'un véhicule | fiche du véhicule (dépôt) ou base du serveur (véhicule possédé) | serveur |
| Réglage manuel | éditeur, mode conduite seulement (essai local, jamais envoyé à un serveur) | éditeur |

Un client ne peut ni nettoyer ni réparer un véhicule par un message : il envoie une intention (« laver »), le serveur
vérifie le lieu, l'argent et le métier, puis écrit l'état.

## 4. Menaces et mesures

| Menace | Mesure |
|---|---|
| Fiche ou carte piégée (valeurs hors bornes, NaN) | lecture stricte : chaque état borné à [0, 1], NaN refusé, `energie_ruine` > 0 et bornée |
| Client triché qui se déclare propre / réparé | états écrits par le serveur seul ; le client ignore toute valeur venue d'un autre client |
| Débit réseau (100 véhicules) | 8 octets par véhicule (5 bits par état), envoyés seulement au changement, aux joueurs proches |
| Coût GPU (ville dense, 50 véhicules à l'écran) | textures partagées, 4 lectures de texture de plus par fragment au plus, coût mesuré par passe (voir § 6) ; LOD 3 et plus : saleté seule |
| Texture tierce sans licence claire | CC0 seulement, registre mis à jour avant le commit |

Isolation entre clients : aucune donnée de compte ni de joueur dans cet état ; un véhicule n'expose que ses 8 nombres.

## 5. Étapes

| Étape | Contenu | Critère de fin |
|---|---|---|
| S1 | matériau étendu, saleté + usure, curseurs dans l'éditeur (mode conduite), lavage par la pluie | capture d'une même Aurex propre / sale / usée, sous soleil et sous pluie ; coût GPU mesuré |
| S2 | dégâts par zone (rayures, peinture écaillée, phares, vitres) reliés aux chocs d'E-14 ; état synchronisé par le serveur du jeu | choc avant contre un talus : avant abîmé, arrière intact ; même état sur deux clients |
| S3 | tôle enfoncée par zone, pièces détachables (avec E-5) | choc à 50 km/h : capot enfoncé visible, aucun trou dans la caisse |

## 6. Mesure demandée (honnête, même mauvaise)

Scène `demo_vehicule` : 1, 20 et 50 Aurex à l'écran, 1080p, états à 0 puis à 1. Relever le temps GPU de la passe
principale (diagnostics de rendu de Bevy) et la mémoire des textures. Dire la carte graphique et ce qui n'est pas
mesuré (portable, iGPU).

## 7. Hors champ

- Peinture personnalisée et autocollants (autre chantier, même matériau étendu plus tard).
- Saleté du personnage et des vêtements.
