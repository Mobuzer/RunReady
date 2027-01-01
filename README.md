# RunReady

**RunReady** 是一个原生 Windows 运行环境检测与补齐工具：只读扫描七大类运行环境，告诉你「缺什么、装什么、从哪装、装完怎么验」，并在你确认后从官方来源安全补齐。Rust + Slint 原生界面，无浏览器 / Node 后台、无账号、无遥测、不上传扫描清单。

[**⬇ 下载 v1.2.4 — x64 安装程序（推荐）**](../../releases/download/v1.2.4/RunReady-1.2.4-x64-setup.exe) · [English README](README.en.md) · [全部版本](../../releases) · [MSI](../../releases/download/v1.2.4/RunReady-1.2.4-x64.msi) · [便携 ZIP](../../releases/download/v1.2.4/RunReady-1.2.4-x64-portable.zip)

> 当前发布版本：**v1.2.4**（2027-01-01）· 适用 Windows 10 / 11 x64。安装包尚未做商业代码签名，SmartScreen 可能提示“未知发布者”；请点“更多信息 → 仍要运行”，并用 Release 页的 `SHA256SUMS.txt` 校验。

## 功能概览

- **七大类 / 56 项只读检测**：C/C++ 运行库、语言与框架运行时、界面框架与浏览器内核、图形/多媒体与 AI、数据库与办公、驱动与硬件接口、外部工具与服务依赖；按常用推荐、按需、仅特定软件三档展示，支持顶部全局搜索（输入即实时筛选，搜索框内 × 可一键清空并回到搜索前页面）与状态筛选。
- **快捷键**：`Ctrl+F` 聚焦并全选搜索框；`Esc` 依次关闭弹窗 / 清空搜索 / 返回首页；`F5` 重新扫描（安装队列或弹窗打开时不触发）。
- **安全安装**：A / B / C 三级处置；驱动与硬件接口类永久只读，永不自动安装驱动。A 级安装流程为官方白名单 HTTPS 来源 → 本地缓存 → SHA-256（规则库有值必比）→ Authenticode 签名校验 → 提权安装 → 安装后全量重扫复验；退出码成功但复验仍缺失仍判失败；退出码非零但复验确认已安装则按成功处理并保留退出码。安装前若检测到系统有待重启的 Windows 更新会在确认弹窗提醒；已安装的 VC++ 运行库和 WebView2 支持详情页「修复 / 重装」（VC++ 使用微软官方 `/repair`）。对暂不想更新的组件，可在详情页「忽略此更新」，忽略后不再提示可更新、也不参与批量勾选，按当前版本计入已安装；策略保存在 `data\settings.json`，可随时在详情页恢复更新检查。
- **批量安装队列**：只允许 A 级缺失或可更新项勾选；确认前列出来源、大小、管理员权限项数、是否重启与风险等级；逐项执行、逐项复验，可随时取消剩余。当前项安装时后台并行预下载后面最多 2 项（只下载与校验，不弹 UAC），缩短批量等待。
- **软件诊断**：选择 exe / dll、从已安装软件列表选择或直接拖入窗口，只读分析 PE 导入表与缺失依赖，并列出该软件需要的运行库组件；已安装软件列表显示程序图标。
- **规则库独立更新**：设置页内置默认规则更新源，「检查规则更新」为手动触发；对签名规则包做 RSA-2048 + SHA-256 验签、官方域名白名单与只读红线校验，先展示变更预览，确认后才备份并替换，也可导入本地签名包。
- **官方源健康自检**：设置页「官方源自检」一次只读校验三项：规则库结构与红线、全部启用实时检测的官方源能否重新解析出最新版本、所有 A 级条目的官方直链（Range GET，失败回退 HEAD，只读响应头）：核对 HTTP 状态、重定向后最终域名仍在白名单内、返回内容不是网页、响应体积是否异常小，并标注该条目是 SHA-256 + 签名还是仅签名校验；winget / DISM 无固定直链的条目如实标为跳过。不下载完整安装包、不改动系统，结果逐条写入日志。
- **签名与还原点口径**：Authenticode 校验要求签名有效且证书 Subject 的 CN 或 O 与规则 `publisher` 精确相等（大小写与空白不敏感），并在日志记录证书指纹；系统还原点整批仅尝试创建一次，系统保护未开启或 24 小时内已创建过时可能失败，winget 不创建，不代表一定能回滚。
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
pwsh -NoProfile -File tools\build-installers.ps1 -Version 1.2.4
```

打包脚本支持用环境变量 `WIX_BIN` / `NSIS_EXE` 指定 WiX 3.x 与 NSIS 路径。

## 参与测试与发布卫生

- 真机验收清单见 `docs\虚拟机验收清单.md`（干净 Win10 / Win11、无 winget、断网、普通用户等场景）。
- 仓库不包含私有规则签名密钥（`*.pem` / `*.key` 等已在 `.gitignore` 排除）；`data\` 与 `logs\` 只存在本机。
- CI 在 Windows runner 上执行 `cargo test --quiet`、`cargo build --release --quiet` 并嵌入图标。
- 发布前请确认 `src\app_update.rs` 中的仓库地址与 Release 资产命名（`RunReady-<版本>-x64-setup.exe`、`SHA256SUMS.txt`）一致。

## 安全边界

- 默认只读扫描，不自动更新程序，不自动应用规则更新，不采集或上传任何数据。
- 任何安装都必须先在界面确认；只从官方白名单来源下载，校验签名与已知 SHA-256，安装后重新检测复验。
- 驱动 / 硬件类永久只读，绝不自动安装驱动。