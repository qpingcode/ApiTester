# Draws the app icon and writes assets/icon.ico (16-256 px, PNG frames) and assets/icon.png.
# Re-run after changing the design; the build embeds assets/icon.ico.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot -Parent
$assets = Join-Path $root 'assets'
New-Item -ItemType Directory -Force $assets | Out-Null

function New-RoundedPath([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $path = [System.Drawing.Drawing2D.GraphicsPath]::new()
    $d = $r * 2
    $path.AddArc($x, $y, $d, $d, 180, 90)
    $path.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $path.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $path.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    $path
}

# A blue rounded tile with white braces and a green "send" arrow between them.
function New-IconBitmap([int]$size) {
    $bitmap = [System.Drawing.Bitmap]::new($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bitmap)
    $g.SmoothingMode = 'AntiAlias'
    $g.TextRenderingHint = 'AntiAliasGridFit'
    $g.Clear([System.Drawing.Color]::Transparent)
    $inset = [Math]::Max(0.5, $size * 0.04)
    $tile = New-RoundedPath $inset $inset ($size - 2 * $inset) ($size - 2 * $inset) ($size * 0.22)
    $gradient = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
        [System.Drawing.PointF]::new(0, 0), [System.Drawing.PointF]::new($size, $size),
        [System.Drawing.Color]::FromArgb(255, 77, 148, 255), [System.Drawing.Color]::FromArgb(255, 36, 84, 214))
    $g.FillPath($gradient, $tile)

    $white = [System.Drawing.Pen]::new([System.Drawing.Color]::White, [Math]::Max(1.5, $size * 0.085))
    $white.StartCap = 'Round'; $white.EndCap = 'Round'; $white.LineJoin = 'Round'
    $s = $size
    # Left brace "<" and right brace ">"
    $g.DrawLines($white, [System.Drawing.PointF[]]@(
        [System.Drawing.PointF]::new($s * 0.34, $s * 0.30), [System.Drawing.PointF]::new($s * 0.20, $s * 0.50),
        [System.Drawing.PointF]::new($s * 0.34, $s * 0.70)))
    $g.DrawLines($white, [System.Drawing.PointF[]]@(
        [System.Drawing.PointF]::new($s * 0.66, $s * 0.30), [System.Drawing.PointF]::new($s * 0.80, $s * 0.50),
        [System.Drawing.PointF]::new($s * 0.66, $s * 0.70)))
    # Green play/send triangle in the middle
    $green = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(255, 98, 220, 160))
    $g.FillPolygon($green, [System.Drawing.PointF[]]@(
        [System.Drawing.PointF]::new($s * 0.43, $s * 0.37), [System.Drawing.PointF]::new($s * 0.61, $s * 0.50),
        [System.Drawing.PointF]::new($s * 0.43, $s * 0.63)))
    $g.Dispose()
    $bitmap
}

$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$frames = foreach ($size in $sizes) {
    $bitmap = New-IconBitmap $size
    $stream = [System.IO.MemoryStream]::new()
    $bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
    if ($size -eq 256) { $bitmap.Save((Join-Path $assets 'icon.png'), [System.Drawing.Imaging.ImageFormat]::Png) }
    $bitmap.Dispose()
    , @($size, $stream.ToArray())
}

# ICO container: header, one directory entry per frame, then the PNG data.
$out = [System.IO.MemoryStream]::new()
$writer = [System.IO.BinaryWriter]::new($out)
$writer.Write([UInt16]0); $writer.Write([UInt16]1); $writer.Write([UInt16]$frames.Count)
$offset = 6 + 16 * $frames.Count
foreach ($frame in $frames) {
    $size = $frame[0]; $data = $frame[1]
    $dimension = if ($size -ge 256) { 0 } else { $size }
    $writer.Write([byte]$dimension); $writer.Write([byte]$dimension)
    $writer.Write([byte]0); $writer.Write([byte]0)
    $writer.Write([UInt16]1); $writer.Write([UInt16]32)
    $writer.Write([UInt32]$data.Length); $writer.Write([UInt32]$offset)
    $offset += $data.Length
}
foreach ($frame in $frames) { $writer.Write([byte[]]$frame[1]) }
$writer.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $assets 'icon.ico'), $out.ToArray())
Write-Host "Wrote $(Join-Path $assets 'icon.ico')"
