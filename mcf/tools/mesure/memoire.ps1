#requires -Version 7.0
# Windows, lecture seule. Exemples depuis mcf/
# ./tools/mesure/memoire.ps1 | Format-Table
# ./tools/mesure/memoire.ps1 -Releves 60 -Intervalle 2 -ProcessusId 1234 | Export-Csv -NoClobber -Path memoire.csv
# PriveMio = octets privés engagés, y compris les pages sorties de la RAM.
# ResidentMio = pages en RAM, y compris les pages partagées (ne pas les sommer).
# EngagementLibreMio = marge d'engagement Windows, distincte de la RAM disponible.
[CmdletBinding()]
param(
    [ValidateRange(1,86400)][int]$Releves = 1,
    [ValidateRange(1,3600)][int]$Intervalle = 2,
    [int[]]$ProcessusId = @()
)

$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Les compteurs de mémoire de ce relevé exigent Windows.' }
$suivis = @('rust-analyzer','rustc','cargo','link','rust-lld','mcf_editor','MCF Engine','rtl_jeu','rtl_serveur')
for ($i = 0; $i -lt $Releves; $i++) {
    if ($i -gt 0) { Start-Sleep -Seconds $Intervalle }
    $os = Get-CimInstance -ClassName Win32_OperatingSystem -Property FreePhysicalMemory,FreeVirtualMemory
    $instant = [DateTimeOffset]::Now.ToString('o')
    $processus = @(Get-Process | Where-Object { $_.ProcessName -in $suivis -or $_.Id -in $ProcessusId })
    # Conserver les mesures système même quand les processus suivis sont fermés.
    if (!$processus.Count) { $processus = @($null) }
    foreach ($p in $processus) {
        [pscustomobject]@{
            Instant = $instant
            Processus = $p.ProcessName ?? 'Système'
            Id = $p.Id
            PriveMio = if ($p) { [Math]::Round($p.PrivateMemorySize64 / 1MB, 1) }
            ResidentMio = if ($p) { [Math]::Round($p.WorkingSet64 / 1MB, 1) }
            RamLibreMio = [Math]::Round($os.FreePhysicalMemory / 1024)
            EngagementLibreMio = [Math]::Round($os.FreeVirtualMemory / 1024)
        }
    }
}
