# Automated check for Spike 1 (Windows PowerShell 5.1).
# Starts the spike, puts a striped "backdrop" window behind the overlay, then
#  - takes screenshots (locked / unlocked / locked again),
#  - checks WindowFromPoint + a real SendInput click (does it reach the backdrop?),
#  - drags the unlocked overlay and checks it moved and did not take focus.
# NOTE: moves the real mouse cursor for a few seconds (restored afterwards).
param(
    [string]$Exe = "$PSScriptRoot\..\..\..\target\debug\spike-overlay-window.exe",
    [string]$OutDir = "$env:TEMP\dbd-overlay-spike",
    [string[]]$SpikeArgs = @(),
    # optional "x,y" (physical px) on a second monitor, e.g. "2700,400"
    [string]$MoveTo = ''
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $OutDir | Out-Null

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class W {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct MOUSEINPUT { public int dx, dy; public uint data, flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Sequential)] public struct INPUT { public uint type; public MOUSEINPUT mi; }
  [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll", SetLastError=true)] public static extern uint SendInput(uint n, INPUT[] inputs, int size);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  public static IntPtr Hit(int x, int y) { POINT p; p.X = x; p.Y = y; return GetAncestor(WindowFromPoint(p), 2); }
  public static void Mouse(uint flags) {
    INPUT[] i = new INPUT[1]; i[0].type = 0; i[0].mi.flags = flags;
    if (SendInput(1, i, Marshal.SizeOf(typeof(INPUT))) != 1) throw new Exception("SendInput failed, err " + Marshal.GetLastWin32Error() + " size " + Marshal.SizeOf(typeof(INPUT)));
  }
}
"@
# Physical pixels everywhere (per-monitor aware v2).
[W]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null

$WM_APP = 0x8000
$results = [ordered]@{}
function Pump([int]$ms) { $end = (Get-Date).AddMilliseconds($ms); while ((Get-Date) -lt $end) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 15 } }
function Rect($h) { $r = New-Object W+RECT; [W]::GetWindowRect($h, [ref]$r) | Out-Null; $r }
function Shot($name, $r) {
    $m = 30; $w = $r.R - $r.L + 2*$m; $hh = $r.B - $r.T + 2*$m
    $bmp = New-Object System.Drawing.Bitmap $w, $hh
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($r.L - $m, $r.T - $m, 0, 0, $bmp.Size)
    $p = Join-Path $OutDir "$name.png"; $bmp.Save($p); $g.Dispose(); $bmp.Dispose(); $p
}
function Who($h) { if ($h -eq $ov) { 'OVERLAY' } elseif ($h -eq $form.Handle) { 'BACKDROP' } else { '0x{0:X}' -f $h.ToInt64() } }
function Click($x, $y) { [W]::SetCursorPos($x, $y) | Out-Null; Pump 80; [W]::Mouse(0x2); Pump 60; [W]::Mouse(0x4); Pump 250 }

# --- backdrop window that counts clicks --------------------------------------
$form = New-Object System.Windows.Forms.Form
$form.Text = 'Spike Backdrop'; $form.FormBorderStyle = 'None'; $form.StartPosition = 'Manual'
$form.TopMost = $true; $form.ShowInTaskbar = $false
$form.BackColor = [System.Drawing.Color]::Magenta
$form.Add_Paint({ param($s, $e)
    for ($x = -400; $x -lt 1200; $x += 40) { $e.Graphics.FillPolygon([System.Drawing.Brushes]::Yellow, [System.Drawing.Point[]]@(
        (New-Object System.Drawing.Point $x, 0), (New-Object System.Drawing.Point ($x + 20), 0),
        (New-Object System.Drawing.Point ($x + 420), 400), (New-Object System.Drawing.Point ($x + 400), 400))) } })
$script:clicks = 0
$form.Add_MouseDown({ $script:clicks++ })
# Only inject a click if it can land on our own windows (overlay or backdrop).
function SafeClick($x, $y) {
    $h = [W]::Hit($x, $y)
    if ($h -ne $ov -and $h -ne $form.Handle) { Write-Warning ('skip click at {0},{1}: foreign window 0x{2:X}' -f $x, $y, $h.ToInt64()); return $false }
    Click $x $y; return $true
}

