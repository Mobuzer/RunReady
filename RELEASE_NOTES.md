# RunReady v1.2.3 — Release Notes / 更新说明

发布日期 / Released: 2027-01-01 · Windows 10 / 11 x64 · 简体中文 / English

RunReady 是一个只读检测 Windows 运行环境、并从官方来源安全补齐缺失组件的原生桌面工具（Rust + Slint，无浏览器 / Node 后台、无账号、无遥测、不上传扫描清单）。

Download / 下载: [Installer](https://github.com/Mobuzer/RunReady/releases/download/v1.2.3/RunReady-1.2.3-x64-setup.exe) · [MSI](https://github.com/Mobuzer/RunReady/releases/download/v1.2.3/RunReady-1.2.3-x64.msi) · [Portable ZIP](https://github.com/Mobuzer/RunReady/releases/download/v1.2.3/RunReady-1.2.3-x64-portable.zip) · [SHA256SUMS.txt](https://github.com/Mobuzer/RunReady/releases/download/v1.2.3/SHA256SUMS.txt)

## 中文

### 本版更新

- **内置规则更新源**：设置页无需填写地址，点击「检查规则更新」即可从内置签名规则源检查；手动触发、先预览后备份应用，不自动轮询。
- **一键程序更新**：顶栏「检查更新」手动检查 GitHub 最新正式版；发现新版后显示版本号和「更新」按钮，已安装版下载并校验 `SHA256SUMS.txt` 后自动覆盖安装并重启。
- **单实例与无托盘**：重复双击程序只保留一个窗口，并还原、激活已有窗口；彻底移除托盘图标，点击关闭按钮直接退出程序，最小化仍为普通最小化到任务栏。
- **已安装软件图标**：软件诊断的「从已安装软件选择」列表显示程序真实图标。
- **界面居中与滚动条修复**：修正顶栏、分类卡片、列表标签与名称的垂直居中；为全部列表滚动区域预留右侧间距，滚动条不再压住右侧状态、版本号或选项。
- **纯英文界面补齐**：英文模式下组件名、全角括号、分类摘要、规则更新预览与历史记录等全部显示英文，无中文残留。
- **规则更新检查不闪烁**：检查规则更新时不再引起整页闪动或布局跳变。
- **官方源实时版本检测**：8 类官方源 / 12 个组件支持实时获取最新版本（VC++ Redist、.NET、Adoptium、Python、WebView2、CUDA、Git 等），网络异常自动回退规则库并标注来源；实时结果带本地缓存与磁盘兜底。
- **官方源健康自检**：设置页「官方源自检」一次只读校验三项——规则库结构与红线、全部实时源重新解析、A 级官方直链可用性（响应头范围请求、重定向域名白名单、HTML/异常小包检查）；弹窗逐条展示，结果写入 `[self-check]` / `[source-check]` 日志。
- **签名校验与还原点更严格透明**：Authenticode 要求有效签名且证书 CN 或 O 与规则发布者精确相等（兼容 .NET `CN=.NET, O=Microsoft Corporation`），记录证书指纹；确认弹窗做还原点只读预检，并区分系统保护关闭与 24 小时内已创建过的频率限制。
- **全新 L2 图标**：白色留白圆角牌 + 三格校验标记，加粗黑色线稿与对勾，9 档多尺寸 ICO 与反白线稿同步替换程序、窗口、安装包图标。
- **发布卫生与测试**：仓库排除私有签名密钥和本机数据目录；新增 Windows CI、Issue 模板与 `docs\虚拟机验收清单.md`；中英文 README、用户说明与开发说明同步更新。

### 下载与安装

| 包 | 说明 |
| --- | --- |
| `RunReady-1.2.3-x64-setup.exe` | NSIS 按用户安装（推荐），安装时选择简体中文 / English |
| `RunReady-1.2.3-x64.msi` | WiX per-machine 安装，默认 `Program Files\RunReady\`，自定义双语向导 |
| `RunReady-1.2.3-x64-portable.zip` | 绿色便携包，解压即用，数据在程序目录 |

安装包尚未做商业代码签名，SmartScreen 可能提示“未知发布者”；请核对 `SHA256SUMS.txt`。

### 已知限制

- 干净 Win10 / Win11 虚拟机、真实 U 盘离线端到端回归与云电脑复测建议按 `docs\虚拟机验收清单.md` 在发布前完成并回传结果。
- 便携版自动更新需手动替换新版压缩包；自动覆盖更新适用于安装版。

## English

### What's new

- **Built-in rule feed**: no URL to fill in on the Settings page; click "Check rule updates" to check the built-in signed feed. Manual only, preview then backup/apply, never auto-polls.
- **One-click app update**: the header's "Check updates" button checks the latest stable GitHub Release on demand; when a newer version exists, its version number and an "Update" button appear. Installed builds download and verify `SHA256SUMS.txt`, install over the current version and restart automatically.
- **Single instance & no tray icon**: launching the app again keeps a single window and restores/focuses the existing one. The tray icon is removed entirely; the close button exits immediately while minimize remains normal minimize-to-taskbar.
- **Installed software icons**: the "Choose installed software" dialog in Software Diagnostics now shows real program icons.
- **Centering and scrollbar fixes**: fixed vertical centering in the header, category cards and list labels/names; added right-side padding to every scrolling list so scrollbars no longer overlap statuses, version numbers or options.
- **Complete English UI**: component names, full-width punctuation, category summaries, rule-update previews and history records now render fully in English with no leftover Chinese.
- **No flicker on rule checks**: checking rule updates no longer flashes or shifts the page.
- **Live official version detection**: 8 official providers / 12 components now fetch the latest version live (VC++ Redist, .NET, Adoptium, Python, WebView2, CUDA, Git, etc.) with automatic fallback to the rule base and source labels; live results use memory and disk caches with stale fallback.
- **Official source health check**: "Check official sources" in Settings performs one read-only pass over rule-base structure and red lines, all live providers, and Tier A official direct links (Range GET headers, redirect allowlist check, HTML/undersized-response check); results are listed in a dialog and logged as `[self-check]` / `[source-check]`.
- **Stricter, more transparent signature and restore-point handling**: Authenticode requires a valid signature with certificate CN or O exactly equal to the rule publisher (supports .NET `CN=.NET, O=Microsoft Corporation`) and logs the thumbprint; the confirmation dialog adds a read-only restore-point preflight and distinguishes disabled System Protection from the 24-hour creation-frequency limit.
- **New L2 icon**: white rounded plate with the three-module/check mark, bolder black line work and check mark; all 9 ICO sizes and the reversed white variant now replace the app, window and installer icons.
- **Release hygiene and testing**: repo excludes private signing keys and local data folders; adds Windows CI, an issue template, and `docs\虚拟机验收清单.md`; Chinese/English README, user guide and developer notes updated.

### Downloads & installation

| Package | Description |
| --- | --- |
| `RunReady-1.2.3-x64-setup.exe` | NSIS per-user installer (recommended); choose Simplified Chinese / English during setup |
| `RunReady-1.2.3-x64.msi` | WiX per-machine installer, default `Program Files\RunReady\`, custom bilingual wizard |
| `RunReady-1.2.3-x64-portable.zip` | Portable ZIP; unzip and run, data stays beside the exe |

Installers are not commercially code-signed yet; SmartScreen may warn about an unknown publisher. Verify with `SHA256SUMS.txt`.

### Known limitations

- Clean Windows 10/11 VM testing, end-to-end USB offline testing and cloud-PC retesting should be completed using `docs\虚拟机验收清单.md` before publishing.
- Portable builds update by replacing the ZIP manually; automatic in-place update applies to installed builds.