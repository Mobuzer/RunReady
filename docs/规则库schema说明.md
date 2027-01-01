# 规则库 JSON 及 schema 说明

规则库文件：`rules\components.json`（内置副本通过 `include_str!` 编进程序，作为损坏时回退与「恢复内置规则」的来源）。当前版本：`rules_version = 1.0.3`，`updated = 2026-12-30`，共 56 个组件。程序运行时也可通过签名更新包替换它（本地导入或在设置页手动「检查规则更新」，见第 3 节与 `docs\开发说明.md`）。

## 1. 顶层结构

| 字段 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `schema` | 整数 | 是 | 规则格式版本，当前固定为 `1` |
| `rules_version` | 字符串 | 是 | 规则库版本号；仅允许字母、数字、`.`、`_`、`-`，长度 ≤ 24 |
| `updated` | 字符串 | 是 | 更新日期（`YYYY-MM-DD`） |
| `allowed_domains` | 字符串数组 | 是 | 允许下载的官方域名后缀白名单（1–40 个）；当前 12 个：`microsoft.com`、`download.microsoft.com`、`aka.ms`、`go.microsoft.com`、`dotnet.microsoft.com`、`adoptium.net`、`nodejs.org`、`python.org`、`git-scm.com`、`7-zip.org`、`ffmpeg.org`、`imagemagick.org` |
| `components` | 对象（map） | 是 | 组件 id → 组件规则对象；1–1000 项 |

组件 id 用于程序内部识别与扫描结果关联（如 `vc2015_x64`、`dotnet8_desktop`、`netfx35`、`nodejs`、`7zip`、`ffmpeg`、`imagemagick`），更新时应保持已有 id 不变。

## 2. 组件对象字段

| 字段 | 类型 | 适用类型 | 说明 |
| --- | --- | --- | --- |
| `name` | 字符串 | 全部 | 组件显示名称 |
| `latest` | 字符串 | 全部（可省略） | 官方当前最新版本基准（如 `8.0.34`、`3.15.3`）；仅允许数字和 `.`，长度 ≤ 32。本机已装版本低于该值时扫描标记为“可更新”，留空则不比较、不提示更新 |
| `kind` | 字符串 | 全部 | 处置方式，枚举：`exe` / `msi` / `dism` / `winget` / `guide` |
| `publisher` | 字符串 | exe / msi / winget 等 | 预期发行者；`exe`/`msi` 自动安装时必须非空，并与 Authenticode 签名主体核对 |
| `url` | 字符串 | exe / msi | 官方 https 下载地址；主机必须命中 `allowed_domains` 里的官方后缀 |
| `silent_args` | 字符串数组 | exe / msi / winget / dism | 静默安装参数列表；≤ 20 条，每条非空、≤ 200 字符、不含 NUL 与换行 |
| `winget_id` | 字符串 | winget | 官方 winget 包 ID（如 `OpenJS.NodeJS.LTS`、`7zip.7zip`）；字符受限，必须非空 |
| `sha256` | 字符串 | exe / msi | 官方安装包 SHA-256 十六进制；可留空，留空时以 Authenticode 签名为准并如实记日志；有值时必须 64 位十六进制且强校验 |
| `size_mb` | 数字 | 全部 | 预估大小（MB），仅用于界面提示与批量确认合计 |
| `needs_admin` | 布尔 | 全部 | 安装是否需要管理员权限（用于界面提示与批量确认统计） |
| `reboot` | 布尔 | 全部 | 安装后是否需要重启 |
| `page` | 字符串 | 全部 | 官方页面（手动下载/说明页/检测依据页面） |
| `desc` | 字符串 | 全部 | 组件说明（它是什么、给谁用） |
| `who` | 字符串 | 全部 | 适合哪些用户/典型报错场景 |
| `uninstall` | 字符串 | 全部 | 卸载方式提示 |
| `source_note` | 字符串 | 全部 | 来源说明（官方直链/官方页面/官方 winget 源等） |
| `tier` | 字符串 | 全部（可省略） | 常见程度分层：`common` 常用推荐（7 项）/ `optional` 按需（20 项）/ `specific` 仅特定软件或硬件需要（29 项）；省略或未知值按 `optional` 处理。旧版更新包无此字段仍可校验与应用 |
| `after` | 字符串数组 | 全部（可省略） | 安装顺序约束：本组件应排在哪些组件之后。只对本次同时选中的组件生效；最多 8 项，每项必须是规则库内其他组件的 ID。队列会按该约束做稳定拓扑排序，环依赖时保持原勾选顺序，不阻断安装 |

### 各 kind 的自动安装判定（`Rules::can_auto_install`）

| kind | 是否允许自动安装 | 要求 |
| --- | --- | --- |
| `exe` | 满足条件时允许（A 级） | `url` 通过 https + 白名单校验；`publisher` 非空；`silent_args` 合法 |
| `msi` | 满足条件时允许（A 级） | 同上 |
| `dism` | 允许（A 级） | 仅允许固定条目 `netfx35`（`.NET Framework 3.5`），通过系统 DISM 启用可选功能 |
| `winget` | 满足条件时允许（A 级） | `winget_id` 非空且字符合法 |
| `guide` | 不可自动安装（B/C 级引导） | 只展示官方入口与步骤，程序不下载、不执行 |

