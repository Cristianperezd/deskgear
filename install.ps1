# Builds deskgear-battery, installs it to %LOCALAPPDATA%\deskgear, enables autostart,
# launches it and pins its icons to the taskbar (instead of the ^ overflow).
# Usage:  powershell -ExecutionPolicy Bypass -File install.ps1             (install / update)
#         powershell -ExecutionPolicy Bypass -File install.ps1 -Uninstall
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'deskgear'
$exe = Join-Path $dir 'deskgear-battery.exe'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

Get-Process deskgear-battery, gear-battery, HeadsetBattery -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500

# Remove earlier prototypes (gear-battery, HeadsetBattery) if present.
foreach ($old in 'GearBattery', 'HeadsetBattery') {
    Remove-ItemProperty $run -Name $old -ErrorAction SilentlyContinue
    Remove-Item (Join-Path $env:LOCALAPPDATA $old) -Recurse -Force -ErrorAction SilentlyContinue
}

if ($Uninstall) {
    Remove-ItemProperty $run -Name DeskgearBattery -ErrorAction SilentlyContinue
    Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
    'Uninstalled.'; return
}

Push-Location $PSScriptRoot
try { cargo build --release -p deskgear-battery; if ($LASTEXITCODE -ne 0) { throw 'Build failed' } } finally { Pop-Location }

New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item (Join-Path $PSScriptRoot 'target\release\deskgear-battery.exe') $exe -Force
Set-ItemProperty $run -Name DeskgearBattery -Value "`"$exe`""
Start-Process $exe

# Windows 11 hides new tray icons; promote ours once Explorer has registered them.
$settings = 'HKCU:\Control Panel\NotifyIconSettings'
for ($i = 0; $i -lt 20; $i++) {
    Start-Sleep -Milliseconds 500
    $ours = Get-ChildItem $settings -ErrorAction SilentlyContinue |
        Where-Object { (Get-ItemProperty $_.PSPath).ExecutablePath -eq $exe }
    if ($ours) { $ours | ForEach-Object { Set-ItemProperty $_.PSPath -Name IsPromoted -Value 1 -Type DWord }; break }
}
"Installed to $exe and started (autostart enabled)."
