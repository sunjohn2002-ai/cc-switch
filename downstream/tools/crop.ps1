param(
    [Parameter(Mandatory = $true)][string]$In,
    [Parameter(Mandatory = $true)][string]$Out,
    [int]$Width = 560
)

# Crop the right-hand column out of a window screenshot (the rail is 320 CSS px =
# 480 physical px at 150% scaling). Keeps the centre column's right edge in frame,
# because "the rail must not fight the existing layout" is the thing under review.
Add-Type -AssemblyName System.Drawing
$src = New-Object System.Drawing.Bitmap($In)
$w = [Math]::Min($Width, $src.Width)
$srcX = $src.Width - $w
$dst = New-Object System.Drawing.Bitmap($w, $src.Height)
$g = [System.Drawing.Graphics]::FromImage($dst)
$srcRect = New-Object System.Drawing.Rectangle($srcX, 0, $w, $src.Height)
$dstRect = New-Object System.Drawing.Rectangle(0, 0, $w, $src.Height)
$g.DrawImage($src, $dstRect, $srcRect, [System.Drawing.GraphicsUnit]::Pixel)
$g.Dispose()
$dst.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$pixels = $dst.GetPixel($dst.Width - 5, [int]($dst.Height / 2))
Write-Output "cropped $Out ($w px, sample pixel RGB $($pixels.R),$($pixels.G),$($pixels.B))"
$dst.Dispose(); $src.Dispose()
