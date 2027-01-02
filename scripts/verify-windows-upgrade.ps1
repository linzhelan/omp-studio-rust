# Actual upgrade from a pinned official previous MSI, only on disposable CI.
# This verifies a version transition without touching any real user's data.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Upgrade smoke test requires a disposable Windows GitHub Actions runner.'
}
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$baseline = Get-Content -LiteralPath 'scripts/windows-upgrade-baseline.json' -Raw | ConvertFrom-Json
if ($baseline.tag -notmatch '^windows-preview-[0-9a-f]{8}$' -or
    $baseline.sha256 -notmatch '^[0-9a-f]{64}$' -or
    $baseline.version -notmatch '^\d+\.\d+\.\d+$' -or
    [Int64]$baseline.size -lt 1) {
    throw 'Invalid pinned official upgrade baseline.'
}
$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"' | Select-Object -First 1).Matches.Groups[1].Value
if ([Version]$version -le [Version]$baseline.version) {
    throw 'A release must have a greater MSI product version than the upgrade baseline.'
}
$local = [Environment]::GetFolderPath('LocalApplicationData')
$install = Join-Path $local 'OMP Studio Rust'
$data = Join-Path $local 'omp-studio-rust'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'OMP Studio Rust/OMP Studio Rust.lnk'
$files = @('omp-studio.exe', 'omp.exe', 'LICENSE', 'LICENSE-OMP', 'LICENSE-SIMILAR', 'README.md')
foreach ($file in $files) {
    if (Test-Path -LiteralPath (Join-Path $install $file)) { throw 'Previous installation already exists; refusing upgrade fixture.' }
}
if ((Test-Path -LiteralPath $shortcut) -or (Test-Path -LiteralPath $data)) {
    throw 'Existing application shortcut or user data; refusing upgrade fixture.'
}
$newMsi = (Resolve-Path 'release/OMP-Studio-Windows-x64.msi').Path
$temp = Join-Path ([IO.Path]::GetTempPath()) ('omp-upgrade-' + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $temp | Out-Null
$oldMsi = Join-Path $temp 'previous.msi'
$oldInstalled = $false
$newInstalled = $false
$ownData = $false
$sentinel = Join-Path $data 'studio.json'
$hash = $null

function Invoke-Msi([string]$Verb, [string]$Package, [string]$LogName, [int[]]$Allowed = @(0)) {
    $log = Join-Path $temp $LogName
    $arguments = @($Verb, ('"' + $Package + '"'), '/qn', '/norestart', '/L*v', ('"' + $log + '"'))
    Write-Host "MSI_SMOKE: starting $Verb ($LogName)."
    $p = Start-Process -FilePath 'msiexec.exe' -ArgumentList $arguments -PassThru
    # Wait only for the actual synthetic msiexec launcher, not an unbounded
    # descendant process tree. This script only runs on disposable hosted CI.
    if (-not $p.WaitForExit(180000)) {
        Get-Content -LiteralPath $log -Tail 40 -ErrorAction SilentlyContinue | Write-Host
        Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
        throw "Windows Installer $Verb exceeded three-minute smoke deadline ($LogName)."
    }
    $p.Refresh()
    Write-Host "MSI_SMOKE: $Verb ended with code $($p.ExitCode)."
    if ($Allowed -notcontains $p.ExitCode) {
        Get-Content -LiteralPath $log -Tail 40 -ErrorAction SilentlyContinue | Write-Host
        throw "Windows Installer $Verb failed: $($p.ExitCode)"
    }
    return $p.ExitCode
}
function Assert-Version([string]$Expected) {
    $info = (Get-Item -LiteralPath (Join-Path $install 'omp-studio.exe')).VersionInfo
    if ($info.ProductVersion -ne $Expected) { throw "Unexpected installed version: $($info.ProductVersion), expected $Expected" }
}
function Assert-Payload {
    foreach ($file in $files) {
        $expected = (Get-FileHash -LiteralPath (Join-Path $root "dist/$file") -Algorithm SHA256).Hash
        $actual = (Get-FileHash -LiteralPath (Join-Path $install $file) -Algorithm SHA256).Hash
        if ($actual -ne $expected) { throw "Upgraded payload mismatch: $file" }
    }
    if (-not (Test-Path -LiteralPath $shortcut -PathType Leaf)) { throw 'Upgrade left no Start menu shortcut.' }
}
function Assert-Data {
    if ((Get-FileHash -LiteralPath $sentinel -Algorithm SHA256).Hash -ne $hash) {
        throw 'Installer modified the synthetic profile data.'
    }
}
try {
    $url = "https://github.com/linzhelan/omp-studio-rust/releases/download/$($baseline.tag)/OMP-Studio-Windows-x64.msi"
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest -Uri $url -OutFile $oldMsi -TimeoutSec 180
    if ((Get-Item -LiteralPath $oldMsi).Length -ne [Int64]$baseline.size -or
        (Get-FileHash -LiteralPath $oldMsi -Algorithm SHA256).Hash.ToLowerInvariant() -ne $baseline.sha256) {
        throw 'Pinned previous installer checksum mismatch; never execute it.'
    }
    Invoke-Msi '/i' $oldMsi 'old-install.log' | Out-Null
    $oldInstalled = $true
    Assert-Version $baseline.version
    Write-Host "UPGRADE_SMOKE: installed verified previous version $($baseline.version)."

    # This directory did not exist when the fixture started. Preserve exactly
    # the synthetic data file across upgrade and uninstall; never open user data.
    New-Item -ItemType Directory -Path $data | Out-Null
    $ownData = $true
    '{"sessions":[],"fixture":"upgrade-preserves-local-data"}' |
        Set-Content -LiteralPath $sentinel -Encoding utf8NoBOM
    $hash = (Get-FileHash -LiteralPath $sentinel -Algorithm SHA256).Hash

    Invoke-Msi '/i' $newMsi 'upgrade.log' | Out-Null
    $newInstalled = $true
    Assert-Version $version
    Assert-Payload
    Assert-Data
    # The first product must actually be gone. A success code from removing
    # it would mean a side-by-side installation, not a MajorUpgrade.
    $oldResult = Invoke-Msi '/x' $oldMsi 'old-absence.log' @(0, 1605, 1614)
    $oldInstalled = $false
    if ($oldResult -eq 0) { throw 'Previous MSI remained registered after the upgrade.' }
    Assert-Version $version
    Assert-Payload
    Assert-Data
    Write-Host "UPGRADE_SMOKE: $($baseline.version) -> $version replaced previous MSI and preserved local profile."

    Invoke-Msi '/x' $newMsi 'new-uninstall.log' | Out-Null
    $newInstalled = $false
    foreach ($file in $files) {
        if (Test-Path -LiteralPath (Join-Path $install $file)) { throw "Uninstall left upgraded file $file" }
    }
    if (Test-Path -LiteralPath $shortcut) { throw 'Uninstall left upgraded shortcut.' }
    Assert-Data
    Write-Host 'UPGRADE_SMOKE: upgraded MSI uninstall preserved the synthetic profile.'
} finally {
    try {
        if ($newInstalled) { Invoke-Msi '/x' $newMsi 'cleanup-new.log' @(0, 1605, 1614) | Out-Null }
    } finally {
        try {
            if ($oldInstalled) { Invoke-Msi '/x' $oldMsi 'cleanup-old.log' @(0, 1605, 1614) | Out-Null }
        } finally {
            # Clean up only the exact synthetic file and its empty directory.
            if ($ownData) {
                Remove-Item -LiteralPath $sentinel -ErrorAction SilentlyContinue
                if ((Test-Path -LiteralPath $data -PathType Container) -and
                    @(Get-ChildItem -LiteralPath $data -Force).Count -eq 0) {
                    Remove-Item -LiteralPath $data
                }
            }
            Remove-Item -LiteralPath $temp -Recurse -Force
        }
    }
}
