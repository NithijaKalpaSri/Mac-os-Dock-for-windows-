# Live check of the whole tool. Usage: tests\live.ps1 [-Shots folder] [-TaskbarOnly]
param([string]$Shots="$env:TEMP\dock-shots",[string]$App="$PSScriptRoot\..\app",[switch]$TaskbarOnly)
$ErrorActionPreference='Stop'; [void](New-Item -ItemType Directory -Force $Shots)
Add-Type -AssemblyName System.Drawing,System.Windows.Forms
Add-Type @'
using System;using System.Runtime.InteropServices;
public static class U{
[StructLayout(LayoutKind.Sequential)]public struct R{public int l,t,r,b;}
[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,string t);
[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);
[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")]public static extern uint GetDpiForWindow(IntPtr h);
[DllImport("user32.dll")]public static extern bool SetForegroundWindow(IntPtr h);
[DllImport("user32.dll")]public static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int t,uint f);
[StructLayout(LayoutKind.Sequential)]public struct AB{public int cb;public IntPtr h;public int m,e;public R rc;public IntPtr lp;}
[DllImport("shell32.dll")]public static extern IntPtr SHAppBarMessage(int m,ref AB d);
[DllImport("user32.dll")]public static extern int GetWindowLong(IntPtr h,int i);
[DllImport("user32.dll")]public static extern bool ShowWindow(IntPtr h,int c);
[DllImport("user32.dll")]public static extern bool GetLayeredWindowAttributes(IntPtr h,out uint k,out byte a,out uint f);
[DllImport("user32.dll")]public static extern void keybd_event(byte v,byte s,uint f,UIntPtr e);
[DllImport("user32.dll")]public static extern IntPtr GetForegroundWindow();[DllImport("user32.dll")]public static extern bool SetCursorPos(int x,int y);[DllImport("user32.dll")]public static extern void mouse_event(uint f,int x,int y,uint d,UIntPtr e);
public static void ClickAt(int x,int y){SetCursorPos(x,y);System.Threading.Thread.Sleep(60);mouse_event(2,0,0,0,UIntPtr.Zero);mouse_event(4,0,0,0,UIntPtr.Zero);}
public static void Tap(byte v){keybd_event(v,0,0,UIntPtr.Zero);keybd_event(v,0,2,UIntPtr.Zero);}
// Poll as fast as possible: {ms the window was shown, ms it could actually be seen}
public static double[] Watch(IntPtr h,int ms){var s=System.Diagnostics.Stopwatch.StartNew();double shown=0,seen=0,last=0;while(s.ElapsedMilliseconds<ms){double n=s.Elapsed.TotalMilliseconds;if(IsWindowVisible(h)){shown+=n-last;uint k,f;byte a=255;if((GetWindowLong(h,-20)&0x80000)==0||!GetLayeredWindowAttributes(h,out k,out a,out f)||a>0)seen+=n-last;}last=n;System.Threading.Thread.SpinWait(200);}return new[]{shown,seen};}
public static int State(){var d=new AB();d.cb=Marshal.SizeOf(d);return (int)SHAppBarMessage(4,ref d);}
}
'@
[void][U]::SetProcessDPIAware()
function Win($c){ [U]::FindWindow($c,[NullString]::Value) }
function Post($h,$m,$w,$l){ [void][U]::PostMessage($h,$m,[IntPtr]$w,[IntPtr]$l) }
function Wait-For($sb,$ms=5000){ $s=[Diagnostics.Stopwatch]::StartNew(); while($s.ElapsedMilliseconds -lt $ms){ if(& $sb){return $true}; Start-Sleep -Milliseconds 30 }; $false }
function Shot($c,$n){ $r=New-Object U+R; [void][U]::GetWindowRect((Win $c),[ref]$r); $b=New-Object Drawing.Bitmap ($r.r-$r.l),($r.b-$r.t); $g=[Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($r.l,$r.t,0,0,$b.Size); $b.Save("$Shots\$n.png"); $g.Dispose(); $b.Dispose(); "$n $($r.l),$($r.t) $($r.r-$r.l)x$($r.b-$r.t)" }
function Mem($n){ $p.Refresh(); "$n private_MB=$([math]::Round($p.PrivateMemorySize64/1MB,1)) total_MB=$([math]::Round($p.WorkingSet64/1MB,1))" }
$ini="$App\dock.ini"; $keep=if(Test-Path $ini){Get-Content $ini -Raw}
$p=$null
try{
 if(-not $TaskbarOnly){
 $p=Start-Process "$App\Dock.exe" '--timing' -PassThru
 "dock shown: $(Wait-For {[U]::IsWindowVisible((Win 'MayDock'))})  bar shown: $(Wait-For {[U]::IsWindowVisible((Win 'MayDockBar'))})"
 Start-Sleep 2; $d=Win 'MayDock'; $s=[U]::GetDpiForWindow($d)/96.0
 Shot MayDockBar bar; Shot MayDock dock; Mem 'BASE'
 $p.Refresh(); $c0=$p.TotalProcessorTime.TotalMilliseconds; Start-Sleep 10; $p.Refresh(); "IDLE cpu_ms_in_10s=$($p.TotalProcessorTime.TotalMilliseconds-$c0)"
 $sw=[Diagnostics.Stopwatch]::StartNew(); Post $d 0x312 2 0; [void](Wait-For {[U]::IsWindowVisible((Win 'MayDockLauncher'))}); "LAUNCHER open_ms=$($sw.ElapsedMilliseconds)"
 Start-Sleep 3; $l=Win 'MayDockLauncher'; Shot MayDockLauncher games; Mem 'LAUNCHER OPEN'
 function Click($x,$y){ Post $l 0x202 0 (([int]($y*$s) -shl 16) -bor [int]($x*$s)); Start-Sleep -Milliseconds 1200 }
 Click 60 110; Shot MayDockLauncher apps; Mem 'APPS PAGE'
 $r=New-Object U+R; [void][U]::GetWindowRect($l,[ref]$r); Click 60 (($r.b-$r.t)/$s-33); Shot MayDockLauncher settings
 Click 500 135; "AUTOSTART on=$([bool](Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run -Name Dock -EA SilentlyContinue))"
 Click 500 135; "AUTOSTART off=$(-not (Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run -Name Dock -EA SilentlyContinue))"
 Click 500 366; "TOPBAR off=$((Win 'MayDockBar') -eq 0)"; Click 500 366; "TOPBAR on=$((Win 'MayDockBar') -ne 0)"
 [void][U]::SetWindowPos($l,[IntPtr](-1),0,0,0,0,0x13)
 $calc=@(Get-Process CalculatorApp -EA SilentlyContinue).Id
 foreach($c in 'calc'.ToCharArray()){ Post $l 0x102 ([int]$c) 0 }; Start-Sleep 1; Shot MayDockLauncher search
 Post $l 0x100 13 0; "LAUNCH calculator=$(Wait-For {@(Get-Process CalculatorApp -EA SilentlyContinue | Where-Object {$_.Id -notin $calc}).Count -gt 0} 8000) launcher_closed=$((Win 'MayDockLauncher') -eq 0)"
 Start-Sleep 2; Shot MayDockBar bar2; Shot MayDock dock2; Mem 'AFTER CLOSE'
 Get-Process CalculatorApp -EA SilentlyContinue | Where-Object {$_.Id -notin $calc} | Stop-Process -Force
 $f=New-Object Windows.Forms.Form; $f.FormBorderStyle='None'; $f.StartPosition='Manual'; $f.Bounds=[Windows.Forms.Screen]::PrimaryScreen.Bounds; $f.BackColor='Black'; $f.TopMost=$true
 $f.Show(); $f.Activate(); [void][U]::SetForegroundWindow($f.Handle); [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 300
 # Windows may refuse to bring a background script's window forward, which would make this check meaningless; click it like a person would
 if([U]::GetForegroundWindow() -ne $f.Handle){ $o=[Windows.Forms.Cursor]::Position; [U]::ClickAt(960,500); foreach($i in 1..20){ [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 20 }; [Windows.Forms.Cursor]::Position=$o }
 "FULLSCREEN test window in front=$([U]::GetForegroundWindow() -eq $f.Handle)"
 "FULLSCREEN dock+bar hidden=$(Wait-For {[Windows.Forms.Application]::DoEvents(); -not [U]::IsWindowVisible($d) -and -not [U]::IsWindowVisible((Win 'MayDockBar'))})"
 $f.Close(); [Windows.Forms.Application]::DoEvents(); "FULLSCREEN both return=$(Wait-For {[U]::IsWindowVisible($d) -and [U]::IsWindowVisible((Win 'MayDockBar'))})"
 Post $d 0x10 0 0; "QUIT $($p.WaitForExit(4000))"; Get-Content "$App\timing.txt"
 foreach($i in 1..3){ $p=Start-Process "$App\Dock.exe" '--timing' -PassThru; [void](Wait-For {[U]::IsWindowVisible((Win 'MayDock'))}); Start-Sleep -Milliseconds 700; Post (Win 'MayDock') 0x10 0 0; [void]$p.WaitForExit(4000); "START $i $((Get-Content "$App\timing.txt")[0])" }
 }
 # Taskbar: hidden while running, back after a normal quit and after a crash
 $tray=Win 'Shell_TrayWnd'; $was=[U]::State(); $style=[U]::GetWindowLong($tray,-20)
 ((Get-Content $ini -Raw) -replace 'hide_taskbar=0','hide_taskbar=1') | Set-Content $ini -Encoding utf8
 foreach($how in 'quit','crash'){
  $p=Start-Process "$App\Dock.exe" -PassThru; $hid=Wait-For {-not [U]::IsWindowVisible($tray)}; Start-Sleep -Milliseconds 1500; $still=-not [U]::IsWindowVisible($tray)
  if($how -eq 'quit'){
   $shown=0;$seen=0; foreach($n in 1..8){ [void][U]::ShowWindow($tray,8); $w=[U]::Watch($tray,150); $shown+=$w[0]; $seen+=$w[1] }
   "FORCED SHOW x8 shown_ms=$([math]::Round($shown,1)) visible_ms=$([math]::Round($seen,1))"
   [U]::Tap(0x5B); $w=[U]::Watch($tray,1500); $b=New-Object Drawing.Bitmap 1920,1080; $g=[Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0,0,0,0,$b.Size); $b.Save("$Shots\start.png"); [U]::Tap(0x1B); $w2=[U]::Watch($tray,1000)
   "START MENU visible_ms=$([math]::Round($w[1]+$w2[1],1))"
  }
  if($how -eq 'quit'){ Post (Win 'MayDock') 0x10 0 0; [void]$p.WaitForExit(4000) } else { Stop-Process -Id $p.Id -Force }
  $back=Wait-For {[U]::IsWindowVisible($tray)}; Start-Sleep -Milliseconds 400; "TASKBAR $how hidden=$hid stays=$still back=$back setting_restored=$([U]::State() -eq $was) style_restored=$([U]::GetWindowLong($tray,-20) -eq $style)"
 }
} finally { if($p -and -not $p.HasExited){ Stop-Process -Id $p.Id -Force }; if($keep){ Set-Content $ini $keep -NoNewline -Encoding utf8 } }
