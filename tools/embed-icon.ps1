# 把程序图标写进已编译 exe 的 Win32 资源（RT_ICON + RT_GROUP_ICON）
# 主图标组 id=1（assets\icon.ico，黑色版）；反白图标组 id=2（assets\icon-white.ico，深色任务栏/深色主题用）
# 用法：pwsh tools\embed-icon.ps1 -Exe target\release\runtime-env-assistant.exe
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [string]$Ico = '',
    [string]$WhiteIco = ''
)
$ErrorActionPreference = 'Stop'
$rootDir = Split-Path -Parent $PSScriptRoot
if (-not $Ico) { $Ico = Join-Path $rootDir 'assets\icon.ico' }
if (-not $WhiteIco) { $WhiteIco = Join-Path $rootDir 'assets\icon-white.ico' }
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class ResUpd {
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern IntPtr BeginUpdateResource(string pFileName, bool bDeleteExistingResources);
    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool UpdateResource(IntPtr hUpdate, IntPtr lpType, IntPtr lpName, ushort wLanguage, byte[] lpData, uint cbData);
    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool EndUpdateResource(IntPtr hUpdate, bool fDiscard);
}
'@

function Read-IcoItems([string]$path) {
    $bytes = [System.IO.File]::ReadAllBytes($path)
    $count = [BitConverter]::ToUInt16($bytes, 4)
    $items = @()
    for ($i = 0; $i -lt $count; $i++) {
        $o = 6 + 16 * $i
        $w = $bytes[$o]; $h = $bytes[$o + 1]
        $size = [BitConverter]::ToUInt32($bytes, $o + 8)
        $off = [BitConverter]::ToUInt32($bytes, $o + 12)
        $img = New-Object byte[] $size
        [Array]::Copy($bytes, [int]$off, $img, 0, [int]$size)
        $items += , @($w, $h, $img)
    }
    return $items
}

function Write-IconGroup([IntPtr]$hUpd, [int]$groupId, [int]$firstResId, $items) {
    # RT_ICON = 3
    for ($i = 0; $i -lt $items.Count; $i++) {
        $img = $items[$i][2]
        $ok = [ResUpd]::UpdateResource($hUpd, [IntPtr]3, [IntPtr]($firstResId + $i), 0, $img, [uint32]$img.Length)
        if (-not $ok) { throw "写入 RT_ICON $($firstResId + $i) 失败: $([System.Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
    }
    # RT_GROUP_ICON = 14
    $ms = New-Object System.IO.MemoryStream
    $bw = New-Object System.IO.BinaryWriter($ms)
    $bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$items.Count)
    for ($i = 0; $i -lt $items.Count; $i++) {
        $bw.Write([byte]$items[$i][0]); $bw.Write([byte]$items[$i][1])
        $bw.Write([byte]0); $bw.Write([byte]0)
        $bw.Write([uint16]1); $bw.Write([uint16]32)
        $bw.Write([uint32]$items[$i][2].Length)
        $bw.Write([uint16]($firstResId + $i))
    }
    $bw.Flush()
    $grp = $ms.ToArray()
    $ok = [ResUpd]::UpdateResource($hUpd, [IntPtr]14, [IntPtr]$groupId, 0, $grp, [uint32]$grp.Length)
    if (-not $ok) { throw "写入 RT_GROUP_ICON id=$groupId 失败: $([System.Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
}

$Exe = (Resolve-Path -LiteralPath $Exe).Path
$Ico = (Resolve-Path -LiteralPath $Ico).Path
$mainItems = Read-IcoItems $Ico
$whiteItems = @()
if ($WhiteIco -and (Test-Path -LiteralPath $WhiteIco)) {
    $whiteItems = Read-IcoItems (Resolve-Path -LiteralPath $WhiteIco).Path
}

$hUpd = [ResUpd]::BeginUpdateResource($Exe, $false)
if ($hUpd -eq [IntPtr]::Zero) { throw "BeginUpdateResource 失败: $([System.Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
try {
    Write-IconGroup $hUpd 1 1 $mainItems
    $msg = "main {0} sizes" -f $mainItems.Count
    if ($whiteItems.Count -gt 0) {
        Write-IconGroup $hUpd 2 ($mainItems.Count + 1) $whiteItems
        $msg += (", white {0} sizes" -f $whiteItems.Count)
    }
    $done = [ResUpd]::EndUpdateResource($hUpd, $false)
    if (-not $done) { throw "EndUpdateResource 失败: $([System.Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
} catch {
    [void][ResUpd]::EndUpdateResource($hUpd, $true)
    throw
}
Write-Output ("embedded icon ({0}) -> {1}" -f $msg, $Exe)