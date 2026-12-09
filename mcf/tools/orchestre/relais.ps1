# Relais des passations MCF : surveille les prompts de reprise déposés par les sessions Claude Code et relance
# chaque session avec un contexte vide, DANS SON PROPRE TERMINAL. Aucun appel à un modèle : coût nul.
#
# Protocole :
#   1. La session <Nom> fait sa passation (commit), puis écrit en DERNIER son prompt de reprise dans
#      <Relais>\<Nom>.prompt.md (Nom = nom exact de ListAgents) et termine sa réponse.
#   2. Ce relais attend que la session soit « idle » depuis $AttenteIdle s (état lu dans ~/.claude/sessions/<pid>.json).
#   3. Il trouve le volet Windows Terminal dont le titre est le nom de la session (volets.ps1), prend le focus un
#      instant (accord d'Aroun), tape « /clear » puis la ligne de reprise, et rend le premier plan.
#      Une session sans nom (titre = résumé de conversation) n'est pas trouvée : « /rename <Nom> » une fois.
#      Avant chaque morceau de 8 caractères et avant Entrée : contrôle que le volet cible a le clavier (fenêtre, titre,
#      focus du volet). Sinon : arrêt, 20 s sans frappe d'Aroun, effacement de la ligne commencée, nouvelle frappe ;
#      3 essais au plus, puis « focus perdu » au journal (prompt à donner à la main). Essai : volets.essai.ps1.
#   4. Si claude ne tourne plus : relance dans le volet revenu à l'invite PowerShell ; sinon, dernier recours, un
#      nouvel onglet (session-mcf.ps1).
# Lancement (une seule instance) :
#   Start-Process powershell -WindowStyle Hidden -ArgumentList '-ExecutionPolicy Bypass -File "G:\MCF-Engine\mcf\tools\orchestre\relais.ps1"'
param(
    [string]$Relais = 'I:\Aa_MCF_Studio\orchestre\relais',
    [int]$AttenteIdle = 20,
    [int]$Periode = 5
)
$ErrorActionPreference = 'Continue'
$script = Join-Path $PSScriptRoot 'session-mcf.ps1'
$sessions = Join-Path $env:USERPROFILE '.claude\sessions'
New-Item -ItemType Directory -Force -Path (Join-Path $Relais 'archive') | Out-Null
$journal = Join-Path $Relais 'relais.log'
. (Join-Path $PSScriptRoot 'volets.ps1')

function Write-Journal([string]$texte) {
    $ligne = '{0:yyyy-MM-dd HH:mm:ss}  {1}' -f (Get-Date), $texte
    Add-Content -LiteralPath $journal -Value $ligne -Encoding UTF8
}

$mutex = New-Object System.Threading.Mutex($false, 'Global\mcf-relais-passations')
if (-not $mutex.WaitOne(0)) { Write-Host 'Relais déjà lancé.'; exit 0 }
Write-Journal "Relais démarré (PID $PID), dossier $Relais"
$signales = @{}

function Get-SessionMcf([string]$nom) {
    $toutes = Get-ChildItem -LiteralPath $sessions -Filter '*.json' -ErrorAction SilentlyContinue | ForEach-Object {
        try { Get-Content -LiteralPath $_.FullName -Raw | ConvertFrom-Json } catch { $null }
    } | Where-Object { $_ -and $_.name -eq $nom }
    $vivante = $toutes | Where-Object {
        $p = Get-Process -Id $_.pid -ErrorAction SilentlyContinue
        $p -and $p.ProcessName -eq 'claude'
    } | Sort-Object startedAt -Descending | Select-Object -First 1
    if ($vivante) { return @{ Session = $vivante; Vivante = $true } }
    $derniere = $toutes | Sort-Object startedAt -Descending | Select-Object -First 1
    if (-not $derniere) { return $null }
    # Session relancée à la main sous un autre nom : la retrouver par son dossier, si elle est la seule vivante là.
    $memeDossier = @(Get-ChildItem -LiteralPath $sessions -Filter '*.json' -ErrorAction SilentlyContinue | ForEach-Object {
        try { Get-Content -LiteralPath $_.FullName -Raw | ConvertFrom-Json } catch { $null }
    } | Where-Object {
        $_ -and $_.cwd -eq $derniere.cwd -and $_.kind -eq 'interactive' -and
        (Get-Process -Id $_.pid -ErrorAction SilentlyContinue | Where-Object ProcessName -eq 'claude')
    })
    if ($memeDossier.Count -eq 1) { return @{ Session = $memeDossier[0]; Vivante = $true } }
    if ($memeDossier.Count -gt 1) { return $null }   # ambigu : ne rien arrêter, le prompt reste en attente
    return @{ Session = $derniere; Vivante = $false }
}

function Open-OngletSession([string]$nom, [string]$dossier) {
    $arguments = "-w 0 nt --title `"$nom`" -d `"$dossier`" powershell -NoExit -ExecutionPolicy Bypass -File `"$script`" -Nom `"$nom`" -Dossier `"$dossier`""
    Start-Process -FilePath 'wt.exe' -ArgumentList $arguments
}

