[CmdletBinding()]
param([string]$Output)
# Renders the marketing/assets/pulse.svg mark (amber rounded square, teal pulse line) into a multi-size ICO.
# Sizes up to 64 px use 32-bit DIB entries for the widest loader compatibility; 256 px uses PNG.
$ErrorActionPreference = 'Stop'
if (-not $Output) { $Output = Join-Path $PSScriptRoot '..\src\Pulse.Desktop\pulse.ico' }
Add-Type -AssemblyName System.Drawing

function New-PulseBitmap([int]$size) {
    $bitmap = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $g.Clear([System.Drawing.Color]::Transparent)
        $scale = $size / 64.0
        $radius = 17 * $scale
        $path = New-Object System.Drawing.Drawing2D.GraphicsPath
        $d = 2 * $radius
        $path.AddArc(0, 0, $d, $d, 180, 90)
        $path.AddArc($size - $d, 0, $d, $d, 270, 90)
        $path.AddArc($size - $d, $size - $d, $d, $d, 0, 90)
        $path.AddArc(0, $size - $d, $d, $d, 90, 90)
        $path.CloseFigure()
        $fill = New-Object System.Drawing.SolidBrush ([System.Drawing.ColorTranslator]::FromHtml('#f4d58c'))
        $g.FillPath($fill, $path)
        $stroke = [Math]::Max(1.6, 4 * $scale)
        $pen = New-Object System.Drawing.Pen ([System.Drawing.ColorTranslator]::FromHtml('#154e4b')), $stroke
        $pen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
        $pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
        $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
        $points = @(@(10,34), @(20,34), @(27,17), @(37,47), @(44,34), @(54,34)) | ForEach-Object { New-Object System.Drawing.PointF ($_[0] * $scale), ($_[1] * $scale) }
        $g.DrawLines($pen, [System.Drawing.PointF[]]$points)
        $pen.Dispose(); $fill.Dispose(); $path.Dispose()
    } finally { $g.Dispose() }
    return $bitmap
}

function Get-DibBytes([System.Drawing.Bitmap]$bitmap) {
    $size = $bitmap.Width
    $stream = New-Object System.IO.MemoryStream
    $w = New-Object System.IO.BinaryWriter $stream
    # BITMAPINFOHEADER; height is doubled to include the AND mask.
    $w.Write([int]40); $w.Write([int]$size); $w.Write([int]($size * 2)); $w.Write([int16]1); $w.Write([int16]32)
    $w.Write([int]0); $w.Write([int]0); $w.Write([int]0); $w.Write([int]0); $w.Write([int]0); $w.Write([int]0)
    for ($y = $size - 1; $y -ge 0; $y--) {
        for ($x = 0; $x -lt $size; $x++) {
            $c = $bitmap.GetPixel($x, $y)
            $w.Write([byte]$c.B); $w.Write([byte]$c.G); $w.Write([byte]$c.R); $w.Write([byte]$c.A)
        }
    }
    # AND mask: all zero (alpha channel governs transparency); rows padded to 32 bits.
    $maskRow = [int]([Math]::Ceiling($size / 32.0) * 4)
    $w.Write((New-Object byte[] ($maskRow * $size)))
    $w.Flush()
    return $stream.ToArray()
}

$sizes = 16, 20, 24, 32, 40, 48, 64, 256
$images = foreach ($size in $sizes) {
    $bitmap = New-PulseBitmap $size
    try {
        if ($size -eq 256) {
            $png = New-Object System.IO.MemoryStream
            $bitmap.Save($png, [System.Drawing.Imaging.ImageFormat]::Png)
            ,@($size, $png.ToArray())
        } else { ,@($size, (Get-DibBytes $bitmap)) }
    } finally { $bitmap.Dispose() }
}

$file = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $file
$w.Write([int16]0); $w.Write([int16]1); $w.Write([int16]$images.Count)
$offset = 6 + 16 * $images.Count
foreach ($image in $images) {
    $dimension = if ($image[0] -ge 256) { 0 } else { $image[0] }
    $w.Write([byte]$dimension); $w.Write([byte]$dimension); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([int16]1); $w.Write([int16]32); $w.Write([int]$image[1].Length); $w.Write([int]$offset)
    $offset += $image[1].Length
}
foreach ($image in $images) { $w.Write([byte[]]$image[1]) }
$w.Flush()
[IO.File]::WriteAllBytes([IO.Path]::GetFullPath($Output), $file.ToArray())
Write-Output "Wrote $([IO.Path]::GetFullPath($Output)) ($($file.Length) bytes, sizes $($sizes -join ', '))"
