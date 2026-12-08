# Blender 5.2 (même version majeure que le PC) pour mcf-build, rendu Cycles sur CUDA.
set -eu
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends \
  libxrender1 libxxf86vm1 libxfixes3 libxi6 libxkbcommon0 libsm6 libgl1 libegl1 libglu1-mesa xz-utils >/dev/null
sudo -iu mcf-build bash <<'EOF'
set -eu
V=5.2.5
cd ~
if [ ! -x ~/blender/blender ]; then
  curl -sSfLO https://download.blender.org/release/Blender5.2/blender-$V-linux-x64.tar.xz
  curl -sSfL https://download.blender.org/release/Blender5.2/blender-$V.sha256 -o blender.sha256
  grep "linux-x64.tar.xz" blender.sha256 | sha256sum -c -
  tar -xf blender-$V-linux-x64.tar.xz && rm blender-$V-linux-x64.tar.xz
  mv blender-$V-linux-x64 blender
  ln -sf ~/blender/blender ~/bin/blender
fi
~/blender/blender --version | head -1
EOF
