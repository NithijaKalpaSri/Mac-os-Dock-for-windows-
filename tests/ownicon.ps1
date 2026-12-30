# Uses Dock's own tray icon with the real mouse: left click opens Settings, right click shows the menu, Quit ends Dock. Dock must not be running.
param([string]$Shots="$env:TEMP\dock-shots",[string]$App="$PSScriptRoot\..\app",[int]$TrayX=1505)
$ErrorActionPreference='Stop'; [void](New-Item -ItemType Directory -Force $Shots); Add-Type -AssemblyName System.Drawing
Add-Type 'using System;using System.Runtime.InteropServices;public static class U{public struct R{public int l,t,r,b;}public struct P{public int x,y;}[StructLayout(LayoutKind.Sequential)]public struct N{public int cb;public IntPtr h;public int id;public Guid g;}[DllImport("shell32.dll")]public static extern int Shell_NotifyIconGetRect(ref N n,out R r);[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,string t);[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();[DllImport("user32.dll")]public static extern bool SetCursorPos(int x,int y);[DllImport("user32.dll")]public static extern bool GetCursorPos(out P p);[DllImport("user32.dll")]public static extern void mouse_event(uint f,int x,int y,uint d,UIntPtr e);
public struct G{public int cb,flags;public IntPtr a,f,c,m,s,k;public R r;}[DllImport("user32.dll")]static extern bool GetGUIThreadInfo(uint t,ref G g);[DllImport("user32.dll")]static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);[DllImport("user32.dll")]static extern IntPtr GetForegroundWindow();[DllImport("user32.dll")]public static extern void keybd_event(byte v,byte s,uint f,UIntPtr e);
public static void Key(byte v){keybd_event(v,0,0,UIntPtr.Zero);keybd_event(v,0,2,UIntPtr.Zero);System.Threading.Thread.Sleep(150);}
// is Dock showing a menu, with the keyboard?
public static bool Menu(IntPtr h){uint p;var g=new G();g.cb=Marshal.SizeOf(g);return GetGUIThreadInfo(GetWindowThreadProcessId(h,out p),ref g)&&(g.flags&4)!=0&&GetForegroundWindow()==h;}
public static R? Icon(IntPtr h){var n=new N();n.cb=Marshal.SizeOf(n);n.h=h;n.id=1;R r;return Shell_NotifyIconGetRect(ref n,out r)==0?(R?)r:null;}
[DllImport("user32.dll")]static extern IntPtr WindowFromPoint(P p);[DllImport("user32.dll")]static extern IntPtr GetAncestor(IntPtr h,uint f);
// Clicks only if the pointer is still where it was put and the hidden-icons panel is under it: someone may be using the PC.
public static bool Mouse(int x,int y,bool right){SetCursorPos(x,y);System.Threading.Thread.Sleep(200);P c;GetCursorPos(out c);if(c.x!=x||c.y!=y||GetAncestor(WindowFromPoint(c),2)!=FindWindow("TopLevelWindowForOverflowXamlIsland",null))return false;mouse_event(right?8u:2u,0,0,0,UIntPtr.Zero);mouse_event(right?16u:4u,0,0,0,UIntPtr.Zero);return true;}}'
[void][U]::SetProcessDPIAware(); function F($c){ [U]::FindWindow($c,[NullString]::Value) }; function See($c){ [U]::IsWindowVisible((F $c)) }
function Until($f,$ms=4000){ $s=[Diagnostics.Stopwatch]::StartNew(); while($s.ElapsedMilliseconds -lt $ms){ if(& $f){ return "ok $($s.ElapsedMilliseconds)ms" }; Start-Sleep -Milliseconds 40 }; 'FAILED' }
function Shot($n,$x,$y,$w,$h){ $b=New-Object Drawing.Bitmap $w,$h; $g=[Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($x,$y,0,0,$b.Size); $b.Save("$Shots\$n.png"); $g.Dispose(); $b.Dispose() }
# open the hidden icons with Dock's arrow, then press Dock's icon in there
function Press($right,$shot){ foreach($try in 1..6){
  if(-not (See 'TopLevelWindowForOverflowXamlIsland')){ [void][U]::PostMessage((F 'MayDockBar'),0x202,[IntPtr]0,[IntPtr]((15 -shl 16) -bor $TrayX)); [void](Until { See 'TopLevelWindowForOverflowXamlIsland' } 2000); Start-Sleep -Milliseconds 600 }
  if($shot){ Shot $shot 1200 0 720 300 }; $r=[U]::Icon((F 'MayDock')); if([U]::Mouse([int](($r.l+$r.r)/2),[int](($r.t+$r.b)/2),$right)){ return "  clicked Dock's icon, try $try" }; Start-Sleep -Milliseconds 500 }; '  COULD NOT CLICK: the pointer kept being moved' }
$q=New-Object U+P; [void][U]::GetCursorPos([ref]$q); $s=[Diagnostics.Stopwatch]::StartNew(); $p=Start-Process "$App\Dock.exe" -PassThru
try{
 "icon added: $(Until { $script:h=F 'MayDock'; $h -ne 0 -and [U]::Icon($h) } 12000)"; Start-Sleep 2
 Press $false own-icon; "left click opens the launcher window: $(Until { See 'MayDockLauncher' })"; Start-Sleep -Milliseconds 900
 $r=New-Object U+R; [void][U]::GetWindowRect((F 'MayDockLauncher'),[ref]$r); Shot own-settings $r.l $r.t ($r.r-$r.l) ($r.b-$r.t); [void][U]::PostMessage((F 'MayDockLauncher'),0x10,[IntPtr]0,[IntPtr]0); Start-Sleep -Milliseconds 600
 Press $true; "right click shows a menu: $(Until { [U]::Menu($h) })"; Start-Sleep -Milliseconds 400; Shot own-menu 1200 0 720 400
 if([U]::Menu($h)){ [U]::Key(0x26); [U]::Key(0x0D) }   # Up goes to the last line, Quit
 "Quit in the menu ends Dock: $(Until { $p.HasExited })"; Start-Sleep -Milliseconds 700
 "icon gone: $(-not [U]::Icon($h))   taskbar back: $(See 'Shell_TrayWnd')   helper gone: $(-not (Get-Process Dock -EA SilentlyContinue))"
} finally { [void][U]::SetCursorPos($q.x,$q.y); if(-not $p.HasExited){ [void][U]::PostMessage((F 'MayDock'),0x10,[IntPtr]0,[IntPtr]0); if(-not $p.WaitForExit(4000)){ Stop-Process -Id $p.Id -Force } } }
