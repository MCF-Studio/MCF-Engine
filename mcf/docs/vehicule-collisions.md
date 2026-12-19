# Collisions des véhicules (`mcf_vehicule`) — spec

Demande : priorité 2 de Boss (17/12), remontée de GameFixe et retour d'Aroun : « la caisse traverse les bâtiments
et les véhicules ». Spec écrite AVANT le code. Étape 5 de `vehicule.md` (chocs), partie physique seulement.

## 1. Constat (main 68714f4a6)

- `physique.rs` (fin de `sous_pas`) : seuls les 4 roues et les 8 coins de la caisse touchent le monde, par
  `Sol::lancer` vers le bas. Un coin enfoncé de plus de `SONDE_COIN_M` (0,5 m) sous un obstacle = « mur » : le
  lancer part sous le dessus de l'obstacle et ne trouve rien. La caisse traverse donc murs, poteaux, bâtiments.
- Aucun contact entre deux véhicules : `avancer` traite chaque véhicule seul (`lib.rs:118`).
- Contact actuel = ressort raide (400 kN/m). Il ne suffit pas pour un choc : une voiture de 1 500 kg à 20 m/s
  s'enfonce de 20 · √(1 500 / 400 000) ≈ 1,2 m dans un mur.

## 2. Décisions

1. **Le terrain reste à `Sol::lancer`** (roues + coins de caisse, inchangé). **Le décor solide** (bâtiments,
   murs, poteaux, glissières, maillages `-col`) passe par une nouvelle méthode du trait `Sol`, avec un corps par
   défaut vide : aucun code existant ne casse.