$cur = New-Object W+POINT; [W]::GetCursorPos([ref]$cur) | Out-Null
$log = Join-Path $OutDir 'spike-stdout.log'
$proc = Start-Process -FilePath $Exe -ArgumentList (@('--quit-after', '90') + $SpikeArgs) -PassThru `
    -RedirectStandardOutput $log -RedirectStandardError (Join-Path $OutDir 'spike-stderr.log')
try {
    $ov = [IntPtr]::Zero
    for ($i = 0; $i -lt 100 -and $ov -eq [IntPtr]::Zero; $i++) {
        Start-Sleep -Milliseconds 100
        $line = Get-Content $log -ErrorAction SilentlyContinue | Where-Object { $_ -match 'initial (un)?locked: hwnd=0x([0-9A-F]+)' } | Select-Object -First 1
        if ($line -and $line -match 'hwnd=0x([0-9A-F]+)') { $ov = [IntPtr][Convert]::ToInt64($Matches[1], 16) }
    }
    if ($ov -eq [IntPtr]::Zero) { throw 'overlay window not found' }
    Start-Sleep -Milliseconds 1500
    $r = Rect $ov
    $results.overlay_hwnd = ('0x{0:X}' -f $ov.ToInt64()); $results.overlay_rect = "$($r.L),$($r.T),$($r.R),$($r.B)"; $results.dpi = [W]::GetDpiForWindow($ov)

    $form.Bounds = New-Object System.Drawing.Rectangle ($r.L - 60), ($r.T - 60), ($r.R - $r.L + 120), ($r.B - $r.T + 120)
    $form.Show(); Pump 400
    # backdrop is TOPMOST too -> re-lock the overlay, which re-asserts HWND_TOPMOST above it
    [W]::PostMessageW($ov, $WM_APP + 1, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Pump 500
    $cx = [int](($r.L + $r.R) / 2); $cy = [int](($r.T + $r.B) / 2)

    # ---- 1. locked -----------------------------------------------------------
    $results.locked_screenshot = Shot 'locked' $r
    $results.locked_hit_center = (Who ([W]::Hit($cx, $cy)))
    $c0 = $script:clicks; $results.locked_click_done = SafeClick $cx $cy
    $results.locked_click_reached_backdrop = ($script:clicks -gt $c0)
    $results.locked_overlay_foreground = ([W]::GetForegroundWindow() -eq $ov)

    # ---- 2. unlocked ---------------------------------------------------------
    [W]::PostMessageW($ov, $WM_APP + 2, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Pump 700
    $results.unlocked_screenshot = Shot 'unlocked' $r
    $results.unlocked_hit_center = (Who ([W]::Hit($cx, $cy)))
    $fgBefore = [W]::GetForegroundWindow()
    $c0 = $script:clicks; $results.unlocked_click_done = SafeClick $cx $cy
    $results.unlocked_click_reached_backdrop = ($script:clicks -gt $c0)
    $results.unlocked_click_overlay_foreground = ([W]::GetForegroundWindow() -eq $ov)
    $results.foreground_before_after = ('{0} -> {1}' -f (Who $fgBefore), (Who ([W]::GetForegroundWindow())))

    # drag by 120/60 px (only if the press lands on the overlay)
    if ([W]::Hit($cx, $cy) -eq $ov) {
        [W]::SetCursorPos($cx - 3, $cy - 3) | Out-Null; Pump 60; [W]::SetCursorPos($cx, $cy) | Out-Null; Pump 100
        [W]::Mouse(0x2); Pump 150
        for ($k = 1; $k -le 12; $k++) { [W]::SetCursorPos($cx + 10*$k, $cy + 5*$k) | Out-Null; Pump 40 }
        Pump 150; [W]::Mouse(0x4); Pump 400
    } else { Write-Warning 'drag skipped' }
    $r2 = Rect $ov
    $results.drag_delta = "$($r2.L - $r.L),$($r2.T - $r.T)"
    $results.drag_overlay_foreground = ([W]::GetForegroundWindow() -eq $ov)
    $results.unlocked_moved_screenshot = Shot 'unlocked-moved' $r2

    # ---- 3. locked again -----------------------------------------------------
    [W]::PostMessageW($ov, $WM_APP + 1, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Pump 700
    $cx2 = [int](($r2.L + $r2.R) / 2); $cy2 = [int](($r2.T + $r2.B) / 2)
    $results.relocked_screenshot = Shot 'relocked' $r2
    $results.relocked_hit_center = (Who ([W]::Hit($cx2, $cy2)))
    $c0 = $script:clicks; $results.relocked_click_done = SafeClick $cx2 $cy2
    $results.relocked_click_reached_backdrop = ($script:clicks -gt $c0)

    # ---- 4. optional: move to another monitor (mixed DPI) ---------------------
    if ($MoveTo) {
        $mx, $my = $MoveTo -split ',' | ForEach-Object { [int]$_ }
        $form.Bounds = New-Object System.Drawing.Rectangle ($mx - 80), ($my - 80), 700, 560; Pump 300
        [W]::SetWindowPos($ov, [IntPtr](-1), $mx, $my, 0, 0, 0x0001 -bor 0x0010) | Out-Null; Pump 1000
        $r3 = Rect $ov
        $results.moved_rect = "$($r3.L),$($r3.T),$($r3.R),$($r3.B)"; $results.moved_dpi = [W]::GetDpiForWindow($ov)
        $results.moved_screenshot = Shot 'other-monitor' $r3
        $results.moved_hit_center = (Who ([W]::Hit([int](($r3.L + $r3.R) / 2), [int](($r3.T + $r3.B) / 2))))
    }

    [W]::PostMessageW($ov, $WM_APP + 3, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
    $results.spike_exited_cleanly = $proc.WaitForExit(5000)
}
finally {
    [W]::SetCursorPos($cur.X, $cur.Y) | Out-Null
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
    $form.Close(); $form.Dispose()
}
$results.GetEnumerator() | ForEach-Object { '{0,-36} {1}' -f $_.Key, $_.Value }
'--- spike stdout ---'
Get-Content $log
