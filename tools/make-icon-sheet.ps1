# 生成程序图标方案展示板：assets\icon-sheet.png
# 展示细线构图网格、主图标、深色反白版、应用内标识、9 个实际像素尺寸
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$assets = Join-Path $root 'assets'
$out = Join-Path $assets 'icon-sheet.png'

$W = 1600; $H = 1340
$bmp = New-Object System.Drawing.Bitmap($W, $H, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
$g.Clear([System.Drawing.Color]::White)

$ink = [System.Drawing.Color]::FromArgb(255, 17, 17, 17)
$gray = [System.Drawing.Color]::FromArgb(255, 122, 122, 122)
$light = [System.Drawing.Color]::FromArgb(255, 154, 154, 154)
$line = [System.Drawing.Color]::FromArgb(255, 230, 230, 230)
$soft = [System.Drawing.Color]::FromArgb(255, 250, 250, 250)
$white = [System.Drawing.Color]::White
$fontTitle = New-Object System.Drawing.Font('Microsoft YaHei UI', 30, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
$fontSub = New-Object System.Drawing.Font('Microsoft YaHei UI', 15, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$fontH2 = New-Object System.Drawing.Font('Microsoft YaHei UI', 17, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
$fontBody = New-Object System.Drawing.Font('Microsoft YaHei UI', 14, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$fontSmall = New-Object System.Drawing.Font('Microsoft YaHei UI', 12, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$fontMono = New-Object System.Drawing.Font('Consolas', 12, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)

function New-Rounded([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function Draw-Card([single]$x, [single]$y, [single]$w, [single]$h, $bg, $border) {
    $p = New-Rounded $x $y $w $h 16
    $b = New-Object System.Drawing.SolidBrush($bg)
    $g.FillPath($b, $p); $b.Dispose()
    if ($border -ne $null) {
        $pen = New-Object System.Drawing.Pen($border, 1.0)
        $g.DrawPath($pen, $p); $pen.Dispose()
    }
    $p.Dispose()
}

function Draw-Text([string]$text, $font, [single]$x, [single]$y, [single]$w, [single]$h, $color, [string]$align = 'Near') {
    $br = New-Object System.Drawing.SolidBrush($color)
    $sf = New-Object System.Drawing.StringFormat
    $sf.Alignment = [System.Drawing.StringAlignment]::$align
    $sf.LineAlignment = [System.Drawing.StringAlignment]::Center
    $g.DrawString($text, $font, $br, (New-Object System.Drawing.RectangleF($x, $y, $w, $h)), $sf)
    $sf.Dispose(); $br.Dispose()
}

function Draw-Img($img, [single]$x, [single]$y, [single]$w, [single]$h) {
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.DrawImage($img, (New-Object System.Drawing.RectangleF($x, $y, $w, $h)))
}

# ── 页眉 ──
$hdrImg = [System.Drawing.Image]::FromFile((Join-Path $assets 'icon-64.png'))
Draw-Img $hdrImg 56 34 56 56
$hdrImg.Dispose()
Draw-Text '运行环境集成助手 · 程序图标完整方案' $fontTitle 128 32 920 40 $ink
Draw-Text '黑白极简  /  白色圆角底板  /  黑色细线描边  /  拼合模块 + 校验对勾  /  Windows 多尺寸图标系统' $fontSub 128 72 1080 26 $gray
Draw-Text 'v1.1  ·  2026-12-30' $fontSmall 1320 48 224 24 $light 'Far'

# ── 01 构图与比例 ──
Draw-Card 56 132 760 676 $soft $line
Draw-Text '01  构图与细线比例' $fontH2 80 150 360 26 $ink
$base = 448.0; $gx = 168.0; $gy = 208.0
$gp = New-Rounded $gx $gy $base $base 12
$gb = New-Object System.Drawing.SolidBrush($white); $g.FillPath($gb, $gp); $gb.Dispose()
$gp.Dispose()
$gridPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 238, 238, 238), 1.0)
$step = $base / 16.0
for ($i = 0; $i -le 16; $i++) {
    $px = $gx + $i * $step
    $py = $gy + $i * $step
    $g.DrawLine($gridPen, [single]$px, [single]$gy, [single]$px, [single]($gy + $base))
    $g.DrawLine($gridPen, [single]$gx, [single]$py, [single]($gx + $base), [single]$py)
}
$gridPen.Dispose()
# 安全留白边界（28/256 ≈ 10.9%）
$pad = $base * 28.0 / 256.0
$guidePen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 196, 196, 196), 1.0)
$guidePen.DashStyle = [System.Drawing.Drawing2D.DashStyle]::Dash
$g.DrawRectangle($guidePen, [single]($gx + $pad), [single]($gy + $pad), [single]($base - 2 * $pad), [single]($base - 2 * $pad))
$guidePen.Dispose()
$big = [System.Drawing.Image]::FromFile((Join-Path $assets 'icon-256.png'))
Draw-Img $big $gx $gy $base $base
$big.Dispose()
Draw-Text '16 × 16 设计网格（每格 16 单位）' $fontMono 340 664 420 22 $light
Draw-Text '标准母版（细线）：外框方块 86×86 / 间距 28 / 圆角 22 / 统一线宽 10（约占画布 3.9%，不填充）' $fontBody 80 700 712 24 $ink
Draw-Text '安全留白：外圈 28/256 ≈ 10.9%；整体图形 200×200，右下对角由「模块」直接化为「对勾」' $fontSmall 80 732 712 22 $gray
Draw-Text '小尺寸母版（16–32px）：16 网格外框方块 6 / 间距 2 / 圆角 1.6 / 线宽 1.15，保持细而清晰' $fontSmall 80 758 712 22 $gray

# ── 02 主图标 ──
Draw-Card 844 132 332 300 $soft $line
Draw-Text '02  主图标' $fontH2 866 150 200 26 $ink
$main256 = [System.Drawing.Image]::FromFile((Join-Path $assets 'icon-256.png'))
Draw-Img $main256 928 190 160 160
Draw-Text '白色圆角底板 · 黑色细线 #111111 · 不填充' $fontBody 866 364 288 22 $ink 'Center'
Draw-Text '桌面 / 开始菜单 / 任务栏 / 安装包 / 窗口' $fontSmall 866 392 288 20 $gray 'Center'

# ── 03 深色场景反白版 ──
Draw-Card 1196 132 348 300 $ink $null
Draw-Text '03  深色场景 · 反白版' $fontH2 1220 150 300 26 $white
$w256 = [System.Drawing.Image]::FromFile((Join-Path $assets 'icon-white-preview.png'))
Draw-Img $w256 1290 190 160 160
Draw-Text '纯白细线 #FFFFFF · 深色任务栏 / 深色背景' $fontBody 1220 364 300 22 $white 'Center'
Draw-Text 'Windows 深色主题下托盘图标自动改用白版' $fontSmall 1220 392 300 20 ([System.Drawing.Color]::FromArgb(255, 190, 190, 190)) 'Center'

# ── 04 应用内标识 ──
Draw-Card 844 456 700 352 $soft $line
Draw-Text '04  应用内标识（细线条主标）' $fontH2 866 474 340 26 $ink
$w64 = [System.Drawing.Image]::FromFile((Join-Path $assets 'icon-256.png'))
Draw-Img $w64 876 532 86 86
Draw-Text '运行环境集成助手' (New-Object System.Drawing.Font('Microsoft YaHei UI', 27, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)) 982 538 480 38 $ink
Draw-Text '只读检测 · 官方来源 · 可复验' (New-Object System.Drawing.Font('Microsoft YaHei UI', 15, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)) 983 578 480 26 $gray
Draw-Text '顶栏左上角 40px 黑色细线条图标（icon-64.png），与桌面 / 安装包主图标同源（白色圆角底板）；' $fontBody 866 660 650 24 $ink
Draw-Text '去掉黑底徽章，与白底黑字细线界面统一，留白通透、不抢标题。' $fontBody 866 690 650 24 $ink
Draw-Text '界面其余部分保持白底黑字细线，图标不引入彩色、渐变或立体效果。' $fontSmall 866 738 650 22 $gray

# ── 05 尺寸谱系 ──
Draw-Card 56 828 1488 412 $soft $line
Draw-Text '05  尺寸谱系（按实际像素展示）' $fontH2 80 846 420 26 $ink
Draw-Text '16–32px 小尺寸细线母版  ·  40–256px 标准细线母版  ·  ICO 共 9 个尺寸' $fontSmall 360 848 620 24 $gray
$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256
$gap = 40
$total = 0; foreach ($s in $sizes) { $total += $s }; $total += $gap * ($sizes.Count - 1)
$cx = [single](($W - $total) / 2.0)
$baseline = 1182
$pos = @{}
foreach ($s in $sizes) { $pos[$s] = $cx; $cx += $s + $gap }
$smallL = $pos[16]; $smallR = $pos[32] + 32
$largeL = $pos[40]; $largeR = $pos[256] + 256
Draw-Text '小尺寸细线母版（16 / 20 / 24 / 32）' $fontSmall $smallL 906 ([single]($smallR - $smallL)) 22 $light 'Center'
Draw-Text '标准细线母版（40 / 48 / 64 / 128 / 256）' $fontSmall $largeL 906 ([single]($largeR - $largeL)) 22 $light 'Center'
$imgs = @{}
foreach ($s in $sizes) { $imgs[$s] = [System.Drawing.Image]::FromFile((Join-Path $assets ("icon-{0}.png" -f $s))) }
foreach ($s in $sizes) {
    $img = $imgs[$s]
    $ix = $pos[$s]
    Draw-Img $img $ix ([single]($baseline - $s)) ([single]$s) ([single]$s)
    Draw-Text ("{0}px" -f $s) $fontMono ([single]($ix + $s / 2.0 - 26)) 1194 52 22 $gray 'Center'
}
foreach ($s in $sizes) { $imgs[$s].Dispose() }

# ── 页脚 ──
Draw-Text '资产  icon.ico（9 尺寸） / icon-white.ico / icon.svg / icon-white.svg / icon-<size>.png / icon-white-64.png' $fontMono 56 1270 900 24 $light
Draw-Text '生成脚本  tools\make-icon.ps1 · tools\make-icon-sheet.ps1' $fontMono 1020 1270 524 24 $light 'Far'

$g.Dispose()
$bmp.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Output ("icon sheet -> {0} ({1} x {2})" -f $out, $W, $H)