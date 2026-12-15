param([Parameter(Mandatory = $true)][string]$Out)

# Screenshot the `tauri dev` build's main window, skipping the user's own installed
# instance and the hidden "-siw" single-instance message windows.
#
# DPI awareness matters: without it GetWindowRect returns virtualized (96-dpi)
# coordinates, and on a 150%-scaled display the capture silently covers only the
# top-left two thirds of the window — which is how the 320px right rail appeared
# to be missing.
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Win32 {
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint nFlags);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
}
"@
[void][Win32]::SetProcessDPIAware()

$proc = Get-Process cc-switch -ErrorAction SilentlyContinue |
  Where-Object { $_.MainWindowHandle -ne 0 -and $_.MainWindowTitle -notlike "*-siw" } |
  Sort-Object StartTime -Descending | Select-Object -First 1
if (-not $proc) { Write-Error "no visible app window"; exit 3 }

$hwnd = $proc.MainWindowHandle
$rect = New-Object Win32+RECT
[void][Win32]::GetWindowRect($hwnd, [ref]$rect)
$w = $rect.Right - $rect.Left
$h = $rect.Bottom - $rect.Top
if ($w -lt 50 -or $h -lt 50) { Write-Error "window too small ($w x $h)"; exit 4 }

$bmp = New-Object System.Drawing.Bitmap($w, $h)
$gfx = [System.Drawing.Graphics]::FromImage($bmp)
$hdc = $gfx.GetHdc()
[void][Win32]::PrintWindow($hwnd, $hdc, 3)   # PW_CLIENTONLY|PW_RENDERFULLCONTENT
$gfx.ReleaseHdc($hdc)
$gfx.Dispose()
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Output "saved $Out ($w x $h, PID $($proc.Id))"
