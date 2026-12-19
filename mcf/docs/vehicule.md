# Véhicules terrestres (`mcf_vehicule`) — spec

Son dans l'éditeur (2026-12-04) : première synthèse procédurale du moteur, régime lu dans la transmission,
charge liée à l'accélérateur et bruit de roulement lié à la vitesse. Volume dans le tableau de conduite,
partagé avec les voiliers. Fondu hors focus, en pause et à la sortie du mode conduite. Une seule voix
pour le véhicule piloté ; bibliothèque de sons enregistrés et spatialisation des autres véhicules à prévoir.

Demande d'Aroun (2026-12-02) : monter vite dans un véhicule et conduire ; « la conduite, il ne faut pas la louper » ;
physique **dans le moteur**, pas dans le jeu ; camions pour le public d'Euro Truck Simulator 2 ; boîte auto **ou**
manuelle au choix du joueur. Décision moteur : ROADMAP, phase 7.

## Périmètre et ordre

1. **Voiture complète** (cette étape) : corps rigide, roues, suspensions, antiroulis, pneus, moteur, embrayage,
   boîte, différentiel, freins, frein moteur, direction, aides ; sol plat ou fonction `hauteur(x, z)` ; démo
   jouable `demo_vehicule` ; banc et tests de ressenti.
2. Sol réel : maillages `-col` et collision partagée avec les personnages (`mcf_collision`, repris du jeu).
3. Poids lourd : essieux multiples, cabine suspendue (second corps), ralentisseur, semi-remorque articulée.
4. Moto : inclinaison, contre-braquage, chute.
5. Chocs, monter / descendre, caméra de conduite, réseau (prédiction, réconciliation).

