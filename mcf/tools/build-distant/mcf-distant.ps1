<#
.SYNOPSIS
  Lance une commande de build sur le serveur de build MCF, sur un commit exact.
.DESCRIPTION
  1. Pousse le commit (et, pour le jeu, le commit du moteur ; pour le Studio, celui de MCF-Tissu) vers le serveur.
  2. Le serveur prépare les arbres à ce commit exact et lance la commande (Linux, 12 jobs par build, 4 builds au plus).
  3. La sortie s'affiche ici et va dans un journal local.
  Seuls les commits sont testés : un changement non commité n'est PAS sur le serveur.
.EXAMPLE
  & G:\Orchestre-MCFstudio\build-distant\mcf-distant.ps1 -Depot MCF-Remember-this-life -Session Game -Commande 'cargo test -p rtl_commerce --lib'
.EXAMPLE
  & G:\Orchestre-MCFstudio\build-distant\mcf-distant.ps1 -Depot MCF-Engine -Session Engine -Commande 'cd mcf && cargo clippy -p mcf_carte --all-targets -- -D warnings'
#>
param(
    [Parameter(Mandatory)][ValidateSet('MCF-Engine', 'MCF-Remember-this-life', 'MCF-Character-Studio', 'MCF-Tissu', 'mcf-launcher')]
    [string]$Depot,
    [Parameter(Mandatory)][string]$Commande,
    [Parameter(Mandatory)][ValidateSet('Boss', 'Engine', 'Game', 'Tool', 'Launcher', 'app-rtl', 'carte', 'blender', 'Codex', 'Nature')]
    [string]$Session,
    [string]$Ref = 'HEAD',
    # Jeu seulement : commit du moteur à utiliser (le jeu dépend de ../MCF-Engine).
    # Par défaut : origin/main du moteur, récupéré juste avant (le main local de G:\MCF-Engine peut être en retard).
    [string]$Moteur = 'origin/main',
    # Studio seulement : commit de MCF-Tissu (dépendance ../../../MCF-Tissu). Par défaut : HEAD de MCF-Tissu.
    [string]$Tissu = 'HEAD'
)
# 'Continue' : sous PowerShell 5.1, le stderr de git et ssh redirigé par 2>&1 devient une erreur ;
# avec 'Stop', la première ligne de progression arrêterait le script. Les échecs se lisent dans $LASTEXITCODE.
$ErrorActionPreference = 'Continue'

$chemins = @{
    'MCF-Engine'             = 'G:\MCF-Engine'
    'MCF-Remember-this-life' = 'G:\MCF-Remember-this-life'
    'MCF-Character-Studio'   = 'I:\Aa_MCF_Studio\MCF Character Studio'
    'MCF-Tissu'              = 'I:\Aa_MCF_Studio\MCF-Tissu'
    'mcf-launcher'           = 'G:\MCF-Launcher'
}
$hote = 'mcf-build'   # alias de ~/.ssh/config (HostName, Port, User mcf-build, clé mcf_build_ed25519)
$journaux = 'I:\Aa_MCF_Studio\orchestre\build-distant\journaux'

function Get-Commit([string]$depot, [string]$ref) {
    $sha = (git -C $chemins[$depot] rev-parse --verify "$ref^{commit}" 2>$null)
    if (-not $sha -or $sha -notmatch '^[0-9a-f]{40}$') { throw "Ref introuvable dans ${depot} : $ref" }
    return $sha.Trim()
}
function Send-Commit([string]$depot, [string]$sha) {
    $url = "${hote}:depots/$depot.git"
    # --no-verify : le hook pre-push de git-lfs (dépôt du jeu) refuse une URL scp sans nom de remote.
    # Aucun dépôt MCF n'utilise LFS (règle d'équipe : gros binaires hors git) ; l'envoi va au serveur de build seulement.
    git -C $chemins[$depot] push --no-verify --quiet --force $url "${sha}:refs/heads/build/$Session" 2>&1 | Write-Host
    if ($LASTEXITCODE -ne 0) { throw "Échec de l'envoi de $depot ($sha)" }
}

$sha = Get-Commit $Depot $Ref
$sale = git -C $chemins[$Depot] status --porcelain --untracked-files=no
if ($sale) { Write-Warning "$Depot a des changements non commités : ils ne sont PAS testés sur le serveur." }

$options = @()
Send-Commit $Depot $sha
if ($Depot -eq 'MCF-Remember-this-life') {
    if ($Moteur -eq 'origin/main') {
        # fetch seul : met à jour origin/main sans toucher à la branche ni aux fichiers de G:\MCF-Engine
        git -C $chemins['MCF-Engine'] fetch --quiet origin main 2>&1 | Write-Host
    }
    $m = Get-Commit 'MCF-Engine' $Moteur
    Send-Commit 'MCF-Engine' $m
    $options += "moteur=$m"
}
if ($Depot -eq 'MCF-Character-Studio') {
    $t = Get-Commit 'MCF-Tissu' $Tissu
    Send-Commit 'MCF-Tissu' $t
    $options += "tissu=$t"
}

$b64 = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($Commande))
New-Item -ItemType Directory -Force $journaux | Out-Null
$journal = Join-Path $journaux ("{0}-{1}-{2}-{3}.log" -f (Get-Date -Format 'yyyyMMdd-HHmmss'), $Session, $Depot, $sha.Substring(0, 8))
Write-Host "[mcf-distant] $Depot $sha $($options -join ' ') -> $hote ; journal local : $journal"

$distant = "~/bin/mcf-lancer $Depot $sha $($options -join ' ') -- $b64"
ssh $hote $distant 2>&1 | ForEach-Object { "$_" } | Tee-Object -FilePath $journal
$code = $LASTEXITCODE
Write-Host "[mcf-distant] code de sortie : $code"
# Règle d'Aroun (2026-12-10) : rien d'unique sur le serveur. Rapatriement incrémental des journaux, exes et mesures
# vers I:\Aa_MCF_Studio\serveur-build-sauvegarde. Bash de Git explicite (le « bash » du PATH peut être WSL). Un échec
# du rapatriement ne change pas le code de sortie du job.
$gitBash = 'C:\Program Files\Git\bin\bash.exe'
$rapatrier = Join-Path $PSScriptRoot 'rapatrier.sh'
if ($env:MCF_SANS_RAPATRIEMENT -ne '1' -and (Test-Path $gitBash) -and (Test-Path $rapatrier)) {
    & $gitBash $rapatrier 2>&1 | ForEach-Object { "[rapatrier] $_" } | Write-Host
    if ($LASTEXITCODE -ne 0) { Write-Warning "rapatriement en échec (code $LASTEXITCODE) : relancer bash $rapatrier" }
} else {
    Write-Warning "rapatriement non lancé (bash de Git ou rapatrier.sh absent, ou MCF_SANS_RAPATRIEMENT=1)"
}
exit $code
