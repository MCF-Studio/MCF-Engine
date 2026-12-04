# Comparaison CPU reproductible, lecture seule. Depuis mcf/ : ./bench/terrain.ps1 -Carte <dossier>.
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Carte,
    [ValidateRange(3,10)][int]$Repetitions=3,
    [switch]$SansCompilation
)
$ErrorActionPreference='Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $carteResolue=(Resolve-Path -LiteralPath $Carte).Path
    if (-not $SansCompilation) {
        & cargo build --locked --offline --profile bench-release -p mcf_editor --features mesures -j 4
        if ($LASTEXITCODE -ne 0) { throw 'Compilation échouée.' }
    }
    $exe=(Resolve-Path 'target/bench-release/mcf_editor.exe').Path
    $sortie=Join-Path (Get-Location) ('bench/results/terrain-'+(Get-Date -Format 'yyyyMMdd-HHmmss'))
    New-Item -ItemType Directory -Path $sortie | Out-Null
    $fichiers=@('carte.mcfcarte.json','reseau.json','paysage.json') | ForEach-Object {Join-Path $carteResolue $_} | Where-Object {Test-Path -LiteralPath $_}
    $empreintes=@(Get-FileHash -LiteralPath $fichiers -Algorithm SHA256 | Select-Object Path,Hash)
    [ordered]@{
        date_utc=[DateTime]::UtcNow.ToString('o');commit=(& git rev-parse HEAD)
        modifications=@(& git status --short --untracked-files=no)
        profil='bench-release';binaire_sha256=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
        carte=$carteResolue;empreintes=$empreintes
        cpu=@((Get-CimInstance Win32_Processor).Name);ram_octets=(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory
        sessions_moteur=@(Get-Process | Where-Object MainWindowTitle -like 'MCF Engine*' | Select-Object ProcessName,Id,MainWindowTitle)
        limites='CPU : construction et recentrage de tuiles ; pas un temps complet par image. Cache non purgé. Ordre des variantes alterné.'
    } | ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8 (Join-Path $sortie 'contexte.json')
    $bilans=@(); $terrains=@()
    $mediane={ param($valeurs) $trie=@($valeurs | Sort-Object); $trie[[int][math]::Floor($trie.Count/2)] }
    for($i=1;$i -le $Repetitions;$i++) {
        $csv=Join-Path $sortie "passage-$i.csv"
        & $exe --mesurer-terrain $carteResolue > $csv 2> (Join-Path $sortie "passage-$i.stderr.log")
        if($LASTEXITCODE -ne 0) {throw "Mesure $i échouée ; bruts conservés dans $sortie."}
        $lignes=@(Get-Content -LiteralPath $csv)
        $terrains+=@($lignes | Where-Object {$_ -like '# empreinte_terrain_64;*'})
        $donnees=@($lignes | Where-Object {-not $_.StartsWith('#')} | ConvertFrom-Csv -Delimiter ';')
        $sommes=@(0.0,0.0,0.0)
        $groupes=@($donnees | Group-Object tuile_x,tuile_z)
        foreach($groupe in $groupes) {
            $k=0
            foreach($colonne in @('reference_ms','plan_3d_ms','seule_3d_ms')) {
                $valeurs=@($groupe.Group | ForEach-Object {[double]::Parse($_.$colonne,[Globalization.CultureInfo]::InvariantCulture)})
                $sommes[$k]+=(& $mediane $valeurs);$k++
            }
        }
        $bilans+=[pscustomobject]@{passage=$i;tuiles=$groupes.Count;reference_ms=[math]::Round($sommes[0],3);plan_3d_ms=[math]::Round($sommes[1],3);seule_3d_ms=[math]::Round($sommes[2],3);reduction_pct=[math]::Round(100*(1-$sommes[2]/$sommes[0]),2)}
        Write-Host "Passage $i terminé (somme des médianes par tuile)."
    }
    $bilans | ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $sortie 'bilans.json')
    $apres=@(Get-FileHash -LiteralPath $fichiers -Algorithm SHA256 | Select-Object Path,Hash)
    if(($terrains | Select-Object -Unique).Count -ne 1 -or (Compare-Object $empreintes $apres -Property Path,Hash)) {
        throw 'Données différentes entre les passages : comparaison rejetée, bruts conservés.'
    }
    $bilans | Format-Table -AutoSize
    Write-Host "Bruts : $sortie"
} finally {Pop-Location}
