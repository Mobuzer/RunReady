# 把 assets\icon.ico 写进已编译 exe 的 Win32 资源（替换/写入 RT_ICON + RT_GROUP_ICON）
# 用法：pwsh tools\embed-icon.ps1 -Exe target\release\runtime-env-assistant.exe
param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [string]$Ico = (Join-Path (Split-Path -Parent $PSScriptRoot) 'assets\icon.ico')
)
$ErrorActionPreference = 'Stop'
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
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$Ico = (Resolve-Path -LiteralPath $Ico).Path
$bytes = [System.IO.File]::ReadAllBytes($Ico)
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
$hUpd = [ResUpd]::BeginUpdateResource($Exe, $false)
if ($hUpd -eq [IntPtr]::Zero) { throw "BeginUpdateResource 失败: $([System.Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
try {
    # RT_ICON = 3
    for ($i = 0; $i -lt $items.Count; $i++) {
        $img = $items[$i][2]
        $ok = [ResUpd]::UpdateResource($hUpd, [IntPtr]3, [IntPtr]($i + 1), 0, $img, [uint32]$img.Length)
        if (-not $ok) { throw "写入 RT_ICON $($i+1) 失败: $([System.Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
    }
    # RT_GROUP_ICON = 14（保留 id 1）
    $ms = New-Object System.IO.MemoryStream
    $bw = New-Object System.IO.BinaryWriter($ms)
    $bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$items.Count)
    for ($i = 0; $i -lt $items.Count; $i++) {
        $bw.Write([byte]$items[$i][0]); $bw.Write([byte]$items[$i][1])
        $bw.Write([byte]0); $bw.Write([byte]0)
        $bw.Write([uint16]1); $bw.Write([uint16]32)
        $bw.Write([uint32]$items[$i][2].Length)
        $bw.Write([uint16]($i + 1))
    }
    $bw.Flush()
    $grp = $ms.ToArray()
    $ok = [ResUpd]::UpdateResource($hUpd, [IntPtr]14, [IntPtr]1, 0, $grp, [uint32]$grp.Length)
    if (-not $ok) { throw "写入 RT_GROUP_ICON 失败: $([System.Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
    $done = [ResUpd]::EndUpdateResource($hUpd, $false)
    if (-not $done) { throw "EndUpdateResource 失败: $([System.Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
} catch {
    [void][ResUpd]::EndUpdateResource($hUpd, $true)
    throw
}
Write-Output ("embedded icon ({0} sizes) -> {1}" -f $items.Count, $Exe)
