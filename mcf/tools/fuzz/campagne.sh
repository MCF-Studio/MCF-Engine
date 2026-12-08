#!/bin/bash
# Campagne de fuzzing des lecteurs de fichiers non fiables (serveur de build, compte mcf-build, sans sudo).
# usage (depuis mcf/) : bash tools/fuzz/campagne.sh <durée par cible en s> [cibles...]
# Corpus et plantages hors de l'arbre (mcf-lancer nettoie l'arbre à chaque job) :
#   ~/fuzz/corpus/<cible>/  ~/fuzz/plantages/<cible>/
# 10 cœurs : 8 cibles, dont carte_dossier sur 3 processus.
set -u
DUREE=${1:-600}
shift || true
CIBLES=${*:-"carte_dossier mcfmap_texte catalogue_batiments bibliotheque scene_mcf interface_uimcf peinture_bloc reference_png"}
export PATH="$HOME/.cargo/bin:$PATH"
F=$HOME/fuzz

rustup toolchain list | grep -q nightly || rustup toolchain install nightly --profile minimal >/dev/null
command -v cargo-fuzz >/dev/null || cargo install cargo-fuzz --locked >/dev/null 2>&1
echo "OUTILS $(rustc +nightly --version) ; $(cargo fuzz --version)"

# Construction : release + assertions de débogage (-O), avec AddressSanitizer (défaut de cargo-fuzz).
cargo +nightly fuzz build -O 2>&1 | grep -E "^(error|warning: unused)|Finished" | head -20
# cargo-fuzz compile pour la cible x86_64-unknown-linux-gnu, dans CARGO_TARGET_DIR s'il est défini (mcf-lancer).
B=$(ls -d "${CARGO_TARGET_DIR:-fuzz/target}"/x86_64-unknown-linux-gnu/release 2>/dev/null | head -1)
[[ -x $B/carte_dossier ]] || { echo "ECHEC construction"; exit 1; }

# ASan plante au démarrage sur les noyaux 6.x à forte entropie ASLR (vm.mmap_rnd_bits = 32), et sysctl demande
# sudo. 1) essayer avec l'ASLR coupée pour ces processus seulement (setarch -R) ; 2) sinon, sans sanitizer.
P=""
if ! "$B/scene_mcf" -runs=0 >/dev/null 2>&1; then
  if setarch "$(uname -m)" -R "$B/scene_mcf" -runs=0 >/dev/null 2>&1; then
    P="setarch $(uname -m) -R"
    echo "SANITIZER address, avec setarch -R (ASLR coupée pour le fuzzing)"
  else
    cargo +nightly fuzz build -O -s none 2>&1 | grep -E "^error|Finished" | head -5
    echo "SANITIZER aucun (ASan inutilisable sur ce noyau sans sudo)"
  fi
else
  echo "SANITIZER address"
fi

# Graines : la carte de test (carte_dossier), puis les fichiers du dépôt de chaque format.
mkdir -p "$F"
for c in $CIBLES; do mkdir -p "$F/corpus/$c" "$F/plantages/$c"; done
if [[ -z $(ls -A "$F/corpus/carte_dossier" 2>/dev/null) ]]; then
  MCF_FUZZ_GRAINES="$F/corpus/carte_dossier" $P "$B/carte_dossier" -runs=0 "$F/corpus/carte_dossier" 2>&1 | grep graines
fi
graines() { # <cible> <motif find> <taille max> ; graines versionnées (fuzz/graines/<cible>/) d'abord
  [[ -d fuzz/graines/$1 ]] && cp -n fuzz/graines/$1/* "$F/corpus/$1/" 2>/dev/null
  [[ $(ls "$F/corpus/$1" | wc -l) -gt 1 ]] && return
  find .. -path ../target -prune -o -path '*/target' -prune -o -name "$2" -size -"$3" -type f -print 2>/dev/null |
    head -200 | while read -r f; do cp "$f" "$F/corpus/$1/$(echo "$f" | sha1sum | cut -c1-16)"; done
}
graines mcfmap_texte '*.mcfmap' 512k
graines catalogue_batiments 'catalogue*.json' 512k
graines bibliotheque 'bibliotheque*.json' 512k
graines scene_mcf '*.mcf' 512k
graines interface_uimcf '*.uimcf' 512k
graines reference_png '*.png' 64k
graines peinture_bloc 'p_*.png' 64k
for c in $CIBLES; do echo "GRAINES $c : $(ls "$F/corpus/$c" | wc -l)"; done

# Campagne : mode fork, on continue après un plantage (tous les plantages sont gardés).
debut=$(date +%s)
for c in $CIBLES; do
  n=1; max=262144
  [[ $c == carte_dossier ]] && { n=3; max=1048576; }
  $P "$B/$c" "$F/corpus/$c" -fork=$n -ignore_crashes=1 -ignore_timeouts=1 -ignore_ooms=1 \
    -max_total_time="$DUREE" -timeout=10 -rss_limit_mb=2048 -max_len=$max \
    -artifact_prefix="$F/plantages/$c/" >"$F/journal_$c.txt" 2>&1 &
done
wait
echo "CAMPAGNE finie en $(( $(date +%s) - debut )) s"

# Bilan : exécutions, couverture, plantages (avec le message de panique ou le rapport ASan).
for c in $CIBLES; do
  stats=$(grep -E "^#[0-9]+.*(DONE|pulse|NEW)" "$F/journal_$c.txt" | tail -1 | cut -c1-160)
  echo "BILAN $c : corpus $(ls "$F/corpus/$c" | wc -l), plantages $(ls "$F/plantages/$c" | wc -l) ; $stats"
  for a in $(ls "$F/plantages/$c" | head -5); do
    echo "--- $c/$a ($(stat -c %s "$F/plantages/$c/$a") octets)"
    RUST_BACKTRACE=1 timeout 60 $P "$B/$c" "$F/plantages/$c/$a" 2>&1 |
      grep -E "panicked|ERROR: AddressSanitizer|SUMMARY|out-of-memory|timeout|mcf_[a-z_]+::" | head -12
  done
done
