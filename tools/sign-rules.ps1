param(
    [Parameter(Mandatory=$true)][string]$Key,
    [Parameter(Mandatory=$true)][string]$In,
    [Parameter(Mandatory=$true)][string]$Out,
    [string]$Openssl = 'D:\A1\git\usr\bin\openssl.exe'
)
# 规则库更新包签名工具（仅维护者使用；私钥不要提交到仓库）
# 用法：powershell -ExecutionPolicy Bypass -File tools\sign-rules.ps1 -Key D:\path\rules_private.pem -In components.json -Out rules-1.1.0.pkg
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $Key)) { throw "找不到私钥：$Key" }
if (-not (Test-Path -LiteralPath $In)) { throw "找不到规则文件：$In" }
if (-not (Test-Path -LiteralPath $Openssl)) {
    $c = Get-ChildItem 'D:\A1\git' -Recurse -Filter openssl.exe -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $c) { throw '找不到 openssl.exe，请用 -Openssl 指定路径' }
    $Openssl = $c.FullName
}
$payload = [System.IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $In).Path)
$tmpDir = Split-Path -Parent ([System.IO.Path]::GetFullPath($Out))
if (-not (Test-Path -LiteralPath $tmpDir)) { New-Item -ItemType Directory -Path $tmpDir -Force | Out-Null }
$tmpPayload = Join-Path $tmpDir ('sign-' + [Guid]::NewGuid().ToString('N') + '.bin')
$tmpSig = Join-Path $tmpDir ('sign-' + [Guid]::NewGuid().ToString('N') + '.sig')
try {
    [System.IO.File]::WriteAllBytes($tmpPayload, $payload)
    & $Openssl dgst -sha256 -sign $Key -out $tmpSig $tmpPayload
    if ($LASTEXITCODE -ne 0) { throw "openssl 签名失败（退出码 $LASTEXITCODE）" }
    $sig = [System.IO.File]::ReadAllBytes($tmpSig)
    $pkg = [ordered]@{
        schema        = 1
        payload_b64   = [Convert]::ToBase64String($payload)
        signature_b64 = [Convert]::ToBase64String($sig)
    }
    $json = $pkg | ConvertTo-Json -Compress
    [System.IO.File]::WriteAllText([System.IO.Path]::GetFullPath($Out), $json, (New-Object System.Text.UTF8Encoding($false)))
    Write-Output ("已生成签名更新包：$Out（payload " + $payload.Length + " 字节，签名 " + $sig.Length + " 字节）")
} finally {
    Remove-Item -LiteralPath $tmpPayload, $tmpSig -Force -ErrorAction SilentlyContinue
}