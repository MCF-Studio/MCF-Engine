# E-10 — Dépôt d'assets hors git (spec)

> **Statut : proposé le 2026-12-05 par Engine.** Rien n'est codé. Deux points attendent Aroun (§ 11) :
> le fournisseur de stockage (coût) et la création du compte.

## 1. Besoin

Demande d'Aroun (2026-12-05) : les assets lourds ne vont pas dans git (pas de Git LFS). Aujourd'hui, ils existent
seulement sur les disques du PC d'Aroun. Il faut un point de téléchargement :

1. pour l'équipe (Aroun, Joaquine, les sessions d'agents, un nouveau PC) : récupérer les assets d'une version donnée
   en une commande ;
2. plus tard, pour qui télécharge le moteur : les assets **redistribuables** seulement ;
3. le jeu Remember This Life garde son propre circuit pour les joueurs (hors de cette spec).

Une perte de disque chez Aroun ne doit plus faire perdre un asset.

## 2. Volume mesuré (2026-12-05, brut)

| Dossier | Fichiers | Taille | Principaux types |
|---|---|---|---|
| `G:\MCF-Remember-this-life\assets` | 1 130 | 494 Mo | .png 155 Mo, .blend 101 Mo, .glb 90 Mo, .blend1 83 Mo |
| `I:\game_dev\assets\camions` | 29 | 187 Mo | .fbx 85 Mo, .blend 42 Mo |
| `I:\Aa_MCF_Studio\MCF Character Studio\assets` | 25 | 79 Mo | .jpg 78 Mo |

Total ≈ 0,8 Go. Les `.blend1` (copies de Blender) ne montent jamais. Les matériaux Poly Haven (CC0, ≈ 6,4 Go) ne
montent pas : le script `download_polyhaven.py` les retélécharge depuis la source. Non mesuré : la croissance.
Hypothèse de travail : 10 à 50 Go en un an (personnages, véhicules, bâtiments, animations).

## 3. Décision proposée

