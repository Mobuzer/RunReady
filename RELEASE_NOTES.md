# RunReady v1.2.2 — Release Notes / 更新说明

发布日期 / Released: 2026-12-30 · Windows 10 / 11 x64 · 简体中文 / English

RunReady 是一个只读检测 Windows 运行环境、并从官方来源安全补齐缺失组件的原生桌面工具（Rust + Slint，无浏览器 / Node 后台、无账号、无遥测、不上传扫描清单）。

Download / 下载: [Installer](https://github.com/Mobuzer/RunReady/releases/download/v1.2.2/RunReady-1.2.2-x64-setup.exe) · [MSI](https://github.com/Mobuzer/RunReady/releases/download/v1.2.2/RunReady-1.2.2-x64.msi) · [Portable ZIP](https://github.com/Mobuzer/RunReady/releases/download/v1.2.2/RunReady-1.2.2-x64-portable.zip) · [SHA256SUMS.txt](https://github.com/Mobuzer/RunReady/releases/download/v1.2.2/SHA256SUMS.txt)

## 中文

### 本版更新

- **内置规则更新源**：设置页无需填写地址，点击「检查规则更新」即可从内置签名规则源检查；手动触发、先预览后备份应用，不自动轮询。
- **一键程序更新**：顶栏「检查更新」手动检查 GitHub 最新正式版；发现新版后显示版本号和「更新」按钮，已安装版下载并校验 `SHA256SUMS.txt` 后自动覆盖安装并重启。
- **单实例与无托盘**：重复双击程序只保留一个窗口，并还原、激活已有窗口；彻底移除托盘图标，点击关闭按钮直接退出程序，最小化仍为普通最小化到任务栏。
- **已安装软件图标**：软件诊断的「从已安装软件选择」列表显示程序真实图标。
- **界面居中与滚动条修复**：修正顶栏、分类卡片、列表标签与名称的垂直居中；为全部列表滚动区域预留右侧间距，滚动条不再压住右侧状态、版本号或选项。
- **纯英文界面补齐**：英文模式下组件名、全角括号、分类摘要、规则更新预览与历史记录等全部显示英文，无中文残留。
- **规则更新检查不闪烁**：检查规则更新时不再引起整页闪动或布局跳变。

### 下载与安装

| 包 | 说明 |
| --- | --- |
| `RunReady-1.2.2-x64-setup.exe` | NSIS 按用户安装（推荐），安装时选择简体中文 / English |
| `RunReady-1.2.2-x64.msi` | WiX per-machine 安装，默认 `Program Files\RunReady\`，自定义双语向导 |
| `RunReady-1.2.2-x64-portable.zip` | 绿色便携包，解压即用，数据在程序目录 |

安装包尚未做商业代码签名，SmartScreen 可能提示“未知发布者”；请核对 `SHA256SUMS.txt`。

### 已知限制

- 干净 Win10 / Win11 虚拟机、真实 U 盘离线端到端回归与云电脑复测仍待后续补做。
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

### Downloads & installation

| Package | Description |
| --- | --- |
| `RunReady-1.2.2-x64-setup.exe` | NSIS per-user installer (recommended); choose Simplified Chinese / English during setup |
| `RunReady-1.2.2-x64.msi` | WiX per-machine installer, default `Program Files\RunReady\`, custom bilingual wizard |
| `RunReady-1.2.2-x64-portable.zip` | Portable ZIP; unzip and run, data stays beside the exe |

Installers are not commercially code-signed yet; SmartScreen may warn about an unknown publisher. Verify with `SHA256SUMS.txt`.

### Known limitations

- Clean Windows 10/11 VM testing, end-to-end USB offline testing and cloud-PC retesting remain for a later release.
- Portable builds update by replacing the ZIP manually; automatic in-place update applies to installed builds.