2. **Forme de la caisse** : une boîte orientée (OBB) tirée de `fiche.dimensions_m`, du bas de caisse (0,9 × rayon
   de roue) au toit. Plus tard, une fiche pourra donner 2 boîtes (cabine + caisse d'un camion). Pas de maillage
   convexe à cette étape.
3. **Contacts par impulsions** (vitesse), pas par ressort : impulsion normale qui annule la vitesse d'approche,
   restitution 0,1 (0 sous 1 m/s), frottement de Coulomb μ = 0,6 × adhérence (même valeur que la caisse
   aujourd'hui), impulsions cumulées et bornées, 4 itérations dans un ordre fixe.
4. **Sortie de l'enfoncement** par pseudo-vitesse séparée (n'ajoute pas d'énergie) : 20 % de l'enfoncement au-delà
   de 1 cm par sous-pas, plafond 2 m/s. Un véhicule apparu dans un mur en sort doucement, sans être lancé
   (rappel : « on rebondit dans tous les sens », 05/12).
5. **Requête du décor une fois par pas fixe**, pas à chaque sous-pas (500 Hz) : la boîte est gonflée du trajet
   du pas (|v| · dt) + 5 cm. Le moteur garde les plans reçus et teste les coins de la caisse contre eux à chaque
   sous-pas (calcul local, peu coûteux). Un mur fin est vu même à 40 m/s (0,67 m par pas à 60 Hz).
6. **Véhicule contre véhicule** : tout dans le moteur (OBB contre OBB, test des 15 axes séparateurs, jusqu'à
   4 points de contact par paire). Le jeu ne fournit rien. Les deux véhicules sont dynamiques (masse et inertie).
7. **Nouvelle entrée** `avancer_monde(&mut [EntreeVehicule], sol)` : `sous_pas` est coupé en deux (vitesses, puis
   positions). Entre les deux : contacts décor et contacts entre véhicules, pour tous les véhicules au même
   sous-pas. `Vehicule::avancer` reste (un véhicule seul, décor compris) pour les tests et les démos.
8. **Sortie pour plus tard** (sons, dégâts, vibration de manette) : un événement `ChocVehicule { point, normale,
   impulsion_ns, autre }` par pas fixe, l'impulsion la plus forte seulement. Pas de dégâts à cette étape.

## 3. Forme du trait (à implémenter par le jeu sur `MondeCollision`, via `SolDecor`)

```rust
/// Boîte orientée (monde).
pub struct Boite {
    pub centre: Vec3,
    pub rotation: Quat,
    /// Demi-tailles (m), repère de la boîte.
    pub demi: Vec3,
}

/// Plan du décor près d'une boîte : la boîte doit rester du côté de `normale`.
pub struct PlanDecor {
    /// Point de la surface de l'obstacle (monde).
    pub point: Vec3,
    /// Normale unitaire, de l'obstacle vers la boîte.
    pub normale: Vec3,
    /// Adhérence relative (1 = béton sec).
    pub adherence: f32,
    /// Identifiant stable de l'obstacle (élément, puis triangle) : sert au tri et aux sons.
    pub id: u64,
}

pub trait Sol {
    fn lancer(&self, origine: Vec3, direction: Vec3, longueur: f32) -> Option<Contact>;

    /// Ajoute à `sortie` les plans des obstacles solides du décor qui touchent `boite` (déjà gonflée par le
    /// moteur). Pas le terrain : il reste à `lancer`. Même décor + même boîte = même liste dans le même ordre
    /// (tri par `id`). Par défaut : aucun obstacle.
    fn plans_contre_boite(&self, boite: &Boite, sortie: &mut Vec<PlanDecor>) {
        let _ = (boite, sortie);
    }
}
```

Règles pour le jeu :
- OBB du décor : un plan par obstacle, la face de séparation la plus courte (axe séparateur de pénétration
  minimale). Plan infini : lui-même. Maillage `-col` : un plan par triangle touché, normale tournée vers le
  centre de la boîte.
- Au plus **16 plans** par appel (les plus enfoncés) ; le moteur ignore le reste et compte le dépassement.
- Aucune allocation exigée : `sortie` est vidée et réutilisée par le moteur.

## 4. Déterminisme (le serveur juge, le client conducteur prédit avec le même code)

- Même code, même ordre : véhicules triés par identifiant réseau stable, paires (id min, id max), plans triés par
  `id`, itérations en nombre fixe. Aucune itération de `HashMap`, aucun parallélisme dans la résolution.
- Opérations : seulement `+ − × ÷ sqrt` et `bevy::math::ops` (clippy l'impose déjà). Rust ne fusionne pas les
  multiplications-additions de lui-même. Point à vérifier avant le code : serveur Linux et client Windows doivent
  donner les mêmes bits pour `ops::sin/cos` (feature `libm` de Bevy, `Cargo.toml:734`) ; sinon l'activer pour le
  serveur et le client.
- Limite dite honnêtement : le client prédit son véhicule ; les autres véhicules viennent du serveur avec du
  retard. Un choc entre deux véhicules est donc prédit à peu près, puis la réconciliation corrige. Le bit à bit
  vaut pour un même état d'entrée (test ci-dessous), pas pour deux joueurs qui ne voient pas le même instant.

## 5. Menaces et mesures

| Menace | Mesure |
|---|---|
| Carte ou maillage `-col` non fiable : normale nulle, NaN, point lointain | Plan refusé si normale non finie ou ‖n‖ hors [0,99 ; 1,01], ou point à plus de 10 m de la boîte ; compteur d'incidents |
| Trop d'obstacles (zone dense, carte piégée) | 16 plans par boîte, 4 points par plan, 8 voisins par véhicule ; au-delà : ignoré et compté |
| Beaucoup de véhicules au même endroit (bouchon, abus) | Découpage en grille de 8 m, paires plafonnées ; coût mesuré à 100 véhicules (§ 6) |
| Divergence (énergie créée, véhicule lancé) | Restitution ≤ 0,1, pseudo-vitesse séparée et plafonnée, garde existante `VITESSE_MAX` / `ROTATION_MAX` |
| Client qui triche (position, choc inventé) | Le serveur seul applique les chocs ; le client envoie des `Commandes` (bornées), jamais un état |
| Traversée à grande vitesse | Boîte gonflée du trajet du pas ; test à 40 m/s contre un mur de 20 cm |

## 6. Coût visé (release, Ryzen 7 3700X, un cœur)

- Décor : requête ≤ 10 µs par véhicule et par pas fixe (côté jeu), contacts ≤ 10 µs par véhicule et par pas
  (10 sous-pas).
- Paire de véhicules en contact : ≤ 5 µs par pas ; paire sans contact : ≤ 0,2 µs.
- Serveur, 100 véhicules dans 200 × 200 m : ≤ 2 ms par pas fixe en tout (physique existante comprise à mesurer
  à part). Mesure dans `mcf_bench`, chiffres bruts dans ce fichier.

## 7. Critère de fin (code)

Tests dans `mcf_vehicule` (profil dev, `cargo test -p mcf_vehicule --lib -j 4`) :
1. Voiture à 15 m/s contre un mur (OBB) de face : elle ne passe jamais le plan du mur (enfoncement ≤ 5 cm),
   vitesse après choc ≤ 1,5 m/s.
2. Même mur à 30° : la voiture glisse le long, sans traverser.
3. Mur de 20 cm à 40 m/s : pas de traversée.
4. Voiture A pousse voiture B à l'arrêt : B avance, recouvrement ≤ 2 cm à chaque pas.
5. Déterminisme : 600 pas avec chocs, deux fois → états identiques bit à bit ; empreinte de l'état final écrite
   dans le test (même valeur attendue sous Linux à la CI de mise en prod).
6. Tests existants de `mcf_vehicule` inchangés.
Puis coût mesuré (§ 6) et essai à l'écran dans le jeu par Game (voiture contre bâtiment, contre voiture).

## 8. Ordre des étapes (un commit chacune)

1. `Boite`, `PlanDecor`, méthode par défaut du trait ; contact caisse / décor dans `Vehicule::avancer` ; tests 1 à 3.
   → GameFixe peut implémenter `plans_contre_boite` dès ce commit.
2. `sous_pas` coupé en deux, `avancer_monde`, OBB contre OBB, plugin passé à `avancer_monde` ; tests 4 et 5.
3. Événement `ChocVehicule`, mesure du coût, note dans `vehicule.md`.

## 9. État et mesures brutes

**Étape 1 (17/12)** : `Boite`, `PlanDecor`, `Sol::plans_contre_boite` (défaut vide), `plan_boite_contre_boite`
(axes séparateurs, pour les boîtes du décor du jeu), exemple `SolAvecBoites` (sol plan + murs). Contacts de la
caisse dans `Vehicule::avancer`. Ajout à la spec : **contact anticipé** — un coin encore devant le plan, qui
l'atteint pendant le sous-pas, a sa vitesse d'approche bornée à « écart / h ». Effet : enfoncement quasi nul,
mais la restitution 0,1 ne joue presque plus (le choc arrive à vitesse réduite) ; rebond mesuré ≤ 0,8 m/s.

Tests `tests/collisions.rs` (profil dev de `mcf/`, optimisé, `-j 4`, berline de référence, pas de 1/64 s) :

| Essai | Enfoncement max | Rebond max | Vitesse 0,1 s après choc | Traverse | Temps d'un pas (tout le véhicule) |
|---|---|---|---|---|---|
| Mur de face, 15 m/s | 0,0 m | 0,33 m/s | 0,19 m/s | non | 11,4 µs |
| Mur à 30°, 15 m/s | 0,04 mm | 0,0 | 8,26 m/s (glisse, 2,4 m vers +X) | non | 14,0 µs |
| Mur de 20 cm, 40 m/s | 0,008 mm | 0,78 m/s | 0,52 m/s | non | 11,8 µs |
| Posé 30 cm dans un mur | 7,5 mm après 2 s | — | vitesse max 0,54 m/s | — | — |

Pas mesuré : temps d'un pas SANS mur (base de comparaison), profil release, plusieurs véhicules (étape 3).
Mur à 30° : après le choc, les pneus en dérive de 30° freinent la caisse (1,4 m/s au bout de 2 s) ; normal.

**Étape 2 (17/12)** : `sous_pas` coupé en `vitesses` / `positions` ; `avancer_monde(dt, &mut [EntreeVehicule],
sol)` (tri par `id`, même sous-pas pour tous) ; `Vehicule::avancer` = `avancer_monde` avec un seul véhicule (même
code). Résolution commune : points du décor et points caisse contre caisse dans une seule liste, 4 passes, ordre
fixe. Caisse contre caisse : paires proches une fois par pas fixe (sphères gonflées du trajet relatif) ; normale par
`plan_boite_contre_boite` (boîte B gonflée du trajet du sous-pas : contact anticipé) ; points = coins de chaque boîte
dans l'autre (marge 2 cm + trajet), 4 au plus, les plus enfoncés ; arête contre arête : un point entre les deux
coins les plus avancés. Sortie de l'enfoncement partagée selon les masses. Plugin : composant `IdVehicule(u64)`
(identifiant réseau), sinon bits de l'`Entity` ; les véhicules `PiloteExterne` restent hors du plugin.

| Essai | Résultat brut |
|---|---|
| A pousse B (6 m/s + gaz 60 %, B sans maintien à l'arrêt), 4 s | recouvrement max **0,0000 m** ; B avance de 20,0 m ; A et B finissent ensemble à 8,72 m/s ; 38,3 µs par pas (2 véhicules, sur l'exécution du test) |
| 3 véhicules + mur, 600 pas, deux fois (2e fois entrées en ordre inverse) | états **identiques bit à bit** ; empreinte `0x681c4d39dcf556bc` (Windows) ; B poussé de 8,20 m ; 37,6 µs par pas (3 véhicules) |
| Tests 1 à 3 de l'étape 1 (même code par `avancer_monde`) | mêmes chiffres qu'à l'étape 1 (0,0 / 0,04 mm / 0,008 mm d'enfoncement) |

Pas mesuré : Linux (empreinte à comparer à la CI de mise en prod ; si elle diffère → feature `libm` de
`bevy_math`, décision de Boss), profil release, plus de 3 véhicules, coût par paire (étape 3). Les µs ci-dessus
viennent d'un seul passage, profil dev optimisé, PC chargé par d'autres builds : ordre de grandeur seulement.

**Étape 3 (17/12)** : `ChocVehicule { point, normale, impulsion_ns, autre: AutreChoc::{Decor(id), Vehicule(id)} }`
dans `Vehicule::choc` (le plus fort du pas fixe : impulsions normales additionnées par obstacle sur tous les points
et tous les sous-pas ; point et normale pondérés par l'impulsion). Plugin : message `ChocSimule { vehicule, choc }`.
Le choc est une sortie : il n'entre pas dans `EtatDynamique`, l'empreinte de la scène de chocs ne change pas
(`0x681c4d39dcf556bc`). Test `choc_contre_un_mur_de_face` : 15 m/s, somme 20 956 N·s pour masse × v = 21 750
(rapport 0,963), tout le choc tient en 1 pas fixe (pas 42).

Coût : exemple `cout_collisions` (`cargo run -p mcf_vehicule --example cout_collisions --release -j 4`), profil
release, un cœur, 1 280 pas de 1/64 s après 64 pas de chauffe, berline de référence, un seul passage :

| Scène | Véhicules | µs par pas fixe | µs par véhicule | Avec choc (dernier pas) | Incidents |
|---|---|---|---|---|---|
| 1 véhicule qui roule, sans décor | 1 | 23,6 | 23,6 | 0 | 0 |
| 1 véhicule qui roule, décor sans obstacle proche | 1 | 22,9 | 22,9 | 0 | 0 |
| 1 véhicule appuyé contre un mur (gaz 40 %) | 1 | 28,6 | 28,6 | 1 | 0 |
| 2 véhicules arrêtés, à 50 m | 2 | 42,7 | 21,4 | 0 | 0 |
| 2 véhicules arrêtés, côte à côte à 0,5 m (paire testée, sans contact) | 2 | 42,6 | 21,3 | 0 | 0 |
| 2 véhicules en contact (A pousse B freiné) | 2 | 67,3 | 33,6 | 2 | 0 |
| 100 véhicules qui roulent dans 200 × 200 m, sans décor | 100 | 2 403,8 | 24,0 | 31 | 0 |

Comparaison avec le § 6 :
- Contacts contre un mur : **5,0 µs** par véhicule et par pas (cible ≤ 10 µs) : **tenu**. Requête du décor côté
  jeu : pas mesurée ici (`SolAvecBoites` est un exemple, pas le décor du jeu).
- Paire proche sans contact : −0,10 µs (dans le bruit) (cible ≤ 0,2 µs) : **tenu**.
- Paire en contact : **24,6 µs** par pas (cible ≤ 5 µs) : **NON tenu, ×5**. L'écart compte aussi la différence de
  conduite (A en gaz, B freiné, contre 2 véhicules arrêtés) : le coût des seuls contacts n'est pas isolé.
- 100 véhicules : **2,40 ms** par pas (cible ≤ 2 ms) : **NON tenu**. Mais la physique sans collision coûte déjà
  ≈ 23 µs par véhicule, soit ≈ 2,3 ms pour 100 : les collisions ajoutent ≈ 0,1 ms. Le poste lourd est la
  physique existante (10 sous-pas, roues, transmission), pas les collisions.
- Décision de Boss (17/12) : seulement (a) maintenant — profiler la paire en contact (24,6 µs → cible 5 µs) sans
  changer le comportement (empreinte bit à bit inchangée, `0x681c4d39dcf556bc`).
- Pistes ouvertes, pour plus tard (décision de Boss du 17/12) :
  - (b) serveur : moins de sous-pas pour les véhicules loin des joueurs ;
  - (c) serveur : plusieurs cœurs, par îlots de véhicules qui ne se touchent pas (l'ordre reste fixe dans un îlot).

Pas mesuré : Linux (empreinte), décor réel du jeu (requête `plans_contre_boite` de GameFixe), plusieurs passages
(un seul passage, écart-type inconnu), 100 véhicules avec décor dense.

## 10. Obstacle cassable : `Sol::impulsion_max_ns` (session Fable, 2026-12-19, lot 1 de la destruction)

Spec : `destruction.md` § 4.2. Décision de Boss (3) ; Engine relit ce commit.

- Méthode de plus sur le trait `Sol`, avec un corps par défaut : `impulsion_max_ns(&self, id: u64) -> f32`, infinie
  par défaut. Le jeu ne change rien à son code. `PlanDecor`, `ChocVehicule` et `EtatDynamique` ne changent pas.
- Le solveur borne la somme des impulsions normales d'un obstacle, par véhicule, sur le pas fixe (tous les points,
  tous les sous-pas). Quand la somme atteint 99,99 % du maximum, l'obstacle a cédé : il ne donne plus ni point de
  contact ni sortie d'enfoncement à ce véhicule jusqu'à la fin du pas.
- Sortie : `Vehicule::decor_cede` (chocs des obstacles qui ont cédé pendant le pas, tampon réutilisé, 8 au plus) et
  `Vehicule::decor_cede_ignores` (compteur au-delà de 8). L'appelant retire l'obstacle avant le pas suivant.
- Sortie de plus (décision B de Boss, 2026-12-19) : `Vehicule::decor_touche`, les chocs des obstacles à maximum fini
  touchés pendant le pas **sans** céder, et `Vehicule::decor_touche_ignores`. Même régime : tampon réutilisé, 8 chocs
  au plus, compteur au-delà, aucune allocation par pas. Un obstacle est dans une seule des deux listes. Raison :
  `Vehicule::choc` garde seulement le choc le plus fort du pas ; un mur heurté plus fort au même pas cachait le choc
  d'un poteau cassable. Deux listes et pas une seule : un choc non cédé ne prend jamais la place d'un signal de
  rupture, et `decor_cede` garde son sens (chaque choc de cette liste est une rupture). Aucun calcul du solveur ne
  change : ces listes sont des sorties.
- Obstacle infini : aucun budget n'est créé, le calcul est le même. Preuve : l'empreinte de la scène de chocs reste
  `0xfaad3498460f780b`, et le poteau infini donne le même état, au bit près, par le corps par défaut du trait et
  par la valeur écrite à la main.

Mesures brutes (`cargo test -p mcf_vehicule --test decor_cassable -- --nocapture`, profil dev, Windows, pas fixe de
1/30 s, berline ramenée à 1 400 kg, sans commande, poteau à 1 m devant la caisse) :

| Essai | Résultat |
|---|---|
| Poteau de 6 000 N·s, 50 km/h | rupture au pas 2 ; vitesse 13,163 → **9,007 m/s (32,43 km/h)** pendant le pas de la rupture : perte de 4,155 m/s pour un seuil / masse de 4,286 ; impulsion du choc 6 000,0 N·s ; 8,772 m/s à 0,5 s du départ |
| Le même, perte depuis le départ | 4,881 m/s. La voiture a déjà perdu 0,726 m/s en 2 pas **avant** le poteau (aucune commande, 1er rapport : frein moteur). Cette part n'est pas due au poteau |
| Poteau de 6 000 N·s, 10 km/h | le poteau tient : choc le plus fort 2 998,9 N·s, somme 3 199,2 N·s sur 3 pas, enfoncement 0,03 mm, arrêt |
| Poteau fixe (maximum infini), 50 km/h | arrêt : choc le plus fort 19 428,4 N·s, somme 22 726,0 N·s sur 9 pas, enfoncement 0,18 mm |
| Maximum pas un nombre | état identique au poteau fixe, au bit près |
| Maximum nul ou négatif | état identique à une scène sans poteau, au bit près ; aucun choc |
| 9 poteaux de 10 N·s au même pas | 8 chocs gardés, 1 compté, capacité du tampon 8 (pas d'allocation de plus) |
| Rupture deux fois | bilans identiques, au bit près |
| Mur fixe à droite + poteau de 1 000 000 N·s devant, au même pas (décision B) | berline à 3 m/s vers le poteau, glissade de 8 m/s vers le mur, écart du poteau 0,20 m : au pas 2, mur 9 269,3 N·s (`Vehicule::choc`), poteau 2 477,2 N·s (`Vehicule::decor_touche`). `decor_cede` vide, capacité du tampon 8, deux passages identiques au bit près |

Pas mesuré : coût par pas avec des obstacles cassables, plusieurs véhicules contre le même obstacle, poteau heurté de
biais, Linux.

**Étape 5 du lot 1 (2026-12-19)** — deux changements dans `mcf_vehicule`, à relire par Engine :

- `Sol::impulsion_max_vehicule_ns(&self, id: u64, vehicule: u64) -> f32` : méthode de plus, avec un corps par
  défaut qui rend `impulsion_max_ns(id)`. Le moteur lit celle-ci, avec `EntreeVehicule::id` (0 pour
  `Vehicule::avancer`). Elle sert à l'épisode de choc par paire (véhicule, obstacle) de `mcf_destruction`
  (`destruction.md` § 4.2) : le choc à cheval sur deux pas fixes est traité là. Calcul inchangé par défaut.
- Tampon `budgets` réutilisé (condition de Boss : aucune allocation par pas) : champ privé de `Vehicule`, prêté au
  pas fixe par le premier véhicule de la liste triée, vidé et pas recréé. Test
  `physique::tests::tampon_des_budgets_reutilise` (même adresse et même capacité d'un pas à l'autre).
  `points`, `chocs`, `commandes`, `corps` et `enfonces` allouent encore (liste dans `destruction.md` § 4.2).

Preuve : `cargo test -p mcf_vehicule --lib --tests -j 1` = 88 tests verts, empreinte de la scène de chocs
inchangée (`0xfaad3498460f780b`).