**Entrées (demande d'Aroun, 2026-12-02)** : clavier, **manette** et **volant** gérés par le moteur, pas par chaque
jeu. Module `entree` de `mcf_vehicule` : périphérique → `Commandes` (déjà analogiques, embrayage et rapport absolu
prévus). Clavier : rampes de direction / pédales, direction ramenée selon la vitesse. Manette : gâchettes
(gaz / frein), stick avec zone morte et courbe, vibrations (glissement, rupteur, chocs). Volant : axes et
boutons associés par profil (pédalier séparé ou combiné, embrayage, levier en H, palettes), étalonnage, angle de
rotation (900° → braquage réel, sans assistance de vitesse), **retour de force** (couple d'auto-alignement tiré
des pneus, vibreurs, chocs). Profils utilisateur = fichiers non fiables : validation stricte, valeurs bornées.
Retour de force : gilrs ne le fait pas pour les volants sous Windows ; à faire via Windows.Gaming.Input
(`RacingWheel`, crate `windows`, `cargo deny` avant) ou DirectInput. Matériel d'essai : manette Xbox (Aroun),
Thrustmaster T500 RS (volant PC/PS3, chez un ami : retour de force a priori par DirectInput ; prévoir un exécutable
de diagnostic autonome, axes + étalonnage + test du retour de force, à lui envoyer). Le serveur ne reçoit que des `Commandes`
bornées : le périphérique ne change rien au modèle de confiance.

Une seule base pour tout : un véhicule = un corps + des essieux + une transmission, **décrits par données**. Pas
trois physiques séparées.

## Repère

Convention du projet : **Y en haut, avant = −Z, droite = +X**, mètres, secondes, newtons. (Différent de
`mcf_navire`, dont l'avant est +X par héritage du modèle : ne pas copier.)

## Architecture

Comme `mcf_navire` : physique **sans rendu** (`McfVehiculePlugin`, utilisable par le serveur dédié), rendu en
feature `rendu` (roues qui tournent et braquent, suspensions visibles, construction depuis le glTF).

Dynamique écrite par nous, sans moteur physique généraliste : la main sur le ressenti, et un calcul reproductible
pour la réconciliation réseau. Pas fixe : `FixedUpdate` découpé en **sous-pas** (≈ 500 Hz) ; un pneu est un ressort
raide, il diverge à 60 Hz.

| Module | Rôle |
|---|---|
| `fiche` | Réglages d'un modèle (`<modele>.vehicule.json`), lecture et **validation stricte**. |
| `pneu` | Efforts du pneu : courbes de glissement longitudinal / latéral (Pacejka simplifié), combinés (ellipse d'adhérence), longueur de relaxation, mode « arrêt » sans tremblement. |
| `transmission` | Moteur (courbe de couple, inertie, ralenti, rupteur, pertes = frein moteur), embrayage, boîte à N rapports (point mort, marche arrière), boîte auto, différentiel (ouvert ou autobloquant). |
| `physique` | Corps rigide 6 DDL, suspensions (ressort, amortisseur, butées), antiroulis, intégration par sous-pas ; collisions de la caisse (décor solide, autres véhicules) et chocs. |
| `sol` | Ce que touchent les roues : trait `Sol` (lancer de rayon ou de sphère → point, normale, adhérence) ; plan, `hauteur(x, z)`, puis maillages. |
| `commandes` | Entrées du conducteur (accélérateur, frein, direction, frein à main, embrayage, rapport voulu), bornées. |
| `aides` | ABS, antipatinage, contrôle de stabilité, direction assistée selon la vitesse ; réglables d'arcade à simulation. |

Préférences du **joueur** (pas du véhicule) : `PreferencesConduite { boite: Auto | Manuelle, embrayage_auto, aides }`.

**Collisions** (spec : `vehicule-collisions.md`, mesures au § 9) : le terrain reste à `Sol::lancer` ; le décor
solide passe par `Sol::plans_contre_boite` (le jeu le fournit). `avancer_monde` avance tous les véhicules au même
sous-pas, dans l'ordre de leur identifiant réseau (`IdVehicule`) ; les contacts (décor, caisse contre caisse) sont
résolus ensemble par impulsions, dans un ordre fixe : même état d'entrée = même résultat au bit près. Sortie :
`Vehicule::choc` (le choc le plus fort du pas fixe : point, normale, impulsion en N·s, obstacle) et, dans le
plugin, le message `ChocSimule` (sons, dégâts, vibration de la manette ; le seuil est au jeu). Les véhicules
`PiloteExterne` ne passent pas par le plugin : le jeu appelle `avancer_monde` avec tous ses véhicules.

## Données (`<modele>.vehicule.json`)

Unités SI. Masse, centre de gravité, inerties (sinon estimées depuis la boîte englobante) ; par essieu : position,
voie, rayon de roue, ressort, amortisseur (compression, détente), course, antiroulis, braquage max, motricité,
part du freinage, frein à main ; pneus ; moteur (courbe de couple par points, ralenti, rupteur, inertie, pertes) ;
boîte (rapports, marche arrière, pont, temps de passage) ; différentiel.

Le schéma exact est le type `Fiche` (serde, `deny_unknown_fields`). Les chiffres de départ viennent des fiches
proposées par le jeu (`G:/MCF-Remember-this-life/docs/16_VEHICULES_FICHES.md`, **non validées par Aroun** : ordres
de grandeur, pas des cibles définitives).

## Permissions (qui fait quoi)

- **Serveur autoritaire** : la simulation qui compte est celle du serveur. Le client prédit son propre véhicule et
  se recale ; il ne décide jamais de la position.
- Seul l'**occupant du siège conducteur**, attribué par le serveur, envoie des `Commandes` pour ce véhicule. Les
  commandes d'un autre client pour ce véhicule sont ignorées et journalisées.
- Les passagers n'envoient rien au véhicule. Monter / descendre est une demande au serveur, qui vérifie la distance
  et la place libre.
- Les fiches sont des données de contenu (livrées avec le jeu ou un mod), jamais du code.

## Menaces et mesures

| Menace | Mesure |
|---|---|
| Fiche malveillante ou fausse (NaN, valeurs énormes, fichier géant, champs inconnus) | Taille ≤ 64 Kio, `deny_unknown_fields`, chaque nombre fini et dans ses bornes, ≤ 8 essieux, ≤ 24 rapports, ≤ 64 points de courbe ; refus avec un message clair, jamais de valeur par défaut silencieuse. |
| Client qui triche (vitesse, téléportation, véhicule d'un autre) | Serveur autoritaire ; seules les commandes du conducteur attribué sont lues, bornées à [−1, 1] / rapports existants. |
| Flot de commandes | Une commande retenue par pas (la dernière) ; le débit est celui du réseau, pas celui du client. |
| Divergence numérique (explosion, NaN) | Sous-pas, efforts et vitesses bornés, détection de NaN : le véhicule est remis au repos sur place et l'incident journalisé. |
| Tremblement / glissade à l'arrêt | Frottement statique des roues tenues par le frein (E7, section plus bas) ; tests dédiés. |

Isolation entre clients : un client ne pilote que le véhicule dont le serveur lui a donné le volant ; rien d'un
véhicule n'est écrit par un autre client.

## Critères (tests de l'étape 1, provisoires tant qu'Aroun n'a pas validé les fiches)

Berline de la fiche du jeu, sol plat sec : 0 → 100 km/h en boîte auto 9 s ± 1 ; 100 → 0 km/h en 36 à 40 m ;
diamètre de braquage 11 à 12 m ; arrêt : vitesse < 1 cm/s sur 10 s, sol plat et pente de 10 % frein à main serré ;
frein moteur nettement plus fort en rapport court ; aucun NaN ni divergence sur 10 min de conduite aléatoire.

## Frottement statique du pneu (C-2026-12-19-E7)

Constat (main 110da58f0) : `CourbePneu::efforts` calcule le glissement avec `vx / VITESSE_PLANCHER` sous 0,5 m/s.
À l'arrêt, l'effort est donc visqueux : il faut une vitesse pour tenir la pente. Mesure de Game : 6,2 cm en 60 s
sur une pente de 5 %, frein à main serré.

Décision :
- Une roue est **tenue** si son frein est serré (pédale, frein à main ou aide de maintien), si le frein l'arrête
  (rotation exactement nulle après le pas des freins) et si la vitesse du contact est sous 0,3 m/s.
- Les roues tenues donnent ensemble l'effort longitudinal qui annule la vitesse du **centre de masse** le long de
  leur axe en un sous-pas, toutes les autres forces comprises (pesanteur, suspensions, autres pneus, air). L'effort
  est partagé selon la charge des roues tenues.
- Chaque roue est bornée par `min(μ · adhérence du sol · Fz, (couple du frein − couple du moteur) / rayon)`.
  Au-delà, la roue glisse.
- Passage sans saut : effort tenu seul sous 0,15 m/s, puis smoothstep vers l'effort de la courbe jusqu'à 0,3 m/s
  (`pneu::effort_tenu`). Au-dessus de 0,3 m/s ou sans frein : la courbe seule, comme avant.
- Vitesse du centre de masse, pas du contact : le tangage sur les suspensions ne fait pas vibrer l'effort.
- **Sans état** : `EtatDynamique` ne change pas (protocole du jeu inchangé, rejouer reste au bit près).

- **Tenue latérale** (ajout de Boss) : une roue **arrêtée** (vitesse du contact et de la bande de roulement sous
  0,3 m/s), freinée ou non, tient aussi de côté, **sans gaz seulement**. L'effort latéral de la courbe reste compté
  (il amortit le lacet) ; s'y ajoute ce qui manque pour annuler la vitesse latérale du centre de masse, partagé
  selon la charge. Total de la roue borné par `μ · sol · Fz`, même passage sans saut. Sans gaz seulement : au
  démarrage roues braquées, cette tenue (sans le lacet) freinerait l'avance le long des roues avant.
- **Borne combinée** (retour de Boss : bornes séparées refusées, une roue en diagonale tiendrait √2 · μ · Fz) :
  pour chaque roue tenue, si `√(Fx² + Fy²) > μ · sol · Fz`, les deux composantes baissent dans la même proportion
  (`pneu::reduction_combinee`), facteur mêlé à 1 par le même smoothstep : sans saut au seuil de 0,3 m/s.

Tests (`tests/ressenti.rs`) : `frein_a_main_immobile_en_pente_5_et_15_pourcent` (avant vers le haut et vers le
bas, < 1 cm en 60 s, vitesse < 1 mm/s, rotation < 0,01 rad/s), `frein_a_main_glisse_au_dela_de_l_adherence`
(adhérence 0,05 sur 15 % : glisse, accélération < 2 m/s²), `en_travers_d_une_pente_de_15_pourcent` (< 1 cm en
60 s dans les deux sens ; glisse à l'adhérence 0,05), `en_diagonale_la_borne_porte_sur_la_norme` (45° sur 15 %,
quatre roues freinées : tient à μ · sol = 0,20, glisse à 0,13 alors que des bornes séparées tiendraient),
`pneu::tests::effort_tenu_borne_et_sans_saut`, `pneu::tests::la_tenue_combinee_reste_dans_le_cercle_d_adherence`.
Mesure avant / après : `mesure_virage_puis_arret` (virage au gaz 16 s, puis freinage à l'arrêt).

Mesures brutes (2026-12-19, profil dev, Windows, berline, pas de 1/64 s) — avant (main 110da58f0) → après :

| Essai | Avant | Après |
|---|---|---|
| Frein à main, pente 5 % (avant vers le haut), 60 s | 115,985 mm | 0,001 mm |
| Frein à main, pente 15 % / −5 % / −15 %, 60 s | (test arrêté au 1er échec) | 0,012 / 0,002 / 0,008 mm |
| Vitesse max de la caisse à l'arrêt (vibration) | 1,96 mm/s (5 %) | 0,016 à 0,053 mm/s |
| En travers 15 %, frein à main, 60 s | 197,735 mm | 0,002 mm (+15 %), 0,003 mm (−15 %) |
| En diagonale 45°, 15 %, μ · sol = 0,20, aide de maintien | 224,5 m en 20 s | 0,000 m |
| En diagonale, μ · sol = 0,13 (au-delà de l'adhérence combinée) | — | glisse, 212,7 m en 20 s |
| Frein à main, 15 %, adhérence 0,05 | 60,11 m en 10 s | 59,85 m en 10 s, accélération max 1,25 m/s² |
| Virage au gaz 16 s : centre / vitesse / lacet | (46,0732 ; −50,9494) m, 64,625 km/h, −0,56838 rad/s | (46,0725 ; −50,9503) m, 64,625 km/h, −0,56839 rad/s |
| Puis freinage, pédale relâchée sous 1 km/h : arrêt | 18,5625 s, (25,6660 ; −61,3206) m | 18,5625 s, (25,6643 ; −61,3225) m |

Écart du virage (< 1 mm en 16 s) : il vient de la pose à l'arrêt (3 s sans gaz, tenue latérale active) avant le
départ, pas du roulage. Empreinte de la scène de chocs (`tests/collisions.rs`) changée : B est arrêté au départ.

