# Measure the actual, already-built candidate ZIP on a disposable Windows runner.
# No download, no install, no accounts, no remote/model workload.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory)][ValidateRange(1,1073741824)][long]$ExpectedSize,
    [Parameter(Mandatory)][ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$ExpectedSha256,
    [Parameter(Mandatory)][ValidatePattern('^[A-Fa-f0-9]{64}$')][string]$ExpectedAppSha256,
    [Parameter(Mandatory)][string]$ResultPath
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest

if (-not [OperatingSystem]::IsWindows() -or $env:GITHUB_ACTIONS -ne 'true' -or
    $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Disposable GitHub-hosted Windows runner required; never run on a user device.'
}
$archivePath=(Resolve-Path -LiteralPath $Archive).Path
$item=Get-Item -LiteralPath $archivePath
if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
    $item.Name -ne 'OMP-Studio-Windows-x64.zip' -or [IO.Path]::GetPathRoot($archivePath) -notmatch '^[A-Za-z]:\\$') {
    throw 'Expected the plain local candidate portable ZIP.'
}
$resultFile=[IO.Path]::GetFullPath($ResultPath)
if ($resultFile -eq $archivePath -or (Test-Path -LiteralPath $resultFile) -or
    [IO.Path]::GetPathRoot($resultFile) -notmatch '^[A-Za-z]:\\$') {
    throw 'Choose a new local result file (no overwrite).'
}
$resultParent=Get-Item -LiteralPath (Split-Path -Parent $resultFile)
if (-not $resultParent.PSIsContainer -or ($resultParent.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Expected an existing plain local result directory.'
}
$base=(Resolve-Path -LiteralPath $env:RUNNER_TEMP).Path
$root=Join-Path $base ('omp-candidate-perf-'+[Guid]::NewGuid().ToString('N'))
$bundle=Join-Path $root 'bundle'
$process=$null; $sink=$null; $stream=$null; $zip=$null; $rules=@()
$result=[ordered]@{
    schema=1; status='failed'; stage='archive'; commit=$env:GITHUB_SHA; run_id=$env:GITHUB_RUN_ID
    scope='Studio main process; empty isolated profile; no model or project workload'
    archive=$null; application=$null; runtime=$null; host=$null; first_visible=$null
    focused_visible=$null; unfocused_visible=$null; normal_exit=$null; failure=$null
    forced_cleanup_termination=$false; cleanup_warnings=@()
}

Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class CandidatePerfNative {
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h,int command);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h,uint msg,UIntPtr wp,IntPtr lp);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetWindowDpiAwarenessContext(IntPtr h);
  [DllImport("user32.dll")] public static extern bool AreDpiAwarenessContextsEqual(IntPtr lhs,IntPtr rhs);
  public static uint Owner(IntPtr h){uint pid;GetWindowThreadProcessId(h,out pid);return pid;}
}
'@

