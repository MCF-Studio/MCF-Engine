# Mesure discrète d'un exe de démo MCF (Bevy + mcf_bench) sur le PC d'Aroun, SANS LUI PRENDRE LE FOCUS.
# Fenêtre lancée réduite, puis replacée hors écran sans activation (SW_SHOWNOACTIVATE, SWP_NOACTIVATE), taille
# client inchangée. Contrôle du premier plan (GetForegroundWindow) 2 s après le lancement puis à chaque seconde :
# si la fenêtre de la démo passe au premier plan, arrêt immédiat par PID (mesure refusée). Arrêt par PID seulement.
# Exemple :
#   & mcf\tools\mesure\mesurer-discret.ps1 -Exe I:\cargo-cibles\lumiere-sondes\demo_ambiance-6482405d.exe `
#       -Nom ny-sondes-oui -Options '--scene','ny','--sondes','oui'
# Rappel (Boss, 2026-12-11) : comparer deux mesures faites dans les mêmes conditions (sans focus les deux) et le
# temps GPU par passe ; les images par seconde sont limitées sans focus, c'est accepté.
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Nom,      # ex. ny-sondes-oui (journal <Nom>.log)
    [string[]]$Options = @(),                # options de la démo avant --mesure (ex. '--scene','ny')
    [string]$Dossier = (Split-Path -Parent $Exe),
    [int]$Duree = 30
)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class W {
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct WP { public int len, flags, show; public POINT min, max; public RECT norm; }
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowPlacement(IntPtr h, ref WP p);
  [DllImport("user32.dll")] public static extern bool SetWindowPlacement(IntPtr h, ref WP p);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
  public static IntPtr Trouver(uint pid) {
    IntPtr res = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid) { var s = new StringBuilder(64); GetClassName(h, s, 64);
        if (s.ToString() == "Window Class") { res = h; return false; } }
      return true; }, IntPtr.Zero);
    return res;
  }
}
'@
[W]::SetProcessDPIAware() | Out-Null
$env:MCF_BENCH_OUT = Join-Path $Dossier 'mesures'
New-Item -ItemType Directory -Force $env:MCF_BENCH_OUT | Out-Null
$journal = Join-Path $Dossier "$Nom.log"
$args_ = $Options + @('--mesure', '--duree', "$Duree", '--largeur', '1920', '--hauteur', '1080', '--position', '-4000,0')
if (Get-Process cargo, rustc -ErrorAction SilentlyContinue) { throw 'build cargo en cours : pas de mesure' }
# Lancement par WMI (parent WmiPrvSE) : hors de l'arbre de Windows Terminal, donc pas de droit de premier plan
# hérité quand le terminal est au premier plan (cas du 2026-12-11 : la démo a pris le focus, winit fait SW_SHOW).
# ShowWindow 7 = SW_SHOWMINNOACTIVE (le 1er ShowWindow de winit le reprend) ; CreateFlags 8 = DETACHED_PROCESS.
# EnvironmentVariables remplace tout l'environnement : on passe l'environnement complet + MCF_BENCH_OUT.
# Pas de journal stderr / stdout dans ce mode (les CSV de mcf_bench suffisent).
$st = ([wmiclass]'Win32_ProcessStartup').CreateInstance()
$st.ShowWindow = 7
$st.CreateFlags = 8
$st.EnvironmentVariables = @(Get-ChildItem Env: | Where-Object { $_.Name -notmatch '^=' } |
    ForEach-Object { "$($_.Name)=$($_.Value)" })
$ligne = "`"$Exe`" " + ($args_ -join ' ')
$cr = ([wmiclass]'Win32_Process').Create($ligne, $Dossier, $st)
if ($cr.ReturnValue -ne 0) { throw "Win32_Process.Create : code $($cr.ReturnValue)" }
$p = Get-Process -Id $cr.ProcessId
"PID $($p.Id) lancé (WMI) : $($args_ -join ' ')"
$h = [IntPtr]::Zero
for ($i = 0; $i -lt 100 -and $h -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 200; $h = [W]::Trouver([uint32]$p.Id) }
if ($h -eq [IntPtr]::Zero) { Stop-Process -Id $p.Id -Force; throw 'fenêtre introuvable' }
$wp = New-Object W+WP; $wp.len = [Runtime.InteropServices.Marshal]::SizeOf($wp)
[W]::GetWindowPlacement($h, [ref]$wp) | Out-Null
$larg = $wp.norm.R - $wp.norm.L; $haut = $wp.norm.B - $wp.norm.T
$wp.norm.L = -4000; $wp.norm.T = 0; $wp.norm.R = -4000 + $larg; $wp.norm.B = $haut
$wp.show = 4   # SW_SHOWNOACTIVATE
$wp.flags = 0
[W]::SetWindowPlacement($h, [ref]$wp) | Out-Null
# winit replace la fenêtre à sa création : forcer la position hors écran plusieurs fois (taille, ordre, focus inchangés).
for ($k = 0; $k -lt 10; $k++) {
    Start-Sleep -Milliseconds 300
    [W]::SetWindowPos($h, [IntPtr]::Zero, -4000, 0, 0, 0, 0x15) | Out-Null   # NOSIZE | NOZORDER | NOACTIVATE
}
$c = New-Object W+RECT; [W]::GetClientRect($h, [ref]$c) | Out-Null
$r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null
"fenêtre $h : réduite=$([W]::IsIconic($h)) ; client $($c.R)x$($c.B) ; position $($r.L),$($r.T)"
# Premier plan : jamais la démo (sinon Aroun a perdu le clavier) → arrêt immédiat.
function Test-Focus([string]$quand) {
    if ([W]::GetForegroundWindow() -eq $h) {
        Stop-Process -Id $p.Id -Force
        throw "FOCUS PRIS par la démo ($quand) : PID $($p.Id) arrêté, mesure refusée"
    }
}
Start-Sleep -Seconds 2
Test-Focus 'contrôle à 2 s'
"premier plan : pas la démo (contrôle à 2 s)"
# Pendant la mesure : noter tout build cargo / rustc (charge CPU qui fausse la mesure).
$debut = Get-Date; $builds = @()
while (-not $p.HasExited -and ((Get-Date) - $debut).TotalSeconds -lt 120) {
    $b = Get-Process cargo, rustc -ErrorAction SilentlyContinue
    if ($b) { $builds += ($b | ForEach-Object { "$($_.ProcessName) $($_.Id)" }) }
    Test-Focus 'pendant la mesure'
    Start-Sleep -Seconds 1
}
if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force; "ARRÊT FORCÉ (PID $($p.Id)) après 120 s" }
if ($builds) { "MESURE FAUSSÉE : build pendant la mesure : $(($builds | Sort-Object -Unique) -join ', ')" } else { 'aucun build pendant la mesure' }
"code de sortie : $($p.ExitCode)"
