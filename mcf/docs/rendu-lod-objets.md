# Comment Bevy 0.20.1 gère les objets, le rendu et les LOD

> Analyse faite dans le code du dépôt (`crates/bevy_camera`, `bevy_render`, `bevy_pbr`, `bevy_gltf`,
> `bevy_scene`), le 2026-11-18. Ce qui est noté « à mesurer » n'a **pas** encore été vérifié en chiffres : ce
> sont les bancs d'essai (`bancs-essai.md`) qui trancheront.

## En résumé

| Sujet | Ce que Bevy fait | Ce qu'il nous manque |
|---|---|---|
| Regroupement des objets | Automatique : même maillage + même matériau ⇒ un seul appel de dessin (instancing) ; rendu piloté par le GPU (`multi_draw_indirect`) ; maillages rangés dans de gros tampons partagés ; matériaux *bindless* | Rien de bloquant. Règle pour nous : **partager maillages et matériaux** (voir budgets) |
| Frustum culling | CPU par défaut + GPU (prétraitement) ; `NoCpuCulling` pour tout laisser au GPU | — |
| LOD | **Manuel** : composant `VisibilityRange` (plages de distance, fondu tramé sans « pop »). À poser **sur chaque entité**, il ne se propage pas aux enfants | **Génération des LOD** à l'import, et un composant MCF qui pose les plages tout seul |
| HLOD (regrouper plusieurs objets au loin) | Possible avec `VisibilityRange` (un maillage fusionné remplace un groupe) | Outil qui **fabrique** les maillages fusionnés par cellule |
| Occlusion culling | Oui, GPU, en deux passes (Hi-Z). **Désactivé par défaut**, exige un *depth prepass*, **incompatible avec le rendu différé** | À activer et **à mesurer** en ville |
| Meshlets (géométrie virtuelle, façon Nanite) | Expérimental. Vulkan/Metal seulement, GPU récents (atomiques 64 bits), pas de MSAA, matériaux limités, **coût de base élevé** | ❌ Pas pour nous : fait pour du très haute densité, nous visons du mid poly |
| Ombres | Cascades pour le soleil ; `ShadowLodOrigin` pour choisir la distance des ombres des lampes | Budget de lampes à ombres par zone |
| glTF | Matériaux PBR, lampes, animations, morph targets. **Pas** : `EXT_meshopt_compression`, Draco, `KHR_mesh_quantization`, `EXT_mesh_gpu_instancing`, `KHR_texture_basisu` (KTX2 marche, mais pas via l'extension glTF) | L'instancing vient de **notre** format de carte (un identifiant du catalogue ⇒ un même maillage chargé une fois) |
| Textures compressées | KTX2 / Basis (features `ktx2`, `basis-universal`), sauvegarde compressée par le traitement d'assets (`compressed_image_saver`) | Brancher le pipeline d'import dessus |
| Scènes | `bevy_scene` : scènes composables en code (**BSN**, macro `bsn!`), avec surcharges champ par champ. **Le format de fichier `.bsn` n'est pas encore sorti.** `bevy_world_serialization` : sauvegarde / chargement d'un monde par réflexion | L'éditeur enregistre en format réflexion (RON) aujourd'hui, et passera au `.bsn` quand Bevy le publiera |
| Précision des coordonnées | `f32` : ~1 mm de précision à 8 km de l'origine | OK pour une île de quelques km. Au-delà : origine flottante (`big_space`, pas encore en 0.20) |
| Rechargement à chaud | Assets (fichiers) rechargés à chaud ; code Rust : feature `hotpatching` (expérimental) | À tester pour l'éditeur (phase « Éditeur ») |

## Ce qu'on construit pour les LOD (phase 4, prototypé dès les bancs d'essai)

1. **À l'import** d'un modèle (glTF venu de Blender) : génération automatique de LOD1 et LOD2 par simplification
   (`meshopt`), en respectant les bords d'UV et les normales ; option « LOD fait main » si l'artiste fournit
   `_LOD1`, `_LOD2` dans le fichier (prioritaire sur l'automatique).
2. **Imposteur** (image du modèle sous plusieurs angles) pour les bâtiments et arbres lointains.
3. Composant **`McfLod`** : on pose l'objet, il crée lui-même les entités LOD avec les bonnes
   `VisibilityRange` (distances par catégorie, réglables dans le catalogue). Personne n'a à le faire à la main.
4. **HLOD par cellule** : au-delà d'une distance, tous les petits objets d'une cellule de la carte sont remplacés
   par un seul maillage fusionné, généré à l'enregistrement de la carte.
5. Ombres : les LOD bas projettent les ombres lointaines ; petits objets sans ombre au-delà d'une distance.

## Budgets « mid poly » (proposition de départ, à valider par les bancs d'essai)

Triangles au LOD0 ; LOD1 ≈ 50 %, LOD2 ≈ 20 %, puis imposteur ou disparition.

| Catégorie | LOD0 (triangles) | Distances LOD1 / LOD2 / fin | Textures |
|---|---|---|---|
| Petit objet (bouteille, chaise) | 300 – 2 000 | 15 / 35 / 80 m | atlas partagé, 512 px |
| Mobilier urbain (lampadaire, banc, poubelle) | 1 000 – 5 000 | 25 / 60 / 150 m | 1 k, matériaux partagés |
| Véhicule | 30 000 – 60 000 | 30 / 80 / 300 m | 2 k |
| Personnage (corps + vêtements) | 25 000 – 45 000 | 15 / 40 / 150 m | 2 k |
| Bâtiment (extérieur) | 10 000 – 50 000 | 80 / 200 m / imposteur | trim sheets 2 k, Poly Haven |
| Intérieur (par pièce) | 20 000 – 60 000 | chargé seulement si joueur proche / dedans | idem |
| Arbre | 5 000 – 15 000 | 40 / 100 m / imposteur | 1 k |

**Mesure E-41 (a) du 2026-12-10** (serveur, `voir_monde --hors-ecran`, carte du jeu après E-39) : avec les fins du
tableau pour le décor (80 m petit objet, 150 m mobilier, 300 m grand objet), les triangles baissent peu (kavala
2 043 796 → 1 918 199, centre 4 052 986 → 3 889 497, rue 1 461 159 → 1 456 024) et les maillages visibles de moitié
(1 996 → 958, 2 559 → 1 167). Mais la disparition **se voit** : clôtures, bancs, lampadaires de la place, vus de haut à
≈ 165 m. Fin du décor ramenée à 600 m pour toutes les catégories ; les distances de fin du tableau restent à revoir
(critère de taille à l'écran), les seuils de LOD servent dès que les modèles ont des LOD.

Règles qui comptent plus que le nombre de triangles :

- **Partager maillages et matériaux** : c'est ce qui permet le regroupement automatique de Bevy.
- **Peu de matériaux par objet** (idéalement 1–2) : chaque matériau d'un objet = une partie à dessiner.
- Textures en **KTX2 compressé** avec mipmaps (jamais de PNG brut en jeu).
- **Atlas partagé d'une famille** (armes, petits objets ; décision de Boss, 2026-12-12) : images **externes** par
  URI relative, pas copiées dans chaque GLB. Le serveur d'assets charge une image une seule fois par chemin, pour
  tous les GLB (`bevy_gltf` `loader/mod.rs:2030`). Conditions :
  - un dossier d'atlas par famille, **sous la racine d'assets** (un `..` qui sort de la racine est refusé) ;
  - un fichier = un seul usage : couleur (sRGB) **ou** normale / ORM (linéaire). Les réglages du **premier**
    chargement (`is_srgb`, sampler) valent pour tous les GLB (test `same_asset_different_settings` de `bevy_asset`, PR amont bevyengine/bevy#21564) ;
  - le même sampler dans tous les GLB de la famille ;
  - formats lus : KTX2 (+ zstd) et PNG ; JPEG dans l'éditeur seulement ; pas de Basis ni de WebP.
- Lampes : **sans ombre par défaut**, l'ombre est une exception budgétée.

## Budget de triangles sans GPU (E-41, T1, 2026-12-10)

`voir_monde --sans-gpu` ouvre le monde sans application de rendu (`RenderPlugin` sans backend) : Bevy calcule la
visibilité (cône de vue, `VisibilityRange`) et `mcf_monde::rendu::budget` compte, sur le CPU, les triangles des
maillages visibles **de la caméra** (passe principale, sans les ombres). `--budget-triangles n` met le code de sortie
en erreur au-dessus de `n`. Ce compte ne se compare pas aux triangles du GPU (diagnostics de rendu : toutes les passes,
et seulement les maillages dont le pipeline est prêt) : comparer CPU à CPU, au même commit du moteur.

Commande (serveur, carte du jeu, assets de l'éditeur ; ≈ 3 s par vue) :

```text
voir_monde <carte> --cible x,z --recul r --hauteur h --images 120 --assets ~/assets-editeur --bati tout --sans-gpu \
    [--budget-triangles n]
```

Mesure de référence — moteur `25ce85b64` (main 0a6d3e167 + T1 : fin du décor à 600 m, sans les mipmaps de #171,
sans effet sur les triangles), carte du jeu `97e8e265`, 73 bâtiments modélisés, 483 objets de décor :

| Vue | Cadrage (cible, recul, hauteur) | Triangles (CPU, passe principale) | Maillages visibles (distincts) |
|---|---|---|---|
| rue | −11 330, 8 290 ; 35 m ; 1,7 m | 2 055 977 | 1 772 (1 361) |
| kavala | −11 145, 8 371 ; 150 m ; 70 m | 2 376 621 | 1 967 (349) |
| centre | −11 310, 8 340 ; 320 m ; 160 m | 4 213 513 | 2 557 (383) |

Ces valeurs sont la référence de l'étape (b) (LOD meshopt) : le gain se mesure avec la même commande, au même
cadrage et sur la même carte.

**Garde** : `mcf/tools/budget-triangles/garde.sh <voir_monde> <carte> <assets>` passe chaque vue de
`mcf/tools/budget-triangles/vues.txt` (cadrage et budget, fichier versionné) et échoue si une vue dépasse son budget.
Budget de départ = mesure + 5 % ; après (b), le baisser au nouveau niveau. Elle tourne sur le serveur de build (les
`.glb` ne sont pas dans git) : à lancer avant de fusionner un changement du rendu du bâti ou du décor.

## LOD automatiques en cache (E-41 b) — spec

But : moins de triangles au loin sans retoucher les `.glb`, sans allonger le chargement au 2e lancement, et une fin
du petit décor qui suit la **taille à l'écran** (pas une distance fixe).

**Quoi** (module `mcf_monde::rendu::lod_auto`, ajouté par `McfBatiPlugin`) :

1. Quand la scène d'un modèle (bâtiment ou décor) est prête et que le modèle **n'a pas** de nœuds `_LOD1`… faits
   main, chaque maillage (sauf `-col`, maillage à morph, moins de 256 triangles) demande ses LOD. Les `_LODn` faits
   main restent prioritaires : ils gardent le chemin actuel (`bandes_lod`).
2. Un maillage source (un même `AssetId<Mesh>`, partagé par toutes les copies du modèle) est simplifié **une
   fois**, en tâche de fond (`AsyncComputeTaskPool`) : `meshopt` 0.7.0, `simplify_with_attributes_and_locks`
   (normales pondérées 0,5 ; `LockBorder` : pas de fente entre deux primitives d'un même modèle ; coutures d'UV
   gardées par meshopt). LOD1 = 50 % des triangles, LOD2 = 20 %, erreur relative au plus 5 %. Un niveau qui ne
   gagne pas 15 % sur le précédent est abandonné.
3. Chaque niveau est un nouveau `Mesh` (sommets compactés), partagé par toutes les copies : le regroupement
   automatique de Bevy reste possible. Le maillage de chaque niveau est un enfant de l'entité du LOD0, avec son
   matériau (même poignée).
4. **Distance de passage** d'un niveau : la plus grande de (a) le seuil de la catégorie (tableau des budgets) et
   (b) la distance où l'erreur géométrique du niveau (m, échelle du modèle comprise) fait moins de 1 pixel à
   l'écran de référence (1080 lignes, champ vertical 45°, défaut de Bevy). Fondu croisé de `bandes_lod`. Un niveau
   qui commence après la fin de l'objet est abandonné.
5. **Fin du décor par taille à l'écran** : un objet du décor disparaît quand son diamètre fait moins de
   `ReglagesBati::pixels_fin` pixels (défaut 8) à l'écran de référence : `fin = 2 r / (pixels × 2 tan(22,5°) /
   1080)`, bornée entre 50 et 600 m, fondu de sortie = le plus petit de 80 m et 40 % de la fin. Exemple : cône
   (r 0,3 m) ≈ 98 m, banc (r 1,2 m) ≈ 390 m, lampadaire (r 4,1 m) : 600 m. Un niveau de LOD qui commencerait dans
   le fondu de sortie est abandonné. Les bâtiments gardent 1 400 m puis leur bloc.

**Cache sur disque** (`ReglagesLod::cache` : dossier donné par l'hôte ; `None` = pas de cache, calcul à chaque
lancement) :

- Clé = SHA-256 de : version de l'algorithme (`VERSION_LOD`), réglages (cibles, erreur, poids), puis données du
  maillage source (positions, normales, indices). Note : la consigne disait « SHA-256 du `.glb` ». La clé par
  maillage change si et seulement si l'entrée de la simplification change, ne lit pas les textures, et partage le
  résultat entre deux `.glb` qui portent le même maillage.
- Fichier `<cache>/lod/<clé en hexadécimal>.lod` : en-tête (`MCFLOD`, version, nombre de sommets et d'indices de la
  source), puis par niveau : erreur (m, échelle 1), nombre d'indices, indices `u32` (numérotation de la source).
  Écriture dans un fichier temporaire, puis renommage : deux instances du jeu ne se gênent pas.
- **Le cache est non fiable** (fichier local modifiable) : en-tête, version, tailles et chaque indice
  (`< nombre de sommets`, multiple de 3, pas plus d'indices que la source) sont vérifiés. Un fichier refusé est
  ignoré et refait. Aucun code n'est lu du cache : au pire une forme fausse à l'écran, jamais une exécution.
- Dossier de cache illisible ou plein : le calcul se fait quand même, l'échec d'écriture va au journal (`warn!`).

**Menaces et mesures** : cache altéré ou d'une autre version → validation stricte, version dans la clé et
l'en-tête ; deux instances en même temps → écriture atomique par renommage ; disque plein → pas de cache, pas
d'arrêt ; maillage énorme → simplification en tâche de fond (pas d'à-coup de l'image). Aucune donnée de joueur ni
de client dans ce cache : rien à isoler entre clients.

**Coût** : mémoire des maillages ≈ + 70 % pour les modèles simplifiés (LOD1 + LOD2), CPU et GPU. Une entité de
plus par niveau et par maillage. Nouvelle crate : `meshopt` 0.7.0 (MIT OU Apache-2.0, code C++ compilé par `cc`) ;
`sha2` est déjà dans l'arbre.

**Mesures pour fermer (b)** (serveur, carte `97e8e265`, même commit du moteur) :

- les 3 vues de `vues.txt` avant / après (CPU, passe principale) et les maillages visibles ;
- temps de préparation des LOD au 1er lancement (cache vide) et au 2e (cache plein), relevés par `voir_monde`
  (`--cache-lod <dossier>`) ;
- planche LOD0 / LOD1 / LOD2 de 6 bâtiments (`voir_monde --forcer-lod n`), vue par Boss AVANT la fusion ;
- puis `vues.txt` baissé au nouveau niveau (+ 5 %), garde verte.

**Hors de (b)** : l'éditeur (`mcf_editor` : ses modèles restent en LOD0), les imposteurs, le HLOD par cellule.
