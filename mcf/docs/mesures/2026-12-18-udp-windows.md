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

## Reproduire sur Windows

Depuis `mcf/`, après compilation de l’exemple `banc_charge` de `mcf_network` sur créneau autorisé,
utiliser PowerShell 7 et adapter le chemin du binaire. Les ports locaux et les clés sont temporaires.

```powershell
$exe = "$env:CARGO_TARGET_DIR/debug/examples/banc_charge.exe"
$outil = "./tools/banc-reseau/paliers.ps1"
& $outil -Binaire $exe -Clients 256
& $outil -Binaire $exe -Clients 256 -Pertinence
& $outil -Binaire $exe -Clients 256,128 -Pertinence -Quantification
& $outil -Binaire $exe -Clients 256 -Hz 60 -Pertinence -Quantification
& $outil -Binaire $exe -Clients 256 -Hz 60 -Pertinence -Quantification -Paliers '12:1,32:2,96:6,250:12'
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
