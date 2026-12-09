# Essai HORS LIGNE de Send-DansVolet (volets.ps1) : aucune touche réelle, aucun focus pris. Les frappes, le focus et
# l'attente d'inactivité sont remplacés par un volet simulé. Usage :
#   powershell -ExecutionPolicy Bypass -File mcf\tools\orchestre\volets.essai.ps1
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'volets.ps1')

# Volet simulé : lignes envoyées (Entrée), ligne en cours, et ce qui part ailleurs quand le focus est perdu.
function Reset-Simulation([int]$perteApres = -1, [int]$pertesFocus = 1, [int]$refusReprise = 0) {
    $script:envoyees = New-Object System.Collections.Generic.List[string]
    $script:enCours = ''
    $script:ailleurs = ''
    $script:focus = $false
    $script:tapes = 0
    $script:perteApres = $perteApres      # le focus part après ce nombre de caractères tapés (-1 : jamais)
    $script:pertesFocus = $pertesFocus    # nombre de pertes
    $script:refusReprise = $refusReprise  # nombre de reprises de focus refusées
}
function Set-FocusVolet($cible) {
    if ($script:refusReprise -gt 0) { $script:refusReprise--; return }
    $script:focus = $true
}
function Test-FocusVolet($cible, [string]$nom) { return $script:focus }
function Wait-UtilisateurInactif([int]$ms = 2000) { }
function Send-Texte([string]$texte) {
    foreach ($c in $texte.ToCharArray()) {
        if ($script:focus) { $script:enCours += $c } else { $script:ailleurs += $c }
        $script:tapes++
        if ($script:pertesFocus -gt 0 -and $script:tapes -eq $script:perteApres) {
            $script:focus = $false; $script:pertesFocus--; $script:tapes = 0
        }
    }
}
function Send-Entree { if ($script:focus) { $script:envoyees.Add($script:enCours); $script:enCours = '' } }
function Send-Retour([int]$n) {
    if (-not $script:focus) { return }
    $script:enCours = $script:enCours.Substring(0, [Math]::Max(0, $script:enCours.Length - $n))
}

$cible = @{ Fenetre = [IntPtr]12345; Volet = $null }
$lignes = @('/clear', 'Prompt de reprise de la session précédente : lire le fichier X.md et l''exécuter tel quel.')
$echecs = 0
function Assert-Egal($attendu, $obtenu, [string]$quoi) {
    if ("$attendu" -cne "$obtenu") { Write-Host "ÉCHEC $quoi : attendu « $attendu », obtenu « $obtenu »"; $script:echecs++ }
}

# 1. Aucun changement de focus : deux lignes envoyées, un essai.
Reset-Simulation
$r = Send-DansVolet $cible $lignes -pauseMs 0 -Nom 'Engine'
Assert-Egal $true $r.Ok '1 Ok'; Assert-Egal 1 $r.Essais '1 essais'; Assert-Egal ($lignes -join '|') ($script:envoyees -join '|') '1 lignes'

# 2. Focus perdu au milieu de la 2e ligne (comme le 09/12) : 6 caractères au plus partent ailleurs, la ligne est
#    effacée puis retapée, /clear n'est pas renvoyé.
Reset-Simulation -perteApres 33
$r = Send-DansVolet $cible $lignes -pauseMs 0 -Nom 'Engine'
Assert-Egal $true $r.Ok '2 Ok'; Assert-Egal 2 $r.Essais '2 essais'
Assert-Egal ($lignes -join '|') ($script:envoyees -join '|') '2 lignes'
if ($script:ailleurs.Length -gt 8) { Write-Host "ÉCHEC 2 : $($script:ailleurs.Length) caractères ailleurs (8 au plus)"; $echecs++ }
Assert-Egal '' $script:enCours '2 ligne en cours vide'

# 3. Focus perdu juste avant Entrée (dernier caractère de /clear tapé) : rien d'envoyé à moitié.
Reset-Simulation -perteApres 6
$r = Send-DansVolet $cible $lignes -pauseMs 0 -Nom 'Engine'
Assert-Egal $true $r.Ok '3 Ok'; Assert-Egal ($lignes -join '|') ($script:envoyees -join '|') '3 lignes'
Assert-Egal '' $script:ailleurs '3 rien ailleurs'

# 4. Focus perdu et jamais repris : 3 essais, échec sur la 2e ligne, rien tapé par-dessus la ligne commencée.
Reset-Simulation -perteApres 33 -refusReprise 99
$script:focus = $true   # focus initial donné, puis refusé à chaque reprise
$r = Send-DansVolet $cible $lignes -pauseMs 0 -Nom 'Engine'
Assert-Egal $false $r.Ok '4 Ok'; Assert-Egal 3 $r.Essais '4 essais'; Assert-Egal 1 $r.Ligne '4 ligne'
Assert-Egal 1 $script:envoyees.Count '4 /clear seul envoyé'
if ($r.AEffacer -lt $script:enCours.Length) { Write-Host "ÉCHEC 4 : AEffacer $($r.AEffacer) < $($script:enCours.Length)"; $echecs++ }

if ($echecs) { Write-Host "$echecs échec(s)"; exit 1 }
Write-Host 'Send-DansVolet : 4 scénarios réussis.'
