# Ménage d'une cible de compilation partagée, à la fin de chaque créneau (C-2026-12-18-E4, règle de Boss).
#
#   powershell -NoProfile -File mcf\tools\menage-cible.ps1                       # I:\cargo-cibles\moteur-dev
#   powershell -NoProfile -File mcf\tools\menage-cible.ps1 -Cible <dossier> -Essai   # liste sans supprimer
#
# Supprime (caches seulement, cargo les refait) :
#   - debug\examples et debug\incremental ;
#   - dans debug\deps : les anciennes copies des binaires de test (<nom>-<empreinte>.exe / .pdb), sauf la plus récente
#     de chaque nom. Les .rlib / .rmeta des dépendances sont gardés (les supprimer = recompiler Bevy).
# Refus si un cargo ou un rustc tourne : la cible est peut-être en cours d'écriture.

param(
    [string]$Cible = 'I:\cargo-cibles\moteur-dev',
    [switch]$Essai
)

$ErrorActionPreference = 'Stop'

if (Get-Process cargo, rustc -ErrorAction SilentlyContinue) {
    Write-Output 'Un cargo ou un rustc tourne : ménage refusé.'
    exit 1
}
$debug = Join-Path $Cible 'debug'
if (-not (Test-Path (Join-Path $debug 'deps'))) {
    Write-Output "Pas de cible de compilation dans « $Cible »."
    exit 1
}

function Get-TailleGo([string]$Chemin) {
    if (-not (Test-Path $Chemin)) { return 0 }
    $s = (Get-ChildItem $Chemin -Recurse -File -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum
    return [math]::Round($s / 1GB, 2)
}

$avant = Get-TailleGo $debug
$aSupprimer = @()
foreach ($d in 'examples', 'incremental') {
    $p = Join-Path $debug $d
    if (Test-Path $p) { $aSupprimer += Get-Item $p }
}
# Binaires de test : <nom>-<16 hex>.exe, avec leur .pdb (même nom de base).
$binaires = Get-ChildItem (Join-Path $debug 'deps') -File -Filter '*.exe' |
    Where-Object { $_.BaseName -match '^(.+)-[0-9a-f]{16}$' } |
    Group-Object { $_.BaseName -replace '-[0-9a-f]{16}$', '' }
foreach ($g in $binaires) {
    $anciens = $g.Group | Sort-Object LastWriteTime -Descending | Select-Object -Skip 1
    foreach ($exe in $anciens) {
        $aSupprimer += $exe
        $pdb = [IO.Path]::ChangeExtension($exe.FullName, '.pdb')
        if (Test-Path $pdb) { $aSupprimer += Get-Item $pdb }
    }
}

foreach ($e in $aSupprimer) {
    if ($Essai) {
        Write-Output "à supprimer : $($e.FullName)"
    } else {
        Remove-Item -LiteralPath $e.FullName -Recurse -Force
    }
}
$apres = Get-TailleGo $debug
Write-Output ("Cible {0} : {1} Go avant, {2} Go après ({3} éléments{4})." -f $Cible, $avant, $apres, $aSupprimer.Count, $(if ($Essai) { ', essai : rien supprimé' } else { '' }))
