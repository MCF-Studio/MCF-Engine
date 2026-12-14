# Contrôle de la carte (lot S4)

Consigne C-2026-12-14-E9, lot S4 (décision de Boss, `pistes-sig-audit.md` § 3.6). État : **spec**. Une PR par étape.

## But

Un panneau **Contrôle** liste les problèmes de la carte (erreur, avertissement, info), pour la vue, la sélection ou
la carte entière. Un clic sur une ligne place la caméra sur le problème et le sélectionne. **Aucune correction
automatique** dans ce lot : le contrôle montre, l'auteur corrige.

## Règles

| Règle | Gravité | Source |
|---|---|---|
| Bâtiments qui se chevauchent | erreur | empreintes, grille `mcf_carte::grille` |
| Bâtiment sur une route ou un carrefour | erreur | `Carte::conflits` (existe) |
| Polygone invalide (zone, quartier, peinture : bords qui se croisent, moins de 3 points) | erreur | `polygone::est_simple` |
| Route non raccordée (nœud à 1 bras) | avertissement | graphe du réseau ; exception « impasse voulue » |
| Objet sous le terrain ou qui flotte (écart > 0,5 m) | avertissement | hauteur du terrain dérivé |
| Asset absent (modèle hors catalogue ou fichier manquant) | erreur | catalogue de l'éditeur |
| Avertissements des fondations (bâtiment trop haut, escalier ou rampe coupé) | avertissement | `conception/fondations.rs` (existe) |

## Décisions (Engine)

- Règles pures dans `mcf_carte::controle` (sans Bevy) : `Constat { gravite, regle, cible, point, message }`,
  `cible` = genre + `Id`. Tests par règle sur la carte de test. Les règles qui demandent le catalogue de l'éditeur
  (asset absent, fondations) restent dans `mcf_editor`.
- Portée : vue (boîte visible du Plan), sélection, carte entière. Le contrôle se lance au bouton, jamais à chaque
  image. Le résultat garde la révision de la carte ; une modification le marque « périmé » sans le recalculer.
- Exception « impasse voulue » : drapeau sur le nœud du réseau, enregistré dans la carte (champ optionnel, lu avec
  la valeur par défaut `false` : les cartes anciennes restent valides). Posé par clic droit sur la ligne du
  contrôle, annulable (Ctrl+Z).

## Permissions et menaces

- Qui voit quoi : local à l'éditeur ; seul le drapeau « impasse voulue » est écrit dans la carte.
- Menace : carte non fiable très grosse ou piégée (milliers de polygones superposés) qui bloque l'éditeur. Mesures :
  index en grille, au plus 10 000 constats gardés (le total exact est affiché), au plus 64 voisins examinés par
  bâtiment ; temps du contrôle journalisé (`mcf_editor::mesure_controle`).
- Menace : noms venant de la carte dans les messages. Mesure : texte affiché seulement, jamais interprété.
- Menace : drapeau « impasse voulue » sur un nœud qui n'existe pas (fichier modifié à la main). Mesure : validation
  au chargement, drapeau orphelin ignoré avec un avertissement.

## Étapes

| Étape | Contenu | Preuve |
|---|---|---|
| S4 a | `mcf_carte::controle` : chevauchement, bâtiment sur route, polygone invalide, route non raccordée | tests par règle ; CI verte |
| S4 b | Panneau Contrôle (portée, liste triée, clic = caméra + sélection, « périmé ») | CI verte ; capture à l'exe unique |
| S4 c | Objets sous le terrain / flottants, asset absent, fondations | tests ; CI verte |
| S4 d | Exception « impasse voulue » (format, clic droit, annulation) | tests de chargement (ancienne carte, drapeau orphelin) ; CI verte |

## Ce qui n'est pas vérifié

- Écrit par lecture du code de `main`, sans build. Temps du contrôle sur la carte cible (169 000 bâtiments) : à
  mesurer à l'exe unique.
