# Retire un worktree git SANS toucher aux dossiers vers lesquels pointent ses jonctions.
#
# Règle (incident du 2026-12-18) : toujours retirer les jonctions et liens symboliques d'un worktree AVANT
# `git worktree remove`. Sinon la suppression suit la jonction et vide la cible (assets\bibliotheque de
# G:\MCF-Engine vidée deux fois : 06/12 et 18/12 ; 1 088 modèles à restaurer).
#
# Usage : powershell -File mcf\tools\retirer-worktree.ps1 -Chemin G:\MCF-Engine-wt\xxx [-Force] [-Essai]
#   -Essai : liste les liens et ne supprime rien.
#   -Force : passe --force à `git worktree remove` (fichiers non suivis ou modifiés dans le worktree).
# Le worktree principal (dossier .git) est refusé.
param(
    [Parameter(Mandatory = $true)][string]$Chemin,
    [switch]$Force,
    [switch]$Essai
)
$ErrorActionPreference = 'Stop'

$racine = (Resolve-Path -LiteralPath $Chemin).Path.TrimEnd('\')
if (Test-Path -LiteralPath (Join-Path $racine '.git') -PathType Container) {
    throw "$racine est un worktree principal (dossier .git) : refusé."
}
if (-not (Test-Path -LiteralPath (Join-Path $racine '.git') -PathType Leaf)) {
    throw "$racine n'est pas un worktree git (pas de fichier .git)."
}
$racineInfo = Get-Item -LiteralPath $racine -Force
if ($racineInfo.Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw "$racine est lui-même une jonction : refusé."
}

# Parcours sans jamais entrer dans une jonction ou un lien (Get-ChildItem -Recurse de PowerShell 5.1 les suit).
$liens = New-Object System.Collections.Generic.List[string]
$a_voir = New-Object System.Collections.Generic.Stack[string]
$a_voir.Push($racine)
while ($a_voir.Count -gt 0) {
    $dossier = $a_voir.Pop()
    foreach ($e in [IO.Directory]::EnumerateFileSystemEntries($dossier)) {
        $attr = [IO.File]::GetAttributes($e)
        if ($attr -band [IO.FileAttributes]::ReparsePoint) {
            $liens.Add($e)
        } elseif ($attr -band [IO.FileAttributes]::Directory) {
            $a_voir.Push($e)
        }
    }
}

foreach ($l in $liens) {
    $item = Get-Item -LiteralPath $l -Force
    "lien : $l -> $($item.Target)"
    if (-not $Essai) {
        # Supprime le lien lui-même (non récursif) : la cible n'est pas lue.
        if ($item.PSIsContainer) { [IO.Directory]::Delete($l, $false) } else { [IO.File]::Delete($l) }
    }
}
"$($liens.Count) lien(s) $(if ($Essai) { 'trouvé(s)' } else { 'retiré(s)' })"
if ($Essai) { return }

$arguments = @('worktree', 'remove')
if ($Force) { $arguments += '--force' }
$arguments += $racine
& git @arguments
if ($LASTEXITCODE -ne 0) { throw "git worktree remove : code $LASTEXITCODE" }
"worktree retiré : $racine"
