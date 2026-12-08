# Réinstaller le serveur de build (nouvelle instance) — environ 10 min

Prérequis : l'instance est créée avec la clé publique `~/.ssh/mcf_build_ed25519.pub` (compte `ubuntu`, Ubuntu 24.04).

1. Mettre à jour `Port` (et `HostName`) des deux entrées `mcf-build` et `mcf-build-admin` dans `~/.ssh/config`.
2. Supprimer l'ancienne empreinte : `ssh-keygen -R "[<ip>]:<port>"`.
3. Durcir (sous la clé de build, encore sur `ubuntu` à ce moment) :
   `ssh -i ~/.ssh/mcf_build_ed25519 -p <port> ubuntu@<ip> 'bash -s' < 1-durcir.sh`
   Puis retirer la clé de build du compte `ubuntu` (garder seulement la clé admin) et vérifier :
   `ssh mcf-build-admin true`, `ssh mcf-build true`, connexion par mot de passe refusée.
4. `ssh mcf-build-admin 'bash -s' < 2-installer.sh`
5. `scp mcf-lancer mcf-build-admin:/tmp/mcf-lancer` puis `ssh mcf-build-admin 'bash -s' < 3-depots.sh`
6. Essai : `mcf-distant.ps1 -Depot MCF-Engine -Session Boss -Ref main -Commande 'cd mcf && cargo test -p mcf_carte --lib'`.

Coût (Aroun, 2026-12-08) : 50 crédits par heure, 350 crédits au départ = 7 h. Le serveur consomme même sans build.
