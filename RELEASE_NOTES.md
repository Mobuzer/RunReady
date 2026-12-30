# RunReady v1.2.0 — 更新说明

发布时间：2026-12-30 · 适用：Windows 10 / 11 x64 · 简体中文 / English

RunReady 是一个只读检测 Windows 运行环境、并从官方来源安全补齐缺失组件的原生桌面工具。本版是首个公开版本，使用 **Rust + Slint** 原生界面，无浏览器 / Node 后台，无账号、无遥测、不上传扫描清单。

---

## 下载

### 首选下载：NSIS 安装程序（推荐）

[**⬇ 下载 RunReady-1.2.0-x64-setup.exe（约 6.8 MB）**](https://github.com/Mobuzer/RunReady/releases/download/v1.2.0/RunReady-1.2.0-x64-setup.exe)

- 适用：Windows 10 / 11 x64。
- 按当前用户安装到 `%LOCALAPPDATA%\RuntimeEnvAssistant\`，不需要管理员权限；只有真正安装运行库时才会弹 UAC。
- 安装时先选择界面语言（简体中文 / English）；选择 English 后，程序面板、托盘、报告和提示均为纯英文。
- 安装程序会在桌面与开始菜单创建 **RunReady** 快捷方式。

> 本版安装包尚未做商业代码签名，Windows SmartScreen 可能显示“未知发布者”；请点“更多信息 → 仍要运行”，并用附件 `SHA256SUMS.txt` 校验。

### 其他下载

| 包 | 说明 |
| --- | --- |
| [RunReady-1.2.0-x64.msi](https://github.com/Mobuzer/RunReady/releases/download/v1.2.0/RunReady-1.2.0-x64.msi) | WiX per-machine 安装包（默认 `Program Files\RunReady`），需要管理员权限；自定义中英双语向导；运行数据写到 `%LOCALAPPDATA%\RuntimeEnvAssistant\` |
| [RunReady-1.2.0-x64-portable.zip](https://github.com/Mobuzer/RunReady/releases/download/v1.2.0/RunReady-1.2.0-x64-portable.zip) | 绿色便携包，解压到任意目录即可运行；数据、日志、下载缓存都在程序目录下，删除目录即清理干净 |
| [SHA256SUMS.txt](https://github.com/Mobuzer/RunReady/releases/download/v1.2.0/SHA256SUMS.txt) | 三个发布包与程序 exe 的 SHA-256 |

---

## 本版功能特性

### 只读扫描与分层展示

- **七大类 / 56 项运行环境检测**：C/C++ 运行库、语言与框架运行时、界面框架与浏览器内核、图形 / 多媒体与 AI、数据库与办公、驱动与硬件接口、外部工具与服务依赖；扫描过程只读，不修改系统。
- **常见程度分层**：56 项分成常用推荐 7 项、按需 20 项、仅特定软件 / 硬件需要 29 项；支持全局概览、常用优先筛选与顶部全局搜索。
- **软件诊断**：可选择任意 exe / dll、从已安装软件列表选择，或直接拖入主窗口，只读分析 PE 导入表与缺失依赖；“这个软件需要什么”会列出该程序需要的运行库组件与本机状态。

### 安全安装与可复验

- **A / B / C 三级处置**：A 级可确认后由程序下载并安装；B 级只给官方入口；C 级只读；驱动 / 硬件类永久只读，永不自动安装驱动。
- **A 级安装流程**：官方白名单 https 域名 → 下载到本地缓存 → SHA-256（规则库有值必比）→ Authenticode 签名校验 → UAC 提权执行 → 安装前尝试创建系统还原点 → 安装后全量重扫复验；退出码成功但复验仍缺失仍判失败。
- **批量安装队列**：只允许 A 级缺失 / 可更新项勾选；确认前列出来源、大小、管理员权限项数、是否需要重启与风险等级；逐项执行、逐项复验，失败不影响后续。
- **规则库独立更新**：支持本地导入或手动在线检查签名规则包（RSA-2048 + SHA-256 验签、官方域名白名单、只读红线校验、变更预览、先备份再替换）。
- **离线包与报告**：可导出 / 导入带哈希清单的离线安装包；扫描与诊断结果可导出 JSON / HTML / CSV 报告。

### 本版新增与收尾

- **可更新检测扩展**：规则库 v1.0.3 新增官方最新版本基准，覆盖 **.NET 6/8/9、Python、Node.js LTS、Git、7-Zip、ImageMagick**；本机实测 Python 3.13.16 与 Node.js 22.23.2.0 正确显示“可更新”，.NET / Git / 7-Zip 最新版不误报。
- **可更新提示更准确**：Python 文件版本解析修正（`3.13.16150.1013` 正确显示为 `3.13.16`）；Python 官方安装包更新到 3.15.3；设备管理器异常项不再混入“可更新”计数。
- **中英双语与统一名称**：安装时可选简体中文 / English；英文模式下界面、托盘、报告、提示均为纯英文；中英文产品名统一为 **RunReady**。
- **界面体验**：首页全局概览、分类卡片 4 列 × 2 行、全选可装、弹窗自适应、安装队列阶段面板、系统托盘浅色 / 深色主题自动切换图标。
- **绿色 / 安装双模式**：绿色便携版；NSIS 按用户安装；WiX MSI per-machine 安装。

---

## 安装与数据位置

- **NSIS 安装版**：程序安装到 `%LOCALAPPDATA%\RuntimeEnvAssistant\`；数据、日志、下载缓存、离线包保存在同一目录，卸载默认保留用户数据。
- **MSI 安装版**：程序默认安装到 `Program Files\RunReady\`；运行时数据写到 `%LOCALAPPDATA%\RuntimeEnvAssistant\`，不向 Program Files 写入用户数据。
- **便携版**：解压后双击 `runtime-env-assistant.exe`；数据保存在 exe 同目录 `data\`、`logs\`。
- 自动检查程序更新与匿名统计固定关闭；程序不联网检查更新、不采集数据；规则库在线检查为手动按钮触发。

---

## 已知限制与验证说明

- 安装包未做商业代码签名，Windows SmartScreen 可能提示“未知发布者”；请核对 `SHA256SUMS.txt`。
- 本版已在本机完成：23 项单元测试、发布版构建与图标嵌入、本机真实扫描与更新检测、软件诊断、A 级安装流程与规则库更新等前期验证；NSIS / MSI / 便携包已成功打包。
- **尚未完成**：干净 Win10 / Win11 虚拟机、真实 U 盘离线端到端回归，以及最新构建在天翼 AI 云电脑上的复测；这些会放在后续版本补做。
- 安装包目前只在本机构建，SmartScreen / 企业环境拦截行为尚未在干净 Windows 环境验证。

---

## 校验

下载后请用 Release 页的 `SHA256SUMS.txt` 核对文件哈希，例如在 PowerShell 中：

```powershell
Get-FileHash .\RunReady-1.2.0-x64-setup.exe -Algorithm SHA256
```

哈希应与 `SHA256SUMS.txt` 中对应行一致。