#!/usr/bin/env bash
# Garde du budget de triangles (E-41, T1) : chaque vue de vues.txt passe par `voir_monde --sans-gpu
# --budget-triangles`. Code 0 si toutes les vues sont dans leur budget, 1 sinon, 2 si l'appel est faux.
# Sans GPU : tourne sur le serveur de build (≈ 3 s par vue après la compilation).
#
# Usage : garde.sh <voir_monde> <dossier de carte> <dossier des assets> [fichier des vues]
set -u
ici=$(cd "$(dirname "$0")" && pwd)
if [ $# -lt 3 ] || [ $# -gt 4 ]; then
  echo "usage : $0 <voir_monde> <carte> <assets> [vues.txt]" >&2
  exit 2
fi
exe=$1; carte=$2; assets=$3; vues=${4:-$ici/vues.txt}
[ -x "$exe" ] || { echo "voir_monde introuvable : $exe" >&2; exit 2; }
[ -f "$vues" ] || { echo "fichier des vues introuvable : $vues" >&2; exit 2; }
n=0; echecs=0
while read -r nom cible recul hauteur budget reste; do
  case "$nom" in ''|'#'*) continue ;; esac
  if [ -z "$budget" ] || [ -n "${reste:-}" ] || ! [[ "$budget" =~ ^[0-9]+$ ]]; then
    echo "ligne invalide dans $vues : $nom $cible $recul $hauteur $budget ${reste:-}" >&2
    exit 2
  fi
  n=$((n + 1))
  sortie=$(timeout 20m "$exe" "$carte" --cible "$cible" --recul "$recul" --hauteur "$hauteur" --images 120 \
    --assets "$assets" --bati tout --sans-gpu --budget-triangles "$budget" </dev/null 2>&1)
  code=$?
  ligne=$(printf '%s\n' "$sortie" | grep -a -o 'budget de triangles.*' | tail -1)
  if [ $code -eq 0 ] && [ -n "$ligne" ]; then
    echo "OK     $nom : $ligne"
  else
    echo "ÉCHEC  $nom (code $code) : ${ligne:-pas de mesure}"
    printf '%s\n' "$sortie" | grep -a -E 'panicked| ERROR ' | head -5
    echecs=$((echecs + 1))
  fi
done <"$vues"
if [ $n -eq 0 ]; then
  echo "aucune vue dans $vues" >&2
  exit 2
fi
echo "$((n - echecs)) / $n vues dans le budget"
[ $echecs -eq 0 ]
