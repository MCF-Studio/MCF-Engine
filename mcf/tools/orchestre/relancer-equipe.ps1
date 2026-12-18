# Relance l'équipe d'agents MCF (Engine, Game, Tool, Boss) après un plantage des terminaux, ou la
# recrée de zéro. Chaque session REPREND sa dernière conversation (claude --continue) dans son dossier, porte son nom
# (titre du volet = nom ListAgents, exigé par le relais) et reçoit un premier message de reprise.
# Skill : mcf-orchestre-terminaux. Aucun appel à un modèle ici : le script tape seulement des commandes.
#
# Usage (depuis n'importe quel PowerShell) :
#   powershell -ExecutionPolicy Bypass -File G:\MCF-Engine\mcf\tools\orchestre\relancer-equipe.ps1            # auto
#   ... -Mode Volets      # taper dans les volets PowerShell vides déjà ouverts (focus pris une demi-seconde par volet)
#   ... -Mode Terminal    # ouvrir une nouvelle fenêtre Windows Terminal 2×2 avec les sessions manquantes
#   ... -Sauf Engine      # ne pas relancer une session (ex. la session qui exécute ce script)
#   ... -Neuf             # nouvelles conversations au lieu de reprendre les anciennes
#   ... -Essai            # afficher le plan sans rien lancer
param(
    [ValidateSet('Auto', 'Volets', 'Terminal')][string]$Mode = 'Auto',
    [string[]]$Sauf = @(),
    [switch]$Neuf,
    [switch]$Essai
)
$ErrorActionPreference = 'Stop'
$ici = $PSScriptRoot
$sessionMcf = Join-Path $ici 'session-mcf.ps1'

