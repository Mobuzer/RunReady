# 生成程序图标：黑白极简、无边框、透明底 —— 「拼合模块 + 对勾」（对应“运行环境集成助手”）
# 输出：assets\icon.ico（多尺寸）、assets\icon-preview.png（256 预览）
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$outDir = Join-Path $root 'assets'
if (-not (Test-Path $outDir)) { New-Item -ItemType Directory -Path $outDir | Out-Null }

function New-Rounded($x, $y, $w, $h, $r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

# 以 1024 画布绘制母版，再高质量缩小到各尺寸
$M = 1024
$bmp = New-Object System.Drawing.Bitmap($M, $M, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::Transparent)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
$black = [System.Drawing.Color]::FromArgb(255, 17, 17, 17)
$brush = New-Object System.Drawing.SolidBrush($black)
$sc = $M / 256.0
# 2x2 网格：左上、右上、左下三块实心圆角模块
$tile = 80; $r = 20
$g.FillPath($brush, (New-Rounded (26 * $sc) (26 * $sc) ($tile * $sc) ($tile * $sc) ($r * $sc)))
$g.FillPath($brush, (New-Rounded (150 * $sc) (26 * $sc) ($tile * $sc) ($tile * $sc) ($r * $sc)))
$g.FillPath($brush, (New-Rounded (26 * $sc) (150 * $sc) ($tile * $sc) ($tile * $sc) ($r * $sc)))
# 右下：对勾（代表“装好 / 校验通过”）
$pen = New-Object System.Drawing.Pen($black, ([single](23 * $sc)))
$pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
$pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
$pen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
$pts = @(
    (New-Object System.Drawing.PointF((146 * $sc), (184 * $sc))),
    (New-Object System.Drawing.PointF((172 * $sc), (208 * $sc))),
    (New-Object System.Drawing.PointF((233 * $sc), (140 * $sc)))
)
$g.DrawLines($pen, [System.Drawing.PointF[]]$pts)
$g.Dispose(); $pen.Dispose(); $brush.Dispose()

# 256 预览
$prev = New-Object System.Drawing.Bitmap(256, 256, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$gp = [System.Drawing.Graphics]::FromImage($prev)
$gp.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$gp.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
$gp.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
$gp.Clear([System.Drawing.Color]::Transparent)
$gp.DrawImage($bmp, (New-Object System.Drawing.Rectangle(0, 0, 256, 256)), 0, 0, $M, $M, [System.Drawing.GraphicsUnit]::Pixel)
$gp.Dispose()
$prev.Save((Join-Path $outDir 'icon-preview.png'), [System.Drawing.Imaging.ImageFormat]::Png)

function Resize-Bmp($src, $size) {
    $b = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $gg = [System.Drawing.Graphics]::FromImage($b)
    $gg.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $gg.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $gg.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $gg.Clear([System.Drawing.Color]::Transparent)
    $gg.DrawImage($src, (New-Object System.Drawing.Rectangle(0, 0, $size, $size)), 0, 0, $src.Width, $src.Height, [System.Drawing.GraphicsUnit]::Pixel)
    $gg.Dispose()
    return $b
}

function Get-DibBytes($bmp32) {
    # 32bpp BGRA DIB（不含 BITMAPFILEHEADER），height 双倍 + AND 掩码全 0
    $w = $bmp32.Width; $h = $bmp32.Height
    $rect = New-Object System.Drawing.Rectangle(0, 0, $w, $h)
    $data = $bmp32.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $stride = $data.Stride
    $raw = New-Object byte[] ($stride * $h)
    [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $raw, 0, $raw.Length)
    $bmp32.UnlockBits($data)
    $ms = New-Object System.IO.MemoryStream
    $bw = New-Object System.IO.BinaryWriter($ms)
    $bw.Write([uint32]40); $bw.Write([int32]$w); $bw.Write([int32]($h * 2))
    $bw.Write([uint16]1); $bw.Write([uint16]32); $bw.Write([uint32]0)
    $bw.Write([uint32]($w * $h * 4)); $bw.Write([int32]0); $bw.Write([int32]0)
    $bw.Write([uint32]0); $bw.Write([uint32]0)
    for ($y = $h - 1; $y -ge 0; $y--) { $bw.Write($raw, $y * $stride, $w * 4) }
    $andStride = [int]([Math]::Ceiling($w / 32.0) * 4)
    $bw.Write((New-Object byte[] ($andStride * $h)))
    $bw.Flush()
    return $ms.ToArray()
}

$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$entries = @()
foreach ($s in $sizes) {
    $sb = Resize-Bmp $bmp $s
    if ($s -ge 256) {
        $ms = New-Object System.IO.MemoryStream
        $sb.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
        $bytes = $ms.ToArray()
    } else {
        $bytes = Get-DibBytes $sb
    }
    $entries += ,@($s, $bytes)
    $sb.Dispose()
}
$bmp.Dispose()

$icoPath = Join-Path $outDir 'icon.ico'
$fs = [System.IO.File]::Create($icoPath)
$wr = New-Object System.IO.BinaryWriter($fs)
$wr.Write([uint16]0); $wr.Write([uint16]1); $wr.Write([uint16]$entries.Count)
$offset = 6 + 16 * $entries.Count
foreach ($e in $entries) {
    $s = $e[0]; $bytes = $e[1]
    $wr.Write([byte]($(if ($s -ge 256) { 0 } else { $s })))
    $wr.Write([byte]($(if ($s -ge 256) { 0 } else { $s })))
    $wr.Write([byte]0); $wr.Write([byte]0)
    $wr.Write([uint16]1); $wr.Write([uint16]32)
    $wr.Write([uint32]$bytes.Length); $wr.Write([uint32]$offset)
    $offset += $bytes.Length
}
foreach ($e in $entries) { $wr.Write([byte[]]$e[1]) }
$wr.Flush(); $fs.Close()
Write-Output ("icon.ico -> {0} ({1} bytes, {2} sizes)" -f $icoPath, (Get-Item $icoPath).Length, $entries.Count)
