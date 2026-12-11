# Cycle jour / nuit + brume dans le jeu — spec courte

État : **proposition d'Engine, 2026-12-11, validée par Boss le même jour** (§ 4, § 8) ; relue par Game (6 écarts
intégrés le même jour, à relire par Game). Demande : Boss, après la PR #198. Le moteur fournit les briques ; le jeu possède l'horloge.

Types cités : PR #193 à #197 (`mcf_ambiance::cycle`, `fichier`, `lumieres`, éditeur) et PR #198 (brume en
demi-résolution, deux `[bevy-patch]`). Tant qu'elles ne sont pas fusionnées, les chemins renvoient aux branches
`ambiance/cycle-3d` (sommet de la pile #193 à #197) et `ambiance/brume-budget`.

## 1. Ce que le moteur fournit déjà

| Brique | Type (crate `mcf_ambiance`) | Rôle |
|---|---|---|
| Heure, entrée du cycle | `cycle::HeureDuMonde { jour: u32, heure: f32 }` (ressource) | jour continu depuis l'origine ; **heure du jeu** décimale [0, 24), celle que le jeu tire de `secondes_jeu` (§ 2). Le moteur en retire `decalage_heure_h` (lot 3f, § 3 bis) pour avoir l'heure solaire ; décalage absent = 0 → les deux heures sont égales. **Le moteur ne la fait jamais avancer.** Sans la ressource, le cycle ne fait rien. |
| Réglages astronomiques | `cycle::ReglagesCycle` | latitude 43,6° N, inclinaison 23,44°, 365 jours, mois lunaire 29,53 j |
| Lumière | `cycle::lumiere::ReglagesLumiereCycle` | soleil, lune « de jeu » 8 lux, ombres, courbe EV100, nuit lisible |
| Rendu (feature `rendu`) | `SoleilDuCycle`, `LuneDuCycle`, `ExpositionDuCycle`, `NuitLisibleDuCycle` | marques sur les lumières directionnelles et la caméra ; système `PostUpdate` de `McfAmbiancePlugin` |
| Ciel étoilé | `cycle::etoiles::EtoilesDuCycle`, `ReglagesEtoiles` | 4 000 étoiles, un appel de dessin, masqué le jour |
| Lampadaires, enseignes | `lumieres::AllumageDeNuit` (`Lampadaire`, `Enseigne`), `ReglagesAllumage` | à côté d'une `LumiereLocale` ; seuils −1° / +3° du soleil, la rue s'allume lampe par lampe |
| Brume du matin | `cycle::brume_matin::BrumeDuMatin { volume, compensation }`, `ReglagesBrumeMatin` | pose le `FogVolume` la nuit et le matin, le **retire** à densité 0 |
| Fichier d'ambiance | `fichier::FichierAmbiance` (JSON **version 2**) : `lire`, `lire_chemin`, `valider`, `inserer` | sections `cycle`, `lumiere_cycle`, `etoiles`, `allumage`, `brume_matin` ; validation stricte, taille bornée |
| Brume rapide (PR #198) | `bevy::light::VolumetricFogHalfResolution` (caméra) ; `VolumetricFog::step_count` | brume calculée en demi-résolution puis agrandie ; marche des lampes sautée sans `VolumetricLight` ponctuelle |

## 2. Qui remplit `HeureDuMonde` (proposition, protocole = Game)

Décision G-54 (Aroun, 2026-12-11) : **1 jour de jeu = 48 min réelles** (× 30), heure commune à tout le serveur ;
**8 h au démarrage** ; transitions nuit 19 h → 21 h, jour 5 h → 7 h ; l'admin décale l'heure (doc 13 du jeu).

- **Le serveur seul possède l'horloge.** Il la calcule depuis l'horloge réelle :
  `secondes_jeu = secondes_origine + (maintenant − instant_origine) × vitesse`. `secondes_origine`,
  `instant_origine` et `vitesse` sont gardés en base : un redémarrage ne remet pas l'heure à zéro. Une ligne par
  monde, migration versionnée dans `rtl_persistance`. À la création du monde : `secondes_origine` = 28 800 (8 h du
  jour 0). `instant_origine` et `maintenant` viennent de l'horloge de PostgreSQL (`now()`), jamais de celle de
  l'instance : l'heure reste la même avec N instances du serveur.
- **Changement par un admin** (vitesse ou heure) : **une seule transaction**. D'abord `secondes_origine` =
  `secondes_jeu` du moment et `instant_origine` = `now()`, puis la nouvelle vitesse ou la nouvelle heure
  (`secondes_origine` = heure demandée). Sans ce rebasage, un changement de vitesse multiplie aussi le temps passé
  depuis l'origine, et l'heure saute.
- **Message** (nouveau, dans `noyau/src/protocole.rs`) : `VERSION_PROTOCOLE` (définie dans `rtl_jeton_proto`,
  réexportée par `protocole.rs`) passe à la **version suivante** libre au moment de la fusion. Contenu :
  `HeureMonde { secondes_jeu: u64, vitesse: u16 }`. 10 octets. `vitesse` = 30 en jeu normal, 0 = heure figée.
  Le client en tire `jour = secondes_jeu / 86 400` et `heure = (secondes_jeu % 86 400) / 3 600`.
- **Fréquence** : à l'accueil (juste après `Bienvenue`), puis **1 fois par minute** (doc 26 § 6.3), et tout de suite
  après un changement par un admin. Débit : ≈ 0,2 octet/s par joueur.
- **Client** : il extrapole entre deux messages (`heure += dt × vitesse / 3 600`, calcul en `f64`). À chaque
  message : écart ≤ 2 min de jeu → rattrapage en 2 s ; écart plus grand (admin, reconnexion) → saut direct.
- Nom : ne pas confondre avec `Bienvenue::ambiance` (empreinte des **données d'ambiance** du doc 26 § 3.2 : PNJ,
  circulation). Le message s'appelle `HeureMonde`, pas « ambiance ».
- Avant le 1er message : pas de ressource `HeureDuMonde` → le cycle ne tourne pas. Le jeu garde l'écran de
  chargement jusqu'au 1er `HeureMonde`, **10 s au plus** ; après, erreur claire (« pas d'heure du serveur ») et
  retour au menu, pas d'attente sans fin. Aucune heure inventée par le client.

## 3. Réglages par défaut du jeu (fichier d'ambiance)

- Le jeu livre `ambiance/jeu.ambiance.json` (version 2), copie de
  `mcf/crates/mcf_ambiance/ambiance/defaut.ambiance.json` (branche `ambiance/cycle-3d`). Latitude 43,6° N gardée.
- Lecture au lancement du client : `FichierAmbiance::lire_chemin`, puis `inserer`. Fichier refusé → journal
  d'erreur + `FichierAmbiance::default()` (le jeu démarre quand même, avec les valeurs du moteur).
- Le fichier est du contenu **visuel** du client seulement : le serveur ne le lit pas. Le gameplay (feux, densités)
  lit l'heure du serveur, jamais ce fichier.
- Réglages à revoir sur la vraie carte (pas encore vus en jeu) : `lune_lux`, plancher de nuit lisible, seuils
  d'allumage, heures de la brume du matin.

## 3 bis. Saisons : question ouverte (doc 13 du jeu, via Boss à Aroun)

À × 30, une année de 365 jours de jeu dure ≈ 12 jours réels : avec `jour` continu, la durée du jour change tous les
≈ 3 jours réels, et les transitions de G-54 (5-7 h, 19-21 h) ne restent pas vraies (équinoxe : lever ≈ 6 h, coucher
≈ 18 h à 43,6° N). Règle pas encore décidée.

- **Aujourd'hui, le moteur ne peut pas figer le jour de l'année sans figer la lune** : `calculer` tire la position
  du soleil (saison), le temps sidéral (étoiles) **et** la phase de la lune du même temps continu
  `HeureDuMonde::jours_continus()`.
- **Lot 3f, validé par Boss (2026-12-11)** : utile quelle que soit la réponse d'Aroun (jour figé, ou jour
  changé par le calendrier du jeu) ; la lune reste indépendante du jour fixe. Petit, après la pile, avec le lot 3e. Deux champs dans `ReglagesCycle`
  (section `cycle` du fichier d'ambiance) :
  - `jour_fixe: Option<f32>` : si présent, la saison (déclinaison du soleil) et le ciel étoilé utilisent ce jour de
    l'année ; la phase de la lune avance toujours avec le temps continu ;
  - `decalage_heure_h: f32` : heure du jeu = heure solaire + décalage (comme l'heure d'été). Sans lui, midi est
    toujours à 12 h, et les transitions restent symétriques autour de midi.
- **Valeurs qui collent à G-54** (calcul de `lever_coucher`, 43,6° N) : `jour_fixe` = 121 (1er mai), déclinaison
  15,3°, lever 5,0 h et coucher 19,0 h **solaires** ; avec `decalage_heure_h` = +1 : **lever 6 h, coucher 20 h** du
  jeu, au milieu des transitions 5-7 h et 19-21 h.
- Règle des saisons du jeu : **G-95** (doc 13 du jeu), Boss la pose à Aroun. **En attendant G-95 : rien de
  décidé.** Le jeu ne code pas le cycle avant la décision (priorité de Boss : lots 2 et 3 d'abord). Le lot 3f
  donne seulement l'outil : champs à défaut absent / 0, les fichiers version 2 restent lisibles.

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

**Deux défauts de Bevy trouvés à l'essai du lot 3e (2026-12-11)**, corrigés par deux `[bevy-patch]` (branche
`ambiance/brume-viewport`, PR séparée du lot 3e). Le jeu en dépend : Haut ne marche pas sans eux.
1. **Lune + soleil = brume sans lumière** (touche le JEU). Bevy trie les lumières directionnelles avec les
   non volumétriques d'abord. La lune du cycle (sans `VolumetricLight`) passe alors devant le soleil, et le soleil
   n'éclaire plus la brume : la brume ne fait qu'assombrir l'image. Correctif : tri inversé
   (`crates/bevy_pbr/src/render/light.rs`). Pour Game : rien à coder. Seul le soleil reçoit `VolumetricLight` ;
   la lune n'en a pas besoin.
2. **Caméra dans un rectangle de la fenêtre** (vue 3D de l'éditeur, écran partagé éventuel) : la brume tombait sur
   de mauvais pixels. Correctif : `set_viewport` dans le passage de brume. Une caméra en plein écran n'est pas
   touchée.

Essais anti-retour : `demo_ambiance --scene aube --heure 6.75 --brume-demi` (lune présente) et
`--viewport x,y,l,h` (caméra dans un rectangle).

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

1. Serveur : horloge du monde en base (une ligne par monde, migration dans `rtl_persistance`, `now()` de
   PostgreSQL, 8 h du jour 0 à la création), message `HeureMonde` à l'accueil, chaque minute et après un changement
   admin.
2. Protocole : `HeureMonde` dans `noyau/src/protocole.rs`, version suivante de `VERSION_PROTOCOLE`, décodage borné
   (`vitesse` ≤ 3 600, `secondes_jeu` ≤ 2⁵³ pour rester exact en `f64`), ajout aux cibles de fuzzing.
3. Admin : commande « régler l'heure / figer » dans `rtl_admin_proto`, rôle admin seulement, journal d'audit,
   identifiant de requête (idempotence), bornes (`vitesse` ≤ 3 600, heure dans [0, 24)).
4. Client : système `Update` qui extrapole et écrit `HeureDuMonde` (§ 2) ; aucune heure avant le 1er message ;
   délai de 10 s puis erreur claire.
5. Client : `ambiance/jeu.ambiance.json` lu au lancement (§ 3).
6. Scène du client : `DirectionalLight` + `SoleilDuCycle`, `DirectionalLight` + `LuneDuCycle`, entité
   `EtoilesDuCycle`, caméra avec `NuitLisibleDuCycle` (hors ville) ou `ExpositionDuCycle` seul ; `AllumageDeNuit`
   sur les lampadaires et enseignes de la carte ; `BrumeDuMatin` sur les zones choisies (vallées, côte).
7. Menu graphique : réglage « ambiance » haut / bas (§ 4), par défaut **bas** tant que le cycle n'est pas mesuré.
   Moteur (lot 3e) : insérer `mcf_ambiance::qualite::QualiteAmbiance`, marquer la caméra `CameraAmbiance` et le
   soleil `SoleilAmbiance`, ne pas poser `VolumetricFog` ni `VolumetricLight` soi-même.
8. Gameplay qui dépend de l'heure (feux, densités, scripts `jeu.heure_du_monde()`) : lire l'heure du **serveur**.

## 8. Ce que fait Engine

1. Régler le conflit de #198 après les fusions, si besoin (contenu des `[bevy-patch]` inchangé).
2. Lot 3e (validé, après la fusion de la pile) : `QualiteAmbiance { Haut, Bas }` dans le moteur, test : bascule à chaud sans fuite
   d'entités ni de `FogVolume`. **Codé** (branche `ambiance/cycle-3e`) : `mcf_ambiance::qualite` — le jeu insère
   la ressource et marque sa caméra (`CameraAmbiance`) et son soleil (`SoleilAmbiance`) ; le moteur pose / retire
   `VolumetricFog` (pas 32) + `VolumetricFogHalfResolution` et `VolumetricLight` ; `BrumeDuMatin` ne pose aucun
   `FogVolume` en Bas. Sans la ressource : rien n'est touché. Éditeur : case « Brume haute qualité » (Météo →
   Heure du jour, cycle actif), nappe de brume du matin de 800 m qui suit la caméra 3D.
3. Sondes de reflet : trouver la cause des +0,4 Gio, la régler, mesure avant / après.
4. Au créneau de Boss : planche des 8 heures et coût GPU du cycle.
5. Lot 3f (validé par Boss, après la pile, avec le lot 3e ; § 3 bis) : `jour_fixe` et `decalage_heure_h` dans `ReglagesCycle`, tests : lune qui
   avance avec un jour figé ; lever 6 h / coucher 20 h pour 121 et +1.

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
| Commande admin rejouée ou absurde | identifiant de requête (idempotence), bornes sur `vitesse` et l'heure |
| Heures différentes entre N instances du serveur | instants pris sur `now()` de PostgreSQL, une ligne par monde |
| Écart client / serveur après une coupure | resynchronisation à chaque message, saut si l'écart > 2 min de jeu |

- **Isolation entre joueurs** : le message ne contient aucune donnée propre à un joueur.
