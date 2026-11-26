# Capture the desktop (or a region of it) to a PNG.
#
# Used by the M0 acceptance run to eyeball window alpha, material and geometry.
#   .\scripts\shot.ps1 -Out shots\full.png
#   .\scripts\shot.ps1 -Out shots\card.png -X 0 -Y 0 -W 420 -H 420 -Scale 2

param(
    [string]$Out = "$env:TEMP\glance-shot.png",
    [int]$X = -2147483648,
    [int]$Y = -2147483648,
    [int]$W = 0,
    [int]$H = 0,
    [int]$Scale = 1
)

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing

$virtual = [System.Windows.Forms.SystemInformation]::VirtualScreen
if ($W -le 0) { $W = $virtual.Width; $X = $virtual.X }
if ($H -le 0) { $H = $virtual.Height; $Y = $virtual.Y }
if ($X -eq -2147483648) { $X = $virtual.X }
if ($Y -eq -2147483648) { $Y = $virtual.Y }

$bitmap = New-Object System.Drawing.Bitmap $W, $H
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$graphics.CopyFromScreen($X, $Y, 0, 0, $bitmap.Size)
$graphics.Dispose()

$target = $bitmap
if ($Scale -gt 1) {
    $target = New-Object System.Drawing.Bitmap ($W * $Scale), ($H * $Scale)
    $scaled = [System.Drawing.Graphics]::FromImage($target)
    $scaled.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::NearestNeighbor
    $scaled.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::Half
    $scaled.DrawImage($bitmap, 0, 0, $W * $Scale, $H * $Scale)
    $scaled.Dispose()
}

$directory = Split-Path -Parent $Out
if ($directory -and -not (Test-Path $directory)) {
    New-Item -ItemType Directory -Path $directory -Force | Out-Null
}

$target.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$target.Dispose()
if ($target -ne $bitmap) { $bitmap.Dispose() }

Write-Output "$Out ($W x $H, scale ${Scale}x)"
