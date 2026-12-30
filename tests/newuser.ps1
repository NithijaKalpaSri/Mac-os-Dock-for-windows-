# Opens dist\Dock.exe the way someone who just downloaded it would: other folder, no settings. Dock must not be running.
param([string]$Shots="$env:TEMP\dock-shots")
$ErrorActionPreference='Stop'; [void](New-Item -ItemType Directory -Force $Shots); Add-Type -AssemblyName System.Drawing
Add-Type 'using System;using System.Runtime.InteropServices;public static class U{[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,string t);[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();}'
[void][U]::SetProcessDPIAware(); function See($c){ [U]::IsWindowVisible([U]::FindWindow($c,[NullString]::Value)) }
# its own empty AppData, so real settings on this PC are never touched
$local="$env:TEMP\dock-newuser"; $data="$local\Dock"; if(Get-Process Dock -EA SilentlyContinue){ 'SKIPPED: Dock is running'; exit 2 }; if(Test-Path $local){ Remove-Item $local -Recurse -Force }; [void](New-Item -ItemType Directory -Force $local); $env:LOCALAPPDATA=$local
$dir="$env:TEMP\My Downloads $([char]0xE9)"; [void](New-Item -ItemType Directory -Force $dir); Copy-Item "$PSScriptRoot\..\dist\Dock.exe" $dir -Force
try{
 $s=[Diagnostics.Stopwatch]::StartNew(); Start-Process "$dir\Dock.exe"; while($s.ElapsedMilliseconds -lt 10000 -and -not (See 'MayDock')){ Start-Sleep -Milliseconds 20 }
 "dock shown: $(See 'MayDock') after $($s.ElapsedMilliseconds)ms"; Start-Sleep 4; "bar: $(See 'MayDockBar')   taskbar hidden: $(-not (See 'Shell_TrayWnd'))"
 $b=New-Object Drawing.Bitmap 1920,1080; $g=[Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0,0,0,0,$b.Size); $c=$b.Clone((New-Object Drawing.Rectangle 0,880,1920,200),$b.PixelFormat); $c.Save("$Shots\newuser.png"); $g.Dispose(); $b.Dispose(); $c.Dispose()
 "beside the program: $((Get-ChildItem $dir -Force).Name -join ', ')"; "settings folder: $((Get-ChildItem $data -Force).Name -join ', ')"
 "started: $((Get-Content "$data\dock.ini" | Where-Object { $_ -like 'pin=*' }).Count) pins, options $((Get-Content "$data\dock.ini" | Where-Object { $_ -notlike 'pin=*' }) -join ' ')"
 Start-Process "$dir\Dock.exe"; Start-Sleep 2; "opened twice, still one dock: $(@(Get-CimInstance Win32_Process -Filter "Name='Dock.exe'" | Where-Object { $_.CommandLine -notlike '*--guard*' }).Count -eq 1)"
} finally {
 [void][U]::PostMessage([U]::FindWindow('MayDock',[NullString]::Value),0x10,[IntPtr]0,[IntPtr]0); foreach($i in 1..40){ if(-not (Get-Process Dock -EA SilentlyContinue)){break}; Start-Sleep -Milliseconds 100 }
 "quit: $(-not (Get-Process Dock -EA SilentlyContinue))   taskbar back: $(See 'Shell_TrayWnd')"; Remove-Item $dir -Recurse -Force; Remove-Item $local -Recurse -Force; "cleaned up: $(-not (Test-Path $local))" }