function Test-OwnedVisible([IntPtr]$Handle) {
    $process.Refresh()
    if ($process.HasExited) { throw 'Application exited before normal-close request.' }
    return ($Handle -ne [IntPtr]::Zero -and [CandidatePerfNative]::Owner($Handle) -eq $process.Id -and
        [CandidatePerfNative]::IsWindowVisible($Handle) -and -not [CandidatePerfNative]::IsIconic($Handle))
}
function Wait-Foreground([IntPtr]$Expected) {
    # Bounded retries on our windows only. Windows may decline focus changes.
    $clock=[Diagnostics.Stopwatch]::StartNew()
    do {
        if (-not (Test-OwnedVisible $handle)) { throw 'Studio window no longer visible.' }
        [Windows.Forms.Application]::DoEvents()
        if ([CandidatePerfNative]::GetForegroundWindow() -eq $Expected) { return $true }
        [void][CandidatePerfNative]::SetForegroundWindow($Expected)
        Start-Sleep -Milliseconds 150
    } while ($clock.Elapsed.TotalSeconds -lt 5)
    return $false
}
function Get-MemorySample {
    $process.Refresh()
    if ($process.HasExited) { throw 'Application exited during sampling.' }
    $privateWs=$null
    try {
        $metric=Get-CimInstance -ClassName Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $($process.Id)" -OperationTimeoutSec 5
        if ($null -ne $metric -and $null -ne $metric.WorkingSetPrivate) { $privateWs=[long]$metric.WorkingSetPrivate }
    } catch { Write-Warning 'Private working set unavailable; recorded null.' }
    return [ordered]@{
        ws_mib=[math]::Round($process.WorkingSet64/1MB,2)
        private_ws_mib=if ($null -ne $privateWs) { [math]::Round($privateWs/1MB,2) } else { $null }
        private_commit_mib=[math]::Round($process.PrivateMemorySize64/1MB,2)
    }
}
function Measure-Idle([string]$Mode,[IntPtr]$Expected) {
    $unavailable=[ordered]@{mode=$Mode;status='inconclusive';reason='';sample_seconds=$null;samples=0}
    if (-not (Wait-Foreground $Expected)) {
        $unavailable.reason='Hosted desktop did not grant the requested foreground window.'
        return $unavailable
    }
    $settle=[Diagnostics.Stopwatch]::StartNew()
    while ($settle.Elapsed.TotalSeconds -lt 5) {
        [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100
        if (-not (Test-OwnedVisible $handle)) { throw 'Studio window stopped being visible during settle.' }
        if ([CandidatePerfNative]::GetForegroundWindow() -ne $Expected) {
            $unavailable.reason='Foreground changed during settling.'; return $unavailable
        }
    }
    $memoryStart=Get-MemorySample
    if (-not (Test-OwnedVisible $handle)) { throw 'Studio window no longer visible.' }
    if ([CandidatePerfNative]::GetForegroundWindow() -ne $Expected) {
        $unavailable.reason='Foreground changed before sample.'; return $unavailable
    }
    $process.Refresh()
    $cpuStart=$process.TotalProcessorTime.TotalSeconds
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $samples=0
    while ($clock.Elapsed.TotalSeconds -lt 15) {
        [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 250
        if (-not (Test-OwnedVisible $handle)) { throw 'Studio window stopped being visible during sample.' }
        $samples++
        if ([CandidatePerfNative]::GetForegroundWindow() -ne $Expected) {
            $unavailable.reason='Foreground changed during sample.'
            $unavailable.sample_seconds=[math]::Round($clock.Elapsed.TotalSeconds,3)
            $unavailable.samples=$samples; return $unavailable
        }
    }
    $clock.Stop()
    $elapsed=$clock.Elapsed.TotalSeconds
    $process.Refresh()
    if ($process.HasExited) { throw 'Application exited during sample.' }
    $cpuDelta=$process.TotalProcessorTime.TotalSeconds-$cpuStart
    $memoryEnd=Get-MemorySample
    if (-not (Test-OwnedVisible $handle)) { throw 'Studio window no longer visible.' }
    if ([CandidatePerfNative]::GetForegroundWindow() -ne $Expected) {
        $unavailable.reason='Foreground changed during final memory observation.'
        $unavailable.sample_seconds=[math]::Round($elapsed,3)
        $unavailable.samples=$samples; return $unavailable
    }
    return [ordered]@{
        mode=$Mode; status='measured'; sample_seconds=[math]::Round($elapsed,3); samples=$samples
        cpu_seconds=[math]::Round($cpuDelta,6)
        cpu_percent_one_logical_core=[math]::Round(100*$cpuDelta/$elapsed,3)
        cpu_percent_host_logical_capacity=[math]::Round(100*$cpuDelta/($elapsed*$logical),3)
        memory_start=$memoryStart; memory_end=$memoryEnd
    }
}

try {
    New-Item -ItemType Directory -Path $root,$bundle | Out-Null
    # Hold a read-only, non-writable/non-deletable handle while verifying and unpacking.
    $stream=[IO.File]::Open($archivePath,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
    if ($stream.Length -ne $ExpectedSize) { throw 'Candidate ZIP size mismatch.' }
    $hasher=[Security.Cryptography.SHA256]::Create()
    try { $actual=[Convert]::ToHexString($hasher.ComputeHash($stream)).ToLowerInvariant() } finally { $hasher.Dispose() }
    if ($actual -ne $ExpectedSha256.ToLowerInvariant()) { throw 'Candidate ZIP SHA-256 mismatch.' }
    $result.archive=@{size_bytes=$stream.Length;sha256=$actual}
    $stream.Position=0
    $zip=[IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Read,$true)
    # Extract exact names only; unknown, duplicate, nested or oversized entries are rejected.
    $allowed=@{'omp-studio.exe'=268435456L;'omp.exe'=536870912L;'LICENSE'=4194304L;'LICENSE-OMP'=4194304L;'LICENSE-SIMILAR'=4194304L;'README.md'=4194304L}
    if ($zip.Entries.Count -ne $allowed.Count) { throw 'Unexpected candidate ZIP entry count.' }
    $seen=@{}
    foreach ($entry in $zip.Entries) {
        $name=$entry.FullName
        if (-not $allowed.ContainsKey($name) -or $name -cnotin @($allowed.Keys) -or
            $seen.ContainsKey($name) -or $entry.Length -le 0 -or $entry.Length -gt $allowed[$name]) {
            throw 'Unexpected, duplicate, empty or oversized candidate ZIP entry.'
        }
        $seen[$name]=$true
        $dest=[IO.File]::Open((Join-Path $bundle $name),[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
        try {
            $inputStream=$entry.Open()
            try {
                $buffer=[byte[]]::new(65536); [long]$copied=0
                while (($read=$inputStream.Read($buffer,0,$buffer.Length)) -gt 0) {
                    $copied += $read
                    if ($copied -gt $entry.Length) { throw 'ZIP decompressed data exceeds declared size.' }
                    $dest.Write($buffer,0,$read)
                }
                if ($copied -ne $entry.Length) { throw 'ZIP extracted entry size mismatch.' }
            } finally { $inputStream.Dispose() }
        } finally { $dest.Dispose() }
    }
    $zip.Dispose(); $zip=$null; $stream.Dispose(); $stream=$null
    $exe=Join-Path $bundle 'omp-studio.exe'
    $runtime=Join-Path $bundle 'omp.exe'
    $exeHash=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($exeHash -ne $ExpectedAppSha256.ToLowerInvariant()) { throw 'Extracted app does not match expected built EXE.' }
    $runtimeHash=(Get-FileHash -LiteralPath $runtime -Algorithm SHA256).Hash.ToLowerInvariant()
    # This matches scripts/package.ps1's pinned official bundled runtime, not a live/latest tag.
    if ((Get-Item -LiteralPath $runtime).Length -ne 394484480 -or $runtimeHash -ne '0fa3f975f36b6a82bdf4d5b5bb0dd9250e88934a2f599f7c180481d374735e04') {
        throw 'Bundled runtime does not match the current release pin.'
    }
    $result.application=@{sha256=$exeHash;size_bytes=(Get-Item -LiteralPath $exe).Length}
    $result.runtime=@{sha256=$runtimeHash;size_bytes=(Get-Item -LiteralPath $runtime).Length}

    $result.stage='isolated-profile'
    $studio=Join-Path $root 'studio'; $agent=Join-Path $root 'agent'
    $profileHome=Join-Path $root 'home'; $appdata=Join-Path $root 'appdata'; $local=Join-Path $root 'local'; $temp=Join-Path $root 'temp'
    New-Item -ItemType Directory -Path $studio,$agent,$profileHome,$appdata,$local,$temp | Out-Null
    @{projects=@();sessions=@();restore_session_on_startup=$false;readonly=$true;model='';runtime='';update_watch=@{enabled=$false};background_system_notifications=$false} |
        ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $studio 'studio.json') -Encoding utf8NoBOM

    # Same exact-file outbound fence as the strict-entry fixture. Do not modify
    # unrelated firewall rules or global settings. Refuse to start without it.
    foreach ($program in @($exe,$runtime)) {
        $ruleId='OMP-Candidate-Perf-'+[Guid]::NewGuid().ToString('N')
        New-NetFirewallRule -Name $ruleId -DisplayName $ruleId -Direction Outbound -Program $program -Action Block -Profile Any -Enabled True | Out-Null
        $rules+=$ruleId
        $rule=Get-NetFirewallRule -Name $ruleId
        $filter=Get-NetFirewallApplicationFilter -AssociatedNetFirewallRule $rule
        if ($rule.Action -ne 'Block' -or $rule.Enabled -ne 'True' -or $rule.Direction -ne 'Outbound' -or $filter.Program -ne $program) { throw 'Exact outbound fence unavailable.' }
    }
    $psi=[Diagnostics.ProcessStartInfo]::new()
    $psi.FileName=$exe; $psi.WorkingDirectory=$bundle; $psi.UseShellExecute=$false
    # Positive allow-list: do not inherit provider keys, GitHub token or proxy settings.
    $psi.Environment.Clear()
    foreach ($name in @('SystemRoot','WINDIR','COMSPEC','PATH','PATHEXT','OS','PROCESSOR_ARCHITECTURE','PROCESSOR_IDENTIFIER')) {
        $value=[Environment]::GetEnvironmentVariable($name,'Process')
        if ($value) { $psi.Environment[$name]=$value }
    }
    foreach ($kv in @{OMP_STUDIO_HOME=$studio;PI_CODING_AGENT_DIR=$agent;OMP_CODING_AGENT_DIR=$agent;HOME=$profileHome;USERPROFILE=$profileHome;APPDATA=$appdata;LOCALAPPDATA=$local;TEMP=$temp;TMP=$temp;XDG_CONFIG_HOME=$appdata;XDG_DATA_HOME=$local;XDG_CACHE_HOME=$temp}.GetEnumerator()) { $psi.Environment[$kv.Key]=[string]$kv.Value }
    $result.stage='host'
    $os=Get-CimInstance Win32_OperatingSystem
    $cpus=@(Get-CimInstance Win32_Processor)
    $logical=[Environment]::ProcessorCount
    $result.host=@{os=$os.Caption;build=$os.BuildNumber;cpu=($cpus.Name -join '; ');logical_processors=$logical;ram_mib=[math]::Round($os.TotalVisibleMemorySize/1024,1);image=$env:ImageVersion;session=[Diagnostics.Process]::GetCurrentProcess().SessionId;resolution=([Windows.Forms.Screen]::PrimaryScreen.Bounds.Size.ToString());exact_outbound_firewall_fence=$true}

    $result.stage='first-visible'
    $startup=[Diagnostics.Stopwatch]::StartNew()
    $process=[Diagnostics.Process]::Start($psi)
    do {
        Start-Sleep -Milliseconds 25
        $process.Refresh()
        if ($process.HasExited) { throw 'Application exited before first visible main window.' }
        $handle=$process.MainWindowHandle
        $visible=Test-OwnedVisible $handle
    } until ($visible -or $startup.Elapsed.TotalSeconds -ge 45)
    if (-not $visible) { throw 'No visible owned main window within 45 seconds.' }
    $startup.Stop()
    $dpi=[CandidatePerfNative]::GetDpiForWindow($handle)
    if ($dpi -eq 0) { throw 'Could not observe actual main-window DPI.' }
    $context=[CandidatePerfNative]::GetWindowDpiAwarenessContext($handle)
    $result.first_visible=@{startup_ms=[math]::Round($startup.Elapsed.TotalMilliseconds,1);pid=$process.Id;hwnd=$handle.ToInt64();dpi=$dpi;per_monitor_v2=[CandidatePerfNative]::AreDpiAwarenessContextsEqual($context,[IntPtr](-4));not_first_frame=$true}

    $result.stage='idle-focused'
    [void][CandidatePerfNative]::ShowWindowAsync($handle,5)
    $result.focused_visible=Measure-Idle 'focused-visible' $handle
    $result.stage='idle-unfocused'
    $sink=[Windows.Forms.Form]::new()
    $sink.Text='OMP candidate performance focus sink'; $sink.Width=300; $sink.Height=120
    $sink.StartPosition='Manual'; $sink.Left=0; $sink.Top=0
    $sink.Show(); $sink.Activate()
    if ([CandidatePerfNative]::Owner($sink.Handle) -ne [Diagnostics.Process]::GetCurrentProcess().Id) { throw 'Focus sink not owned by this test.' }
    $result.unfocused_visible=Measure-Idle 'unfocused-visible' $sink.Handle
    $sink.Close(); $sink.Dispose(); $sink=$null

    $result.stage='normal-close'
    if (-not (Test-OwnedVisible $handle)) { throw 'Cannot verify owned main window for close.' }
    $close=[Diagnostics.Stopwatch]::StartNew()
    if (-not [CandidatePerfNative]::PostMessageW($handle,0x0010,[UIntPtr]::Zero,[IntPtr]::Zero) -or
        -not $process.WaitForExit(30000)) { throw 'Normal main-window close failed or timed out.' }
    $close.Stop()
    if ($process.ExitCode -ne 0) { throw 'Normal close exited nonzero.' }
    $result.normal_exit=@{exit_code=0;close_ms=[math]::Round($close.Elapsed.TotalMilliseconds,1)}
    $result.stage='identity-after-close'
    if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant() -ne $exeHash -or
        (Get-FileHash -LiteralPath $runtime -Algorithm SHA256).Hash.ToLowerInvariant() -ne $runtimeHash) {
        throw 'Candidate executable bytes changed during run.'
    }
    $result.stage='complete'
    if ($result.focused_visible.status -eq 'measured' -and $result.unfocused_visible.status -eq 'measured') {
        $result.status='measured'
    } else {
        $result.status='inconclusive'
        Write-Warning 'Hosted foreground focus not stable. Partial record only; retry on an appropriate desktop.'
    }
} catch {
    $result.failure=$_.Exception.Message
    throw
} finally {
    if ($null -ne $sink) {
        try { $sink.Close(); $sink.Dispose() } catch { $result.cleanup_warnings+= 'Focus sink cleanup failed.' }
    }
    if ($null -ne $process) {
        try {
            $process.Refresh()
            if (-not $process.HasExited) {
                # Cleanup only; forced termination never counts as successful close.
                $result.forced_cleanup_termination=$true
                $process.Kill($true)
                if (-not $process.WaitForExit(3000)) { $result.cleanup_warnings+= 'Forced app cleanup timed out.' }
            }
        } catch { $result.cleanup_warnings+= 'App cleanup failed.' } finally { $process.Dispose() }
    }
    if ($null -ne $zip) { $zip.Dispose() }
    if ($null -ne $stream) { $stream.Dispose() }
    foreach ($ruleId in $rules) {
        try { Remove-NetFirewallRule -Name $ruleId -ErrorAction Stop } catch { $result.cleanup_warnings+= 'Owned firewall-rule cleanup failed.' }
    }
    if (Test-Path -LiteralPath $root) {
        try { Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction Stop } catch { $result.cleanup_warnings+= 'Owned disposable fixture cleanup failed.' }
    }
    if ($result.cleanup_warnings.Count -gt 0 -or $result.forced_cleanup_termination) {
        $result.status='failed'
        if ($null -eq $result.failure) { $result.failure='Disposable fixture cleanup was not normal.' }
    }
    # No existing result is overwritten; callers can retain partial failure evidence.
    $out=[IO.File]::Open($resultFile,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try {
        $writer=[IO.StreamWriter]::new($out,[Text.UTF8Encoding]::new($false))
        try { $writer.WriteLine(($result | ConvertTo-Json -Depth 10)) } finally { $writer.Dispose() }
    } finally { $out.Dispose() }
    Write-Host ('CANDIDATE_PERFORMANCE: '+($result | ConvertTo-Json -Depth 10 -Compress))
}
if ($result.status -eq 'failed') { throw 'Candidate performance fixture failed; check the JSON evidence.' }
