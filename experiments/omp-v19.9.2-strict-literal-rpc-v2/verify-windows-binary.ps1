param(
  [Parameter(Mandatory=$true)][string]$Exe,
  [Parameter(Mandatory=$true)][string]$Evidence
)
$ErrorActionPreference = 'Stop'
$exePath = (Resolve-Path -LiteralPath $Exe).Path
$record = Get-Content -LiteralPath $Evidence -Raw | ConvertFrom-Json
if ((Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLowerInvariant() -ne $record.exeSha256) { throw 'Artifact checksum mismatch' }
if ($record.architecture -ne 'PE32+ x86-64' -or $record.patchMarkers -ne 26 -or $record.patchSha256 -ne 'bdc7c5e90d59da8866481b0fbe64fb0efeaf84e053cb93ff6bbc0f6fe6dc9e12') { throw 'Unexpected artifact evidence' }
$isolation = Join-Path $env:RUNNER_TEMP ("omp-vault-binary-fake-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $isolation | Out-Null
foreach ($part in @('home','agent','config','data','cache','temp','natives')) { New-Item -ItemType Directory -Path (Join-Path $isolation $part) | Out-Null }
function Invoke-Probe([string[]]$ArgumentList, [string]$InputText = '', [string]$ProfileName = 'agent') {
  $info = [System.Diagnostics.ProcessStartInfo]::new()
  $info.FileName = $exePath
  $info.WorkingDirectory = $isolation
  $info.UseShellExecute = $false
  $info.RedirectStandardOutput = $true
  $info.RedirectStandardError = $true
  $info.RedirectStandardInput = $true
  foreach ($arg in $ArgumentList) { $info.ArgumentList.Add($arg) }
  $info.Environment.Clear()
  foreach ($name in @('SystemRoot','WINDIR','ComSpec','PATHEXT')) {
    $value = [Environment]::GetEnvironmentVariable($name)
    if ($value) { $info.Environment[$name] = $value }
  }
  $info.Environment['PATH'] = "$env:SystemRoot\System32;$env:SystemRoot"
  $info.Environment['HOME'] = Join-Path $isolation 'home'
  $info.Environment['USERPROFILE'] = Join-Path $isolation 'home'
  $info.Environment['APPDATA'] = Join-Path $isolation 'config'
  $info.Environment['LOCALAPPDATA'] = Join-Path $isolation 'data'
  $info.Environment['XDG_CONFIG_HOME'] = Join-Path $isolation 'config'
  $info.Environment['XDG_DATA_HOME'] = Join-Path $isolation 'data'
  $info.Environment['XDG_CACHE_HOME'] = Join-Path $isolation 'cache'
  $info.Environment['TEMP'] = Join-Path $isolation 'temp'
  $info.Environment['TMP'] = Join-Path $isolation 'temp'
  $info.Environment['PI_CODING_AGENT_DIR'] = Join-Path $isolation $ProfileName
  $info.Environment['PI_NATIVES_DIR'] = Join-Path $isolation 'natives'
  $info.Environment['NODE_ENV'] = 'test'
  $info.Environment['BUN_ENV'] = 'test'
  $info.Environment['CI'] = '1'
  $process = [System.Diagnostics.Process]::Start($info)
  try {
    $outTask = $process.StandardOutput.ReadToEndAsync()
    $errTask = $process.StandardError.ReadToEndAsync()
    $process.StandardInput.Write($InputText)
    $process.StandardInput.Close()
    if (-not $process.WaitForExit(60000)) { $process.Kill($true); $process.WaitForExit(); throw 'Binary smoke timeout' }
    $out = $outTask.GetAwaiter().GetResult()
    $err = $errTask.GetAwaiter().GetResult()
    if ($out.Length -gt 1048576 -or $err.Length -gt 1048576) { throw 'Unexpected excessive output' }
    return @{ Code = $process.ExitCode; Stdout = $out; Stderr = $err }
  } finally { $process.Dispose() }
}
try {
  $status = Invoke-Probe -ArgumentList @('auth','studio-strict-status','--require-encryption')
  if ($status.Code -ne 1 -or ($status.Stdout | ConvertFrom-Json).status -ne 'profile_refused') { throw 'Expected closed no-marker status' }
  $version = Invoke-Probe -ArgumentList @('--version')
  if ($version.Code -ne 0 -or $version.Stdout -notmatch '19\.9\.2') { throw 'Patched PE did not run as OMP 19.9.2' }
  $fake = 'NOT-A-REAL-BUNDLED-WINDOWS-KEY-' + [Guid]::NewGuid().ToString('N')
  $inputText = @{ version = 1; credentials = @(@{ provider = 'fake-probe'; credential = @{ type = 'api_key'; key = $fake } }) } | ConvertTo-Json -Depth 5 -Compress
  $result = Invoke-Probe -ArgumentList @('auth','import','--require-encryption','-') -InputText $inputText
  if ($result.Code -ne 1 -or $result.Stderr -notmatch 'Existing OS-vault master key unavailable or changed') { throw 'Actual bundled auth command did not give the required no-vault refusal' }
  if ($result.Stdout.Contains($fake) -or $result.Stderr.Contains($fake)) { throw 'Fake credential echoed' }
  $bootstrap = Invoke-Probe -ArgumentList @('auth','bootstrap','--require-encryption') -ProfileName 'fresh-bootstrap-agent'
  if ($bootstrap.Code -ne 1 -or $bootstrap.Stderr -notmatch 'Existing OS-vault master key unavailable or changed') { throw 'Actual bundled bootstrap command did not refuse missing verified vault key' }
  if (Get-ChildItem -LiteralPath $isolation -Recurse -File -Filter 'agent.db' | Select-Object -First 1) { throw 'Strict no-vault command unexpectedly created an agent.db' }
  foreach ($file in Get-ChildItem -LiteralPath $isolation -Recurse -File) {
    # Large extracted official native addon bytes are already hash-verified
    # at build time. Examine every other created file for the synthetic key.
    if ($file.Length -le 67108864) {
      if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($file.FullName)).Contains($fake)) { throw 'Synthetic key appeared in smoke files' }
    }
  }
  Write-Output 'PASS: verified unsigned Windows PE runs; actual auth import and fresh bootstrap refuse no-vault in isolated test process, no agent.db, no synthetic key echo or residual.'
} finally { Remove-Item -LiteralPath $isolation -Recurse -Force -ErrorAction SilentlyContinue }
