# Regenerates the README images using the app's own icon renderer.
# Usage (from the repo root, after `cargo build --release`):
#   powershell -ExecutionPolicy Bypass -File docs\images\make-images.ps1
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
$exe = Join-Path $root 'target\release\deskgear-battery.exe'
$out = $PSScriptRoot
$S = 4                      # render scale (4x of a 100%-DPI taskbar)
$ICON = 16 * $S             # tray icon size at this scale
$tmp = Join-Path $env:TEMP "deskgear-icons-$PID"
New-Item -ItemType Directory -Force $tmp | Out-Null
& $exe --export-icons $tmp $ICON
Start-Sleep -Milliseconds 800

function Get-Icon($name) {
    $bytes = [IO.File]::ReadAllBytes((Join-Path $tmp "$name.bgra"))
    $bmp = New-Object Drawing.Bitmap $ICON, $ICON, ([Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $data = $bmp.LockBits((New-Object Drawing.Rectangle 0, 0, $ICON, $ICON), 'WriteOnly', $bmp.PixelFormat)
    [Runtime.InteropServices.Marshal]::Copy($bytes, 0, $data.Scan0, $bytes.Length)
    $bmp.UnlockBits($data)
    $bmp
}

function New-Canvas($w, $h, $bg) {
    $bmp = New-Object Drawing.Bitmap $w, $h
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'; $g.TextRenderingHint = 'AntiAliasGridFit'; $g.InterpolationMode = 'HighQualityBicubic'
    $g.Clear($bg)
    return $bmp, $g
}

function RoundRect($x, $y, $w, $h, $r) {
    $p = New-Object Drawing.Drawing2D.GraphicsPath
    $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90); $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90); $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure(); $p
}

$themes = @{
    dark  = @{ bar = [Drawing.Color]::FromArgb(255, 28, 28, 28); fg = [Drawing.Color]::White; dim = [Drawing.Color]::FromArgb(255, 160, 160, 160)
               hover = [Drawing.Color]::FromArgb(22, 255, 255, 255); pop = [Drawing.Color]::FromArgb(255, 44, 44, 44); border = [Drawing.Color]::FromArgb(255, 70, 70, 70)
               page = [Drawing.Color]::FromArgb(255, 13, 17, 23); sep = [Drawing.Color]::FromArgb(255, 70, 70, 70) }
    light = @{ bar = [Drawing.Color]::FromArgb(255, 238, 238, 238); fg = [Drawing.Color]::Black; dim = [Drawing.Color]::FromArgb(255, 95, 95, 95)
               hover = [Drawing.Color]::FromArgb(22, 0, 0, 0); pop = [Drawing.Color]::FromArgb(255, 249, 249, 249); border = [Drawing.Color]::FromArgb(255, 215, 215, 215)
               page = [Drawing.Color]::FromArgb(255, 255, 255, 255); sep = [Drawing.Color]::FromArgb(255, 220, 220, 220) }
}
$mdl = New-Object Drawing.Font 'Segoe MDL2 Assets', (8 * $S), ([Drawing.GraphicsUnit]::Pixel)
$ui = New-Object Drawing.Font 'Segoe UI', (9 * $S), ([Drawing.GraphicsUnit]::Pixel)
$uiSmall = New-Object Drawing.Font 'Segoe UI', (8.5 * $S), ([Drawing.GraphicsUnit]::Pixel)
$uiBold = New-Object Drawing.Font 'Segoe UI Semibold', (9 * $S), ([Drawing.GraphicsUnit]::Pixel)

function Draw-Popup($g, $t, $x, $y, $w, $h) {
    $shadow = RoundRect ($x + 2) ($y + 4) $w $h (6 * $S / 2)
    $g.FillPath((New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(40, 0, 0, 0))), $shadow)
    $path = RoundRect $x $y $w $h (6 * $S / 2)
    $g.FillPath((New-Object Drawing.SolidBrush $t.pop), $path)
    $g.DrawPath((New-Object Drawing.Pen $t.border, 2), $path)
}