当前 `msi` 条目：`xna40`（Microsoft XNA Framework Redistributable 4.0 Refresh），官方直链 `https://download.microsoft.com/download/5/3/A/53A804C8-EC78-43CD-A0F0-2FB4D45603D3/xnafx40_redist.msi`，`publisher = Microsoft Corporation`，`sha256 = 2b03c130c4bb5f106b9619bea8150201f7e982709cfe9a0cc8bde75ff0a83b27`，`silent_args = []`（msiexec 静默参数由程序固定拼装），`needs_admin = true`，已在本机实装复验。

## 3. 签名更新包与安全校验

规则库更新包是 JSON 信封：

```json
{
  "schema": 1,
  "payload_b64": "<完整 components.json 原始字节的 Base64>",
  "signature_b64": "<对 payload 原始字节做 RSASSA-PKCS1-v1_5 + SHA-256 的 RSA-2048 签名 Base64>"
}
```

- 签名算法：RSA-2048（公钥指数 65537），RSASSA-PKCS1-v1_5 + SHA-256。
- 程序内置公钥模数（`src\rule_update.rs::RULE_PUBLIC_MODULUS_HEX`），界面显示公钥指纹 `AE1E-5BF2-7405-2168`（模数 SHA-256 前 8 字节）。
- 验签通过后还会强制执行以下约束（`validate_rules`）：
  1. `schema == 1`；版本号合法且 ≤ 24 字符；`allowed_domains` 非空 ≤ 40，每个域名必须属于内置官方后缀（`microsoft.com`、`aka.ms`、`adoptium.net`、`nodejs.org`、`python.org`、`git-scm.com`、`7-zip.org`、`ffmpeg.org`、`imagemagick.org` 及其子域）。
  2. 组件数量 1–1000；`kind` 仅限 exe/msi/dism/winget/guide；`tier` 只允许为空或 `common` / `optional` / `specific`。
  3. **只读红线**：`gpu_driver`、`cuda_toolkit`、`cudnn`、`usb_serial`、`npcap`、`windivert`、`vigembus`、`bluetooth`、`printers`、`unknown_devices`、`office`、`wps`、`sql_express`、`localdb`、`ace_oledb` 必须保持 `guide`（任何更新都不能把它们改成自动安装）。
  4. `dism` 只允许 `netfx35`。
  5. 新出现的组件 id（不在当前规则与内置规则里）只能以 `guide` 只读条目加入。
  6. `exe`/`msi` 必须有非空 `publisher`，且 `url` 通过新规则自身的 https + 白名单校验。
  7. `sha256` 为空或 64 位 hex；`winget_id` 非空且字符受限；`silent_args` ≤ 20 条、每条非空 ≤ 200 字符且不含 NUL/换行；至少保留 1 个可自动安装条目。
- 变更预览会逐字段比较：名称、安装方式、下载地址、winget 包 ID、静默参数、签名发布者、SHA-256、管理员权限、需重启、预估大小、官方页面、说明、适用人群、卸载方式、来源说明、常见程度分层、安装顺序约束，以及白名单增删。
- 应用前自动备份旧规则到 `data\rules-backups\components-<旧版本>-<YYYYMMDD-HHMMSS>.json`，以 `.tmp` 原子替换 `rules\components.json`，写 `data\rules-last-update.json`；重启后生效。
- **在线检查更新**：设置页「规则更新源」保存在 `data\settings.json` 的 `rule_feed_url`。留空 = 未配置；远程必须是 `https://`，仅 `http://127.0.0.1` / `http://localhost` 允许用于本地调试。检查时拉取同一个签名信封（连接/读取超时、走代理、响应上限 2MB），之后复用与本地导入完全相同的验签、字段校验、变更预览与确认应用流程；版本相同则提示已最新，绝不自动应用。

### 生成更新包

```powershell
# 默认使用 D:\A1\git\usr\bin\openssl.exe；私钥保存在 data\rules_private.pem（不入库）
powershell -NoProfile -ExecutionPolicy Bypass -File tools\sign-rules.ps1 `
  -Key data\rules_private.pem -In rules\components.json -Out data\update.pkg
```

更换密钥：用 OpenSSL 生成新的 RSA-2048 密钥对（`openssl genrsa` / `openssl rsa -pubout`），把新公钥模数（`openssl rsa -in 新私钥 -modulus -noout` 的十六进制部分）更新到 `RULE_PUBLIC_MODULUS_HEX` 并重新编译；旧私钥签出的更新包随之失效。

## 4. 最小示例

```json
{
  "name": "示例组件",
  "publisher": "Example Publisher",
  "url": "https://example.microsoft.com/setup.exe",
  "kind": "exe",
  "silent_args": ["/quiet", "/norestart"],
  "size_mb": 12,
  "needs_admin": true,
  "reboot": false,
  "page": "https://example.microsoft.com/download",
  "desc": "示例说明",
  "who": "适用人群说明",
  "uninstall": "设置 → 应用 → 示例组件",
  "source_note": "官方直链"
}
```

```json
{
  "name": "只读引导条目",
  "publisher": "Official Vendor",
  "kind": "guide",
  "size_mb": 50,
  "needs_admin": true,
  "reboot": true,
  "page": "https://vendor-official-page.example",
  "desc": "示例说明",
  "who": "适用人群说明",
  "uninstall": "官方卸载方式",
  "source_note": "官方页面手动下载"
}
```

> 注意：`url` 白名单只放行内置官方后缀；示例中的 `example.microsoft.com` 属于 `microsoft.com` 子域，仅作格式演示，真实条目必须填写官方真实地址。