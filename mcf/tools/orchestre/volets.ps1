# Trouver le volet Windows Terminal d'une session Claude Code et y taper du texte (accord d'Aroun, 2026-12-05 :
# prendre le focus une demi-seconde plutôt qu'ouvrir un nouveau terminal). Chargé par relais.ps1 (dot-source).
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
if (-not ('McfClavier' -as [type])) {
    Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic;
public static class McfClavier {
    [StructLayout(LayoutKind.Sequential)] struct MOUSEINPUT { public int dx, dy; public uint data, flags, time; public IntPtr extra; }
    [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort vk, scan; public uint flags, time; public IntPtr extra; }
    [StructLayout(LayoutKind.Explicit)] struct UNION { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }
    [StructLayout(LayoutKind.Sequential)] struct INPUT { public uint type; public UNION u; }
    [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] i, int taille);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    delegate bool EnumProc(IntPtr h, IntPtr p);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr p);
    static INPUT Touche(ushort vk, ushort scan, uint flags) { var i = new INPUT(); i.type = 1; i.u.ki.vk = vk; i.u.ki.scan = scan; i.u.ki.flags = flags; return i; }
    public static void Texte(string s) {
        var l = new List<INPUT>();
        foreach (char c in s) { l.Add(Touche(0, c, 4)); l.Add(Touche(0, c, 4 | 2)); }
        SendInput((uint)l.Count, l.ToArray(), Marshal.SizeOf(typeof(INPUT)));
    }
    public static void Entree() { var t = new[] { Touche(0x0D, 0, 0), Touche(0x0D, 0, 2) }; SendInput(2, t, Marshal.SizeOf(typeof(INPUT))); }
    public static void Activer(IntPtr h) {
        if (IsIconic(h)) ShowWindow(h, 9);
        keybd_event(0x12, 0, 0, UIntPtr.Zero); keybd_event(0x12, 0, 2, UIntPtr.Zero);  // Alt : autorise le premier plan
        SetForegroundWindow(h);
    }
    public static string Titre(IntPtr h) { var s = new StringBuilder(512); GetWindowText(h, s, 512); return s.ToString(); }
    public static List<IntPtr> Terminaux() {
        var l = new List<IntPtr>();
        EnumWindows((h, p) => { var c = new StringBuilder(256); GetClassName(h, c, 256); if (c.ToString() == "CASCADIA_HOSTING_WINDOW_CLASS") l.Add(h); return true; }, IntPtr.Zero);
        return l;
    }
}
"@
}

function Test-TitreSession([string]$titre, [string]$nom) {
    # Titre de Claude Code : « <indicateur> <nom> », l'indicateur étant UN caractère non alphanumérique (◐, ✳, ?…).
    # Comparaison EXACTE du nom : « ancien tool character » ne correspond pas à « tool character ».
    $t = $titre.Trim()
    if ($t -ceq $nom) { return $true }
    if ($t.Length -ne $nom.Length + 2 -or -not $t.EndsWith(" $nom", [StringComparison]::Ordinal)) { return $false }
    return -not [char]::IsLetterOrDigit($t[0])
}

function Get-Volets([IntPtr]$fenetre) {
    $w = [Windows.Automation.AutomationElement]::FromHandle($fenetre)
    $cond = New-Object Windows.Automation.PropertyCondition([Windows.Automation.AutomationElement]::ClassNameProperty, 'TermControl')
    return @($w.FindAll([Windows.Automation.TreeScope]::Descendants, $cond))
}

# Renvoie TOUS les volets dont le titre est la session $nom (liste de @{ Fenetre; Volet; Actif }). Pour une fenêtre
# à plusieurs volets, le titre ne montre que le volet actif : chaque volet reçoit le focus un instant, puis le focus
# revient au volet actif d'origine. L'appelant ne tape que s'il y a exactement un volet (deux volets du même nom =
# ambiguïté : ne rien taper).
function Find-VoletsSession([string]$nom) {
    $trouves = @()
    foreach ($f in [McfClavier]::Terminaux()) {
        $volets = Get-Volets $f
        if ($volets.Count -le 1) {
            if ($volets.Count -eq 1 -and (Test-TitreSession ([McfClavier]::Titre($f)) $nom)) { $trouves += @{ Fenetre = $f; Volet = $volets[0] } }
            continue
        }
        $actif = $volets | Where-Object { $_.Current.HasKeyboardFocus } | Select-Object -First 1
        foreach ($v in $volets) {
            try { $v.SetFocus() } catch { continue }
            Start-Sleep -Milliseconds 200
            if (Test-TitreSession ([McfClavier]::Titre($f)) $nom) { $trouves += @{ Fenetre = $f; Volet = $v; Actif = $actif } }
        }
        if ($actif) { try { $actif.SetFocus() } catch { } }
    }
    return ,$trouves
}

