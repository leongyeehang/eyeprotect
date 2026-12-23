# Draws the logo: crates\app\assets\eyeprotect.ico, docs\logo.png and installer\side.png.
# Only needed after changing the drawing, because the files are kept in git.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
Add-Type -AssemblyName System.Drawing

function New-Brush($hex) { New-Object Drawing.SolidBrush ([Drawing.ColorTranslator]::FromHtml($hex)) }

function New-Logo([int]$size) {
    $image = New-Object Drawing.Bitmap $size, $size
    $g = [Drawing.Graphics]::FromImage($image)
    $g.SmoothingMode = 'AntiAlias'
    $g.PixelOffsetMode = 'HighQuality'
    $g.ScaleTransform($size / 256, $size / 256)

    # The break screen's dark blue, as a rounded tile.
    $tile = New-Object Drawing.Drawing2D.GraphicsPath
    $d = 112
    $tile.AddArc(0, 0, $d, $d, 180, 90)
    $tile.AddArc(256 - $d, 0, $d, $d, 270, 90)
    $tile.AddArc(256 - $d, 256 - $d, $d, $d, 0, 90)
    $tile.AddArc(0, 256 - $d, $d, $d, 90, 90)
    $tile.CloseFigure()
    $g.FillPath((New-Brush '#172B3D'), $tile)

    # The same eye as on the break screen, with the iris in the tray icon's green.
    $eye = New-Object Drawing.Drawing2D.GraphicsPath
    $eye.AddBezier(20, 128, 84, 24, 172, 24, 236, 128)
    $eye.AddBezier(236, 128, 172, 232, 84, 232, 20, 128)
    $eye.CloseFigure()
    $g.FillPath((New-Brush '#DBE4E9'), $eye)
    $g.FillEllipse((New-Brush '#35B384'), 74, 74, 108, 108)
    $g.FillEllipse((New-Brush '#172B3D'), 102, 102, 52, 52)
    # Too small to see as a dot below this size.
    if ($size -ge 32) { $g.FillEllipse((New-Brush '#F4CF8A'), 137, 93, 24, 24) }
    $g.Dispose()
    $image
}

function Get-Png($image) {
    $stream = New-Object IO.MemoryStream
    $image.Save($stream, [Drawing.Imaging.ImageFormat]::Png)
    , $stream.ToArray()
}

# An .ico file is a list of sizes followed by the pictures, here all PNG to keep it small.
$sizes = 16, 20, 24, 32, 40, 48, 64, 256
$pictures = foreach ($size in $sizes) { , (Get-Png (New-Logo $size)) }
$stream = New-Object IO.MemoryStream
$out = New-Object IO.BinaryWriter $stream
foreach ($n in 0, 1, $sizes.Count) { $out.Write([uint16]$n) }
$at = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $side = [byte]($sizes[$i] % 256) # 0 means 256
    $out.Write([byte[]]($side, $side, 0, 0))
    $out.Write([uint16]1)
    $out.Write([uint16]32)
    $out.Write([uint32]$pictures[$i].Length)
    $out.Write([uint32]$at)
    $at += $pictures[$i].Length
}
foreach ($picture in $pictures) { $out.Write([byte[]]$picture) }
[IO.File]::WriteAllBytes("$PWD\crates\app\assets\eyeprotect.ico", $stream.ToArray())
[IO.File]::WriteAllBytes("$PWD\docs\logo.png", (Get-Png (New-Logo 256)))

# The picture beside the last page of the installer.
$side = New-Object Drawing.Bitmap 328, 628
$g = [Drawing.Graphics]::FromImage($side)
$g.Clear([Drawing.ColorTranslator]::FromHtml("#172B3D"))
$g.DrawImage((New-Logo 256), 36, 186, 256, 256)
$g.Dispose()
[IO.File]::WriteAllBytes("$PWD\installer\side.png", (Get-Png $side))
Get-Item crates\app\assets\eyeprotect.ico, docs\logo.png, installer\side.png | Select-Object Name, Length
