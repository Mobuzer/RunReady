# 运行环境集成助手（Runtime Env Assistant）

Windows 绿色便携桌面工具：只读检测本机七大类运行环境，告诉你「缺什么、装什么、从哪装、装完怎么验」。
原生 **Rust + Slint**，黑白极简界面；数据全部保存在程序目录 `data\`，无账号、无遥测、不上传清单。

> 详细需求见 `任务书.md`；设计取舍与技术栈记录见 `docs/开发说明.md`。

## 当前功能版本：v1.1（绿色便携）

已实现：

- **七大类 / 56 项只读检测**（约 2–3 秒）：C/C++ 运行库、语言与框架运行时、界面框架与浏览器内核、图形/多媒体与 AI、数据库与办公、驱动与硬件接口、外部工具与服务依赖。
- **三级处置**：A 级可确认后由程序下载并安装；B 级只给官方入口/引导；C 级只读。大类 6（驱动/硬件）全部只读，**永不自动装驱动**。
- **首页**：分类卡片 + 汇总条；**分类详情页**：状态筛选（全部/缺失/可更新/已安装/未知）与条目列表；**条目详情弹窗**：依据、来源、大小、是否重启、卸载方式、官方页面等；**安装确认弹窗**：安装前把来源/校验/风险/是否需要管理员权限/是否重启和完整流程摆清楚。
- **A 级安装流程**（代码已实现，见 `src/install.rs`）：白名单 https 域名 → 下载到 `data\downloads\<id>\` → SHA-256（规则库有则必比）→ Authenticode 签名校验 → UAC 提权执行，执行前尝试创建系统还原点并写 `data\last_restore.txt` → 安装后**全量重扫复验**，退出码为 0 但复验仍缺失仍判失败 → 写历史与日志。
- **多选批量安装队列**：分类页里只有「A 级 + 缺失/可更新 + 有可用自动安装方案」的条目左侧会出现勾选框（已安装/B 级/C 级/驱动只读条目不可勾选）；勾选后底部出现批量操作条（已选数量 / 清空选择 / 安装所选），点击后弹出批量预检清单（逐个列出状态·方式·约大小·来源，以及合计大小、管理员权限项数、是否需要重启、风险等级），确认后按顺序逐个执行（单个失败不影响后续），每项装完立刻全量重扫复验并写入最近操作记录，安装进度带「（i/n）组件名：」前缀，可随时点「取消剩余」跳过尚未开始的项（首页进度行与分类页底部批量条都能点）；成功的条目自动取消勾选，失败的保留勾选便于重试。
- **安装队列阶段面板**：安装/批量安装期间首页汇总条下方显示队列列表，逐项标出「排队中 / 下载中 / 校验中 / 安装中 / 复验中 / 成功 / 失败 / 需重启 / 已跳过」及当前说明（如下载进度、签名校验、等待开始）；结束后保留结果，可点「清空记录」收起，下次开始安装时自动重置。
- **偏好设置（设置与信息页）**：下载目录（留空 = 默认 `data\downloads`，缓存与离线包都使用它）、缓存上限（MB，默认 2048，0 = 不限制；安装结束或保存设置时超出上限按最旧优先清理下载缓存，跳过 `.part` 临时文件）、代理（留空 = 跟随系统当前用户代理，也可自定义 `http://host:port`）；全部只保存在本机 `data\settings.json`，不改动任何系统设置，可「恢复默认」。自动检查更新与匿名统计保持固定关闭。
- **软件诊断（v1.1，首页「软件诊断」或直接进入）**：选择任意 exe / dll 做纯只读依赖分析——读取 PE 头判断架构/位数（x86/x64/ARM64）与是否 .NET 托管程序，解析普通导入表与延迟导入表，在 exe 同目录、System32 / SysWOW64 逐个查找依赖 DLL；列出每个 DLL 的查找结果（已找到 / 系统 API / 未找到 / 位数不符），把「未找到 / 位数不符」排在最前并尽量映射到七大类组件（如 MSVCR110.dll → Visual C++ 2012 运行库），给出建议并可一键「查看组件」打开对应条目详情（沿用已扫描组件状态）；不运行该程序、不改动文件、不联网；支持「重新选择 exe」与「清空」；除了点击「选择 exe 分析」弹系统文件对话框，也可以把 exe / dll 从资源管理器直接拖进主窗口任意位置开始分析（非 exe/dll 会提示只支持这两种文件）。
- **规则库独立更新与签名校验（设置页「规则库独立更新」）**：规则库可脱离程序单独升级——用 `tools\sign-rules.ps1` 把新 `components.json` 签成更新包（JSON 信封：`payload_b64` + `signature_b64`，RSASSA-PKCS1-v1_5 + SHA-256，RSA-2048）；程序内置公钥验签（指纹显示在界面上），验签通过后还会核对 schema、官方域名白名单（只允许官方后缀）、驱动/硬件与办公数据库只读红线（这些条目永不能被更新改成可自动安装）、新组件只能以 guide 只读说明加入、exe/msi 必须有发布者与 https 官方地址；全部通过后先在设置页展示「旧版本 → 新版本、变更/新增/移除条目、白名单变化」，用户点「确认应用更新」才写入：自动把旧规则备份到 `data\rules-backups\components-<旧版本>-<时间>.json`，原子替换 `rules\components.json`，并记录 `data\rules-last-update.json`（重启程序后生效）；「恢复内置规则」可随时回到程序自带规则并先备份当前规则；被篡改或未签名的包一律拒绝并写日志。私钥不入库（本机保存在 `data\rules_private.pem`，请自行妥善保存）。
- **自定义检测项**：大类 7 页面右上角或设置页点「自定义检测项」，可手动添加要检测的 **exe 文件 / 目录 / Windows 服务名**（名称 + 类型 + 目标），仅保存在本机 `data\custom_items.json`；添加后立刻检测并并入大类 7 列表（C 级只读：exe 显示文件是否存在及版本、目录显示是否存在、服务显示是否注册及启动类型），支持在弹窗里查看列表和删除，不提供自动安装，不启停服务、不改启动类型；最多 50 条，重复类型+目标会被拒绝。
- **最近操作记录 / 离线缓存 / 设置与信息** 三页；**导出报告**（同时生成同名 `.json` / `.html` / `.csv` 到 `data\reports\`）。
- **离线包**：离线缓存页可「导出离线包」（把已缓存的官方安装包复制到选定文件夹，并生成 `manifest.json` 哈希清单）和「导入离线包」（逐项校验条目、官方地址、文件名、大小、SHA-256 与数字签名，通过才写入缓存；被篡改或缺文件的一律拒绝并写日志）。
- **日志滚动**：`logs\app-YYYYMMDD.log` 启动时自动清理 30 天前的旧日志。
- **绿色便携**：所有数据都在程序目录 `data\`、`logs\` 下。

尚未做 / 待补：

- 真实安装实测：2026-12-29 在本机通过界面确认走通 7-Zip（winget 官方源）真实安装：退出码 0 → 自动全量重扫复验为「已安装」版本 26.6.0 → 写入最近操作记录，界面状态栏汇总「共 1 项，成功 1，失败 0」。exe / msi / dism 三类安装路径尚未逐一实机走通；真实安装会弹 UAC 并改动系统，需用户明确同意后再测。
- 规则库里的下载地址/版本号（如 Python 3.13.0、winget 包 id）需按官方最新情况回归。
- 托盘、安装包（MSI/NSIS）、设置页的自动检查更新/匿名统计开关（当前固定关闭）、规则库在线检查更新（目前为导入本地签名更新包）等未做。

## 目录结构

```
运行环境集成助手\
├─ Cargo.toml / Cargo.lock / build.rs
├─ src\             Rust 源码（main / model / util / rules / scan / install / offline / report / custom / settings）
├─ ui\main.slint    Slint 界面（单文件，黑白极简）
├─ rules\components.json   组件与处置规则库（schema 1，rules_version 1.0.0）
├─ assets\icon.ico  程序图标（黑白极简、透明底：拼合模块 + 对勾）
├─ tools\           make-icon.ps1（生成图标）/ embed-icon.ps1（把图标写进 exe 资源）
├─ docs\开发说明.md  技术栈、图标与界面风格约定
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

