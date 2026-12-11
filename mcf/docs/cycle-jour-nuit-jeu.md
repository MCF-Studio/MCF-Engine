# Cycle jour / nuit + brume dans le jeu — spec courte

État : **proposition d'Engine, 2026-12-11, validée par Boss le même jour** (§ 4, § 8) ; protocole et code du jeu :
à valider par Game. Demande : Boss, après la PR #198. Le moteur fournit les briques ; le jeu possède l'horloge.

Types cités : PR #193 à #197 (`mcf_ambiance::cycle`, `fichier`, `lumieres`, éditeur) et PR #198 (brume en
demi-résolution, deux `[bevy-patch]`). Tant qu'elles ne sont pas fusionnées, les chemins renvoient aux branches
`ambiance/cycle-3d` (sommet de la pile #193 à #197) et `ambiance/brume-budget`.

## 1. Ce que le moteur fournit déjà

| Brique | Type (crate `mcf_ambiance`) | Rôle |
|---|---|---|
| Heure, entrée du cycle | `cycle::HeureDuMonde { jour: u32, heure: f32 }` (ressource) | jour continu depuis l'origine ; heure solaire décimale [0, 24). **Le moteur ne la fait jamais avancer.** Sans la ressource, le cycle ne fait rien. |
| Réglages astronomiques | `cycle::ReglagesCycle` | latitude 43,6° N, inclinaison 23,44°, 365 jours, mois lunaire 29,53 j |
| Lumière | `cycle::lumiere::ReglagesLumiereCycle` | soleil, lune « de jeu » 8 lux, ombres, courbe EV100, nuit lisible |
| Rendu (feature `rendu`) | `SoleilDuCycle`, `LuneDuCycle`, `ExpositionDuCycle`, `NuitLisibleDuCycle` | marques sur les lumières directionnelles et la caméra ; système `PostUpdate` de `McfAmbiancePlugin` |
| Ciel étoilé | `cycle::etoiles::EtoilesDuCycle`, `ReglagesEtoiles` | 4 000 étoiles, un appel de dessin, masqué le jour |
| Lampadaires, enseignes | `lumieres::AllumageDeNuit` (`Lampadaire`, `Enseigne`), `ReglagesAllumage` | à côté d'une `LumiereLocale` ; seuils −1° / +3° du soleil, la rue s'allume lampe par lampe |
| Brume du matin | `cycle::brume_matin::BrumeDuMatin { volume, compensation }`, `ReglagesBrumeMatin` | pose le `FogVolume` la nuit et le matin, le **retire** à densité 0 |
| Fichier d'ambiance | `fichier::FichierAmbiance` (JSON **version 2**) : `lire`, `lire_chemin`, `valider`, `inserer` | sections `cycle`, `lumiere_cycle`, `etoiles`, `allumage`, `brume_matin` ; validation stricte, taille bornée |
| Brume rapide (PR #198) | `bevy::light::VolumetricFogHalfResolution` (caméra) ; `VolumetricFog::step_count` | brume calculée en demi-résolution puis agrandie ; marche des lampes sautée sans `VolumetricLight` ponctuelle |

## 2. Qui remplit `HeureDuMonde` (proposition, protocole = Game)

Décision G-54 (Aroun, 2026-12-11) : **1 jour de jeu = 48 min réelles** (× 30), heure commune à tout le serveur.

- **Le serveur seul possède l'horloge.** Il la calcule depuis l'horloge réelle :
  `secondes_jeu = secondes_origine + (maintenant − instant_origine) × vitesse`. `secondes_origine`,
  `instant_origine` et `vitesse` sont gardés en base : un redémarrage ne remet pas l'heure à zéro.
- **Message** (nouveau, dans `noyau/src/protocole.rs`, `VERSION_PROTOCOLE` incrémentée) :
  `HeureMonde { secondes_jeu: u64, vitesse: u16 }`. 10 octets. `vitesse` = 30 en jeu normal, 0 = heure figée.
  Le client en tire `jour = secondes_jeu / 86 400` et `heure = (secondes_jeu % 86 400) / 3 600`.
- **Fréquence** : à l'accueil (juste après `Bienvenue`), puis **1 fois par minute** (doc 26 § 6.3), et tout de suite
  après un changement par un admin. Débit : ≈ 0,2 octet/s par joueur.
- **Client** : il extrapole entre deux messages (`heure += dt × vitesse / 3 600`, calcul en `f64`). À chaque
  message : écart ≤ 2 min de jeu → rattrapage en 2 s ; écart plus grand (admin, reconnexion) → saut direct.
- Nom : ne pas confondre avec `Bienvenue::ambiance` (empreinte des **données d'ambiance** du doc 26 § 3.2 : PNJ,
  circulation). Le message s'appelle `HeureMonde`, pas « ambiance ».
- Avant le 1er message : pas de ressource `HeureDuMonde` → le cycle ne tourne pas. Le jeu garde l'écran de
  chargement jusqu'au 1er `HeureMonde`. Aucune heure inventée par le client.

## 3. Réglages par défaut du jeu (fichier d'ambiance)

- Le jeu livre `ambiance/jeu.ambiance.json` (version 2), copie de
  `mcf/crates/mcf_ambiance/ambiance/defaut.ambiance.json` (branche `ambiance/cycle-3d`). Latitude 43,6° N gardée.
- Lecture au lancement du client : `FichierAmbiance::lire_chemin`, puis `inserer`. Fichier refusé → journal
  d'erreur + `FichierAmbiance::default()` (le jeu démarre quand même, avec les valeurs du moteur).
- Le fichier est du contenu **visuel** du client seulement : le serveur ne le lit pas. Le gameplay (feux, densités)
  lit l'heure du serveur, jamais ce fichier.
- Réglages à revoir sur la vraie carte (pas encore vus en jeu) : `lune_lux`, plancher de nuit lisible, seuils
  d'allumage, heures de la brume du matin.

## 4. Réglage graphique « ambiance » : haut / bas

| | **Haut** | **Bas** |
|---|---|---|
| Atmosphère et ciel physique de Bevy | oui | oui |
| Soleil, lune, exposition, étoiles, allumage de nuit | oui | oui |
| `VolumetricFog` sur la caméra | oui, `step_count` = **32** | **non** |
| `VolumetricFogHalfResolution` | **oui** | — |
| Boîtes de brume (`BrumeDuMatin`, brumes de zone) | oui | non posées (aucun `FogVolume`) |
| `VolumetricLight` sur une lampe ponctuelle | **interdit** (relance la 2e marche, voir § 5) | — |

Le changement de réglage se fait à chaud : ajouter / retirer les composants de la caméra et les boîtes. Proposition
d'Engine : une ressource `mcf_ambiance::QualiteAmbiance { Haut, Bas }` qui fait ce changement dans le moteur
(lot 3e, petit), pour que le jeu et l'éditeur ne le codent pas deux fois. **Validé par Boss (2026-12-11)** : bascule
à chaud, jeu + éditeur, après la fusion de la pile #193 à #198. **Bas par défaut** tant que le cycle n'est pas
mesuré ; Haut par défaut quand la mesure du cycle tient le budget (décision de Boss).

## 5. Coût mesuré (brut)

Mesures du 2026-12-11, RTX 3060 Ti, Vulkan, 1920 × 1080, 30 s, `mesurer-discret.ps1`, passe
`volumetric_lighting`, moyenne / p99 / pic en ms (détail et réserves : `mcf/docs/ambiance.md`, PR #198) :

| Scène | `main` avant #198 | A (brume pleine) | A + demi-résolution | **Haut** (A + demi + pas 32) |
|---|---|---|---|---|
| aube (5 boîtes) | 6,54 / 7,54 / 7,84 | 3,65 / 4,15 / 4,30 | 1,23 / 1,46 / 1,56 | **0,78 / 1,05 / 1,19** |
| ville (4 boîtes) | 3,68 / 4,73 / 5,11 | 2,05 / 2,74 / 3,12 | 0,72 / 1,10 / 1,43 | **0,43 / 0,48 / 1,05** |

- **Bas** : brume = 0 ms (pas de passe). Le coût de l'atmosphère seule n'est **pas isolé** ; repère : image GPU
  totale sans brume, 2,78 ms (aube) et 2,55 ms (ville), atmosphère comprise.
- **Pas encore mesuré** : le cycle lui-même (étoiles, ombres de la lune, allumage). Reste à faire au créneau de
  Boss : planche des 8 heures et coût GPU (`ny --heure …`).
- Réserves : la mesure « Haut » avec un seul réglage de densité ; les images par seconde de l'aube sont plafonnées
  à 60 (ancien lancement), celles de la ville non (lancement par WMI) : ne pas comparer aube et ville entre elles.
- Le gain A vient de l'absence de `VolumetricLight` sur les lampes ponctuelles. Une seule lampe qui en porte une →
  la 2e marche revient pour toute la vue.

## 6. Sondes de reflet : pas en jeu pour l'instant

`mcf_ambiance::sondes::SondeReflet` coûte +0,24 ms GPU (scène `ny`), mais la **mémoire du processus passe de
0,45 à 0,85 Gio** avec 5 sondes, cause pas trouvée (cubes ≈ 10 Mo). **Le jeu ne pose aucune `SondeReflet`** tant
qu'Engine n'a pas trouvé et réglé cette cause (tâche Engine, § 8). Rue mouillée en attendant : sans reflet.

## 7. Ce que Game doit coder

1. Serveur : horloge du monde gardée en base (`secondes_origine`, `instant_origine`, `vitesse`), message
   `HeureMonde` à l'accueil, chaque minute et après un changement admin.
2. Protocole : `HeureMonde` dans `noyau/src/protocole.rs`, `VERSION_PROTOCOLE` incrémentée, décodage borné
   (`vitesse` ≤ 3 600, `secondes_jeu` ≤ 2⁵³ pour rester exact en `f64`), ajout aux cibles de fuzzing.
3. Admin : commande « régler l'heure / figer » dans `rtl_admin_proto`, rôle admin seulement, journal d'audit.
4. Client : système `Update` qui extrapole et écrit `HeureDuMonde` (§ 2) ; aucune heure avant le 1er message.
5. Client : `ambiance/jeu.ambiance.json` lu au lancement (§ 3).
6. Scène du client : `DirectionalLight` + `SoleilDuCycle`, `DirectionalLight` + `LuneDuCycle`, entité
   `EtoilesDuCycle`, caméra avec `NuitLisibleDuCycle` (hors ville) ou `ExpositionDuCycle` seul ; `AllumageDeNuit`
   sur les lampadaires et enseignes de la carte ; `BrumeDuMatin` sur les zones choisies (vallées, côte).
7. Menu graphique : réglage « ambiance » haut / bas (§ 4), par défaut **bas** tant que le cycle n'est pas mesuré.
8. Gameplay qui dépend de l'heure (feux, densités, scripts `jeu.heure_du_monde()`) : lire l'heure du **serveur**.

## 8. Ce que fait Engine

1. Régler le conflit de #198 après les fusions, si besoin (contenu des `[bevy-patch]` inchangé).
2. Lot 3e (validé, après la fusion de la pile) : `QualiteAmbiance { Haut, Bas }` dans le moteur, test : bascule à chaud sans fuite
   d'entités ni de `FogVolume`.
3. Sondes de reflet : trouver la cause des +0,4 Gio, la régler, mesure avant / après.
4. Au créneau de Boss : planche des 8 heures et coût GPU du cycle.

## 9. Permissions et menaces

- **Qui voit / change quoi** : l'heure est la même pour tous les joueurs (G-54). Seul le serveur la calcule. Seul un
  admin la change, par `rtl_admin_proto`, avec journal d'audit. Le client ne l'envoie jamais.
- **Menaces et mesures** :

| Menace | Mesure |
|---|---|
| Client qui triche sur l'heure (nuit pour se cacher, feux) | effet visuel local seulement ; le gameplay lit l'heure du serveur |
| Message `HeureMonde` déformé ou énorme | décodage borné (§ 7.2), fuzzing du protocole |
| Fichier d'ambiance piégé (contenu non fiable) | `FichierAmbiance::lire` : taille bornée, `deny_unknown_fields`, `valider` ; aucun code exécuté |
| Admin qui abuse (heure figée) | rôle admin requis, journal d'audit |
| Écart client / serveur après une coupure | resynchronisation à chaque message, saut si l'écart > 2 min de jeu |

- **Isolation entre joueurs** : le message ne contient aucune donnée propre à un joueur.
