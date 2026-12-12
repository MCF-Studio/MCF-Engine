# 8 mesures du point (3) brume (aube / ville × 4 réglages). À lancer SEULEMENT au signal de Boss (créneau GPU).
# Reprise partielle : réduire la liste des scènes (ex. seulement 'ville').
$ErrorActionPreference = 'Stop'
$script = 'G:\MCF-Engine-wt\brume\mcf\tools\mesure\mesurer-discret.ps1'
$d = 'I:\cargo-cibles\brume-budget'
$main = "$d\demo_ambiance-main-33d9ad68b.exe"
$brume = "$d\demo_ambiance-brume-6f5024f08.exe"
$cas = @(
    @{ Exe = $main;  Var = 'main';       Opt = @() },
    @{ Exe = $brume; Var = 'plein';      Opt = @() },
    @{ Exe = $brume; Var = 'demi';       Opt = @('--brume-demi') },
    @{ Exe = $brume; Var = 'demi-pas32'; Opt = @('--brume-demi', '--pas-brume', '32') }
)
$res = @()
:externe foreach ($scene in 'aube', 'ville') {
    foreach ($c in $cas) {
        $nom = "$scene-$($c.Var)"
        $libre = [math]::Round((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1MB, 2)
        "$nom : mémoire libre $libre Go"
        if ($libre -lt 1) { "ARRÊT : mémoire libre < 1 Go avant $nom"; break externe }
        $avant = Get-Date
        & $script -Exe $c.Exe -Nom $nom -Options (@('--scene', $scene) + $c.Opt)
        $dir = Get-ChildItem "$d\mesures" -Directory | Where-Object { $_.LastWriteTime -ge $avant } |
            Sort-Object LastWriteTime | Select-Object -Last 1
        $l = if ($dir) { Import-Csv "$($dir.FullName)\passes.csv" | Where-Object passe -eq 'volumetric_lighting' }
        $res += [pscustomobject]@{ cas = $nom; dossier = $dir.Name; moyen = $l.gpu_moyen_ms; p99 = $l.gpu_p99_ms; pic = $l.gpu_pic_ms; images = $l.images }
        Start-Sleep -Seconds 3
    }
}
$res | Format-Table -AutoSize | Out-String -Width 200
$res | Export-Csv "$d\resume-brume.csv" -NoTypeInformation -Encoding UTF8
