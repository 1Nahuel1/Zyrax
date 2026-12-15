# Switch the running Zyrax window to Settings so the Windows-only
# "NOT AVAILABLE" layer card can be captured by CI.
$ErrorActionPreference = "Stop"

Add-Type @"
using System;
using System.Runtime.InteropServices;
public class ZyraxWin32 {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
}
"@

$process = Get-Process zyrax | Select-Object -First 1
if (-not $process) { throw "Zyrax is not running" }
$handle = $process.MainWindowHandle
[ZyraxWin32]::SetForegroundWindow($handle) | Out-Null

$rect = New-Object ZyraxWin32+RECT
[ZyraxWin32]::GetWindowRect($handle, [ref]$rect) | Out-Null
$width = $rect.Right - $rect.Left
$height = $rect.Bottom - $rect.Top
if ($width -le 0 -or $height -le 0) { throw "Could not read the Zyrax window rect" }

# SETTINGS is the last item of the left nav (about 24% down a 700px window).
$x = $rect.Left + [int]($width * 0.06)
$y = $rect.Top + [int]($height * 0.24)
[ZyraxWin32]::SetCursorPos($x, $y) | Out-Null
[ZyraxWin32]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
[ZyraxWin32]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
Start-Sleep -Seconds 3
