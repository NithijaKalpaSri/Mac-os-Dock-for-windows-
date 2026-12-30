# Checks Smart and Always auto-hide. Dock must not be running. Briefly shows the desktop and moves the pointer, then puts both back.
param([string]$Shots="$env:TEMP\dock-shots",[string]$App="$PSScriptRoot\..\app")
$ErrorActionPreference='Stop'; [void](New-Item -ItemType Directory -Force $Shots)
Add-Type -AssemblyName System.Drawing,System.Windows.Forms
Add-Type 'using System;using System.Runtime.InteropServices;public static class U{public struct R{public int l,t,r,b;}public struct P{public int x,y;}[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,string t);[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();[DllImport("user32.dll")]public static extern uint GetDpiForWindow(IntPtr h);[DllImport("user32.dll")]public static extern bool SetCursorPos(int x,int y);[DllImport("user32.dll")]public static extern bool GetCursorPos(out P p);[DllImport("user32.dll")]public static extern IntPtr WindowFromPoint(P p);}'
[void][U]::SetProcessDPIAware()
$ini="$App\dock.ini"; $keep=[IO.File]::ReadAllBytes((Resolve-Path $ini)); $text=[Text.Encoding]::UTF8.GetString($keep)
function Mode($n){ [IO.File]::WriteAllText((Resolve-Path $ini),((($text -split "`n") | Where-Object {$_ -notlike 'autohide=*'}) -join "`n").TrimEnd()+"`nautohide=$n`n") }
# The dock ignores the pointer where it is not drawn, so asking Windows what is under an icon tells us if it is showing.
function Shown{ $q=New-Object U+P; $q.x=$cx; $q.y=$r.b-[int](40*$s); [U]::WindowFromPoint($q) -eq $h }
function Wait-For($want,$ms=2500){ $t=[Diagnostics.Stopwatch]::StartNew(); while($t.ElapsedMilliseconds -lt $ms){ [Windows.Forms.Application]::DoEvents(); if((Shown) -eq $want){ return "ok $($t.ElapsedMilliseconds)ms" }; Start-Sleep -Milliseconds 15 }; 'FAILED' }
function Start-Dock{ $script:p=Start-Process "$App\Dock.exe" -PassThru; foreach($i in 1..100){ $script:h=[U]::FindWindow('MayDock',[NullString]::Value); if([U]::IsWindowVisible($h)){break}; Start-Sleep -Milliseconds 40 }; Start-Sleep -Milliseconds 900; $script:s=[U]::GetDpiForWindow($h)/96.0; $q=New-Object U+R; [void][U]::GetWindowRect($h,[ref]$q); $script:r=$q; $script:cx=[int](($q.l+$q.r)/2) }
function Stop-Dock{ [void][U]::PostMessage($h,0x10,[IntPtr]0,[IntPtr]0); [void]$p.WaitForExit(4000); if(-not $p.HasExited){ Stop-Process -Id $p.Id -Force } }
function Cpu($n){ $p.Refresh(); $a=$p.TotalProcessorTime.TotalMilliseconds; Start-Sleep 5; $p.Refresh(); "$n idle_cpu_ms_5s=$($p.TotalProcessorTime.TotalMilliseconds-$a)" }
$old=New-Object U+P; [void][U]::GetCursorPos([ref]$old); $shell=New-Object -ComObject Shell.Application; $f=$null; $desk=$false
try{
 [void][U]::SetCursorPos(960,500); Mode 1; $shell.ToggleDesktop(); $desk=$true; Start-Sleep -Milliseconds 600; Start-Dock
 "SMART empty desktop, shown: $(Wait-For $true)"
 $f=New-Object Windows.Forms.Form; $f.Text='Auto-hide test'; $f.StartPosition='Manual'; $f.SetBounds(500,200,900,400); $f.Show(); $f.Activate(); Start-Sleep -Milliseconds 500
 "SMART window clear of dock, shown: $(Wait-For $true)"
 $f.SetBounds(500,560,900,500); "SMART window over dock, hides: $(Wait-For $false)"
 [void][U]::SetCursorPos($cx,$r.b-1); "SMART touch bottom edge, returns: $(Wait-For $true)"
 Start-Sleep -Milliseconds 900; "SMART stays while pointer is on it: $(Shown)"
 [void][U]::SetCursorPos(960,500); "SMART pointer leaves, hides: $(Wait-For $false)"
 $f.WindowState='Minimized'; "SMART window minimised, returns: $(Wait-For $true)"
 $f.WindowState='Maximized'; "SMART window maximised, hides: $(Wait-For $false)"
 Cpu 'SMART'; $f.Close(); $f=$null; Stop-Dock
 Mode 2; Start-Dock; "ALWAYS hides on empty desktop: $(Wait-For $false)"
 [void][U]::SetCursorPos($cx,$r.b-1); "ALWAYS touch bottom edge, returns: $(Wait-For $true)"; [void][U]::SetCursorPos(960,500); "ALWAYS pointer leaves, hides: $(Wait-For $false)"
 Stop-Dock; Mode 0; Start-Dock; "OFF stays shown: $(Wait-For $true)"; "OFF work area: $([Windows.Forms.Screen]::PrimaryScreen.WorkingArea)"; Stop-Dock
} finally { if($f){$f.Close()}; if($p -and -not $p.HasExited){ Stop-Dock }; if($desk){ $shell.ToggleDesktop() }; [void][U]::SetCursorPos($old.x,$old.y); [IO.File]::WriteAllBytes((Resolve-Path $ini),$keep) }
