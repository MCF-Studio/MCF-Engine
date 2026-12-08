# Filet de sécurité : copie des résultats du serveur de build vers le PC toutes les 10 min, jusqu'à l'heure de fin.
# Les sessions rapatrient elles-mêmes ; ce filet couvre un oubli avant la coupure des crédits.
param([datetime]$Fin = (Get-Date).Date.AddHours(10).AddMinutes(15))
$ErrorActionPreference = 'Continue'
$dest = 'I:\Aa_MCF_Studio\orchestre\build-distant\filet'
$dossiers = 'journaux', 'tool/sortie', 'game/sortie', 'sortie'
while ((Get-Date) -lt $Fin) {
    foreach ($d in $dossiers) {
        $local = Join-Path $dest ($d -replace '/', '_')
        New-Item -ItemType Directory -Force $local | Out-Null
        $existe = ssh mcf-build "test -d ~/$d && echo oui" 2>$null
        if ($existe -eq 'oui') {
            scp -q -r "mcf-build:$d/." $local 2>&1 | Out-Null
            "$(Get-Date -Format 'HH:mm:ss') $d -> $local (code $LASTEXITCODE)"
        }
    }
    Start-Sleep -Seconds 600
}
"Filet terminé à $(Get-Date -Format 'HH:mm:ss')"
