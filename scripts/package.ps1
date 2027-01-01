$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target/release/omp-studio.exe,LICENSE,LICENSE-OMP,README.md dist/
$release = Invoke-RestMethod 'https://build.stencil.so/api/products/omp/versions/19.9.2/windows-x86_64'
if ($release.build.version -ne '19.9.2' -or $release.file.name -ne 'omp-windows-x64.exe') {
    throw 'Unexpected OMP release'
}
$ProgressPreference = 'SilentlyContinue'
Invoke-WebRequest -Uri $release.download -OutFile dist/omp.exe
# Digest from the signed 19.9.2 release manifest, not the download endpoint.
if ((Get-FileHash dist/omp.exe -Algorithm SHA256).Hash -ne '0fa3f975f36b6a82bdf4d5b5bb0dd9250e88934a2f599f7c180481d374735e04') {
    throw 'OMP checksum mismatch'
}
& ./dist/omp.exe --version
if ($LASTEXITCODE -ne 0) { throw 'OMP failed to start' }
