# Builds the optimised program and puts it in app\Dock.exe
Set-Location $PSScriptRoot
cargo build --release
if ($LASTEXITCODE -ne 0) { exit 1 }
New-Item -ItemType Directory -Force app | Out-Null
Copy-Item target\release\dock.exe app\Dock.exe -Force
