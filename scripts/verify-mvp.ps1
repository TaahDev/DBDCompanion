# Automated MVP check for dbdcompanion (Windows PowerShell 5.1).
#
# WARNING: this script BRIEFLY MOVES THE REAL MOUSE CURSOR and clicks/drags with SendInput
# (a few seconds, the old cursor position is restored afterwards) and injects global
# keyboard shortcuts (Ctrl+Alt+Shift+F5..F11) with SendInput. Do not touch mouse/keyboard
# while it runs. It also shows a magenta/yellow "backdrop" window (topmost) for a few seconds.
#
# It never touches real user data: the app is started with DBD_OVERLAYS_DATA_DIR pointing to a
# fresh directory below -OutDir (default %TEMP%\dbdcompanion-verify), with its own config.toml
# (hotkeys Ctrl+Alt+Shift+F5..F12 so that nothing collides with other programs, port -Port).
# The real registry is not touched. Only processes started by this script are stopped.
#
# Checks (PASS/FAIL per line, exit code = number of FAILs):
#   start        app starts, /api/state answers, overlay + main window exist
#   http/hotkey  POST /api/action/escape and a SendInput hotkey change /api/state
#   ws           the WebSocket of the OBS overlay page receives the new state after a hotkey
#   screen       the on-screen overlay is drawn (cyan accent pixels) and changes with the state
#   locked       locked = click-through (WindowFromPoint skips the overlay, a real click reaches
#                the backdrop, overlay does not take focus)
#   unlocked     unlocked via hotkey = clickable, drag moves the window, no focus steal
#   persist      quit (WM_CLOSE) -> restart: stats, overlay position and lock state survive
#   single       a second start exits immediately and does not create a second overlay
#   shutdown     clean exit code 0, port released
#   tray         with close_to_tray: the close button hides the window, hotkeys keep working,
#                a second start shows the window again; --minimized starts hidden
# Screenshots (overlay region) land in -OutDir.
#
# Build first:  cargo build -p dbdcompanion -p hotkeys-demo   (or --release)
param(
    [string]$Exe = '',
    [string]$HotkeysDemo = '',
    [string]$OutDir = "$env:TEMP\dbdcompanion-verify",
    [int]$Port = 47991
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Exe) {
    $Exe = Join-Path $root 'target\release\dbdcompanion.exe'
    if (-not (Test-Path $Exe)) { $Exe = Join-Path $root 'target\debug\dbdcompanion.exe' }
}
if (-not $HotkeysDemo) {
    $HotkeysDemo = Join-Path $root 'target\debug\hotkeys-demo.exe'
    if (-not (Test-Path $HotkeysDemo)) { $HotkeysDemo = Join-Path $root 'target\release\hotkeys-demo.exe' }
}
foreach ($f in $Exe, $HotkeysDemo) { if (-not (Test-Path $f)) { throw "missing: $f (build first, see script header)" } }

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class V {
  public delegate bool EnumCb(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct MOUSEINPUT { public int dx, dy; public uint data, flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Sequential)] public struct INPUT { public uint type; public MOUSEINPUT mi; }
  [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumCb cb, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll", SetLastError=true)] public static extern uint SendInput(uint n, INPUT[] inputs, int size);
  public static IntPtr FindByTitle(uint pid, string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid) { var s = new StringBuilder(256); GetWindowText(h, s, 256); if (s.ToString() == title) { found = h; return false; } }
      return true; }, IntPtr.Zero);
    return found;
  }
  public static IntPtr Hit(int x, int y) { POINT p; p.X = x; p.Y = y; return GetAncestor(WindowFromPoint(p), 2); }
  public static void Mouse(uint flags) {
    INPUT[] i = new INPUT[1]; i[0].type = 0; i[0].mi.flags = flags;
    if (SendInput(1, i, Marshal.SizeOf(typeof(INPUT))) != 1) throw new Exception("SendInput failed");
  }
}
"@
[V]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null   # physical pixels everywhere

