param([Int64]$HandleValue, [string]$Destination)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') { throw 'Disposable GitHub Actions runner required.' }
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class StudioCapture {
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
}
'@
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$hwnd = [IntPtr]::new($HandleValue)
if (-not [StudioCapture]::IsWindowVisible($hwnd) -or [StudioCapture]::GetForegroundWindow() -ne $hwnd) {
    exit 2
}
$rect = New-Object StudioCapture+Rect
if (-not [StudioCapture]::GetWindowRect($hwnd, [ref]$rect)) { exit 3 }
$work = [Windows.Forms.Screen]::FromHandle($hwnd).WorkingArea
if ($rect.Left -lt $work.Left -or $rect.Top -lt $work.Top -or
    $rect.Right -gt $work.Right -or $rect.Bottom -gt $work.Bottom) { exit 4 }
$w = $rect.Right - $rect.Left
$h = $rect.Bottom - $rect.Top
if ($w -le 0 -or $h -le 0) { exit 5 }
$bitmap = [Drawing.Bitmap]::new($w, $h)
$graphics = [Drawing.Graphics]::FromImage($bitmap)
try {
    if ([StudioCapture]::GetForegroundWindow() -ne $hwnd) { exit 6 }
    $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, $bitmap.Size)
    # Check ownership again before saving; never retain an uncertain capture.
    if ([StudioCapture]::GetForegroundWindow() -ne $hwnd) { exit 7 }
    $bitmap.Save($Destination, [Drawing.Imaging.ImageFormat]::Png)
} finally {
    $graphics.Dispose()
    $bitmap.Dispose()
}
