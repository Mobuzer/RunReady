param(
    [string]$Version = '1.2.2',
    [string]$WixBin = $(if ($env:WIX_BIN) { $env:WIX_BIN } elseif (Test-Path 'D:\A1\wix314\bin') { 'D:\A1\wix314\bin' } else { 'C:\Program Files (x86)\WiX Toolset v3.14\bin' }),
    [string]$NsisExe = $(if ($env:NSIS_EXE) { $env:NSIS_EXE } elseif (Test-Path 'D:\A1\nsis310\bin\nsis-3.10\makensis.exe') { 'D:\A1\nsis310\bin\nsis-3.10\makensis.exe' } else { 'C:\Program Files (x86)\NSIS\makensis.exe' })
)
# 构建本地安装包：便携 zip、NSIS 安装程序 exe、WiX MSI（不签名、不发布）
# 用法：pwsh -NoProfile -File tools\build-installers.ps1 -Version 1.2.2
# 可用环境变量 WIX_BIN / NSIS_EXE 覆盖 WiX 与 NSIS 路径
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\release\runtime-env-assistant.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw "找不到 release exe：$exe（先运行 cargo build --release 并执行 tools\embed-icon.ps1）" }
$stage = Join-Path $root 'target\dist-staging'
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory -Force -Path (Join-Path $stage 'rules'), (Join-Path $stage 'docs') | Out-Null
Copy-Item -LiteralPath $exe -Destination $stage -Force
Copy-Item -LiteralPath (Join-Path $root 'rules\components.json') -Destination (Join-Path $stage 'rules') -Force
Copy-Item -LiteralPath (Join-Path $root 'README.md') -Destination $stage -Force
Copy-Item -LiteralPath (Join-Path $root 'RELEASE_NOTES.md') -Destination $stage -Force
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination $stage -Force
foreach ($d in @('用户使用说明.md', '规则库schema说明.md', '测试报告.md')) {
    $src = Join-Path $root "docs\$d"
    if (Test-Path -LiteralPath $src) { Copy-Item -LiteralPath $src -Destination (Join-Path $stage 'docs') -Force }
}

# 1) 便携 zip
$zip = Join-Path $dist "RunReady-$Version-x64-portable.zip"
if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -CompressionLevel Optimal
Write-Output ("portable -> {0} ({1:N0} bytes)" -f $zip, (Get-Item -LiteralPath $zip).Length)

# 2) NSIS 安装程序
$nsisOut = Join-Path $dist "RunReady-$Version-x64-setup.exe"
if (Test-Path -LiteralPath $nsisOut) { Remove-Item -LiteralPath $nsisOut -Force }
$nsisScript = Join-Path $root 'installer\windows\nsis\runtime-env-assistant.nsi'
& $NsisExe "/DVERSION=$Version" "/DSTAGE=$stage" "/DOUTFILE=$nsisOut" "/DICONFILE=$(Join-Path $root 'assets\icon.ico')" $nsisScript | Write-Output
if ($LASTEXITCODE -ne 0) { throw "makensis 失败（退出码 $LASTEXITCODE）" }
if (-not (Test-Path -LiteralPath $nsisOut)) { throw 'makensis 未生成输出文件' }
Write-Output ("nsis -> {0} ({1:N0} bytes)" -f $nsisOut, (Get-Item -LiteralPath $nsisOut).Length)

# 3) WiX MSI
$wxs = Join-Path $root 'installer\windows\msi\Product.wxs'
$wixobj = Join-Path $stage 'Product.wixobj'
$msiOut = Join-Path $dist "RunReady-$Version-x64.msi"
if (Test-Path -LiteralPath $msiOut) { Remove-Item -LiteralPath $msiOut -Force }
$candle = Join-Path $WixBin 'candle.exe'
$light = Join-Path $WixBin 'light.exe'
& $candle -nologo -arch x64 "-dVersion=$Version" "-dStageDir=$stage" "-dIconPath=$(Join-Path $root 'assets\icon.ico')" "-dLicenseRtf=$(Join-Path $root 'installer\windows\msi\license.rtf')" -out $wixobj $wxs | Write-Output
if ($LASTEXITCODE -ne 0) { throw "candle 失败（退出码 $LASTEXITCODE）" }
& $light -nologo -sice:ICE61 -sice:ICE20 -sice:ICE31 -sice:ICE82 -ext WixUIExtension -cultures:zh-cn -out $msiOut $wixobj | Write-Output
if ($LASTEXITCODE -ne 0) { throw "light 失败（退出码 $LASTEXITCODE）" }
if (-not (Test-Path -LiteralPath $msiOut)) { throw 'light 未生成输出文件' }
Write-Output ("msi -> {0} ({1:N0} bytes)" -f $msiOut, (Get-Item -LiteralPath $msiOut).Length)

Write-Output '--- sha256 ---'
foreach ($f in @($zip, $nsisOut, $msiOut)) {
    $h = (Get-FileHash -LiteralPath $f -Algorithm SHA256).Hash.ToLower()
    Write-Output ("{0}  {1}" -f $h, (Split-Path -Leaf $f))
}