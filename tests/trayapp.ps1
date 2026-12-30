# A tiny tray app that writes down every click it gets. Used by tests\tray.ps1.
param([string]$Log)
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
Add-Type 'using System;using System.Runtime.InteropServices;public static class D{[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();}'; [void][D]::SetProcessDPIAware()
$n=New-Object Windows.Forms.NotifyIcon; $b=New-Object Drawing.Bitmap 32,32; $g=[Drawing.Graphics]::FromImage($b); $g.FillEllipse([Drawing.Brushes]::OrangeRed,1,1,30,30); $n.Icon=[Drawing.Icon]::FromHandle($b.GetHicon()); $n.Text='Dock tray test'
$m=New-Object Windows.Forms.ContextMenuStrip; [void]$m.Items.Add('Test item'); $n.ContextMenuStrip=$m
$n.add_MouseClick({ Add-Content $Log "click $($_.Button)" }); $m.add_Opened({ Add-Content $Log "menu $($m.Left),$($m.Top) $($m.Width)x$($m.Height)" }); $m.add_Closed({ Add-Content $Log 'menu closed' })
$n.Visible=$true; Add-Content $Log 'ready'
$t=New-Object Windows.Forms.Timer; $t.Interval=300; $t.add_Tick({ if(Test-Path "$Log.stop"){ $n.Visible=$false; $n.Dispose(); [Windows.Forms.Application]::Exit() } }); $t.Start()
[Windows.Forms.Application]::Run()
