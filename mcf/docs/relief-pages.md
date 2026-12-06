# E-24 — Relief en pages : regrouper les 15 625 tuiles de relief

Spec d'Engine, 2026-12-06. Crate : `mcf_carte` (lecture et écriture du dossier de carte). Statut : **spec, rien codé**.

## 1. Problème mesuré

La carte du jeu (`G:\MCF-Remember-this-life\carte`, 32 × 32 km) garde son relief dans **15 625 fichiers**
`relief/t_X_Z.png` : 125 × 125 tuiles de 256 m, 65 × 65 échantillons de 16 bits (pas de 4 m, bords partagés).

| Mesure (brute) | Valeur | Source |
|---|---|---|
| Fichiers du relief | 15 625, 27,6 Mo au total, 128 o à 6 373 o chacun | `Get-ChildItem`, 2026-12-06 |
| Ouverture à froid de la carte (éditeur) | 55,4 s à 79,2 s | mesures d'Aroun, 05/12 |
| `Carte::ouvrir` à froid partiel | 23,97 s | PR #57 du jeu (`rtl_mesure_carte`, sans Bevy) |
| `Carte::ouvrir` à chaud | 2,70 s et 2,56 s | PR #57 du jeu |
| `Monde::depuis_carte` | 0,29 s | PR #57 du jeu |

