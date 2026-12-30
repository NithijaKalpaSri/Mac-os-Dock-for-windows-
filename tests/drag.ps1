# Drags dock icons with simulated mouse messages and checks the saved order. Dock must not be running.
param([string]$Shots="$env:TEMP\dock-shots",[string]$App="$PSScriptRoot\..\app",[switch]$NoExtraApp)
$ErrorActionPreference='Stop'; [void](New-Item -ItemType Directory -Force $Shots)
Add-Type -AssemblyName System.Drawing
Add-Type 'using System;using System.Runtime.InteropServices;public static class U{public struct R{public int l,t,r,b;}[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,string t);[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();[DllImport("user32.dll")]public static extern uint GetDpiForWindow(IntPtr h);}'
[void][U]::SetProcessDPIAware()
$ini="$App\dock.ini"; $keep=[IO.File]::ReadAllBytes((Resolve-Path $ini))
function Pins{ @(Get-Content $ini -Encoding utf8 | Where-Object {$_ -like 'pin=*'} | ForEach-Object {$_.Substring(4).Split('|')[0]}) }
function Post($m,$x){ [void][U]::PostMessage($h,$m,[IntPtr]0,[IntPtr]((100 -shl 16) -bor [int]$x)) }
$cell=@(45,53,61)[[int](((Get-Content $ini) -match '^size=')[0] -replace 'size=','')]
function At($slot){ (125+$cell*($slot+0.5))*$s }   # slot 0 is the launcher
function Drag($a,$b,$shot){ $x0=At $a;$x1=At $b; Post 0x200 $x0; Start-Sleep -Milliseconds 150; Post 0x201 $x0
 foreach($i in 1..25){ Post 0x200 ($x0+($x1-$x0)*$i/25); Start-Sleep -Milliseconds 14; if($shot -and $i -eq 14){ $r=New-Object U+R; [void][U]::GetWindowRect($h,[ref]$r); $b2=New-Object Drawing.Bitmap ($r.r-$r.l),($r.b-$r.t); [Drawing.Graphics]::FromImage($b2).CopyFromScreen($r.l,$r.t,0,0,$b2.Size); $b2.Save("$Shots\drag.png") } }
 Post 0x202 $x1; Start-Sleep -Milliseconds 500 }
[IO.File]::WriteAllText((Resolve-Path $ini),([Text.Encoding]::UTF8.GetString($keep) -replace 'autohide=\d','autohide=0'))
# An app that is open but not pinned, so there is always one to drag in.
$x=if(-not $NoExtraApp){ Start-Process charmap.exe -PassThru }; Start-Sleep 1
$p=Start-Process "$App\Dock.exe" -PassThru
try{
 foreach($i in 1..100){ $h=[U]::FindWindow('MayDock',[NullString]::Value); if([U]::IsWindowVisible($h)){break}; Start-Sleep -Milliseconds 40 }
 Start-Sleep 1; $s=[U]::GetDpiForWindow($h)/96.0; $a=Pins; "BEFORE $($a -join ', ')"
 Drag 2 5 $true; $b=Pins; "RIGHT  $($b -join ', ')"; "right_ok=$($b[4] -eq $a[1] -and $b[1] -eq $a[2] -and $b.Count -eq $a.Count)"
 Drag 5 2; $c=Pins; "back_ok=$(($c -join '|') -eq ($a -join '|'))"
 Drag 3 0; $d=Pins; "launcher_stays_first_ok=$($d[0] -eq $a[2] -and $d.Count -eq $a.Count)"
 Drag 1 ($a.Count+3); "past_end_ok=$((Pins)[-1] -eq $d[0])"
 $n=(Pins).Count; Drag ($n+1.3) 2; $e=Pins; "running_app_pinned=$($e.Count -eq $n+1) name=$($e[1])"
 $p.Refresh(); $idle=foreach($i in 1..3){ $p.Refresh(); $c0=$p.TotalProcessorTime.TotalMilliseconds; Start-Sleep 4; $p.Refresh(); $p.TotalProcessorTime.TotalMilliseconds-$c0 }; "alive=$(-not $p.HasExited) idle_cpu_ms_4s=$($idle -join ', ')"
} finally { if($x -and -not $x.HasExited){ Stop-Process -Id $x.Id }; Post 0x10 0; [void]$p.WaitForExit(4000); if(-not $p.HasExited){ Stop-Process -Id $p.Id -Force }; [IO.File]::WriteAllBytes((Resolve-Path $ini),$keep) }
