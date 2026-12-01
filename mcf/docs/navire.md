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

## Démo

`cargo run -p mcf_navire --example demo_navire --release` — Q/D barre, Z/S toile, 1-5 météo, clic droit caméra.

## Mesures (2026-11-30, voilier pirate, captures)

Construit : 105 m³, 37,9 t, 3 voiles / 117 m². Nuageux (vent 7 m/s), largue : 5,3 nd, gîte 3°. Tempête (vent
15 m/s au mât), vent de travers : 11,6 nd, gîte 15°. 10 tests de physique.

## Pas encore fait

Ombres des voiles (déformées seulement dans la passe principale), embruns d'étrave, collisions entre navires et
avec la côte, sillage plus blanc contre le soleil, cuisson du bois procédural du `.blend` en textures, la
goélette.
