# Exercise only the installed test process window on a disposable hosted runner.
# Actual DPI is reported, not changed. Window dimensions are physical pixels;
# tests cover responsive resizing, not different physical-monitor scale factors.
function Invoke-StudioWindowLayoutSmoke([System.Diagnostics.Process]$Process, [string]$OutputDir) {
    if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') {
        throw 'Layout smoke requires a disposable hosted Windows runner.'
    }
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class StudioWindowSmoke {
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetWindowDpiAwarenessContext(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool AreDpiAwarenessContextsEqual(IntPtr lhs, IntPtr rhs);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr insertAfter, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
}
'@
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    $hwnd = $Process.MainWindowHandle
    if ($hwnd -eq [IntPtr]::Zero -or -not [StudioWindowSmoke]::IsWindowVisible($hwnd)) {
        throw 'Test window not visible'
    }
    $dpi = [StudioWindowSmoke]::GetDpiForWindow($hwnd)
    if ($dpi -eq 0) { throw 'Unable to read DPI from installed GPUI window' }
    Write-Host "WINDOW_LAYOUT: actual hosted DPI=$dpi (one monitor setting only)."
    $dpiContext = [StudioWindowSmoke]::GetWindowDpiAwarenessContext($hwnd)
    $perMonitorV2 = [StudioWindowSmoke]::AreDpiAwarenessContextsEqual($dpiContext, [IntPtr](-4))
    Write-Host "WINDOW_LAYOUT: actual native PerMonitorV2 awareness=$perMonitorV2; this does not simulate a second monitor."
    if (-not $perMonitorV2) { Write-Warning 'WINDOW_LAYOUT: PerMonitorV2 awareness not verified.' }

    $work = [Windows.Forms.Screen]::FromHandle($hwnd).WorkingArea
    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
    $layoutResults = @()
    foreach ($size in @(@{name='compact';width=920;height=685}, @{name='compact-wide';width=980;height=700}, @{name='standard';width=1180;height=770}, @{name='wide';width=1440;height=880})) {
        $width = [int][Math]::Ceiling($size.width * $dpi / 96.0)
        $height = [int][Math]::Ceiling($size.height * $dpi / 96.0)
        if ($width -gt $work.Width -or $height -gt $work.Height) {
            Write-Host "WINDOW_LAYOUT: $($size.name) skipped: host work area too small ($($work.Width)x$($work.Height))."
            continue
        }
        Write-Host "WINDOW_LAYOUT: requesting $($size.name) at ${width}x${height}px."
        # SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOZORDER. Do not block
        # the CI control thread if the native application's window thread stalls.
        if (-not [StudioWindowSmoke]::SetWindowPos($hwnd, [IntPtr]::Zero, $work.X, $work.Y, $width, $height, 0x4014)) {
            throw "Could not request resize $($size.name)"
        }
        $rect = New-Object StudioWindowSmoke+Rect
        $deadline = [DateTime]::UtcNow.AddSeconds(10)
        do {
            Start-Sleep -Milliseconds 300
            $Process.Refresh()
            if ($Process.HasExited) { throw "App exited during $($size.name) resize" }
            if (-not [StudioWindowSmoke]::GetWindowRect($hwnd, [ref]$rect)) { throw 'Could not read window bounds' }
            $actualWidth = $rect.Right - $rect.Left
            $actualHeight = $rect.Bottom - $rect.Top
        } while (([Math]::Abs($actualWidth-$width) -gt 8 -or [Math]::Abs($actualHeight-$height) -gt 8) -and [DateTime]::UtcNow -lt $deadline)
        if (-not $Process.Responding) { throw "App not responding at $($size.name)" }
        if ([Math]::Abs($actualWidth-$width) -gt 8 -or [Math]::Abs($actualHeight-$height) -gt 8) {
            throw "Unexpected $($size.name) window bounds: $actualWidth x $actualHeight (wanted $width x $height)"
        }
        $layoutResults += [PSCustomObject]@{ Layout=$size.name; Dpi=$dpi; PerMonitorV2=$perMonitorV2; WidthPx=$actualWidth; HeightPx=$actualHeight; Responding=$true }
        Write-Host "WINDOW_LAYOUT: $($size.name) native window responded at ${actualWidth}x${actualHeight}px."
        # Screenshot is optional real evidence. Run it in a separate bounded
        # helper so a hosted desktop capture stall cannot hang MSI verification.
        if ([StudioWindowSmoke]::GetForegroundWindow() -eq $hwnd -and
            $rect.Left -ge $work.Left -and $rect.Top -ge $work.Top -and
            $rect.Right -le $work.Right -and $rect.Bottom -le $work.Bottom) {
            $info = [Diagnostics.ProcessStartInfo]::new()
            $info.FileName = (Get-Command pwsh.exe -ErrorAction Stop).Source
            $info.UseShellExecute = $false
            $info.CreateNoWindow = $true
            $destination = Join-Path $OutputDir ($size.name + '.png')
            foreach ($arg in @('-NoProfile','-NonInteractive','-File',(Join-Path $PSScriptRoot 'windows-ui-capture.ps1'),'-HandleValue',$hwnd.ToInt64().ToString(),'-Destination',$destination)) {
                $info.ArgumentList.Add($arg)
            }
            $capture = [Diagnostics.Process]::Start($info)
            if (-not $capture.WaitForExit(12000)) {
                $capture.Kill($true)
                if (-not $capture.WaitForExit(3000)) { throw 'Synthetic capture helper did not stop.' }
                Remove-Item -LiteralPath $destination -ErrorAction SilentlyContinue
                Write-Warning 'WINDOW_LAYOUT: bounded screenshot helper timed out; no screenshot retained.'
            } elseif ($capture.ExitCode -ne 0) {
                Remove-Item -LiteralPath $destination -ErrorAction SilentlyContinue
                Write-Warning "WINDOW_LAYOUT: screenshot not verified (exit $($capture.ExitCode))."
            }
            $capture.Dispose()
        } else { Write-Host 'WINDOW_LAYOUT: screenshot skipped; foreground ownership or bounds not confirmed.' }
    }
    ConvertTo-Json -InputObject @($layoutResults) | Set-Content -Encoding utf8NoBOM (Join-Path $OutputDir 'layout-results.json')
    if ($layoutResults.Count -lt 2) { Write-Warning 'WINDOW_LAYOUT: fewer than two sizes verified on this hosted screen.' }
}
