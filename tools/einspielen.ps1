# Nur für die Entwicklung: neuen Stand in dist\client legen und den Client neu starten, während Minecraft läuft.
# Vorher bauen (in PowerShell): $env:RUSTFLAGS='-C target-feature=+crt-static'; cargo build --release --target x86_64-pc-windows-msvc -p mett-core -p plugin-hud -p plugin-chat -p plugin-chatui -p plugin-zoom -p mett-client --features plugin-hud/welt3d[,mett-client/entwicklung]
$ErrorActionPreference = 'Continue'
$mc = @(Get-Process Minecraft.Windows -ErrorAction SilentlyContinue)
if ($mc.Count -ne 1) { "Abbruch: Minecraft $($mc.Count)"; exit }
Add-Type 'using System;using System.Runtime.InteropServices;public class MettW{[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindow(string c,string t);[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);}'
$h = [MettW]::FindWindow('MettClient', 'Mett-Client')
if ($h -ne [IntPtr]::Zero) { [void][MettW]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) }
$i = 0; while ((Get-CimInstance Win32_Process -Filter "Name='MettClient.exe'" | Where-Object { $_.CommandLine -notmatch '--watch' }) -and $i -lt 120) { Start-Sleep -Milliseconds 250; $i++ }
foreach ($m in 'mett_core.dll', 'hud.dll', 'chat.dll', 'chatui.dll', 'zoom.dll') { if ((tasklist /m $m) -match 'Minecraft') { "$m noch geladen, Abbruch"; exit } }
$b = 'E:\Build\mett-client\x86_64-pc-windows-msvc\release'
$d = Join-Path $PSScriptRoot '..\dist\client'
Remove-Item "$d\MettClient.alt*.exe" -Force -ErrorAction SilentlyContinue
if (Get-Process MettClient -ErrorAction SilentlyContinue) { Rename-Item "$d\MettClient.exe" "MettClient.alt$([DateTime]::Now.Ticks).exe" -ErrorAction Stop }
Copy-Item "$b\MettClient.exe", "$b\mett_core.dll" $d -ErrorAction Stop
Copy-Item "$b\chat.dll", "$b\chatui.dll", "$b\zoom.dll" "$d\plugins" -ErrorAction Stop
Copy-Item "$b\mett_hud.dll" "$d\plugins\hud.dll" -ErrorAction Stop
if ((Get-FileHash "$b\MettClient.exe").Hash -ne (Get-FileHash "$d\MettClient.exe").Hash) { 'Kopie stimmt nicht'; exit }
Start-Process 'minecraft:'
Start-Process -FilePath "$d\MettClient.exe" -ArgumentList '--launcher'
Start-Sleep 14
foreach ($m in 'mett_core.dll', 'hud.dll', 'chat.dll', 'chatui.dll', 'zoom.dll') { "$m geladen: $([bool]((tasklist /m $m) -match 'Minecraft'))" }