# Volet revenu à l'invite PowerShell dans le dossier $dossier (claude n'y tourne plus).
function Find-VoletInvite([string]$dossier) {
    foreach ($f in [McfClavier]::Terminaux()) {
        foreach ($v in (Get-Volets $f)) {
            try {
                $texte = $v.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern).DocumentRange.GetText(-1)
            } catch { continue }
            $dernieres = @($texte -split "`n" | Where-Object { $_.Trim() } | Select-Object -Last 3)
            if ($dernieres | Where-Object { $_ -like "PS $dossier>*" }) { return @{ Fenetre = $f; Volet = $v } }
        }
    }
    return $null
}

# Tape les lignes dans le volet (Entrée après chacune, pause entre les lignes), puis rend le premier plan.
# -Effacer : une Entrée seule avant la première ligne (invite PowerShell : envoie les restes, ex. signaux de focus
# « [I[O », sur une ligne jetée). Seuls le texte et Entrée passent intacts quand un claude arrêté de force a laissé
# ses modes de terminal (rapport de focus, encodage des touches) : jamais Échap ni Ctrl+C.
# Temps écoulé depuis la dernière frappe ou le dernier mouvement de souris d'Aroun (GetLastInputInfo, en ms).
if (-not ('McfInactivite' -as [type])) {
    Add-Type @"
using System; using System.Runtime.InteropServices;
public static class McfInactivite {
    [StructLayout(LayoutKind.Sequential)] struct LASTINPUTINFO { public uint cbSize; public uint dwTime; }
    [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LASTINPUTINFO l);
    public static uint Ms() { var l = new LASTINPUTINFO(); l.cbSize = (uint)Marshal.SizeOf(l); GetLastInputInfo(ref l); return (uint)Environment.TickCount - l.dwTime; }
}
"@
}

# Attend qu'Aroun ne tape plus (le 2026-12-05, une frappe pendant que le relais tapait a donné « -/clear » : /clear
# perdu, contexte non vidé). 120 s au plus, puis on tape quand même.
function Wait-UtilisateurInactif([int]$ms = 2000) {
    $limite = (Get-Date).AddSeconds(120)
    while ([McfInactivite]::Ms() -lt $ms -and (Get-Date) -lt $limite) { Start-Sleep -Milliseconds 250 }
}

function Send-DansVolet($cible, [string[]]$lignes, [int]$pauseMs = 2500, [switch]$Effacer) {
    Wait-UtilisateurInactif 2000
    $avant = [McfClavier]::GetForegroundWindow()
    [McfClavier]::Activer($cible.Fenetre)
    Start-Sleep -Milliseconds 150
    try { $cible.Volet.SetFocus() } catch { }
    Start-Sleep -Milliseconds 150
    if ($Effacer) { [McfClavier]::Entree(); Start-Sleep -Milliseconds 400 }
    for ($i = 0; $i -lt $lignes.Count; $i++) {
        if ($i -gt 0) {
            Start-Sleep -Milliseconds $pauseMs
            Wait-UtilisateurInactif 1500
            # Reprendre le focus seulement s'il a été perdu (chaque changement de focus envoie des signaux au terminal).
            if ([McfClavier]::GetForegroundWindow() -ne $cible.Fenetre) {
                [McfClavier]::Activer($cible.Fenetre)
                try { $cible.Volet.SetFocus() } catch { }
                Start-Sleep -Milliseconds 100
            }
        }
        [McfClavier]::Texte($lignes[$i])
        Start-Sleep -Milliseconds 120
        [McfClavier]::Entree()
    }
    Start-Sleep -Milliseconds 150
    if ($cible.Actif) { try { $cible.Actif.SetFocus() } catch { } }
    if ($avant -ne [IntPtr]::Zero) { [McfClavier]::Activer($avant) }
}
