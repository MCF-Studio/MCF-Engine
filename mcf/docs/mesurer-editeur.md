# Outil Mesurer et cotes de l'éditeur (lot S3)

Consigne C-2026-12-14-E9, lot S3 (décision de Boss, `pistes-sig-audit.md`). État : **S3 a, S3 b, S3 c codés** (PR séparées), sans essai à l'écran (exe unique après les routes, décision
d'Aroun du 14/12).

## But

- Un outil **Mesurer** (règle 📏 dans le bandeau, à côté de l'aimant) : clics = points d'une polyligne de mesure.
  L'éditeur affiche, en direct sous le curseur :
  - **distance** au sol (2D) et **distance suivant le terrain** (3D, échantillonnée) ;
  - **dénivelé** entre le premier et le dernier point, montée et descente cumulées, pente moyenne en % ;
  - **surface** du polygone fermé (dès 3 points), en m² et en ha.
- Des **cotes pendant un tracé** (route, ligne électrique, zone, rivière, grotte) : longueur du segment en cours et
  angle avec le segment précédent, près du curseur, dans le Plan et la 3D.
- **Saisie d'une longueur au clavier** pendant un tracé : taper un nombre puis Entrée pose le point suivant à cette
  distance, dans la direction du curseur.

## Décisions (Engine)

- **Mesure locale à l'éditeur** : rien dans la carte, rien dans le format, aucune annulation. Échap efface la
  mesure, double-clic la fige (elle reste affichée jusqu'au prochain clic de l'outil).
- Calcul en Rust pur dans `conception/mesure.rs` (fonctions pures + tests) : `f64`, aires par la formule du lacet
  (`mcf_geo::polygone::aire`), distance 3D par échantillons de 1 m sur le terrain dérivé (`terrain.hauteur`).
  Polygone qui se croise : surface affichée « invalide » (`polygone::est_simple`), pas de chiffre faux.
- Les points de mesure prennent l'aimant géométrique (S2) comme les outils de tracé.
- Unités : m sous 1 km, sinon km avec 2 décimales ; m² sous 1 ha, sinon ha avec 2 décimales ; pente en %.
- Saisie clavier : champ numérique borné (0,05 m à 10 000 m), accepte la virgule et le point ; une valeur
  invalide est refusée avec un message, jamais tronquée en silence. Le champ prend le clavier seulement pendant un
  tracé avec au moins un point posé (les raccourcis restent libres sinon).
- Pendant un tracé avec au moins un point posé, les touches 1 à 8 ne changent plus d'étape : elles écrivent la longueur.
  Entrée pose le point quand une longueur est tapée (sinon elle termine le tracé, comme avant) ; Retour arrière corrige la
  saisie, Échap l'efface. La saisie marche aussi avec l'outil Mesurer.
- Cotes : texte egui posé sur la vue (même méthode que le rectangle de sélection, `dessiner_rectangle`), pas de
  maillage ; coût nul hors d'un tracé.

## Permissions et menaces

- Qui voit quoi : état local à la session de l'éditeur, jamais écrit, jamais envoyé (ni carte, ni réseau, ni pont
  distant).
- Menace : saisie clavier qui pose un point hors de la carte ou des points confondus. Mesure : le point calculé
  passe par la même porte que le clic (`manifeste.contient`, écart minimal) ; refus avec message (test).
- Menace : coût par image d'une longue mesure en 3D (échantillons sur le terrain). Mesure : échantillonnage borné
  (au plus 20 000 échantillons, pas agrandi au-delà) ; recalcul seulement quand un point ou le curseur bouge.
- Aucune nouvelle entrée de fichier.

## Étapes

| Étape | Contenu | Preuve |
|---|---|---|
| S3 a | `mesure.rs` (distance 2D et 3D, dénivelé, montée / descente, pente, surface, formats) + outil Mesurer, affichage | tests purs (carré connu, pente connue, polygone croisé, bornes) ; CI verte ; capture |
| S3 b | cotes pendant un tracé (longueur, angle) | tests de l'angle et du format ; CI verte ; capture |
| S3 c | saisie d'une longueur au clavier pendant un tracé | tests de la saisie (virgule, bornes, refus) ; CI verte ; essai court |

## Ce qui n'est pas vérifié

- Écrit par lecture du code de `main` (1ccfcd913), sans build ni essai.
