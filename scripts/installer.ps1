$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not (Test-Path 'dist/omp-studio.exe') -or -not (Test-Path 'dist/omp.exe')) { throw 'Run package.ps1 first' }
$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"' | Select-Object -First 1).Matches.Groups[1].Value
if (-not $version) { throw 'No numeric Cargo package version found' }
$paths = @()
if ($env:WIX) { $paths += Join-Path $env:WIX 'bin' }
$paths += Get-ChildItem "${env:ProgramFiles(x86)}\WiX Toolset v3*" -Directory -ErrorAction SilentlyContinue | ForEach-Object { Join-Path $_.FullName 'bin' }
$paths += (Get-Command candle.exe -ErrorAction SilentlyContinue | ForEach-Object { Split-Path $_.Source })
$wix = $paths | Where-Object { $_ -and (Test-Path (Join-Path $_ 'candle.exe')) -and (Test-Path (Join-Path $_ 'light.exe')) } | Select-Object -First 1
if (-not $wix) { throw 'WiX Toolset v3 is required for the Windows installer' }
New-Item -ItemType Directory -Force release,target/wix | Out-Null
& (Join-Path $wix 'candle.exe') -nologo -arch x64 "-dProductVersion=$version" "-dSourceDir=$(Join-Path $root 'dist')" -out target/wix/studio.wixobj scripts/installer.wxs
if ($LASTEXITCODE -ne 0) { throw 'WiX compilation failed' }
& (Join-Path $wix 'light.exe') -nologo -pdbout target/wix/studio.wixpdb -out release/OMP-Studio-Windows-x64.msi target/wix/studio.wixobj
if ($LASTEXITCODE -ne 0) { throw 'WiX linking failed' }
Write-Host 'Installer: release/OMP-Studio-Windows-x64.msi'
