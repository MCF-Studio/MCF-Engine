# Campagne exploratoire synthétique ; ne remplace pas le test A sur la carte réelle.
# Depuis mcf/ : ./bench/calibrage.ps1 (ou -SansCompilation après un build vérifié).
[CmdletBinding()]
param(
    [ValidateRange(3, 10)][int]$Repetitions = 3,
    [switch]$SansCompilation
)
$ErrorActionPreference = 'Stop'
$racine = Split-Path -Parent $PSScriptRoot
Push-Location $racine
try {
    if (-not $SansCompilation) {
        & cargo build --locked --offline --profile bench-release -p mcf_bench --bin mcf_bench_scene -j 6
        if ($LASTEXITCODE -ne 0) { throw 'Compilation du calibrage échouée.' }
    }
    $binaire = (Resolve-Path 'target/bench-release/mcf_bench_scene.exe').Path
    $sortie = Join-Path $racine ('bench/results/audit-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
    New-Item -ItemType Directory -Path $sortie | Out-Null
    $contexte = [ordered]@{
        date_utc = [DateTime]::UtcNow.ToString('o')
        commit = (& git rev-parse HEAD)
        fichiers_modifies = @(& git status --short --untracked-files=no)
        profil = 'bench-release'
        binaire_sha256 = (Get-FileHash -LiteralPath $binaire -Algorithm SHA256).Hash
        cpu = @((Get-CimInstance Win32_Processor).Name)
        ram_octets = (Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory
        gpu = @(Get-CimInstance Win32_VideoController | Select-Object Name, DriverVersion)
        os = (Get-CimInstance Win32_OperatingSystem).Caption
        autres_sessions_moteur = @(Get-Process | Where-Object MainWindowTitle -like 'MCF Engine*' | Select-Object ProcessName, Id, MainWindowTitle)
        arguments = @('--objets', '100000', '--modeles', '20', '--materiaux', '8', '--lampes', '200', '--taille', '2000', '--duree', '40')
        chauffe_secondes = 5
        cache = 'Caches disque et pilote non purgés ; aucun passage ne constitue un test à froid contrôlé.'
        repetitions = $Repetitions
        limites = 'Scène synthétique, sans LOD ; aucune capacité RP démontrée. Pas de compilation simultanée.'
    }
    $contexte | ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8 (Join-Path $sortie 'contexte.json')
    $ancienneSortie = $env:MCF_BENCH_OUT
    try {
        $env:MCF_BENCH_OUT = $sortie
        $arguments = $contexte.arguments
        for ($i = 1; $i -le $Repetitions; $i++) {
            Write-Host "Calibrage $i/$Repetitions : laisser la fenêtre au premier plan."
            & $binaire @arguments *> (Join-Path $sortie "passage-$i.log")
            if ($LASTEXITCODE -ne 0) { throw "Échec du passage $i ; journaux conservés dans $sortie." }
        }
    } finally { $env:MCF_BENCH_OUT = $ancienneSortie }
    $bilans = foreach ($dossier in Get-ChildItem -LiteralPath $sortie -Directory) {
        $resume = Join-Path $dossier.FullName 'summary.txt'
        if (-not (Test-Path -LiteralPath $resume)) { continue }
        $champs = @{}
        foreach ($ligne in Get-Content -LiteralPath $resume) {
            $parties = $ligne -split ' = ', 2
            if ($parties.Count -eq 2) { $champs[$parties[0]] = $parties[1] }
        }
        [pscustomobject]@{
            dossier = $dossier.Name
            resolution = $champs['resolution']
            focus_valide = ($champs['images_sans_focus'] -eq '0' -and $champs['images_fenetre_masquee'] -eq '0')
            conforme_1080p = ($champs['resolution'] -eq '1920x1080')
            fps_moyen = $champs['fps_moyen']
            fps_1pct_low = $champs['fps_1pct_low']
            ms_p99 = $champs['ms_p99']
            gpu_moyen_ms = $champs['rendu_gpu_moyen_ms']
        }
    }
    @($bilans) | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 (Join-Path $sortie 'bilans.json')
    $bilans | Format-Table -AutoSize
    Write-Host "Résultats bruts conservés : $sortie"
} finally { Pop-Location }