$fails = 0
function Check([string]$name, [bool]$ok, [string]$detail = '') {
    if (-not $ok) { $script:fails++ }
    '{0,-5} {1,-34} {2}' -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $name, $detail
}
function Pump([int]$ms) { $end = (Get-Date).AddMilliseconds($ms); while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 15 } }
function Rect($h) { $r = New-Object V+RECT; [V]::GetWindowRect($h, [ref]$r) | Out-Null; $r }
function RectStr($r) { "$($r.L),$($r.T) $($r.R - $r.L)x$($r.B - $r.T)" }
function Capture($r, $name) {
    $w = $r.R - $r.L; $h = $r.B - $r.T
    $bmp = New-Object System.Drawing.Bitmap $w, $h
    $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size); $g.Dispose()
    $bmp.Save((Join-Path $OutDir "$name.png")); $bmp
}
function CyanCount($bmp) {
    $n = 0
    for ($y = 0; $y -lt $bmp.Height; $y += 2) { for ($x = 0; $x -lt $bmp.Width; $x += 2) {
        $c = $bmp.GetPixel($x, $y); if ($c.R -lt 60 -and $c.G -gt 200 -and $c.B -gt 200) { $n++ } } }
    $n
}
function DiffCount($a, $b) {
    $n = 0
    for ($y = 0; $y -lt $a.Height; $y += 2) { for ($x = 0; $x -lt $a.Width; $x += 2) {
        $p = $a.GetPixel($x, $y); $q = $b.GetPixel($x, $y)
        if ([Math]::Abs($p.R - $q.R) + [Math]::Abs($p.G - $q.G) + [Math]::Abs($p.B - $q.B) -gt 60) { $n++ } } }
    $n
}
function State { Invoke-RestMethod -Uri "http://127.0.0.1:$Port/api/state" -TimeoutSec 3 }
function PostAction($a) { Invoke-RestMethod -Method Post -Uri "http://127.0.0.1:$Port/api/action/$a" -ContentType 'application/json' -Body '{}' -TimeoutSec 3 | Out-Null }
function Hotkey($combo) { & $HotkeysDemo send $combo | Out-Null; Pump 450 }
function Who($h) { if ($h -eq $script:ov) { 'OVERLAY' } elseif ($h -eq $script:form.Handle) { 'BACKDROP' } else { '0x{0:X}' -f $h.ToInt64() } }
function PortOpen { try { $c = New-Object System.Net.Sockets.TcpClient; $c.Connect('127.0.0.1', $Port); $c.Close(); $true } catch { $false } }

# ---- fresh data dir with test config -----------------------------------------------------
$data = Join-Path $OutDir 'data'
if (Test-Path $data) { Remove-Item -Recurse -Force $data }
New-Item -ItemType Directory -Force $data | Out-Null
@"
[hotkeys]
escape = "Ctrl+Alt+Shift+F5"
death = "Ctrl+Alt+Shift+F6"
undo = "Ctrl+Alt+Shift+F7"
streak_plus = "Ctrl+Alt+Shift+F8"
streak_minus = "Ctrl+Alt+Shift+F9"
reset_session = "Ctrl+Alt+Shift+F10"
toggle_overlay_lock = "Ctrl+Alt+Shift+F11"
toggle_overlay_visible = "Ctrl+Alt+Shift+F12"

[server]
port = $Port
"@ | Set-Content -Path (Join-Path $data 'config.toml') -Encoding UTF8
# tests 1-6 quit with WM_CLOSE -> the close button must really close; the tray section switches it back on
"close_to_tray=false" | Set-Content -Path (Join-Path $data 'app-prefs.txt') -Encoding ASCII
$env:DBD_OVERLAYS_DATA_DIR = $data

