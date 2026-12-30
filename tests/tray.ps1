# Checks tray apps kept in the top bar: appears, left click, right click, disappears. Dock must not be running.
param([string]$Shots="$env:TEMP\dock-shots",[string]$App="$PSScriptRoot\..\app",[int]$PinX=1468,[switch]$OnTaskbar)   # -OnTaskbar: the kind of icon Windows keeps visible outside its hidden menu
$ErrorActionPreference='Stop'; [void](New-Item -ItemType Directory -Force $Shots)
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;using System.Runtime.InteropServices;using System.Diagnostics;
public static class U{
[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,string t);
[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")]public static extern int GetWindowLong(IntPtr h,int i);
[DllImport("user32.dll")]public static extern bool GetLayeredWindowAttributes(IntPtr h,out uint k,out byte a,out uint f);
[DllImport("user32.dll")]public static extern void keybd_event(byte v,byte s,uint f,UIntPtr e);
[DllImport("user32.dll")]public static extern bool SetCursorPos(int x,int y);[DllImport("user32.dll")]public static extern void mouse_event(uint f,int x,int y,uint d,UIntPtr e);public struct P{public int x,y;}[DllImport("user32.dll")]public static extern bool GetCursorPos(out P p);
public static void Mouse(int x,int y,bool right){SetCursorPos(x,y);System.Threading.Thread.Sleep(120);mouse_event(right?8u:2u,0,0,0,UIntPtr.Zero);mouse_event(right?16u:4u,0,0,0,UIntPtr.Zero);}
static bool See(IntPtr h){if(h==IntPtr.Zero||!IsWindowVisible(h))return false;uint k,f;byte a=255;return (GetWindowLong(h,-20)&0x80000)==0||!GetLayeredWindowAttributes(h,out k,out a,out f)||a>0;}
// ms that the taskbar and the hidden-icons menu could be seen
public static string Seen(int ms){var s=Stopwatch.StartNew();double a=0,b=0,last=0;while(s.ElapsedMilliseconds<ms){double n=s.Elapsed.TotalMilliseconds;if(See(FindWindow("Shell_TrayWnd",null)))a+=n-last;if(See(FindWindow("TopLevelWindowForOverflowXamlIsland",null)))b+=n-last;last=n;System.Threading.Thread.Sleep(1);}return "taskbar_seen_ms="+Math.Round(a)+" menu_seen_ms="+Math.Round(b);}}
'@
[void][U]::SetProcessDPIAware()
$ini="$App\dock.ini"; $keep=[IO.File]::ReadAllBytes((Resolve-Path $ini)); $log="$env:TEMP\dock-tray-test.log"; Remove-Item $log,"$log.stop" -ErrorAction SilentlyContinue
function Key{ Get-ChildItem 'HKCU:\Control Panel\NotifyIconSettings' | Where-Object { $_.GetValue('InitialTooltip') -eq 'Dock tray test' } }
function Bar{ [U]::FindWindow('MayDockBar',[NullString]::Value) }
function Post($m,$x){ [void][U]::PostMessage((Bar),$m,[IntPtr]0,[IntPtr]((15 -shl 16) -bor $x)) }
function Esc{ [U]::keybd_event(0x1B,0,0,[UIntPtr]::Zero); [U]::keybd_event(0x1B,0,2,[UIntPtr]::Zero) }
function Orange{ $b=New-Object Drawing.Bitmap 60,37; $g=[Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($PinX-30,0,0,0,$b.Size); $c=0; foreach($x in 0..59){ foreach($y in 0..36){ $q=$b.GetPixel($x,$y); if($q.R -gt 200 -and $q.G -lt 120 -and $q.B -lt 80){$c++} } }; $g.Dispose(); $b.Dispose(); $c -gt 60 }
function Wait-For($want){ $s=[Diagnostics.Stopwatch]::StartNew(); while($s.ElapsedMilliseconds -lt 9000){ if((Orange) -eq $want){ return "ok $($s.ElapsedMilliseconds)ms" }; Start-Sleep -Milliseconds 100 }; 'FAILED' }
function Shot($n){ $b=New-Object Drawing.Bitmap 900,400; $g=[Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(1020,0,0,0,$b.Size); $b.Save("$Shots\$n.png"); $g.Dispose(); $b.Dispose() }
$text=[Text.Encoding]::UTF8.GetString($keep) -replace '(?m)^tray=.*\r?\n?',''
[IO.File]::WriteAllText((Resolve-Path $ini),$text.TrimEnd()+$(if(-not $OnTaskbar){"`ntray=+powershell.exe"})+"`ntray=-discordptb.exe`ntray=-telegram.exe`ntray=-onedrive.exe`n")
$p=Start-Process "$App\Dock.exe" -PassThru; $a=$null
try{
 foreach($i in 1..100){ if([U]::IsWindowVisible((Bar))){break}; Start-Sleep -Milliseconds 40 }; Start-Sleep 2
 "before app starts, shown: $(Orange)"
 # Windows reads this flag when the icon is added, so it works from the second ever run on
 Key | ForEach-Object { Set-ItemProperty $_.PSPath IsPromoted ([int][bool]$OnTaskbar) -Type DWord }
 $a=Start-Process "$env:WINDIR\SysWOW64\WindowsPowerShell\v1.0\powershell.exe" -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File',"`"$PSScriptRoot\trayapp.ps1`"",'-Log',"`"$log`""
 "app starts, icon appears: $(Wait-For $true)"
 foreach($i in 1..2){ $n=@(Get-Content $log -EA SilentlyContinue).Count; Post 0x202 $PinX; $s=[U]::Seen(2200); "LEFT  $i got=[$((@(Get-Content $log) | Select-Object -Skip $n) -join '; ')] $s" }
 foreach($i in 1..2){ $n=@(Get-Content $log).Count; Post 0x205 $PinX; $s=[U]::Seen(2200); if($i -eq 1){ Shot pinmenu }; Esc; Start-Sleep -Milliseconds 500; "RIGHT $i got=[$((@(Get-Content $log) | Select-Object -Skip $n) -join '; ')] $s" }
 # With the real mouse: open the chooser and tick the first app in it
 $q=New-Object U+P; [void][U]::GetCursorPos([ref]$q); [U]::Mouse(($PinX+37),15,$true); Start-Sleep -Milliseconds 700; Shot choose; [U]::Mouse(($PinX-129),79,$false); Start-Sleep -Milliseconds 600; [void][U]::SetCursorPos($q.x,$q.y); $new=@(Get-Content $ini | Where-Object { $_ -like "tray=+*" -and $_ -ne "tray=+powershell.exe" }); "CHOOSE from menu, saved: $new"; Shot chosen
 $p.Refresh(); $c=$p.TotalProcessorTime.TotalMilliseconds; Start-Sleep 9; $p.Refresh(); "idle_cpu_ms_9s=$($p.TotalProcessorTime.TotalMilliseconds-$c) MB=$([math]::Round($p.WorkingSet64/1MB,1))"
 Set-Content "$log.stop" x; "app quits, icon goes: $(Wait-For $false)"
 "alive=$(-not $p.HasExited)"
} finally { Set-Content "$log.stop" x; if($a -and -not $a.WaitForExit(2000)){ Stop-Process -Id $a.Id -Force }; [void][U]::PostMessage([U]::FindWindow('MayDock',[NullString]::Value),0x10,[IntPtr]0,[IntPtr]0); [void]$p.WaitForExit(4000); if(-not $p.HasExited){ Stop-Process -Id $p.Id -Force }; [IO.File]::WriteAllBytes((Resolve-Path $ini),$keep); Remove-Item $log,"$log.stop" -ErrorAction SilentlyContinue; Key | ForEach-Object { Set-ItemProperty $_.PSPath IsPromoted 0 -Type DWord } }
