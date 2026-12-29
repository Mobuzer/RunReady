# 生成「运行环境集成助手」程序图标全套资产
# 方案：透明底、黑白极简、无边框 —— 拼合模块（集成各类运行环境）+ 对勾（检测/补齐/校验通过）
# 输出：
#   assets\icon.svg / icon-white.svg           标准矢量母版（256 网格）
#   assets\icon-<size>.png                     16/20/24/32/40/48/64/128/256 各尺寸预览
#   assets\icon.ico                            主图标（9 尺寸；16-32 使用小尺寸加粗母版，40+ 使用标准母版）
#   assets\icon-white.ico / icon-white-64.png  反白版（深色任务栏/深色背景）
#   assets\icon-preview.png / icon-white-preview.png  256 预览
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

# 在 1024 画布上绘制母版。
# kind = standard：256 设计网格（方块 86 / 间距 28 / 圆角 22 / 对勾线宽 26）——用于 40px 及以上
# kind = compact ：16 设计网格（方块 6 / 间距 2 / 圆角 1.6 / 对勾线宽 2.1）——用于 16-32px 小尺寸，加粗更清晰
function New-MarkBitmap([string]$kind, [System.Drawing.Color]$color, [int]$M = 1024) {
    $bmp = New-Object System.Drawing.Bitmap($M, $M, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $brush = New-Object System.Drawing.SolidBrush($color)
    $pen = New-Object System.Drawing.Pen($color)
    $pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $pen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
    if ($kind -eq 'compact') {
        $s = $M / 16.0
        $tile = 6.0; $gap = 2.0; $r = 1.6; $stroke = 2.1
        $x1 = 1.0; $x2 = 9.0; $y1 = 1.0; $y2 = 9.0
        $pts = @(
            (New-Object System.Drawing.PointF((9.9 * $s), (11.6 * $s))),
            (New-Object System.Drawing.PointF((11.5 * $s), (13.1 * $s))),
            (New-Object System.Drawing.PointF((14.2 * $s), (9.7 * $s)))
        )
    } else {
        $s = $M / 256.0
        $tile = 86.0; $gap = 28.0; $r = 22.0; $stroke = 26.0
        $x1 = 28.0; $x2 = 142.0; $y1 = 28.0; $y2 = 142.0
        $pts = @(
            (New-Object System.Drawing.PointF((155.0 * $s), (187.0 * $s))),
            (New-Object System.Drawing.PointF((177.0 * $s), (208.0 * $s))),
            (New-Object System.Drawing.PointF((220.0 * $s), (150.0 * $s)))
        )
    }
    $g.FillPath($brush, (New-Rounded ($x1 * $s) ($y1 * $s) ($tile * $s) ($tile * $s) ($r * $s)))
    $g.FillPath($brush, (New-Rounded ($x2 * $s) ($y1 * $s) ($tile * $s) ($tile * $s) ($r * $s)))
    $g.FillPath($brush, (New-Rounded ($x1 * $s) ($y2 * $s) ($tile * $s) ($tile * $s) ($r * $s)))
    $pen.Width = [single]($stroke * $s)
    $g.DrawLines($pen, [System.Drawing.PointF[]]$pts)
    $g.Dispose(); $pen.Dispose(); $brush.Dispose()
    return $bmp
}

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

function Save-Ico([string]$path, $sizes, $stdMaster, $smallMaster) {
    $entries = @()
    foreach ($s in $sizes) {
        $master = if ($s -le 32) { $smallMaster } else { $stdMaster }
        $sb = Resize-Bmp $master ([int]$s)
        if ($s -ge 256) {
            $ms = New-Object System.IO.MemoryStream
            $sb.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
            $bytes = $ms.ToArray()
        } else {
            $bytes = Get-DibBytes $sb
        }
        $entries += , @($s, $bytes)
        $sb.Dispose()
    }
    $fs = [System.IO.File]::Create($path)
    $wr = New-Object System.IO.BinaryWriter($fs)
    $wr.Write([uint16]0); $wr.Write([uint16]1); $wr.Write([uint16]$entries.Count)
    $offset = 6 + 16 * $entries.Count
    foreach ($e in $entries) {
        $s = $e[0]; $bytes = $e[1]
        $wr.Write([byte]$(if ($s -ge 256) { 0 } else { $s }))
        $wr.Write([byte]$(if ($s -ge 256) { 0 } else { $s }))
        $wr.Write([byte]0); $wr.Write([byte]0)
        $wr.Write([uint16]1); $wr.Write([uint16]32)
        $wr.Write([uint32]$bytes.Length); $wr.Write([uint32]$offset)
        $offset += $bytes.Length
    }
    foreach ($e in $entries) { $wr.Write([byte[]]$e[1]) }
    $wr.Flush(); $fs.Close()
    return $entries.Count
}

$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$black = [System.Drawing.Color]::FromArgb(255, 17, 17, 17)
$white = [System.Drawing.Color]::FromArgb(255, 255, 255, 255)

$std = New-MarkBitmap 'standard' $black
$small = New-MarkBitmap 'compact' $black
$stdWhite = New-MarkBitmap 'standard' $white
$smallWhite = New-MarkBitmap 'compact' $white

foreach ($s in $sizes) {
    $master = if ($s -le 32) { $small } else { $std }
    $b = Resize-Bmp $master ([int]$s)
    $b.Save((Join-Path $outDir ("icon-{0}.png" -f $s)), [System.Drawing.Imaging.ImageFormat]::Png)
    $b.Dispose()
}
$w64 = Resize-Bmp $stdWhite 64
$w64.Save((Join-Path $outDir 'icon-white-64.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$w64.Dispose()
$prev = Resize-Bmp $std 256
$prev.Save((Join-Path $outDir 'icon-preview.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$prev.Dispose()
$wprev = Resize-Bmp $stdWhite 256
$wprev.Save((Join-Path $outDir 'icon-white-preview.png'), [System.Drawing.Imaging.ImageFormat]::Png)
$wprev.Dispose()

$n1 = Save-Ico (Join-Path $outDir 'icon.ico') $sizes $std $small
$n2 = Save-Ico (Join-Path $outDir 'icon-white.ico') $sizes $stdWhite $smallWhite
$std.Dispose(); $small.Dispose(); $stdWhite.Dispose(); $smallWhite.Dispose()
Write-Output ("icon.ico -> {0} ({1} sizes)" -f (Join-Path $outDir 'icon.ico'), $n1)
Write-Output ("icon-white.ico -> {0} ({1} sizes)" -f (Join-Path $outDir 'icon-white.ico'), $n2)

$svg = @'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256">
  <title>运行环境集成助手</title>
  <g fill="#111111">
    <rect x="28" y="28" width="86" height="86" rx="22"/>
    <rect x="142" y="28" width="86" height="86" rx="22"/>
    <rect x="28" y="142" width="86" height="86" rx="22"/>
  </g>
  <path d="M155 187 L177 208 L220 150" fill="none" stroke="#111111" stroke-width="26" stroke-linecap="round" stroke-linejoin="round"/>
</svg>
'@
Set-Content -LiteralPath (Join-Path $outDir 'icon.svg') -Value $svg -Encoding UTF8
$svgWhite = $svg.Replace('#111111', '#FFFFFF')
Set-Content -LiteralPath (Join-Path $outDir 'icon-white.svg') -Value $svgWhite -Encoding UTF8
Write-Output "icon.svg / icon-white.svg / icon-*.png -> $outDir"