#requires -Version 7.0
# Banc local Windows. Exemple depuis mcf/ après compilation de l'exemple banc_charge
# ./tools/banc-reseau/paliers.ps1 -Binaire "$env:CARGO_TARGET_DIR/debug/examples/banc_charge.exe" -Clients 200,256
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Binaire,
    [ValidateRange(1,256)][int[]]$Clients = @(200,256),
    [ValidateRange(1,240)][int]$Hz = 30,
    [ValidateRange(1,600)][int]$Duree = 30,
    [ValidateRange(1,32)][int]$Fils = 8,
    [ValidateRange(0,2000)][int]$Etalement = 0,
    [switch]$Pertinence,
    [switch]$Quantification,
    [ValidatePattern('^[1-9][0-9]*:[1-9][0-9]*(,[1-9][0-9]*:[1-9][0-9]*)*$')][string]$Paliers,
    [long]$MasqueServeur = 0,
    [long]$MasqueBots = 0
)

$ErrorActionPreference = 'Stop'
if ($Paliers -and !$Pertinence) { throw 'Les paliers nécessitent -Pertinence.' }
# Les masques dépendent de la topologie de la machine. Zéro conserve l’affinité héritée.
if ($MasqueServeur -or $MasqueBots) {
    $disponibles = (Get-Process -Id $PID).ProcessorAffinity.ToInt64()
    foreach ($masque in @($MasqueServeur, $MasqueBots)) {
        if ($masque -lt 0 -or ($masque -band $disponibles) -ne $masque) {
            throw "Masque de processeurs indisponible sur cette machine ($masque)."
        }
    }
}
$exe = (Resolve-Path -LiteralPath $Binaire).Path
$dossier = Join-Path ([IO.Path]::GetTempPath()) ("mcf-banc-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $dossier | Out-Null
Write-Output "Journaux locaux dans $dossier"
$ancienne = $env:MCF_BANC_CLE
try {
    foreach ($n in $Clients) {
        # Choisir un port local disponible et ne conserver la clé que pour ces deux processus.
        $socket = [Net.Sockets.UdpClient]::new([Net.IPEndPoint]::new([Net.IPAddress]::Loopback, 0))
        $port = $socket.Client.LocalEndPoint.Port
        $socket.Dispose()
        $octets = [byte[]]::new(32)
        [Security.Cryptography.RandomNumberGenerator]::Fill($octets)
        $env:MCF_BANC_CLE = [BitConverter]::ToString($octets).Replace('-', '').ToLowerInvariant()
        $commun = @('--clients', $n, '--hz', $Hz, '--port', $port, '--quantification', [int]$Quantification.IsPresent)
        $options = @('--chauffe', 5, '--duree', $Duree, '--attente-max', 20,
            '--pertinence', [int]$Pertinence.IsPresent, '--etalement', $Etalement)
        if ($Paliers) { $options += @('--paliers', $Paliers) }
        $journal = Join-Path $dossier "$n-$port"
        $serveur = Start-Process -WindowStyle Hidden -PassThru -FilePath $exe -ArgumentList (@('serveur') + $commun + $options) `
            -RedirectStandardOutput "$journal-serveur.log" -RedirectStandardError "$journal-serveur.err"
        if ($MasqueServeur) { $serveur.ProcessorAffinity = [IntPtr]$MasqueServeur }
        Start-Sleep -Milliseconds 500
        if ($serveur.HasExited) { throw "Échec de démarrage du serveur, voir $journal-serveur.err" }
        $bots = Start-Process -WindowStyle Hidden -PassThru -FilePath $exe `
            -ArgumentList (@('bots') + $commun + @('--fils', $Fils, '--duree-max', ($Duree + 30))) `
            -RedirectStandardOutput "$journal-bots.log" -RedirectStandardError "$journal-bots.err"
        if ($MasqueBots) { $bots.ProcessorAffinity = [IntPtr]$MasqueBots }
        $env:MCF_BANC_CLE = $ancienne
        # Le binaire renseigne cpu_pct_1coeur et rss_mo seulement sous Linux.
        # Mesurer le processus serveur entier, attente et chauffe comprises.
        $pic = 0L
        while (!$serveur.WaitForExit(250)) {
            $serveur.Refresh()
            if (!$serveur.HasExited) { $pic = [Math]::Max($pic, $serveur.PeakWorkingSet64) }
        }
        $serveur.WaitForExit()
        $secondes = ($serveur.ExitTime - $serveur.StartTime).TotalSeconds
        $cpu = 100 * $serveur.TotalProcessorTime.TotalSeconds / $secondes
        $mesure = 'PROCESSUS clients={0} cpu_pct_1coeur={1:F1} pic_resident_mio={2:F1}' -f $n, $cpu, ($pic / 1MB)
        if ($MasqueServeur -or $MasqueBots) {
            $mesure += ' masque_serveur={0} masque_bots={1}' -f $MasqueServeur, $MasqueBots
        }
        Set-Content -LiteralPath "$journal-processus.log" -Value $mesure -Encoding utf8
        Write-Output $mesure
        $bots.WaitForExit()
        $lignes = Get-Content -LiteralPath "$journal-serveur.log","$journal-bots.log"
        $lignes | Where-Object { $_ -match '^(RESULTAT|BOTS|\[serveur\])' }
        if ($serveur.ExitCode -ne 0 -or $bots.ExitCode -ne 0 -or
            !($lignes -match "^RESULTAT .*connectes_min=$n ") -or !($lignes -match "^BOTS .*connectes=$n ")) {
            throw "Palier incomplet pour $n clients, voir les journaux $journal-*"
        }
    }
} finally {
    $env:MCF_BANC_CLE = $ancienne
}
