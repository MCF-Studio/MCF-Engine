#!/bin/bash
# Banc de charge réseau (test B réduit) : enchaîne les paliers de joueurs, serveur et bots sur la même machine.
# usage : paliers.sh <binaire banc_charge> ["32 60 80 128 256"] ["30 60"] [durée de mesure s] [fils de bots]
#                   ["options du serveur", ex. "--pertinence 1 --etalement 2000"]
# Sortie : une ligne RESULTAT (serveur) et une ligne BOTS par palier, sur la sortie standard.
set -u
BIN=$1
PALIERS=${2:-"32 60 80 128 256"}
HZS=${3:-"30 60"}
DUREE=${4:-30}
FILS=${5:-12}
OPTIONS=${6:-}
# Clé netcode du banc (serveur et bots) : tirée au hasard à chaque lancement, jamais écrite dans le dépôt.
MCF_BANC_CLE=${MCF_BANC_CLE:-$(od -An -tx1 -N32 /dev/urandom | tr -d ' \n')}
export MCF_BANC_CLE
port=7800
echo "MATERIEL $(lscpu | sed -n 's/^Model name:\s*//p') ; $(nproc) cœurs vus ; $(free -g | awk '/^Mem:/{print $2}') Go"
for hz in $HZS; do
  for n in $PALIERS; do
    port=$((port + 1))
    # Datagrammes UDP perdus faute de place dans un tampon de réception (compteur du noyau, tout le
    # conteneur) : écart avant / après le palier.
    pertes_avant=$(awk '/^Udp:/{n++} /^Udp:/ && n==2{print $6}' /proc/net/snmp)
    serveur_log=$(mktemp)
    bots_log=$(mktemp)
    "$BIN" serveur --clients "$n" --hz "$hz" --port "$port" --chauffe 5 --duree "$DUREE" $OPTIONS >"$serveur_log" 2>&1 &
    ps=$!
    sleep 0.5
    "$BIN" bots --clients "$n" --hz "$hz" --port "$port" --fils "$FILS" --duree-max $((DUREE + 90)) >"$bots_log" 2>&1 &
    pb=$!
    wait "$ps"
    code_serveur=$?
    wait "$pb"
    pertes_apres=$(awk '/^Udp:/{n++} /^Udp:/ && n==2{print $6}' /proc/net/snmp)
    echo "UDP_PERTES clients=$n hz=$hz rcvbuf_errors=$((pertes_apres - pertes_avant)) charge=$(cut -d' ' -f1-3 /proc/loadavg)"
    grep -h "RESULTAT\|BOTS\|DECONNEXION\|\[serveur\]\|panicked\|error" "$serveur_log" "$bots_log"
    [[ $code_serveur -ne 0 ]] && echo "PALIER clients=$n hz=$hz : serveur code $code_serveur" && tail -5 "$serveur_log"
    rm -f "$serveur_log" "$bots_log"
  done
done
