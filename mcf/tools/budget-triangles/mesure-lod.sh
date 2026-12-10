#!/usr/bin/env bash
# Mesures de l'étape E-41 (b) sur les vues de vues.txt (sans GPU, passe principale) :
#   1. « avant » : même commit, sans LOD automatiques, fin du décor à 600 m (--sans-lod --pixels-fin 0) ;
#   2. « après » : réglages par défaut (LOD automatiques, fin du décor par taille à l'écran), sans cache ;
#   3. temps des LOD : 1re vue, cache vide puis cache plein (--cache-lod <dossier temporaire>).
# Usage : mesure-lod.sh <voir_monde> <dossier de carte> <dossier des assets> [fichier des vues]
set -u
ici=$(cd "$(dirname "$0")" && pwd)
if [ $# -lt 3 ] || [ $# -gt 4 ]; then
  echo "usage : $0 <voir_monde> <carte> <assets> [vues.txt]" >&2
  exit 2
fi
exe=$1; carte=$2; assets=$3; vues=${4:-$ici/vues.txt}
[ -x "$exe" ] || { echo "voir_monde introuvable : $exe" >&2; exit 2; }
une_vue() { # nom cible recul hauteur options...
  local nom=$1 cible=$2 recul=$3 hauteur=$4; shift 4
  local debut fin journal
  debut=$(date +%s.%N)
  journal=$(timeout 20m "$exe" "$carte" --cible "$cible" --recul "$recul" --hauteur "$hauteur" --images 120 \
    --assets "$assets" --bati tout --sans-gpu "$@" </dev/null 2>&1)
  fin=$(date +%s.%N)
  printf '%s\n' "$journal" | grep -a -E 'panicked| ERROR ' | head -3
  echo "  $nom ($*) : $(printf '%s\n' "$journal" | grep -a -o 'CPU passe principale.*' | tail -1)"
  echo "    décor : $(printf '%s\n' "$journal" | grep -a -o 'modèles de décor {[^}]*}' | tail -1)"
  echo "    $(printf '%s\n' "$journal" | grep -a -o 'LOD auto : .*' | tail -1)"
  echo "    durée totale du processus : $(awk -v a="$debut" -v b="$fin" 'BEGIN { printf "%.1f", b - a }') s"
}
premiere=""
while read -r nom cible recul hauteur budget reste; do
  case "$nom" in ''|'#'*) continue ;; esac
  [ -z "$premiere" ] && premiere="$nom $cible $recul $hauteur"
  echo "== $nom"
  une_vue "$nom" "$cible" "$recul" "$hauteur" --sans-lod --pixels-fin 0
  une_vue "$nom" "$cible" "$recul" "$hauteur"
done <"$vues"
cache=$(mktemp -d)
echo "== temps des LOD, cache $cache"
# shellcheck disable=SC2086
une_vue $premiere --cache-lod "$cache"
echo "  fichiers du cache : $(find "$cache" -name '*.lod' | wc -l), $(du -sh "$cache" | cut -f1)"
# shellcheck disable=SC2086
une_vue $premiere --cache-lod "$cache"
rm -rf "$cache"
