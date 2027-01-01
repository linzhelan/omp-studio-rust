$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
Set-Location $projectRoot
# Do not touch existing output directories beyond the files we manage.
foreach ($directory in @('dist','release')) {
    if (Test-Path -LiteralPath $directory) {
        $item = Get-Item -LiteralPath $directory -Force
        if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Refusing non-directory or reparse-point output: $directory"
        }
    }
}
New-Item -ItemType Directory -Force dist,release | Out-Null
Copy-Item target/release/omp-studio.exe,LICENSE,LICENSE-OMP,LICENSE-SIMILAR,README.md dist/ -Force
$version = '19.9.2'
$size = [int64]394484480
$digest = '0fa3f975f36b6a82bdf4d5b5bb0dd9250e88934a2f599f7c180481d374735e04'
# Pinned official GitHub asset (the same bytes as the previously pinned Stencil build).
# No discovery API, moving latest tag, or unchecked provider fallback.
$download = "https://github.com/can1357/oh-my-pi/releases/download/v$version/omp-windows-x64.exe"
$runtime = Join-Path $projectRoot 'dist/omp.exe'
function Assert-PlainOutput([string]$Path) {
    if (Test-Path -LiteralPath $Path) {
        $item = Get-Item -LiteralPath $Path -Force
        if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
            throw "Refusing reparse-point output: $Path"
        }
    }
}
function Test-Runtime([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { return $false }
    Assert-PlainOutput $Path
    $file = Get-Item -LiteralPath $Path -Force
    if ($file.Length -ne $size) { return $false }
    return ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() -eq $digest)
}
Assert-PlainOutput $runtime
if (-not (Test-Runtime $runtime)) {
    $curl = Get-Command curl.exe -ErrorAction Stop
    $downloaded = $false
    for ($attempt = 1; $attempt -le 3; $attempt++) {
        # Never reuse a partial from another build or another asset.
        $partial = "$runtime.$([Guid]::NewGuid().ToString('N')).partial"
        try {
            & $curl.Source --fail --silent --show-error --location --max-redirs 5 --proto '=https' --proto-redir '=https' --connect-timeout 20 --max-time 600 --retry 1 --retry-delay 3 --output $partial $download
            if ($LASTEXITCODE -ne 0) { throw "Official OMP asset download failed (curl $LASTEXITCODE)" }
            if (-not (Test-Runtime $partial)) { throw 'OMP size or SHA-256 mismatch' }
            Assert-PlainOutput $runtime
            Move-Item -LiteralPath $partial -Destination $runtime -Force
            if (-not (Test-Runtime $runtime)) { throw 'OMP checksum mismatch after publication' }
            $downloaded = $true
            break
        } catch {
            if ($attempt -eq 3) { throw }
            Write-Warning "Official Runtime download attempt $attempt failed. Retrying pinned asset..."
            Start-Sleep -Seconds ($attempt * 3)
        } finally {
            Remove-Item -LiteralPath $partial -ErrorAction SilentlyContinue
        }
    }
    if (-not $downloaded) { throw 'Runtime download failed; no unverified fallback is permitted' }
}
# Pin and validate the runtime *before* executing it. Don't write an account or model profile.
if (-not (Test-Runtime $runtime)) { throw 'OMP checksum mismatch' }
& $runtime --version
if ($LASTEXITCODE -ne 0) { throw 'OMP failed to start' }
$archive = Join-Path $projectRoot 'release/OMP-Studio-Windows-x64.zip'
Compress-Archive -LiteralPath 'dist/omp-studio.exe','dist/omp.exe','dist/LICENSE','dist/LICENSE-OMP','dist/LICENSE-SIMILAR','dist/README.md' -DestinationPath $archive -Force
Write-Host "Portable archive: $archive"
