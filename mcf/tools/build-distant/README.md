# Serveur de build distant

Les builds de test et de clippy des dépôts MCF tournent sur un serveur Linux (32 cœurs, 64 Go), pas sur le PC.
Le PC garde l'exe de l'éditeur d'Aroun, les essais à l'écran et Blender.

**Cette copie versionnée est la source** (depuis le 2026-12-08). `G:\Orchestre-MCFstudio\build-distant\` n'est
plus éditée : y recopier une version fusionnée.

## Fichiers

| Fichier | Où il tourne | Rôle |
|---|---|---|
| `mcf-distant.ps1` | PC (PowerShell 5.1) | Pousse le commit exact vers le serveur, lance la commande, écrit le journal local. |
| `serveur/mcf-lancer` | serveur (`~/bin/mcf-lancer`) | Se détache, prend une place libre, prépare l'arbre au commit voulu, lance la commande. |
| `serveur/1-durcir.sh` … `4-blender.sh` | serveur (compte admin) | Réinstallation d'une instance neuve : durcissement SSH et compte `mcf-build`, outils, dépôts nus, Blender. Procédure : `serveur/README.md`. |
| `serveur/essai-cycles-gpu.py` | serveur | Essai : Cycles voit-il le GPU, temps de rendu. |
| `filet-rapatriement.ps1` | PC | Filet : copie les résultats du serveur vers le PC toutes les 10 min, jusqu'à l'heure de fin des crédits. |
| `rapatrier.sh` | PC (Git Bash) | **Règle d'Aroun (2026-12-10) : rien d'unique sur le serveur.** Rapatriement incrémental (`journaux`, `livraisons`, `sorties`, `tool`, `game`, `bin`) vers `I:\Aa_MCF_Studio\serveur-build-sauvegarde`, un seul à la fois (verrou `~/.rapatrie.verrou`). `mcf-distant.ps1` l'appelle à la fin de chaque job (`MCF_SANS_RAPATRIEMENT=1` pour l'éviter). |
| `serveur/mcf-purge-tests.sh` | serveur (`~/bin/mcf-purge-tests`) | Purge, sous le verrou de chaque place, des unités dont `out/` porte un exécutable de test de plus de 50 Mo et de plus de 60 min (unité entière, comme la garde disque de `mcf-lancer`). |

`1-durcir.sh` contient la clé **publique** admin (pas un secret). L'adresse du serveur est remplacée par `<ip>`.

## Utilisation

```powershell
& G:\Orchestre-MCFstudio\build-distant\mcf-distant.ps1 -Depot MCF-Engine -Session Engine -Ref <commit> `
  -Commande 'cd mcf && cargo clippy -p mcf_carte --all-targets -- -D warnings'
```

- **Seuls les commits sont testés.** Un changement non commité n'est pas sur le serveur.
- `-Ref` accepte un commit d'un arbre de travail (`git worktree`) : les arbres partagent le même dépôt.
  L'avertissement « changements non commités » regarde seulement `G:\MCF-Engine`, pas l'arbre de travail.
- Jeu (`MCF-Remember-this-life`) : `-Moteur <commit>` choisit le commit du moteur (défaut : `origin/main`,
  après un `git fetch origin main` qui ne touche ni la branche ni les fichiers de `G:\MCF-Engine`).
- Studio (`MCF-Character-Studio`) : `-Tissu <commit>` choisit le commit de MCF-Tissu (défaut : `HEAD`).
- Launcher (`mcf-launcher`, `G:\MCF-Launcher`, session `Launcher`) : Node 22 et pnpm sont dans `~/node` (installés par
  `serveur/2-installer.sh`), dans le `PATH` de la commande. Exemple :
  `-Depot mcf-launcher -Session Launcher -Commande 'pnpm install --frozen-lockfile && pnpm build'`. Sur un serveur
  installé avant cet ajout : relancer `2-installer.sh`, `mcf-lancer` et `3-depots.sh` (étapes 4 et 5 de
  `serveur/README.md`).
- Journaux : local dans `I:\Aa_MCF_Studio\orchestre\build-distant\journaux\`, serveur dans `~/journaux/`.
- **Job détaché** (`setsid nohup`) : un ssh coupé (PC en manque de mémoire, réseau) n'arrête pas le job. Le nom
  du run s'affiche au départ (`job détaché : <run>`). Reprendre le suivi :
  `ssh mcf-build 'tail -n 40 ~/journaux/<run>.log; cat ~/journaux/<run>.code'` (`.code` = code de sortie,
  écrit à la fin).
- Arrêter un job : fermer le ssh ne suffit plus. Trouver son PID (`ssh mcf-build 'ps -eo pid,etime,args | grep
  mcf-lancer'`), contrôler la commande, puis `kill <pid>`. Arrêter seulement ses propres jobs.
- `cargo-deny` n'est pas installé sur le serveur : lancer `cargo deny --all-features check` sur le PC
  (pas de compilation).

