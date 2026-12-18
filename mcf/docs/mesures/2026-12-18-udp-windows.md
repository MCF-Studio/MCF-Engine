# Serveur UDP du 18 décembre 2026

Code du banc `7aacca4d6`, profil de développement optimisé Windows, Ryzen 7 3700X,
serveur et huit fils de bots sur la même machine. Une grille de départ au pas de 4 m,
cinq secondes de chauffe et trente secondes de mesure par essai. Les 256 bots peuvent tous
se voir. Les paliers changent la fréquence de réplication selon la distance. Dans ce banc,
la quantification arrondit les trois coordonnées au centimètre.

| Bots | Hz visés | Envois | Positions | Hz obtenus | Moyenne (ms) | p99 (ms) | Maximum (ms) | Ticks hors budget | Descendant (ko/s/client) |
|---:|---:|---|---|---:|---:|---:|---:|---:|---:|
| 128 | 30 | Défaut | cm | 30,0 | 4,557 | 6,092 | 8,049 | 0 / 901 | 18,51 |
| 256 | 30 | Tous | f32 | 30,0 | 18,876 | 25,740 | 31,827 | 0 / 901 | 90,39 |
| 256 | 30 | Défaut | f32 | 30,0 | 15,858 | 21,733 | 26,212 | 0 / 901 | 56,14 |
| 256 | 30 | Défaut | cm | 30,0 | 17,798 | 21,833 | 24,140 | 0 / 900 | 36,69 |
| 256 | 60 | Défaut | cm | 57,4 | 17,280 | 26,386 | 33,320 | 1 005 / 1 722 | 67,80 |
| 256 | 60 | Essai | cm | 59,9 | 14,602 | 20,320 | 27,645 | 267 / 1 797 | 49,74 |

Par défaut, le moteur envoie à chaque tick jusqu’à 32 m, puis tous les 3 ticks jusqu’à 96 m
et tous les 6 ticks jusqu’à 250 m. L’essai à 60 Hz limite le plein débit à 12 m et demande
ensuite une mise à jour tous les 2, 6 et 12 ticks. Le p99 passe de 26,386 à 20,320 ms.
Il reste supérieur au budget de 16,67 ms. Ce réglage reste expérimental, sans changement
des valeurs par défaut du moteur. La fluidité de l’interpolation à distance reste à évaluer.

Le débit exclut les en-têtes IP et UDP. Le p99 est le temps sous lequel se situent 99 % des ticks.
Les positions quantifiées réduisent le débit à 30 Hz avec une hausse du coût moyen dans cet essai.
À 128 bots, les deux seuils de la feuille de route (p99 sous la moitié du budget et débit descendant
sous 40 ko/s/client) sont satisfaits sur ce banc réduit. À 256 bots, même à 30 Hz, le p99 dépasse
la moitié du budget. Les résultats d’un premier essai plus court restent dans les journaux
pour ne pas masquer les 3 dépassements sur 451 ticks à 256 bots et 30 Hz sans filtrage.

## Cible de 80 à 100 joueurs

**Garder 30 Hz pour la recette du jeu.** À 100 bots, avec envoi à chaque tick dans un rayon
de 400 m, le débit en `f32` laisse environ 5 ko/s par client avant le seuil proposé de 40 ko/s.
À 60 Hz, ce même profil dépasse le seuil dès 80 bots. Le temps de calcul reste dans le budget
dans les deux cas. Un seul passage par ligne, dans les conditions du banc réduit ci-dessus.

| Bots | Hz | Envois | Positions | Moyenne (ms) | p99 (ms) | Maximum (ms) | Ticks hors budget | Descendant (ko/s/client) |
|---:|---:|---|---|---:|---:|---:|---:|---:|
| 80 | 30 | 400 m | f32 | 2,660 | 3,522 | 4,333 | 0 / 901 | 28,38 |
| 100 | 30 | 400 m | f32 | 3,633 | 5,146 | 6,040 | 0 / 900 | 35,05 |
| 80 | 60 | 400 m | f32 | 2,704 | 3,912 | 7,089 | 0 / 1 801 | 56,61 |
| 100 | 60 | 400 m | f32 | 3,626 | 5,197 | 7,540 | 0 / 1 800 | 69,98 |
| 80 | 30 | Défaut | cm | 2,518 | 3,490 | 5,722 | 0 / 901 | 12,81 |
| 100 | 30 | Défaut | cm | 3,326 | 4,686 | 5,300 | 0 / 901 | 15,28 |
| 80 | 60 | Défaut | cm | 2,658 | 3,841 | 9,178 | 0 / 1 801 | 25,87 |
| 100 | 60 | Défaut | cm | 3,239 | 4,277 | 7,341 | 0 / 1 801 | 30,59 |

[Résultats bruts des huit passages](bruts/2026-12-18-cible-rp.log).

### Quatre cœurs et fréquence identique à 400 m

Sur le même PC, le serveur utilise un fil matériel sur chacun de quatre cœurs physiques.
Les bots utilisent les huit fils des quatre autres cœurs. Seul l’encodage des positions
change entre les deux séries à 30 Hz. Chaque avatar reste dans le rayon d’envoi à chaque tick.

| Bots | Positions | Moyenne (ms) | p99 (ms) | Maximum (ms) | Ticks hors budget | Descendant (ko/s/client) |
|---:|---|---:|---:|---:|---:|---:|
| 80 | f32 | 2,544 | 3,743 | 5,730 | 0 / 901 | 28,38 |
| 100 | f32 | 3,461 | 4,886 | 5,439 | 0 / 901 | 35,04 |
| 80 | cm | 2,453 | 3,458 | 4,656 | 0 / 901 | 16,68 |
| 100 | cm | 3,127 | 3,995 | 5,569 | 0 / 900 | 20,28 |

