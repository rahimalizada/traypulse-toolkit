# Renders every logo and Store image from the SVG sources in this folder:
# the exe and installer icon, the MSIX logos and the Store listing art.
# Needs Node.js; sharp-cli runs through npx and installs nothing globally.
# Usage: .\assets\logo\render.ps1
$ErrorActionPreference = 'Stop'

$logo = $PSScriptRoot
$root = Split-Path (Split-Path $logo)
$sharp = @('-y', 'sharp-cli@6.1.0')
# The icon SVG is 128 units wide; a high density renders it large first, so
# every size is scaled down and stays sharp. The art SVGs are already full size.

function Export-Png([string]$Svg, [string]$Out, [int]$Width, [int]$Height, [int]$Density = 1152) {
  & npx @sharp -i "$logo\$Svg" -o $Out -f png --density $Density resize $Width $Height --fit inside | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "sharp failed for $Out" }
}

Export-Png icon.svg "$root\installer\msix\Square150x150Logo.png" 150 150
Export-Png icon.svg "$root\installer\msix\Square44x44Logo.png" 44 44
Export-Png icon.svg "$root\installer\msix\StoreLogo.png" 50 50
Export-Png icon.svg "$root\assets\store\app-tile-300.png" 300 300
Export-Png box-art.svg "$root\assets\store\box-art-2160.png" 2160 2160 72
Export-Png poster.svg "$root\assets\store\poster-art-1440x2160.png" 1440 2160 72

# Converts a PNG to the bitmap form an .ico uses: a BITMAPINFOHEADER with
# double height, 32-bit BGRA rows bottom-up, then an all-zero AND mask (the
# alpha channel already says what is transparent).
function ConvertTo-IcoBitmap([string]$Png) {
  Add-Type -AssemblyName System.Drawing
  $bitmap = [Drawing.Bitmap]::new($Png)
  try {
    $size = $bitmap.Width
    $stream = [IO.MemoryStream]::new()
    $writer = [IO.BinaryWriter]::new($stream)
    $writer.Write([uint32]40)
    $writer.Write([int32]$size)
    $writer.Write([int32]($size * 2))
    $writer.Write([uint16]1)
    $writer.Write([uint16]32)
    $writer.Write([uint32]0)
    $writer.Write([uint32]0)
    $writer.Write([int32]0)
    $writer.Write([int32]0)
    $writer.Write([uint32]0)
    $writer.Write([uint32]0)
    for ($y = $size - 1; $y -ge 0; $y--) {
      for ($x = 0; $x -lt $size; $x++) {
        $c = $bitmap.GetPixel($x, $y)
        $writer.Write([byte[]]($c.B, $c.G, $c.R, $c.A))
      }
    }
    # Each mask row is padded to a multiple of 4 bytes.
    $writer.Write([byte[]]::new([math]::Ceiling($size / 32) * 4 * $size))
    $writer.Flush()
    # The comma keeps PowerShell from unrolling the bytes into an object array.
    , $stream.ToArray()
  } finally {
    $bitmap.Dispose()
  }
}

# An .ico is a small header, one directory entry per size, then each image:
# bitmaps for the small sizes and a PNG for 256, the form every Windows tool
# reads. Windows picks the closest size for the tray, Explorer and Start.
$sizes = 16, 20, 24, 32, 40, 48, 64, 256
$work = Join-Path ([IO.Path]::GetTempPath()) 'ai-traypulse-ico'
New-Item -ItemType Directory -Force $work | Out-Null
try {
  $images = foreach ($size in $sizes) {
    $file = "$work\$size.png"
    Export-Png icon.svg $file $size $size
    if ($size -ge 256) { , [IO.File]::ReadAllBytes($file) } else { , [byte[]](ConvertTo-IcoBitmap $file) }
  }
  $stream = [IO.MemoryStream]::new()
  $writer = [IO.BinaryWriter]::new($stream)
  $writer.Write([uint16]0)
  $writer.Write([uint16]1)
  $writer.Write([uint16]$sizes.Count)
  $offset = 6 + 16 * $sizes.Count
  for ($i = 0; $i -lt $sizes.Count; $i++) {
    $edge = if ($sizes[$i] -ge 256) { 0 } else { $sizes[$i] }
    $writer.Write([byte]$edge)
    $writer.Write([byte]$edge)
    $writer.Write([byte]0)
    $writer.Write([byte]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]32)
    $writer.Write([uint32]$images[$i].Length)
    $writer.Write([uint32]$offset)
    $offset += $images[$i].Length
  }
  foreach ($image in $images) { $writer.Write($image) }
  $writer.Flush()
  [IO.File]::WriteAllBytes("$root\assets\traypulse-toolkit.ico", $stream.ToArray())
} finally {
  Remove-Item -Recurse -Force $work
}
