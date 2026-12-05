# Lance une session Claude Code nommée et la relance dans le même onglet à chaque passation.
# Usage : powershell -NoExit -ExecutionPolicy Bypass -File session-mcf.ps1 -Nom "Game" -Dossier "G:\MCF-Remember-this-life"
# Le relais (relais.ps1) arrête claude quand un prompt de reprise est prêt ; cette boucle relance alors une
# session neuve (contexte vide = /clear) qui lit le prompt de reprise.
# -Reprendre (relancer-equipe.ps1, après un plantage) : la première session reprend la dernière conversation du
# dossier (claude --continue) avec un message de reprise ; s'il n'y en a pas, session neuve.
param(
    [Parameter(Mandatory = $true)][string]$Nom,
    [Parameter(Mandatory = $true)][string]$Dossier,
    [string]$Relais = 'I:\Aa_MCF_Studio\orchestre\relais',
    [switch]$Reprendre
)
$ErrorActionPreference = 'Stop'
$Host.UI.RawUI.WindowTitle = $Nom
Set-Location -LiteralPath $Dossier
$archive = Join-Path $Relais 'archive'
New-Item -ItemType Directory -Force -Path $archive | Out-Null
$relance = Join-Path $Relais "$Nom.relance.md"

# Dossier des conversations de Claude Code pour ce dossier de travail (tout caractère non alphanumérique → « - »).
$conversations = Join-Path $env:USERPROFILE ('.claude\projects\' + ($Dossier -replace '[^A-Za-z0-9]', '-'))
$premiere = $true

while ($true) {
    $aReprendre = $premiere -and $Reprendre -and (Get-ChildItem -LiteralPath $conversations -Filter '*.jsonl' -ErrorAction SilentlyContinue)
    $premiere = $false
    if ($aReprendre -and -not (Test-Path -LiteralPath $relance)) {
        Write-Host "[relais] Reprise de la dernière conversation de $Nom"
        & claude --continue -n $Nom "Reprise apres un plantage des terminaux. Verifier d abord l etat reel (git status, processus, PR, dernier essai peut-etre coupe), puis continuer la tache en cours. Passation des que possible (skill mcf-equipe, section 3)."
    } elseif (Test-Path -LiteralPath $relance) {
        $horodatage = Get-Date -Format 'yyyy-MM-dd_HHmmss'
        $prompt = Join-Path $archive (($Nom -replace '[^\w\-]', '_') + ".$horodatage.md")
        Move-Item -LiteralPath $relance -Destination $prompt
        Write-Host "[relais] Nouvelle session $Nom avec le prompt de reprise $prompt"
        & claude -n $Nom "Prompt de reprise de la session precedente : lire le fichier $prompt et l'executer tel quel."
    } else {
        & claude -n $Nom
    }
    # claude est sorti : relancer seulement si le relais a préparé une reprise, sinon rendre la main.
    Start-Sleep -Seconds 2
    if (-not (Test-Path -LiteralPath $relance)) { break }
    try { [Console]::Clear() } catch { }
}
