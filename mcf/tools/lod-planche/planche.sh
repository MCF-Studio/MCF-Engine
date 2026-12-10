#!/usr/bin/env bash
# Planche des LOD automatiques (E-41 b) : chaque bâtiment de batiments.txt, capturé au LOD0, LOD1 et LOD2
# (voir_monde --forcer-lod n, rendu hors écran). Sortie : <dossier>/<nom>_lod<n>.png, puis assemblage sur le PC
# (assembler.py). Tourne sur le serveur de build (lavapipe) : les .glb ne sont pas dans git.
#
# Usage : planche.sh <voir_monde> <dossier de carte> <dossier des assets> <dossier de sortie> [cache des LOD]
set -u
ici=$(cd "$(dirname "$0")" && pwd)
if [ $# -lt 4 ] || [ $# -gt 5 ]; then
  echo "usage : $0 <voir_monde> <carte> <assets> <sortie> [cache]" >&2
  exit 2
fi
exe=$1; carte=$2; assets=$3; sortie=$4; cache=${5:-}
[ -x "$exe" ] || { echo "voir_monde introuvable : $exe" >&2; exit 2; }
mkdir -p "$sortie"
opt_cache=()
[ -n "$cache" ] && opt_cache=(--cache-lod "$cache")
echecs=0
while read -r nom fiche cible recul hauteur cap reste; do
  case "$nom" in ''|'#'*) continue ;; esac
  if [ -z "$cap" ] || [ -n "${reste:-}" ]; then
    echo "ligne invalide : $nom $fiche $cible $recul $hauteur ${cap:-}" >&2
    exit 2
  fi
  for n in 0 1 2; do
    png="$sortie/${nom}_lod$n.png"
    journal=$(timeout 20m "$exe" "$carte" --cible "$cible" --recul "$recul" --hauteur "$hauteur" --cap "$cap" \
      --images 120 --assets "$assets" --bati "fiche:$fiche" --hors-ecran --forcer-lod "$n" "${opt_cache[@]}" \
      --capture "$png" </dev/null 2>&1)
    code=$?
    if [ $code -eq 0 ] && [ -s "$png" ]; then
      echo "OK     $nom LOD$n : $(printf '%s\n' "$journal" | grep -a -o 'CPU passe principale.*' | tail -1)"
    else
      echo "ÉCHEC  $nom LOD$n (code $code)"
      printf '%s\n' "$journal" | grep -a -E 'panicked| ERROR ' | head -5
      echecs=$((echecs + 1))
    fi
    printf '%s\n' "$journal" | grep -a -o 'LOD auto : .*' | tail -1
  done
done <"$ici/batiments.txt"
[ $echecs -eq 0 ]
