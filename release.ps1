# Makes the file to send to other people: dist\Dock.exe (and Dock.zip), with an icon, version details and no personal paths inside.
param([string]$Version='1.1.0')
$ErrorActionPreference='Stop'; Set-Location $PSScriptRoot
$sysroot=(rustc --print sysroot)
$map=@("$env:USERPROFILE\.cargo\registry\src=crates","$sysroot=rust","$PSScriptRoot=dock","$env:USERPROFILE=home") | ForEach-Object { "--remap-path-prefix=$_" }
[Array]::Reverse($map)   # the last match wins, so the most general one goes first
$env:CARGO_ENCODED_RUSTFLAGS=$map -join [char]0x1f
cargo build --release --bin dock --target-dir target\share; if($LASTEXITCODE){ exit 1 }
$env:CARGO_ENCODED_RUSTFLAGS=$null
[void](New-Item -ItemType Directory -Force dist); $exe="$PSScriptRoot\dist\Dock.exe"; Copy-Item target\share\release\dock.exe $exe -Force
Add-Type -AssemblyName System.Drawing
Add-Type 'using System;using System.Runtime.InteropServices;public static class Res{[DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]static extern IntPtr BeginUpdateResource(string f,bool d);[DllImport("kernel32.dll",SetLastError=true)]static extern bool UpdateResource(IntPtr h,IntPtr t,IntPtr n,ushort l,byte[] b,int c);[DllImport("kernel32.dll",SetLastError=true)]static extern bool EndUpdateResource(IntPtr h,bool d);static IntPtr h;static void Ok(bool b){if(!b)throw new System.ComponentModel.Win32Exception();}public static void Open(string f){h=BeginUpdateResource(f,false);Ok(h!=IntPtr.Zero);}public static void Put(int t,int n,byte[] b){Ok(UpdateResource(h,(IntPtr)t,(IntPtr)n,1033,b,b.Length));}public static void Save(){Ok(EndUpdateResource(h,false));}}'
[Res]::Open($exe)
# icon
$src=[Drawing.Image]::FromFile("$PSScriptRoot\assets\apps.png"); $sizes=16,20,24,32,48,64,256; $dir=New-Object IO.MemoryStream; $w=New-Object IO.BinaryWriter $dir
$w.Write([int16]0); $w.Write([int16]1); $w.Write([int16]$sizes.Count); $id=0
foreach($s in $sizes){ $id++; $b=New-Object Drawing.Bitmap $s,$s; $g=[Drawing.Graphics]::FromImage($b); $g.InterpolationMode='HighQualityBicubic'; $g.PixelOffsetMode='HighQuality'; $g.DrawImage($src,0,0,$s,$s); $m=New-Object IO.MemoryStream; $b.Save($m,[Drawing.Imaging.ImageFormat]::Png); $g.Dispose(); $b.Dispose()
 [Res]::Put(3,$id,$m.ToArray()); $w.Write([byte]($s%256)); $w.Write([byte]($s%256)); $w.Write([int16]0); $w.Write([int16]1); $w.Write([int16]32); $w.Write([int]$m.Length); $w.Write([int16]$id) }
$src.Dispose(); [Res]::Put(14,1,$dir.ToArray())
# version details
function Node($key,[byte[]]$value,$len,$type,$kids){ $m=New-Object IO.MemoryStream; $w=New-Object IO.BinaryWriter $m; $pad={ while($m.Length%4){ $w.Write([byte]0) } }
 $w.Write([int16]0); $w.Write([int16]$len); $w.Write([int16]$type); $w.Write([Text.Encoding]::Unicode.GetBytes("$key`0")); & $pad; if($value){ $w.Write($value) }; foreach($k in $kids){ & $pad; $w.Write([byte[]]$k) }; $m.Position=0; $w.Write([int16]$m.Length); ,$m.ToArray() }
function Str($k,$v){ ,(Node $k ([Text.Encoding]::Unicode.GetBytes("$v`0")) ($v.Length+1) 1 @()) }
$n=[int[]]($Version.Split('.')+'0'); $hi=($n[0] -shl 16) -bor $n[1]; $lo=($n[2] -shl 16) -bor $n[3]
$fix=New-Object IO.MemoryStream; $w=New-Object IO.BinaryWriter $fix; foreach($v in -17890115,0x10000,$hi,$lo,$hi,$lo,0x3f,0,0x40004,1,0,0,0){ $w.Write([int]$v) }
$strings=@((Str 'FileDescription' 'Dock'),(Str 'ProductName' 'Dock'),(Str 'FileVersion' $Version),(Str 'ProductVersion' $Version),(Str 'OriginalFilename' 'Dock.exe'))
$sfi=Node 'StringFileInfo' $null 0 1 @(,(Node '040904B0' $null 0 1 $strings)); $vfi=Node 'VarFileInfo' $null 0 1 @(,(Node 'Translation' ([byte[]](9,4,0xB0,4)) 4 0 @()))
[Res]::Put(16,1,(Node 'VS_VERSION_INFO' $fix.ToArray() 52 0 @($sfi,$vfi))); [Res]::Save()
# nothing personal may be left inside
$raw=[IO.File]::ReadAllBytes($exe); foreach($e in [Text.Encoding]::ASCII,[Text.Encoding]::Unicode){ foreach($word in $env:USERNAME,$env:COMPUTERNAME){ if($e.GetString($raw).IndexOf($word,[StringComparison]::OrdinalIgnoreCase) -ge 0){ throw "'$word' is still inside the file" } } }
Compress-Archive $exe dist\Dock.zip -Force
$i=(Get-Item $exe).VersionInfo; "$($i.FileDescription) $($i.FileVersion), $([math]::Round((Get-Item $exe).Length/1KB)) KB, zip $([math]::Round((Get-Item dist\Dock.zip).Length/1KB)) KB"; "SHA-256 $((Get-FileHash $exe).Hash)"
