# Lance une session Claude Code nommée et la relance dans le même onglet à chaque passation.
# Usage : powershell -NoExit -ExecutionPolicy Bypass -File session-mcf.ps1 -Nom "Game" -Dossier "G:\MCF-Remember-this-life"
# Le relais (relais.ps1) arrête claude quand un prompt de reprise est prêt ; cette boucle relance alors une
# session neuve (contexte vide = /clear) qui lit le prompt de reprise.
param(
    [Parameter(Mandatory = $true)][string]$Nom,
    [Parameter(Mandatory = $true)][string]$Dossier,
    [string]$Relais = 'I:\Aa_MCF_Studio\orchestre\relais'
)
$ErrorActionPreference = 'Stop'
$Host.UI.RawUI.WindowTitle = $Nom
Set-Location -LiteralPath $Dossier
$archive = Join-Path $Relais 'archive'
New-Item -ItemType Directory -Force -Path $archive | Out-Null
$relance = Join-Path $Relais "$Nom.relance.md"

while ($true) {
    if (Test-Path -LiteralPath $relance) {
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
