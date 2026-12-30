# Checks the music island with a silent test player: appears, opens, buttons, hides. Dock must not be running.
# Build the player first: cargo build --release --offline --example player --target-dir target\player
param([string]$Shots="$env:TEMP\dock-shots",[string]$App="$PSScriptRoot\..\app")
$ErrorActionPreference='Stop'; [void](New-Item -ItemType Directory -Force $Shots); Add-Type -AssemblyName System.Drawing,System.Windows.Forms
Add-Type 'using System;using System.Runtime.InteropServices;public static class U{[DllImport("user32.dll")]public static extern IntPtr GetForegroundWindow();[DllImport("user32.dll")]public static extern void keybd_event(byte v,byte s,uint f,UIntPtr e);[DllImport("user32.dll")]public static extern bool SetForegroundWindow(IntPtr h);public struct R{public int l,t,r,b;}[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,string t);[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();[DllImport("user32.dll")]public static extern bool SetCursorPos(int x,int y);[DllImport("user32.dll")]public static extern bool GetCursorPos(out R p);}'
[void][U]::SetProcessDPIAware(); $k=[Drawing.Graphics]::FromHwnd([IntPtr]::Zero).DpiX/96
$env:DOCK_TEST_PLAYER='player'   # Dock ignores every other player, so the user's own music is never paused
$dir="$env:TEMP\dock-island-test"; [void](New-Item -ItemType Directory -Force $dir); Remove-Item "$dir\stop","$dir\pause","$dir\state" -EA SilentlyContinue
# three minutes of silence and two covers
$rate=8000; $n=$rate*188; $w=New-Object IO.BinaryWriter([IO.File]::Create("$dir\quiet.wav"))
$w.Write([char[]]'RIFF'); $w.Write([int](36+$n)); $w.Write([char[]]'WAVEfmt '); $w.Write([int]16); $w.Write([int16]1); $w.Write([int16]1); $w.Write([int]$rate); $w.Write([int]$rate); $w.Write([int16]1); $w.Write([int16]8); $w.Write([char[]]'data'); $w.Write([int]$n); $w.Write([byte[]](,128*$n)); $w.Close()
foreach($i in 0,1){ $b=New-Object Drawing.Bitmap 320,180; $g=[Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::FromName(@('MediumVioletRed','SeaGreen')[$i])); $g.FillEllipse([Drawing.Brushes]::Gold,110,40,100,100); $b.Save("$dir\$i.png"); $g.Dispose(); $b.Dispose() }
function Isle{ [U]::FindWindow('MayDockIsland',[NullString]::Value) }
function Shown{ [U]::IsWindowVisible((Isle)) }
function Rect{ $r=New-Object U+R; [void][U]::GetWindowRect((Isle),[ref]$r); $r }
function Size{ $r=Rect; "$($r.r-$r.l)x$($r.b-$r.t)" }
function Tap($dx,$y){ $r=Rect; $y=[int]($y*$k); $x=[int](($r.r-$r.l)/2+$dx*$k);   # in unscaled units
  [void][U]::PostMessage((Isle),0x202,[IntPtr]0,[IntPtr](($y -shl 16) -bor $x)) }