# ---------------------------------------------------------------- taskbar + tooltip
function Make-Taskbar($theme, $headsetState, $mouseState, $micState, $tipFor, $tipText) {
    $t = $themes[$theme]
    $barH = 48 * $S; $w = 330 * $S; $tipSpace = 40 * $S; $h = $barH + $tipSpace
    $bmp, $g = New-Canvas $w $h ([Drawing.Color]::Transparent)
    $g.FillRectangle((New-Object Drawing.SolidBrush $t.bar), 0, $tipSpace, $w, $barH)
    $fg = New-Object Drawing.SolidBrush $t.fg
    $cy = $tipSpace + $barH / 2
    $slot = 24 * $S; $x = 12 * $S
    $sf = New-Object Drawing.StringFormat; $sf.Alignment = 'Center'; $sf.LineAlignment = 'Center'

    # overflow chevron
    $g.DrawString([string][char]0xE70E, $mdl, $fg, (New-Object Drawing.RectangleF $x, ($cy - $slot / 2), $slot, $slot), $sf); $x += $slot + 4 * $S
    $iconX = @{}
    foreach ($kind in "headset", "mouse", "mic") {
        $state = switch ($kind) { "headset" { $headsetState } "mouse" { $mouseState } default { $micState } }
        $iconX[$kind] = $x
        if ($tipFor -eq $kind) {
            $g.FillPath((New-Object Drawing.SolidBrush $t.hover), (RoundRect ($x - 4 * $S) ($cy - 16 * $S) ($slot + 8 * $S) (32 * $S) (4 * $S)))
        }
        $img = Get-Icon "${kind}_${theme}_$state"
        $g.DrawImage($img, [int]($x + ($slot - $ICON) / 2), [int]($cy - $ICON / 2), $ICON, $ICON)
        $x += $slot + 8 * $S
    }
    # network, volume, battery-less desktop glyphs
    foreach ($glyph in 0xE701, 0xE767) {
        $g.DrawString([string][char]$glyph, $mdl, $fg, (New-Object Drawing.RectangleF $x, ($cy - $slot / 2), $slot, $slot), $sf); $x += $slot
    }
    # clock
    $x += 8 * $S
    $sfR = New-Object Drawing.StringFormat; $sfR.Alignment = 'Far'; $sfR.LineAlignment = 'Center'
    $g.DrawString("12:30`n11/12/2026", $uiSmall, $fg, (New-Object Drawing.RectangleF $x, ($tipSpace), ($w - $x - 12 * $S), $barH), $sfR)

    # tooltip above the hovered icon
    if ($tipFor) {
        $size = $g.MeasureString($tipText, $ui)
        $tw = $size.Width + 16 * $S; $th = $size.Height + 8 * $S
        $tx = [Math]::Max(4 * $S, [Math]::Min($w - $tw - 4 * $S, $iconX[$tipFor] + $slot / 2 - $tw / 2))
        Draw-Popup $g $t $tx (4 * $S) $tw $th
        $g.DrawString($tipText, $ui, $fg, (New-Object Drawing.RectangleF $tx, (4 * $S), $tw, $th), $sf)
    }
    $bmp.Save((Join-Path $out "taskbar-$theme.png"), [Drawing.Imaging.ImageFormat]::Png)
}

