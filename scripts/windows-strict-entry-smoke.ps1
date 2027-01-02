# Disposable GitHub-hosted native smoke of the packaged NON-TEST executable.
# ExpectedGate asserts visible behavior only. Never enables a gate, installs,
# downloads, configures a model, starts a strict session, or enters a key.
param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string]$OutputDir,
    [ValidateSet('Disabled','Enabled')][string]$ExpectedGate='Disabled',
    [string]$TemplateDir=(Join-Path $PSScriptRoot 'windows-strict-entry-fixtures'),
    [switch]$DiscoveryOnly,
    [switch]$V3Review
)
$ErrorActionPreference='Stop'; Set-StrictMode -Version Latest
if($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows'){throw 'Disposable GitHub-hosted Windows runner required'}
$exe=(Resolve-Path -LiteralPath $Executable).Path
$exeItem=Get-Item -LiteralPath $exe
if($exeItem.Name -ne 'omp-studio.exe' -or ($exeItem.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Expected plain packaged omp-studio.exe'}
$bundle=Split-Path -Parent $exe
$runtime=Join-Path $bundle 'omp.exe'
$runtimeItem=Get-Item -LiteralPath $runtime
if($runtimeItem.PSIsContainer -or ($runtimeItem.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Expected plain bundled Runtime'}
$runtimeSha=(Get-FileHash -LiteralPath $runtime -Algorithm SHA256).Hash
$root=Join-Path (Resolve-Path -LiteralPath $env:RUNNER_TEMP).Path ('omp-native-strict-entry-'+[Guid]::NewGuid().ToString('N'))
$output=[IO.Path]::GetFullPath($OutputDir)
New-Item -ItemType Directory -Path $root,$output -Force|Out-Null
$studio=Join-Path $root 'studio';$agent=Join-Path $root 'agent';$project=Join-Path $root 'project'
$profileHome=Join-Path $root 'home';$appdata=Join-Path $root 'appdata';$local=Join-Path $root 'local';$temp=Join-Path $root 'temp'
New-Item -ItemType Directory -Path $studio,$agent,$project,$profileHome,$appdata,$local,$temp|Out-Null
$fixture=Join-Path $project 'fixture.txt';[IO.File]::WriteAllText($fixture,'synthetic local project only')
$fixtureSha=(Get-FileHash -LiteralPath $fixture -Algorithm SHA256).Hash
@{projects=@($project);last_project=$project;sessions=@();restore_session_on_startup=$false;readonly=$true;onboarding_dismissed=$true;model='';runtime='';update_watch=@{enabled=$false};layout=@{left_collapsed=$true;terminal_visible=$false;right_visible=$false}}|ConvertTo-Json -Depth 8|Set-Content -LiteralPath (Join-Path $studio 'studio.json') -Encoding utf8NoBOM

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Collections.Generic;
using System.Net;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
public static class StrictEntryNative {
 [StructLayout(LayoutKind.Sequential)] public struct Rect {public int Left,Top,Right,Bottom;}
 [StructLayout(LayoutKind.Sequential)] public struct Point {public int X,Y;}
 delegate bool EnumProc(IntPtr hwnd,IntPtr p);
 [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb,IntPtr p);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
 [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd,int n);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd,out Rect r);
 [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr hwnd,int attribute,out Rect r,int size);
 [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd,out Rect r);
 [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd,ref Point p);
 [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd,out uint pid);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr hwnd,StringBuilder b,int size);
 [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int w,int h,uint flags);
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint flags,uint dx,uint dy,uint data,UIntPtr extra);
 [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hwnd,uint msg,UIntPtr wp,IntPtr lp);
 // Pinned Bun v1.5.0 Windows SecretsWindows.cpp uses service + "/" + name.
 // Count only the two exact owned OMP target prefixes. Never dereference
 // credential structures, blobs, or enumerate unrelated targets.
 [DllImport("advapi32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern bool CredEnumerateW(string filter,uint flags,out uint count,out IntPtr records);
 [DllImport("advapi32.dll")] static extern void CredFree(IntPtr records);
 public static uint ScopedVaultCount(string filter){
   if(filter!="sh.omp.studio.strict/profile-v2:*"&&filter!="sh.omp.agent/credential-key*")throw new ArgumentException("Unapproved Credential Manager filter");
   uint count;IntPtr records;
   bool ok=CredEnumerateW(filter,0,out count,out records);
   if(!ok){int e=Marshal.GetLastWin32Error();if(e==1168)return 0;throw new System.ComponentModel.Win32Exception(e,"Scoped vault target count failed");}
   try{return count;}finally{if(records!=IntPtr.Zero)CredFree(records);}
 }
 public static uint Owner(IntPtr h){uint pid;GetWindowThreadProcessId(h,out pid);return pid;}
 public static string Title(IntPtr h){var b=new StringBuilder(1024);GetWindowTextW(h,b,b.Capacity);return b.ToString();}
 public static IntPtr[] Windows(uint p,string title){var list=new List<IntPtr>();EnumWindows((h,q)=>{if(IsWindowVisible(h)&&Owner(h)==p&&Title(h)==title)list.Add(h);return true;},IntPtr.Zero);return list.ToArray();}

 // Bounded visual matching of actual reviewed screen crops, no native
 // app code injection or assumed coordinates. One unique label only.
 static int Lum(byte[] a,int p){return (29*a[p]+150*a[p+1]+77*a[p+2])>>8;}
 public static int[] Match(byte[] image,int iw,int ih,int stride,byte[] tpl,int tw,int th,int ts,int minX,int maxX){
   if(tw<20||th<8||tw>400||th>80||iw<tw||ih<th)return null;
   var samples=new List<int[]>();
   var dark=new List<int[]>();
   for(int y=0;y<th;y+=2)for(int x=0;x<tw;x+=2){
     int v=Lum(tpl,y*ts+x*4);var q=new[]{x,y,v};samples.Add(q);if(v<165)dark.Add(q);
   }
   if(dark.Count<16)return null;
   var anchors=new List<int[]>();
   for(int i=0;i<12;i++)anchors.Add(dark[(i*(dark.Count-1))/11]);
   double best=100000,second=100000;int bx=-1,by=-1;
   var hits=new List<double[]>();
   int upperX=Math.Min(iw-tw,maxX-tw), upperY=ih-th-5;
   for(int y=30;y<=upperY;y++)for(int x=Math.Max(0,minX);x<=upperX;x++){
     int fail=0;foreach(var q in anchors){if(Math.Abs(Lum(image,(y+q[1])*stride+(x+q[0])*4)-q[2])>38&&++fail>2)break;}
     if(fail>2)continue;
     long diff=0;int darkMatches=0;int weight=0;
     foreach(var q in samples){int d=Math.Abs(Lum(image,(y+q[1])*stride+(x+q[0])*4)-q[2]);int w=q[2]<165?3:1;diff+=d*w;weight+=w;if(q[2]<165&&d<=32)darkMatches++;}
     if(darkMatches<dark.Count*.94)continue;
     double score=(double)diff/weight;
     if(score>8.0)continue;
     hits.Add(new[]{score,(double)x,(double)y});
     if(hits.Count>100)return null; // ambiguous or unsuitable crop
     if(score<best){best=score;bx=x;by=y;}
   }
   if(bx<0)return null;
   foreach(var h in hits){if(Math.Abs(h[1]-bx)>3||Math.Abs(h[2]-by)>3)second=Math.Min(second,h[0]);}
   if(second<best+1.5)return null;
   return new[]{bx+tw/2,by+th/2};
 }

 public sealed class ProxyProbe:IDisposable {
   readonly TcpListener listener;readonly Thread thread;int count;volatile bool stop;
   public ProxyProbe(){listener=new TcpListener(IPAddress.Loopback,0);listener.Start();thread=new Thread(Run);thread.IsBackground=true;thread.Start();}
   void Run(){while(!stop){try{using(var c=listener.AcceptTcpClient()){Interlocked.Increment(ref count);}}catch{if(stop)return;}}}
   public int Port{get{return ((IPEndPoint)listener.LocalEndpoint).Port;}}
   public int Count{get{return Volatile.Read(ref count);}}
   public void Dispose(){stop=true;listener.Stop();thread.Join(1000);}
 }
}
'@
function Assert-Owned([IntPtr]$Handle,[int]$AppId,[string]$Title,[switch]$Foreground){
    if($Handle -eq [IntPtr]::Zero -or -not [StrictEntryNative]::IsWindowVisible($Handle) -or [StrictEntryNative]::Owner($Handle) -ne $AppId -or [StrictEntryNative]::Title($Handle) -cne $Title){throw 'Expected process-owned visible native HWND/title'}
    if($Foreground -and [StrictEntryNative]::GetForegroundWindow() -ne $Handle){throw 'Refusing UI input/capture outside foreground owned window'}
}
function Wait-Window([Diagnostics.Process]$Process,[string]$Title,[int]$Seconds=25){
    $end=[DateTime]::UtcNow.AddSeconds($Seconds)
    do{
        $Process.Refresh();if($Process.HasExited){throw "App exited before $Title"}
        $list=@([StrictEntryNative]::Windows([uint32]$Process.Id,$Title))
        if($list.Count -eq 1){return [IntPtr]$list[0]};if($list.Count -gt 1){throw 'Ambiguous native windows'}
        Start-Sleep -Milliseconds 150
    }while([DateTime]::UtcNow -lt $end)
    throw "Native window not observed: $Title"
}
function Focus-Owned([IntPtr]$Handle,[int]$AppId,[string]$Title){
    Assert-Owned $Handle $AppId $Title
    [void][StrictEntryNative]::ShowWindow($Handle,5);[void][StrictEntryNative]::SetForegroundWindow($Handle)
    Start-Sleep -Milliseconds 200
    if([StrictEntryNative]::GetForegroundWindow() -ne $Handle){$ws=New-Object -ComObject WScript.Shell;[void]$ws.AppActivate($AppId);[void][StrictEntryNative]::SetForegroundWindow($Handle);Start-Sleep -Milliseconds 250}
    Assert-Owned $Handle $AppId $Title -Foreground
}
function Bounds([IntPtr]$Handle){
    $r=New-Object StrictEntryNative+Rect
    if(-not [StrictEntryNative]::GetWindowRect($Handle,[ref]$r)){throw 'Native bounds unavailable'}
    return $r
}
function Visible-Bounds([IntPtr]$Handle){
    $raw=Bounds $Handle
    $r=New-Object StrictEntryNative+Rect
    if([StrictEntryNative]::DwmGetWindowAttribute($Handle,9,[ref]$r,16) -ne 0){
        $client=New-Object StrictEntryNative+Rect;$point=New-Object StrictEntryNative+Point
        if(-not [StrictEntryNative]::GetClientRect($Handle,[ref]$client) -or -not [StrictEntryNative]::ClientToScreen($Handle,[ref]$point)){throw 'Visible client bounds unavailable'}
        $r.Left=$point.X;$r.Top=$point.Y;$r.Right=$point.X+$client.Right;$r.Bottom=$point.Y+$client.Bottom
    }
    if($r.Left -lt $raw.Left -or $r.Top -lt $raw.Top -or $r.Right -gt $raw.Right -or $r.Bottom -gt $raw.Bottom -or $r.Right -le $r.Left -or $r.Bottom -le $r.Top){throw 'Visible frame bounds outside own captured window'}
    return $r
}
function In-Client([IntPtr]$Handle,[int]$X,[int]$Y){
    $r=New-Object StrictEntryNative+Rect;$p=New-Object StrictEntryNative+Point
    if(-not [StrictEntryNative]::GetClientRect($Handle,[ref]$r) -or -not [StrictEntryNative]::ClientToScreen($Handle,[ref]$p)){return $false}
    return $X -ge $p.X -and $X -lt ($p.X+$r.Right) -and $Y -ge $p.Y -and $Y -lt ($p.Y+$r.Bottom)
}
function Click-Image([IntPtr]$Handle,[int]$AppId,[string]$Title,[object]$Point){
    Assert-Owned $Handle $AppId $Title -Foreground
    $r=Visible-Bounds $Handle;$x=[int]($r.Left+$Point.x);$y=[int]($r.Top+$Point.y)
    if(-not (In-Client $Handle $x $y)){throw 'Refusing click outside owned client area'}
    if(-not [StrictEntryNative]::SetCursorPos($x,$y)){throw 'Cursor move failed'}
    Start-Sleep -Milliseconds 80;Assert-Owned $Handle $AppId $Title -Foreground
    [StrictEntryNative]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    [StrictEntryNative]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
}
function Scroll-Owned([IntPtr]$Handle,[int]$AppId,[string]$Title,[int]$Delta){
    Assert-Owned $Handle $AppId $Title -Foreground
    $r=Bounds $Handle;$x=[int]($r.Left+($r.Right-$r.Left)*.8);$y=[int]($r.Top+($r.Bottom-$r.Top)*.65)
    if(-not (In-Client $Handle $x $y) -or -not [StrictEntryNative]::SetCursorPos($x,$y)){throw 'Scroll point not in owned client'}
    [StrictEntryNative]::mouse_event(0x0800,0,0,[BitConverter]::ToUInt32([BitConverter]::GetBytes($Delta),0),[UIntPtr]::Zero)
    Start-Sleep -Milliseconds 350
    if(In-Client $Handle ($r.Left+20) ($r.Top+85)){[void][StrictEntryNative]::SetCursorPos($r.Left+20,$r.Top+85)}
}
function Scroll-Nav([IntPtr]$Handle,[int]$AppId,[string]$Title){
    Assert-Owned $Handle $AppId $Title -Foreground
    $r=Bounds $Handle
    # Observed real collapsed-sidebar desktop: category list x92..255,
    # y105..684 on 1012x708. Scroll only this left pane, never click
    # an unverified label. Coordinate is inside owned client area.
    $x=$r.Left+164;$y=$r.Bottom-88
    if(-not (In-Client $Handle $x $y) -or -not [StrictEntryNative]::SetCursorPos($x,$y)){throw 'Left nav scroll not in owned client'}
    [StrictEntryNative]::mouse_event(0x0800,0,0,[BitConverter]::ToUInt32([BitConverter]::GetBytes([int]-360),0),[UIntPtr]::Zero)
    Start-Sleep -Milliseconds 300
    [void][StrictEntryNative]::SetCursorPos($r.Left+20,$r.Top+85)
}
function Fit-OwnedDialog([IntPtr]$Handle,[int]$AppId,[string]$Title){
    # The independent native window may initially be centered using the full
    # monitor, rather than its working area. Keep the actual owned window
    # wholly inside the working area (including invisible resize borders).
    Assert-Owned $Handle $AppId $Title -Foreground
    $work=[Windows.Forms.Screen]::FromHandle($Handle).WorkingArea
    $raw=Bounds $Handle
    $w=[Math]::Min(($raw.Right-$raw.Left),($work.Width-12))
    $h=[Math]::Min(($raw.Bottom-$raw.Top),($work.Height-12))
    if($w -lt 480 -or $h -lt 400){throw 'Hosted desktop too small for strict entry dialog'}
    $x=$work.X+[int](($work.Width-$w)/2)
    $y=$work.Y+[int](($work.Height-$h)/2)
    Write-Host "STRICT_ENTRY: owned dialog initial bounds=$($raw.Left),$($raw.Top),$($raw.Right),$($raw.Bottom); work=$($work.X),$($work.Y),$($work.Width),$($work.Height)"
    if(-not [StrictEntryNative]::SetWindowPos($Handle,[IntPtr]::Zero,$x,$y,$w,$h,0x4014)){throw 'Native owned dialog reposition failed'}
    Start-Sleep -Milliseconds 750
    Focus-Owned $Handle $AppId $Title
    $raw=Bounds $Handle
    $work=[Windows.Forms.Screen]::FromHandle($Handle).WorkingArea
    if($raw.Left -lt $work.Left -or $raw.Top -lt $work.Top -or $raw.Right -gt $work.Right -or $raw.Bottom -gt $work.Bottom){throw "Owned dialog cannot fit hosted working area: $($raw.Left),$($raw.Top),$($raw.Right),$($raw.Bottom)"}
    Write-Host "STRICT_ENTRY: owned dialog fitted bounds=$($raw.Left),$($raw.Top),$($raw.Right),$($raw.Bottom)"
}
function Capture-Owned([IntPtr]$Handle,[int]$AppId,[string]$Title,[string]$Name){
    Assert-Owned $Handle $AppId $Title -Foreground
    $dest=Join-Path $output ($Name+'.png');$rawFile=Join-Path $temp ($Name+'-raw.png');if(Test-Path -LiteralPath $dest){throw 'Screenshot already exists'}
    $raw=Bounds $Handle;$visible=Visible-Bounds $Handle
    $info=[Diagnostics.ProcessStartInfo]::new();$info.FileName=(Get-Command pwsh.exe).Source;$info.UseShellExecute=$false;$info.CreateNoWindow=$true
    foreach($a in @('-NoProfile','-NonInteractive','-File',(Join-Path $PSScriptRoot 'windows-ui-capture.ps1'),'-HandleValue',$Handle.ToInt64().ToString(),'-Destination',$rawFile)){$info.ArgumentList.Add($a)}
    $p=[Diagnostics.Process]::Start($info)
    try{if(-not $p.WaitForExit(12000)){$p.Kill($true);throw 'Screenshot timed out'};if($p.ExitCode -ne 0 -or -not(Test-Path -LiteralPath $rawFile)){throw "Screenshot $Name unavailable: $($p.ExitCode); raw bounds=$($raw.Left),$($raw.Top),$($raw.Right),$($raw.Bottom)"}}finally{$p.Dispose()}
    Assert-Owned $Handle $AppId $Title -Foreground
    $after=Bounds $Handle
    if($after.Left -ne $raw.Left -or $after.Top -ne $raw.Top -or $after.Right -ne $raw.Right -or $after.Bottom -ne $raw.Bottom){throw 'Window bounds changed during capture'}
    # DWM's visible frame excludes invisible resize borders that can reveal
    # unrelated desktop strips. Retain only the actual owned visible frame.
    $full=[Drawing.Bitmap]::new($rawFile)
    try{
        $cropRect=[Drawing.Rectangle]::new($visible.Left-$raw.Left,$visible.Top-$raw.Top,$visible.Right-$visible.Left,$visible.Bottom-$visible.Top)
        if($cropRect.Right -gt $full.Width -or $cropRect.Bottom -gt $full.Height){throw 'Visible screenshot crop outside owned frame'}
        $crop=$full.Clone($cropRect,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
        try{$crop.Save($dest,[Drawing.Imaging.ImageFormat]::Png)}finally{$crop.Dispose()}
    }finally{$full.Dispose();Remove-Item -LiteralPath $rawFile -Force -ErrorAction SilentlyContinue}
    $bitmap=[Drawing.Bitmap]::new($dest)
    try{
        if($bitmap.Width -lt 480 -or $bitmap.Height -lt 400){throw 'Unexpected screenshot dimensions'}
        $colors=@{};for($x=20;$x -lt $bitmap.Width;$x+=60){for($y=20;$y -lt $bitmap.Height;$y+=45){$colors[$bitmap.GetPixel($x,$y).ToArgb()]=$true}}
        if($colors.Count -lt 5){throw 'Blank screenshot; no click permitted'}
    }finally{$bitmap.Dispose()}
    return $dest
}
# Optional local WinRT OCR. Never download OCR packs or send images remotely.
$ocrScript=@'
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.Encoding]::UTF8
try{
Add-Type -AssemblyName System.Runtime.WindowsRuntime
[Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]|Out-Null
[Windows.Storage.FileAccessMode,Windows.Storage,ContentType=WindowsRuntime]|Out-Null
[Windows.Storage.Streams.IRandomAccessStream,Windows.Storage.Streams,ContentType=WindowsRuntime]|Out-Null
[Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics.Imaging,ContentType=WindowsRuntime]|Out-Null
[Windows.Graphics.Imaging.SoftwareBitmap,Windows.Graphics.Imaging,ContentType=WindowsRuntime]|Out-Null
[Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime]|Out-Null
[Windows.Media.Ocr.OcrResult,Windows.Foundation,ContentType=WindowsRuntime]|Out-Null
[Windows.Globalization.Language,Windows.Globalization,ContentType=WindowsRuntime]|Out-Null
$m=([System.WindowsRuntimeSystemExtensions].GetMethods()|Where-Object{$_.Name -eq 'AsTask' -and $_.IsGenericMethodDefinition -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -like 'IAsyncOperation*'})[0]
function Await($op,$type){$t=$m.MakeGenericMethod($type).Invoke($null,@($op));$t.Wait(-1)|Out-Null;return $t.Result}
$langs=@([Windows.Media.Ocr.OcrEngine]::AvailableRecognizerLanguages)
$choice=$langs|Where-Object{$_.LanguageTag -like 'zh*'}|Select-Object -First 1
if(-not $choice){$choice=$langs|Where-Object{$_.LanguageTag -like 'en*'}|Select-Object -First 1}
if(-not $choice){throw 'OCR unavailable'}
$engine=[Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage($choice)
$file=Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync($env:OMP_STRICT_OCR_IMAGE)) ([Windows.Storage.StorageFile])
$stream=Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
$decoder=Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
$bitmap=Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
$result=Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
$lines=@();foreach($line in $result.Lines){
$words=@($line.Words);if($words.Count -eq 0){continue}
$x=($words|ForEach-Object{$_.BoundingRect.X}|Measure-Object -Minimum).Minimum
$y=($words|ForEach-Object{$_.BoundingRect.Y}|Measure-Object -Minimum).Minimum
$r=($words|ForEach-Object{$_.BoundingRect.X+$_.BoundingRect.Width}|Measure-Object -Maximum).Maximum
$b=($words|ForEach-Object{$_.BoundingRect.Y+$_.BoundingRect.Height}|Measure-Object -Maximum).Maximum
$lines+=@{text=$line.Text;x=$x;y=$y;w=$r-$x;h=$b-$y}
}
@{available=$true;language=$choice.LanguageTag;lines=$lines}|ConvertTo-Json -Depth 6 -Compress
}catch{@{available=$false;language='none';lines=@()}|ConvertTo-Json -Compress}
'@
function Get-Ocr([string]$Image){
    $info=[Diagnostics.ProcessStartInfo]::new();$info.FileName=(Get-Command powershell.exe).Source;$info.UseShellExecute=$false;$info.CreateNoWindow=$true;$info.RedirectStandardOutput=$true;$info.RedirectStandardError=$true;$info.StandardOutputEncoding=[Text.Encoding]::UTF8
    $info.Environment['OMP_STRICT_OCR_IMAGE']=$Image
    $encoded=[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($ocrScript))
    foreach($arg in @('-NoProfile','-NonInteractive','-EncodedCommand',$encoded)){$info.ArgumentList.Add($arg)}
    $p=[Diagnostics.Process]::Start($info)
    try{$o=$p.StandardOutput.ReadToEndAsync();$e=$p.StandardError.ReadToEndAsync();if(-not $p.WaitForExit(18000)){$p.Kill($true);return @{available=$false;language='timeout';lines=@()}};try{return $o.Result|ConvertFrom-Json}catch{return @{available=$false;language='none';lines=@()}}}finally{$p.Dispose()}
}
function Find-Text([object]$OCR,[string]$Exact,[int]$MinX,[int]$MaxX,[switch]$EnglishRuntime){
    if(-not $OCR.available){return $null}
    $hits=@($OCR.lines|Where-Object{
        $t=$_.text-replace '\s','';$inside=$_.x -ge $MinX -and ($_.x+$_.w) -le $MaxX
        if($EnglishRuntime){$inside -and $t -match '^Runtime(/|账号|$)'}else{$inside -and $t.Contains(($Exact-replace '\s',''))}
    })
    if($hits.Count -eq 1){return @{x=[int]($hits[0].x+$hits[0].w/2);y=[int]($hits[0].y+$hits[0].h/2);mode='ocr'}}
    return $null
}
# Exact actual 96 DPI Windows capture crops (run 53241552339, runtime-scroll-07.png).
# Local OCR is preferred; no guessed click coordinates.
$templateHashes=@{'strict-entry.png'='bdc8c0f806b3ed525ce432b7e3d5f8f602f9ef357ea6fe1e1ab7f1f0b7b85e3a';'gate-disabled.png'='37a732fc2afac0db96ce64e340bcc39a88ce1fa425d93def5faef35b8c0af23a'}
function Load-VisualPixels([string]$Path){
    $original=[Drawing.Bitmap]::new($Path)
    $bitmap=[Drawing.Bitmap]::new($original.Width,$original.Height,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
    try{
        $g=[Drawing.Graphics]::FromImage($bitmap)
        try{$g.DrawImageUnscaled($original,0,0)}finally{$g.Dispose()}
        $rect=[Drawing.Rectangle]::new(0,0,$bitmap.Width,$bitmap.Height)
        $data=$bitmap.LockBits($rect,[Drawing.Imaging.ImageLockMode]::ReadOnly,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
        try{
            if($data.Stride -lt $bitmap.Width*4){throw 'Unsupported screenshot row layout'}
            $pixels=[byte[]]::new($data.Stride*$bitmap.Height)
            [Runtime.InteropServices.Marshal]::Copy($data.Scan0,$pixels,0,$pixels.Length)
            return @{pixels=$pixels;width=$bitmap.Width;height=$bitmap.Height;stride=$data.Stride}
        }finally{$bitmap.UnlockBits($data)}
    }finally{$bitmap.Dispose();$original.Dispose()}
}
function Find-Template([string]$Image,[string]$File,[int]$MinX,[int]$MaxX){
    # Pixel crops are reviewed from actual native hosted captures, only for
    # the measured 96 DPI. OCR may independently support other render scales.
    if($dpi -ne 96 -or -not $templateHashes.ContainsKey($File)){return $null}
    $path=Join-Path $TemplateDir $File
    if(-not(Test-Path -LiteralPath $path -PathType Leaf)){return $null}
    if((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() -ne $templateHashes[$File]){throw 'Observed template fingerprint mismatch'}
    $a=Load-VisualPixels $Image;$b=Load-VisualPixels $path
    $hit=[StrictEntryNative]::Match($a.pixels,$a.width,$a.height,$a.stride,$b.pixels,$b.width,$b.height,$b.stride,$MinX,$MaxX)
    if($null -eq $hit){return $null}
    return @{x=[int]$hit[0];y=[int]$hit[1];mode='reviewed-native-pixel-template'}
}


$watchers=@()
$watchSources=@()
function Start-OwnedWatch([string]$Path,[string]$Scope) {
    $watch=[IO.FileSystemWatcher]::new($Path)
    $watch.IncludeSubdirectories=$false
    $watch.NotifyFilter=[IO.NotifyFilters]::FileName -bor [IO.NotifyFilters]::DirectoryName
    foreach($kind in @('Created','Renamed','Error')){
        $key='strict-entry-watch-'+$Scope+'-'+$kind+'-'+[Guid]::NewGuid().ToString('N')
        Register-ObjectEvent -InputObject $watch -EventName $kind -SourceIdentifier $key|Out-Null
        $script:watchSources+=@{id=$key;scope=$Scope;kind=$kind}
    }
    $watch.EnableRaisingEvents=$true
    $script:watchers+=$watch
}
function Assert-NoTransientState{
    foreach($row in $watchSources){
        foreach($event in @(Get-Event -SourceIdentifier $row.id -ErrorAction SilentlyContinue)){
            if($row.kind -eq 'Error'){throw 'Owned directory observation failed'}
            $name=$event.SourceEventArgs.Name
            if($row.scope -eq 'studio' -and ($name -in @('strict-managed-v1','strict-managed-v2','strict-managed-v3','updates') -or $name -like '.strict-download-*')){throw 'Observed transient managed/download creation'}
            if($row.scope -eq 'agent' -and ($name -like 'agent.db*' -or $name -eq 'sessions')){throw 'Observed transient native database/session creation'}
            if($row.scope -eq 'project' -and $name -eq '.omp'){throw 'Observed transient project OMP configuration creation'}
        }
    }
}

function Assert-NoManagedState{
    Assert-NoTransientState
    if([StrictEntryNative]::ScopedVaultCount("sh.omp.studio.strict/profile-v2:*") -ne 0 -or [StrictEntryNative]::ScopedVaultCount("sh.omp.agent/credential-key*") -ne 0){throw 'Unexpected scoped OMP vault target; no value was read or deleted'}
    foreach($n in @('strict-managed-v1','strict-managed-v2','strict-managed-v3','updates')){
        if(Test-Path -LiteralPath (Join-Path $studio $n)){throw "Unexpected managed/download directory: $n"}
    }
    if(@(Get-ChildItem -LiteralPath $studio -Force|Where-Object{$_.Name -like '.strict-download-*'}).Count){throw 'Unexpected private download stage'}
    foreach($p in @((Join-Path $agent 'agent.db'),(Join-Path $profileHome '.omp/agent/agent.db'),(Join-Path $project '.omp'))){if(Test-Path -LiteralPath $p){throw 'Unexpected credential/project configuration state'}}
    if((Get-FileHash -LiteralPath $fixture -Algorithm SHA256).Hash -ne $fixtureSha){throw 'Synthetic project changed'}
    if((Get-FileHash -LiteralPath $runtime -Algorithm SHA256).Hash -ne $runtimeSha){throw 'Bundled Runtime changed'}
}
$probe=$null;$process=$null;$rules=@();$entryObserved=$false;$gateObserved=$false
$mainTitle='OMP Studio';$dialogTitle='OMP Studio · 专用实验运行时'
try{
    # Exact test binaries denied outbound; track local ambient proxy attempts
    # without reading request content or forwarding anything.
    foreach($program in @($exe,$runtime)){
        $id='OMP-Strict-Entry-Probe-'+[Guid]::NewGuid().ToString('N')
        New-NetFirewallRule -Name $id -DisplayName $id -Direction Outbound -Program $program -Action Block -Profile Any -Enabled True|Out-Null
        $rules+=$id
        $rule=Get-NetFirewallRule -Name $id
        if($rule.Action -ne "Block" -or $rule.Enabled -ne "True"){throw 'Exact outbound firewall fence not active'}
    }
    Start-OwnedWatch $studio "studio";Start-OwnedWatch $agent "agent";Start-OwnedWatch $project "project"
    $probe=[StrictEntryNative+ProxyProbe]::new()
    $psi=[Diagnostics.ProcessStartInfo]::new();$psi.FileName=$exe;$psi.WorkingDirectory=$bundle;$psi.UseShellExecute=$false;$psi.Environment.Clear()
    foreach($n in @('SystemRoot','WINDIR','COMSPEC','PATH','PATHEXT','OS','PROCESSOR_ARCHITECTURE','PROCESSOR_IDENTIFIER')){
        $v=[Environment]::GetEnvironmentVariable($n,'Process');if($v){$psi.Environment[$n]=$v}
    }
    foreach($kv in @{OMP_STUDIO_HOME=$studio;PI_CODING_AGENT_DIR=$agent;OMP_CODING_AGENT_DIR=$agent;HOME=$profileHome;USERPROFILE=$profileHome;APPDATA=$appdata;LOCALAPPDATA=$local;TEMP=$temp;TMP=$temp;XDG_CONFIG_HOME=$appdata;XDG_DATA_HOME=$local;XDG_CACHE_HOME=$temp;HTTP_PROXY="http://127.0.0.1:$($probe.Port)";HTTPS_PROXY="http://127.0.0.1:$($probe.Port)";ALL_PROXY="http://127.0.0.1:$($probe.Port)";NO_PROXY=''}.GetEnumerator()){$psi.Environment[$kv.Key]=[string]$kv.Value}
    $process=[Diagnostics.Process]::Start($psi);$main=Wait-Window $process $mainTitle 40
    Focus-Owned $main $process.Id $mainTitle
    $work=[Windows.Forms.Screen]::FromHandle($main).WorkingArea;$w=[Math]::Min(1180,$work.Width-12);$h=[Math]::Min(770,$work.Height-12)
    if($w -lt 980 -or $h -lt 680){throw 'Hosted desktop too small'}
    if(-not [StrictEntryNative]::SetWindowPos($main,[IntPtr]::Zero,$work.X+6,$work.Y+6,$w,$h,0x4014)){throw 'Native resize failed'}
    Start-Sleep -Seconds 2;Focus-Owned $main $process.Id $mainTitle
    $dpi=[StrictEntryNative]::GetDpiForWindow($main)
    Write-Host "STRICT_ENTRY: actual owned main DPI=$dpi, size=$($w)x$($h), expected gate=$ExpectedGate (assertion only)"
    [Windows.Forms.SendKeys]::SendWait('^,');Start-Sleep -Milliseconds 850
    $general=Capture-Owned $main $process.Id $mainTitle 'settings-general';$ocr=Get-Ocr $general
    Write-Host "STRICT_ENTRY: local OCR available=$($ocr.available), language=$($ocr.language)"
    $nav=Find-Text $ocr 'Runtime / 账号' 55 310 -EnglishRuntime
    if(-not $nav){$nav=Find-Template $general 'runtime-nav.png' 55 310}
    for($attempt=1;-not $nav -and $attempt -le 3;$attempt++){
        Scroll-Nav $main $process.Id $mainTitle
        $navFrame=Capture-Owned $main $process.Id $mainTitle ('settings-nav-scroll-'+$attempt)
        $navOcr=Get-Ocr $navFrame
        $nav=Find-Text $navOcr 'Runtime / 账号' 55 310 -EnglishRuntime
        if(-not $nav){$nav=Find-Template $navFrame 'runtime-nav.png' 55 310}
    }
    if(-not $nav){throw 'Runtime navigation label not uniquely verified; retained screenshots, no blind click'}
    Click-Image $main $process.Id $mainTitle $nav;Start-Sleep -Milliseconds 900
    $top=Capture-Owned $main $process.Id $mainTitle 'runtime-top'
    $found=$null
    for($i=0;$i -le 14;$i++){
        if($i -eq 0){$frame=$top}else{Scroll-Owned $main $process.Id $mainTitle (-240);$frame=Capture-Owned $main $process.Id $mainTitle ('runtime-scroll-'+$i.ToString('00'))}
        $text=if($ocr.available){Get-Ocr $frame}else{@{available=$false;language="none";lines=@()}}
        $disabledWarning=Find-Template $frame 'gate-disabled.png' 240 $w
        if($ExpectedGate -eq 'Enabled' -and ($disabledWarning -or (Find-Text $text '尚未启用图形化密钥录入与严格会话' 240 $w))){throw 'Disabled gate still visibly present in enabled expectation'}
        if($ExpectedGate -eq 'Disabled' -and $disabledWarning -and -not $gateObserved){$gateObserved=$true;Copy-Item -LiteralPath $frame -Destination (Join-Path $output 'strict-gate-settings.png')}
        if(-not $gateObserved){
            $label=if($ExpectedGate -eq 'Disabled'){'尚未启用图形化密钥录入与严格会话'}else{'GUI 门禁已获准'}
            if((Find-Text $text $label 240 $w) -or ($ExpectedGate -eq 'Enabled' -and (Find-Text $text 'Strict GUI Ready' 240 $w))){$gateObserved=$true;Copy-Item -LiteralPath $frame -Destination (Join-Path $output 'strict-gate-settings.png')}
        }
        $found=Find-Text $text '检查或安装专用运行时' 240 $w
        if(-not $found){$found=Find-Template $frame 'strict-entry.png' 240 $w}
        if($found){Copy-Item -LiteralPath $frame -Destination (Join-Path $output 'strict-entry-settings.png');break}
    }
    Assert-NoManagedState
    if(-not $found){throw 'Strict entry label not verified; screenshots only, no blind click'}
    if(-not $gateObserved){throw 'Expected gate notice not uniquely verified; screenshots only, no click'}
    $v2Observed=$null -ne $found; $v3Observed=$false
    if($V3Review){
        $v3=$null
        for($i=0;$i -le 8;$i++){
            if($i -gt 0){Scroll-Owned $main $process.Id $mainTitle (-180)}
            $frame=Capture-Owned $main $process.Id $mainTitle ('v3-settings-scroll-'+$i.ToString('00'))
            $text=if($ocr.available){Get-Ocr $frame}else{@{available=$false;language='none';lines=@()}}
            $v3=Find-Text $text 'Strict V3 Install' 240 $w
            if(-not $v3){$v3=Find-Template $frame 'v3-entry.png' 240 $w}
            if($v3){$v3Observed=$true;Copy-Item -LiteralPath $frame -Destination (Join-Path $output 'v3-entry-settings.png');break}
        }
        if(-not $DiscoveryOnly -and -not $v3Observed){throw 'Distinct v3 label not uniquely verified; no blind click'}
        $found=$v3
        Assert-NoManagedState
    }
    if(-not $DiscoveryOnly){
        Click-Image $main $process.Id $mainTitle $found
        $dialog=Wait-Window $process $dialogTitle 18;Focus-Owned $dialog $process.Id $dialogTitle;Start-Sleep -Milliseconds 500
        Fit-OwnedDialog $dialog $process.Id $dialogTitle
        [void](Capture-Owned $dialog $process.Id $dialogTitle 'strict-entry-dialog')
        $entryObserved=$true
        # Only Stage::Initial; no click after entering.
        Start-Sleep -Seconds 3;Assert-NoManagedState
        if($probe.Count -ne 0){throw "Unexpected local proxy attempts: $($probe.Count)"}
        Assert-Owned $dialog $process.Id $dialogTitle
        if(-not [StrictEntryNative]::PostMessageW($dialog,0x0010,[UIntPtr]::Zero,[IntPtr]::Zero)){throw 'Native close failed'}
        $until=[DateTime]::UtcNow.AddSeconds(10)
        while([StrictEntryNative]::IsWindowVisible($dialog) -and [DateTime]::UtcNow -lt $until){Start-Sleep -Milliseconds 150}
        if([StrictEntryNative]::IsWindowVisible($dialog)){throw 'Strict entry did not close'}
    }
    Focus-Owned $main $process.Id $mainTitle
    if(-not [StrictEntryNative]::PostMessageW($main,0x0010,[UIntPtr]::Zero,[IntPtr]::Zero) -or -not $process.WaitForExit(30000) -or $process.ExitCode -ne 0){throw 'Packaged app normal exit failed'}
    Start-Sleep -Milliseconds 300
    Assert-NoManagedState
    if($probe.Count -ne 0){throw 'Observed unexpected proxy attempt'}
    $result=@{entry_opened=$entryObserved;v2_choice_observed=$v2Observed;v3_choice_observed=$v3Observed;v3_review=$V3Review.IsPresent;expected_gate=$ExpectedGate;visible_gate_notice_verified=$gateObserved;profile_runtime_download_absent=$true;dedicated_vault_target_count=0;stock_vault_target_count=0;synthetic_project_and_bundled_runtime_unchanged=$true;ambient_proxy_attempts=$probe.Count;exact_outbound_firewall_fence=$true;normal_exit=$true;dpi=$dpi;package_exe_sha256=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash;bundled_runtime_sha256=$runtimeSha}
    $result|ConvertTo-Json -Depth 4|Set-Content -Encoding utf8NoBOM (Join-Path $output 'strict-entry-results.json')
    Write-Host ('STRICT_ENTRY: '+($result|ConvertTo-Json -Compress))
    if(-not $DiscoveryOnly -and -not $entryObserved){throw 'Actual strict entry not verified'}
}finally{
    if($process){$process.Refresh();if(-not $process.HasExited){$process.Kill($true);[void]$process.WaitForExit(3000)};$process.Dispose()}
    if($probe){$probe.Dispose()}
    foreach($row in $watchSources){Unregister-Event -SourceIdentifier $row.id -ErrorAction SilentlyContinue;Get-Event -SourceIdentifier $row.id -ErrorAction SilentlyContinue|Remove-Event -ErrorAction SilentlyContinue}
    foreach($watch in $watchers){$watch.Dispose()}
    foreach($id in $rules){Remove-NetFirewallRule -Name $id -ErrorAction SilentlyContinue}
    Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}