Le disque G: est un SSD (Samsung 850 EVO). Le volume lu est petit (27,6 Mo). **Hypothèse** : le temps à froid
vient du coût par fichier (ouverture NTFS, analyse par l'antivirus, métadonnées), pas du débit du disque.
L'étape 0 vérifie cette hypothèse avant tout changement de format.

À chaud, le décodage de 15 625 PNG sur un seul fil prend la plus grande partie des 2,6 s (à vérifier en étape 0).

## 2. Décision

Le relief passe de 15 625 tuiles à **256 pages**. Une page regroupe **8 × 8 tuiles** (2 048 m de côté).

- Fichier : `relief/page_XX_ZZ.png`, PNG en niveaux de gris 16 bits, codes identiques aux tuiles actuelles
  (`altitude_min_m` → 0, `altitude_max_m` → 65 535, gros-boutiste).
- Taille : `(nt × 64 + 1)` échantillons par côté, `nt` = nombre de tuiles de la page sur cet axe. Pages
  pleines : 513 × 513. Dernière rangée et dernière colonne : 5 tuiles, soit 321 échantillons (125 = 15 × 8 + 5).
- Bords partagés entre pages, comme entre tuiles aujourd'hui.
- Taille moyenne attendue : ≈ 110 Ko par page (27,6 Mo / 256). Plafond de lecture : `MAX_PAGE` = 2 Mio
  (513 × 513 × 2 = 526 Ko bruts).
- Format du projet : **`version` du manifeste = 2**. Version 2 = relief en pages. La version 1 reste lue.
- Taille de page fixe dans le code (`PAGE_TUILES = 8`), liée à la version 2. Une autre taille = une version 3.
- **Aucune nouvelle crate** : la crate `png` est déjà une dépendance de `mcf_carte`.

### Pourquoi 8 × 8 et pas une seule image

| Choix | Fichiers | Coût d'un coup de pinceau à l'enregistrement | Avis |
|---|---|---|---|
| Tuiles actuelles (1 × 1) | 15 625 | ≈ 2 Ko | ouverture à froid trop lente |
| Pages 4 × 4 | 1 024 | ≈ 28 Ko | gain à froid plus faible (×15 fichiers en moins) |
| **Pages 8 × 8** | **256** | **≈ 110 Ko** | **retenu** : ×61 fichiers en moins, réécriture locale |
| Une seule image | 1 | ≈ 28 Mo à chaque enregistrement | refusé : chaque coup de pinceau réécrit tout |

Coût accepté : un commit de relief dans le dépôt du jeu pèse plus lourd. Une modification locale réécrit 1 à
4 pages (110 à 440 Ko) au lieu de 1 à 4 tuiles (2 à 8 Ko). Le dépôt du jeu garde la carte dans git (pas de LFS).
Un recalcul complet du relief réécrit tout dans les deux formats (≈ 28 Mo).

## 3. Qui lit, qui écrit (modèle d'accès)

| Acteur | Lit | Écrit |
|---|---|---|
| `mcf_carte::Carte::ouvrir` (éditeur, client, serveur du jeu, outils Rust) | v1 et v2 | — |
| `Carte::enregistrer` | — | le format de la carte ouverte : v1 reste v1, v2 reste v2. Jamais de migration à l'enregistrement (§ 5). |
| Outil de migration `examples/migrer_relief.rs` | v1 et v2 | v2 |
| Outils Python de la carte (`orchestre\carte\outils\commun.py`, `mcf/outils/kavala/*.py`) | **à adapter** (§ 6) | **à adapter** (§ 6) |
| Anciens binaires (exe d'Aroun avant mise à jour, jeu non mis à jour) | v1 seulement : une carte v2 est **refusée** (le manifeste v2 échoue à `valider`), jamais lue à plat | — |

Un seul utilisateur par carte. Pas de donnée de client. Pas d'isolation entre clients à décrire.

## 4. Menaces et mesures

Les fichiers de carte sont **non fiables** (règle du moteur).

| Menace | Mesure |
|---|---|
| Page géante ou bombe PNG | Taille du fichier plafonnée (`MAX_PAGE`) avant lecture. Dimensions, profondeur et type lus dans l'en-tête **avant** le décodage. `png::Limits` = taille exacte attendue + 1 Kio. |
| Page de mauvaise taille ou mal placée | Taille attendue calculée depuis le manifeste et les indices de la page. Toute différence = erreur. |
| Page absente | Erreur à l'ouverture, comme une tuile absente aujourd'hui. Pas de relief plat silencieux. |
| Mélange v1 / v2 (un outil écrit encore des `t_*.png` dans une carte v2) | Une carte v2 qui contient un fichier `relief/t_*.png` est **refusée**, avec un message qui nomme l'outil de migration (`--finir`). |
| Sortie du dossier | Noms construits par le code. Liens symboliques refusés (`verifier_pas_lien`). Fichiers inconnus du dossier `relief/` ignorés, sauf `t_*.png` en v2. |
| Perte de données pendant la migration | Ordre fixe (§ 5) : pages écrites puis relues et comparées, manifeste v2 écrit en dernier (point de bascule), tuiles supprimées seulement après. Copie de la carte avant la migration réelle (skill `mcf-carte`). |
| Coupure pendant la migration | Avant le manifeste v2 : la carte reste v1 lisible (le lecteur v1 construit les noms `t_X_Z.png` et ne lit pas les pages). Après : `migrer_relief --finir` contrôle les tuiles restantes contre le journal `relief/migration.json`, puis supprime les tuiles. |
| Coupure pendant un enregistrement v2 | Pages d'abord, manifeste en dernier (§ 5, ordre d'écriture). Aujourd'hui, `enregistrer` écrit le manifeste **en premier** (`io.rs`) : l'étape 1 inverse cet ordre. |
| Lecture parallèle non déterministe | Chaque fil décode dans son tampon. Le fil principal recopie les pages dans un ordre fixe (z puis x). Même résultat à chaque ouverture. |
| Mémoire | Tampons de décodage : 8 fils × 526 Ko. Grille de relief inchangée (8 001 × 8 001 × 4 o = 256 Mo, comme aujourd'hui). Migration : une grille de codes `u16` de plus (128 Mo). |

## 5. Migration v1 → v2

La migration travaille sur les **codes `u16`**, jamais sur les altitudes `f32`. Le résultat est donc exact.

1. Lire les 15 625 tuiles dans une grille de codes, **dans l'ordre du lecteur actuel** (z puis x, la dernière
   tuile écrite gagne sur un bord partagé). C'est la grille que l'éditeur voit aujourd'hui.
2. Écrire les 256 pages (écriture atomique, `mcf_map::write_atomic`).
3. Relire les pages dans une deuxième grille. Comparer les deux grilles **code par code**. Un seul écart = arrêt,
   manifeste non touché.
4. Écrire le journal `relief/migration.json` (écriture atomique) : SHA-256 de chaque tuile lue à l'étape 1.
5. Écrire le manifeste avec `version: 2` (écriture atomique). C'est le point de bascule.
6. Supprimer les fichiers `relief/t_*.png`, et seulement eux, puis le journal.

**Pas de migration dans `Carte::enregistrer`** (décision de la relecture du 06/12). Raisons :
- `enregistrer` n'a que la grille `f32` en mémoire, pas la grille de codes des tuiles : la comparaison de
  l'étape 3 n'aurait pas de référence exacte ;
- une coupure entre les étapes 5 et 6 rend la carte refusée à l'ouverture (mélange v1 / v2). Aroun ne doit pas
  tomber sur ce cas pendant une séance d'édition.
Une carte v1 reste donc v1 jusqu'à la migration par l'outil. L'écriture v1 actuelle (par tuile) reste dans le code.

Ordre d'écriture de `enregistrer` en v2 : pages modifiées (une tuile sale → sa page, sans doublon), puis le reste,
puis le manifeste **en dernier**.

Outil : `cargo run -p mcf_carte --example migrer_relief -- <dossier> [--essai | --finir]`.
- `--essai` : étapes 1 à 3 dans un dossier temporaire, rien n'est modifié dans la carte. Affiche les temps et les
  tailles.
- `--finir` : reprise après une coupure entre les étapes 5 et 6. Contrôle chaque tuile restante contre son SHA-256
  dans le journal, puis supprime les tuiles et le journal. Refuse si une empreinte diffère (un outil a écrit dans
  les tuiles après la migration) ou si le journal manque, et donne la liste des tuiles en cause.
  Le contrôle ne compare pas les tuiles aux pages : deux tuiles voisines peuvent avoir des bords partagés
  différents (la dernière lue gagne, étape 1). Une comparaison tuile par tuile refuserait alors une migration
  correcte.

Ordre de mise en service (rien avant l'étape précédente) :
1. PR moteur fusionnée (lecture v1 + v2, écriture dans le format de la carte ouverte).
2. Game passe sa dépendance `mcf_*` à ce commit. Le client et le serveur du jeu lisent v2.
3. Outils Python adaptés (§ 6).
4. Exe de l'éditeur d'Aroun refait.
5. Copie de la carte, puis migration de la carte du jeu par Engine, éditeur fermé. Un seul commit dans le dépôt du
   jeu : 15 625 suppressions et 256 ajouts, attendus (le contrôle des suppressions du skill `mcf-carte` les
   signale : c'est normal pour ce commit seulement).

## 6. Outils Python de la carte

Ces outils lisent et écrivent les tuiles directement :
- `I:\Aa_MCF_Studio\orchestre\carte\outils\commun.py` (`lire_relief`, `ecrire_tuile`), utilisé par
  `mesurer.py`, `alavak\outils\plan_zone.py`, `pentes\c5\*.py` ;
- `G:\MCF-Engine\mcf\outils\kavala\adapter_relief_naturel.py` (non suivi par git).

Décision : `commun.py` lit le manifeste. En v2, `lire_relief` lit les pages. `ecrire_tuile` devient
`ecrire_codes(zone)` : lecture de la page, modification, écriture atomique de la page entière. Un outil qui ne
passe pas par `commun.py` est refusé sur une carte v2 (le lecteur Rust refuse les `t_*.png`, § 4).

## 7. Étapes

| Étape | Contenu | Critère de fin |
|---|---|---|
| 0 | Mesure seule, aucun changement de format. `examples/mesure_relief.rs` : temps de listage, de lecture des octets, de décodage, séparés. À froid et à chaud. | Tableau brut. Hypothèse du § 1 confirmée ou fausse. Si elle est fausse, revoir la spec avant l'étape 1. |
| 1 | Lecture et écriture des pages, lecture v1 gardée, décodage sur 8 fils au plus (`std::thread::scope`). Tests : aller-retour v2, migration v1 → v2 exacte (code par code), pages piégées refusées (taille, en-tête, absente, mélange `t_*.png`), coupure simulée avant et après le manifeste, journal absent ou tuile modifiée refusés par `--finir`, ordre d'écriture de `enregistrer` (manifeste en dernier). | `cargo test -p mcf_carte --lib`, clippy `-D warnings`, fmt verts. |
| 2 | Outil `migrer_relief` (`--essai`, `--finir`). Essai sur une **copie** de la carte du jeu. | Copie migrée : grille identique code par code. Temps et tailles bruts. |
| 3 | Mesure avant / après sur la même machine, mêmes conditions. | Ouverture à froid divisée par 5 au moins. Ouverture à chaud mesurée (objectif : moins de 1 s, non bloquant). |
| 4 | Mise en service (§ 5, ordre de mise en service). | Carte du jeu en v2, ouverte par l'éditeur, le client et le serveur du jeu. |

## 8. Mesure à froid

Mesure principale : après un redémarrage du PC, première ouverture (geste d'Aroun, regroupé avec ses autres
demandes). Mesure de secours, sans redémarrage : copie neuve de la carte sur le même disque, puis ouverture. Cette
copie supprime le cache de l'antivirus (fichiers neufs) mais pas le cache de fichiers de Windows : elle donne une
borne basse, à présenter comme telle.

Chaque mesure donne : machine, disque, état (froid ou chaud), 3 passages au moins, valeurs brutes (pas seulement
la moyenne).

## 9. Hors périmètre

- Peinture du sol (`peinture/p_X_Z.png`, 15 fichiers aujourd'hui) : pas de problème mesuré.
- Bâti et décor par cellule : peu de fichiers aujourd'hui (3 et 5).
- Chargement en flux du relief (ne lire que les pages autour du joueur) : utile pour le client du jeu plus tard.
  Les pages le rendent possible, mais cette spec ne le fait pas.