# ---------------------------------------------------------------- right-click menu
function Make-Menu($theme) {
    $t = $themes[$theme]
    $items = @(
        @{ text = 'PRO X 2 LIGHTSPEED: 83%, ~41 h left'; info = $true },
        @{ text = 'MCHOSE K7 Ultra: 51% (charging)'; info = $true },
        @{ text = 'Microphone (PRO X 2 LIGHTSPEED): live'; info = $true },
        @{ sep = $true },
        @{ text = 'Refresh now' },
        @{ text = 'Start with Windows'; check = $true },
        @{ text = 'Exit' }
    )
    $w = 300 * $S; $itemH = 28 * $S; $sepH = 9 * $S; $pad = 6 * $S
    $h = $pad * 2; foreach ($i in $items) { $h += if ($i.sep) { $sepH } else { $itemH } }
    $bmp, $g = New-Canvas ($w + 8 * $S) ($h + 8 * $S) ([Drawing.Color]::Transparent)
    Draw-Popup $g $t (2 * $S) (2 * $S) $w $h
    $y = 2 * $S + $pad
    $sf = New-Object Drawing.StringFormat; $sf.LineAlignment = 'Center'
    foreach ($i in $items) {
        if ($i.sep) {
            $g.FillRectangle((New-Object Drawing.SolidBrush $t.sep), (2 * $S + 4 * $S), ($y + $sepH / 2), ($w - 8 * $S), $S / 2); $y += $sepH; continue
        }
        $brush = New-Object Drawing.SolidBrush ($(if ($i.info) { $t.dim } else { $t.fg }))
        if ($i.check) {
            $g.DrawString([string][char]0xE73E, (New-Object Drawing.Font 'Segoe MDL2 Assets', (7 * $S), ([Drawing.GraphicsUnit]::Pixel)), $brush, (New-Object Drawing.RectangleF (10 * $S), $y, (20 * $S), $itemH), $sf)
        }
        $g.DrawString($i.text, $ui, $brush, (New-Object Drawing.RectangleF (32 * $S), $y, ($w - 36 * $S), $itemH), $sf)
        $y += $itemH
    }
    $bmp.Save((Join-Path $out "menu-$theme.png"), [Drawing.Imaging.ImageFormat]::Png)
}

# ---------------------------------------------------------------- states table
function Make-States($theme) {
    $t = $themes[$theme]
    $cols = @(@('full', 'Full'), @('good', 'Good'), @('mid', 'Medium'), @('low', 'Low'), @('charging', 'Charging'), @('settling', 'Settling'), @('stale', 'Last reading'), @('off', 'Off / no data'))
    $labelW = 90 * $S; $cellW = 74 * $S; $rowH = 40 * $S; $headH = 26 * $S
    $w = $labelW + $cols.Count * $cellW + 8 * $S; $h = $headH + 2 * $rowH + 8 * $S
    $bmp, $g = New-Canvas $w $h $t.bar
    $fg = New-Object Drawing.SolidBrush $t.fg; $dim = New-Object Drawing.SolidBrush $t.dim
    $sf = New-Object Drawing.StringFormat; $sf.Alignment = 'Center'; $sf.LineAlignment = 'Center'
    $sfL = New-Object Drawing.StringFormat; $sfL.LineAlignment = 'Center'
    for ($c = 0; $c -lt $cols.Count; $c++) {
        $g.DrawString($cols[$c][1], $uiSmall, $dim, (New-Object Drawing.RectangleF ($labelW + $c * $cellW), (4 * $S), $cellW, $headH), $sf)
    }
    $r = 0
    foreach ($kind in @(@('headset', 'Headset'), @('mouse', 'Mouse'))) {
        $y = $headH + 4 * $S + $r * $rowH
        $g.DrawString($kind[1], $uiBold, $fg, (New-Object Drawing.RectangleF (12 * $S), $y, $labelW, $rowH), $sfL)
        for ($c = 0; $c -lt $cols.Count; $c++) {
            $img = Get-Icon "$($kind[0])_${theme}_$($cols[$c][0])"
            $g.DrawImage($img, [int]($labelW + $c * $cellW + ($cellW - $ICON) / 2), [int]($y + ($rowH - $ICON) / 2), $ICON, $ICON)
        }
        $r++
    }
    $bmp.Save((Join-Path $out "states-$theme.png"), [Drawing.Imaging.ImageFormat]::Png)
}

Make-Taskbar 'dark' 'good' 'mid' 'muted' 'mic' 'Microphone (PRO X 2 LIGHTSPEED): MUTED'
Make-Taskbar 'light' 'good' 'charging' 'live' 'mouse' 'MCHOSE K7 Ultra: 51% (charging)'
foreach ($th in 'dark', 'light') { Make-Menu $th; Make-States $th }
Remove-Item $tmp -Recurse -Force
"Images written to $out"
