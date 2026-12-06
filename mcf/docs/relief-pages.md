# E-24 — Relief en pages : regrouper les 15 625 tuiles de relief

Spec d'Engine, 2026-12-06. Crate : `mcf_carte` (lecture et écriture du dossier de carte). Statut : **étape 0 faite
(mesure, § 1 bis) : hypothèse confirmée, spec gardée** ; **étape 1 faite** (§ 7 bis, PR #124) ; **étape 2 faite** (§ 7 ter) ; étape 3 à faire.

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
→ **Faux** (§ 1 bis) : le décodage prend 0,59 s. Les métadonnées et la lecture prennent le reste.

## 1 bis. Étape 0 : mesure (2026-12-06, ≈ 18 h 45)

Outil : `cargo run -p mcf_carte --example mesure_relief -- <carte> [--passages N] [--copie <dossier>] [--ouvrir]`
(profil dev : notre code en `opt-level` 1, crates externes dont `png` en 3). Machine : PC d'Aroun, Ryzen 7 3700X,
16 Go, G: = SSD Samsung 850 EVO, Windows 10, **Windows Defender actif** (protection en temps réel et à l'accès).
Carte du jeu lue, jamais écrite. Un build de Game pouvait tourner en même temps (bruit possible sur les valeurs chaudes).

Phases séparées, en ms. Métadonnées = `symlink_metadata` + `metadata` (comme `lire_borne`). Lecture = `fs::read`
(ouverture, analyse par l'antivirus, octets). 8 fils = métadonnées et lecture ensemble, puis décodage.

| État | Mode | Listage | Métadonnées | Lecture | Décodage | Total des phases |
|---|---|---|---|---|---|---|
| **froid réel** (carte hors cache, 1er passage) | 1 fil | 4 | 1 166 | **65 064** | 592 | **66 823** |
| chaud | 1 fil | 4 | 652 / 648 | 950 / 750 | 586 / 593 | 2 188 / 1 992 |
| chaud | 8 fils | 4 | — | 550 / 355 / 982 | 105 / 111 / 115 | 655 / 466 / 1 097 |
| copie neuve (§ 8) | 1 fil | 5 / 5 | 657 / 644 | **46 691 / 40 694** | 598 / 596 | 47 947 / 41 934 |
| copie neuve (§ 8) | 8 fils | 4 / 4 | — | 7 950 / 7 253 | 108 / 106 | 8 058 / 7 359 |

- 15 625 fichiers, 29,0 Mo (millions d'octets, soit les 27,6 Mio du § 1). Copie de `relief/` : 6,5 s à 8,5 s.
- `Carte::ouvrir` complet, à chaud : 2 536, 2 607, 2 999 ms (le relief prend ≈ 2,0 s, le reste ≈ 0,5 à 1 s).

**Conclusion : l'hypothèse du § 1 est confirmée.**
- Le froid réel coûte **4,2 ms par fichier**, à l'ouverture et à la lecture. Le débit vaut 0,45 Mo/s : le disque
  n'est pas en cause. Les métadonnées à froid coûtent seulement 1,2 s.
- Sur une copie neuve, les données sont dans le cache de Windows (métadonnées : 0,65 s, comme à chaud). La lecture
  prend quand même 41 à 47 s. Le coût vient donc de l'**analyse de chaque fichier neuf par Defender**, pas du disque.
  Cette cause n'est pas prouvée par un essai sans antivirus (refusé : la protection du PC ne se coupe pas).
- 8 fils divisent le coût par 5,7 sur une copie neuve, mais ne suppriment pas le coût par fichier.
- Le décodage est petit (0,59 s sur 1 fil, 0,11 s sur 8 fils) : le format PNG des pages reste un bon choix.
- Estimation pour 256 pages (non mesurée) : 61 fois moins de fichiers à analyser. Si le coût reste par fichier, le froid
  passe de ≈ 65 s à ≈ 1 à 2 s pour le relief. L'étape 3 mesure le vrai gain.
- Une exclusion de Defender sur le dossier de carte aiderait le PC d'Aroun seulement : les joueurs et le serveur ont
  aussi un antivirus. Elle n'est pas retenue comme solution.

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

## 7 bis. Étape 1 : ce qui est fait (2026-12-06, soir)

Code : `mcf_carte/src/relief_fichiers.rs` (nouveau), `manifeste.rs`, `io.rs`.
- `Manifeste::nouveau` crée une carte **v2** (`VERSION = VERSION_PAGES = 2`). `valider` accepte 1 et 2. Une carte
  v1 reste v1 à l'enregistrement (`Carte::enregistrer` n'a pas de migration).
- Lecture v1 et v2 par `relief_fichiers::lire_relief` (altitudes) et `lire_codes` (codes 16 bits). Lecture et
  décodage sur `min(8, cœurs)` fils, file bornée vers le fil appelant. Les tampons en vol restent sous 96 Mio (une
  très grande page réduit le nombre de fils).
- Déterminisme : chaque fichier écrit seulement ses échantillons « possédés » (tout sauf son dernier rang et sa
  dernière colonne, sauf en bord de carte). Le résultat est celui de l'ancien lecteur séquentiel (le dernier lu
  gagne, ordre z puis x), quel que soit l'ordre de fin des fils. Un test le compare au lecteur séquentiel sur des
  tuiles aux bords tous différents.
- Plafond d'une page : `MAX_PAGE` (2 Mio) pour une page de 513 × 513 ou moins. Une page plus grande (tuiles de
  128 m à 0,5 m, par exemple) reçoit un plafond de sa taille brute + 1/32 + 64 Kio. Écart avec le § 2 : sans ce
  calcul, ces cartes ne s'ouvriraient pas.
- `enregistrer` : relief d'abord (tuiles sales en v1, pages qui les contiennent en v2), puis le reste, puis le
  manifeste **en dernier**, pour les deux versions.
- Migration (fonctions de bibliothèque, l'outil vient à l'étape 2) : `ecrire_pages_verifiees` (étapes 1 à 3, aussi
  pour `--essai` dans un autre dossier), `preparer_migration` (+ journal), `basculer` (manifeste v2),
  `finir_migration` (contrôle SHA-256 puis suppression), `migrer` (tout). Empreintes : crate `sha2` 0.11, déjà dans
  l'arbre de dépendances (rustls / spki), donc aucune nouvelle crate.

## 7 ter. Étape 2 : outil et essai sur une copie (2026-12-06, ≈ 19 h 15)

Outil : `cargo run -p mcf_carte --example migrer_relief -- <dossier> [--essai | --finir]` (profil dev). Même machine
qu'au § 1 bis. Valeurs brutes d'un seul passage chacune, données à chaud (la carte venait d'être lue).

| Mesure | Valeur |
|---|---|
| `--essai` sur la carte du jeu (lecture seule, pages dans `%TEMP%`, puis supprimées) | 17 172 ms, 0 écart |
| Copie de `carte/` vers `I:\cargo-cibles\relief-mesure\copie-carte-e24` | 15 625 fichiers de relief copiés |
| `--essai` sur la copie | 14 880 ms, 0 écart |
| Migration réelle de la copie : lecture v1 de contrôle | 1 374 ms (grille 8 001 × 8 001) |
| Étapes 1 à 4 (tuiles lues avec empreintes, 256 pages écrites, relues, comparées, journal) | 9 755 ms |
| Étape 5 (manifeste v2) | 1 ms |
| Étape 6 (contrôle SHA-256 et suppression de 15 625 tuiles, journal) | 5 158 ms |
| Relecture v2 de contrôle (`lire_codes`) | **112 ms** |
| Grille avant / après | **identique code par code** (64 016 001 codes) |
| `Carte::ouvrir` complet de la copie v2, à chaud | **301 ms** (2 536 à 2 999 ms en v1, § 1 bis) |

- Tailles : tuiles 28,97 Mo (15 625 fichiers), pages 26,81 Mo (256 fichiers), dossier `relief/` final 30 Mo
  (taille sur disque).
- La migration écrit les pages sur un seul fil (encodage PNG + `sync_all` par page). 10 s pour un outil lancé une
  fois : pas d'optimisation prévue.
- Ce n'est pas la mesure à froid : elle vient à l'étape 3 (§ 8).

## 7 quater. Étape 4, point 3 : outils Python adaptés (2026-12-06, ≈ 19 h 25)

`I:\Aa_MCF_Studio\orchestre\carte\outils\commun.py` (hors git ; ancienne version gardée à côté :
`commun.v1-avant-e24.py`) :
- `manifeste` lit et valide la version (1 ou 2) et les bornes du moteur (`manifeste.rs`), lecture plafonnée à 1 Mio.
- `lire_relief` (v1 ou v2) et `lire_zone(gx0, gz0, gx1, gz1)` : même ordre que le lecteur Rust (z puis x, le dernier
  fichier lu gagne sur un bord partagé), taille plafonnée avant lecture, dimensions et type vérifiés, liens refusés,
  carte v2 avec un `t_*.png` refusée (message qui nomme `--finir`).
- `ecrire_codes(carte, M, codes, zone)` : zone = rectangle d'échantillons ou masque booléen. Chaque fichier qui
  contient un échantillon de la zone (bords partagés compris) est réécrit en entier, en écriture atomique (fichier
  temporaire, `fsync`, `os.replace`). Refus si le manifeste a changé depuis la lecture. Le manifeste n'est jamais
  écrit.
- `ecrire_tuile` garde son sens : la tuile en v1, la page qui la contient en v2.
- Passés à la nouvelle interface : `appliquer.py` (`ecrire_codes` avec le masque des échantillons changés) et
  `alavak\outils\plan_zone.py` (`lire_zone`). `pentes\c6\reporter_engine.py` (report fait le 05/12) garde
  `ecrire_tuile`.
- `mcf\outils\kavala\adapter_relief_naturel.py` (non suivi) lit les tuiles directement mais écrit par l'éditeur
  (commandes à distance). Sur une carte v2, sa lecture échoue (fichier absent) sans rien écrire. À passer à
  `lire_zone` s'il resert.

Essai (référence : nouvel exemple `cargo run -p mcf_carte --example relief_codes -- <dossier> <sortie.u16>`, codes
lus par `Carte::ouvrir`). Zone écrite : 8 662 échantillons, sur un coin de 4 pages, un bord de tuile dans une page,
un échantillon seul sur un bord de page, les coins nord-ouest et sud-est de la carte (pages partielles). Un passage
chacun, données à chaud.

| Mesure | Copie v2 (`copie-carte-e24`) | Copie v1 neuve (`copie-carte-v1-commun`) |
|---|---|---|
| `lire_relief` contre `Carte::ouvrir` | 0 écart (1,6 s) | 0 écart (42,1 s) |
| `lire_zone`, 20 rectangles au hasard | 0 écart | 0 écart |
| Fichiers écrits | 7 pages en 0,13 s | 14 tuiles en 0,12 s |
| `Carte::ouvrir` après écriture contre l'attendu | 0 écart (0 hors zone) | 0 écart (0 hors zone) |
| Relecture par `commun.py` | 0 écart | 0 écart |
| Fichiers temporaires restants | 0 | 0 |
| Carte v2 + un `t_*.png` | `lire_relief` et `ecrire_codes` refusent | sans objet |

- `appliquer.py --ecrire` sur la copie v2 a ensuite remis le relief d'origine (7 pages) : `Carte::ouvrir` donne
  0 écart avec la grille d'avant l'essai.
- `Carte::ouvrir` de la copie v1 neuve : 10 673 ms au 1er passage (fichiers neufs), 1 499 ms au 2e.
- Non testé : écriture coupée au milieu (l'écriture atomique repose sur `os.replace`).

## 7 quinquies. Étape 4, point 2 : jeu sur le moteur E-24 (G-29 point 1, 2026-12-06, ≈ 20 h 20)

Dépôt du jeu, commit e280321f (branche `socle/moteur-e24` : `Cargo.lock` sur main moteur 0ef6f511, `sha2` ajouté).
Mesures de la session Game, `-j 2`, Blender, Brave et Discord ouverts :

| Étape | Résultat | Durée | Mémoire libre min |
|---|---|---|---|
| `cargo clippy --workspace` | vert | — | — |
| `cargo test` des crates carte, 1er essai | arrêté par manque de mémoire (pendant `bevy_reflect`) | — | — |
| `cargo test -p rtl_mesure_carte` | compilé, 0 test dans la crate | 51 s | 4 855 Mo |
| `cargo test -p rtl_carte` | compilé, 0 test dans la crate | 2 min 35 s | 4 733 Mo |
| `cargo test -p rtl_monde` | arrêté par Claude Code (« system critically low on memory ») pendant `bevy_text` | > 15 min | 5 046 Mo (relevé) |
| `cargo test -p rtl_terrain` | non lancé | — | — |

- La mémoire physique libre est restée au-dessus de 4,7 Go. L'arrêt suit donc la mémoire engagée, pas la mémoire
  libre : la garde du script (2 048 Mo libres) ne s'est pas déclenchée.
- Relecture Engine : `rtl_carte`, `rtl_monde` et `rtl_mesure_carte` n'ont aucun `#[test]`. Les 4 tests de
  `rtl_terrain` (`tests/terrain.rs`) créent la carte en mémoire (`Carte::nouvelle`) et ne lisent aucun fichier de
  relief. Le format v2 n'est donc pas couvert par les tests du jeu. Les tests lib de `mcf_carte` le couvrent.
- Décision Engine : la PR du `Cargo.lock` du jeu passe sur clippy vert. Les 4 tests de `rtl_terrain` restent à
  lancer, `-j 1`, Blender et Brave fermés, avec l'accord d'Aroun (2 arrêts par manque de mémoire).
- Non vérifié : lecture d'une carte v2 par le client et le serveur du jeu (critère de l'étape 4). À faire après la
  migration de la carte du jeu.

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