- **Stockage objet** compatible S3, chiffré au repos, versionnement des objets activé. Le VPS ne sert aucun fichier
  (règle d'Aroun : le serveur applicatif ne sert jamais de fichiers directement).
- **Adressage par contenu** : chaque fichier est stocké sous sa somme SHA-256 (`blobs/sha256/ab/cd/<somme>`).
  Un fichier identique n'est stocké qu'une fois. Un objet n'est jamais réécrit.
- **Manifeste versionné dans git** (`assets.lock.json` à la racine de chaque dépôt qui consomme des assets) :
  chemin local → somme SHA-256, taille, licence, niveau de diffusion. Le manifeste est petit et relu en PR comme
  du code. Une version du dépôt = une liste exacte d'assets.
- **Outil `mcf-assets`** (binaire Rust dans `mcf/outils/`, pas de service à faire tourner) :
  - `mcf-assets pull` : lit le manifeste, télécharge ce qui manque, **vérifie la somme avant d'écrire** le fichier
    à sa place (écriture dans un fichier temporaire, puis renommage).
  - `mcf-assets push <chemin>` : calcule la somme, envoie l'objet s'il est absent, met à jour le manifeste.
    Demande la licence et le niveau de diffusion si le fichier est nouveau.
  - `mcf-assets verifier` : compare le disque au manifeste (manquant, modifié, en trop) sans rien changer.
- **Accès par URL signées courtes** (15 min), émises par un petit service de signature sur le VPS. Le service
  ne transfère aucun octet d'asset : il vérifie le jeton de la personne et renvoie des URL.

## 4. Fournisseur (à valider par Aroun : coût)

Prix publics relevés de mémoire, **à vérifier sur la page du fournisseur avant l'achat** :

| Option | Stockage | Sortie (téléchargement) | Pour | Contre |
|---|---|---|---|---|
| **Cloudflare R2** (reco) | ≈ 10 Go gratuits, puis ≈ 0,015 $ / Go / mois | gratuite | coût prévisible, pas de facture surprise si un asset est beaucoup téléchargé | compte Cloudflare à créer |
| Backblaze B2 | ≈ 6 $ / To / mois | gratuite jusqu'à 3 × le volume stocké | très bon marché en stockage | sortie payante au-delà du plafond |
| MinIO sur le VPS | disque du VPS | bande passante du VPS | aucun compte de plus | contraire à la règle « le VPS ne sert pas de fichiers », pas de copie hors site, disque limité |

Estimation brute avec R2 : 0,8 Go aujourd'hui = 0 € ; 50 Go = environ 0,60 $ / mois. Les mêmes stockage et compte
peuvent recevoir les **sauvegardes chiffrées du socle** (question 3 du doc 19 du jeu) : un seul compte, deux
compartiments séparés, deux clés d'accès séparées.

## 5. Modèle de permissions (qui voit quoi) — écrit avant le code

Niveaux de diffusion portés par chaque entrée du manifeste :

| Niveau | Exemples | Qui peut lire |
|---|---|---|
| `public` | assets créés par MCF, ou tiers dont la licence permet la redistribution (CC0, CC-BY avec crédit) | tout le monde, plus tard (§ 9) |
| `equipe` | assets achetés pour usage interne, sources `.blend`, travail en cours | Aroun, Joaquine, sessions d'agents (jeton machine) |
| `prive` | fichiers que la licence interdit de partager, même dans l'équipe | Aroun seul ; ne monte pas sans son accord |

| Acteur | Lire | Écrire (`push`) | Supprimer |
|---|---|---|---|
| Aroun, Joaquine | `public`, `equipe` (`prive` : Aroun seul) | oui | non (voir § 6) |
| Session d'agent (jeton machine par PC) | `public`, `equipe` | oui, journalisé | non |
| CI du moteur (lecture seule) | `public`, `equipe` nécessaires aux tests | non | non |
| Public (plus tard) | `public` seulement | non | non |
| Compte d'administration du stockage | — | — | oui, avec 2FA, jamais utilisé par un outil |

- Les clés d'écriture du stockage restent sur le VPS (gestionnaire de secrets), jamais dans un dépôt ni sur un PC.
  Le PC reçoit un **jeton personnel** révocable, pas une clé du stockage.
- Un compartiment par niveau (`mcf-assets-public`, `mcf-assets-equipe`, `mcf-assets-prive`). Le service de
  signature refuse une URL pour un niveau que le jeton ne permet pas.

## 6. Menaces et mesures

| Menace | Mesure |
|---|---|
| Asset modifié en route ou dans le stockage (fichier piégé chargé par l'éditeur ou le jeu) | somme SHA-256 du manifeste vérifiée avant l'écriture sur disque ; un écart = fichier refusé, rien n'est écrit. Les fichiers restent **non fiables** pour le moteur (validation stricte au chargement, comme `.mcfmap`) |
| Manifeste modifié pour pointer vers un autre fichier | le manifeste vit dans git et passe en PR ; `pull` n'accepte que des sommes, pas d'URL |
| Fuite d'une clé du stockage | aucune clé sur les PC ; clés sur le VPS seulement ; rotation documentée ; jetons personnels révocables un par un |
| Asset acheté rendu public par erreur | niveau de diffusion obligatoire au `push` ; compartiments séparés ; un asset ne passe `public` qu'avec une licence vérifiée (§ 8) |
| Suppression par erreur ou par un outil | objets jamais réécrits ; versionnement des objets ; aucun outil n'a le droit de supprimer ; nettoyage des objets orphelins à la main, par Aroun, après une liste |
| Lien de téléchargement partagé hors équipe | URL signées de 15 min ; journal des URL émises (qui, quel objet, quand) |
| Facture qui explose (téléchargement massif) | R2 : sortie gratuite ; limite de débit par jeton sur le service de signature ; alerte de coût chez le fournisseur |
| Chemin du manifeste qui sort du dossier (`../../`) | `pull` refuse tout chemin absolu, tout `..`, tout lien symbolique ; chemins relatifs au dépôt seulement |
| Fichier énorme ou manifeste énorme | taille de chaque entrée vérifiée avant le téléchargement ; plafonds (1 Go par fichier, 100 000 entrées) |

## 7. Isolation

- Un compartiment par niveau de diffusion. Les sauvegardes du socle du jeu, si elles utilisent le même compte,
  ont leurs propres compartiments et leurs propres clés : aucun jeton d'asset ne les lit.
- Un manifeste par dépôt (moteur, jeu, Studio). Les blobs sont partagés (même somme = même fichier), les droits
  ne le sont pas : le niveau vient de l'entrée du manifeste et du compartiment.
- Journal d'accès du stockage activé, conservé 90 jours.

## 8. Licences

- Chaque entrée du manifeste porte `licence` (ex. `CC0`, `CC-BY-4.0`, `achat:<boutique>:<n° de commande>`,
  `mcf`) et `source` (URL ou « créé par MCF »).
- Acheté ≠ redistribuable. Un asset acheté reste `equipe` ou `prive` tant que sa licence n'est pas lue et notée.
- Avant toute diffusion `public` : liste des entrées `public` relue par Engine, crédits CC-BY générés dans un
  fichier `CREDITS.md`.

## 9. Étapes (une PR par étape, chacune testée)

1. **Spec validée** par Aroun (fournisseur, compte). ← ici
2. `mcf-assets verifier` et format du manifeste, sans réseau : tests (chemins refusés, somme fausse refusée,
   manifeste mal formé refusé, clé JSON en double refusée).
3. `pull` contre un stockage local de test (MinIO en conteneur, dans la CI seulement) : téléchargement, vérification,
   reprise après coupure.
4. Service de signature sur le VPS (conteneur, jetons personnels, journal, limite de débit), puis `push`.
5. Premier manifeste du jeu : `assets/` de Remember This Life (sans `.blend1`), licences relevées une par une.
6. Plus tard : compartiment `public` et page de téléchargement du moteur (fichiers statiques sur CDN).

## 10. Coût du choix robuste

Plus de travail qu'un dossier partagé (≈ 3 à 4 étapes de code au lieu d'un lien de partage), et un service à
tenir sur le VPS. En échange : aucune clé sur les PC, chaque version du dépôt retrouve ses assets exacts, une
perte de disque ne perd rien, et un asset acheté ne peut pas devenir public par erreur.

## 11. Questions pour Aroun

1. **Fournisseur** : Cloudflare R2 (reco, ≈ 0 € aujourd'hui), Backblaze B2, ou autre ? Il faut un compte au nom
   du studio, avec 2FA, créé par Aroun.
2. Le même compte reçoit-il aussi les sauvegardes chiffrées du socle du jeu (question 3 du doc 19) ?
