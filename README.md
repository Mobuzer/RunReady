# RunReady

**RunReady** 是一个原生 Windows 运行环境检测与补齐工具：只读扫描七大类运行环境，告诉你「缺什么、装什么、从哪装、装完怎么验」，并在你确认后从官方来源安全补齐。Rust + Slint 原生界面，无浏览器 / Node 后台、无账号、无遥测、不上传扫描清单。

[**⬇ 下载 v1.2.2 — x64 安装程序（推荐）**](../../releases/download/v1.2.2/RunReady-1.2.2-x64-setup.exe) · [English README](README.en.md) · [全部版本](../../releases) · [MSI](../../releases/download/v1.2.2/RunReady-1.2.2-x64.msi) · [便携 ZIP](../../releases/download/v1.2.2/RunReady-1.2.2-x64-portable.zip)

> 当前发布版本：**v1.2.2**（2026-12-30）· 适用 Windows 10 / 11 x64。安装包尚未做商业代码签名，SmartScreen 可能提示“未知发布者”；请点“更多信息 → 仍要运行”，并用 Release 页的 `SHA256SUMS.txt` 校验。

## 功能概览

- **七大类 / 56 项只读检测**：C/C++ 运行库、语言与框架运行时、界面框架与浏览器内核、图形/多媒体与 AI、数据库与办公、驱动与硬件接口、外部工具与服务依赖；按常用推荐、按需、仅特定软件三档展示，支持顶部全局搜索与状态筛选。
- **安全安装**：A / B / C 三级处置；驱动与硬件接口类永久只读，永不自动安装驱动。A 级安装流程为官方白名单 HTTPS 来源 → 本地缓存 → SHA-256（规则库有值必比）→ Authenticode 签名校验 → 提权安装 → 安装后全量重扫复验；退出码成功但复验仍缺失仍判失败。
- **批量安装队列**：只允许 A 级缺失或可更新项勾选；确认前列出来源、大小、管理员权限项数、是否重启与风险等级；逐项执行、逐项复验，可随时取消剩余。
- **软件诊断**：选择 exe / dll、从已安装软件列表选择或直接拖入窗口，只读分析 PE 导入表与缺失依赖，并列出该软件需要的运行库组件；已安装软件列表显示程序图标。
- **规则库独立更新**：设置页内置默认规则更新源，「检查规则更新」为手动触发；对签名规则包做 RSA-2048 + SHA-256 验签、官方域名白名单与只读红线校验，先展示变更预览，确认后才备份并替换，也可导入本地签名包。
- **软件更新**：顶栏「检查更新」为手动点击；发现新版后显示版本号与「更新」按钮。已安装版会下载新版安装包并按 `SHA256SUMS.txt` 校验后自动覆盖安装并重启；绿色便携版请下载新版压缩包手动替换。版本发现走 GitHub Releases 最新正式版，不自动轮询。
- **自定义检测项**：可添加 exe / 目录 / Windows 服务名做只读存在性检测，仅保存在本机；不启停服务、不改启动类型。
- **离线包与报告**：可导出 / 导入带哈希清单的离线安装包；检测与诊断结果可导出 JSON / HTML / CSV 报告。
- **绿色 / 安装双模式**：绿色便携版数据在程序目录；NSIS 安装版按用户安装到 `%LOCALAPPDATA%\RuntimeEnvAssistant\`；WiX MSI per-machine 安装到 `Program Files\RunReady\`，运行时数据回退到 `%LOCALAPPDATA%\RuntimeEnvAssistant\`。
- **界面语言**：安装时可选简体中文 / English；英文模式下界面、提示与报告为纯英文；绿色便携版可在 exe 同目录放 `language.txt`（内容 `en` 或 `zh`）切换。
- **单实例、关闭即退出**：同一时间只运行一个窗口，重复双击会还原并激活已有窗口；已彻底移除托盘图标，点击关闭按钮直接退出程序；无匿名统计、无遥测、不上传清单。

## 安装与数据位置

- **NSIS 安装版**：默认安装到 `%LOCALAPPDATA%\RuntimeEnvAssistant\`，不需要管理员权限；只有真正安装运行库时才会弹 UAC。
- **MSI 安装版**：默认安装到 `Program Files\RunReady\`，需要管理员权限；用户数据写到 `%LOCALAPPDATA%\RuntimeEnvAssistant\`。
- **便携版**：解压后运行 `runtime-env-assistant.exe`；数据保存在 exe 同目录 `data\`、`logs\`。

## 构建

工具链不在系统 PATH 时，先在 PowerShell 里补上：

```powershell
$env:Path = "D:\A1\rust\cargo\bin;D:\AIBuildTools\VSBuildTools;" + $env:Path
cargo build --release
pwsh tools\embed-icon.ps1 -Exe target\release\runtime-env-assistant.exe
powershell -ExecutionPolicy Bypass -File data\build-installers.ps1 -Version 1.2.2
```

## 安全边界

- 默认只读扫描，不自动更新程序，不自动应用规则更新，不采集或上传任何数据。
- 任何安装都必须先在界面确认；只从官方白名单来源下载，校验签名与已知 SHA-256，安装后重新检测复验。
- 驱动 / 硬件类永久只读，绝不自动安装驱动。