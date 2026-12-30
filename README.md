# RunReady

**RunReady** 是一个原生 Windows 运行环境检测与补齐工具：只读扫描本机七大类运行环境，告诉你「缺什么、装什么、从哪装、装完怎么验」，并从官方来源安全安装缺失组件。Rust + Slint 原生界面，无浏览器 / Node 后台、无账号、无遥测、不上传清单。

[**⬇ 下载 v1.2.0 — x64 安装程序（推荐）**](../../releases/download/v1.2.0/RunReady-1.2.0-x64-setup.exe) · [全部版本](../../releases) · [MSI 安装包](../../releases/download/v1.2.0/RunReady-1.2.0-x64.msi) · [便携 ZIP](../../releases/download/v1.2.0/RunReady-1.2.0-x64-portable.zip)

> 当前发布版本：**v1.2.0**（2026-12-30）· 适用 Windows 10 / 11 x64。安装包尚未做商业代码签名，SmartScreen 可能提示“未知发布者”；请点“更多信息 → 仍要运行”，并用 Release 页 `SHA256SUMS.txt` 校验。

> 详细需求见 `任务书.md`；设计取舍与技术栈记录见 `docs/开发说明.md`。

## 当前功能版本：v1.2（绿色便携）

已实现：

- **七大类 / 56 项只读检测**（约 2–3 秒）：C/C++ 运行库、语言与框架运行时、界面框架与浏览器内核、图形/多媒体与 AI、数据库与办公、驱动与硬件接口、外部工具与服务依赖。
- **常见程度分层（v1.2）**：56 项按官方清单分成三档——**常用推荐 7 项**（VC++ 2015–2022 x64/x86、.NET Framework 4.8、.NET 8 Desktop Runtime、WebView2、DirectX 9、DirectX 12）、**按需 20 项**、**仅特定软件/硬件需要 29 项**；列表每行有「常用 / 按需 / 特定」标签，详情有「常见程度」说明，分类页与全局页都有「常用优先 / 只看常用缺失」入口。全部仍是从官方地址按需下载完整官方包，不是全网运行库合集。
- **首页全局概览（v1.2）**：「全局扫描 · 需要什么」卡片汇总总数/缺失/可更新/已装/未知，直接列出常用推荐待补项、按需待补数、仅特定软件需要数与未知只读数；可一键「查看全部缺失」，没有常用待补时按钮改为「查看常用推荐」进入常用全部列表。七张分类卡片改为 **4 列 × 2 行**，一屏完整显示不再被底栏截断。
- **顶部全局搜索（v1.5）**：顶栏新增搜索框和「搜索」按钮，支持回车；在任何页面都能跨七大类按关键词找组件，匹配组件名称、ID、分类、检测依据、建议操作、规则说明与适用对象，支持空格分隔多关键词同时命中（如 `framework 4.8`）和常见简称（`VC++` / `VC` / `VCRedist` → Visual C++，`dotnet` / `netfx` → .NET）；搜索结果复用分类列表，可继续按状态筛选或点「全选可装」批量勾选，空结果显示专门提示，点「清除搜索」回到全部组件。
- **程序图标方案（v1.6）**：黑白极简、透明底无边框、**黑色细线条描边**——三个空心圆角模块方框代表各类运行环境集成，右下角细线圆头对勾代表检测/补齐/复验通过；提供标准细线母版（40px+，线宽 10）与 16–32px 小尺寸细线母版（线宽 1.15）、深色场景反白版、矢量 SVG、9 尺寸主/反白 ICO 与各尺寸 PNG，以及 1600×1340 方案展示板 `assets\icon-sheet.png`；应用内顶栏左上角直接使用 40px 黑色细线主标（不再使用黑底徽章）。完整规范与生成/嵌入链路见 `docs\图标设计方案.md`。
- **界面与报告细节（v1.2 收尾）**：顶部概览卡压缩到 88px；分类页移除重复按钮；「从已安装软件选择」弹窗高度随列表行数自适应；软件诊断「这个软件需要什么」改为现场使用磁盘规则库（应用规则更新后无需重启即可反映）；报告 JSON / HTML / CSV 增加档位字段与 `tier_summary` 档位汇总。
- **小白可用性优化（v1.2）**：分类页、搜索页与全局列表筛选栏下固定显示 A/B/C 级说明和当前视图「待处理 / 可一键安装 / 其余仅官方入口」统计；「全选可装」有状态栏反馈和底部已选摘要；「清除搜索」回到全部组件并提示；「从已安装软件选择」过滤卸载程序，发行商按完整单词匹配（搜 `Intel` 不误命中 `Artificial Intelligence`）；离线缓存为空时「导出离线包 / 清理缓存」置灰并说明原因；导出报告完成后弹窗显示保存目录并可「打开所在文件夹」；自定义检测项空表单就地提示示例；设置页统一为「签名指纹」「默认安全策略」；详情弹窗增加「操作方式」行并统一 B 级建议文案。
- **三级处置**：A 级可确认后由程序下载并安装；B 级只给官方入口/引导；C 级只读。大类 6（驱动/硬件）全部只读，**永不自动装驱动**。
- **首页**：分类卡片 + 汇总条 + 全局概览；**分类详情页**：状态筛选（全部/缺失/可更新/已安装/未知，全局页另有常用优先）与条目列表；**条目详情弹窗**：依据、来源、大小、是否重启、卸载方式、官方页面、常见程度等；**安装确认弹窗**：安装前把来源/校验/风险/是否需要管理员权限/是否重启和完整流程摆清楚。
- **A 级安装流程**（代码已实现，见 `src/install.rs`）：白名单 https 域名 → 下载到 `data\downloads\<id>\` → SHA-256（规则库有则必比）→ Authenticode 签名校验 → UAC 提权执行，执行前尝试创建系统还原点并写 `data\last_restore.txt` → 安装后**全量重扫复验**，退出码为 0 但复验仍缺失仍判失败 → 写历史与日志。
- **多选批量安装队列**：分类页里只有「A 级 + 缺失/可更新 + 有可用自动安装方案」的条目左侧会出现勾选框（已安装/B 级/C 级/驱动只读条目不可勾选）；勾选后底部出现批量操作条（已选数量 / 清空选择 / 安装所选），点击后弹出批量预检清单（逐个列出状态·方式·约大小·来源，以及合计大小、管理员权限项数、是否需要重启、风险等级），确认后按顺序逐个执行（单个失败不影响后续），每项装完立刻全量重扫复验并写入最近操作记录，安装进度带「（i/n）组件名：」前缀，可随时点「取消剩余」跳过尚未开始的项（首页进度行与分类页底部批量条都能点）；成功的条目自动取消勾选，失败的保留勾选便于重试。
- **安装队列阶段面板**：安装/批量安装期间首页汇总条下方显示队列列表，逐项标出「排队中 / 下载中 / 校验中 / 安装中 / 复验中 / 成功 / 失败 / 需重启 / 已跳过」及当前说明（如下载进度、签名校验、等待开始）；结束后保留结果，可点「清空记录」收起，下次开始安装时自动重置。
- **偏好设置（设置与信息页）**：下载目录（留空 = 默认 `data\downloads`，缓存与离线包都使用它）、缓存上限（MB，默认 2048，0 = 不限制；安装结束或保存设置时超出上限按最旧优先清理下载缓存，跳过 `.part` 临时文件）、代理（留空 = 跟随系统当前用户代理，也可自定义 `http://host:port`）；全部只保存在本机 `data\settings.json`，不改动任何系统设置，可「恢复默认」。自动检查更新与匿名统计在偏好设置卡片下方以关闭状态明确展示（固定关闭，不联网检查、不采集）。
- **软件诊断（v1.2，首页「软件诊断」或直接进入）**：选择任意 exe / dll 做纯只读依赖分析——读取 PE 头判断架构/位数（x86/x64/ARM64）与是否 .NET 托管程序，解析普通导入表与延迟导入表，在 exe 同目录、System32 / SysWOW64 逐个查找依赖 DLL；列出每个 DLL 的查找结果（已找到 / 系统 API / 未找到 / 位数不符），把「未找到 / 位数不符」排在最前并尽量映射到七大类组件（如 MSVCR110.dll → Visual C++ 2012 运行库），给出建议并可一键「查看组件」打开对应条目详情（沿用已扫描组件状态）；不运行该程序、不改动文件、不联网；支持「重新选择 exe」与「清空」；除了点击「选择 exe 分析」弹系统文件对话框、把 exe / dll 从资源管理器直接拖进主窗口，v1.2 还支持**「从已安装软件选择」**：从注册表只读读取已安装程序并尽量定位主程序 exe，可按名称/发行商/路径筛选（发行商整词匹配，且自动跳过卸载程序），点选即分析；诊断结果新增**「这个软件需要什么」**卡片，按导入表汇总该程序依赖的运行库组件（如 VC++ 2012 x64）、本机已装/缺失状态与档位说明，可点「查看组件」。
- **规则库独立更新与签名校验（设置页「规则库独立更新」）**：规则库可脱离程序单独升级——用 `tools\sign-rules.ps1` 把新 `components.json` 签成更新包（JSON 信封：`payload_b64` + `signature_b64`，RSASSA-PKCS1-v1_5 + SHA-256，RSA-2048）；程序内置公钥验签（指纹显示在界面上），验签通过后还会核对 schema、官方域名白名单（只允许官方后缀）、驱动/硬件与办公数据库只读红线（这些条目永不能被更新改成可自动安装）、新组件只能以 guide 只读说明加入、exe/msi 必须有发布者与 https 官方地址；全部通过后先在设置页展示「旧版本 → 新版本、变更/新增/移除条目、白名单变化」，用户点「确认应用更新」才写入：自动把旧规则备份到 `data\rules-backups\components-<旧版本>-<时间>.json`，原子替换 `rules\components.json`，并记录 `data\rules-last-update.json`（重启程序后生效）；「恢复内置规则」可随时回到程序自带规则并先备份当前规则；被篡改或未签名的包一律拒绝并写日志。私钥不入库（本机保存在 `data\rules_private.pem`，请自行妥善保存）。
- **自定义检测项**：大类 7 页面右上角或设置页点「自定义检测项」，可手动添加要检测的 **exe 文件 / 目录 / Windows 服务名**（名称 + 类型 + 目标），仅保存在本机 `data\custom_items.json`；添加后立刻检测并并入大类 7 列表（C 级只读：exe 显示文件是否存在及版本、目录显示是否存在、服务显示是否注册及启动类型），支持在弹窗里查看列表和删除，不提供自动安装，不启停服务、不改启动类型；最多 50 条，重复类型+目标会被拒绝。
- **最近操作记录 / 离线缓存 / 设置与信息** 三页；**导出报告**（同时生成同名 `.json` / `.html` / `.csv` 到 `data\reports\`，完成后弹窗显示目录并可打开所在文件夹）。
- **规则库在线检查更新（手动触发）**：设置页「规则库独立更新」新增「规则更新源」输入框（留空 = 未配置；远程必须 `https://`，仅 `127.0.0.1` / `localhost` 允许 http 调试）与「检查规则更新」按钮。点击后带超时与 2MB 上限拉取签名更新包，验签并展示版本/变更预览/指纹，用户点确认才应用（先备份旧规则再原子替换），**不自动检查、不静默应用**。本地导入签名包与在线拉取共用同一套验签、校验与应用逻辑。
- **系统托盘**：关闭主窗口时隐藏到托盘并弹气泡提示；托盘图标使用 exe 内嵌图标，并按 Windows 浅色/深色应用主题自动切换主图标（黑色）或反白版（白色），主题变化与资源管理器重启后自动刷新；双击左键恢复主窗口，右键菜单提供「显示主窗口 / 退出程序」。
- **绿色 / 安装双模式**：绿色便携版、NSIS 安装版（按用户安装到 `%LOCALAPPDATA%\RuntimeEnvAssistant`）、WiX MSI 安装版（per-machine 安装到 `Program Files\RunReady`，运行时数据回退到 `%LOCALAPPDATA%\RuntimeEnvAssistant`，不往 Program Files 写数据）。
- **界面语言（简体中文 / English）**：安装时先选择语言。NSIS 安装器提供完整中英文界面（安装器自身随选择切换，并同步切换安装后快捷方式名称）；MSI 使用完全自定义的中英双语向导（首屏选择语言后，欢迎、选择安装位置、确认、进度、完成页与安装后快捷方式均使用所选语言）；程序启动读取安装目录 `language.txt`（或注册表 `Language`），选 English 后面板、托盘菜单、报告与提示均为纯英文，不夹杂中文；中文模式保持原样。绿色便携版可在 exe 同目录放一个内容为 `en` 或 `zh` 的 `language.txt` 切换。
- **离线包**：离线缓存页可「导出离线包」（把已缓存的官方安装包复制到选定文件夹，并生成 `manifest.json` 哈希清单）和「导入离线包」（逐项校验条目、官方地址、文件名、大小、SHA-256 与数字签名，通过才写入缓存；被篡改或缺文件的一律拒绝并写日志）；缓存为空时导出/清理按钮置灰并提示先安装一个 A 级组件。
- **日志滚动**：`logs\app-YYYYMMDD.log` 启动时自动清理 30 天前的旧日志。
- **绿色便携**：所有数据都在程序目录 `data\`、`logs\` 下。

## 当前实测情况（2026-12-30 更新）

- **已走通的真实安装**：winget（7-Zip 26.6.0）、exe（.NET 8 Desktop Runtime，下载→签名→SHA-256→提权安装→复验通过）、**msi（XNA Framework 4.0 Refresh，微软官方 `xnafx40_redist.msi`，SHA-256 比对→msiexec 静默安装→复验 4.0.30901.0 通过）**、**dism（NetFx3，RunReady 触发的 DISM 在 Windows Update 收尾后成功将 NetFx3 置为 Enabled，复扫显示已安装 3.5 (Release 0)，DISM 日志 `Reboot required=no`）**；112 磁盘不足失败提示仍保留并已验证。
- **已发布**：v1.2.0 已发布到 GitHub Release（含 NSIS 安装程序、MSI、便携 ZIP、更新说明与 `SHA256SUMS.txt`）。
- **后续待补**：干净 Win10/11 虚拟机 + 真实 U 盘离线端到端回归尚未执行（仅本机离线导出/导入与篡改拒绝验证）；最新构建的云电脑复测也留到后续版本补做。
- **安装包**：`data\build-installers.ps1` 可一次生成便携 zip、NSIS 安装 exe、WiX MSI 到 `dist\`；安装包尚未做代码签名（无证书），SmartScreen 可能提示未知发布者。
- **自动检查更新 / 匿名统计**：仍固定关闭展示，不联网检查程序更新、不采集数据；规则库在线检查更新为手动按钮触发。
- **已安装软件识别**：卸载注册表（DisplayIcon / InstallLocation / 卸载目录 / Program Files 同名目录）之外新增**开始菜单 `.lnk` 快捷方式兜底**，并过滤 Windows 系统目录内置工具快捷方式，本机可分析软件从 41 个增至 49 个真实软件；搜索框已用真实虚拟键码序列实测逐键输入筛选。

## 目录结构

```
运行环境集成助手\
├─ Cargo.toml / Cargo.lock / build.rs
├─ src\             Rust 源码（main / model / util / rules / scan / install / offline / report / custom / settings / rule_update / tray）
├─ ui\main.slint    Slint 界面（单文件，黑白极简）
├─ rules\components.json   组件与处置规则库（schema 1，rules_version 1.0.3，56 项）
├─ installer\windows\       NSIS 脚本（nsis\runtime-env-assistant.nsi）与 WiX MSI 源（msi\Product.wxs）
├─ assets\          图标资产：icon.ico / icon-white.ico（各 9 尺寸）、icon.svg、icon-<size>.png、icon-white-64.png、icon-sheet.png（方案板）
├─ tools\           make-icon.ps1 / make-icon-sheet.ps1（生成图标与方案板）/ embed-icon.ps1（双组图标写进 exe 资源）/ sign-rules.ps1（签规则更新包）
├─ dist\            安装包产物（不入库）：便携 zip / NSIS exe / MSI
├─ docs\           开发说明 / 用户使用说明 / 测试报告 / 进度记录 / 图标设计方案 / 规则库schema说明
├─ data\            运行数据（scan_cache / history / reports / downloads / last_restore）
├─ logs\            运行日志 app-YYYYMMDD.log
└─ target\          编译产物（不入库）
```

## 构建与运行

工具链都在 D 盘（不在系统 PATH 里，先在当前 PowerShell 里拼上）：

```powershell
$env:Path = "D:\A1\rust\cargo\bin;D:\AIBuildTools\VSBuildTools;" + $env:Path
cd D:\运行环境集成助手

