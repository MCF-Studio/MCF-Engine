# Navires (`mcf_navire`)

Flottaison, voiles, gouvernail et sillage, **natifs** et corrélés à la météo (`mcf_meteo`) : même houle (Gerstner +
mer du vent FFT + vagues de bord), même vent (champ de vent avec rafales), même sur le serveur (physique sans
rendu, `default-features = false`).

## Utiliser un navire

```rust
App::new().add_plugins((
    DefaultPlugins, McfMeteoPlugin, McfOceanPlugin, McfMateriauMeteoPlugin,
    McfNavirePlugin, McfNavireRenduPlugin,
));
commands.spawn((
    WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset("bateaux/voilier_pirate.glb"))),
    NavireAuto::default(),   // carène, voiles, masse : déduites du modèle
    Barre::default(),        // ordres : barre (-1..1), voilure (0..1), réglage auto des voiles
));
```

Le jeu écrit `Barre` (joueur, IA, réseau) et lit `EtatNavigation` (vitesse en nœuds, allure, gîte, vent apparent)
et `Mouvement` (vitesses, pour le réseau).

## Conventions du modèle

- Avant vers **+X**, Y en haut, tribord vers +Z, mètres ; origine sous la quille (ou à la flottaison).
- Nœud de coque nommé `Coque…` (`NavireAuto::nom_coque`).
- Voiles reconnues au nom : voile, hunier, foc, misaine, perroquet, brigantine, trinquette, artimon, sail, jib.
  Type déduit de l'orientation (mince sur X : voile carrée ; mince sur Z : longitudinale).
- Vergues : `vergue` / `yard` dans le nom ; elles tournent avec la voile carrée juste en dessous.

## Ce qui est simulé

- Archimède et résistance de l'eau par tranche de carène (avant faible, travers fort : la quille).
- Voiles : portance / traînée selon l'incidence, réglage automatique (l'équipage borde à 30°/s), zone morte bout
  au vent, voiles carrées médiocres au près, excellentes vent arrière ; gîte par le couple du vent.
- Gouvernail : effet ∝ vitesse².
- `ReglagesNavigation::spectacle` (1,6 par défaut) : vitesses plus vives que le réel sans changer la logique.
- Rendu : voiles qui se gonflent selon la charge, fasèyent mal bordées, ondulent ; ris (la toile remonte vers la
  vergue) ; sillage d'écume + bras de Kelvin à l'étrave.

## Eau et coque

- **L'eau n'entre jamais dans la coque** (`mcf_meteo::coques`) : `NavireAuto` pose un `CoqueEtanche` (profil de la
  coque mesuré sur ses triangles, 48 stations × 24 hauteurs, section exacte à chaque hauteur). Le shader de l'océan
  rejette la surface dans ce volume, et au-dessus du pavois dans l'emprise du pont : une vague plus haute que le
  pavois s'ouvre autour du navire au lieu de noyer le pont. 16 coques à la fois (les plus proches de la caméra).
  Tout modèle peut porter `CoqueEtanche` (radeau, ponton, quai flottant).
- **Eau embarquée** (`eau_pont`, nœud `Pont` / `deck`, `NavireAuto::mots_pont`) : une vague qui passe le pavois
  verse de l'eau sur le pont (déversoir) ; elle court selon la gîte et le tangage (grille de 25 cm, tuyaux
  virtuels) et sort par les dalots à clapet. Rendu dans le matériau du pont lui-même (`PontMouille`, carte d'eau
  lue en `UV_1`, voir « eau locale » de `materiau_meteo.wesl`) : bois mouillé qui sèche par plaques, film qui court,
  rides et écume selon le courant, absorption puis eau trouble en profondeur (jusqu'à 0,6 m codés). Aucune couche
  par-dessus : la nappe translucide se lisait comme un calque plat (essai du 2026-12-02) ; elle ne reste qu'en
  repli sans matériau météo. Limite : les objets posés sur le pont (affûts) n'ont pas de ligne d'eau. La mer est celle que la physique a lue
  sous la coque (`Navire::eau_lue`) : aucune lecture de plus. Mesure (démo, tempête, release) : 139 / 137 / 175
  images/s sans, 153 / 159 / 153 avec. Une lecture exacte de la mer coûte ≈ 67 µs : ne jamais en faire par case.
- **Chutes d'eau** (`chutes`, rendu `dessiner_chutes`) : `EauPont` expose les débits du dernier pas (`deverse` par
  le pavois, `vidange` par les dalots, `mer_pont`). Un filet par sabord de décharge (un tous les 2 m, 35 cm) tombe
  du ras du pont jusqu'à la mer en longeant le bordé sans le traverser (profil `CoqueEtanche` majoré sur les cases
  voisines, 6 cm de décollement ; pas de sabord là où la coque ne couvre pas sa largeur) ; la lame qui passe le
  pavois tombe vers le pont. Rubans translucides, écume qui défile dans les UV (le matériau ne change jamais :
  le modifier à chaque image l'empêche d'être dessiné). Embruns `mcf_meteo` : gerbe au pavois, éclaboussure au
  pied des filets (`Embruns::ajouter` ; il faut une caméra `EmbrunsVagues`). Le débordement (pont → mer par
  le pavois) n'est pas dessiné : il n'arrive que pont noyé, état à corriger par la physique.
  Essai : `MCF_PRESET=clair MCF_EAU_PONT=0.15 MCF_SUIVI=4.71,0.12,13` (de profil, au ras de l'eau). Vu d'en haut,
  les filets sont cachés sous la préceinte : le pont n'est qu'à 0,65 m de l'eau.
- **Défaut connu (avant ce travail)** : par tempête, toile pleine, le voilier pirate embarque 60 à 90 m³ et passe
  sous les crêtes (pont noyé, coque masquée par la vague). C'est l'objet de l'étape suivante (poids, limite de
  charge, réduction de toile).
