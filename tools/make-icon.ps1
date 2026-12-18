# Draws Purge's app icon with GDI+ and writes, into assets\:
#   purge-256.png      the master
#   purge.ico          16-256 px, PNG-compressed (embedded in purge.exe)
#   purge-64.rgba      64 x 64 straight RGBA (window icon and title bar)
# Run from the repo root:  powershell -ExecutionPolicy Bypass -File tools\make-icon.ps1

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'assets'
New-Item -ItemType Directory -Force $out | Out-Null

function C([string]$hex, [int]$a = 255) {
    $v = [Convert]::ToInt32($hex.TrimStart('#'), 16)
    [System.Drawing.Color]::FromArgb($a, ($v -shr 16) -band 255, ($v -shr 8) -band 255, $v -band 255)
}
function Blend($brush, $colors, $positions) {
    $b = New-Object System.Drawing.Drawing2D.ColorBlend
    $b.Colors = $colors
    $b.Positions = $positions
    $brush.InterpolationColors = $b
}

$S = 256
$bmp = New-Object System.Drawing.Bitmap $S, $S, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = 'AntiAlias'
$g.TextRenderingHint = 'AntiAliasGridFit'
$g.PixelOffsetMode = 'HighQuality'
$g.Clear([System.Drawing.Color]::Transparent)

# --- shadow under the bin ---
$sh = New-Object System.Drawing.Drawing2D.GraphicsPath
$sh.AddEllipse(62, 226, 132, 20)
$shb = New-Object System.Drawing.Drawing2D.PathGradientBrush $sh
$shb.CenterColor = C '000000' 110
$shb.SurroundColors = @(C '000000' 0)
$g.FillPath($shb, $sh)

# --- back of the rim and the dark opening ---
$rimRect = New-Object System.Drawing.RectangleF 56, 88, 144, 32
$rimBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush $rimRect, (C 'B8ECFF'), (C '2C8FD6'), 90.0
$g.FillEllipse($rimBrush, $rimRect)
$open = New-Object System.Drawing.RectangleF 64, 92, 128, 22
$openBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush $open, (C '041627'), (C '0E3A61'), 90.0
$g.FillEllipse($openBrush, $open)

# --- the app window, dropping in (cut at the rim line) ---
$g.SetClip((New-Object System.Drawing.RectangleF 0, 0, 256, 104))
$state = $g.Save()
$g.TranslateTransform(98, 62)
$g.RotateTransform(-16)
$card = New-Object System.Drawing.Drawing2D.GraphicsPath
$cw = 104; $ch = 84; $cr = 12
$x = -$cw / 2; $y = -$ch / 2
$card.AddArc($x, $y, $cr * 2, $cr * 2, 180, 90)
$card.AddArc($x + $cw - $cr * 2, $y, $cr * 2, $cr * 2, 270, 90)
$card.AddArc($x + $cw - $cr * 2, $y + $ch - $cr * 2, $cr * 2, $cr * 2, 0, 90)
$card.AddArc($x, $y + $ch - $cr * 2, $cr * 2, $cr * 2, 90, 90)
$card.CloseFigure()
$cardRect = New-Object System.Drawing.RectangleF $x, $y, $cw, $ch
$cardBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush $cardRect, (C 'FFFFFF'), (C 'C9D1DC'), 90.0
$g.FillPath($cardBrush, $card)
$g.SetClip($card, [System.Drawing.Drawing2D.CombineMode]::Intersect)
$bar = New-Object System.Drawing.RectangleF $x, $y, $cw, 20
$g.FillRectangle((New-Object System.Drawing.Drawing2D.LinearGradientBrush $bar, (C '5B6B80'), (C '3A475A'), 90.0), $bar)
foreach ($i in 0..2) { $g.FillEllipse((New-Object System.Drawing.SolidBrush (C 'E8EEF5')), $x + 10 + $i * 12, $y + 6, 8, 8) }
# Content: two tiles and lines, like a program's window.
$tile = New-Object System.Drawing.SolidBrush (C '4CC2FF')
$g.FillRectangle($tile, $x + 12, $y + 30, 26, 26)
$g.FillRectangle((New-Object System.Drawing.SolidBrush (C 'F4B446')), $x + 12, $y + 60, 26, 12)
$line = New-Object System.Drawing.SolidBrush (C '9AA6B5')
foreach ($i in 0..3) { $g.FillRectangle($line, $x + 46, $y + 32 + $i * 11, 46 - ($i % 2) * 12, 6) }
$g.ResetClip()
$g.SetClip((New-Object System.Drawing.RectangleF -200, -200, 400, 400))
$g.DrawPath((New-Object System.Drawing.Pen (C '1B2A3A' 90), 1.5), $card)
$g.Restore($state)
$g.ResetClip()

