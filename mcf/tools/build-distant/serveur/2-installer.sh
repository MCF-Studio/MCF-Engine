set -eu
export DEBIAN_FRONTEND=noninteractive
sudo apt-get update -q
sudo apt-get install -y -q --no-install-recommends \
  build-essential pkg-config clang lld mold cmake git curl ca-certificates unzip xz-utils jq \
  libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev \
  libssl-dev libfontconfig1-dev libvulkan-dev \
  libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev \
  gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64 \
  mesa-vulkan-drivers vulkan-tools \
  unattended-upgrades util-linux
sudo dpkg-reconfigure -f noninteractive unattended-upgrades || true
# Rust pour mcf-build seulement
sudo -iu mcf-build bash -c 'test -x ~/.cargo/bin/rustup || (curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable -c clippy,rustfmt)'
# Exe Windows croisés (éditeur d'Aroun, voir_monde) : cible windows-gnu, éditeur de liens mingw-w64 (installé plus haut),
# g++ pour les crates qui compilent du C++ (meshopt, E-41).
# mesa-vulkan-drivers = lavapipe (Vulkan sur le CPU) : le conteneur n'a pas de /dev/nvidia*, donc pas de Vulkan NVIDIA ;
# voir_monde --hors-ecran mesure triangles et maillages visibles avec lavapipe (E-41, 2026-12-10).
sudo -iu mcf-build bash -c '~/.cargo/bin/rustup target add x86_64-pc-windows-gnu'
sudo -iu mcf-build bash -c '~/.cargo/bin/rustc --version; ~/.cargo/bin/cargo --version'
# Node 22 (LTS) et pnpm pour mcf-build seulement (launcher : vue-tsc, vite) : archive officielle de nodejs.org dans
# ~/node, sans sudo. Empreinte SHA-256 contrôlée contre SHASUMS256.txt du même dossier. pnpm : Corepack (livré avec
# Node 22) prend la version de `packageManager` du package.json du launcher et contrôle sa signature.
sudo -iu mcf-build bash <<'EOF'
set -eu
if ! test -x ~/node/bin/node; then
  base=https://nodejs.org/dist/latest-v22.x
  tmp=$(mktemp -d)
  curl -sSfo "$tmp/SHASUMS256.txt" "$base/SHASUMS256.txt"
  ligne=$(grep -E ' node-v22\.[0-9]+\.[0-9]+-linux-x64\.tar\.xz$' "$tmp/SHASUMS256.txt")
  archive=${ligne##* }
  curl -sSfo "$tmp/$archive" "$base/$archive"
  (cd "$tmp" && printf '%s\n' "$ligne" | sha256sum -c --quiet -)
  mkdir -p ~/node
  tar -xJf "$tmp/$archive" -C ~/node --strip-components=1
  rm -rf "$tmp"
fi
# corepack commence par `#!/usr/bin/env node` : node doit être dans le PATH.
export PATH="$HOME/node/bin:$PATH"
corepack enable --install-directory ~/node/bin pnpm
~/node/bin/node --version
EOF
echo INSTALL_FINI
