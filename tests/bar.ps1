# Clicks the top bar's tray arrow, status icons and clock, and saves a picture of each. Dock must not be running.
param([string]$Shots="$env:TEMP\dock-shots",[string]$App="$PSScriptRoot\..\app",[int]$TrayX=1505,[int]$QuickX=1718,[int]$ClockX=1820)
$ErrorActionPreference='Stop'; [void](New-Item -ItemType Directory -Force $Shots)
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;using System.Runtime.InteropServices;using System.Diagnostics;
public static class U{public struct R{public int l,t,r,b;}
[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,string t);
[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);
[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")]public static extern int GetWindowLong(IntPtr h,int i);
[DllImport("user32.dll")]public static extern bool GetLayeredWindowAttributes(IntPtr h,out uint k,out byte a,out uint f);
[DllImport("user32.dll")]public static extern void keybd_event(byte v,byte s,uint f,UIntPtr e);
public static double Seen(IntPtr h,int ms){var s=Stopwatch.StartNew();double seen=0,last=0;while(s.ElapsedMilliseconds<ms){double n=s.Elapsed.TotalMilliseconds;if(IsWindowVisible(h)){uint k,f;byte a=255;if((GetWindowLong(h,-20)&0x80000)==0||!GetLayeredWindowAttributes(h,out k,out a,out f)||a>0)seen+=n-last;}last=n;System.Threading.Thread.SpinWait(200);}return seen;}}
'@
[void][U]::SetProcessDPIAware()
function Find($c){ [U]::FindWindow($c,[NullString]::Value) }
function Tap($x){ [void][U]::PostMessage((Find 'MayDockBar'),0x202,[IntPtr]0,[IntPtr]((15 -shl 16) -bor $x)) }
function Shot($n){ $b=New-Object Drawing.Bitmap 900,1080; $g=[Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(1020,0,0,0,$b.Size); $b.Save("$Shots\$n.png"); $g.Dispose(); $b.Dispose() }
$tray=Find 'Shell_TrayWnd'
$p=Start-Process "$App\Dock.exe" -PassThru
try{
 foreach($i in 1..100){ if([U]::IsWindowVisible((Find 'MayDockBar'))){break}; Start-Sleep -Milliseconds 40 }; Start-Sleep 1
 foreach($round in 1..4){
  Tap $TrayX; $seen=[U]::Seen($tray,1500); $o=Find 'TopLevelWindowForOverflowXamlIsland'; $r=New-Object U+R; [void][U]::GetWindowRect($o,[ref]$r)
  "TRAY open=$([U]::IsWindowVisible($o)) at=$($r.l),$($r.t) $($r.r-$r.l)x$($r.b-$r.t) taskbar_visible_ms=$([math]::Round($seen,1)) taskbar_hidden=$(-not [U]::IsWindowVisible($tray))"
  if($round -eq 1){ Shot tray }; Start-Sleep 1; "TRAY stays_open=$([U]::IsWindowVisible($o))"
  Tap $TrayX; $seen=[U]::Seen($tray,900); "TRAY closed=$(-not [U]::IsWindowVisible($o)) taskbar_visible_ms=$([math]::Round($seen,1))"
 }
 Tap $QuickX; $a=[U]::Seen($tray,1800); Shot quick; [U]::keybd_event(0x1B,0,0,[UIntPtr]::Zero); [U]::keybd_event(0x1B,0,2,[UIntPtr]::Zero); Start-Sleep -Milliseconds 700
 Tap $ClockX; $b=[U]::Seen($tray,1800); Shot clock; [U]::keybd_event(0x1B,0,0,[UIntPtr]::Zero); [U]::keybd_event(0x1B,0,2,[UIntPtr]::Zero)
 "PANELS taskbar_visible_ms=$([math]::Round($a+$b,1)) alive=$(-not $p.HasExited)"
} finally { [void][U]::PostMessage((Find 'MayDock'),0x10,[IntPtr]0,[IntPtr]0); [void]$p.WaitForExit(4000); if(-not $p.HasExited){ Stop-Process -Id $p.Id -Force }; Start-Sleep -Milliseconds 500; "taskbar back=$([U]::IsWindowVisible($tray))" }
