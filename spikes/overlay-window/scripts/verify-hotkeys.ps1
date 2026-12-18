# Spike 3 check in the GPUI context (Windows PowerShell 5.1).
#  1. Starts spike-overlay-window --hotkeys, injects Ctrl+Alt+Shift+F9 (2x) and +F10 (1x)
#     with hotkeys-demo (SendInput) while another window has the focus, and checks that
#     the GPUI entity changed accordingly (log lines "[spike] hotkey event … state …").
#  2. Recorder: clicks into the main window (moves the real mouse once, restored),
#     injects a few unregistered combos and prints what KeyCombo::from_gpui_keystroke made of them.
# Build first: cargo build -p spike-overlay-window -p hotkeys-demo
param(
    [string]$Bin = "$PSScriptRoot\..\..\..\target\debug",
    [string]$Log = "$env:TEMP\dbd-overlay-spike\hotkeys.log"
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force (Split-Path $Log) | Out-Null
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class H {
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
}
"@
[H]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
function FgPid { $p = 0; [H]::GetWindowThreadProcessId([H]::GetForegroundWindow(), [ref]$p) | Out-Null; $p }
function Send($combo) { & "$Bin\hotkeys-demo.exe" send $combo | Out-Null; Start-Sleep -Milliseconds 250 }

$proc = Start-Process -FilePath "$Bin\spike-overlay-window.exe" -ArgumentList '--hotkeys', '--quit-after', '30' `
    -RedirectStandardOutput $Log -PassThru -WindowStyle Normal
try {
    $deadline = (Get-Date).AddSeconds(20)
    while (-not (Select-String -Path $Log -Pattern 'main window: hwnd' -Quiet -ErrorAction SilentlyContinue)) {
        if ((Get-Date) -gt $deadline) { throw "spike did not start" }
        Start-Sleep -Milliseconds 200
    }
    Start-Sleep -Milliseconds 800
    $fg = FgPid
    "foreground pid before hotkeys: $fg (spike pid $($proc.Id)) -> other window focused: $($fg -ne $proc.Id)"

    Send 'Ctrl+Alt+Shift+F9'; Send 'Ctrl+Alt+Shift+F9'; Send 'Ctrl+Alt+Shift+F10'
    Start-Sleep -Milliseconds 400
    $ev = @(Select-String -Path $Log -Pattern '\[spike\] hotkey event')
    $ev | ForEach-Object { $_.Line }
    $ok = $ev.Count -eq 3 -and $ev[0].Line -match 'current=6 pb=6 total=13' -and $ev[1].Line -match 'current=7 pb=7 total=14' -and $ev[2].Line -match 'current=0 pb=7 total=15'
    "HOTKEY->GPUI: $(if ($ok) { 'PASS' } else { 'FAIL' })"

    # recorder: focus the main window by clicking into an empty area of it
    $m = (Select-String -Path $Log -Pattern 'main window: hwnd=\S+ rect=\((-?\d+),(-?\d+),(-?\d+),(-?\d+)\)').Matches[0]
    $l = [int]$m.Groups[1].Value; $t = [int]$m.Groups[2].Value; $r = [int]$m.Groups[3].Value; $b = [int]$m.Groups[4].Value
    $old = New-Object H+POINT; [H]::GetCursorPos([ref]$old) | Out-Null
    [H]::SetCursorPos($r - 60, $b - 40) | Out-Null; Start-Sleep -Milliseconds 100
    [H]::mouse_event(0x2, 0, 0, 0, [UIntPtr]::Zero); [H]::mouse_event(0x4, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 300
    [H]::SetCursorPos($old.X, $old.Y) | Out-Null
    "foreground is spike after click: $((FgPid) -eq $proc.Id)"
    foreach ($c in 'Ctrl+Shift+K', 'Ctrl+Shift+1', 'Ctrl+Alt+F7', 'Ctrl+Num5', 'Ctrl+NumAdd', 'Ctrl+Minus', 'Ctrl+PageUp') {
        Send $c
        $last = @(Select-String -Path $Log -Pattern '\[spike\] recorder')
        "sent $c -> $(if ($last.Count) { $last[-1].Line } else { '(nothing)' })"
    }
}
finally {
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
