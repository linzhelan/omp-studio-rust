param(
    [Parameter(Mandatory=$true)][int]$StudioPid,
    [Parameter(Mandatory=$true)][string]$FixtureRoot,
    [Parameter(Mandatory=$true)][string]$ReleaseFile,
    [Parameter(Mandatory=$true)][int]$FixturePort,
    [Parameter(Mandatory=$true)][string]$ProofDir,
    [switch]$SessionFlow,
    [switch]$DownloadFlow
)
$ErrorActionPreference='Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:RUNNER_OS -ne 'Windows' -or $env:STUDIO_DISPOSABLE_HOSTED_PROBE -ne '1') { throw 'Hosted synthetic GUI only' }
$temp=[IO.Path]::GetFullPath($env:RUNNER_TEMP).TrimEnd('\')+'\'
if (-not ([IO.Path]::GetFullPath($FixtureRoot).StartsWith($temp,[StringComparison]::OrdinalIgnoreCase)) -or
    -not ([IO.Path]::GetFullPath($ReleaseFile).StartsWith($temp,[StringComparison]::OrdinalIgnoreCase))) { throw 'Runner local paths required' }
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class StrictGuiNative {
 [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left,Top,Right,Bottom; }
 [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X,Y; }
 [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
 [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h,int n);
 [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h,IntPtr after,int x,int y,int w,int height,uint flags);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h,StringBuilder t,int n);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h,StringBuilder t,int n);
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint x,uint y,uint data,UIntPtr extra);
 [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h,uint code,IntPtr w,IntPtr l);
 [StructLayout(LayoutKind.Sequential)] public struct GUIINFO {
    public uint cbSize,flags; public IntPtr hwndActive,hwndFocus,hwndCapture,hwndMenuOwner,hwndMoveSize,hwndCaret; public RECT rcCaret;
 }
 public delegate bool EnumProc(IntPtr h,IntPtr data);
 [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr h,EnumProc callback,IntPtr param);
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc callback,IntPtr param);
 [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] public static extern bool GetGUIThreadInfo(uint threadId,ref GUIINFO info);
 [DllImport("user32.dll")] public static extern bool IsChild(IntPtr parent,IntPtr child);
 [DllImport("user32.dll")] public static extern IntPtr GetParent(IntPtr h);
 [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h,uint cmd);
 [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h,int id);
 [DllImport("user32.dll")] public static extern int GetDlgCtrlID(IntPtr h);
 [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW",CharSet=CharSet.Unicode)] public static extern IntPtr SendText(IntPtr h,uint msg,UIntPtr w,string value,uint flags,uint timeout,out UIntPtr result);
 [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW",CharSet=CharSet.Unicode)] public static extern IntPtr ReadText(IntPtr h,uint msg,UIntPtr w,StringBuilder value,uint flags,uint timeout,out UIntPtr result);
 [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW")] public static extern IntPtr SendControl(IntPtr h,uint msg,UIntPtr w,IntPtr l,uint flags,uint timeout,out UIntPtr result);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern short VkKeyScanW(char ch);
 [DllImport("user32.dll")] public static extern void keybd_event(byte vk,byte scan,uint flags,UIntPtr extra);
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
'@
[StrictGuiNative]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Path $ProofDir -Force | Out-Null
$statePath=Join-Path $FixtureRoot 'gui-state.json'
$controlDir=Join-Path $FixtureRoot 'gui-controls'
function Read-Json([string]$File) {
    if (Test-Path -LiteralPath $File) {
        try { return Get-Content -LiteralPath $File -Raw | ConvertFrom-Json } catch { return $null }
    }
    return $null
}
function Wait-Stage([string]$Stage,[int]$Timeout=90,[int]$Length=-1) {
    $until=(Get-Date).AddSeconds($Timeout)
    while ((Get-Date) -lt $until) {
        $v=Read-Json $statePath
        if ($DownloadFlow -and $Stage -eq 'session_verified') {
            $session=Read-Json (Join-Path $FixtureRoot 'gui-session-state.json')
            $file=switch ($session.phase) {
                'capture_empty_warning' { '13-actual-empty-output-warning.png' }
                'capture_write_review' { '14-actual-exact-write-review.png' }
                'capture_vault_loss' { '15-actual-vault-loss-refused.png' }
                'capture_v3_edit_review' { '16-actual-v3-edit-full-review.png' }
                'capture_v3_edit_result' { '17-actual-v3-edit-verified-result.png' }
                default { $null }
            }
            if ($file -and -not (Test-Path -LiteralPath (Join-Path $ProofDir $file))) {
                try { Capture $file; Write-Host "Captured native strict session state: $($session.phase)" } catch { Write-Host 'Optional native session screenshot unavailable' }
            }
        }
        if ($v -and $v.stage -eq $Stage -and ($Length -lt 0 -or $v.key_len -eq $Length)) {
            Write-Host "Observed native state: $Stage"
            return
        }
        $p=Get-Process -Id $StudioPid -ErrorAction SilentlyContinue
        if (-not $p) { throw "Studio test exited before state $Stage" }
        if ($v -and $v.stage -in @('install_failed','install_rejected','install_picker_failed','install_download_error','config_failed','config_preset_invalid','config_chooser_failed','session_failed')) {
            throw "Unexpected native state: $($v.stage)"
        }
        Start-Sleep -Milliseconds 150
    }
    throw "Timed out waiting for native state $Stage"
}
$script:lastMain=[IntPtr]::Zero
function Is-StudioWindow([IntPtr]$h){
    if ($h -eq 0 -or -not [StrictGuiNative]::IsWindow($h) -or -not [StrictGuiNative]::IsWindowVisible($h)){return $false}
    [uint32]$pidOfWindow=0
    [StrictGuiNative]::GetWindowThreadProcessId($h,[ref]$pidOfWindow)|Out-Null
    if ($pidOfWindow -ne $StudioPid){return $false}
    $class=[Text.StringBuilder]::new(256)
    [StrictGuiNative]::GetClassName($h,$class,256)|Out-Null
    if ($class.ToString() -eq '#32770'){return $false} # native modal, never main
    $rect=New-Object StrictGuiNative+RECT
    if (-not [StrictGuiNative]::GetClientRect($h,[ref]$rect)){return $false}
    return ($rect.Right-$rect.Left -ge 300 -and $rect.Bottom-$rect.Top -ge 250)
}
function Find-Main {
    $until=(Get-Date).AddSeconds(30)
    while ((Get-Date) -lt $until) {
        if (-not (Get-Process -Id $StudioPid -ErrorAction SilentlyContinue)){throw 'Native GUI process exited'}
        if (Is-StudioWindow $script:lastMain){return $script:lastMain}
        # MainWindowHandle is stale/may refer to a hidden small modal after
        # native file picker close. Enumerate actual owned visible windows.
        $script:strictTop=[Collections.Generic.List[IntPtr]]::new()
        $callback=[StrictGuiNative+EnumProc]{param($candidate,$unused)
            if (Is-StudioWindow $candidate){$script:strictTop.Add($candidate)}
            return $true
        }
        [StrictGuiNative]::EnumWindows($callback,[IntPtr]::Zero)|Out-Null
        if ($script:strictTop.Count -gt 0){
            $preferred=@($script:strictTop|Where-Object {
                $title=[Text.StringBuilder]::new(256)
                [StrictGuiNative]::GetWindowText($_,$title,256)|Out-Null
                $title.ToString().StartsWith('OMP Studio')
            })
            if ($preferred.Count -eq 1){$script:lastMain=$preferred[0];return $script:lastMain}
            if ($script:strictTop.Count -eq 1){$script:lastMain=$script:strictTop[0];return $script:lastMain}
        }
        Start-Sleep -Milliseconds 150
    }
    throw 'Owned visible native Studio window not found'
}

function Wait-OldStudioWindowClosed([IntPtr]$Old) {
    $until=(Get-Date).AddSeconds(10)
    while ((Get-Date) -lt $until) {
        if (-not (Is-StudioWindow $Old)) {
            $script:lastMain=[IntPtr]::Zero
            return
        }
        Start-Sleep -Milliseconds 120
    }
    throw 'Previous native Studio dialog did not close'
}
function Place-Main {
    $h=Find-Main
    [StrictGuiNative]::ShowWindow($h,9)|Out-Null
    [StrictGuiNative]::SetForegroundWindow($h)|Out-Null
    $client=New-Object StrictGuiNative+RECT;$outer=New-Object StrictGuiNative+RECT
    [StrictGuiNative]::GetClientRect($h,[ref]$client)|Out-Null
    [StrictGuiNative]::GetWindowRect($h,[ref]$outer)|Out-Null
    $work=[System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    $outerW=[Math]::Min(930,$work.Width-8)
    $outerH=[Math]::Min(718,$work.Height-8)
    [StrictGuiNative]::SetWindowPos($h,[IntPtr]::Zero,$work.Left,$work.Top,$outerW,$outerH,0x0014)|Out-Null
    Start-Sleep -Milliseconds 650
}
function Capture([string]$Name) {
    Start-Sleep -Milliseconds 450
    $h=Find-Main
    [StrictGuiNative]::SetForegroundWindow($h)|Out-Null
    Start-Sleep -Milliseconds 180
    $r=New-Object StrictGuiNative+RECT
    if (-not [StrictGuiNative]::GetClientRect($h,[ref]$r)) {throw 'Native screenshot client rect unavailable'}
    $origin=New-Object StrictGuiNative+POINT;$origin.X=0;$origin.Y=0
    if (-not [StrictGuiNative]::ClientToScreen($h,[ref]$origin)) {throw 'Native screenshot origin unavailable'}
    $width=$r.Right-$r.Left;$height=$r.Bottom-$r.Top
    if ($width -lt 300 -or $height -lt 250) {throw 'Native screenshot window too small'}
    $bm=[System.Drawing.Bitmap]::new($width,$height)
    try {
        $g=[System.Drawing.Graphics]::FromImage($bm)
        try {$g.CopyFromScreen($origin.X,$origin.Y,0,0,[System.Drawing.Size]::new($width,$height))} finally {$g.Dispose()}
        $bm.Save((Join-Path $ProofDir $Name),[System.Drawing.Imaging.ImageFormat]::Png)
    } finally {$bm.Dispose()}
}
function Click-Control([string]$Id,[string]$Stage) {
    $until=(Get-Date).AddSeconds(20)
    $control=Join-Path $controlDir ($Id+'.json')
    while ((Get-Date) -lt $until) {
        $v=Read-Json $control
        if ($v -and $v.stage -eq $Stage -and $v.id -eq $Id) {
            $h=Find-Main
            [StrictGuiNative]::SetForegroundWindow($h)|Out-Null
            $rect=New-Object StrictGuiNative+RECT
            [StrictGuiNative]::GetClientRect($h,[ref]$rect)|Out-Null
            if ($v.x -le 0 -or $v.x -ge $rect.Right -or $v.y -le 0 -or $v.y -ge $rect.Bottom) {
                # Only scroll the actual client, never click a hidden button.
                $center=New-Object StrictGuiNative+POINT;$center.X=[int]($rect.Right/2);$center.Y=[int]($rect.Bottom/2)
                [StrictGuiNative]::ClientToScreen($h,[ref]$center)|Out-Null
                [StrictGuiNative]::SetCursorPos($center.X,$center.Y)|Out-Null
                [StrictGuiNative]::mouse_event(0x0800,0,0,4294967056,[UIntPtr]::Zero)
                Start-Sleep -Milliseconds 350
                continue
            }
            $pt=New-Object StrictGuiNative+POINT;$pt.X=[int]$v.x;$pt.Y=[int]$v.y
            if (-not [StrictGuiNative]::ClientToScreen($h,[ref]$pt)) {throw 'Native control screen coordinates unavailable'}
            $working=[System.Windows.Forms.Screen]::FromHandle($h).WorkingArea
            # Never click a point hidden below the working area or owned by another window.
            if (-not $working.Contains($pt.X,$pt.Y) -or [StrictGuiNative]::GetForegroundWindow() -ne $h) {
                Place-Main
                Start-Sleep -Milliseconds 300
                continue
            }
            [StrictGuiNative]::SetCursorPos($pt.X,$pt.Y)|Out-Null
            Start-Sleep -Milliseconds 220
            [StrictGuiNative]::mouse_event(0x0002,0,0,0,[UIntPtr]::Zero)
            Start-Sleep -Milliseconds 70
            [StrictGuiNative]::mouse_event(0x0004,0,0,0,[UIntPtr]::Zero)
            Start-Sleep -Milliseconds 350
            Write-Host "Clicked native control: $Id"
            return
        }
        Start-Sleep -Milliseconds 150
    }
    throw "Native rendered control unavailable: $Id in $Stage"
}
function Get-ControlClass([IntPtr]$h){
    if ($h -eq 0){return ''}
    $buffer=[Text.StringBuilder]::new(256)
    [StrictGuiNative]::GetClassName($h,$buffer,256)|Out-Null
    return $buffer.ToString()
}
function Read-ControlText([IntPtr]$h){
    $buffer=[Text.StringBuilder]::new(4096);$result=[UIntPtr]::Zero
    $sent=[StrictGuiNative]::ReadText($h,0x000D,[UIntPtr]4096,$buffer,2,3000,[ref]$result)
    if ($sent -eq 0){return ''}
    return $buffer.ToString()
}
function Get-Children([IntPtr]$h){
    $script:strictChildren=[Collections.Generic.List[IntPtr]]::new()
    $callback=[StrictGuiNative+EnumProc]{param($child,$unused)
        $script:strictChildren.Add($child)
        return $true
    }
    [StrictGuiNative]::EnumChildWindows($h,$callback,[IntPtr]::Zero)|Out-Null
    return $script:strictChildren.ToArray()
}
# Native keyboard events, not clipboard or SendKeys. The actual masked GPUI
# field receives one key-down/character at a time from this test-only desktop.
function Press-Key([byte]$Vk) {
    [StrictGuiNative]::keybd_event($Vk,0,0,[UIntPtr]::Zero)
    Start-Sleep -Milliseconds 25
    [StrictGuiNative]::keybd_event($Vk,0,2,[UIntPtr]::Zero)
}
function Press-Ctrl([byte]$Vk) {
    [StrictGuiNative]::keybd_event(0x11,0,0,[UIntPtr]::Zero)
    try { Press-Key $Vk } finally {
        [StrictGuiNative]::keybd_event(0x11,0,2,[UIntPtr]::Zero)
    }
}
function Send-TestAscii([string]$Text) {
    foreach ($ch in $Text.ToCharArray()) {
        $mapped=[StrictGuiNative]::VkKeyScanW($ch)
        if ($mapped -eq -1 -or (($mapped -shr 8) -band 0xFE) -ne 0) {
            throw 'Unexpected synthetic ASCII keyboard mapping'
        }
        $shift=((($mapped -shr 8) -band 1) -eq 1)
        if ($shift){[StrictGuiNative]::keybd_event(0x10,0,0,[UIntPtr]::Zero)}
        try { Press-Key ([byte]($mapped -band 0xFF)) } finally {
            if ($shift){[StrictGuiNative]::keybd_event(0x10,0,2,[UIntPtr]::Zero)}
        }
        Start-Sleep -Milliseconds 25
    }
}
function Choose-Exact-File([IntPtr]$h) {
    $until=(Get-Date).AddSeconds(35)
    while ((Get-Date) -lt $until) {
        $dialog=[StrictGuiNative]::GetForegroundWindow()
        if ($dialog -ne 0 -and $dialog -ne $h -and (Get-ControlClass $dialog) -eq '#32770') {
            [uint32]$ownerPid=0
            $threadId=[StrictGuiNative]::GetWindowThreadProcessId($dialog,[ref]$ownerPid)
            $owner=[StrictGuiNative]::GetWindow($dialog,4)
            $children=@(Get-Children $dialog)
            # The customized actual native Open caption verifies that this is
            # Studio's requested file chooser, not an unrelated desktop dialog.
            $expected='选择已从固定实验发行下载的 OMP EXE'
            $open=[StrictGuiNative]::GetDlgItem($dialog,1)
            if ($open -eq 0 -or (Read-ControlText $open) -ne $expected) {
                $open=@($children|Where-Object {(Get-ControlClass $_) -eq 'Button' -and (Read-ControlText $_) -eq $expected})|Select-Object -First 1
            }
            if (-not $open -or ($ownerPid -ne $StudioPid -and $owner -ne $h)) {Start-Sleep -Milliseconds 200;continue;}
            # Focused filename Edit is visible in the actual native dialog.
            # Resolve the Edit through the real window tree, not SendKeys
            # delivery into a modal parent. The path is not a credential.
            $info=New-Object StrictGuiNative+GUIINFO
            $info.cbSize=[uint32][Runtime.InteropServices.Marshal]::SizeOf([type][StrictGuiNative+GUIINFO])
            $edit=[IntPtr]::Zero
            if ([StrictGuiNative]::GetGUIThreadInfo($threadId,[ref]$info) -and
                [StrictGuiNative]::IsChild($dialog,$info.hwndFocus) -and
                (Get-ControlClass $info.hwndFocus) -eq 'Edit') {
                $edit=$info.hwndFocus
            }
            if ($edit -eq 0) {
                $candidate=@($children|Where-Object {
                    (Get-ControlClass $_) -eq 'Edit' -and
                    ((Get-ControlClass ([StrictGuiNative]::GetParent($_))) -match 'ComboBox' -or
                     [StrictGuiNative]::GetDlgCtrlID($_) -in @(1148,1152))
                })
                if ($candidate.Count -eq 1){$edit=$candidate[0]}
            }
            if ($edit -eq 0){throw 'Expected native filename edit not identified'}
            [StrictGuiNative]::SetForegroundWindow($dialog)|Out-Null
            $res=[UIntPtr]::Zero
            if ([StrictGuiNative]::SendText($edit,0x000C,[UIntPtr]::Zero,$ReleaseFile,2,5000,[ref]$res) -eq 0 -or
                (Read-ControlText $edit) -ne $ReleaseFile) {
                throw 'Native filename edit did not accept exact local path'
            }
            Write-Host 'Actual system file picker accepted exact released file path'
            $res=[UIntPtr]::Zero
            if ([StrictGuiNative]::SendControl($open,0x00F5,[UIntPtr]::Zero,[IntPtr]::Zero,2,5000,[ref]$res) -eq 0) {
                throw 'Native Open control click not delivered'
            }
            return
        }
        Start-Sleep -Milliseconds 200
    }
    throw 'Expected owned native file picker not displayed'
}

try {
    Wait-Stage 'install_initial'
    Place-Main
    Capture '01-v3-install-entry.png'
    Click-Control 'strict-check-installed' 'install_initial'
    Wait-Stage 'install_missing'
    Capture '02-v3-install-missing.png'
    if ($DownloadFlow) {
        Click-Control 'strict-download' 'install_missing'
        Wait-Stage 'install_download_ready' 420
        $studioPath=Join-Path $FixtureRoot 'studio'
        if ((Test-Path -LiteralPath (Join-Path $studioPath 'strict-managed-v3')) -or
            (Test-Path -LiteralPath (Join-Path $studioPath 'strict-managed-v2'))) {
            throw 'Download created a managed scope before explicit install confirmation'
        }
        $receiptDirs=@(Get-ChildItem -LiteralPath $studioPath -Directory -Filter '.strict-download-*')
        if ($receiptDirs.Count -ne 1 -or ($receiptDirs[0].Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Expected one owned plain download staging directory'
        }
        $receiptPath=Join-Path $receiptDirs[0].FullName 'runtime.download'
        $receipt=Get-Item -LiteralPath $receiptPath
        if ($receipt.Length -ne 394761216 -or ($receipt.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            (Get-FileHash -Algorithm SHA256 -LiteralPath $receiptPath).Hash.ToLowerInvariant() -ne '043b83e2563972deb9106b0ab364f3c0f239de2589901e51ef8b7dcfef7220ae') {
            throw 'Independent native download receipt SHA/size mismatch'
        }
        $configControl=Read-Json (Join-Path $controlDir 'strict-configure-after-install.json')
        if ($configControl -and $configControl.stage -eq 'install_download_ready') {
            throw 'Configuration or launch control exposed before separate install'
        }
        Write-Host 'Native v3 download receipt hash verified before separate install'
        Capture '03-v3-download-verified-not-installed.png'
        Click-Control 'strict-download-install' 'install_download_ready'
    } else {
        # User-controlled local verified file path remains an alternative.
        # A failed direct download never selects or installs it automatically.
        $installWindow=Find-Main
        Click-Control 'strict-select-local' 'install_missing'
        Choose-Exact-File $installWindow
        Wait-Stage 'install_review'
        Capture '03-v3-explicit-install-review.png'
        Click-Control 'strict-install-confirm' 'install_review'
    }
    Wait-Stage 'install_verified' 120
    if ($DownloadFlow -and (@(Get-ChildItem -LiteralPath (Join-Path $FixtureRoot 'studio') -Directory -Filter '.strict-download-*').Count -ne 0)) {
        throw 'Owned download staging not cleaned after confirmed install'
    }
    Capture '04-v3-install-verified.png'
    if (Test-Path -LiteralPath (Join-Path $FixtureRoot 'studio\strict-managed-v2')) {throw 'v3 fixture created v2 managed scope'}
    $oldInstallWindow=Find-Main
    Click-Control 'strict-configure-after-install' 'install_verified'
    Wait-Stage 'config_form'
    Wait-OldStudioWindowClosed $oldInstallWindow
    Place-Main
    Capture '05-route.png'
    Click-Control 'strict-review' 'config_form'
    Wait-Stage 'config_review'
    Capture '06-route-review.png'
    Click-Control 'strict-preflight' 'config_review'
    Wait-Stage 'config_bootstrap' 120
    Capture '07-pinned-plan.png'
    Click-Control 'strict-create' 'config_bootstrap'
    Wait-Stage 'config_import_review' 120
    Capture '08-actual-vault-preflight.png'
    if (Test-Path (Join-Path $controlDir 'strict-masked-entry.json')) {throw 'Masked field rendered before separate status review'}
    Click-Control 'strict-entry-consent' 'config_import_review'
    Wait-Stage 'config_key_entry' 30 0
    Capture '09-empty-mask.png'
    Click-Control 'strict-masked-entry' 'config_key_entry'
    # This is a disposable runner clipboard and a deliberately nonsecret
    # sentinel. The fake test key is typed only via native keyboard events.
    [System.Windows.Forms.Clipboard]::SetText('strict-gui-clipboard-sentinel')
    Press-Ctrl 0x56
    Wait-Stage 'config_key_entry' 10 0
    $synthetic='synthetic-bundled-adapter-key-not-real'
    Send-TestAscii $synthetic
    Wait-Stage 'config_key_entry' 30 $synthetic.Length
    Press-Ctrl 0x43
    Press-Ctrl 0x5A
    if ([System.Windows.Forms.Clipboard]::GetText() -ne 'strict-gui-clipboard-sentinel') {throw 'Masked editor changed test clipboard'}
    Wait-Stage 'config_key_entry' 10 $synthetic.Length
    Capture '10-actual-masked-key.png'
    Click-Control 'strict-submit' 'config_key_entry'
    Wait-Stage 'config_complete' 120
    Capture '11-actual-encrypted-import.png'
    if ($DownloadFlow) {
        $profiles=@(Get-ChildItem -LiteralPath (Join-Path $FixtureRoot 'studio\strict-managed-v3\profiles') -Directory)
        if ($profiles.Count -ne 1 -or $profiles[0].Name -notmatch '^[a-f0-9]{64}$') {throw 'Unexpected dedicated profile identity'}
        Click-Control 'strict-copy-profile' 'config_complete'
        $copyUntil=(Get-Date).AddSeconds(3)
        $copied=$false
        while ((Get-Date) -lt $copyUntil) {
            try { if ([System.Windows.Forms.Clipboard]::GetText() -eq $profiles[0].Name) { $copied=$true; break } } catch {}
            Start-Sleep -Milliseconds 120
        }
        if (-not $copied) {throw 'Public profile ID copy mismatch'}
    }
    if ($SessionFlow) {
        # Reopen via mode-specific protected metadata chooser; no key re-entry.
        Click-Control 'strict-reopen' 'config_complete'
        Wait-Stage 'config_form'
        Click-Control 'strict-browse-profiles' 'config_form'
        Wait-Stage 'config_chooser_list' 60
        Capture '18-v3-mode-specific-chooser.png'
        Click-Control 'strict-profile-pick-0' 'config_chooser_list'
        Wait-Stage 'config_review' 60
        Capture '19-v3-chosen-route-review.png'
        Click-Control 'strict-preflight' 'config_review'
        Wait-Stage 'config_import_review' 120
        Capture '20-v3-open-existing-no-key.png'
        $oldConfigWindow=Find-Main
        Click-Control 'strict-launch-existing-session' 'config_import_review'
        Wait-Stage 'session_window_open' 60
        Wait-OldStudioWindowClosed $oldConfigWindow
        try { Capture '12-actual-native-strict-session.png' } catch {}
        # Exact native session proof performs actual reviewed HWND button
        # interactions and composer Enter, read/deny/write/loss rules; it
        # records result then normally closes its independent session window.
        Wait-Stage 'session_verified' 520
        Write-Host 'ACTUAL WINDOWS GUI SESSION FLOW VERIFIED'
        return
    }
    Click-Control 'strict-reopen' 'config_complete'
    Wait-Stage 'config_form'
    Capture '12-explicit-existing-profile.png'
    # Explicitly revoke only the wrapper-owned synthetic OS vault slot,
    # using its loopback fixture control endpoint. Never touch user keychain.
    $revoked=Invoke-WebRequest -UseBasicParsing -NoProxy -Method Post -Uri "http://127.0.0.1:$FixturePort/fixture/revoke"
    if ($revoked.StatusCode -ne 200) {throw 'Fixture vault loss failed'}
    Click-Control 'strict-review' 'config_form'
    Wait-Stage 'config_review'
    Click-Control 'strict-preflight' 'config_review'
    Wait-Stage 'config_vault_denied' 120
    $m=Read-Json (Join-Path $controlDir 'strict-masked-entry.json')
    if ($m -and $m.stage -eq 'config_vault_denied') {throw 'Masked control exposed after vault loss'}
    Capture '13-vault-loss-no-key.png'
    $h=Find-Main
    [StrictGuiNative]::PostMessage($h,0x0010,[IntPtr]::Zero,[IntPtr]::Zero)|Out-Null
    Write-Host 'ACTUAL WINDOWS GUI CLICK FLOW VERIFIED'
} catch {
    try {Capture 'failure.png'} catch {}
    throw
}
