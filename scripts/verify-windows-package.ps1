# Run only on a disposable Windows runner. This deliberately exercises the real
# per-user MSI install/uninstall, never a user's existing OMP Studio installation.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Package smoke test requires a disposable Windows GitHub Actions runner.'
}
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$files = @('omp-studio.exe', 'omp.exe', 'LICENSE', 'LICENSE-OMP', 'LICENSE-SIMILAR', 'README.md')
$zip = (Resolve-Path 'release/OMP-Studio-Windows-x64.zip').Path
$msi = (Resolve-Path 'release/OMP-Studio-Windows-x64.msi').Path
$install = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'OMP Studio Rust'
$startMenu = Join-Path ([Environment]::GetFolderPath('Programs')) 'OMP Studio Rust'
$registry = 'HKCU:\Software\OMP Studio Rust'
foreach ($path in @($install, $startMenu, $registry)) {
    if (Test-Path -LiteralPath $path) { throw "Refusing to modify an existing installation: $path" }
}
$temp = Join-Path ([IO.Path]::GetTempPath()) ("omp-package-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $temp | Out-Null
$installed = $false

function Assert-Payload([string]$Directory) {
    foreach ($file in $files) {
        $expected = (Get-FileHash -LiteralPath (Join-Path $root "dist/$file") -Algorithm SHA256).Hash
        $actual = (Get-FileHash -LiteralPath (Join-Path $Directory $file) -Algorithm SHA256).Hash
        if ($actual -ne $expected) { throw "Payload mismatch: $file" }
    }
}
function Invoke-Msi([string]$Verb, [string]$LogName) {
    $log = Join-Path $temp $LogName
    $arguments = @($Verb, ('"' + $msi + '"'), '/qn', '/norestart', '/L*v', ('"' + $log + '"'))
    Write-Host "MSI_SMOKE: starting $Verb ($LogName)."
    $process = Start-Process -FilePath 'msiexec.exe' -ArgumentList $arguments -PassThru
    # Wait only for the actual synthetic msiexec launcher, not an unbounded
    # descendant process tree. This script only runs on disposable hosted CI.
    if (-not $process.WaitForExit(180000)) {
        Get-Content -LiteralPath $log -Tail 40 -ErrorAction SilentlyContinue | Write-Host
        Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        throw "Windows Installer $Verb exceeded three-minute smoke deadline ($LogName)."
    }
    $process.Refresh()
    Write-Host "MSI_SMOKE: $Verb ended with code $($process.ExitCode)."
    if ($process.ExitCode -ne 0) {
        Get-Content -LiteralPath $log -Tail 40 -ErrorAction SilentlyContinue | Write-Host
        throw "Windows Installer $Verb failed: $($process.ExitCode)"
    }
}
try {
    $expanded = Join-Path $temp 'portable'
    Write-Host 'MSI_SMOKE: expanding verified portable archive.'
    Expand-Archive -LiteralPath $zip -DestinationPath $expanded
    $actual = @(Get-ChildItem -LiteralPath $expanded -File -Recurse)
    if ($actual.Count -ne $files.Count) { throw 'Unexpected ZIP payload count' }
    Assert-Payload $expanded
    Write-Host 'Portable ZIP: all six files match the built and verified payload.'

    Write-Host 'MSI_SMOKE: starting installed package verification.'
    Invoke-Msi '/i' 'install.log'
    $installed = $true
    Assert-Payload $install
    # WiX names the link using its Name attribute, not the Id.
    $shortcut = Join-Path $startMenu 'OMP Studio Rust.lnk'
    if (-not (Test-Path -LiteralPath $shortcut -PathType Leaf)) { throw 'Start menu shortcut missing' }
    $info = (Get-Item -LiteralPath (Join-Path $install 'omp-studio.exe')).VersionInfo
    $version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"' | Select-Object -First 1).Matches.Groups[1].Value
    if ($info.ProductVersion -ne $version) { throw "Unexpected application version: $($info.ProductVersion)" }
    # No AI credentials, projects, or model enumeration. Runtime was verified in package.ps1.
    Write-Host 'MSI: real per-user install, payload, version information and Start menu verified.'

    # Try the actual installed GPUI window on the hosted runner, not just the
    # PE file. Hosted Windows may run without an interactive DirectX desktop,
    # so a missing window is recorded distinctly rather than called a pass.
    $profile = Join-Path $temp 'gui-profile'
    New-Item -ItemType Directory -Path $profile | Out-Null
    @{
        runtime = (Join-Path $temp 'intentionally-missing-omp.exe')
        readonly = $true
    } | ConvertTo-Json | Set-Content (Join-Path $profile 'studio.json') -Encoding utf8NoBOM
    $oldHome = $env:OMP_STUDIO_HOME
    $env:OMP_STUDIO_HOME = $profile
    $gui = $null
    try {
        Write-Host 'WINDOW_SMOKE: launching actual installed GPUI application.'
        $gui = Start-Process -FilePath (Join-Path $install 'omp-studio.exe') -WorkingDirectory $temp -PassThru
        $windowObserved = $false
        for ($attempt = 0; $attempt -lt 60; $attempt++) {
            $gui.Refresh()
            if ($gui.HasExited) { break }
            if ($gui.MainWindowHandle -ne [IntPtr]::Zero) {
                $windowObserved = $true
                break
            }
            Start-Sleep -Milliseconds 500
        }
        if ($windowObserved) {
            Write-Host 'WINDOW_SMOKE: native Windows application window observed.'
            try {
                . (Join-Path $PSScriptRoot 'windows-ui-smoke.ps1')
                Invoke-StudioWindowLayoutSmoke $gui (Join-Path $root 'windows-ui-smoke')
            } catch {
                Write-Warning "WINDOW_LAYOUT: hosted native resize incomplete: $($_.Exception.Message)"
            }
            if ($gui.CloseMainWindow() -and $gui.WaitForExit(10000) -and $gui.ExitCode -eq 0) {
                Write-Host 'WINDOW_SMOKE: native window closed normally.'
            } else {
                Write-Warning 'WINDOW_SMOKE: window observed, graceful exit not verified.'
            }
        } elseif ($gui.HasExited) {
            Write-Warning "WINDOW_SMOKE: no native window observed; hosted process exited with code $($gui.ExitCode)."
        } else {
            Write-Warning 'WINDOW_SMOKE: no interactive window observed on hosted runner; Windows desktop launch remains unverified.'
        }
    } catch {
        Write-Warning "WINDOW_SMOKE: could not verify native window: $($_.Exception.Message)"
    } finally {
        if ($null -ne $gui) {
            $gui.Refresh()
            if (-not $gui.HasExited) {
                Stop-Process -Id $gui.Id -Force
                if (-not $gui.WaitForExit(10000)) { throw "Synthetic GUI process did not exit after forced cleanup." }
            }
        }
        $env:OMP_STUDIO_HOME = $oldHome
    }
} finally {
    try {
        if ($installed) {
            Invoke-Msi '/x' 'uninstall.log'
            foreach ($file in $files) {
                if (Test-Path -LiteralPath (Join-Path $install $file)) { throw "Uninstall left $file" }
            }
            if (Test-Path -LiteralPath (Join-Path $startMenu 'OMP Studio Rust.lnk')) {
                throw 'Uninstall left Start menu shortcut'
            }
            Write-Host 'MSI uninstall removed the installed payload and shortcut.'
        }
    } finally {
        Remove-Item -LiteralPath $temp -Recurse -Force
    }
}
