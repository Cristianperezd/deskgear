# Generates THIRD_PARTY_LICENSES.txt for the crates compiled into deskgear-battery.exe,
# plus the extra notices in licenses/ (bundled C code).
# Requires: cargo install cargo-about --locked --features cli
param([string]$Out = "THIRD_PARTY_LICENSES.txt")

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    cargo about generate --fail --locked -o $Out about.txt.hbs
    if ($LASTEXITCODE -ne 0) { throw "cargo about failed ($LASTEXITCODE)" }

    $extra = Get-ChildItem licenses -Filter *.txt | Sort-Object Name
    $sep = "-" * 80
    $text = foreach ($f in $extra) {
        ""
        $sep
        (Get-Content -Raw $f.FullName).TrimEnd()
        ""
    }
    Add-Content -Path $Out -Value $text -Encoding utf8
    Write-Host "Wrote $Out"
}
finally {
    Pop-Location
}
