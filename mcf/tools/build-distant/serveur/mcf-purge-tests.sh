#!/bin/bash
# Purge des binaires de test perimes (> 60 min), place par place, sous le verrou de la place.
set -u
journal=~/journaux/purge-tests-$(date -u +%Y%m%dT%H%M%SZ).log
for p in slot1 slot2 slot3 slot4; do
  (
    exec 9>~/verrous/$p
    flock -w 7200 9 || { echo "$p : verrou non obtenu en 2 h, rien fait"; exit 0; }
    avant=$(du -sb ~/cibles/$p | cut -f1)
    find ~/cibles/$p -path '*/build/*/out/*' -type f -executable -size +50M -mmin +60 \
      ! -name '*.rlib' ! -name '*.so' ! -name '*.rmeta' ! -name '*.dll' ! -name '*.a' -print0 |
    while IFS= read -r -d '' f; do
      d=${f%%/out/*}
      case "$d" in ~/cibles/$p/*/build/*/*) rm -rf -- "$d"; echo "retire $d";; esac
    done
    apres=$(du -sb ~/cibles/$p | cut -f1)
    echo "$p : $(( (avant-apres)/1000000000 )) Go liberes"
  )
done >> "$journal" 2>&1
df -h / | tail -1 >> "$journal"