# 把 assets\icon.ico 写进 exe 资源（先确保该 exe 没在运行）
pwsh tools\embed-icon.ps1 -Exe target\release\runtime-env-assistant.exe
# 重新生成图标（改图形后）
pwsh tools\make-icon.ps1
```

## 数据落盘（全部在程序目录下）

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

- 版本 `rules_version: 1.0.0`，56 个组件，字段：`id / name / cat / level / arch / detect / source / url / winget / args / sha256 / size_mb / reboot / uninstall / homepage / note` 等，见 `rules\components.json`。
- 下载域名必须在 `allowed_domains` 白名单内（微软、Python、Node.js、Git、7-Zip、FFmpeg、ImageMagick 等官方站点）。
- `sha256` 目前全部留空：规则库未提供哈希时，以 Authenticode 签名校验为准并如实记日志；补全哈希后会自动强校验。

## 界面验收与调试

`data\shot.ps1` 是本机验收用的整窗截图脚本（不在版本库内），程序支持三个调试用环境变量（不影响正常使用）：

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
- `REA_DEMO_RULE_PKG=<更新包路径>` 启动时直接验签并展示规则更新预览（仅界面验收用，不落盘）；`REA_DEMO_SCROLL_Y=<像素>` 联动设置页滚动位置（配合截图验收）。

## 安全边界

- 默认只读扫描，不联网遥测、不自动更新规则库。
- 任何安装都必须先在界面确认（展示来源、校验、风险、是否管理员、是否重启）。
- 只从官方白名单域名下载；校验签名与已知 SHA-256；安装后重新检测复验，不凭退出码断言成功。
- 驱动/硬件类（大类 6）永久只读，绝不自动安装驱动。