# Équipe : ordre = ordre des volets (haut gauche, haut droite, bas gauche, bas droite).
$equipe = @(
    @{ Nom = 'Engine';         Dossier = 'G:\MCF-Engine' },
    @{ Nom = 'Game';           Dossier = 'G:\MCF-Remember-this-life' },
    # Tool (ex « tool character », 2026-12-08) : outil de création de persos, vêtements, animations.
    @{ Nom = 'Tool';           Dossier = 'I:\Aa_MCF_Studio\MCF Character Studio' },
    # Boss : chef d'orchestre depuis le 2026-12-08 (décision d'Aroun) ; Engine ne fait plus que le moteur.
    @{ Nom = 'Boss';           Dossier = 'G:\' },
    # Launcher : lanceur du jeu (nouvelle session depuis le 2026-12-09, 19 h, décision de Boss).
    @{ Nom = 'Launcher';       Dossier = 'G:\MCF-Launcher' },
    # Tiktok : jeu idle investigation (Godot) et vidéos du compte @mcfstudio ; dans l'équipe depuis le 2026-12-10.
    @{ Nom = 'Tiktok';         Dossier = 'I:\game_dev\Godot\mcf-investigation' },
    # Nature : 2e agent moteur (végétation, biomes, neige, ciel ; C-2026-12-15-E2 / E4), depuis le 2026-12-15 (Aroun).
    # Même dossier qu'Engine : seul le nom compte.
    @{ Nom = 'Nature';         Dossier = 'G:\MCF-Engine' }
    # En pause depuis le 2026-12-08 (équipe active : Boss, Engine, Game, Tool, Launcher, Tiktok). Pour les remettre : décommenter
    # (et ajouter une virgule après la ligne précédente).
    # @{ Nom = 'app-rtl';        Dossier = 'I:\Aa_MCF_Studio\MCF-app-RTL' },
    # Session Blender d'un asset en cours (Aurex H-5 Sparrow, consigne C-2026-12-05-B2). Retirer quand l'asset est livré.
    # @{ Nom = 'blender';        Dossier = 'G:\MCF-Remember-this-life\assets\vehicles_plan\Aurex\Aurex_H5_Sparrow' },
    # Session carte (relief, puis pose d'objets) : demande d'Aroun du 2026-12-05, consigne C-2026-12-05-C1.
    # @{ Nom = 'carte';          Dossier = 'G:\MCF-Remember-this-life' }
)

function Get-SessionsVivantes {
    $dossier = Join-Path $env:USERPROFILE '.claude\sessions'
    @(Get-ChildItem -LiteralPath $dossier -Filter '*.json' -ErrorAction SilentlyContinue | ForEach-Object {
        try { Get-Content -LiteralPath $_.FullName -Raw | ConvertFrom-Json } catch { $null }
    } | Where-Object {
        $_ -and (Get-Process -Id $_.pid -ErrorAction SilentlyContinue | Where-Object ProcessName -eq 'claude')
    })
}

# Une session est déjà là si un claude vivant porte son nom, ou tourne dans son dossier. Un dossier partagé par
# deux sessions (Game et carte : G:\MCF-Remember-this-life) ne prouve rien : pour lui, seul le nom compte.
$vivantes = Get-SessionsVivantes
$manquantes = @($equipe | Where-Object {
    $s = $_
    $partage = @($equipe | Where-Object { $_.Dossier -eq $s.Dossier }).Count -gt 1
    -not ($Sauf -contains $s.Nom) -and
    -not ($vivantes | Where-Object { $_.name -ceq $s.Nom -or (-not $partage -and $_.cwd -eq $s.Dossier) })
})
foreach ($s in $equipe) {
    $etat = if ($Sauf -contains $s.Nom) { 'exclue' } elseif ($manquantes | Where-Object Nom -eq $s.Nom) { 'à relancer' } else { 'déjà ouverte' }
    Write-Host ("{0,-15} {1,-13} {2}" -f $s.Nom, $etat, $s.Dossier)
}

# Relais des passations : une seule instance (mutex dans relais.ps1), le relancer ne coûte rien.
$relais = Get-CimInstance Win32_Process -Filter "Name='powershell.exe'" | Where-Object { $_.CommandLine -like '*relais.ps1*' }
if (-not $relais) {
    Write-Host 'Relais : arrêté -> démarrage.'
    if (-not $Essai) {
        Start-Process powershell -WindowStyle Hidden -ArgumentList "-ExecutionPolicy Bypass -File `"$(Join-Path $ici 'relais.ps1')`""
    }
} else { Write-Host "Relais : en marche (PID $($relais[0].ProcessId))." }

if ($manquantes.Count -eq 0) { Write-Host 'Rien à relancer.'; return }

function Get-CommandeSession($s) {
    $reprendre = if ($Neuf) { '' } else { ' -Reprendre' }
    "powershell -ExecutionPolicy Bypass -File `"$sessionMcf`" -Nom `"$($s.Nom)`" -Dossier `"$($s.Dossier)`"$reprendre"
}

. (Join-Path $ici 'volets.ps1')

# Volets vides : invite PowerShell sur l'une des 3 dernières lignes, et aucune boîte de saisie de claude.
function Find-VoletsVides {
    $vides = @()
    foreach ($f in [McfClavier]::Terminaux()) {
        foreach ($v in (Get-Volets $f)) {
            try { $texte = $v.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern).DocumentRange.GetText(-1) } catch { continue }
            $dernieres = @($texte -split "`n" | Where-Object { $_.Trim() } | Select-Object -Last 3)
            if (($dernieres | Where-Object { $_ -match '^PS [A-Z]:\\.*>\s*$' }) -and -not ($dernieres | Where-Object { $_ -match 'shift\+tab|❯' })) {
                $vides += @{ Fenetre = $f; Volet = $v }
            }
        }
    }
    return ,$vides
}

if ($Mode -eq 'Auto') {
    $Mode = if ((Find-VoletsVides).Count -ge $manquantes.Count) { 'Volets' } else { 'Terminal' }
}
Write-Host "Mode : $Mode"
if ($Essai) { $manquantes | ForEach-Object { Write-Host "  $(Get-CommandeSession $_)" }; return }

