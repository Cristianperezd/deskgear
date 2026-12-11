# Installs deskgear-battery to %LOCALAPPDATA%\deskgear, enables autostart, launches it and
# pins its icons to the taskbar (instead of the ^ overflow).
# Usage:  powershell -ExecutionPolicy Bypass -File install.ps1              (install / update)
#         powershell -ExecutionPolicy Bypass -File install.ps1 -FromRelease (download, no Rust needed)
#         powershell -ExecutionPolicy Bypass -File install.ps1 -Uninstall
# Without -FromRelease it builds from source when cargo is available, and downloads otherwise.
param([switch]$Uninstall, [switch]$FromRelease)
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'deskgear'
$exe = Join-Path $dir 'deskgear-battery.exe'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$release = 'https://github.com/Cristianperezd/deskgear/releases/latest/download'

Get-Process deskgear-battery -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 500

if ($Uninstall) {
    Remove-ItemProperty $run -Name DeskgearBattery -ErrorAction SilentlyContinue
    Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
    'Uninstalled.'; return
}

New-Item -ItemType Directory -Force $dir | Out-Null
if (-not $FromRelease -and (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Push-Location $PSScriptRoot
    try { cargo build --release -p deskgear-battery; if ($LASTEXITCODE -ne 0) { throw 'Build failed' } } finally { Pop-Location }
    Copy-Item (Join-Path $PSScriptRoot 'target\release\deskgear-battery.exe') $exe -Force
} else {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $tmp = "$exe.download"
    Invoke-WebRequest "$release/deskgear-battery.exe" -OutFile $tmp -UseBasicParsing
    $sums = (Invoke-WebRequest "$release/SHA256SUMS.txt" -UseBasicParsing).Content
    if ($sums -is [byte[]]) { $sums = [Text.Encoding]::UTF8.GetString($sums) }
    $expected = ($sums -split "`n" | Where-Object { $_ -match 'deskgear-battery\.exe' }) -replace '\s.*$', ''
    if ((Get-FileHash $tmp).Hash -ne $expected.Trim()) { Remove-Item $tmp; throw 'Checksum mismatch, nothing was installed' }
    Move-Item $tmp $exe -Force
}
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