# --- the bin body ---
$body = New-Object System.Drawing.Drawing2D.GraphicsPath
$body.AddLine(58, 104, 76, 222)
$body.AddBezier(76, 222, 78, 236, 90, 240, 104, 240)
$body.AddLine(104, 240, 152, 240)
$body.AddBezier(152, 240, 166, 240, 178, 236, 180, 222)
$body.AddLine(180, 222, 198, 104)
$body.AddBezier(198, 104, 170, 122, 86, 122, 58, 104)
$body.CloseFigure()
$bodyRect = New-Object System.Drawing.RectangleF 56, 100, 144, 142
$bodyBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush $bodyRect, (C '000000'), (C '000000'), 0.0
Blend $bodyBrush @((C '0A3F75'), (C '1C7CC8'), (C '58CCFF'), (C '2A93DD'), (C '0A3F75')) @(0.0, 0.22, 0.42, 0.7, 1.0)
$g.FillPath($bodyBrush, $body)
# Vertical ribs.
$g.SetClip($body)
$rib = New-Object System.Drawing.Pen (C '06305A' 70), 3
foreach ($rx in @(86, 106, 128, 150, 170)) {
    $g.DrawLine($rib, $rx, 112, $rx + ($rx - 128) * 0.12, 236)
}
# Gloss down the left side, shade at the bottom.
$gl = New-Object System.Drawing.RectangleF 70, 100, 40, 140
$glb = New-Object System.Drawing.Drawing2D.LinearGradientBrush $gl, (C 'FFFFFF' 0), (C 'FFFFFF' 0), 0.0
Blend $glb @((C 'FFFFFF' 0), (C 'FFFFFF' 120), (C 'FFFFFF' 0)) @(0.0, 0.45, 1.0)
$g.FillRectangle($glb, $gl)
$bot = New-Object System.Drawing.RectangleF 56, 190, 144, 52
$g.FillRectangle((New-Object System.Drawing.Drawing2D.LinearGradientBrush $bot, (C '000000' 0), (C '021A33' 120), 90.0), $bot)
$g.ResetClip()

# --- front lip of the rim ---
$lip = New-Object System.Drawing.Pen (C 'A9E7FF'), 7
$g.DrawArc($lip, 59, 90, 138, 28, 8, 164)
$lipHi = New-Object System.Drawing.Pen (C 'FFFFFF' 150), 2
$g.DrawArc($lipHi, 61, 93, 134, 24, 30, 120)

# --- "P." on the bin ---
$font = New-Object System.Drawing.Font 'Segoe UI', 74, ([System.Drawing.FontStyle]::Bold), ([System.Drawing.GraphicsUnit]::Pixel)
$fmt = [System.Drawing.StringFormat]::GenericTypographic
$sz = $g.MeasureString('P', $font, 1000, $fmt)
$px = 128 - ($sz.Width + 22) / 2
$py = 124
$g.DrawString('P', $font, (New-Object System.Drawing.SolidBrush (C '04213F' 150)), $px + 2, $py + 3, $fmt)
$g.DrawString('P', $font, (New-Object System.Drawing.SolidBrush (C 'FFFFFF')), $px, $py, $fmt)
# The dot sits on the P's baseline (about 76 px below the text origin at this size).
$dx = $px + $sz.Width + 4; $dy = $py + 58
$g.FillEllipse((New-Object System.Drawing.SolidBrush (C '04213F' 150)), $dx + 2, $dy + 3, 18, 18)
$g.FillEllipse((New-Object System.Drawing.SolidBrush (C 'FFC24D')), $dx, $dy, 18, 18)