if ($Mode -eq 'Terminal') {
    # Fenêtre 2×2 : nt (haut gauche) ; sp -V (haut droite) ; mf left ; sp -H (bas gauche) ; mf right ; sp -H (bas droite).
    $etapes = @('nt', 'sp -V', 'mf left ; sp -H', 'mf right ; sp -H', 'nt')  # 5e session : nouvel onglet
    $morceaux = @()
    for ($i = 0; $i -lt $manquantes.Count; $i++) {
        $s = $manquantes[$i]
        $morceaux += "$($etapes[$i]) --title `"$($s.Nom)`" -d `"$($s.Dossier)`" $(Get-CommandeSession $s)"
    }
    Start-Process -FilePath 'wt.exe' -ArgumentList ('-w new ' + ($morceaux -join ' ; '))
    Write-Host 'Fenêtre ouverte. Vérifier avec ListAgents (depuis la session Engine) dans 20 s.'
    return
}

# Mode Volets : taper la commande dans chaque volet vide, vérifier, recommencer une fois si la ligne est restée
# incomplète (invite « >> » vue le 2026-12-05 : texte tapé pendant un changement de focus).
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class McfCtrlC { [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
 public static void Envoyer() { keybd_event(0x11,0,0,UIntPtr.Zero); keybd_event(0x43,0,0,UIntPtr.Zero); keybd_event(0x43,0,2,UIntPtr.Zero); keybd_event(0x11,0,2,UIntPtr.Zero); } }
"@ -ErrorAction SilentlyContinue

function Test-ClaudeDansVolet($v) {
    try { $texte = $v.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern).DocumentRange.GetText(-1) } catch { return $false }
    return [bool](@($texte -split "`n" | Where-Object { $_.Trim() } | Select-Object -Last 4) | Where-Object { $_ -match 'shift\+tab|❯' })
}

$vides = Find-VoletsVides
for ($i = 0; $i -lt $manquantes.Count; $i++) {
    $s = $manquantes[$i]
    if ($i -ge $vides.Count) { Write-Host "$($s.Nom) : plus de volet vide. Relancer avec -Mode Terminal."; continue }
    $cible = $vides[$i]
    $actif = Get-Volets $cible.Fenetre | Where-Object { $_.Current.HasKeyboardFocus } | Select-Object -First 1
    $cible.Actif = $actif
    for ($tentative = 1; $tentative -le 2; $tentative++) {
        if ($tentative -eq 2) {
            # Annuler la ligne incomplète : Ctrl+C dans le volet (invite PowerShell neuve, sans claude).
            $avant = [McfClavier]::GetForegroundWindow()
            [McfClavier]::Activer($cible.Fenetre); Start-Sleep -Milliseconds 150
            try { $cible.Volet.SetFocus() } catch { }; Start-Sleep -Milliseconds 200
            [McfCtrlC]::Envoyer(); Start-Sleep -Milliseconds 400
            if ($actif) { try { $actif.SetFocus() } catch { } }; [McfClavier]::Activer($avant)
        }
        $envoi = Send-DansVolet $cible @((Get-CommandeSession $s)) -Effacer
        if (-not $envoi.Ok) { Write-Host "$($s.Nom) : focus perdu pendant la frappe ($($envoi.Essais) essais)." }
        Start-Sleep -Seconds 12
        if (Test-ClaudeDansVolet $cible.Volet) { Write-Host "$($s.Nom) : lancée (essai $tentative)."; break }
        if ($tentative -eq 2) { Write-Host "$($s.Nom) : ÉCHEC, claude absent du volet. Lancer à la main : $(Get-CommandeSession $s)" }
    }
}
Write-Host 'Fini. Vérifier avec ListAgents depuis la session Engine.'
