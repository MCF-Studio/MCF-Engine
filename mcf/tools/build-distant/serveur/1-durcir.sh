set -eu
ADMIN_PUB='ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIK4ocqRe8CUZhsRi9rKn17YPk/734oGgTbsoVZxTsO4i mcf-build-admin@boss-2026-12-08'
# 1. clé admin pour ubuntu (en plus de la clé actuelle, retirée plus tard après essai)
grep -qF "$ADMIN_PUB" ~/.ssh/authorized_keys || echo "$ADMIN_PUB" >> ~/.ssh/authorized_keys
chmod 600 ~/.ssh/authorized_keys
# 2. sshd : le premier réglage lu gagne -> fichier 00- avant 99-haishare.conf
sudo tee /etc/ssh/sshd_config.d/00-mcf-durcissement.conf >/dev/null <<'EOF'
# MCF Studio, serveur de build : clés seulement (Boss, 2026-12-08)
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitRootLogin no
PermitUserEnvironment no
PermitEmptyPasswords no
X11Forwarding no
MaxAuthTries 3
LoginGraceTime 30
AllowUsers ubuntu mcf-build
EOF
# 3. utilisateur de build sans sudo
id mcf-build >/dev/null 2>&1 || sudo useradd -m -s /bin/bash mcf-build
sudo install -d -m 700 -o mcf-build -g mcf-build /home/mcf-build/.ssh
sudo test -f /home/mcf-build/.ssh/authorized_keys || \
  head -1 ~/.ssh/authorized_keys | sudo tee /home/mcf-build/.ssh/authorized_keys >/dev/null
sudo chown mcf-build:mcf-build /home/mcf-build/.ssh/authorized_keys
sudo chmod 600 /home/mcf-build/.ssh/authorized_keys
sudo sshd -t
sudo sshd -T | grep -Ei '^(port|passwordauthentication|permitrootlogin|permituserenvironment|allowusers) '
sudo systemctl reload ssh || sudo systemctl reload sshd
echo RELOAD_OK