À 100 bots, les positions au centimètre réduisent le débit de 42,1 % à fréquence identique.
Le banc place les bots au voisinage de l’origine sur un sol plat. Les entiers à longueur
variable de `PositionReseau` prennent davantage de place loin du centre ou en altitude.
Vérifier le gain sur la carte et la fluidité des mouvements avant de changer le protocole.
[Résultats bruts sur quatre cœurs](bruts/2026-12-18-cible-rp-4-coeurs.log).

### Limites pour le jeu

Le jeu `b7719a1d` épingle le moteur `c847ed592`. Le serveur définit 30 Hz et **32 places**
par défaut dans `serveur/src/lib.rs`. Pour ouvrir 100 places, vérifier que
`RTL_JOUEURS_MAX=100` est effectivement chargé depuis `/srv/rtl/config/serveur.env`.
L’installateur crée le fichier avec `RTL_PERTINENCE_RAYON=400` s’il manque et conserve les
réglages existants. La configuration active du VPS n’a pas été consultée ni modifiée.

Le jeu ajoute le lacet et l’allure aux trois coordonnées dans `EtatPublic` et utilise
sa propre visibilité avec une marge de sortie. Les véhicules et objets interactifs
s’ajoutent au trafic. Les profils « Défaut » et « cm » sont des options du moteur
à évaluer dans le jeu. Aucun changement de protocole ou de fréquence n’a été déployé.

Dans le dépôt du jeu, `docs/mesures/2026-12-08_charge_bots.md` relève à 100 bots sur Linux
un p99 de 64,8 ms sur quatre cœurs et de 12,7 ms sur seize, sans carte ni base, serveur
`7cfe261b`. Il s’agissait d’une simulation de la contrainte CPU du VPS. Le prochain essai
doit reprendre les deux charges avec la version courante du jeu sur Linux, la carte,
les véhicules et le rayon réel, en foule dense puis avec des joueurs dispersés.
Le débit de ces archives inclut les en-têtes et utilise des Kio/s.

## Reproduire sur Windows

Depuis `mcf/`, après compilation de l’exemple `banc_charge` de `mcf_network` sur créneau autorisé,
utiliser PowerShell 7 et adapter le chemin du binaire. Les ports locaux et les clés sont temporaires.

```powershell
$exe = "$env:CARGO_TARGET_DIR/debug/examples/banc_charge.exe"
$outil = "./tools/banc-reseau/paliers.ps1"
foreach ($hz in 30,60) {
    & $outil -Binaire $exe -Clients 80,100 -Hz $hz -Pertinence -Paliers '400:1'
    & $outil -Binaire $exe -Clients 80,100 -Hz $hz -Pertinence -Quantification
}
# Masques propres à la topologie du 3700X testé, à adapter sur un autre système.
foreach ($cm in $false,$true) {
    & $outil -Binaire $exe -Clients 80,100 -Hz 30 -Pertinence -Paliers '400:1' -Quantification:$cm -MasqueServeur 0x55 -MasqueBots 0xff00
}

& $outil -Binaire $exe -Clients 256
& $outil -Binaire $exe -Clients 256 -Pertinence
& $outil -Binaire $exe -Clients 256,128 -Pertinence -Quantification
& $outil -Binaire $exe -Clients 256 -Hz 60 -Pertinence -Quantification
& $outil -Binaire $exe -Clients 256 -Hz 60 -Pertinence -Quantification -Paliers '12:1,32:2,96:6,250:12'
```

Le [contrôle hors ligne](../../tools/banc-reseau/cible_rp.py) accepte aussi le dossier
imprimé par le script Windows ou la sortie Linux de `paliers.sh` avec les charges `"80 100"`.
Pour chaque profil à la fréquence demandée, il exige les deux charges, au moins 30 secondes,
la fréquence affichée, les connexions, les avatars au dernier relevé de chaque bot et des entrées
sans rejet. Il applique les deux seuils proposés pour 128 joueurs au p99 et au débit moyen.
Le nombre de ticks hors budget est affiché séparément. Code de sortie 0 si tout passe,
1 en cas d’écart et 2 si les données sont invalides ou incomplètes.

```powershell
$controle = "./tools/banc-reseau/cible_rp.py"
$bruts = "./docs/mesures/bruts"
python -X utf8 $controle "$bruts/2026-12-18-cible-rp.log" --hz 30
python -X utf8 $controle "$bruts/2026-12-18-cible-rp-4-coeurs.log" --hz 30
# Échec attendu sur le débit du profil f32 à 60 Hz
python -X utf8 $controle "$bruts/2026-12-18-cible-rp.log" --hz 60
```

[Sorties du serveur et des bots](bruts/2026-12-18-udp-windows.log). Les compteurs Linux
du binaire sont indisponibles sous Windows (`NaN`). Les lignes `PROCESSUS` du script donnent
le CPU rapporté à un cœur et le pic résident observé sur la vie du serveur, chauffe comprise.
L’observateur des bots est désormais branché après l’initialisation. Le serveur relève le minimum
de connectés à chaque tick. Les diagnostics de déconnexion après l’arrêt du serveur ne décrivent
pas la période de mesure.

Un passage par configuration. Ces essais ne mesurent ni le serveur Linux de production ni un réseau
dégradé, ni les véhicules et les bâtiments du jeu. Les résultats Linux du 8 décembre sur une autre
machine et un autre profil ne constituent pas une référence de vitesse directement comparable.