function State{ try{ [IO.File]::ReadAllText("$dir\state") }catch{ '' } }
function Until($f,$ms){ $s=[Diagnostics.Stopwatch]::StartNew(); while($s.ElapsedMilliseconds -lt $ms){ if(& $f){ return "ok $($s.ElapsedMilliseconds)ms" }; Start-Sleep -Milliseconds 40 }; "FAILED ($(State), $(Size))" }
function Shot($n){ $b=New-Object Drawing.Bitmap 1920,190; $g=[Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0,0,0,0,$b.Size); $c=$b.Clone((New-Object Drawing.Rectangle 700,0,520,190),$b.PixelFormat); $c.Save("$Shots\$n.png"); $g.Dispose(); $b.Dispose(); $c.Dispose() }
function Cpu($n,$s){ $p.Refresh(); $c=$p.TotalProcessorTime.TotalMilliseconds; Start-Sleep $s; $p.Refresh(); "$n cpu_ms_per_s=$([math]::Round(($p.TotalProcessorTime.TotalMilliseconds-$c)/$s,1)) MB=$([math]::Round($p.WorkingSet64/1MB,1)) handles=$($p.HandleCount)" }
$p=Start-Process "$App\Dock.exe" -PassThru; $a=$null
try{
 foreach($i in 1..100){ if([U]::IsWindowVisible([U]::FindWindow('MayDockBar',[NullString]::Value))){break}; Start-Sleep -Milliseconds 40 }; Start-Sleep 2
 "nothing playing, island hidden: $(-not (Shown))"
 $a=Start-Process "$PSScriptRoot\..\target\player\release\examples\player.exe" -PassThru -WindowStyle Hidden -ArgumentList "`"$dir`""
 "player playing: $(Until { (State) -like '*Playing' } 15000)"; "island appears: $(Until { Shown } 4000)"; Start-Sleep 1; Shot island-small; "small size: $(Size)"
 Cpu 'playing, small' 6
 Tap 0 15; Start-Sleep -Milliseconds 700; Shot island-open; "open size: $(Size)"; Cpu 'playing, open' 3
 Tap 54 106; "next song: $(Until { (State) -like '1 *' } 3000)"; Start-Sleep -Milliseconds 900; Shot island-next
 Tap -54 106; "previous song: $(Until { (State) -like '0 *' } 3000)"; Start-Sleep -Milliseconds 500
 Tap 0 106; "pause button: $(Until { (State) -like '*Paused' } 3000)"; Start-Sleep -Milliseconds 500; Shot island-paused; "still there just after pausing: $(Shown)"
 Tap 0 106; "play button: $(Until { (State) -like '*Playing' } 3000)"; Start-Sleep 6; "stays while playing: $(Shown)"
 Tap -120 25; Start-Sleep -Milliseconds 700; "closed size: $(Size)"
 $q=New-Object U+R; [void][U]::GetCursorPos([ref]$q); $r=Rect; [void][U]::SetCursorPos([int](($r.l+$r.r)/2),12); Start-Sleep -Milliseconds 900; "hover opens: $(Size)"; [void][U]::SetCursorPos($q.l,[math]::Max($q.t,400)); Start-Sleep -Milliseconds 900; "leaving closes: $(Size)"; [void][U]::SetCursorPos($q.l,$q.t)
 $f=New-Object Windows.Forms.Form; $f.FormBorderStyle='None'; $f.StartPosition='Manual'; $f.Bounds=[Windows.Forms.Screen]::PrimaryScreen.Bounds; $f.BackColor='Black'; $f.Show()
 [U]::keybd_event(0x12,0,0,[UIntPtr]::Zero); [void][U]::SetForegroundWindow($f.Handle); [U]::keybd_event(0x12,0,2,[UIntPtr]::Zero); [Windows.Forms.Application]::DoEvents()
 "full screen window in front: $([U]::GetForegroundWindow() -eq $f.Handle), island hides: $(Until { [Windows.Forms.Application]::DoEvents(); -not (Shown) } 3000)"; $f.Close(); [Windows.Forms.Application]::DoEvents(); "island returns: $(Until { Shown } 5000)"
 Set-Content "$dir\pause" x; "hides after pause: $(Until { -not (Shown) } 8000)"
 Tap 0 15; Set-Content "$dir\stop" x; [void]$a.WaitForExit(4000); Start-Sleep 1; "player gone, hidden: $(-not (Shown))"; Cpu 'silent' 5
 "alive=$(-not $p.HasExited)"
} finally { Set-Content "$dir\stop" x; if($a -and -not $a.WaitForExit(3000)){ Stop-Process -Id $a.Id -Force }; [void][U]::PostMessage([U]::FindWindow('MayDock',[NullString]::Value),0x10,[IntPtr]0,[IntPtr]0); [void]$p.WaitForExit(4000); if(-not $p.HasExited){ Stop-Process -Id $p.Id -Force }; Remove-Item "$dir\quiet.wav","$dir\0.png","$dir\1.png","$dir\state","$dir\stop","$dir\pause" -EA SilentlyContinue }
