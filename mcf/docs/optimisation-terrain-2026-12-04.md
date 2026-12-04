# Première optimisation mesurée des tuiles de terrain — 2026-12-04

## Problème et modification

Le terrain fin fabrique un maillage exclusivement destiné à la 3D. Il appelait pourtant le constructeur
commun Plan + 3D, puis jetait le Plan : couleurs supplémentaires, copies des positions/normales et second
jeu d’indices. Ce travail revenait à chaque nouvelle tuile proche ou reconstruction après édition.

`scene::maillage_morceau_3d` construit maintenant uniquement la représentation nécessaire. Le constructeur
commun conserve le mode Plan + 3D pour la scène générale ; les vecteurs sont transférés au maillage 3D
plutôt que clonés inutilement. `terrain_fin::fabriquer` utilise ce chemin après validation des mesures.
Le calcul des hauteurs, des normales, des UV, des couleurs, du recentrage et du percement des grottes
reste identique. Aucun LOD plus grossier n’est introduit.

## Protocole reproductible

```powershell
# Depuis mcf/ ; aucune fenêtre ni écriture de carte.
./bench/terrain.ps1 -Carte G:/MCF-Remember-this-life/carte
```

- Ryzen 7 3700X, 16 Go, Windows 10, Rust 1.99.1, profil `bench-release`.
- Comparateur au commit `729d25f5e8e7bf13b8390731940c393b1bd186ef` ; référence figée au commit `221027607`.
  Les modifications non commises relevées concernaient les interfaces utilisateur et `todo.md`, pas le calcul mesuré.
- Carte réelle `ma_carte`, 32 × 32 km : grille 8 001², résolution 4 m, 108 tronçons, zéro grotte dans
  cette carte. Inventaire de contenu courant : six bâtiments modélisés, 57 objets de décor.
- Douze tuiles déterministes : centre, bords, coins et trois positions de routes ; tuiles complètes
  de 129² sommets et tuiles partielles de bord.
- Égalité complète des `Mesh` vérifiée avant chronométrage : ancienne référence, nouveau Plan + 3D,
  nouvelle 3D seule. Positions, indices, normales, couleurs, UV, tangentes et usages des assets compris.
- Sept essais par tuile, ordre des variantes alterné, trois processus successifs. Chaque valeur du tableau
  est la **somme des médianes par tuile**, pas le temps d’une image. Construction, recentrage et libération
  des maillages temporaires sont inclus ; activation ECS, transfert GPU et rendu exclus.
- Une session installée du moteur restait ouverte ; contexte conservé, aucune compilation pendant
  les mesures. Les caches n’ont pas été purgés. Les ratios sont comparés dans chaque passage.

## Résultats bruts et conclusion

| Passage | Ancien calcul (ms) | Nouveau Plan + 3D (ms) | Nouvelle 3D seule (ms) | Réduction 3D seule |
|---|---:|---:|---:|---:|
| 1 | 46,467 | 43,974 | 32,129 | 30,86 % |
| 2 | 42,755 | 41,440 | 30,806 | 27,95 % |
| 3 | 50,522 | 49,123 | 35,624 | 29,49 % |

Le gain CPU de **28 à 31 %** sur cette opération est reproduit ; le chemin 3D seul est activé dans le
terrain fin. Le mode commun Plan + 3D n’a pas régressé sur les agrégats de ces trois passages.
Les mesures ne démontrent **aucun gain de FPS global**, ni une capacité à afficher une ville dense ou
80 joueurs : ce ne sont pas les charges de ce test.

Bruts non versionnés : `mcf/bench/results/terrain-20261204-182128/` (`contexte.json`, `bilans.json`,
CSV et journaux par passage). SHA-256 du comparateur :
`CCCEEE008CA2E71513219DADD2426BA698ECD092EA41BA13E72C101EFD9316FD`.
Empreinte non cryptographique du relief chargé, identique pour les trois passages : `491751bae5c152cd`.
Les SHA-256 du manifeste, réseau et paysage sont enregistrés ; ils n’ont pas changé pendant la campagne.

Pour une tuile complète sans grotte, les **capacités théoriques des principaux vecteurs transitoires**
passent de 2 916 480 à 1 458 240 octets (2,78 → 1,39 Mio). Cela exclut l’overhead des objets `Mesh`
et l’allocateur ; ce n’est ni une mesure de RAM du processus ni une économie de VRAM (le Plan jeté
n’était pas envoyé au GPU).

## Vérification et limites

- 85 tests de l’éditeur réussis ; nouveau test d’équivalence sur relief en pente, eau, échantillonnage
  incomplet et grotte dont le percement est effectivement vérifié.
- Clippy tous targets avec `mesures,remote`, `-D warnings`, et format réussis ; build autonome réussi.
- Installation locale mise à jour après vérification de copie ; ancienne version conservée dans
  `G:\MCF-Engine-exe\mcf\crates\mcf_editor\MCF Engine avant optimisation terrain 2026-12-04-183056.exe`.
  SHA-256 installé : `7E2C1F62A7CE876635B8FC38D891AE27CD0B601BD8CAAD9148F00FD752D0A38B`.
  `--temps` vérifié dans le profil isolé ; aucune session utilisateur fermée par cette installation.
- Le comparateur et sa référence sont réservés aux tests et à la feature `mesures`, absents du build courant.
- Le nombre de tuiles créées par image reste inchangé. Leur construction demeure synchrone ; cette étape
  ne constitue pas encore le streaming asynchrone sous budget prévu par le cahier d’architecture.
- Retour arrière : rétablir les constructeurs de `scene.rs` et l’appel de `terrain_fin.rs`, puis reconstruire.
  Aucune migration ni réécriture des cartes n’est nécessaire.

## Autre constat : ouverture de la carte

Les trois passages, avec le même code et le même relief, ont mis **57,352 s**, **2,670 s** et **2,646 s**
à ouvrir la carte ; dérivés initiaux : 183 / 184 / 180 ms environ. Cet écart est compatible avec un effet
de cache ou de charge, sans cause isolée par cette campagne. Il ne faut pas présenter l’écart comme une
optimisation de l’ouverture. Le dossier contient 15 625 PNG de relief pour 22 275 313 octets : lecture des
petits fichiers, décodage et validations sont à profiler séparément avant de modifier le chargement.

Le scénario dense avec assets réels, le streaming, le HLOD, les mesures GPU et le réseau restent les
prochaines étapes du chantier global ; les critères de fin des tests A/B ne sont pas cochés.