$procs = @()
function Start-App {
    $p = Start-Process -FilePath $Exe -ArgumentList '--log' -PassThru
    $script:procs += $p
    for ($i = 0; $i -lt 150; $i++) {
        Start-Sleep -Milliseconds 100
        try { State | Out-Null; break } catch { }
    }
    $p
}
function Quit-App($p) {
    $m = [V]::FindByTitle([uint32]$p.Id, 'DBDCompanion')
    if ($m -ne [IntPtr]::Zero) { [V]::PostMessageW($m, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }   # WM_CLOSE
    $p.WaitForExit(8000) | Out-Null
}

# ---- backdrop window that counts clicks --------------------------------------------------
$form = New-Object System.Windows.Forms.Form
$form.Text = 'MVP Backdrop'; $form.FormBorderStyle = 'None'; $form.StartPosition = 'Manual'
$form.TopMost = $true; $form.ShowInTaskbar = $false; $form.BackColor = [System.Drawing.Color]::FromArgb(255, 40, 0, 60)
$script:clicks = 0
$form.Add_MouseDown({ $script:clicks++ })
function SafeClick($x, $y) {
    $h = [V]::Hit($x, $y)
    if ($h -ne $script:ov -and $h -ne $script:form.Handle) { Write-Warning ('skipped click at {0},{1}: foreign window 0x{2:X}' -f $x, $y, $h.ToInt64()); return $false }
    [V]::SetCursorPos($x, $y) | Out-Null; Pump 80; [V]::Mouse(0x2); Pump 60; [V]::Mouse(0x4); Pump 250; $true
}

$cur = New-Object V+POINT; [V]::GetCursorPos([ref]$cur) | Out-Null
try {
    # ==== 1. start ===================================================================
    $p1 = Start-App
    $st = $null; try { $st = State } catch { }
    Check 'start: /api/state' ($null -ne $st -and $st.current -eq 0) "pid $($p1.Id)"
    $ov = [V]::FindByTitle([uint32]$p1.Id, 'DBDCompanion - Overlay')
    $mainWin = [V]::FindByTitle([uint32]$p1.Id, 'DBDCompanion')
    Check 'start: windows' ($ov -ne [IntPtr]::Zero -and $mainWin -ne [IntPtr]::Zero) "overlay=$([V]::IsWindow($ov)) main=$([V]::IsWindow($mainWin))"
    if ($ov -eq [IntPtr]::Zero) { throw 'overlay window missing, cannot continue' }
    Pump 1200
    $r = Rect $ov
    $form.Bounds = New-Object System.Drawing.Rectangle ($r.L - 40), ($r.T - 40), ($r.R - $r.L + 80), ($r.B - $r.T + 80)
    $form.Show(); Pump 400
    # the backdrop is topmost too and now above the overlay: unlock + lock re-asserts the overlay on top
    Hotkey 'Ctrl+Alt+Shift+F11'; Hotkey 'Ctrl+Alt+Shift+F11'
    $s = State
    $cx = [int](($r.L + $r.R) / 2); $cy = [int](($r.T + $r.B) / 2)

    # ==== 2. http + hotkey + ws + screen =============================================
    $b0 = Capture $r 'screen-0-initial'
    Check 'screen: overlay drawn' ((CyanCount $b0) -gt 40) "cyan samples $(CyanCount $b0)"
    PostAction 'escape'; PostAction 'escape'; Pump 600
    $s = State; Check 'http: escape x2' ($s.current -eq 2 -and $s.total -eq 2) "current=$($s.current) total=$($s.total)"
    Hotkey 'Ctrl+Alt+Shift+F5'
    $s = State; Check 'hotkey: escape' ($s.current -eq 3 -and $s.pb -eq 3) "current=$($s.current) pb=$($s.pb)"
    $b1 = Capture $r 'screen-1-after-3-escapes'
    Check 'screen: changes with state' ((DiffCount $b0 $b1) -gt 60) "differing samples $(DiffCount $b0 $b1)"

    # websocket as in the OBS browser source
    $ws = New-Object System.Net.WebSockets.ClientWebSocket
    $ws.ConnectAsync([Uri]"ws://127.0.0.1:$Port/ws", [Threading.CancellationToken]::None).Wait(3000) | Out-Null
    $buf = New-Object byte[] 4096
    $rd = { $seg = New-Object 'System.ArraySegment[byte]' (, $buf); $t = $ws.ReceiveAsync($seg, [Threading.CancellationToken]::None); if ($t.Wait(3000)) { [Text.Encoding]::UTF8.GetString($buf, 0, $t.Result.Count) } else { '' } }
    $first = & $rd
    Hotkey 'Ctrl+Alt+Shift+F6'
    $second = & $rd
    Check 'ws: initial + push after hotkey' ($first -match '"current":3' -and $second -match '"current":0') "initial ok=$($first -match '"current":3') pushed ok=$($second -match '"current":0')"
    $ws.Dispose()
    Hotkey 'Ctrl+Alt+Shift+F5'; Hotkey 'Ctrl+Alt+Shift+F5'; Hotkey 'Ctrl+Alt+Shift+F7'   # +2 escapes, then undo one
    $s = State; Check 'hotkey: undo' ($s.current -eq 1 -and $s.total -eq 5) "current=$($s.current) total=$($s.total) pb=$($s.pb)"
    Hotkey 'Ctrl+Alt+Shift+F5'
    $expect = State

    # ==== 3. locked = click-through ===================================================
    Check 'locked: hit test skips overlay' ((Who ([V]::Hit($cx, $cy))) -eq 'BACKDROP') (Who ([V]::Hit($cx, $cy)))
    $c0 = $script:clicks; $done = SafeClick $cx $cy
    Check 'locked: click reaches backdrop' ($done -and $script:clicks -gt $c0) "clicks $c0 -> $($script:clicks)"
    Check 'locked: no focus steal' ([V]::GetForegroundWindow() -ne $ov)

    # ==== 4. unlocked = movable =======================================================
    Hotkey 'Ctrl+Alt+Shift+F11'; Pump 500
    $null = Capture $r 'screen-2-unlocked'
    Check 'unlocked: hit test on overlay' ((Who ([V]::Hit($cx, $cy))) -eq 'OVERLAY') (Who ([V]::Hit($cx, $cy)))
    $fgBefore = [V]::GetForegroundWindow()
    if ([V]::Hit($cx, $cy) -eq $ov) {
        [V]::SetCursorPos($cx - 3, $cy - 3) | Out-Null; Pump 60; [V]::SetCursorPos($cx, $cy) | Out-Null; Pump 100
        [V]::Mouse(0x2); Pump 150
        for ($k = 1; $k -le 12; $k++) { [V]::SetCursorPos($cx + 10 * $k, $cy + 5 * $k) | Out-Null; Pump 40 }
        Pump 150; [V]::Mouse(0x4); Pump 700
    }
    $r2 = Rect $ov
    $dx = $r2.L - $r.L; $dy = $r2.T - $r.T
    Check 'unlocked: drag moves window' ($dx -ge 100 -and $dx -le 140 -and $dy -ge 50 -and $dy -le 70) "delta $dx,$dy"
    Check 'unlocked: drag no focus steal' ([V]::GetForegroundWindow() -ne $ov -or $fgBefore -eq $ov) 'foreground is not the overlay'
    $null = Capture $r2 'screen-3-moved'
    Pump 1200   # position debounce (400 ms) + flush (500 ms)
    Check 'persist: position written' ((Get-Content (Join-Path $data 'config.toml') -Raw) -match 'position') (Join-Path $data 'config.toml')
    Hotkey 'Ctrl+Alt+Shift+F11'; Pump 400   # lock again
    Check 'relocked: click-through again' ((Who ([V]::Hit([int](($r2.L + $r2.R) / 2), [int](($r2.T + $r2.B) / 2)))) -eq 'BACKDROP')

    # ==== 5. single instance ==========================================================
    $p2 = Start-Process -FilePath $Exe -ArgumentList '--log' -PassThru; $procs += $p2
    $p2.WaitForExit(6000) | Out-Null
    Check 'single: second start exits' ($p2.HasExited -and $p2.ExitCode -eq 0) "exited=$($p2.HasExited)"
    Check 'single: still one overlay window' ([V]::IsWindow($ov) -and ([V]::FindByTitle([uint32]$p2.Id, 'DBDCompanion - Overlay') -eq [IntPtr]::Zero))

    # ==== 6. quit -> restart: persistence ============================================
    Quit-App $p1
    Check 'shutdown: exit code 0' ($p1.HasExited -and $p1.ExitCode -eq 0) "exited=$($p1.HasExited) code=$($p1.ExitCode)"
    Check 'shutdown: port released' (-not (PortOpen))
    Check 'persist: stats.json written' (Test-Path (Join-Path $data 'stats.json')) ''
    $p3 = Start-App
    $s = State
    Check 'persist: stats restored' ($s.current -eq $expect.current -and $s.total -eq $expect.total -and $s.pb -eq $expect.pb) "current=$($s.current) total=$($s.total) pb=$($s.pb), expected $($expect.current)/$($expect.total)/$($expect.pb)"
    $ov3 = [V]::FindByTitle([uint32]$p3.Id, 'DBDCompanion - Overlay'); Pump 1200
    $r3 = Rect $ov3
    Check 'persist: overlay position restored' ([Math]::Abs($r3.L - $r2.L) -le 2 -and [Math]::Abs($r3.T - $r2.T) -le 2) "saved $(RectStr $r2), restored $(RectStr $r3)"
    $ov = $ov3
    Check 'persist: still locked' ((Who ([V]::Hit([int](($r3.L + $r3.R) / 2), [int](($r3.T + $r3.B) / 2)))) -ne 'OVERLAY')
    $null = Capture $r3 'screen-4-after-restart'
    Quit-App $p3
    Check 'shutdown #2: exit code 0' ($p3.HasExited -and $p3.ExitCode -eq 0) "code=$($p3.ExitCode)"

    # ==== 7. tray: close button hides, app keeps running ==============================
    "close_to_tray=true" | Set-Content -Path (Join-Path $data 'app-prefs.txt') -Encoding ASCII
    $p4 = Start-App
    $main4 = [V]::FindByTitle([uint32]$p4.Id, 'DBDCompanion')
    Check 'tray: log says icon created' ((Get-Content (Join-Path $data 'dbdcompanion.log') -Raw) -match 'tray icon created')
    [V]::PostMessageW($main4, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Pump 1000
    Check 'tray: close hides window, process lives' (-not $p4.HasExited -and -not [V]::IsWindowVisible($main4)) "exited=$($p4.HasExited) visible=$([V]::IsWindowVisible($main4))"
    $before = (State).total
    Hotkey 'Ctrl+Alt+Shift+F5'
    Check 'tray: hotkeys still work while hidden' ((State).total -eq ($before + 1))
    $p5 = Start-Process -FilePath $Exe -ArgumentList '--log' -PassThru; $procs += $p5
    $p5.WaitForExit(6000) | Out-Null; Pump 500
    Check 'tray: second start shows the window' ([V]::IsWindowVisible($main4))
    Stop-Process -Id $p4.Id -Force; $p4.WaitForExit(3000) | Out-Null

    # ==== 8. --minimized starts hidden ================================================
    $p6 = Start-Process -FilePath $Exe -ArgumentList '--log', '--minimized' -PassThru; $procs += $p6
    for ($i = 0; $i -lt 100; $i++) { Start-Sleep -Milliseconds 100; try { State | Out-Null; break } catch { } }
    Pump 800
    $main6 = [V]::FindByTitle([uint32]$p6.Id, 'DBDCompanion')
    Check 'minimized: main window hidden' ($main6 -ne [IntPtr]::Zero -and -not [V]::IsWindowVisible($main6)) ""
    Check 'minimized: overlay visible' ([V]::IsWindowVisible([V]::FindByTitle([uint32]$p6.Id, 'DBDCompanion - Overlay'))) ""
    Stop-Process -Id $p6.Id -Force
}
finally {
    [V]::SetCursorPos($cur.X, $cur.Y) | Out-Null
    foreach ($p in $procs) { if ($p -and -not $p.HasExited) { Stop-Process -Id $p.Id -Force } }
    $form.Close(); $form.Dispose()
}
''
"screenshots + data dir: $OutDir"
if ($fails -eq 0) { 'ALL CHECKS PASSED' } else { "$fails CHECK(S) FAILED" }
exit $fails
