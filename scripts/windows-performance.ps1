param(
    [Parameter(Mandatory)] [string] $Workspace
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# This benchmark only runs on disposable Windows hosted runners.
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Run on a GitHub-hosted Windows runner, never on a user profile.'
}
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class OmpPerfNative {
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int command);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out RECT rect);
}
'@

$root = Join-Path ([IO.Path]::GetFullPath($Workspace)) ("omp-perf-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $root | Out-Null
$archive = Join-Path $root 'official.zip'
$bundle = Join-Path $root 'bundle'
$size = 208850426
$sha = '111744d298c439f2ede5af9624edd37ba88ce796a7633d65ec1fdab4341e2060'
$uri = 'https://github.com/linzhelan/omp-studio-rust/releases/download/windows-preview-4a79a2c9/OMP-Studio-Windows-x64.zip'
$process = $null
$sink = $null
try {
    for ($attempt = 1; $attempt -le 3; $attempt++) {
        try {
            Invoke-WebRequest -UseBasicParsing -Uri $uri -OutFile $archive
            if ((Get-Item $archive).Length -ne $size -or (Get-FileHash $archive -Algorithm SHA256).Hash.ToLowerInvariant() -ne $sha) {
                throw 'Official published 0.1.6 ZIP failed pinned size/SHA-256 verification.'
            }
            break
        } catch {
            Remove-Item -LiteralPath $archive -Force -ErrorAction SilentlyContinue
            if ($attempt -eq 3) { throw }
            Start-Sleep -Seconds (2 * $attempt)
        }
    }
    Write-Host "VERIFIED release windows-preview-4a79a2c9 bytes=$size sha256=$sha"
    Expand-Archive -LiteralPath $archive -DestinationPath $bundle
    $exe = Join-Path $bundle 'omp-studio.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Missing expected application' }
    $env:OMP_STUDIO_HOME = Join-Path $root 'studio-home'
    $env:PI_CODING_AGENT_DIR = Join-Path $root 'omp-home'
    New-Item -ItemType Directory $env:OMP_STUDIO_HOME, $env:PI_CODING_AGENT_DIR | Out-Null
    # Never pass available model credentials into this isolated application.
    foreach ($name in @('OPENAI_API_KEY','ANTHROPIC_API_KEY','GEMINI_API_KEY','GOOGLE_API_KEY','DEEPSEEK_API_KEY','OPENROUTER_API_KEY','GITHUB_TOKEN','GH_TOKEN','AWS_ACCESS_KEY_ID','AWS_SECRET_ACCESS_KEY','AWS_SESSION_TOKEN','AZURE_OPENAI_API_KEY')) {
        [Environment]::SetEnvironmentVariable($name, $null, 'Process')
    }
    $os = Get-CimInstance Win32_OperatingSystem
    $cpus = @(Get-CimInstance Win32_Processor)
    $logical = [Environment]::ProcessorCount
    Write-Host ("HOST " + (@{os=$os.Caption; build=$os.BuildNumber; cpu=($cpus.Name -join '; '); logical_processors=$logical; ram_mib=[math]::Round($os.TotalVisibleMemorySize/1024,1); runner=$env:RUNNER_OS; image=$env:ImageVersion; session=[Diagnostics.Process]::GetCurrentProcess().SessionId; resolution=([System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Size.ToString())} | ConvertTo-Json -Compress))

    $startup = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process -FilePath $exe -WorkingDirectory $bundle -PassThru
    do {
        Start-Sleep -Milliseconds 25
        $process.Refresh()
        if ($process.HasExited) { throw "Application exited before visible window: $($process.ExitCode)" }
        $handle = $process.MainWindowHandle
        $visible = ($handle -ne [IntPtr]::Zero -and [OmpPerfNative]::IsWindowVisible($handle) -and -not [OmpPerfNative]::IsIconic($handle))
    } until ($visible -or $startup.Elapsed.TotalSeconds -ge 45)
    if (-not $visible) { throw 'No visible process-owned main window in 45 seconds.' }
    $startup.Stop()
    Write-Host ("VISIBLE " + (@{startup_ms=[math]::Round($startup.Elapsed.TotalMilliseconds,1); title=$process.MainWindowTitle; hwnd=$handle.ToInt64(); pid=$process.Id} | ConvertTo-Json -Compress))

    function Get-MemorySample {
        $process.Refresh()
        if ($process.HasExited) { throw 'Unexpected application exit' }
        $privateWs = $null
        try {
            $perf = Get-CimInstance -ClassName Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $($process.Id)"
            if ($perf -and $null -ne $perf.WorkingSetPrivate) { $privateWs = [long]$perf.WorkingSetPrivate }
        } catch {
            Write-Host "Private working set provider unavailable: $($_.Exception.Message)"
        }
        return @{
            ws_mib=[math]::Round($process.WorkingSet64/1MB,2)
            private_ws_mib=if($null -ne $privateWs) { [math]::Round($privateWs/1MB,2) } else { $null }
            private_commit_mib=[math]::Round($process.PrivateMemorySize64/1MB,2)
        }
    }
    function Assert-Foreground([IntPtr] $expected) {
        if ([OmpPerfNative]::GetForegroundWindow() -ne $expected) {
            throw "Focus assertion failed: expected $($expected.ToInt64()), got $([OmpPerfNative]::GetForegroundWindow().ToInt64())"
        }
        if (-not [OmpPerfNative]::IsWindowVisible($handle) -or [OmpPerfNative]::IsIconic($handle)) {
            throw 'App not visible/non-minimized throughout sample'
        }
    }
    function Measure-Idle([string] $mode, [IntPtr] $foreground) {
        Assert-Foreground $foreground
        $memStart = Get-MemorySample
        $process.Refresh()
        $cpuStart = $process.TotalProcessorTime.TotalSeconds
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $samples = 0
        while ($timer.Elapsed.TotalSeconds -lt 15) {
            [System.Windows.Forms.Application]::DoEvents()
            Start-Sleep -Milliseconds 250
            Assert-Foreground $foreground
            $process.Refresh()
            if ($process.HasExited) { throw 'Application exited while sampling' }
            $samples += 1
        }
        $timer.Stop()
        $elapsed = $timer.Elapsed.TotalSeconds
        $cpuDelta = $process.TotalProcessorTime.TotalSeconds - $cpuStart
        $memEnd = Get-MemorySample
        $result = @{
            mode=$mode; seconds=[math]::Round($elapsed,3); samples=$samples
            cpu_seconds=[math]::Round($cpuDelta,6)
            cpu_percent_one_logical_core=[math]::Round(100*$cpuDelta/$elapsed,3)
            cpu_percent_host_logical_capacity=[math]::Round(100*$cpuDelta/($elapsed*$logical),3)
            memory_start=$memStart; memory_end=$memEnd
        }
        Write-Host ("IDLE " + ($result | ConvertTo-Json -Depth 5 -Compress))
        return $result
    }

    # AppActivate is used solely for this newly launched process in the disposable runner.
    $shell = New-Object -ComObject WScript.Shell
    [void]$shell.AppActivate($process.Id)
    [void][OmpPerfNative]::ShowWindow($handle, 5)
    [void][OmpPerfNative]::SetForegroundWindow($handle)
    Start-Sleep -Seconds 5
    Assert-Foreground $handle
    $focused = Measure-Idle 'focused-visible' $handle

    # A test-owned native window takes focus without minimizing the Studio process.
    $sink = New-Object System.Windows.Forms.Form
    $sink.Text = 'OMP performance measurement focus sink'
    $sink.Width = 300
    $sink.Height = 120
    $sink.StartPosition = 'Manual'
    $sink.Left = 0
    $sink.Top = 0
    $sink.Show()
    $sink.Activate()
    [void][OmpPerfNative]::SetForegroundWindow($sink.Handle)
    $settle = [Diagnostics.Stopwatch]::StartNew()
    while ($settle.Elapsed.TotalSeconds -lt 5) {
        [System.Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 100
    }
    Assert-Foreground $sink.Handle
    $inactive = Measure-Idle 'unfocused-visible' $sink.Handle
    $sink.Close()
    $sink.Dispose()
    $sink = $null

    # Screenshot the verified release's own window, after both measurements, not the desktop.
    Add-Type -AssemblyName System.Drawing
    [void]$shell.AppActivate($process.Id)
    [void][OmpPerfNative]::ShowWindow($handle, 3)
    [void][OmpPerfNative]::SetForegroundWindow($handle)
    Start-Sleep -Seconds 2
    Assert-Foreground $handle
    $rect = New-Object OmpPerfNative+RECT
    if (-not [OmpPerfNative]::GetWindowRect($handle,[ref]$rect)) { throw 'Unable to get owning window bounds' }
    $windowBounds = [Drawing.Rectangle]::FromLTRB($rect.Left,$rect.Top,$rect.Right,$rect.Bottom)
    $screenBounds = [System.Windows.Forms.Screen]::FromHandle($handle).Bounds
    $bounds = [Drawing.Rectangle]::Intersect($windowBounds,$screenBounds)
    if ($bounds.Width -lt 400 -or $bounds.Height -lt 300) { throw 'Native window too small for screenshot' }
    $photo = New-Object Drawing.Bitmap($bounds.Width,$bounds.Height)
    $graphics = [Drawing.Graphics]::FromImage($photo)
    try {
        $graphics.CopyFromScreen($bounds.Location,[Drawing.Point]::Empty,$bounds.Size)
        Assert-Foreground $handle
        $screenshotPath = Join-Path $Workspace 'omp-perf-016-home.png'
        if (Test-Path -LiteralPath $screenshotPath) { throw 'Unexpected existing screenshot path' }
        $photo.Save($screenshotPath,[Drawing.Imaging.ImageFormat]::Png)
        Write-Host ("SCREENSHOT own foreground window: " + $bounds.Size.ToString() + " bytes=" + (Get-Item -LiteralPath $screenshotPath).Length)
    } finally {
        $graphics.Dispose()
        $photo.Dispose()
    }

    # Close normally via the process-owned main window; a timeout is evidence of failure.
    $close = [Diagnostics.Stopwatch]::StartNew()
    if (-not $process.CloseMainWindow()) { throw 'CloseMainWindow failed' }
    if (-not $process.WaitForExit(30000)) { throw 'Normal application close timed out' }
    $close.Stop()
    if ($process.ExitCode -ne 0) { throw "Normal close exited non-zero: $($process.ExitCode)" }
    Write-Host ("EXIT " + (@{exit_code=$process.ExitCode; close_ms=[math]::Round($close.Elapsed.TotalMilliseconds,1)} | ConvertTo-Json -Compress))
} finally {
    if ($null -ne $sink) { $sink.Close(); $sink.Dispose() }
    if ($null -ne $process) {
        $process.Refresh()
        if (-not $process.HasExited) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
        $process.Dispose()
    }
    Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}
