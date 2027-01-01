$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
Set-Location $projectRoot
# Do not touch existing output directories beyond the files we manage.
New-Item -ItemType Directory -Force dist,release | Out-Null
Copy-Item target/release/omp-studio.exe,LICENSE,LICENSE-OMP,LICENSE-SIMILAR,README.md dist/ -Force
$version = '19.9.2'
$digest = '0fa3f975f36b6a82bdf4d5b5bb0dd9250e88934a2f599f7c180481d374735e04'
$runtime = Join-Path $projectRoot 'dist/omp.exe'
function Test-Runtime([string]$Path) {
    return (Test-Path -LiteralPath $Path -PathType Leaf) -and
        ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() -eq $digest)
}
if (-not (Test-Runtime $runtime)) {
    $ProgressPreference = 'SilentlyContinue'
    $release = Invoke-RestMethod "https://build.stencil.so/api/products/omp/versions/$version/windows-x86_64"
    if ($release.build.version -ne $version -or $release.file.name -ne 'omp-windows-x64.exe') {
        throw 'Unexpected OMP release'
    }
    $download = [Uri]$release.download
    if ($download.Scheme -ne 'https') { throw 'Unexpected non-HTTPS Runtime download' }
    $partial = "$runtime.partial"
    $downloaded = $false
    try {
        for ($attempt = 1; $attempt -le 3; $attempt++) {
            try {
                Invoke-WebRequest -Uri $download.AbsoluteUri -OutFile $partial -TimeoutSec 180
                if (-not (Test-Runtime $partial)) { throw 'OMP checksum mismatch' }
                Move-Item -LiteralPath $partial -Destination $runtime -Force
                $downloaded = $true
                break
            } catch {
                Remove-Item -LiteralPath $partial -ErrorAction SilentlyContinue
                if ($attempt -eq 3) { throw }
                Write-Warning "Runtime download attempt $attempt failed. Retrying…"
                Start-Sleep -Seconds ($attempt * 3)
            }
        }
        if (-not $downloaded) { throw 'Runtime download failed' }
    } finally {
        Remove-Item -LiteralPath $partial -ErrorAction SilentlyContinue
    }
}
# Pin and validate the runtime *before* executing it. Don't write an account or model profile.
if (-not (Test-Runtime $runtime)) { throw 'OMP checksum mismatch' }
& $runtime --version
if ($LASTEXITCODE -ne 0) { throw 'OMP failed to start' }
$archive = Join-Path $projectRoot 'release/OMP-Studio-Windows-x64.zip'
Compress-Archive -LiteralPath 'dist/omp-studio.exe','dist/omp.exe','dist/LICENSE','dist/LICENSE-OMP','dist/LICENSE-SIMILAR','dist/README.md' -DestinationPath $archive -Force
Write-Host "Portable archive: $archive"
