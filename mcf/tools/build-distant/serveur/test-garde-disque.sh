#!/bin/bash
# Test de la garde disque de mcf-lancer (E-42), sur des places simulées dans un dossier temporaire.
# Lancer : bash test-garde-disque.sh (serveur ou tout Linux). Aucun vrai dossier de ~/cibles n'est touché.
set -euo pipefail
ici=$(cd "$(dirname "$0")" && pwd)
MCF_LANCER_FONCTIONS=1 source "$ici/mcf-lancer"
set +e

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
echecs=0
verifier() { # <description> <condition…>
  local d=$1; shift
  if "$@"; then echo "ok   : $d"; else echo "ÉCHEC : $d"; echecs=$((echecs + 1)); fi
}
gros() { mkdir -p "$(dirname "$1")"; truncate -s 60M "$1"; chmod +x "$1"; } # fichier creux : aucun disque utilisé
petit() { mkdir -p "$(dirname "$1")"; echo x > "$1"; }

simuler() { # <place> : une place avec le jeu (Linux + Windows croisé) et le moteur
  local p=$tmp/cibles/$1
  petit "$p/jeu/debug/incremental/rtl_serveur-abc/s-1/dep-graph.bin"
  gros "$p/jeu/debug/build/rtl_serveur/aaaa/out/economie-aaaa"           # test d'intégration : retiré
  petit "$p/jeu/debug/build/rtl_serveur/aaaa/fingerprint/test-integration"
  gros "$p/jeu/debug/build/rtl_serveur/bbbb/out/rtl_serveur"              # binaire : retiré
  petit "$p/jeu/debug/build/rtl_serveur/cccc/out/librtl_serveur-cccc.rlib" # bibliothèque : gardée
  mkdir -p "$p/jeu/debug/build/bevy_render/dddd/out"                     # grosse rlib, non exécutable : gardée
  truncate -s 60M "$p/jeu/debug/build/bevy_render/dddd/out/libbevy_render.rlib"
  petit "$p/jeu/debug/build/ring/eeee/out/genere.rs"                       # OUT_DIR d'un build script : gardé
  gros "$p/jeu/x86_64-pc-windows-gnu/debug/build/rtl_jeu/ffff/out/rtl_jeu.exe" # exe croisé : retiré
  gros "$p/jeu/release/build/rtl_jeu/gggg/out/rtl_jeu"                     # release : jamais touché
  petit "$p/moteur/debug/incremental/mcf_monde-x/s-1/a.bin"
}
simuler slot1
simuler slot2
racine=$tmp/cibles/slot1
autre=$tmp/cibles/slot2

# 1. Assez de place : rien n'est retiré.
sortie=$(MCF_LIBRE_GO_TEST=120 garde_disque "$racine" slot1 2>&1); code=$?
verifier "120 Go : code 0" test "$code" -eq 0
verifier "120 Go : aucune purge annoncée" test -z "$sortie"
verifier "120 Go : incremental gardé" test -d "$racine/jeu/debug/incremental"
verifier "120 Go : test gardé" test -e "$racine/jeu/debug/build/rtl_serveur/aaaa/out/economie-aaaa"

# 2. Sous 80 Go : purge de la place slot1 seulement.
sortie=$(MCF_LIBRE_GO_TEST=50 garde_disque "$racine" slot1 2>&1); code=$?
verifier "50 Go : code 0" test "$code" -eq 0
verifier "50 Go : purge annoncée (5 dossiers)" grep -q "purge de la place slot1, 5 dossiers retirés" <<<"$sortie"
verifier "50 Go : incremental du jeu retiré" test ! -e "$racine/jeu/debug/incremental"
verifier "50 Go : incremental du moteur retiré" test ! -e "$racine/moteur/debug/incremental"
verifier "50 Go : unité du test retirée entière" test ! -e "$racine/jeu/debug/build/rtl_serveur/aaaa"
verifier "50 Go : unité du binaire retirée" test ! -e "$racine/jeu/debug/build/rtl_serveur/bbbb"
verifier "50 Go : exe croisé retiré" test ! -e "$racine/jeu/x86_64-pc-windows-gnu/debug/build/rtl_jeu/ffff"
verifier "50 Go : rlib gardée" test -e "$racine/jeu/debug/build/rtl_serveur/cccc/out/librtl_serveur-cccc.rlib"
verifier "50 Go : grosse rlib non exécutable gardée" test -e "$racine/jeu/debug/build/bevy_render/dddd/out/libbevy_render.rlib"
verifier "50 Go : OUT_DIR de build script gardé" test -e "$racine/jeu/debug/build/ring/eeee/out/genere.rs"
verifier "50 Go : release jamais touché" test -e "$racine/jeu/release/build/rtl_jeu/gggg/out/rtl_jeu"
verifier "50 Go : l'autre place est intacte (incremental)" test -d "$autre/jeu/debug/incremental"
verifier "50 Go : l'autre place est intacte (test)" test -e "$autre/jeu/debug/build/rtl_serveur/aaaa/out/economie-aaaa"
verifier "50 Go : l'autre place est intacte (exe croisé)" test -e "$autre/jeu/x86_64-pc-windows-gnu/debug/build/rtl_jeu/ffff/out/rtl_jeu.exe"

# 3. Sous 20 Go même après la purge : refus, code 3, message clair.
sortie=$(MCF_LIBRE_GO_TEST=10 garde_disque "$autre" slot2 2>&1); code=$?
verifier "10 Go : code 3 (refus)" test "$code" -eq 3
verifier "10 Go : message de refus" grep -q "REFUS : 10 Go libres seulement (minimum 20 Go)" <<<"$sortie"
verifier "10 Go : la place a quand même été purgée" test ! -e "$autre/jeu/debug/incremental"

# 4. Place vide ou absente : pas d'erreur.
sortie=$(MCF_LIBRE_GO_TEST=50 garde_disque "$tmp/cibles/slot3" slot3 2>&1); code=$?
verifier "place absente : code 0, 0 dossier" test "$code" -eq 0
verifier "place absente : 0 dossier annoncé" grep -q "0 dossiers retirés" <<<"$sortie"

# 5. Seuils réglables par l'environnement.
sortie=$(MCF_PURGE_GO=40 MCF_LIBRE_GO_TEST=50 garde_disque "$racine" slot1 2>&1); code=$?
verifier "seuil 40 Go, 50 Go libres : pas de purge" test -z "$sortie"

# 6. Vraie mesure du disque (sans valeur imposée) : un nombre.
v=$(libre_go "$tmp")
verifier "libre_go donne un nombre ($v)" test -n "$v"

if (( echecs > 0 )); then echo "$echecs échec(s)"; exit 1; fi
echo "garde disque : tous les tests passent"