- Poids de l'eau embarquée (`Navire::charges`) : écrit mais **coupé** (`ReglagesNavigation::eau_embarquee_pese`) ;
  activé, un pont noyé fait chavirer le navire et la simulation diverge. À régler : sabords de décharge, inertie
  de l'eau.

## Vent : pavillon, girouette

- **Pavillon / flamme** (`pavillon`) : nœud nommé pavillon, drapeau, flamme, flag, pennant (`mots_pavillons`). Il
  flotte dans le vent apparent : il pend sans vent, ondule puis claque quand le vent forcit (`ReglagesPavillon`).
- **Girouette** (`Girouette`) : posée en tête du plus haut mât quand le navire n'a pas de pavillon
  (`NavireAuto::indicateur_vent` = `Auto`, ou `Girouette` pour toujours, `Aucun` pour rien). La pointe rouge indique
  d'où vient le vent.
- **Remplacer l'indicateur** : mettre `indicateur_vent: Aucun` (et vider `mots_pavillons` si besoin), puis poser le
  composant `Girouette { navire }` sur son propre modèle, enfant du navire : il est orienté tout seul. Ou lire
  `EtatNavigation::vent_apparent` pour un affichage à l'écran.

## Navigation simple / experte

- **Simple** : `Barre::reglage_auto = true`, l'équipage règle les voiles (30°/s) ; le joueur tient la barre et la
  toile.
- **Experte** : `reglage_auto = false`, le jeu écrit `Voile::reglage_deg` ; `voile::qualite_reglage` donne la part
  de la poussée optimale obtenue (0 à 1) pour guider le joueur, `Voile::faseyement` si la voile bat.
- Dans l'éditeur (onglet Carte, ⛵ Naviguer / N) : M bascule simple / experte, A / E bordent / choquent (AZERTY),
  rose des vents (vent apparent rouge, réel bleu) dans le tableau.

## Démo

`cargo run -p mcf_navire --example demo_navire --release` — Q/D barre, Z/S toile, 1-5 météo, clic droit caméra.

## Mesures (2026-11-30, voilier pirate, captures)

Construit : 105 m³, 37,9 t, 3 voiles / 117 m². Nuageux (vent 7 m/s), largue : 5,3 nd, gîte 3°. Tempête (vent
15 m/s au mât), vent de travers : 11,6 nd, gîte 15°. 10 tests de physique.

## Pas encore fait

Ombres des voiles (déformées seulement dans la passe principale), embruns d'étrave, collisions entre navires et
avec la côte, sillage plus blanc contre le soleil, cuisson du bois procédural du `.blend` en textures, la
goélette.

**Navire submersible (demande d'Aroun, 2026-12-02, pour le jeu pirate d'un collègue)** : un navire qui plonge sous
l'eau et refait surface (type « vaisseau fantôme »). Seulement sur demande, jamais par défaut : un composant
`Submersible` (réglages : profondeur max, vitesses de plongée / remontée) posé sur un modèle précis. Les autres
navires et véhicules ne changent pas. À prévoir avec : la coque étanche coupée pendant la plongée (l'eau doit entrer
et ressortir), l'eau embarquée vidée à la remontée (chutes depuis le pont, ruissellement des voiles), et **la vue
sous l'eau** (pas faite : brouillard d'absorption, rayons de lumière, caustiques, fond marin, particules, surface
vue d'en dessous). La vue sous l'eau est un travail de `mcf_meteo` qui servira aussi au joueur qui nage.
