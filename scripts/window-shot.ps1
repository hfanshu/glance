# Capture a single top-level window's own content by HWND.
#
# Unlike a screen grab this ignores z-order, so it answers "is the widget window
# painting anything?" even when a full-screen app covers the desktop.
#   .\scripts\window-shot.ps1 -Hwnd 123456 -Out shots\clock.png

param(
    [Parameter(Mandatory = $true)][int64]$Hwnd,
    [string]$Out = "$env:TEMP\glance-window.png",
    [int]$Scale = 1
)

Add-Type -AssemblyName System.Drawing

if (-not ("Win32WindowCapture" -as [type])) {
    Add-Type -Namespace '' -Name 'Win32WindowCapture' -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)]
public struct RECT { public int Left, Top, Right, Bottom; }

[StructLayout(LayoutKind.Sequential)]
public struct POINT { public int X, Y; }

[StructLayout(LayoutKind.Sequential)]
public struct SIZE { public int CX, CY; }

[DllImport("user32.dll")]
public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);

[DllImport("user32.dll")]
public static extern bool GetClientRect(IntPtr hWnd, out RECT rect);

[DllImport("user32.dll")]
public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint nFlags);

[DllImport("dwmapi.dll")]
public static extern int DwmGetWindowAttribute(IntPtr hwnd, int attr, out RECT value, int size);
'@
}

$handle = [IntPtr]$Hwnd
$rect = New-Object Win32WindowCapture+RECT
if (-not [Win32WindowCapture]::GetWindowRect($handle, [ref]$rect)) {
    throw "GetWindowRect failed for hwnd $Hwnd"
}

$width = $rect.Right - $rect.Left
$height = $rect.Bottom - $rect.Top
if ($width -le 0 -or $height -le 0) { throw "window has zero size: ${width}x${height}" }

$bitmap = New-Object System.Drawing.Bitmap $width, $height
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$hdc = $graphics.GetHdc()
# 2 = PW_RENDERFULLCONTENT, required for DWM-composited surfaces.
$ok = [Win32WindowCapture]::PrintWindow($handle, $hdc, 2)
$graphics.ReleaseHdc($hdc)
$graphics.Dispose()

if (-not $ok) {
    $hdc2 = [System.Drawing.Graphics]::FromImage($bitmap).GetHdc()
    $ok = [Win32WindowCapture]::PrintWindow($handle, $hdc2, 0)
}

$target = $bitmap
if ($Scale -gt 1) {
    $target = New-Object System.Drawing.Bitmap ($width * $Scale), ($height * $Scale)
    $scaled = [System.Drawing.Graphics]::FromImage($target)
    $scaled.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::NearestNeighbor
    $scaled.DrawImage($bitmap, 0, 0, $width * $Scale, $height * $Scale)
    $scaled.Dispose()
}

$directory = Split-Path -Parent $Out
if ($directory -and -not (Test-Path $directory)) { New-Item -ItemType Directory -Path $directory -Force | Out-Null }

$target.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$target.Dispose()
if ($target -ne $bitmap) { $bitmap.Dispose() }

Write-Output "$Out (hwnd=$Hwnd, ${width}x${height}, printWindow=$ok)"