cargo build                 # 调试版：target\debug\runtime-env-assistant.exe
cargo build --release       # 发布版：target\release\runtime-env-assistant.exe

# 把 assets\icon.ico 与 assets\icon-white.ico 写进 exe 资源（先确保该 exe 没在运行）
pwsh tools\embed-icon.ps1 -Exe target\release\runtime-env-assistant.exe
# 重新生成图标与方案展示板（改图形后）
pwsh tools\make-icon.ps1
pwsh tools\make-icon-sheet.ps1

# 测试与构建脚本
powershell -ExecutionPolicy Bypass -File data\test.ps1          # cargo test（当前 17 项）
powershell -ExecutionPolicy Bypass -File data\build.ps1 release # release 构建（随后运行 embed-icon.ps1）

# 构建三类安装包：先 release + embed-icon，再运行
powershell -ExecutionPolicy Bypass -File data\build-installers.ps1 -Version 1.2.0
# 工具位置：D:\A1\wix314\bin（candle/light）、D:\A1\nsis310\bin\nsis-3.10\makensis.exe
```

## 数据落盘（绿色便携在程序目录；MSI 安装版回退到 `%LOCALAPPDATA%\RuntimeEnvAssistant\`）

| 路径 | 说明 |
| --- | --- |
| `data\scan_cache.json` | 上一次扫描快照（启动先展示缓存，再后台刷新） |
| `data\history.json` | 本机做过的安装/校验结果 |
| `data\reports\report-*.json\|html\|csv` | 导出的检测报告（三种格式同名） |
| `data\downloads\{id}\` | 已下载的官方安装包缓存（离线可用；每次安装前重新校验） |
| `data\custom_items.json` | 用户自定义的只读检测项（exe / 目录 / 服务名，仅本机保存） |
| `data\last_restore.txt` | 最近一次安装前尝试创建系统还原点的结果 |
| `logs\app-YYYYMMDD.log` | 运行日志 |

## 规则库

- 版本 `rules_version: 1.0.3`（2026-12-30：新增 `latest` 官方最新版本基准，已覆盖 .NET 6/8/9、Python、Node.js LTS、Git、7-Zip、ImageMagick；Python 安装包更新为 3.15.3；修正设备异常项不再混入“可更新”统计），56 个组件，字段：`id / name / cat / level / arch / tier / kind / detect / source / url / winget / silent_args / sha256 / publisher / latest / size_mb / reboot / uninstall / homepage / note` 等，见 `rules\components.json` 与 `docs\规则库schema说明.md`。
- 下载域名必须在 `allowed_domains` 白名单内（微软、Python、Node.js、Git、7-Zip、FFmpeg、ImageMagick 等官方站点）。
- `sha256` 目前仅 XNA 4.0 MSI 填了实测值 `2b03c130…a83b27`；其余多数留空，以发布者核对 + Authenticode 签名校验为准并如实记日志；补全哈希后会自动强校验。

## 界面验收与调试

`data\shot.ps1` 是本机验收用的整窗截图脚本（不在版本库内），程序支持以下调试用环境变量（不影响正常使用）：

- `REA_START_PAGE=0..5` 启动直接到指定页（5 = 软件诊断）；
- `REA_START_CAT=1..7` 启动直接进指定分类；
- `REA_DEMO_DETAIL=<索引>` 启动直接打开某条目详情（加 `REA_DEMO_CONFIRM=1` 弹安装确认框）；
- `REA_DEMO_EXPORT=1` 扫描完成后自动导出一次报告；
- `REA_DEMO_OFFLINE_EXPORT=<目录>` / `REA_DEMO_OFFLINE_IMPORT=<目录>` 启动时直接导出 / 导入离线包（不弹选择框）；
- `REA_DEMO_SELECT=<id1,id2,...>` 扫描完成后自动勾选这些条目（配合 `REA_DEMO_BATCH=1` 直接弹出批量安装确认框）；
- `REA_DEMO_CUSTOM=1` 扫描完成后直接打开「自定义检测项」弹窗；`REA_DEMO_CUSTOM_ADD=<名称>|<exe/dir/service>|<目标>` 扫描完成后自动添加一条自定义检测项；
- `REA_DEMO_BUSY=1`（配合 `REA_DEMO_SELECT` 与首页/分类页）仅模拟批量队列运行中的界面状态，用于验收进度条、「取消剩余」入口与队列面板，不会启动任何安装；
- `REA_DEMO_QUEUE_DONE=1` 仅在首页展示安装队列各阶段（成功/下载中/校验中/安装中/需重启/失败/排队中/已跳过）的样式，不启动任何安装；
- `REA_DEMO_DIAG=<exe 路径>` 扫描完成后直接把该文件的分析结果填进软件诊断页（不弹选择框，仅验收用）；
- `REA_DEMO_DROP=<exe 路径>` 启动后向主窗口投递一条 WM_DROPFILES 消息，模拟把该文件从资源管理器拖进窗口，走真实的拖入分析链路（仅验收用）；
- `REA_DEMO_DIAG_APPS=<关键词>` 扫描完成后打开「选择已安装的软件」弹窗并预填搜索；`REA_DEMO_DIAG_APP=<关键词>` 直接选第一个匹配的已安装软件分析；`REA_START_CAT=0`（配合 `REA_START_FILTER=0/1/5`）直接进入全局跨分类视图；`REA_DEMO_SEARCH=<关键词>` 直接进入该关键词的跨七大类搜索结果页（仅验收用）；
- `REA_DEMO_RULE_PKG=<更新包路径>` 启动时直接验签并展示规则更新预览（仅界面验收用，不落盘）；`REA_DEMO_SCROLL_Y=<像素>` 联动设置页滚动位置（配合截图验收）。

## 安全边界

- 默认只读扫描，不联网遥测、不自动更新规则库。
- 任何安装都必须先在界面确认（展示来源、校验、风险、是否管理员、是否重启）。
- 只从官方白名单域名下载；校验签名与已知 SHA-256；安装后重新检测复验，不凭退出码断言成功。
- 驱动/硬件类（大类 6）永久只读，绝不自动安装驱动。