# --- the arrow sweeping the window into the bin ---
$curve = @((New-Object System.Drawing.PointF 170, 22), (New-Object System.Drawing.PointF 230, 12), (New-Object System.Drawing.PointF 234, 66), (New-Object System.Drawing.PointF 196, 94))
$cap = New-Object System.Drawing.Drawing2D.AdjustableArrowCap 2.4, 2.0, $true
$outline = New-Object System.Drawing.Pen (C '8A3A00'), 22
$outline.StartCap = 'Round'
$outline.CustomEndCap = $cap
$g.DrawBezier($outline, $curve[0], $curve[1], $curve[2], $curve[3])
$arrowRect = New-Object System.Drawing.RectangleF 160, 16, 84, 96
$ab = New-Object System.Drawing.Drawing2D.LinearGradientBrush $arrowRect, (C 'FFD36B'), (C 'F07A1A'), 90.0
$arrow = New-Object System.Drawing.Pen $ab, 16
$arrow.StartCap = 'Round'
$arrow.CustomEndCap = (New-Object System.Drawing.Drawing2D.AdjustableArrowCap 2.6, 2.2, $true)
$g.DrawBezier($arrow, $curve[0], $curve[1], $curve[2], $curve[3])
$hi = New-Object System.Drawing.Pen (C 'FFFFFF' 140), 4
$hi.StartCap = 'Round'; $hi.EndCap = 'Round'
$g.DrawBezier($hi, (New-Object System.Drawing.PointF 176, 17), (New-Object System.Drawing.PointF 222, 10), (New-Object System.Drawing.PointF 228, 42), (New-Object System.Drawing.PointF 222, 58))

$g.Dispose()
$bmp.Save((Join-Path $out 'purge-256.png'), [System.Drawing.Imaging.ImageFormat]::Png)

# --- smaller sizes, scaled from the master ---
function Scaled([int]$n) {
    $b = New-Object System.Drawing.Bitmap $n, $n, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $gg = [System.Drawing.Graphics]::FromImage($b)
    $gg.InterpolationMode = 'HighQualityBicubic'
    $gg.PixelOffsetMode = 'HighQuality'
    $gg.SmoothingMode = 'AntiAlias'
    $gg.DrawImage($bmp, 0, 0, $n, $n)
    $gg.Dispose()
    $b
}
$sizes = @(16, 20, 24, 32, 40, 48, 64, 128, 256)
$pngs = @()
foreach ($n in $sizes) {
    $b = if ($n -eq 256) { $bmp } else { Scaled $n }
    $ms = New-Object System.IO.MemoryStream
    $b.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $pngs += , @($n, $ms.ToArray())
    if ($n -eq 64) {
        $data = $b.LockBits((New-Object System.Drawing.Rectangle 0, 0, 64, 64), 'ReadOnly', ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb))
        $raw = New-Object byte[] (64 * 64 * 4)
        [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $raw, 0, $raw.Length)
        $b.UnlockBits($data)
        for ($i = 0; $i -lt $raw.Length; $i += 4) { $t = $raw[$i]; $raw[$i] = $raw[$i + 2]; $raw[$i + 2] = $t } # BGRA -> RGBA
        [System.IO.File]::WriteAllBytes((Join-Path $out 'purge-64.rgba'), $raw)
    }
}

# --- ICO with PNG-compressed images (Windows Vista and later) ---
$ico = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $ico
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$pngs.Count)
$offset = 6 + 16 * $pngs.Count
foreach ($p in $pngs) {
    $n = $p[0]; $len = $p[1].Length
    $d = if ($n -ge 256) { 0 } else { $n }
    $w.Write([byte]$d); $w.Write([byte]$d); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32); $w.Write([uint32]$len); $w.Write([uint32]$offset)
    $offset += $len
}
foreach ($p in $pngs) { $w.Write([byte[]]$p[1]) }
$w.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $out 'purge.ico'), $ico.ToArray())
"Wrote assets\purge-256.png, purge.ico, purge-64.rgba"
