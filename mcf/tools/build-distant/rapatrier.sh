#!/bin/bash
# Rapatrie sur le PC tout ce qui est UNIQUE sur le serveur de build (le serveur peut tomber : crédits épuisés).
# Règle d'Aroun du 2026-12-10. Incrémental : seulement les fichiers changés depuis le dernier rapatriement réussi.
# Usage (Git Bash du PC) : bash rapatrier.sh   (après chaque étape ; mcf-distant.ps1 l'appelle à la fin de chaque job)
# Sans risque de le relancer. Un seul rapatriement à la fois (verrou sur le serveur) : un second appel pendant le
# premier ne fait rien (le premier prend tout ce qui est plus récent que le repère, y compris ses fichiers).
set -euo pipefail
DEST=${MCF_RAPATRIEMENT:-/i/Aa_MCF_Studio/serveur-build-sauvegarde}
DOSSIERS="journaux livraisons sorties tool game bin"
mkdir -p "$DEST"

# Verrou : dossier ~/.rapatrie.verrou sur le serveur ; un verrou de plus de 2 h (PC arrêté en plein transfert) est
# périmé et repris.
if ! ssh mcf-build 'find ~/.rapatrie.verrou -maxdepth 0 -mmin +120 -exec rmdir {} \; 2>/dev/null; mkdir ~/.rapatrie.verrou 2>/dev/null'; then
  echo "rapatriement déjà en cours (verrou ~/.rapatrie.verrou sur le serveur) : rien fait"
  exit 0
fi
trap "ssh mcf-build 'rmdir ~/.rapatrie.verrou' 2>/dev/null || true" EXIT

# Le nouveau repère est posé AVANT la liste : un fichier modifié pendant le transfert sera repris la fois suivante.
# Il ne remplace l'ancien qu'après un transfert réussi (set -o pipefail : ssh ou tar en échec = repère inchangé).
ssh mcf-build "cd ~ && touch .rapatrie.nouveau && \
  if [ -f .rapatrie.repere ]; then find $DOSSIERS -type f -newer .rapatrie.repere -print0; \
  else find $DOSSIERS -type f -print0; fi 2>/dev/null | tar --null -T - -cf - " | tar -xf - -C "$DEST"
ssh mcf-build 'cd ~ && mv .rapatrie.nouveau .rapatrie.repere'
date '+%Y-%m-%d %H:%M:%S rapatriement OK' >> "$DEST/rapatriements.log"
du -sh "$DEST" | tail -1
