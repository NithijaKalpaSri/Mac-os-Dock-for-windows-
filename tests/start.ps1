# Clicks the first dock button with the real mouse and checks that the Windows Start menu opens and closes. Dock must not be running.
param([string]$Shots="$env:TEMP\dock-shots",[string]$App="$PSScriptRoot\..\app")
$ErrorActionPreference='Stop'; [void](New-Item -ItemType Directory -Force $Shots); Add-Type -AssemblyName System.Drawing
Add-Type 'using System;using System.Runtime.InteropServices;public static class U{public struct R{public int l,t,r,b;}public struct P{public int x,y;}[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,string t);[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();[DllImport("user32.dll")]public static extern uint GetDpiForWindow(IntPtr h);[DllImport("user32.dll")]public static extern bool SetCursorPos(int x,int y);[DllImport("user32.dll")]public static extern bool GetCursorPos(out P p);[DllImport("user32.dll")]public static extern void mouse_event(uint f,int x,int y,uint d,UIntPtr e);[DllImport("user32.dll")]public static extern IntPtr GetForegroundWindow();[DllImport("user32.dll")]public static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);}'
[void][U]::SetProcessDPIAware()
function Front{ $i=0; [void][U]::GetWindowThreadProcessId([U]::GetForegroundWindow(),[ref]$i); (Get-Process -Id $i -EA SilentlyContinue).ProcessName }
function StartOpen{ (Front) -in 'StartMenuExperienceHost','SearchHost' }
function Click{ [void][U]::SetCursorPos($x,$y); Start-Sleep -Milliseconds 350; [U]::mouse_event(2,0,0,0,[UIntPtr]::Zero); [U]::mouse_event(4,0,0,0,[UIntPtr]::Zero); Start-Sleep -Milliseconds 1100 }
$ini="$App\dock.ini"; $keep=[IO.File]::ReadAllBytes((Resolve-Path $ini)); [IO.File]::WriteAllText((Resolve-Path $ini),([Text.Encoding]::UTF8.GetString($keep) -replace 'autohide=\d','autohide=0'))
$o=New-Object U+P; [void][U]::GetCursorPos([ref]$o); $p=Start-Process "$App\Dock.exe" -PassThru
try{
 foreach($i in 1..100){ $h=[U]::FindWindow('MayDock',[NullString]::Value); if([U]::IsWindowVisible($h)){break}; Start-Sleep -Milliseconds 40 }; Start-Sleep 2
 $s=[U]::GetDpiForWindow($h)/96.0; $r=New-Object U+R; [void][U]::GetWindowRect($h,[ref]$r); $cell=@(45,53,61)[[int](((Get-Content $ini) -match '^size=')[0] -replace 'size=','')]; $x=[int]($r.l+(125+$cell*0.5)*$s); $y=[int]($r.b-40*$s)
 foreach($i in 1..2){
  Click; "round $i click opens Start: $(StartOpen) (front: $(Front)), launcher open: $([U]::FindWindow('MayDockLauncher',[NullString]::Value) -ne 0), taskbar hidden: $(-not [U]::IsWindowVisible([U]::FindWindow('Shell_TrayWnd',[NullString]::Value)))"
  if($i -eq 1){ $b=New-Object Drawing.Bitmap 1920,1080; $g=[Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0,0,0,0,$b.Size); $t=New-Object Drawing.Bitmap $b,1152,648; $t.Save("$Shots\startmenu.png") }
  Click; "round $i second click closes it: $(-not (StartOpen)) (front: $(Front))"
 }
} finally { [void][U]::SetCursorPos($o.x,$o.y); [void][U]::PostMessage([U]::FindWindow('MayDock',[NullString]::Value),0x10,[IntPtr]0,[IntPtr]0); [void]$p.WaitForExit(4000); if(-not $p.HasExited){ Stop-Process -Id $p.Id -Force }; [IO.File]::WriteAllBytes((Resolve-Path $ini),$keep) }