function Get-ArchivePrompt([System.IO.FileInfo]$fichier, [string]$nom) {
    $sur = $nom -replace '[^\w\-]', '_'
    $dest = Join-Path (Join-Path $Relais 'archive') ("$sur.{0:yyyy-MM-dd_HHmmss}.md" -f (Get-Date))
    Move-Item -LiteralPath $fichier.FullName -Destination $dest -Force
    return $dest
}

# Résultat d'une frappe dans un volet (Send-DansVolet). Focus perdu 3 fois : le prompt reste dans l'archive, à
# donner à la main ; il n'est pas remis en attente (sinon le relais retaperait en boucle dans un volet disputé).
function Write-Envoi([string]$nom, $r, [string]$archive, [string]$fait) {
    if ($r.Ok) {
        $reprises = if ($r.Essais -gt 1) { " après $($r.Essais) essais (focus perdu puis repris)" } else { '' }
        Write-Journal "$nom : $fait$reprises ($archive)"
    } else {
        Write-Journal ("$nom : focus perdu, $($r.Essais) essais, ligne $($r.Ligne + 1) non envoyée" +
            "$(if ($r.AEffacer -gt 0) { ", $($r.AEffacer) caractères restés dans le volet" }). " +
            "Prompt à donner à la main : $archive")
    }
}

function Write-JournalUneFois([string]$cle, [string]$texte) {
    if (-not $signales[$cle]) { Write-Journal $texte; $signales[$cle] = $true }
}

while ($true) {
  # Une erreur (fenêtre fermée pendant la lecture UI Automation, fichier pris) ne doit jamais arrêter le relais :
  # elle est notée au journal et la boucle continue (relais trouvé mort le 2026-12-05 après 2 h 48, sans trace).
  try {
    Get-ChildItem -LiteralPath $Relais -Filter '*.prompt.md' -ErrorAction SilentlyContinue | ForEach-Object {
        $fichier = $_
        $nom = $fichier.Name.Substring(0, $fichier.Name.Length - '.prompt.md'.Length)
        if (((Get-Date) - $fichier.LastWriteTime).TotalSeconds -lt 10) { return }   # écriture peut-être en cours
        $info = Get-SessionMcf $nom
        if (-not $info) { Write-JournalUneFois $nom "Aucune session nommée '$nom' : prompt laissé en attente."; return }
        $s = $info.Session

        if ($info.Vivante) {
            # Session vivante : attendre qu'elle soit inactive, puis taper /clear et le prompt dans SON volet.
            $depuis = ([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() - [int64]$s.statusUpdatedAt) / 1000
            if ($s.status -ne 'idle' -or $depuis -lt $AttenteIdle) { return }
            $titre = $s.name
            $cibles = Find-VoletsSession $titre
            if ($cibles.Count -eq 0 -and $s.name -ne $nom) { $titre = $nom; $cibles = Find-VoletsSession $titre }
            if ($cibles.Count -eq 0) {
                Write-JournalUneFois "$nom-volet" "$nom : volet introuvable (titre du terminal différent du nom). Taper « /rename $nom » dans son terminal. Prompt en attente."
                return
            }
            if ($cibles.Count -gt 1) {
                Write-JournalUneFois "$nom-volet" "$nom : $($cibles.Count) volets portent ce nom. Fermer l'ancien ou le renommer. Prompt en attente."
                return
            }
            $cible = $cibles[0]
            $archive = Get-ArchivePrompt $fichier $nom
            $r = Send-DansVolet $cible @('/clear', "Prompt de reprise de la session précédente : lire le fichier $archive et l'exécuter tel quel.") -Nom $titre
            Write-Envoi $nom $r $archive '/clear et prompt de reprise tapés dans son volet'
        } else {
            # claude ne tourne plus : relancer dans le volet revenu à l'invite PowerShell, sinon nouvel onglet.
            $cible = Find-VoletInvite $s.cwd
            $archive = Get-ArchivePrompt $fichier $nom
            if ($cible) {
                # claude arrêté de force laisse ses modes de terminal (focus, encodage des touches) : les couper d'abord.
                $r = Send-DansVolet $cible -Effacer -pauseMs 600 @('[Console]::Write([char]27 + ''[?1004l'' + [char]27 + ''[<u'' + [char]27 + ''[?9001l'')', "claude -n `"$nom`" `"Prompt de reprise de la session précédente : lire le fichier $archive et l'exécuter tel quel.`"")
                Write-Envoi $nom $r $archive 'claude relancé dans son ancien volet'
            } else {
                Copy-Item -LiteralPath $archive -Destination (Join-Path $Relais "$nom.relance.md") -Force
                Open-OngletSession $nom $s.cwd
                Write-Journal "$nom : aucun volet trouvé, nouvel onglet ouvert dans $($s.cwd)"
            }
        }
        $signales.Remove($nom); $signales.Remove("$nom-volet")
    }
  } catch {
    Write-JournalUneFois "erreur:$($_.Exception.Message)" "Erreur (relais toujours en marche) : $($_.Exception.Message) ligne $($_.InvocationInfo.ScriptLineNumber)"
  }
    Start-Sleep -Seconds $Periode
}
