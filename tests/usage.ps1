# Measures what the running Dock uses, next to the whole computer. Read-only. Takes about 35 seconds.
param([int]$Seconds=30)
Add-Type 'using System;using System.Runtime.InteropServices;public static class G{[DllImport("user32.dll")]public static extern uint GetGuiResources(IntPtr p,uint f);}'
$cores=[Environment]::ProcessorCount
function Snap{ $t=@{}; foreach($p in Get-Process){ try{ $t[$p.Id]=@($p.ProcessName,$p.TotalProcessorTime.TotalMilliseconds) }catch{} }; $t }
$dock=@(Get-CimInstance Win32_Process -Filter "Name='Dock.exe'")
if(-not $dock){ 'Dock is not running'; exit 1 }
$a=Snap; $clock=[Diagnostics.Stopwatch]::StartNew(); Start-Sleep $Seconds; $b=Snap; $ms=$clock.Elapsed.TotalMilliseconds
$used=foreach($id in $b.Keys){ if($a.ContainsKey($id) -and $a[$id][0] -eq $b[$id][0]){ [pscustomobject]@{Id=$id;Name=$b[$id][0];Ms=$b[$id][1]-$a[$id][1]} } }
foreach($d in $dock){
 $p=Get-Process -Id $d.ProcessId; $c=($used | Where-Object Id -eq $p.Id).Ms
 $role=if($d.CommandLine -like '*--guard*'){'guard'}else{'dock '}
 "$role cpu_ms=$c in $([math]::Round($ms/1000))s one_core=$([math]::Round(100*$c/$ms,3))% whole_cpu=$([math]::Round(100*$c/$ms/$cores,3))% private_MB=$([math]::Round($p.PrivateMemorySize64/1MB,1)) total_MB=$([math]::Round($p.WorkingSet64/1MB,1)) threads=$($p.Threads.Count) handles=$($p.HandleCount) gdi=$([G]::GetGuiResources($p.Handle,0)) user=$([G]::GetGuiResources($p.Handle,1))"
}
$os=Get-CimInstance Win32_OperatingSystem
"PC ram_used_GB=$([math]::Round(($os.TotalVisibleMemorySize-$os.FreePhysicalMemory)/1MB,1)) of $([math]::Round($os.TotalVisibleMemorySize/1MB,1)) cores=$cores cpu_from_readable_processes=$([math]::Round(100*($used | Measure-Object Ms -Sum).Sum/$ms/$cores,1))%"
'TOP MEMORY'; Get-Process | Group-Object ProcessName | ForEach-Object { [pscustomobject]@{N=$_.Name;C=$_.Count;MB=[math]::Round(($_.Group | Measure-Object WorkingSet64 -Sum).Sum/1MB)} } | Sort-Object MB -Descending | Select-Object -First 8 | ForEach-Object { "  $($_.N) x$($_.C) $($_.MB) MB" }
'TOP CPU'; $used | Group-Object Name | ForEach-Object { [pscustomobject]@{N=$_.Name;P=[math]::Round(100*($_.Group | Measure-Object Ms -Sum).Sum/$ms/$cores,2)} } | Sort-Object P -Descending | Select-Object -First 6 | ForEach-Object { "  $($_.N) $($_.P)%" }
