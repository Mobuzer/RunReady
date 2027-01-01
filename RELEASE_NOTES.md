# RunReady v1.2.4 — Release Notes / 更新说明

发布日期 / Released: 2027-01-01 · Windows 10 / 11 x64 · 简体中文 / English

RunReady 是一个只读检测 Windows 运行环境、并从官方来源安全补齐缺失组件的原生桌面工具（Rust + Slint，无浏览器 / Node 后台、无账号、无遥测、不上传扫描清单）。

Download / 下载: [Installer](https://github.com/Mobuzer/RunReady/releases/download/v1.2.4/RunReady-1.2.4-x64-setup.exe) · [MSI](https://github.com/Mobuzer/RunReady/releases/download/v1.2.4/RunReady-1.2.4-x64.msi) · [Portable ZIP](https://github.com/Mobuzer/RunReady/releases/download/v1.2.4/RunReady-1.2.4-x64-portable.zip) · [SHA256SUMS.txt](https://github.com/Mobuzer/RunReady/releases/download/v1.2.4/SHA256SUMS.txt)

## 中文

### 本版更新

- **非提权安装不再闪现 PowerShell 控制台**：提权外层查询进程使用隐藏窗口，内层管理员 PowerShell 以隐藏方式启动，避免后台蓝窗抢焦点；确认弹窗补充说明——每项需要管理员权限的安装会各弹一次 UAC，系统可能把授权框显示为已签名的 Windows PowerShell，属正常现象。
- **「取消剩余」更快生效**：整批共享取消信号会立即通知后台预下载线程停止，不再等当前预下载结束；下载连接/读取超时同步缩短，弱网或取消后的等待时间明显减少。
- **失败退出码更友好**：缺少 winget（Windows「应用安装程序」）时直接给出中文修复建议，不再只显示不明退出码；DirectX 9 安装器返回 `-9` 时明确说明这是微软 DirectX 安装器的退出码、不是 RunReady 程序异常，并给出重新扫描、Windows Update 或官方在线安装包等处理建议。
- **非零退出码但已生效不再误判**：安装器返回非零退出码、但安装后重新检测已确认组件存在时，按成功处理并在结果中如实保留退出码。
- **历史记录与英文界面修正**：历史详情中的 `退出码 Some(-9)` 改为 `-9`（无退出码显示 `—`）；英文首页「Common recommendations pending」使用半角冒号，组件名中的括号说明也完整翻译，不再残留全角标点或中文。
- **默认窗口尺寸适配 150% 缩放**：默认高度 780 → 720，最小高度 720 → 660，1080p 笔记本在 150% 缩放下窗口底部不再被任务栏遮挡。

### 下载与安装

| 包 | 说明 |
| --- | --- |
| `RunReady-1.2.4-x64-setup.exe` | NSIS 按用户安装（推荐），安装时选择简体中文 / English |
| `RunReady-1.2.4-x64.msi` | WiX per-machine 安装，默认 `Program Files\RunReady\`，自定义双语向导 |
| `RunReady-1.2.4-x64-portable.zip` | 绿色便携包，解压即用，数据在程序目录 |

安装包尚未做商业代码签名，SmartScreen 可能提示“未知发布者”；请核对 `SHA256SUMS.txt`。

### 已知限制

- 真实 UAC 安全桌面的自动点击、弱网长下载过程中的完整取消端到端复测仍受测试环境限制，当前由单元测试与虚拟机实际操作路径验证覆盖。
- 便携版自动更新需手动替换新版压缩包；自动覆盖更新适用于安装版。

## English

### What's new

- **No console flash on non-elevated installs**: the outer elevation helper runs without a window and the elevated PowerShell process starts hidden, so the blue console no longer flashes or steals focus. Confirmation dialogs now explain that each admin-requiring item prompts UAC once and Windows may show it as the signed Windows PowerShell process, which is expected.
- **Faster "Cancel remaining"**: a shared batch cancel signal now stops background prefetch threads immediately instead of waiting for the current download; connect/read timeouts are shorter, reducing waits on weak networks or after cancelling.
- **Friendlier failure messages**: when winget (Windows "App Installer") is unavailable, RunReady now explains how to restore it instead of showing an unexplained exit code. When the DirectX 9 installer returns `-9`, the message states that this is Microsoft's DirectX installer exit code, not a RunReady crash, and suggests rescanning, running Windows Update or using the official runtime installer.
- **Non-zero exit with verified install is no longer misreported**: if the installer returns a non-zero exit code but the post-install scan confirms the component is present, the item is treated as successful while still reporting the exit code.
- **History and English UI fixes**: history details now show `-9` instead of `退出码 Some(-9)` (and `—` when absent). The English home banner uses an ASCII colon and the component parenthetical is translated, removing leftover full-width punctuation and Chinese text.
- **Default window fits 150% scaling**: preferred height reduced from 780 to 720 and minimum height from 720 to 660, so the bottom status bar stays above the taskbar on 1080p laptops at 150% scaling.

### Downloads & installation

| Package | Description |
| --- | --- |
| `RunReady-1.2.4-x64-setup.exe` | NSIS per-user installer (recommended); choose Simplified Chinese / English during setup |
| `RunReady-1.2.4-x64.msi` | WiX per-machine installer, default `Program Files\RunReady\`, custom bilingual wizard |
| `RunReady-1.2.4-x64-portable.zip` | Portable ZIP; unzip and run, data stays beside the exe |

Installers are not commercially code-signed yet; SmartScreen may warn about an unknown publisher. Verify with `SHA256SUMS.txt`.

### Known limitations

- Automated clicking of the real UAC secure desktop and full end-to-end cancellation during a long weak-network download remain limited by the test environment; they are covered by unit tests and tested VM paths.
- Portable builds update by replacing the ZIP manually; automatic in-place update applies to installed builds.
