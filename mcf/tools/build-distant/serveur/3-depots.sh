set -eu
# mingw-w64 et la cible x86_64-pc-windows-gnu : installés par 2-installer.sh.
sudo install -d -o mcf-build -g mcf-build /home/mcf-build/bin
sudo install -m 755 -o mcf-build -g mcf-build /tmp/mcf-lancer /home/mcf-build/bin/mcf-lancer
sudo -iu mcf-build bash <<'EOF'
set -eu
mkdir -p ~/depots
cd ~/depots
test -d MCF-Engine.git || git clone -q --bare https://github.com/MCF-Studio/MCF-Engine.git MCF-Engine.git
for d in MCF-Remember-this-life MCF-Character-Studio MCF-Tissu mcf-launcher; do test -d $d.git || git init -q --bare $d.git; done
du -sh ~/depots/*
EOF
echo DEPOTS_OK
