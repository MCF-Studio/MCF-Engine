set -eu
export DEBIAN_FRONTEND=noninteractive
sudo apt-get update -q
sudo apt-get install -y -q --no-install-recommends \
  build-essential pkg-config clang lld mold cmake git curl ca-certificates unzip jq \
  libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev \
  libssl-dev libfontconfig1-dev libvulkan-dev \
  libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev \
  unattended-upgrades util-linux
sudo dpkg-reconfigure -f noninteractive unattended-upgrades || true
# Rust pour mcf-build seulement
sudo -iu mcf-build bash -c 'test -x ~/.cargo/bin/rustup || (curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable -c clippy,rustfmt)'
sudo -iu mcf-build bash -c '~/.cargo/bin/rustc --version; ~/.cargo/bin/cargo --version'
echo INSTALL_FINI