## Places et chemins

- 4 builds en même temps au plus (`slot1` à `slot4`), 12 jobs chacun (`CARGO_BUILD_JOBS=12`, serveur 32 cœurs,
  64 Go, RTX 5090, depuis le 2026-12-10).
  Si les 2 places sont prises, le build attend et prend la première place libre.
- Arbres : `~/arbres/slotN/<dépôt>` ; cibles : `~/cibles/slotN/<dépôt>` (N = 1 à 4).
  Les chemins restent stables, donc cargo recompile seulement ce qui change.
- Piège : `CARGO_MANIFEST_DIR` et les chemins compilés dans un binaire sont ceux du serveur
  (`~/arbres/slotN/MCF-Engine`), pas ceux du PC. Un exe Windows croisé (`x86_64-pc-windows-gnu`, mingw-w64
  installé) ne doit pas dépendre de ces chemins.
- Exe croisé de l'éditeur (fait le 2026-12-08) : il cherche ses assets par `CARGO_MANIFEST_DIR`, donc dans
  `G:\home\mcf-build\arbres\slotN\MCF-Engine\…` sur le PC. Les jonctions
  `G:\home\mcf-build\arbres\slot1\MCF-Engine` à `slot4\MCF-Engine` → `G:\MCF-Engine-exe` doivent rester (slot3 et
  slot4 ajoutées le 2026-12-10).
  Commande : `cargo build --release --locked --target x86_64-pc-windows-gnu -p mcf_editor --features remote`
  avec `CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc`, `CARGO_PROFILE_RELEASE_LTO=false`,
  `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` (3 min), puis `x86_64-w64-mingw32-strip`, rapatriement par `scp`
  et contrôle du SHA-256.
- Exe croisé autonome (2026-12-11) : le code C++ de `meshopt` (LOD auto, #176) importait `libstdc++-6.dll`
  (puis `libgcc_s_seh-1.dll`) : l'exe sortait en 0,1 s, code `0xC0000135`, sans journal. `mcf/.cargo/config.toml`
  lie maintenant libstdc++ en statique pour cette cible (`CXXSTDLIB_STATIC_x86_64_pc_windows_gnu`). Contrôle
  après chaque exe croisé : `x86_64-w64-mingw32-objdump -p <exe> | grep "DLL Name"` ne doit citer aucune DLL de
  mingw (`libstdc++`, `libgcc_s`, `libwinpthread`). Un exe croisé qui lie une crate C++ hors de `mcf/` (jeu,
  launcher) a besoin du même réglage dans sa propre config cargo.
- Délai maximal d'une commande : 4 h (`timeout 4h`).
- **Garde disque** (E-42, après le disque plein du 2026-12-10) : quand le job tient le verrou de sa place, sous
  80 Go libres, `mcf-lancer` purge **sa place seulement** : `debug/incremental`, et les unités
  `debug/build/<paquet>/<hash>/` dont `out/` porte un exécutable de plus de 50 Mo (binaires de test : ≈ 900 Mo
  chacun pour le jeu, dont 92 % d'info de débogage). Les bibliothèques restent : cargo relie seulement les tests.
  Sous 20 Go après la purge : refus de démarrer (code 3). Seuils : `MCF_PURGE_GO`, `MCF_MIN_GO`. Test :
  `bash serveur/test-garde-disque.sh` (places simulées).

## Accès SSH (dans `~/.ssh/config` du PC, pas dans ce dépôt)

| Alias | Compte | Usage |
|---|---|---|
| `mcf-build` | `mcf-build`, sans sudo | Builds. Utilisé par `mcf-distant.ps1`. |
| `mcf-build-admin` | administrateur | Installation du serveur seulement (Boss). Jamais pour un build. |

L'adresse, le port et les clés restent dans `~/.ssh/config` et `~/.ssh/` du PC.

## Règles de sécurité

- Connexion par clé seulement. Aucun mot de passe.
- Aucun secret sur le serveur : pas de clé GitHub, pas de jeton, pas de webhook. Le serveur n'a pas accès à
  GitHub : le PC pousse les commits dans `~/depots/<dépôt>.git` (branche `build/<Session>`).
- Le compte `mcf-build` n'a pas de sudo. Ne pas en ajouter.
- `mcf-lancer` refuse un dépôt inconnu, un sha qui n'a pas 40 caractères hexadécimaux et une option inconnue.
  La commande arrive en base64, en un seul argument.
- La commande s'exécute comme `mcf-build` sur un commit de nos dépôts : ne jamais lancer un commit qui vient
  d'un tiers sans relecture (un `build.rs` exécute du code).
- Aucune adresse ni clé dans ce dépôt.

## Coût

Le serveur consomme des crédits à l'heure. Pas de long build sans utilité : tester la crate visée, pas tout
l'espace de travail, sauf avant une fusion importante.
