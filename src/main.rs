#![windows_subsystem = "windows"]
#![allow(clippy::needless_return)]

slint::include_modules!();

mod app_update;
mod custom;
mod diag;
mod drop_target;
mod i18n;
mod install;
mod live_check;
mod model;
mod offline;
mod report;
mod rules;
mod rule_update;
mod scan;
mod settings;
mod single_instance;
mod source_check;
mod util;
mod view_model;

use chrono::Local;
use model::*;
use rules::Rules;
use view_model::*;
use settings::Settings;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 日志滚动：只保留最近 30 天的 app-YYYYMMDD.log
fn prune_logs(root: &Path) {
    let dir = root.join("logs");
    let cutoff = Local::now().date_naive() - chrono::Duration::days(30);
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(rest) = name.strip_prefix("app-").and_then(|s| s.strip_suffix(".log")) {
                if let Ok(d) = chrono::NaiveDate::parse_from_str(rest, "%Y%m%d") {
                    if d < cutoff {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
        }
    }
}

pub fn log_line(root: &Path, msg: &str) {
    use std::io::Write;
    let dir = root.join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let f = dir.join(format!("app-{}.log", Local::now().format("%Y%m%d")));
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
        let _ = writeln!(file, "[{}] {}", Local::now().format("%Y-%m-%d %H:%M:%S"), msg);
    }
}

/// exe 位于 Program Files 下（如 MSI 安装版）时，数据与日志改存到 %LOCALAPPDATA%\RuntimeEnvAssistant，避免普通权限无法写入
fn under_program_files(dir: &Path) -> bool {
    let d = dir.to_string_lossy().replace('/', "\\").to_lowercase();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Ok(v) = std::env::var(var) {
            let p = v.trim().trim_end_matches('\\').replace('/', "\\").to_lowercase();
            if !p.is_empty() && (d == p || d.starts_with(&format!("{}\\", p))) {
                return true;
            }
        }
    }
    false
}

fn local_appdata_root() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    let dir = PathBuf::from(base).join("RuntimeEnvAssistant");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

/// 程序根目录：绿色便携优先 exe 所在目录；Program Files 安装版回退到 %LOCALAPPDATA%\RuntimeEnvAssistant
fn resolve_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if under_program_files(dir) {
                if let Some(r) = local_appdata_root() {
                    return r;
                }
            }
            if dir.join("rules").join("components.json").is_file() || dir.join("data").is_dir() {
                return dir.to_path_buf();
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("rules").join("components.json").is_file() {
            return cwd;
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[derive(Default)]
struct ScanState {
    items: Vec<Item>,
    filter: i32,
    current_cat: i32,
    /// 全局搜索关键词（仅搜索视图使用，打开分类或首页入口时清空）
    query: String,
    /// 已勾选的组件 id（只允许 A 级且缺失/可更新的可安装项）
    selected: std::collections::HashSet<String>,
    /// 确认弹窗是否处于「批量安装」模式
    confirm_batch: bool,
    /// 批量安装队列：用户请求取消剩余项
    cancel: bool,
    /// 当前安装队列的取消令牌：取消按钮、预下载线程与队列循环共享（实现立即停止预下载）
    cancel_token: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// 最近一次安装队列中失败的组件 id，用于一键重试失败项
    last_failed: Vec<String>,
    /// 进入搜索前所在页面 / 分类 / 筛选，清空搜索时恢复现场
    search_origin_page: i32,
    search_origin_cat: i32,
    search_origin_filter: i32,
}

impl ScanState {
    /// 开始或继续搜索：只在第一次进入搜索时记住来源页面与分类筛选，连续输入不覆盖
    fn apply_search(&mut self, q: &str, origin_page: i32) {
        if self.query.is_empty() {
            self.search_origin_page = origin_page;
            self.search_origin_cat = self.current_cat;
            self.search_origin_filter = self.filter;
        }
        self.query = q.to_string();
        self.current_cat = 0;
        self.filter = 0;
    }

    /// 清空搜索并取出要恢复的 (页面, 分类, 筛选)
    fn clear_search(&mut self) -> (i32, i32, i32) {
        let page = self.search_origin_page;
        self.query.clear();
        if page == 1 {
            self.current_cat = self.search_origin_cat;
            self.filter = self.search_origin_filter;
        }
        let out = (page, self.current_cat, self.filter);
        self.search_origin_page = 0;
        self.search_origin_cat = 0;
        self.search_origin_filter = 0;
        out
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ScanCache {
    time: String,
    items: Vec<Item>,
}

fn save_scan_cache(root: &Path, time: &str, items: &[Item]) {
    let data = ScanCache { time: time.to_string(), items: items.to_vec() };
    if let Ok(s) = serde_json::to_string(&data) {
        let _ = std::fs::create_dir_all(root.join("data"));
        let _ = std::fs::write(root.join("data").join("scan_cache.json"), s);
    }
}

fn load_scan_cache(root: &Path) -> Option<(String, Vec<Item>)> {
    let s = std::fs::read_to_string(root.join("data").join("scan_cache.json")).ok()?;
    let c: ScanCache = serde_json::from_str(&s).ok()?;
    Some((c.time, c.items))
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct HistoryEntry {
    time: String,
    title: String,
    result: String,
    ok: bool,
    detail: String,
}

fn read_history_raw(root: &Path) -> Vec<HistoryEntry> {
    std::fs::read_to_string(root.join("data").join("history.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<HistoryEntry>>(&s).ok())
        .unwrap_or_default()
}

fn append_history(root: &Path, e: HistoryEntry) {
    let mut v = read_history_raw(root);
    v.push(e);
    if v.len() > 200 {
        let cut = v.len() - 200;
        v.drain(0..cut);
    }
    let _ = std::fs::create_dir_all(root.join("data"));
    if let Ok(s) = serde_json::to_string_pretty(&v) {
        let _ = std::fs::write(root.join("data").join("history.json"), s);
    }
}

fn history_rows(root: &Path) -> Vec<HistRow> {
    let mut v = read_history_raw(root);
    v.reverse();
    v.into_iter()
        .map(|e| HistRow { time: e.time.into(), title: e.title.into(), result: e.result.into(), ok: e.ok, detail: e.detail.into() })
        .collect()
}

fn sha256_of(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else { return String::new() };
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => h.update(&buf[..n]),
            Err(_) => return String::new(),
        }
    }
    hex::encode(h.finalize())
}

fn cache_rows(root: &Path, base: &Path) -> Vec<CacheRow> {
    let _ = root;
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(base) {
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let id_dir = e.file_name().to_string_lossy().to_string();
            if let Ok(rd2) = std::fs::read_dir(e.path()) {
                for f in rd2.flatten() {
                    let name = f.file_name().to_string_lossy().to_string();
                    if name.ends_with(".part") || name.ends_with(".sha256") {
                        continue;
                    }
                    let p = f.path();
                    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
                    let hash = std::fs::read_to_string(p.with_extension(format!("{}.sha256", p.extension().map(|x| x.to_string_lossy().to_string()).unwrap_or_default())))
                        .ok()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| sha256_of(&p));
                    out.push(CacheRow {
                        name: format!("{}\\{}", id_dir, if name.is_empty() { "file".to_string() } else { name }).into(),
                        size: format!("{:.1} MB", size as f64 / 1048576.0).into(),
                        hash: hash.into(),
                        source: format!("{}\\{}\\{}", base.to_string_lossy(), id_dir, f.file_name().to_string_lossy()).into(),
                    });
                }
            }
        }
    }
    out
}

/// 把当前设置同步到设置页输入框与摘要文本
fn sync_settings_inputs(ui: &MainWindow, s: &Settings, root: &Path) {
    ui.set_settings_dir_input(s.download_dir.clone().into());
    ui.set_settings_limit_input((if s.cache_limit_mb == 0 { "0".to_string() } else { s.cache_limit_mb.to_string() }).into());
    ui.set_settings_proxy_input(s.proxy.clone().into());
    ui.set_pref_summary(i18n::tx(&(s.summary(root))).into());
}

/// 按当前设置刷新离线缓存列表、占用与下载偏好摘要
fn refresh_cache_ui(ui: &MainWindow, root: &Path, store: &Arc<Mutex<Settings>>) {
    let s = store.lock().unwrap().clone();
    let base = settings::downloads_dir(root, &s);
    ui.set_cache_rows(ModelRc::new(VecModel::from(cache_rows(root, &base))));
    let mb = util::dir_size_mb(&base);
    ui.set_cache_size_text(i18n::tx(&(format!("下载缓存占用 {:.1} MB", mb))).into());
    ui.set_pref_summary(i18n::tx(&(s.summary(root))).into());
}

/// 规则库状态摘要（设置页展示）
fn rule_info_text(r: &Rules) -> String {
    format!(
        "v{} · {} · {} 项 · 签名指纹 {}",
        r.rules_version,
        r.updated,
        r.components.len(),
        rule_update::signer_fingerprint()
    )
}

/// 把待处理的规则更新写入设置页：逐条列出可更新项（不落盘）
fn apply_rule_preview_ui(ui: &MainWindow, current: &Rules, u: &rule_update::VerifiedUpdate) {
    let p = &u.preview;
    let items = rule_update::diff_items(current, &u.new_rules);
    let mut rows: Vec<RuleUpdateRow> = items
        .iter()
        .map(|it| RuleUpdateRow {
            id: it.id.clone().into(),
            title: i18n::tx(&format!("{}（{}）", it.name, it.id)).into(),
            detail: i18n::tx(&it.detail).into(),
            action: i18n::tx(&it.action_label).into(),
        })
        .collect();
    if rows.is_empty() && p.old_version != p.new_version {
        rows.push(RuleUpdateRow {
            id: "".into(),
            title: i18n::tx(&(format!("规则库版本 v{} → v{}", p.old_version, p.new_version))).into(),
            detail: i18n::tx(&("版本与元信息更新")).into(),
            action: i18n::tx(&("更新")).into(),
        });
    }
    let row_count = rows.len();
    ui.set_rules_update_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_rules_has_updates(true);
    ui.set_rules_preview_title(i18n::tx(&(format!(
            "发现更新：规则库 v{} → v{}（{}，{} 条可更新）",
            p.old_version,
            p.new_version,
            p.updated,
            row_count
        ))).into());
    let mut lines: Vec<String> = Vec::new();
    lines.push(i18n::tx(&format!(
        "组件 {} → {} 项；变更 {} / 新增 {} / 移除 {}",
        p.components_before, p.components_after, p.changed.len(), p.added.len(), p.removed.len()
    )));
    if !p.domain_notes.is_empty() {
        let notes = p.domain_notes.iter().map(|s| i18n::tx(s)).collect::<Vec<_>>().join("; ");
        lines.push(i18n::tx(&(format!("官方域名白名单：{}", notes))));
    }
    lines.push(i18n::tx(&(format!("签名校验通过 · 公钥指纹 {}", p.signer_fp))));
    ui.set_rules_preview_text(lines.join(" · ").into());
}

/// 把软件诊断结果写入界面（关联当前扫描条目状态）
fn apply_diag_result(ui: &MainWindow, res: &diag::DiagResult, items: &[Item], rules: &Rules) {
    let rows: Vec<DiagRow> = res
        .imports
        .iter()
        .map(|imp| {
            let mut can_open = false;
            let advice = if imp.tone == 0 {
                String::new()
            } else if imp.can_open {
                if let Some(it) = items.iter().find(|i| i.id == imp.item_id) {
                    can_open = true;
                    format!("{} · 对应组件：{}（{}）", imp.suggestion, it.name, it.status.label())
                } else {
                    format!("{} · 对应组件：{}（请先重新扫描查看状态）", imp.suggestion, imp.item_id)
                }
            } else {
                imp.suggestion.clone()
            };
            DiagRow {
                dll: imp.dll.clone().into(),
                status: imp.status.clone().into(),
                tone: imp.tone,
                detail: imp.detail.clone().into(),
                advice: advice.into(),
                item_id: imp.item_id.clone().into(),
                can_open,
            }
        })
        .collect();
    ui.set_diag_file(res.file_name.clone().into());
    ui.set_diag_meta(i18n::tx(&(format!(
            "{} · {} · {} · {} · 依赖 {} 个（找到 {}，缺失 {}）",
            res.arch,
            res.bits,
            if res.managed { ".NET 托管程序" } else { "本机原生程序" },
            res.size_text,
            res.import_total,
            res.found_count,
            res.missing_count
        ))).into());
    ui.set_diag_path(res.path.clone().into());
    ui.set_diag_summary(i18n::tx(&(res.summary.clone())).into());
    ui.set_diag_advice(i18n::tx(&(res.top_advice.clone())).into());
    ui.set_diag_rows(ModelRc::new(VecModel::from(tx_diag_rows(rows))));
    // 「这个软件需要什么」：按导入表映射到的组件去重，并对照当前扫描状态
    let mut needs: Vec<DiagNeed> = Vec::new();
    let mut seen_ids: Vec<String> = Vec::new();
    for imp in &res.imports {
        if imp.item_id.is_empty() || seen_ids.contains(&imp.item_id) {
            continue;
        }
        seen_ids.push(imp.item_id.clone());
        if let Some(it) = items.iter().find(|i| i.id == imp.item_id) {
            let note = match it.status {
                Status::Installed => {
                    if it.version.is_empty() { "本机已安装".to_string() } else { format!("本机已安装（版本 {}）", it.version) }
                }
                Status::Missing => "本机缺失：该软件依赖它，建议补装".to_string(),
                Status::Outdated => {
                    if it.version.is_empty() { "本机版本较旧，可更新".to_string() } else { format!("本机版本 {}，可更新", it.version) }
                }
                Status::Unknown => "只读/说明类条目，无法自动判断，请看组件详情".to_string(),
            };
            let tk = tier_key_for(rules, &it.id);
            let tier_note = match tier_short(tk) {
                "常用" => "常用推荐",
                "特定" => "仅特定软件需要",
                _ => "按需",
            };
            let note = format!("{} · {}", note, tier_note);
            needs.push(DiagNeed {
                name: it.name.clone().into(),
                status: it.status.label().into(),
                tone: it.status.tone(),
                note: note.into(),
                item_id: it.id.clone().into(),
                can_open: true,
            });
        } else {
            needs.push(DiagNeed {
                name: imp.item_id.clone().into(),
                status: "未扫描".into(),
                tone: 2,
                note: "当前列表里没有该组件状态，重新扫描后查看".into(),
                item_id: imp.item_id.clone().into(),
                can_open: false,
            });
        }
    }
    if res.managed {
        needs.push(DiagNeed {
            name: "对应版本的 .NET Desktop Runtime".into(),
            status: "看程序要求".into(),
            tone: 2,
            note: "这是 .NET 托管程序（框架依赖型）：需装对应主版本的 .NET Desktop Runtime；自带运行时（self-contained）则看 exe 同目录".into(),
            item_id: "".into(),
            can_open: false,
        });
    }
    ui.set_diag_needs(ModelRc::new(VecModel::from(tx_diag_needs(needs))));
    ui.set_diag_has_result(true);
}

/// 发行商按完整单词匹配，避免搜索 “Intel” 误命中 “Artificial Intelligence”
fn has_word_ci(hay: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h = hay.to_lowercase();
    let n = needle.to_lowercase();
    let mut start = 0usize;
    while let Some(pos) = h[start..].find(&n) {
        let a = start + pos;
        let b = a + n.len();
        let left_ok = h[..a].chars().next_back().is_none_or(|c| !c.is_ascii_alphanumeric());
        let right_ok = h[b..].chars().next().is_none_or(|c| !c.is_ascii_alphanumeric());
        if left_ok && right_ok {
            return true;
        }
        start = a + h[a..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
    false
}

/// 已安装软件弹窗：按搜索词筛选并写入列表
fn fill_diag_apps(ui: &MainWindow, apps: &[util::InstalledApp], query: &str) {
    let q = query.trim().to_lowercase();
    let rows: Vec<AppRow> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            q.is_empty()
                || a.name.to_lowercase().contains(&q)
                || has_word_ci(&a.publisher, &q)
                || a.path.to_lowercase().contains(&q)
        })
        .take(200)
        .map(|(i, a)| {
            let mut meta_parts: Vec<String> = Vec::new();
            if !a.publisher.is_empty() {
                meta_parts.push(a.publisher.clone());
            }
            if !a.version.is_empty() {
                meta_parts.push(format!("v{}", a.version));
            }
            let meta = if meta_parts.is_empty() { "—".to_string() } else { meta_parts.join(" · ") };
            AppRow { idx: i as i32, name: a.name.clone().into(), meta: meta.into(), path: a.path.clone().into(), icon: util::cached_exe_icon(&a.path) }
        })
        .collect();
    let n = rows.len();
    let total = apps.len();
    ui.set_diag_app_rows(ModelRc::new(VecModel::from(rows)));
    let msg = if total == 0 {
        "没有从本机已安装软件里找到可分析的主程序 exe；可以改用「选择 exe 分析」直接选".to_string()
    } else if n == 0 {
        format!("没有匹配「{}」的软件（共读取到 {} 个可分析软件）", query.trim(), total)
    } else {
        format!("匹配 {} 个 / 共 {} 个可分析软件 · 点一项开始分析", n, total)
    };
    ui.set_diag_app_msg(i18n::tx(&(msg)).into());
}

/// 首页扫描时间文案；如果系统有等待重启的更新，在第二行同步提示
fn last_scan_label(now: &str) -> String {
    let suffix = if util::pending_reboot_note().is_some() { " · ⚠ 系统有待重启的更新" } else { "" };
    format!("上次扫描：{}{}", now, suffix)
}

/// 把可选退出码整理成界面/历史记录可读文本：避免历史里出现 `Some(-9)` 这类 Rust 调试输出
fn exit_code_label(code: Option<i32>) -> String {
    code.map(|c| c.to_string()).unwrap_or_else(|| "—".to_string())
}

/// 把安装过程中的进度文案归类为队列阶段标签
fn queue_stage_of(msg: &str) -> &'static str {
    if msg.contains("校验") {
        "校验中"
    } else if msg.contains("下载") {
        "下载中"
    } else if msg.contains("安装") {
        "安装中"
    } else {
        "处理中"
    }
}

fn push_queue_rows(ui_weak: &slint::Weak<MainWindow>, qrows: &Arc<Mutex<Vec<QueueRow>>>, headline: String) {
    let snapshot = qrows.lock().map(|q| q.clone()).unwrap_or_default();
    let _ = ui_weak.upgrade_in_event_loop(move |ui| {
        ui.set_queue_rows(ModelRc::new(VecModel::from(tx_queue_rows(snapshot))));
        ui.set_queue_headline(i18n::tx(&(headline)).into());
    });
}

/// 全量扫描：内置七大类 + 用户自定义检测项（大类 7，只读）
fn scan_with_custom(root: &Path) -> Vec<Item> {
    let rules = Rules::load(root);
    let settings = settings::load(root);
    let proxy = settings::effective_proxy(&settings);
    let live = live_check::run_with_root(&rules, proxy.as_deref(), Some(root));
    if !live.is_empty() {
        let ok_n = live.values().filter(|v| v.source == "live").count();
        let cached_n = live.values().filter(|v| v.source == "cached").count();
        let fb_ids: Vec<String> = live
            .iter()
            .filter(|(_, v)| v.source == "fallback")
            .map(|(id, v)| format!("{}({})", id, v.note))
            .collect();
        log_line(
            root,
            &format!(
                "[live] 官方实时检测成功 {} 项；本地缓存复用 {} 项；规则库兜底 {} 项：{}",
                ok_n,
                cached_n,
                fb_ids.len(),
                fb_ids.join(", ")
            ),
        );
    }
    let mut items = scan::scan_all(&rules, &live);
    items.extend(custom::items(root));
    for it in items.iter_mut() {
        it.pinned = settings.is_pinned(&it.id);
    }
    items
}

/// 是否处于“已忽略更新”状态：仅对检测到可更新的组件生效
fn effective_install_url<'a>(item: &Item, r: &'a rules::ComponentRule) -> std::borrow::Cow<'a, str> {
    if item.id == "python3" && matches!(item.latest_source.as_str(), "live" | "cached") && live_check::is_valid_python_version(&item.latest) {
        return std::borrow::Cow::Owned(live_check::python_url(&item.latest));
    }
    std::borrow::Cow::Borrowed(r.url.as_str())
}

fn custom_rows(root: &Path) -> Vec<CustomRow> {
    custom::load(root)
        .iter()
        .map(|e| {
            let it = custom::probe(e);
            CustomRow {
                id: e.id.clone().into(),
                title: e.name.clone().into(),
                detail: custom::describe(e).into(),
                status: it.status.label().into(),
                tone: it.status.tone(),
            }
        })
        .collect()
}

fn refresh_custom_ui(ui: &MainWindow, root: &Path) {
    let n = custom_rows(root).len();
    ui.set_custom_btn_label(i18n::tx(&(if n > 0 { format!("自定义检测项（{}）", n) } else { "自定义检测项".to_string() })).into());
    ui.set_custom_rows(ModelRc::new(VecModel::from(tx_custom_rows(custom_rows(root)))));
}

fn custom_placeholder(kind: i32) -> &'static str {
    match kind {
        1 => "例如：D:\\MyTools（完整目录路径）",
        2 => "例如：MySQL80（Windows 服务名，仅只读查看）",
        _ => "例如：D:\\Tools\\app.exe（或只填 app.exe 从 PATH 查找）",
    }
}

/// 自定义条目增删后：重新合并条目、刷新界面并写扫描缓存
fn apply_custom_change(ui: &MainWindow, state: &Arc<Mutex<ScanState>>, rules: &Rules, root: &Path) {
    let items = {
        let mut s = state.lock().unwrap();
        let mut items = s.items.clone();
        items.retain(|i| !i.id.starts_with("custom:"));
        items.extend(custom::items(root));
        s.items = items.clone();
        items
    };
    let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    save_scan_cache(root, &now, &items);
    ui.set_last_scan_text(i18n::tx(&(last_scan_label(&now))).into());
    refresh_after_items_changed(ui, state, rules);
    refresh_custom_ui(ui, root);
}

fn refresh_home_needs(ui: &MainWindow, items: &[Item], rules: &Rules) {
    if items.is_empty() {
        ui.set_has_scan(false);
        ui.set_home_need_title(i18n::tx(&("")).into());
        ui.set_home_need_common(i18n::tx(&("")).into());
        ui.set_home_need_other(i18n::tx(&("")).into());
        ui.set_home_need_all_btn(i18n::tx(&("查看全部缺失")).into());
        ui.set_home_need_common_btn(i18n::tx(&("只看常用缺失")).into());
        return;
    }
    let installed = items.iter().filter(|i| effective_status(i) == Status::Installed).count();
    let missing = items.iter().filter(|i| i.status == Status::Missing).count();
    let outdated = items.iter().filter(|i| effective_status(i) == Status::Outdated).count();
    let unknown = items.iter().filter(|i| i.status == Status::Unknown).count();
    let common_pending: Vec<&Item> = items
        .iter()
        .filter(|i| tier_key_for(rules, &i.id) == "common" && matches!(effective_status(i), Status::Missing | Status::Outdated))
        .collect();
    let optional_pending = items
        .iter()
        .filter(|i| tier_key_for(rules, &i.id) == "optional" && matches!(effective_status(i), Status::Missing | Status::Outdated))
        .count();
    let specific_pending = items
        .iter()
        .filter(|i| tier_key_for(rules, &i.id) == "specific" && matches!(effective_status(i), Status::Missing | Status::Outdated))
        .count();
    let common_total = items.iter().filter(|i| tier_key_for(rules, &i.id) == "common").count();
    let cm = common_pending.len();
    let common_line = if cm == 0 {
        i18n::tx(&(format!("常用推荐（{} 项）都已安装或正常，没有待补项", common_total)))
    } else {
        let names: Vec<String> = common_pending.iter().take(3).map(|i| i18n::tx(&i.name)).collect();
        let prefix = if cm > 6 {
            i18n::tr("常用推荐待补较多", "Many common recommendations pending")
        } else {
            i18n::tr("常用推荐待补", "Common recommendations pending")
        };
        let sep = i18n::tr("、", ", ");
        let more = if cm > 3 {
            if i18n::is_en() {
                format!(" and {} more", cm)
            } else {
                format!(" 等 {} 项", cm)
            }
        } else {
            String::new()
        };
        let colon = i18n::tr("：", ": ");
        format!("{}{}{}{}", prefix, colon, names.join(sep), more)
    };
    ui.set_has_scan(true);
    ui.set_home_need_title(i18n::tx(&(format!(
            "共 {} 项 · 缺失 {} · 可更新 {} · 已装 {} · 未知 {}",
            items.len(),
            missing,
            outdated,
            installed,
            unknown
        ))).into());
    ui.set_home_need_common(common_line.into());
    ui.set_home_need_other(i18n::tx(&(format!(
            "按需待补 {} 项 · 仅特定软件需要 {} 项 · 未知 {} 项（只读）。全部按官方清单按需下载，不是全网运行库合集",
            optional_pending, specific_pending, unknown
        ))).into());
    ui.set_home_need_all_btn(i18n::tx(&(if missing > 0 { format!("查看全部缺失（{}）", missing) } else { "查看全部组件".to_string() })).into());
    ui.set_home_need_common_btn(i18n::tx(&(if cm > 0 { format!("只看常用缺失（{}）", cm) } else { "查看常用推荐".to_string() })).into());
}

/// 清理失效勾选并刷新底部批量操作条的文案
fn sync_sel_ui(ui: &MainWindow, state: &Arc<Mutex<ScanState>>, rules: &Rules) {
    let (n, preview) = {
        let mut s = state.lock().unwrap();
        let items = s.items.clone();
        s.selected.retain(|id| items.iter().any(|i| &i.id == id && is_selectable(i, rules)));
        let names: Vec<String> = items.iter().filter(|i| s.selected.contains(&i.id)).map(|i| i.name.clone()).collect();
        let preview = if names.len() > 2 {
            format!("{} 等 {} 项", names[..2].join("、"), names.len())
        } else {
            names.join("、")
        };
        (s.selected.len(), preview)
    };
    ui.set_sel_count(n as i32);
    ui.set_sel_text(i18n::tx(&(if n == 0 {
            String::new()
        } else {
            format!("已选 {} 项可安装组件：{}（仅 A 级且缺失/可更新条目可勾选）", n, preview)
        })).into());
    ui.set_sel_btn_label(i18n::tx(&(if n == 0 { "安装所选".to_string() } else { format!("安装所选（{}）", n) })).into());
}

fn refresh_rows(ui: &MainWindow, state: &Arc<Mutex<ScanState>>, rules: &Rules) {
    let (rows, count, selectable, all_selected, query, pending, pending_other) = {
        let s = state.lock().unwrap();
        let q = s.query.trim().to_lowercase();
        let rows = build_rows(&s.items, rules, s.current_cat, s.filter, &s.selected, &s.query);
        let count = rows.len();
        let selectable = rows.iter().filter(|r| r.checkable).count();
        let all_selected = selectable > 0 && rows.iter().filter(|r| r.checkable).all(|r| r.checked);
        let visible_items: Vec<&Item> = s.items.iter().filter(|i| item_in_view(i, s.current_cat, s.filter, rules, &q)).collect();
        let pending = visible_items.iter().filter(|i| matches!(effective_status(i), Status::Missing | Status::Outdated)).count();
        let pending_selectable = visible_items.iter().filter(|i| is_selectable(i, rules)).count();
        (rows, count, selectable, all_selected, s.query.trim().to_string(), pending, pending.saturating_sub(pending_selectable))
    };
    let searching = !query.is_empty();
    ui.set_search_active(searching);
    if searching {
        ui.set_cat_title(i18n::tx(&(format!("搜索“{}”", query))).into());
        ui.set_cat_desc(i18n::tx(&("跨七大类搜索：匹配组件名称、分类、说明、检测依据与适用对象；点条目看详情，可安装项支持一键全选")).into());
    }
    ui.set_list_legend_1(i18n::tx(&("A 级：可一键安装（官方来源、签名/哈希校验、装后复验）｜B 级：只给官方入口，需自行下载安装｜C 级：只读说明")).into());
    let legend2 = if count == 0 && searching {
        format!("搜索“{}”暂无匹配条目；A 级可一键安装，B 级只给官方入口，C 级只读说明。", query)
    } else if pending == 0 {
        format!("当前视图共 {} 项，没有缺失或可更新项；标签「常用」建议优先补齐，「按需」看具体场景，「特定」等对应软件报错再补。", count)
    } else if selectable == 0 {
        format!(
            "当前视图待处理 {} 项，其中可一键安装 0 项；其余 {} 项为 B/C 级或仅提供官方入口，需手动处理。",
            pending, pending_other
        )
    } else {
        format!(
            "当前视图待处理 {} 项，其中 A 级可一键装 {} 项，其余 {} 项为 B/C 级或仅提供官方入口；标签「常用」优先补，「按需」看场景，「特定」等报错再补。",
            pending, selectable, pending_other
        )
    };
    ui.set_list_legend_2(i18n::tx(&(legend2)).into());
    ui.set_select_all_visible(selectable > 0);
    ui.set_select_all_label(i18n::tx(&(if all_selected { format!("取消全选（{}）", selectable) } else { format!("全选可装（{}）", selectable) })).into());
    ui.set_rows(ModelRc::new(VecModel::from(tx_item_rows(rows))));
    ui.set_cat_count_text(i18n::tx(&(format!("当前显示 {} 项", count))).into());
    sync_sel_ui(ui, state, rules);
    let items_now = state.lock().unwrap().items.clone();
    refresh_home_needs(ui, &items_now, rules);
}

/// 刷新首页/分类卡片上的统计数字和顶部汇总
fn refresh_catalog_header(ui: &MainWindow, items: &[Item]) {
    ui.set_cats(ModelRc::new(VecModel::from(tx_cats(build_cat_cards(items)))));
    ui.set_summary_line(i18n::tx(&(summary_line(items))).into());
}

/// 条目状态变化后的统一刷新：分类卡片、汇总、当前列表与首页概览，详情打开时一并同步
fn refresh_after_items_changed(ui: &MainWindow, state: &Arc<Mutex<ScanState>>, rules: &Rules) {
    let items = state.lock().unwrap().items.clone();
    refresh_catalog_header(ui, &items);
    refresh_rows(ui, state, rules);
    if ui.get_detail_open() {
        fill_detail(ui, ui.get_detail_idx().max(0) as usize, &items, rules);
    }
}

fn enter_search_view(ui: &MainWindow, state: &Arc<Mutex<ScanState>>, rules: &Rules, q: &str) {
    if q.is_empty() {
        return;
    }
    {
        let mut s = state.lock().unwrap();
        s.apply_search(q, ui.get_page());
    }
    ui.set_current_cat(0);
    ui.set_filter(0);
    ui.set_page(1);
    refresh_rows(ui, state, rules);
    let n = state
        .lock()
        .unwrap()
        .items
        .iter()
        .filter(|i| item_in_view(i, 0, 0, rules, &q.to_lowercase()))
        .count();
    ui.set_status_text(i18n::tx(&(format!("搜索“{}”：匹配 {} 项（跨七大类，仅查询本机规则库）", q, n))).into());
}

/// 清空搜索并返回进入搜索前的页面：从首页搜索就回首页，从分类页搜索就回原分类
fn clear_search_and_restore(ui: &MainWindow, state: &Arc<Mutex<ScanState>>, rules: &Rules) {
    let (origin_page, cat, filter, visible) = {
        let mut s = state.lock().unwrap();
        let (page, cat, filter) = s.clear_search();
        let visible = s.items.iter().filter(|i| item_in_view(i, cat, filter, rules, "")).count();
        (page, cat, filter, visible)
    };
    ui.set_search_query("".into());
    ui.set_search_active(false);
    if origin_page == 1 {
        ui.set_current_cat(cat);
        ui.set_filter(filter);
        ui.set_page(1);
        if cat == 0 {
            let (title, desc) = match filter {
                5 => ("常用推荐 · 待补项（跨七大类）", "只列出常用推荐档位里缺失或可更新的项；这类组件大多数电脑都需要，建议优先补齐"),
                6 => ("常用推荐 · 全部（跨七大类）", "常用推荐档位目前都已安装或正常；这里仍可查看这 7 项的版本与检测依据"),
                _ => ("全部组件（跨七大类）", "全局扫描汇总：把七个分类里的条目放在一起看，按状态筛选；常用推荐、按需、仅特定软件需要三档见每行标签"),
            };
            ui.set_cat_title(i18n::tx(&(title)).into());
            ui.set_cat_desc(i18n::tx(&(desc)).into());
        } else {
            let c = cat_def(cat);
            ui.set_cat_title(i18n::tx(&(c.name)).into());
            ui.set_cat_desc(i18n::tx(&(c.desc)).into());
        }
        refresh_rows(ui, state, rules);
        ui.set_status_text(i18n::tx(&(format!("已清除搜索：显示 {} 项", visible))).into());
    } else {
        ui.set_page(origin_page);
        ui.set_status_text(i18n::tx(&("已清除搜索")).into());
    }
}

fn detail_url(item: &Item, rules: &Rules) -> String {
    if let Some(r) = rules.get(&item.id) {
        if !r.url.is_empty() {
            return r.url.clone();
        }
        if !r.page.is_empty() {
            return r.page.clone();
        }
    }
    String::new()
}

/// 已安装的 A 级运行库中支持原地修复/重装的组件（只读扫描仍保持只读，用户主动点击详情按钮才触发）
fn can_reinstall(item: &Item, rules: &Rules) -> bool {
    item.level == Level::A
        && item.status == Status::Installed
        && rules.can_auto_install(&item.id)
        && matches!(item.id.as_str(), "vc2015_x64" | "vc2015_x86" | "webview2")
}

fn fill_detail(ui: &MainWindow, idx: usize, items: &[Item], rules: &Rules) {
    let Some(item) = items.get(idx) else { return };
    let cat = cat_def(item.category);
    let r = rules.get(&item.id);
    let ignored = ignored_update(item);
    let st = effective_status(item);
    let mut rows: Vec<FieldRow> = Vec::new();
    let mut push = |k: &str, v: String| {
        rows.push(FieldRow { label: k.to_string().into(), value: if v.is_empty() { "—".to_string() } else { v }.into() });
    };
    push("架构", item.arch.clone());
    push("版本", item.version.clone());
    if !item.latest.is_empty() {
        push("最新版", item.latest.clone());
        let src = match item.latest_source.as_str() {
            "live" => "官方实时",
            "cached" => "本地缓存",
            _ => "规则库兜底",
        };
        push("最新版来源", src.to_string());
    }
    let level_text = format!("{} · {}", i18n::tx(item.level.label()), i18n::tx(item.level.risk()));
    push("处置级别", level_text);
    let how = match item.level {
        Level::A => "本工具可在确认后直接下载安装（官方来源，签名/哈希校验，装后复验）",
        Level::B => "本工具只提供官方页面入口，需自行下载安装，不提供一键安装",
        Level::C => "只读说明，不提供安装",
    };
    push("操作方式", how.to_string());
    push("常见程度", tier_full(tier_key_for(rules, &item.id)).to_string());
    push("检测依据", item.basis.clone());
    push("安装位置", item.path.clone());
    if item.pinned {
        push(
            "更新策略",
            if ignored {
                "已忽略更新：固定当前版本，不再提示可更新（详情页可恢复）".to_string()
            } else {
                "已标记忽略更新（当前未检测到可更新版本）".to_string()
            },
        );
    }
    push(
        "建议操作",
        if ignored {
            "已忽略此组件的版本更新（详情页可恢复更新检查）".to_string()
        } else {
            item.action.clone()
        },
    );
    if let Some(r) = r {
        push("说明", r.desc.clone());
        push("谁需要它", r.who.clone());
        let url_display = effective_install_url(item, r);
        let src = if r.url.is_empty() { i18n::tx(&r.source_note) } else { format!("{}\n{}", i18n::tx(&r.source_note), url_display) };
        push("安装来源", src);
        push("预计大小", if r.size_mb > 0.0 { format!("约 {:.0} MB", r.size_mb) } else { "—".into() });
        push("是否需要重启", if r.reboot { "通常需要重启后生效（本工具不会自动重启）".into() } else { "一般不需要重启".into() });
        push("卸载方式", r.uninstall.clone());
        if !r.page.is_empty() {
            push("官方页面", r.page.clone());
        }
    }
    push("条目 ID", item.id.clone());
    if item.id.starts_with("custom:") {
        push("说明", "用户自定义的只读检测项，配置仅保存在本机 data\\custom_items.json；不提供自动安装，不启停服务，不修改任何内容。".into());
    }

    ui.set_detail_idx(idx as i32);
    ui.set_d_title(i18n::tx(&(item.name.clone())).into());
    ui.set_d_category(i18n::tx(&(format!("{} {} · {}", cat.code, i18n::tx(cat.name), i18n::tx(cat.desc)))).into());
    ui.set_d_status(i18n::tx(&(if ignored { "已忽略更新".to_string() } else { st.label().to_string() })).into());
    ui.set_d_tone(if ignored { 2 } else { st.tone() });
    let action_text = if ignored {
        "已忽略此组件的版本更新（详情页可恢复更新检查）".to_string()
    } else {
        item.action.clone()
    };
    ui.set_d_action(i18n::tx(&(action_text)).into());
    ui.set_detail_rows(ModelRc::new(VecModel::from(tx_field_rows(rows))));
    let repairable = can_reinstall(item, rules);
    let can_install = item.level == Level::A
        && (matches!(st, Status::Missing | Status::Outdated) || repairable)
        && rules.can_auto_install(&item.id);
    ui.set_d_can_install(can_install);
    ui.set_d_install_label(i18n::tx(&(if st == Status::Outdated { "更新到最新版" } else if repairable { "修复 / 重装" } else { "安装" })).into());
    ui.set_d_has_url(!detail_url(item, rules).is_empty());
    ui.set_d_can_pin(item.status == Status::Outdated || item.pinned);
    ui.set_d_pinned(item.pinned);
    ui.set_d_pin_label(i18n::tx(&(if item.pinned { "恢复更新检查" } else { "忽略此更新" })).into());
    ui.set_detail_open(true);
}

fn copy_text_for_item(item: &Item) -> String {
    let cat = cat_def(item.category);
    let status_text = if ignored_update(item) { "已忽略更新".to_string() } else { effective_status(item).label().to_string() };
    let action_text = if ignored_update(item) { "已忽略此组件的版本更新（详情页可恢复更新检查）".to_string() } else { item.action.clone() };
    let text = format!(
        "【RunReady · 检测信息】\n条目：{}（{}）\n分类：{} {}\n状态：{}\n架构：{}\n版本：{}\n级别：{}\n检测依据：{}\n路径：{}\n建议：{}",
        item.name, item.id, cat.code, cat.name, status_text, item.arch,
        if item.version.is_empty() { "—" } else { &item.version }, item.level.label(), item.basis,
        if item.path.is_empty() { "—" } else { &item.path }, action_text
    );
    i18n::tx(&text)
}

fn open_confirm(ui: &MainWindow, idx: usize, items: &[Item], rules: &Rules, state: &Arc<Mutex<ScanState>>) {
    let Some(item) = items.get(idx) else { return };
    let Some(r) = rules.get(&item.id) else { return };
    let reinstall = item.status == Status::Installed;
    if item.level != Level::A || !rules.can_auto_install(&item.id) || (reinstall && !can_reinstall(item, rules)) {
        ui.set_status_text(i18n::tx(&("该条目不是 A 级可自动安装项，只提供官方页面引导")).into());
        return;
    }
    let kind_text = match r.kind.as_str() {
        "exe" => "官方安装包（静默参数安装）",
        "msi" => "官方 MSI 安装包",
        "dism" => "Windows 可选功能（DISM）",
        "winget" => "官方 winget 源",
        _ => "引导",
    };
    let src = if r.url.is_empty() { i18n::tx(&r.source_note) } else { format!("{} · {}", i18n::tx(&r.source_note), r.url) };
    let size = if r.size_mb > 0.0 { format!("约 {:.0} MB", r.size_mb) } else { "未知".into() };
    let admin = if r.needs_admin || r.kind == "dism" { "需要（仅安装时弹出一次 UAC）" } else { "不需要（当前用户级）" };
    let reboot = if r.reboot { "通常需要重启后生效，不会自动重启" } else { "一般不需要" };
    let status_action = if reinstall {
        "重新运行官方安装包进行修复 / 覆盖重装"
    } else if item.status == Status::Outdated {
        "覆盖升级到最新版"
    } else {
        "安装官方版本"
    };
    let mut rows = vec![
        FieldRow { label: "组件".into(), value: format!("{}（{}）", i18n::tx(&item.name), item.id).into() },
        FieldRow { label: "当前状态".into(), value: format!("{}，将{}", item.status.label(), status_action).into() },
        FieldRow { label: "安装方式".into(), value: kind_text.into() },
        FieldRow { label: "来源".into(), value: src.into() },
        FieldRow { label: "预计大小".into(), value: size.into() },
        FieldRow { label: "风险等级".into(), value: format!("{}（签名 + 哈希校验，安装后复验）", item.level.risk()).into() },
        FieldRow { label: "管理员权限".into(), value: admin.into() },
        FieldRow { label: "是否需要重启".into(), value: reboot.into() },
    ];
    if reinstall {
        rows.push(FieldRow {
            label: "修复说明".into(),
            value: if item.id.starts_with("vc2015") {
                "调用微软官方安装包的 /repair 参数原地修复，不会先卸载现有运行库；修复后仍会复验。".into()
            } else {
                "重新运行微软官方安装包覆盖修复，不会先卸载现有运行库；修复后仍会复验。".into()
            },
        });
    }
    state.lock().unwrap().confirm_batch = false;
    ui.set_confirm_batch(false);
    ui.set_confirm_idx(idx as i32);
    ui.set_confirm_title(i18n::tx(&(if reinstall { format!("确认修复 / 重装：{}", item.name) } else { format!("确认安装：{}", item.name) })).into());
    ui.set_confirm_btn_label(i18n::tx(&(if reinstall { "确认修复 / 重装" } else { "确认下载并安装" })).into());
    ui.set_confirm_rows(ModelRc::new(VecModel::from(tx_field_rows(rows))));
    let mut note = i18n::tx(&("流程：只从官方白名单域名下载 → 校验 SHA-256（规则库提供时）与 Authenticode 数字签名 → 尝试创建系统还原点（整批一次、尽力而为；系统保护未开启或 24 小时内创建过可能失败，不代表可回滚）→ 运行官方安装器 → 安装后重新检测复验。取消不会产生任何下载或系统改动；不会捆绑附加软件，不会自动重启。"));
    note = format!("{}\n{}", note, i18n::tx(install::restore_preflight_note()));
    if r.needs_admin || r.kind == "dism" || r.kind == "winget" {
        note = format!("{}\n{}", note, uac_note());
    }
    if let Some(reboot_note) = util::pending_reboot_note() {
        note = format!("{}\n\n⚠ {}", note, i18n::tx(&reboot_note));
    }
    ui.set_confirm_note(note.into());
    ui.set_confirm_open(true);
    ui.set_detail_open(false);
}

/// 确认弹窗里对 UAC 提权表现的统一说明（非管理员运行时避免用户误以为弹出了可疑程序）
fn uac_note() -> &'static str {
    i18n::tr(
        "非管理员运行时，每项需管理员权限的安装会各弹一次 UAC 授权框；系统可能把授权框显示为 Windows PowerShell（这是微软签名的提权进程），属正常现象；后台 PowerShell 窗口已隐藏，不会闪现或抢焦点。",
        "When not running as administrator, Windows shows one UAC prompt for each admin-required installation; the prompt may be labeled Windows PowerShell (the Microsoft-signed elevation host). Background PowerShell windows stay hidden and do not steal focus.",
    )
}

/// 批量安装预检弹窗：列出所有已勾选的组件、来源、大小、权限与重启情况
fn open_batch_confirm(ui: &MainWindow, state: &Arc<Mutex<ScanState>>, rules: &Rules) {
    let items: Vec<Item> = {
        let s = state.lock().unwrap();
        s.items.iter().filter(|i| s.selected.contains(&i.id) && is_selectable(i, rules)).cloned().collect()
    };
    if items.is_empty() {
        ui.set_status_text(i18n::tx(&("还没有勾选可安装的组件：请在列表左侧勾选 A 级缺失/可更新条目")).into());
        return;
    }
    let mut rows: Vec<FieldRow> = Vec::new();
    let mut total_mb = 0.0f64;
    let mut admin_cnt = 0usize;
    let mut reboot_names: Vec<String> = Vec::new();
    for it in &items {
        let Some(r) = rules.get(&it.id) else { continue };
        let kind = i18n::tx(match r.kind.as_str() {
            "exe" => "静默安装",
            "msi" => "MSI 静默",
            "dism" => "DISM",
            "winget" => "winget",
            _ => "引导",
        });
        let src = if !r.url.is_empty() {
            util::url_host(&r.url).unwrap_or_default()
        } else if !r.winget_id.is_empty() {
            r.winget_id.clone()
        } else {
            i18n::tx(&r.source_note)
        };
        let status = i18n::tx(if it.status == Status::Outdated { "可更新" } else { "缺失" });
        let size = if r.size_mb > 0.0 { i18n::tx(&format!("约 {:.0} MB", r.size_mb)) } else { i18n::tx("大小未知") };
        rows.push(FieldRow {
            label: it.name.clone().into(),
            value: format!("{} · {} · {} · {}", status, kind, size, src).into(),
        });
        total_mb += r.size_mb;
        if r.needs_admin || r.kind == "dism" || r.kind == "winget" {
            admin_cnt += 1;
        }
        if r.reboot {
            reboot_names.push(it.name.clone());
        }
    }
    rows.push(FieldRow { label: "合计大小".into(), value: format!("约 {:.0} MB（以官方服务器实际大小为准）", total_mb).into() });
    rows.push(FieldRow {
        label: "管理员权限".into(),
        value: if admin_cnt == 0 { "都不需要（当前用户级）".to_string() } else { format!("其中 {} 项会在安装时各自弹出一次 UAC，只提权安装动作", admin_cnt) }.into(),
    });
    rows.push(FieldRow {
        label: "是否需要重启".into(),
        value: if reboot_names.is_empty() { "一般都不需要".to_string() } else { format!("{} 通常需要重启后生效（不会自动重启）", reboot_names.join("、")) }.into(),
    });
    rows.push(FieldRow { label: "风险等级".into(), value: "均为 A 级低风险：官方来源 + 签名/哈希校验 + 装后复验".into() });

    state.lock().unwrap().confirm_batch = true;
    ui.set_confirm_batch(true);
    ui.set_confirm_idx(-1);
    ui.set_confirm_title(i18n::tx(&(format!("确认批量安装：{} 个组件", items.len()))).into());
    ui.set_confirm_btn_label(i18n::tx(&(format!("确认并依次安装（{}）", items.len()))).into());
    ui.set_confirm_rows(ModelRc::new(VecModel::from(tx_field_rows(rows))));
    let mut note = i18n::tx(&("流程：确认后按列表顺序逐个处理——每个都从官方白名单域名（或官方 winget 源）下载 → 校验 SHA-256 与数字签名 → 尝试创建系统还原点（整批一次、尽力而为；系统保护未开启或 24 小时内创建过可能失败，winget 不创建，不代表可回滚）→ 运行官方安装器 → 装完立刻复验；同一时间只跑一个安装器，可点「取消剩余」跳过尚未开始的项。取消本弹窗不会产生任何下载或系统改动；不会捆绑附加软件，不会自动重启。"));
    note = format!("{}\n{}", note, i18n::tx(install::restore_preflight_note()));
    if admin_cnt > 0 {
        note = format!("{}\n{}", note, uac_note());
    }
    if let Some(reboot_note) = util::pending_reboot_note() {
        note = format!("{}\n\n⚠ {}", note, i18n::tx(&reboot_note));
    }
    ui.set_confirm_note(note.into());
    ui.set_confirm_open(true);
    ui.set_detail_open(false);
}

/// 进程内安装队列互斥：防止并发触发两条安装队列（即使界面 busy 状态未来调整也不会重叠执行）
static INSTALL_QUEUE_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
struct InstallQueueGuard;
impl Drop for InstallQueueGuard {
    fn drop(&mut self) {
        INSTALL_QUEUE_BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// 安装队列执行器：单条安装和批量安装共用（同一时间只允许一个安装器运行）
fn start_install_queue(
    ui_weak: slint::Weak<MainWindow>,
    state: Arc<Mutex<ScanState>>,
    rules: Rules,
    root: PathBuf,
    ids: Vec<String>,
    batch: bool,
    force_reinstall: bool,
    settings_snapshot: Settings,
) {
    let Some(ui) = ui_weak.upgrade() else { return };
    if ui.get_busy() {
        ui.set_status_text(i18n::tx(&("已有安装任务在执行，请等待完成")).into());
        return;
    }
    if ids.is_empty() {
        ui.set_status_text(i18n::tx(&("没有可安装的组件")).into());
        return;
    }
    if INSTALL_QUEUE_BUSY
        .compare_exchange(false, true, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst)
        .is_err()
    {
        ui.set_status_text(i18n::tx(&("已有安装任务在执行，请等待完成")).into());
        return;
    }
    let queue_guard = InstallQueueGuard;
    // 按规则库的 after 约束调整安装先后顺序（例如先装 VC++ 运行库，再装依赖它的 .NET 组件）
    let original_ids = ids.clone();
    let ids = rules.order_install_ids(&ids);
    if ids != original_ids {
        log_line(&root, &format!("[queue] 按依赖顺序调整安装队列：{}", ids.join(" -> ")));
    }
    let items_snapshot = state.lock().unwrap().items.clone();
    let names: Vec<String> = ids
        .iter()
        .map(|id| {
            items_snapshot
                .iter()
                .find(|i| &i.id == id)
                .map(|i| i.name.clone())
                .or_else(|| rules.get(id).map(|r| r.name.clone()))
                .unwrap_or_else(|| id.clone())
        })
        .collect();
    let cancel_token = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let mut s = state.lock().unwrap();
        s.cancel = false;
        s.cancel_token = Some(cancel_token.clone());
    }
    ui.set_busy(true);
    ui.set_queue_running(batch);
    ui.set_queue_retry_count(0);
    ui.set_queue_retry_label(i18n::tx(&("")).into());
    state.lock().unwrap().last_failed.clear();
    ui.set_busy_text(i18n::tx(&(if batch { format!("准备批量安装 {} 个组件…", ids.len()) } else { "准备安装…".to_string() })).into());
    ui.set_status_text(i18n::tx(&(format!("正在准备安装：{}", names[0]))).into());
    // 初始化安装队列面板：所有条目先显示「排队中」
    let init_rows: Vec<QueueRow> = names
        .iter()
        .map(|n| QueueRow { name: n.clone().into(), stage: "排队中".into(), tone: 0, detail: "等待开始".into() })
        .collect();
    ui.set_queue_rows(ModelRc::new(VecModel::from(tx_queue_rows(init_rows))));
    ui.set_queue_headline(i18n::tx(&(if batch { format!("共 {} 项，等待开始", names.len()) } else { "等待开始".to_string() })).into());

    std::thread::spawn(move || {
        let _queue_guard = queue_guard;
        let reboot_reasons = util::pending_reboot_reasons();
        if !reboot_reasons.is_empty() {
            log_line(&root, &format!("[queue] 检测到系统待重启（{}），继续按用户确认执行安装", reboot_reasons.join("、")));
        }
        let total = ids.len();
        let mut done = 0usize;
        let mut ok_n = 0usize;
        let mut fail_n = 0usize;
        let mut skipped = 0usize;
        let mut up_to_date = 0usize;
        let mut failed_ids: Vec<String> = Vec::new();
        let mut last_msg = String::new();
        let mut last_now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let mut new_items: Vec<Item> = items_snapshot.clone();
        let base_dir = settings::downloads_dir(&root, &settings_snapshot);
        let proxy = settings::effective_proxy(&settings_snapshot);
        // 安装前解析一次实时版本：Python 的官方安装包地址随最新稳定版动态生成
        let mut rules_for_install = rules.clone();
        let live_now = live_check::run_with_root(&rules, proxy.as_deref(), Some(root.as_path()));
        if let Some(lr) = live_now.get("python3") {
            if matches!(lr.source.as_str(), "live" | "cached") && live_check::is_valid_python_version(&lr.latest) {
                if let Some(r) = rules_for_install.components.get_mut("python3") {
                    r.url = live_check::python_url(&lr.latest);
                }
            }
        }
        // 修复 / 重装模式：VC++ 运行库使用微软官方 /repair 参数；WebView2 继续使用官方 /install 覆盖修复
        if force_reinstall && ids.len() == 1 && ids[0].starts_with("vc2015") {
            if let Some(r) = rules_for_install.components.get_mut(&ids[0]) {
                for a in r.silent_args.iter_mut() {
                    if a == "/install" {
                        *a = "/repair".to_string();
                    }
                }
            }
        }
        let qrows: Arc<Mutex<Vec<QueueRow>>> = Arc::new(Mutex::new(
            names.iter().map(|n| QueueRow { name: n.clone().into(), stage: "排队中".into(), tone: 0, detail: "等待开始".into() }).collect(),
        ));
        // 预下载窗口：与当前项安装并行，提前下载后面 2 项（各用独立取消标记，互不影响）
        const PREFETCH_AHEAD: usize = 2;
        let mut prefetch_handles: Vec<(String, Arc<std::sync::atomic::AtomicBool>, std::thread::JoinHandle<()>)> = Vec::new();
        // 整批安装只尝试创建一次系统还原点，后续组件复用该还原点
        let mut restore_state = install::RestoreState::default();

        for (i, id) in ids.iter().enumerate() {
            let cancel_requested = state.lock().unwrap().cancel || cancel_token.load(std::sync::atomic::Ordering::SeqCst);
            if cancel_requested {
                skipped = total - i;
                log_line(&root, &format!("[queue] 用户取消剩余 {} 项，从 {} 开始跳过", skipped, id));
                if let Ok(mut q) = qrows.lock() {
                    for row in q.iter_mut().skip(i) {
                        row.stage = "已跳过".into();
                        row.tone = 0;
                        row.detail = "用户取消，未开始".into();
                    }
                }
                break;
            }
            let name = names[i].clone();
            // 同类工具通行做法（Ninite / winget）：安装前再次确认当前状态，已是最新则跳过，不重复下载和安装
            let already_current = new_items
                .iter()
                .find(|it| it.id == *id)
                .map(|it| it.status == Status::Installed)
                .unwrap_or(false);
            if already_current && !force_reinstall {
                // 该项已是最新：若后台正在预下载它，立即取消并回收，避免白下载
                if let Some(pos) = prefetch_handles.iter().position(|(pid, _, _)| pid == id) {
                    let (_, flag, handle) = prefetch_handles.remove(pos);
                    flag.store(true, std::sync::atomic::Ordering::SeqCst);
                    let _ = handle.join();
                }
                up_to_date += 1;
                log_line(&root, &format!("[queue] {} 当前已是最新，跳过安装", id));
                let note = "检测到已是最新，跳过安装".to_string();
                if let Ok(mut q) = qrows.lock() {
                    if let Some(row) = q.get_mut(i) {
                        row.stage = "已跳过".into();
                        row.tone = 0;
                        row.detail = note.clone().into();
                    }
                }
                push_queue_rows(
                    &ui_weak,
                    &qrows,
                    format!("已处理 {}/{} · 已是最新跳过 {} · 成功 {} · 失败 {}", i + 1, total, up_to_date, ok_n, fail_n),
                );
                let _ = ui_weak.upgrade_in_event_loop(|ui| {
                    ui.set_busy_text(i18n::tx(&("检测到已是最新，跳过安装")).into());
                });
                last_msg = note;
                last_now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
                continue;
            }
            // 如果队列中已提前预下载了这一项，先等它结束，避免和正式下载同时写同一个缓存文件
            if let Some(pos) = prefetch_handles.iter().position(|(pid, _, _)| pid == id) {
                let (_, _, handle) = prefetch_handles.remove(pos);
                let _ = handle.join();
            }
            // 安装当前项的同时，后台并行预下载后面最多 2 项（只下载并校验，不安装、不弹 UAC）
            let prefetch_end = (i + 1 + PREFETCH_AHEAD).min(total);
            for j in (i + 1)..prefetch_end {
                let next_id = ids[j].clone();
                if prefetch_handles.iter().any(|(pid, _, _)| pid == &next_id) {
                    continue;
                }
                let next_installed = new_items
                    .iter()
                    .find(|it| it.id == next_id)
                    .map(|it| it.status == Status::Installed)
                    .unwrap_or(false);
                if next_installed || !rules_for_install.can_auto_install(&next_id) {
                    continue;
                }
                let root_pf = root.clone();
                let rules_pf = rules_for_install.clone();
                let base_pf = base_dir.clone();
                let proxy_pf = proxy.clone();
                let next_pf = next_id.clone();
                let cancel_pf = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let cancel_thread = cancel_pf.clone();
                let queue_cancel_pf = cancel_token.clone();
                let handle = std::thread::spawn(move || {
                    if let Err(e) = install::prefetch(&root_pf, &rules_pf, &next_pf, &base_pf, proxy_pf.as_deref(), Some(cancel_thread.as_ref()), Some(queue_cancel_pf.as_ref())) {
                        if !e.contains("已取消预下载") {
                            log_line(&root_pf, &format!("[prefetch] {} 预下载失败（正式安装时会重试）：{}", next_pf, e));
                        }
                    }
                });
                prefetch_handles.push((next_id, cancel_pf, handle));
            }
            let ui_prog = ui_weak.clone();
            let prefix = if batch { format!("（{}/{}）{}：", i + 1, total, name) } else { String::new() };
            let q_prog = qrows.clone();
            let name_prog = name.clone();
            let hl_prog = if batch { format!("（{}/{}）{}", i + 1, total, name) } else { name.clone() };
            let progress = move |msg: String| {
                let m = format!("{}{}", prefix, msg);
                let stage = queue_stage_of(&msg);
                if let Ok(mut q) = q_prog.lock() {
                    if let Some(row) = q.get_mut(i) {
                        row.stage = stage.into();
                        row.tone = 1;
                        row.detail = msg.clone().into();
                    }
                }
                let snapshot = q_prog.lock().map(|q| q.clone()).unwrap_or_default();
                let m2 = m.clone();
                let hl2 = hl_prog.clone();
                let _ = ui_prog.upgrade_in_event_loop(move |ui| {
                    ui.set_busy_text(i18n::tx(&(m.clone())).into());
                    ui.set_status_text(i18n::tx(&(m2)).into());
                    ui.set_queue_rows(ModelRc::new(VecModel::from(tx_queue_rows(snapshot))));
                    ui.set_queue_headline(i18n::tx(&(hl2)).into());
                });
            };
            let _ = &name_prog;
            push_queue_rows(&ui_weak, &qrows, if batch { format!("（{}/{}）{}", i + 1, total, name) } else { name.clone() });
            let outcome = install::run_install(&root, &rules_for_install, id, &base_dir, proxy.as_deref(), &progress, &mut restore_state);

            // 安装后重新检测复验
            if let Ok(mut q) = qrows.lock() {
                if let Some(row) = q.get_mut(i) {
                    row.stage = "复验中".into();
                    row.tone = 1;
                    row.detail = "正在重新检测复验…".into();
                }
            }
            push_queue_rows(&ui_weak, &qrows, if batch { format!("（{}/{}）{}：正在重新检测复验…", i + 1, total, name) } else { format!("{}：正在重新检测复验…", name) });
            let _ = ui_weak.upgrade_in_event_loop(|ui| {
                ui.set_busy_text(i18n::tx(&("正在重新检测复验…")).into());
            });
            let scanned = scan_with_custom(&root);
            let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
            save_scan_cache(&root, &now, &scanned);
            let after = scanned.iter().find(|i| i.id == *id).map(|i| i.status);
            let verified = after == Some(Status::Installed);
            let (ok_flag, msg) = if verified && !outcome.ok {
                (true, format!("安装程序返回退出码 {}，但重新检测已确认 {} 已安装，按成功处理。{}", exit_code_label(outcome.exit_code), name, outcome.message))
            } else if !outcome.ok {
                (false, outcome.message.clone())
            } else if verified {
                if force_reinstall {
                    (true, format!("修复 / 重装完成，复验通过：{} 已检测到。{}", name, outcome.message))
                } else {
                    (true, format!("安装完成，复验通过：{} 已检测到。{}", name, outcome.message))
                }
            } else if outcome.reboot {
                (true, format!("安装程序已结束，复验需要重启后确认。{}", outcome.message))
            } else {
                (false, format!("安装程序已结束，但复验仍未检测到该组件（可能未生效或需要重启）。{}", outcome.message))
            };
            // 队列面板：写入最终阶段（成功 / 需重启 / 失败）
            if let Ok(mut q) = qrows.lock() {
                if let Some(row) = q.get_mut(i) {
                    let (stage, tone) = if ok_flag {
                        if outcome.reboot {
                            ("需重启", 3)
                        } else {
                            ("成功", 3)
                        }
                    } else {
                        ("失败", 2)
                    };
                    row.stage = stage.into();
                    row.tone = tone;
                    row.detail = msg.clone().into();
                }
            }
            push_queue_rows(
                &ui_weak,
                &qrows,
                format!("已处理 {}/{} · 成功 {} · 失败 {}", i + 1, total, ok_n + if ok_flag { 1 } else { 0 }, fail_n + if ok_flag { 0 } else { 1 }),
            );
            log_line(&root, &format!("[install] {} 复验={} 结果={}", id, verified, msg));
            let log_note = if outcome.log_path.is_empty() { String::new() } else { format!(" · 日志 {}", outcome.log_path) };
            let detail = format!(
                "退出码 {} · 来源 {} · SHA-256 {} · 文件 {} · {}{}",
                exit_code_label(outcome.exit_code),
                if outcome.source.is_empty() { "—" } else { &outcome.source },
                if outcome.sha256.is_empty() { "—" } else { &outcome.sha256 },
                if outcome.file.is_empty() { "—" } else { &outcome.file },
                outcome.message,
                log_note
            );
            append_history(
                &root,
                HistoryEntry {
                    time: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                    title: if force_reinstall { format!("{}（重新安装）", name) } else { name.clone() },
                    result: if ok_flag { "成功".into() } else { "失败".into() },
                    ok: ok_flag,
                    detail,
                },
            );
            if ok_flag {
                ok_n += 1;
            } else {
                fail_n += 1;
                failed_ids.push(id.clone());
            }
            done += 1;
            last_msg = msg.clone();
            last_now = now.clone();
            new_items = scanned;
            {
                let mut s = state.lock().unwrap();
                s.items = new_items.clone();
                // 成功项自动取消勾选；失败项保留勾选方便重试
                if ok_flag {
                    s.selected.remove(id);
                }
            }
            // 实时刷新列表与勾选状态
            let st_mid = state.clone();
            let ru_mid = rules.clone();
            let name_mid = name.clone();
            let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                refresh_rows(&ui, &st_mid, &ru_mid);
                ui.set_busy_text(i18n::tx(&(format!("{} 已完成（成功 {} / 失败 {}）", name_mid, ok_n, fail_n))).into());
                ui.set_status_text(i18n::tx(&(msg.clone())).into());
            });
        }
        // 队列取消或提前结束时，通知并等待全部预下载线程停止，避免释放队列锁后仍后台写缓存文件
        if skipped > 0 {
            let _ = ui_weak.upgrade_in_event_loop(|ui| {
                ui.set_busy_text(i18n::tx(&("正在取消并停止后台预下载…")).into());
            });
        }
        for (_, flag, handle) in prefetch_handles.drain(..) {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = handle.join();
        }

        let mut final_msg = if batch {
            if skipped > 0 {
                if up_to_date > 0 {
                    format!("批量安装已取消：完成 {} 项（成功 {}，失败 {}），跳过 {} 项，{} 项已是最新跳过", done, ok_n, fail_n, skipped, up_to_date)
                } else {
                    format!("批量安装已取消：完成 {} 项（成功 {}，失败 {}），跳过 {} 项", done, ok_n, fail_n, skipped)
                }
            } else if up_to_date > 0 {
                format!("批量安装完成：共 {} 项，成功 {}，失败 {}，{} 项已是最新跳过（详情见最近操作记录）", total, ok_n, fail_n, up_to_date)
            } else {
                format!("批量安装完成：共 {} 项，成功 {}，失败 {}（详情见最近操作记录）", total, ok_n, fail_n)
            }
        } else {
            last_msg.clone()
        };
        // 安装结束后按缓存上限清理最旧的缓存文件（只动下载缓存，不影响已安装的组件）
        let (cache_removed, _) = settings::enforce_cache_limit(&root, &settings_snapshot);
        if cache_removed > 0 {
            final_msg.push_str(&format!("；已按缓存上限（{}）清理 {} 个最旧缓存文件", settings_snapshot.limit_summary(), cache_removed));
        }
        log_line(&root, &format!("[queue] 结束：完成 {} 成功 {} 失败 {} 跳过 {} 结果={}", done, ok_n, fail_n, skipped, final_msg));
        let root2 = root.clone();
        let st_fin = state.clone();
        let ru_fin = rules.clone();
        let now_fin = last_now.clone();
        let q_final = qrows.lock().map(|q| q.clone()).unwrap_or_default();
        let q_headline = format!("共 {} 项 · 成功 {} · 失败 {} · 跳过 {}", total, ok_n, fail_n, skipped + up_to_date);
        let retry_count = failed_ids.len() as i32;
        let retry_label = if retry_count > 0 { i18n::tx(&format!("重试失败项（{}）", retry_count)) } else { String::new() };
        let failed_fin = failed_ids.clone();
        let base_fin = base_dir.clone();
        let set_fin = settings_snapshot.clone();
        let _ = ui_weak.upgrade_in_event_loop(move |ui| {
            {
                let mut s = st_fin.lock().unwrap();
                s.items = new_items.clone();
                s.cancel = false;
                s.cancel_token = None;
                s.last_failed = failed_fin.clone();
            }
            ui.set_busy(false);
            ui.set_queue_running(false);
            ui.set_queue_retry_count(retry_count);
            ui.set_queue_retry_label(retry_label.into());
            ui.set_busy_text(i18n::tx(&("")).into());
            ui.set_queue_rows(ModelRc::new(VecModel::from(tx_queue_rows(q_final))));
            ui.set_queue_headline(i18n::tx(&(q_headline)).into());
            refresh_catalog_header(&ui, &new_items);
            ui.set_last_scan_text(i18n::tx(&(last_scan_label(&now_fin))).into());
            ui.set_status_text(i18n::tx(&(final_msg.clone())).into());
            refresh_rows(&ui, &st_fin, &ru_fin);
            ui.set_history_rows(ModelRc::new(VecModel::from(tx_history_rows(history_rows(&root2)))));
            ui.set_cache_rows(ModelRc::new(VecModel::from(cache_rows(&root2, &base_fin))));
            let mb = util::dir_size_mb(&base_fin);
            ui.set_cache_size_text(i18n::tx(&(format!("下载缓存占用 {:.1} MB", mb))).into());
            ui.set_pref_summary(i18n::tx(&(set_fin.summary(&root2))).into());
        });
    });
}

fn main() -> Result<(), slint::PlatformError> {
    let Some(_single_instance_guard) = single_instance::acquire() else {
        return Ok(());
    };
    let root = resolve_root();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        .unwrap_or_else(|| root.clone());
    i18n::init(&exe_dir, &root);
    for d in ["data", "data/downloads", "data/reports", "logs"] {
        let _ = std::fs::create_dir_all(root.join(d));
    }
    let rules = Rules::load(&root);
    prune_logs(&root);
    log_line(&root, i18n::tr("程序启动", "Application started"));
    let settings_store: Arc<Mutex<Settings>> = Arc::new(Mutex::new(settings::load(&root)));
    let pending_rule_update: Arc<Mutex<Option<rule_update::VerifiedUpdate>>> = Arc::new(Mutex::new(None));
    let latest_app_update: Arc<Mutex<Option<app_update::ReleaseInfo>>> = Arc::new(Mutex::new(None));

    let ui = MainWindow::new()?;
    ui.global::<I18n>().set_en(i18n::is_en());
    ui.set_app_version(format!("v{}", app_update::current_version()).into());
    ui.set_app_update_available(false);
    ui.set_app_update_busy(false);
    ui.set_rules_has_updates(false);
    let state: Arc<Mutex<ScanState>> = Arc::new(Mutex::new(ScanState::default()));
    let diag_apps: Arc<Mutex<Vec<util::InstalledApp>>> = Arc::new(Mutex::new(Vec::new()));
    ui.set_diag_app_msg(i18n::tx(&("正在读取本机已安装软件…")).into());

    ui.set_rules_version(rules.rules_version.clone().into());
    ui.set_rules_info(i18n::tx(&(rule_info_text(&rules))).into());
    ui.set_data_dir(root.to_string_lossy().to_string().into());
    ui.set_sys_info(util::os_info().into());
    ui.set_status_text(i18n::tx(&("就绪：默认只读扫描，不会修改系统")).into());
    ui.set_list_legend_1(i18n::tx(&("A 级：可一键安装（官方来源、签名/哈希校验、装后复验）｜B 级：只给官方入口，需自行下载安装｜C 级：只读说明")).into());
    ui.set_list_legend_2(i18n::tx(&("扫描后这里会汇总当前视图中可一键安装与仅提供官方入口的条目数量。")).into());
    ui.set_cats(ModelRc::new(VecModel::from(tx_cats(build_cat_cards(&[])))));
    ui.set_rows(ModelRc::new(VecModel::from(tx_item_rows(Vec::<ItemRow>::new()))));
    ui.set_summary_line(i18n::tx(&(summary_line(&[]))).into());
    ui.set_last_scan_text(i18n::tx(&("尚未扫描")).into());
    ui.set_history_rows(ModelRc::new(VecModel::from(tx_history_rows(history_rows(&root)))));
    {
        let s = settings_store.lock().unwrap().clone();
        sync_settings_inputs(&ui, &s, &root);
    }
    refresh_cache_ui(&ui, &root, &settings_store);
    refresh_custom_ui(&ui, &root);

    // 上一次扫描缓存：先展示，再后台刷新
    if let Some((time, mut items)) = load_scan_cache(&root) {
        {
            let s = settings_store.lock().unwrap();
            for it in items.iter_mut() {
                it.pinned = s.is_pinned(&it.id);
            }
        }
        ui.set_cats(ModelRc::new(VecModel::from(tx_cats(build_cat_cards(&items)))));
        ui.set_last_scan_text(i18n::tx(&(format!("上次扫描：{}（显示缓存，正在后台刷新）", time))).into());
        ui.set_summary_line(i18n::tx(&(summary_line(&items))).into());
        refresh_home_needs(&ui, &items, &rules);
        state.lock().unwrap().items = items;
    }

    // ── 扫描 ──
    let do_scan = {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let root = root.clone();
        let rules_scan = rules.clone();
        let diag_apps_scan = diag_apps.clone();
        move || {
            let ui_weak = ui_weak.clone();
            let state = state.clone();
            let root = root.clone();
            let rules_scan = rules_scan.clone();
            let diag_apps_scan = diag_apps_scan.clone();
            if let Some(ui) = ui_weak.upgrade() {
                if ui.get_scanning() {
                    return;
                }
                ui.set_scanning(true);
                ui.set_scan_btn_text(i18n::tx(&("扫描中…")).into());
                ui.set_status_text(i18n::tx(&("正在只读扫描七大类运行环境，并查询官方最新版…")).into());
            }
            std::thread::spawn(move || {
                let t0 = Instant::now();
                let items = scan_with_custom(&root);
                let secs = t0.elapsed().as_secs_f32();
                let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
                save_scan_cache(&root, &now, &items);
                log_line(&root, &format!("[scan] 完成，共 {} 项，用时 {:.2}s", items.len(), secs));

                let weak = ui_weak.clone();
                let st = state.clone();
                let now2 = now.clone();
                let rules_ui = rules_scan.clone();
                let diag_apps_ui = diag_apps_scan.clone();
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    {
                        let mut s = st.lock().unwrap();
                        s.items = items.clone();
                    }
                    refresh_catalog_header(&ui, &items);
                    ui.set_last_scan_text(i18n::tx(&(last_scan_label(&now2))).into());
                    ui.set_scanning(false);
                    ui.set_scan_btn_text(i18n::tx(&("重新扫描")).into());
                    ui.set_status_text(i18n::tx(&(format!("扫描完成，用时 {:.1} 秒（只读，未修改系统）", secs))).into());
                    let typed = ui.get_search_query().trim().to_string();
                    if typed.is_empty() {
                        refresh_rows(&ui, &st, &rules_ui);
                    } else {
                        enter_search_view(&ui, &st, &rules_ui, &typed);
                    }
                    // 调试用：REA_DEMO_CUSTOM_ADD=名称|exe/dir/service|目标 扫描完成后自动添加一条自定义检测项
                    if let Ok(v) = std::env::var("REA_DEMO_CUSTOM_ADD") {
                        let parts: Vec<&str> = v.split('|').collect();
                        if parts.len() >= 3 {
                            let root_c = resolve_root();
                            match custom::add(&root_c, parts[0], parts[1], parts[2]) {
                                Ok(e) => {
                                    log_line(&root_c, &format!("[custom] 调试添加 {}（{}）目标={}", e.name, e.kind, e.target));
                                    let mut merged = items.clone();
                                    merged.extend(custom::items(&root_c));
                                    {
                                        let mut s = st.lock().unwrap();
                                        s.items = merged.clone();
                                    }
                                    save_scan_cache(&root_c, &now2, &merged);
                                    refresh_catalog_header(&ui, &merged);
                                    refresh_rows(&ui, &st, &rules_ui);
                                    refresh_custom_ui(&ui, &root_c);
                                }
                                Err(err) => {
                                    ui.set_custom_msg(i18n::tx(&(err)).into());
                                }
                            }
                        }
                    }
                    // 调试用：REA_DEMO_CUSTOM=1 扫描完成后直接打开「自定义检测项」弹窗（界面验收用）
                    if std::env::var("REA_DEMO_CUSTOM").is_ok() {
                        let root_c = resolve_root();
                        refresh_custom_ui(&ui, &root_c);
                        ui.set_custom_open(true);
                    }
                    // 调试用：REA_DEMO_DIAG=<exe 路径> 扫描完成后直接分析该程序并写入诊断页（界面验收用）
                    if let Ok(v) = std::env::var("REA_DEMO_DIAG") {
                        let p = v.trim().trim_matches('"');
                        match diag::analyze(Path::new(p)) {
                            Ok(r) => {
                                let items_now = st.lock().unwrap().items.clone();
                                let rules_now = Rules::load(&resolve_root());
                                apply_diag_result(&ui, &r, &items_now, &rules_now);
                            }
                            Err(e) => {
                                ui.set_diag_msg(i18n::tx(&(e)).into());
                            }
                        }
                    }
                    // 调试用环境变量：REA_DEMO_DIAG_APPS=<关键词> 扫描完成后打开已安装软件弹窗并预填搜索
                    if let Ok(kw) = std::env::var("REA_DEMO_DIAG_APPS") {
                        let apps = util::list_installed_apps();
                        *diag_apps_ui.lock().unwrap() = apps.clone();
                        let kw = kw.trim().to_string();
                        ui.set_diag_app_query(kw.clone().into());
                        fill_diag_apps(&ui, &apps, &kw);
                        ui.set_diag_app_open(true);
                    }
                    // 调试用环境变量：REA_DEMO_DIAG_APP=<关键词> 扫描完成后直接分析第一个匹配的已安装软件
                    if let Ok(kw) = std::env::var("REA_DEMO_DIAG_APP") {
                        let apps = util::list_installed_apps();
                        let kw = kw.trim().to_lowercase();
                        if let Some(a) = apps.iter().find(|a| a.name.to_lowercase().contains(&kw)) {
                            if let Ok(r) = diag::analyze(Path::new(&a.path)) {
                                let items_now = st.lock().unwrap().items.clone();
                                let rules_now = Rules::load(&resolve_root());
                                apply_diag_result(&ui, &r, &items_now, &rules_now);
                                *diag_apps_ui.lock().unwrap() = apps;
                            }
                        }
                    }
                    if let Ok(v) = std::env::var("REA_DEMO_SELECT") {
                        {
                            let mut s = st.lock().unwrap();
                            let ids: Vec<String> = v.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                            for it in s.items.clone() {
                                if ids.contains(&it.id) && is_selectable(&it, &rules_ui) {
                                    s.selected.insert(it.id);
                                }
                            }
                        }
                        refresh_rows(&ui, &st, &rules_ui);
                        if std::env::var("REA_DEMO_BATCH").is_ok() {
                            open_batch_confirm(&ui, &st, &rules_ui);
                        }
                        // 调试用：REA_DEMO_BUSY=1 模拟批量队列运行中的界面状态（仅界面验收，不启动任何安装）
                        if std::env::var("REA_DEMO_BUSY").is_ok() {
                            ui.set_busy(true);
                            ui.set_queue_running(true);
                            ui.set_busy_text(i18n::tx(&("（1/2）FFmpeg：正在执行安装（可能需要管理员授权）…")).into());
                            ui.set_status_text(i18n::tx(&("（1/2）FFmpeg：正在执行安装（可能需要管理员授权）…")).into());
                            let q = vec![
                                QueueRow { name: "FFmpeg".into(), stage: "下载中".into(), tone: 1, detail: "下载中… 32.4 / 78.0 MB".into() },
                                QueueRow { name: "ImageMagick".into(), stage: "排队中".into(), tone: 0, detail: "等待开始".into() },
                            ];
                            ui.set_queue_rows(ModelRc::new(VecModel::from(tx_queue_rows(q))));
                            ui.set_queue_headline(i18n::tx(&("（1/2）FFmpeg")).into());
                        }
                        // 调试用：REA_DEMO_QUEUE_DONE=1 展示队列各阶段样式（仅界面验收，不启动安装）
                        if std::env::var("REA_DEMO_QUEUE_DONE").is_ok() {
                            let q = vec![
                                QueueRow { name: "7-Zip".into(), stage: "成功".into(), tone: 3, detail: "安装完成，复验通过：7-Zip 已检测到。".into() },
                                QueueRow { name: "FFmpeg".into(), stage: "下载中".into(), tone: 1, detail: "正在从官方域名 github.com 下载…".into() },
                                QueueRow { name: "ImageMagick".into(), stage: "校验中".into(), tone: 1, detail: "正在校验数字签名（Authenticode）…".into() },
                                QueueRow { name: ".NET 8 Desktop".into(), stage: "安装中".into(), tone: 1, detail: "正在执行安装（可能需要管理员授权）…".into() },
                                QueueRow { name: "NetFx3".into(), stage: "需重启".into(), tone: 3, detail: "安装程序已结束，复验需要重启后确认。".into() },
                                QueueRow { name: "Python 3.12".into(), stage: "失败".into(), tone: 2, detail: "下载不完整，已删除".into() },
                                QueueRow { name: "Node.js".into(), stage: "排队中".into(), tone: 0, detail: "等待开始".into() },
                                QueueRow { name: "Git".into(), stage: "已跳过".into(), tone: 0, detail: "用户取消，未开始".into() },
                            ];
                            ui.set_queue_rows(ModelRc::new(VecModel::from(tx_queue_rows(q))));
                            ui.set_queue_headline(i18n::tx(&("共 8 项 · 成功 1 · 失败 1 · 跳过 2")).into());
                        }
                    }
                    if std::env::var("REA_DEMO_EXPORT").is_ok() {
                        let root_x = resolve_root();
                        match report::export(&root_x, &items, &rules_ui) {
                            Ok((json, _html, _csv)) => {
                                log_line(&root_x, &format!("[report] 导出 {}", json.display()));
                                ui.set_status_text(i18n::tx(&(format!("报告已导出：{}（含同名 HTML 与 CSV）", json.display()))).into());
                            }
                            Err(e) => {
                                ui.set_status_text(i18n::tx(&(format!("导出失败：{}", e))).into());
                            }
                        }
                    }
                    // 调试用：REA_DEMO_DETAIL=<索引> 直接打开某条目详情（界面验收截图用）
                    if let Ok(v) = std::env::var("REA_DEMO_DETAIL") {
                        if let Ok(i) = v.trim().parse::<usize>() {
                            if std::env::var("REA_DEMO_CONFIRM").is_ok() {
                                open_confirm(&ui, i, &items, &rules_ui, &st);
                            } else {
                                fill_detail(&ui, i, &items, &rules_ui);
                            }
                        }
                    }
                });
                let _ = weak;
            });
        }
    };

    // 回调：扫描
    {
        ui.on_scan_clicked(do_scan.clone());
    }

    // 回调：打开分类
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_open_cat(move |id| {
            let Some(ui) = ui_weak.upgrade() else { return };
            {
                let mut s = state.lock().unwrap();
                s.current_cat = id;
                s.filter = 0;
                s.query.clear();
            }
            let c = cat_def(id);
            ui.set_search_query("".into());
            ui.set_search_active(false);
            ui.set_current_cat(id);
            ui.set_filter(0);
            ui.set_cat_title(i18n::tx(&(c.name)).into());
            ui.set_cat_desc(i18n::tx(&(c.desc)).into());
            ui.set_page(1);
            refresh_rows(&ui, &state, &rules);
        });
    }

    // 回调：顶部全局搜索（回车或点「搜索」）→ 跨七大类搜索结果视图
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_search_submit(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                return;
            }
            let q = ui.get_search_query().trim().to_string();
            if q.is_empty() {
                ui.set_status_text(i18n::tx(&("请输入要搜索的组件关键词，例如 VC++、.NET、CUDA")).into());
                return;
            }
            if state.lock().unwrap().items.is_empty() {
                ui.set_status_text(i18n::tx(&("还没有扫描结果，请先点右上角「重新扫描」后再搜索")).into());
                return;
            }
            enter_search_view(&ui, &state, &rules, &q);
        });
    }

    // 回调：顶部搜索框输入即实时搜索（扫完后的条目才响应；清空时恢复进入搜索前的页面）
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_search_changed(move |q| {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                return;
            }
            let q = q.trim().to_string();
            if q.is_empty() {
                if !state.lock().unwrap().query.is_empty() {
                    clear_search_and_restore(&ui, &state, &rules);
                }
                return;
            }
            if state.lock().unwrap().items.is_empty() {
                return;
            }
            enter_search_view(&ui, &state, &rules, &q);
        });
    }

    // 回调：搜索框内联 × 清空
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_search_cleared(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if !state.lock().unwrap().query.is_empty() {
                clear_search_and_restore(&ui, &state, &rules);
            } else {
                ui.set_search_query("".into());
            }
        });
    }

    // 回调：清除搜索，回到全部组件全局列表
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_clear_search(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            clear_search_and_restore(&ui, &state, &rules);
        });
    }

    // 回调：回首页
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_go_home(move || {
            if let Some(ui) = ui_weak.upgrade() {
                state.lock().unwrap().query.clear();
                ui.set_search_query("".into());
                ui.set_search_active(false);
                ui.set_page(0);
            }
        });
    }

    // 回调：筛选
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_set_filter(move |f| {
            let Some(ui) = ui_weak.upgrade() else { return };
            state.lock().unwrap().filter = f;
            ui.set_filter(f);
            refresh_rows(&ui, &state, &rules);
        });
    }

    // 回调：首页「查看全部缺失」→ 全局分类视图
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_open_all_missing(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                return;
            }
            let (has_missing, has_items) = {
                let s = state.lock().unwrap();
                (s.items.iter().any(|i| i.status == Status::Missing), !s.items.is_empty())
            };
            let filter = if has_missing { 1 } else if has_items { 0 } else { 1 };
            {
                let mut s = state.lock().unwrap();
                s.current_cat = 0;
                s.filter = filter;
                s.query.clear();
            }
            ui.set_search_query("".into());
            ui.set_search_active(false);
            ui.set_current_cat(0);
            ui.set_filter(filter);
            ui.set_cat_title(i18n::tx(if filter == 1 { "全部缺失项（跨七大类）" } else { "全部组件（跨七大类）" }).into());
            ui.set_cat_desc(i18n::tx(&("全局扫描汇总：把七个分类里的条目放在一起看，按状态筛选；常用推荐、按需、仅特定软件需要三档见每行标签")).into());
            ui.set_page(1);
            refresh_rows(&ui, &state, &rules);
        });
    }

    // 回调：首页「只看常用缺失」→ 全局分类视图 · 常用优先
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_open_common_missing(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                return;
            }
            let has_pending = {
                let s = state.lock().unwrap();
                s.items.iter().any(|i| {
                    tier_key_for(&rules, &i.id) == "common" && matches!(effective_status(i), Status::Missing | Status::Outdated)
                })
            };
            let filter = if has_pending { 5 } else { 6 };
            {
                let mut s = state.lock().unwrap();
                s.current_cat = 0;
                s.filter = filter;
                s.query.clear();
            }
            ui.set_search_query("".into());
            ui.set_search_active(false);
            ui.set_current_cat(0);
            ui.set_filter(filter);
            if has_pending {
                ui.set_cat_title(i18n::tx(&("常用推荐 · 待补项（跨七大类）")).into());
                ui.set_cat_desc(i18n::tx(&("只列出常用推荐档位里缺失或可更新的项；这类组件大多数电脑都需要，建议优先补齐")).into());
            } else {
                ui.set_cat_title(i18n::tx(&("常用推荐 · 全部（跨七大类）")).into());
                ui.set_cat_desc(i18n::tx(&("常用推荐档位目前都已安装或正常；这里仍可查看这 7 项的版本与检测依据")).into());
            }
            ui.set_page(1);
            refresh_rows(&ui, &state, &rules);
        });
    }

    // 回调：打开条目详情
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_open_item(move |idx| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let items = state.lock().unwrap().items.clone();
            fill_detail(&ui, idx.max(0) as usize, &items, &rules);
        });
    }

    // 回调：关闭详情
    {
        let ui_weak = ui.as_weak();
        ui.on_close_detail(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_detail_open(false);
            }
        });
    }

    // 回调：详情里点安装 → 弹确认
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_detail_install(move |idx| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let items = state.lock().unwrap().items.clone();
            open_confirm(&ui, idx.max(0) as usize, &items, &rules, &state);
        });
    }

    // 回调：详情里点「忽略此更新 / 恢复更新检查」
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        let root = root.clone();
        let settings_store = settings_store.clone();
        ui.on_pin_toggle(move |idx| {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                ui.set_status_text(i18n::tx(&("有任务在执行，请稍候再修改更新策略")).into());
                return;
            }
            let idx = idx.max(0) as usize;
            let Some((id, name)) = ({
                let s = state.lock().unwrap();
                s.items.get(idx).map(|i| (i.id.clone(), i.name.clone()))
            }) else {
                return;
            };
            let now_pinned = {
                let mut set = settings_store.lock().unwrap();
                let now_pinned = set.toggle_pinned(&id);
                if let Err(e) = settings::save(&root, &set) {
                    set.set_pinned(&id, !now_pinned);
                    drop(set);
                    ui.set_status_text(i18n::tx(&(format!("保存更新策略失败：{}", e))).into());
                    return;
                }
                now_pinned
            };
            {
                let mut s = state.lock().unwrap();
                for it in s.items.iter_mut() {
                    if it.id == id {
                        it.pinned = now_pinned;
                    }
                }
                if now_pinned {
                    s.selected.remove(&id);
                }
            }
            refresh_after_items_changed(&ui, &state, &rules);
            let log_msg = if now_pinned {
                format!("[pin] 忽略更新：{}（{}）", name, id)
            } else {
                format!("[pin] 恢复更新检查：{}（{}）", name, id)
            };
            log_line(&root, &log_msg);
            let msg = if now_pinned {
                format!("已忽略 {} 的版本更新（不再提示可更新；可在详情页恢复）", name)
            } else {
                format!("已恢复 {} 的版本更新检查", name)
            };
            ui.set_status_text(i18n::tx(&(msg)).into());
        });
    }

    // 回调：取消确认
    {
        let ui_weak = ui.as_weak();
        ui.on_confirm_no(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_confirm_open(false);
                ui.set_status_text(i18n::tx(&("已取消安装，未产生任何下载或系统改动")).into());
            }
        });
    }

    // 回调：确认安装 → 后台线程执行（单条或批量队列）
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        let root = root.clone();
        let settings_store_ok = settings_store.clone();
        ui.on_confirm_yes(move |idx| {
            let Some(ui) = ui_weak.upgrade() else { return };
            ui.set_confirm_open(false);
            if ui.get_busy() {
                ui.set_status_text(i18n::tx(&("已有安装任务在执行，请等待完成")).into());
                return;
            }
            let (batch, ids, force_reinstall) = {
                let s = state.lock().unwrap();
                if s.confirm_batch {
                    let ids: Vec<String> = s.items.iter().filter(|i| s.selected.contains(&i.id) && is_selectable(i, &rules)).map(|i| i.id.clone()).collect();
                    (true, ids, false)
                } else {
                    let item = s.items.get(idx.max(0) as usize);
                    let id = item.map(|i| i.id.clone());
                    let force = item.map(|i| i.status == Status::Installed).unwrap_or(false)
                        && item.map(|i| can_reinstall(i, &rules)).unwrap_or(false);
                    (false, id.into_iter().collect::<Vec<_>>(), force)
                }
            };
            let set_snapshot = settings_store_ok.lock().unwrap().clone();
            start_install_queue(ui_weak.clone(), state.clone(), rules.clone(), root.clone(), ids, batch, force_reinstall, set_snapshot);
        });
    }

    // 回调：一键重试最近一次安装队列中失败的组件
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        let root = root.clone();
        let settings_store_retry = settings_store.clone();
        ui.on_retry_failed(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() {
                ui.set_status_text(i18n::tx(&("已有安装任务在执行，请等待完成")).into());
                return;
            }
            let ids: Vec<String> = {
                let s = state.lock().unwrap();
                s.last_failed
                    .iter()
                    .filter(|id| s.items.iter().any(|i| &i.id == *id && is_selectable(i, &rules)))
                    .cloned()
                    .collect()
            };
            if ids.is_empty() {
                ui.set_status_text(i18n::tx(&("没有可重试的失败项")).into());
                return;
            }
            let set_snapshot = settings_store_retry.lock().unwrap().clone();
            start_install_queue(ui_weak.clone(), state.clone(), rules.clone(), root.clone(), ids, true, false, set_snapshot);
        });
    }

    // 回调：勾选/取消勾选条目（加入或移出安装队列）
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_toggle_select(move |idx| {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                return;
            }
            {
                let mut s = state.lock().unwrap();
                let items = s.items.clone();
                if let Some(it) = items.get(idx.max(0) as usize) {
                    if is_selectable(it, &rules) {
                        if s.selected.contains(&it.id) {
                            s.selected.remove(&it.id);
                        } else {
                            s.selected.insert(it.id.clone());
                        }
                    }
                }
            }
            refresh_rows(&ui, &state, &rules);
        });
    }

    // 回调：清空选择
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_clear_selection(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            state.lock().unwrap().selected.clear();
            refresh_rows(&ui, &state, &rules);
        });
    }

    // 回调：全选/取消全选当前视图里可安装的条目
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_toggle_select_all(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                return;
            }
            let (will_select, affected) = {
                let mut s = state.lock().unwrap();
                let (cat, filter) = (s.current_cat, s.filter);
                let q = s.query.trim().to_lowercase();
                let ids: Vec<String> = s
                    .items
                    .iter()
                    .filter(|i| item_in_view(i, cat, filter, &rules, &q) && is_selectable(i, &rules))
                    .map(|i| i.id.clone())
                    .collect();
                let affected = ids.len();
                let all = !ids.is_empty() && ids.iter().all(|id| s.selected.contains(id));
                for id in ids {
                    if all {
                        s.selected.remove(&id);
                    } else {
                        s.selected.insert(id);
                    }
                }
                (!all, affected)
            };
            refresh_rows(&ui, &state, &rules);
            if will_select {
                ui.set_status_text(i18n::tx(&(format!("已全选当前视图 {} 项可安装组件，详见底部已选列表；可直接点「安装所选」预览并确认", affected))).into());
            } else {
                ui.set_status_text(i18n::tx(&("已取消当前视图的全选")).into());
            }
        });
    }

    // 回调：打开批量安装预检弹窗
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_open_batch_confirm(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                return;
            }
            open_batch_confirm(&ui, &state, &rules);
        });
    }

    // 回调：取消批量安装的剩余项
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_cancel_queue(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() {
                {
                    let mut s = state.lock().unwrap();
                    s.cancel = true;
                    if let Some(tok) = &s.cancel_token {
                        tok.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                }
                ui.set_status_text(i18n::tx(&("已请求取消：正在停止后台预下载，当前这一项结束后不再安装剩余项")).into());
                ui.set_busy_text(i18n::tx(&("正在取消：当前项结束后停止，不再安装剩余项…")).into());
            }
        });
    }

    // 回调：打开自定义检测项弹窗
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        ui.on_open_custom(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                return;
            }
            let kind = ui.get_custom_kind();
            ui.set_custom_placeholder(i18n::tx(&(custom_placeholder(kind))).into());
            ui.set_custom_name("".into());
            ui.set_custom_target("".into());
            ui.set_custom_msg(i18n::tx(&("")).into());
            refresh_custom_ui(&ui, &root);
            ui.set_custom_open(true);
        });
    }

    // 回调：关闭自定义检测项弹窗
    {
        let ui_weak = ui.as_weak();
        ui.on_close_custom(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_custom_open(false);
            }
        });
    }

    // 回调：切换自定义类型（0 exe / 1 目录 / 2 服务）
    {
        let ui_weak = ui.as_weak();
        ui.on_set_custom_kind(move |k| {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_custom_kind(k);
                ui.set_custom_placeholder(i18n::tx(&(custom_placeholder(k))).into());
                ui.set_custom_msg(i18n::tx(&("")).into());
            }
        });
    }

    // 回调：添加自定义检测项
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        let root = root.clone();
        ui.on_add_custom(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                ui.set_custom_msg(i18n::tx(&("正在扫描或安装，请稍后再添加")).into());
                return;
            }
            let name = ui.get_custom_name().to_string();
            let target = ui.get_custom_target().to_string();
            let kind = match ui.get_custom_kind() {
                1 => "dir",
                2 => "service",
                _ => "exe",
            };
            if name.trim().is_empty() {
                ui.set_custom_msg(i18n::tx(&("请先填写名称（例如：我的工具）")).into());
                ui.set_status_text(i18n::tx(&("未添加：请填写自定义检测项名称")).into());
                return;
            }
            if target.trim().is_empty() {
                ui.set_custom_msg(i18n::tx(&(match kind {
                        "dir" => "请先填写目录路径（例如：D:\\Tools\\MyApp）",
                        "service" => "请先填写 Windows 服务名（例如：Spooler）",
                        _ => "请先填写 exe 路径或文件名（例如：D:\\Tools\\app.exe）",
                    })).into());
                ui.set_status_text(i18n::tx(&("未添加：请填写检测目标")).into());
                return;
            }
            match custom::add(&root, &name, kind, &target) {
                Ok(e) => {
                    log_line(&root, &format!("[custom] 添加 {}（{}）目标={}", e.name, e.kind, e.target));
                    apply_custom_change(&ui, &state, &rules, &root);
                    ui.set_custom_name("".into());
                    ui.set_custom_target("".into());
                    ui.set_custom_msg(i18n::tx(&(format!("已添加并完成检测：{}（{}）", e.name, custom::describe(&e)))).into());
                    ui.set_status_text(i18n::tx(&(format!("已添加自定义检测项：{}（仅本机保存，只读检测）", e.name))).into());
                }
                Err(err) => {
                    ui.set_custom_msg(i18n::tx(&(err)).into());
                }
            }
        });
    }

    // 回调：删除自定义检测项
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        let root = root.clone();
        ui.on_remove_custom(move |id| {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                return;
            }
            let id = id.to_string();
            match custom::remove(&root, &id) {
                Ok(()) => {
                    log_line(&root, &format!("[custom] 删除 {}", id));
                    apply_custom_change(&ui, &state, &rules, &root);
                    ui.set_custom_msg(i18n::tx(&("已删除该自定义检测项")).into());
                    ui.set_status_text(i18n::tx(&("已删除自定义检测项（只移除了本机配置，不动系统任何内容）")).into());
                }
                Err(err) => {
                    ui.set_custom_msg(i18n::tx(&(err)).into());
                }
            }
        });
    }

    // 回调：打开官方页面
    {
        let state = state.clone();
        let rules = rules.clone();
        ui.on_open_url(move |idx| {
            let items = state.lock().unwrap().items.clone();
            if let Some(item) = items.get(idx.max(0) as usize) {
                let url = detail_url(item, &rules);
                if !url.is_empty() {
                    util::open_path(&url);
                }
            }
        });
    }

    // 回调：复制检测信息
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_copy_info(move |idx| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let items = state.lock().unwrap().items.clone();
            if let Some(item) = items.get(idx.max(0) as usize) {
                let text = copy_text_for_item(item);
                if util::copy_to_clipboard(&text) {
                    ui.set_status_text(i18n::tx(&("已复制该条目的检测信息到剪贴板")).into());
                } else {
                    ui.set_status_text(i18n::tx(&("复制失败：无法访问剪贴板")).into());
                }
            }
        });
    }

    // 回调：翻页
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let settings_store = settings_store.clone();
        ui.on_open_page(move |p| {
            let Some(ui) = ui_weak.upgrade() else { return };
            if p == 2 {
                ui.set_history_rows(ModelRc::new(VecModel::from(tx_history_rows(history_rows(&root)))));
            } else if p == 3 {
                refresh_cache_ui(&ui, &root, &settings_store);
            } else if p == 4 {
                let s = settings_store.lock().unwrap().clone();
                sync_settings_inputs(&ui, &s, &root);
                ui.set_settings_scroll_y(0.0);
            } else if p == 5 && !ui.get_diag_has_result() {
                ui.set_diag_msg(i18n::tx(&("")).into());
            }
            ui.set_page(p);
        });
    }

    // 回调：导出报告
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        let root = root.clone();
        ui.on_export_report(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let items = state.lock().unwrap().items.clone();
            if items.is_empty() {
                ui.set_status_text(i18n::tx(&("还没有扫描结果，请先扫描再导出报告")).into());
                return;
            }
            match report::export(&root, &items, &rules) {
                Ok((json, html, csv)) => {
                    log_line(&root, &format!("[report] 导出 {} 和 {} 和 {}", json.display(), html.display(), csv.display()));
                    let dir = json.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| root.join("data").join("reports").to_string_lossy().to_string());
                    ui.set_report_path(dir.clone().into());
                    ui.set_report_open(true);
                    ui.set_status_text(i18n::tx(&(format!("报告已导出：{}（含同名 HTML 与 CSV）", json.display()))).into());
                }
                Err(e) => ui.set_status_text(i18n::tx(&(format!("导出失败：{}", e))).into()),
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        ui.on_close_report(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_report_open(false);
            }
        });
    }
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        ui.on_open_report_dir(move || {
            if let Some(ui) = ui_weak.upgrade() {
                let dir = root.join("data").join("reports");
                let _ = std::fs::create_dir_all(&dir);
                util::open_dir(&dir);
                ui.set_report_open(false);
                ui.set_status_text(i18n::tx(&(format!("已打开报告所在文件夹：{}", dir.display()))).into());
            }
        });
    }

    // 回调：打开数据目录 / 缓存目录 / 日志目录 / 清理缓存
    {
        let root = root.clone();
        ui.on_open_data_dir(move || {
            util::open_dir(&root.join("data"));
        });
    }
    {
        let root = root.clone();
        let settings_store = settings_store.clone();
        ui.on_open_cache_dir(move || {
            let s = settings_store.lock().unwrap().clone();
            let d = settings::downloads_dir(&root, &s);
            let _ = std::fs::create_dir_all(&d);
            util::open_dir(&d);
        });
    }
    {
        let root = root.clone();
        ui.on_open_log_dir(move || {
            let d = root.join("logs");
            let _ = std::fs::create_dir_all(&d);
            util::open_dir(&d);
        });
    }
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let settings_store = settings_store.clone();
        ui.on_clear_cache(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                return;
            }
            let s = settings_store.lock().unwrap().clone();
            let d = settings::downloads_dir(&root, &s);
            if cache_rows(&root, &d).is_empty() {
                ui.set_status_text(i18n::tx(&("下载缓存现在就是空的，无需清理")).into());
                refresh_cache_ui(&ui, &root, &settings_store);
                return;
            }
            let mut removed = 0;
            if let Ok(rd) = std::fs::read_dir(&d) {
                for e in rd.flatten() {
                    if std::fs::remove_dir_all(e.path()).is_ok() || std::fs::remove_file(e.path()).is_ok() {
                        removed += 1;
                    }
                }
            }
            log_line(&root, &format!("[cache] 清理缓存 {}（删除 {} 项）", d.display(), removed));
            refresh_cache_ui(&ui, &root, &settings_store);
            ui.set_settings_msg(i18n::tx(&(format!("已清理下载缓存（{} 项）", removed))).into());
            ui.set_status_text(i18n::tx(&(format!("已清理下载缓存（{} 项）：{}", removed, d.display()))).into());
        });
    }

    // 回调：导出离线包 / 导入离线包（先弹文件夹选择，再在后台线程做校验与拷贝）
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let rules = rules.clone();
        let settings_store = settings_store.clone();
        ui.on_export_offline(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                ui.set_status_text(i18n::tx(&("有任务在执行，请稍候")).into());
                return;
            }
            let set_check = settings_store.lock().unwrap().clone();
            let base_check = settings::downloads_dir(&root, &set_check);
            if cache_rows(&root, &base_check).is_empty() {
                ui.set_status_text(i18n::tx(&("下载缓存为空：先安装一个 A 级组件下载官方安装包，再导出离线包")).into());
                refresh_cache_ui(&ui, &root, &settings_store);
                return;
            }
            ui.set_busy(true);
            ui.set_busy_text(i18n::tx(&("请选择导出离线包的文件夹…")).into());
            let ui_weak = ui_weak.clone();
            let root = root.clone();
            let rules = rules.clone();
            let set_snapshot = settings_store.lock().unwrap().clone();
            std::thread::spawn(move || {
                let res = match util::pick_folder("选择导出离线包的文件夹（会生成 manifest.json 和各组件子目录）") {
                    Some(dir) => offline::export_offline(&root, &rules, &set_snapshot, Path::new(&dir)),
                    None => Err("已取消导出离线包".to_string()),
                };
                let (msg, ok) = match res {
                    Ok(m) => (m, true),
                    Err(e) => (e, false),
                };
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    ui.set_busy(false);
                    ui.set_busy_text(i18n::tx(&("")).into());
                    ui.set_status_text(i18n::tx(&(msg.clone())).into());
                    if !ok {
                        log_line(&resolve_root(), &format!("[offline] 导出未完成：{}", msg));
                    }
                });
            });
        });
    }
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let rules = rules.clone();
        let settings_store = settings_store.clone();
        ui.on_import_offline(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() {
                ui.set_status_text(i18n::tx(&("有任务在执行，请稍候")).into());
                return;
            }
            ui.set_busy(true);
            ui.set_busy_text(i18n::tx(&("请选择离线包所在文件夹…")).into());
            let ui_weak = ui_weak.clone();
            let root = root.clone();
            let rules = rules.clone();
            let set_snapshot = settings_store.lock().unwrap().clone();
            std::thread::spawn(move || {
                let res = match util::pick_folder("选择离线包所在文件夹（里面应有 manifest.json）") {
                    Some(dir) => offline::import_offline(&root, &rules, &set_snapshot, Path::new(&dir)),
                    None => Err("已取消导入离线包".to_string()),
                };
                let (msg, ok) = match res {
                    Ok(m) => (m, true),
                    Err(e) => (e, false),
                };
                let root3 = root.clone();
                let st_fin = set_snapshot.clone();
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    ui.set_busy(false);
                    ui.set_busy_text(i18n::tx(&("")).into());
                    ui.set_status_text(i18n::tx(&(msg.clone())).into());
                    if ok {
                        let base = settings::downloads_dir(&root3, &st_fin);
                        ui.set_cache_rows(ModelRc::new(VecModel::from(cache_rows(&root3, &base))));
                        let mb = util::dir_size_mb(&base);
                        ui.set_cache_size_text(i18n::tx(&(format!("下载缓存占用 {:.1} MB", mb))).into());
                    }
                });
            });
        });
    }

    // 回调：软件诊断（选择 exe → 只读分析依赖）
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_pick_diag(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                ui.set_status_text(i18n::tx(&("有任务在执行，请稍候再诊断")).into());
                return;
            }
            ui.set_busy(true);
            ui.set_diag_app_open(false);
            ui.set_busy_text(i18n::tx(&("请选择要诊断的程序…")).into());
            ui.set_diag_msg(i18n::tx(&("请选择要诊断的程序…")).into());
            ui.set_status_text(i18n::tx(&("软件诊断：请选择要分析的 exe / dll…")).into());
            let ui_weak = ui_weak.clone();
            let st = state.clone();
            std::thread::spawn(move || {
                let res = match util::pick_exe_file("选择要诊断的程序（通常是打不开的那个 exe）") {
                    Some(p) => diag::analyze(Path::new(&p)),
                    None => Err("已取消选择".to_string()),
                };
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    ui.set_busy(false);
                    ui.set_busy_text(i18n::tx(&("")).into());
                    match res {
                        Ok(r) => {
                            let items = st.lock().unwrap().items.clone();
                            let rules_now = Rules::load(&resolve_root());
                            apply_diag_result(&ui, &r, &items, &rules_now);
                            log_line(&resolve_root(), &format!("[diag] 分析 {}：{}", r.path, r.summary));
                            ui.set_diag_msg(i18n::tx(&("")).into());
                            ui.set_status_text(i18n::tx(&(format!("软件诊断完成：{}", r.summary))).into());
                        }
                        Err(e) => {
                            ui.set_diag_msg(i18n::tx(&(e.clone())).into());
                            ui.set_status_text(i18n::tx(&(format!("软件诊断：{}", e))).into());
                        }
                    }
                });
            });
        });
    }

    // 回调：清空软件诊断结果
    {
        let ui_weak = ui.as_weak();
        ui.on_clear_diag(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_diag_has_result(false);
                ui.set_diag_file("".into());
                ui.set_diag_meta(i18n::tx(&("")).into());
                ui.set_diag_path("".into());
                ui.set_diag_summary(i18n::tx(&("")).into());
                ui.set_diag_advice(i18n::tx(&("")).into());
                ui.set_diag_msg(i18n::tx(&("")).into());
                ui.set_diag_rows(ModelRc::new(VecModel::from(tx_diag_rows(Vec::<DiagRow>::new()))));
                ui.set_diag_needs(ModelRc::new(VecModel::from(tx_diag_needs(Vec::<DiagNeed>::new()))));
                ui.set_status_text(i18n::tx(&("已清空软件诊断结果")).into());
            }
        });
    }

    // 回调：从诊断结果定位到对应组件详情
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_diag_open_item(move |id| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let id = id.to_string();
            let items = state.lock().unwrap().items.clone();
            if let Some(idx) = items.iter().position(|i| i.id == id) {
                let name = items[idx].name.clone();
                fill_detail(&ui, idx, &items, &rules);
                ui.set_status_text(i18n::tx(&(format!("已打开对应组件详情：{}", name))).into());
            } else {
                ui.set_status_text(i18n::tx(&("当前扫描结果里没有这个组件条目，请先重新扫描")).into());
            }
        });
    }

    // 回调：打开「已安装软件选择」弹窗
    {
        let ui_weak = ui.as_weak();
        let diag_apps = diag_apps.clone();
        ui.on_open_diag_apps(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                ui.set_status_text(i18n::tx(&("有任务在执行，请稍候再选软件")).into());
                return;
            }
            ui.set_diag_app_query("".into());
            ui.set_diag_app_msg(i18n::tx(&("正在读取本机已安装软件…")).into());
            ui.set_diag_app_rows(ModelRc::new(VecModel::from(Vec::<AppRow>::new())));
            ui.set_diag_app_open(true);
            let ui_weak = ui_weak.clone();
            let diag_apps = diag_apps.clone();
            std::thread::spawn(move || {
                let apps = util::list_installed_apps();
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    *diag_apps.lock().unwrap() = apps.clone();
                    fill_diag_apps(&ui, &apps, &ui.get_diag_app_query());
                    log_line(&resolve_root(), &format!("[diag] 读取已安装软件 {} 个", apps.len()));
                });
            });
        });
    }

    // 回调：关闭「已安装软件选择」弹窗
    {
        let ui_weak = ui.as_weak();
        ui.on_close_diag_apps(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_diag_app_open(false);
            }
        });
    }

    // 回调：已安装软件弹窗搜索框变化
    {
        let ui_weak = ui.as_weak();
        let diag_apps = diag_apps.clone();
        ui.on_diag_app_query_changed(move |q| {
            let Some(ui) = ui_weak.upgrade() else { return };
            let apps = diag_apps.lock().unwrap().clone();
            fill_diag_apps(&ui, &apps, &q);
        });
    }

    // 回调：从已安装软件里选一项 → 分析它的主程序 exe
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let diag_apps = diag_apps.clone();
        ui.on_pick_installed_app(move |idx| {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                ui.set_status_text(i18n::tx(&("有任务在执行，请稍候再诊断")).into());
                return;
            }
            let picked = diag_apps.lock().unwrap().get(idx.max(0) as usize).cloned();
            let Some(app) = picked else {
                ui.set_diag_app_msg(i18n::tx(&("没有找到这个软件，请重新打开列表")).into());
                return;
            };
            ui.set_diag_app_open(false);
            ui.set_busy(true);
            ui.set_busy_text(i18n::tx(&(format!("正在分析 {} 的依赖…", app.name))).into());
            ui.set_diag_msg(i18n::tx(&(format!("正在分析：{}（{}）…", app.name, app.path))).into());
            ui.set_status_text(i18n::tx(&(format!("软件诊断：正在分析 {}…", app.name))).into());
            let ui_weak = ui_weak.clone();
            let st = state.clone();
            std::thread::spawn(move || {
                let res = diag::analyze(Path::new(&app.path));
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    ui.set_busy(false);
                    ui.set_busy_text(i18n::tx(&("")).into());
                    match res {
                        Ok(r) => {
                            let items = st.lock().unwrap().items.clone();
                            let rules_now = Rules::load(&resolve_root());
                            apply_diag_result(&ui, &r, &items, &rules_now);
                            log_line(&resolve_root(), &format!("[diag] 已安装软件分析 {}（{}）：{}", app.name, r.path, r.summary));
                            ui.set_diag_msg(i18n::tx(&("")).into());
                            ui.set_status_text(i18n::tx(&(format!("软件诊断完成：{} — {}", app.name, r.summary))).into());
                        }
                        Err(e) => {
                            ui.set_diag_msg(i18n::tx(&(e.clone())).into());
                            ui.set_status_text(i18n::tx(&(format!("软件诊断：{}", e))).into());
                        }
                    }
                });
            });
        });
    }

    // 回调：清空安装队列面板记录
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_clear_queue(move || {
            if let Some(ui) = ui_weak.upgrade() {
                if ui.get_busy() {
                    return;
                }
                state.lock().unwrap().last_failed.clear();
                ui.set_queue_retry_count(0);
                ui.set_queue_retry_label(i18n::tx(&("")).into());
                ui.set_queue_rows(ModelRc::new(VecModel::from(tx_queue_rows(Vec::<QueueRow>::new()))));
                ui.set_queue_headline(i18n::tx(&("")).into());
            }
        });
    }

    // 回调：保存偏好设置（下载目录 / 缓存上限 / 代理）
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let settings_store = settings_store.clone();
        ui.on_save_settings(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                ui.set_settings_msg(i18n::tx(&("有任务在执行，请稍候再保存")).into());
                return;
            }
            let dir = match settings::normalize_download_dir(&ui.get_settings_dir_input()) {
                Ok(v) => v,
                Err(e) => {
                    ui.set_settings_msg(i18n::tx(&(e.clone())).into());
                    ui.set_status_text(i18n::tx(&(format!("设置未保存：{}", e))).into());
                    return;
                }
            };
            let limit = match settings::validate_limit(&ui.get_settings_limit_input()) {
                Ok(v) => v,
                Err(e) => {
                    ui.set_settings_msg(i18n::tx(&(e.clone())).into());
                    ui.set_status_text(i18n::tx(&(format!("设置未保存：{}", e))).into());
                    return;
                }
            };
            let proxy = match settings::validate_proxy(&ui.get_settings_proxy_input()) {
                Ok(v) => v,
                Err(e) => {
                    ui.set_settings_msg(i18n::tx(&(e.clone())).into());
                    ui.set_status_text(i18n::tx(&(format!("设置未保存：{}", e))).into());
                    return;
                }
            };
            let pinned_ids = settings_store.lock().unwrap().pinned_ids.clone();
            let ns = Settings { download_dir: dir, cache_limit_mb: limit, proxy, pinned_ids };
            if let Err(e) = settings::save(&root, &ns) {
                ui.set_settings_msg(i18n::tx(&(e.clone())).into());
                ui.set_status_text(i18n::tx(&(format!("设置未保存：{}", e))).into());
                return;
            }
            *settings_store.lock().unwrap() = ns.clone();
            sync_settings_inputs(&ui, &ns, &root);
            let (removed, _) = settings::enforce_cache_limit(&root, &ns);
            refresh_cache_ui(&ui, &root, &settings_store);
            let base = settings::downloads_dir(&root, &ns);
            log_line(
                &root,
                &format!("[settings] 保存：下载目录={} 缓存上限={} 代理={}", base.display(), ns.limit_summary(), ns.proxy_summary()),
            );
            let msg = if removed > 0 {
                format!("已保存设置（按新上限清理了 {} 个最旧缓存文件）", removed)
            } else {
                "已保存设置".to_string()
            };
            ui.set_settings_msg(i18n::tx(&(msg.clone())).into());
            ui.set_status_text(i18n::tx(&(format!("{}：缓存目录 {} · 上限 {} · 代理 {}", msg, base.display(), ns.limit_summary(), ns.proxy_summary()))).into());
        });
    }

    // 回调：恢复默认偏好设置
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let settings_store = settings_store.clone();
        let state = state.clone();
        let rules = rules.clone();
        ui.on_reset_settings(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() {
                ui.set_settings_msg(i18n::tx(&("有任务在执行，请稍候再恢复默认")).into());
                return;
            }
            let ns = Settings::default();
            if let Err(e) = settings::save(&root, &ns) {
                ui.set_settings_msg(i18n::tx(&(e.clone())).into());
                ui.set_status_text(i18n::tx(&(format!("恢复默认失败：{}", e))).into());
                return;
            }
            *settings_store.lock().unwrap() = ns.clone();
            sync_settings_inputs(&ui, &ns, &root);
            refresh_cache_ui(&ui, &root, &settings_store);
            let has_items = {
                let mut s = state.lock().unwrap();
                let has = !s.items.is_empty();
                if has {
                    for it in s.items.iter_mut() {
                        it.pinned = false;
                    }
                    s.selected.clear();
                }
                has
            };
            if has_items {
                refresh_after_items_changed(&ui, &state, &rules);
            }
            log_line(&root, "[settings] 已恢复默认设置（下载目录=data\\downloads，缓存上限=2048 MB，代理=跟随系统，已清除忽略更新列表）");
            ui.set_settings_msg(i18n::tx(&("已恢复默认设置")).into());
            ui.set_status_text(i18n::tx(&("已恢复默认设置：缓存目录 data\\downloads · 上限 2048 MB · 代理跟随系统")).into());
        });
    }

    // 回调：检查规则库更新（从内置官方更新源拉取 → 验签 → 逐条列出，不自动应用）
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let pending = pending_rule_update.clone();
        let settings_store = settings_store.clone();
        ui.on_check_rule_online(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() || ui.get_rules_busy() {
                ui.set_rules_msg(i18n::tx(&("有任务在执行，请稍候再检查")).into());
                return;
            }
            let url = rule_update::DEFAULT_RULE_FEED_URL.to_string();
            let ns = settings_store.lock().unwrap().clone();
            let proxy = settings::effective_proxy(&ns);
            ui.set_rules_busy(true);
            ui.set_rules_msg(i18n::tx(&("正在连接更新源并校验签名…")).into());
            ui.set_status_text(i18n::tx(&("规则库在线检查：正在获取更新包…")).into());
            let ui_weak = ui_weak.clone();
            let root = root.clone();
            let pending = pending.clone();
            std::thread::spawn(move || {
                let res = match rule_update::fetch_feed(&url, proxy.as_deref()) {
                    Ok(bytes) => {
                        let cur = Rules::load(&root);
                        match rule_update::verify_and_prepare(&cur, &bytes) {
                            Ok(u) => {
                                log_line(
                                    &root,
                                    &format!(
                                        "[rules] 在线更新源校验通过：{} → {}（变更 {} 新增 {} 移除 {}，来源 {}）",
                                        u.preview.old_version, u.preview.new_version, u.preview.changed.len(), u.preview.added.len(), u.preview.removed.len(), url
                                    ),
                                );
                                Ok(u)
                            }
                            Err(e) => {
                                log_line(&root, &format!("[rules] 在线更新包被拒绝（{}）：{}", url, e));
                                Err(e)
                            }
                        }
                    }
                    Err(e) => {
                        log_line(&root, &format!("[rules] 在线检查失败（{}）：{}", url, e));
                        Err(e)
                    }
                };
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    ui.set_rules_busy(false);
                    match res {
                        Ok(u) => {
                            let cur = Rules::load(&root);
                            let items = rule_update::diff_items(&cur, &u.new_rules);
                            let no_change = items.is_empty() && u.preview.new_version == u.preview.old_version && u.preview.domain_notes.is_empty();
                            if no_change {
                                *pending.lock().unwrap() = None;
                                ui.set_rules_has_updates(false);
                                ui.set_rules_update_rows(ModelRc::new(VecModel::from(Vec::<RuleUpdateRow>::new())));
                                ui.set_rules_preview_title(i18n::tx(&("")).into());
                                ui.set_rules_preview_text(i18n::tx(&("")).into());
                                let msg = format!("当前已是最新规则库 v{}", u.preview.old_version);
                                ui.set_rules_msg(i18n::tx(&(msg.clone())).into());
                                ui.set_status_text(i18n::tx(&(format!("规则库检查完成：{}", msg))).into());
                            } else {
                                *pending.lock().unwrap() = Some(u.clone());
                                apply_rule_preview_ui(&ui, &cur, &u);
                                let count = if items.is_empty() && u.preview.new_version != u.preview.old_version {
                                    1
                                } else {
                                    items.len()
                                };
                                ui.set_rules_msg(i18n::tx(&(format!("发现 {} 条可更新项，可逐条更新或一键更新", count))).into());
                                ui.set_status_text(i18n::tx(&(format!("发现规则库新版本：v{} → v{}（{} 条可更新）", u.preview.old_version, u.preview.new_version, count))).into());
                            }
                        }
                        Err(e) => {
                            ui.set_rules_has_updates(false);
                            ui.set_rules_update_rows(ModelRc::new(VecModel::from(Vec::<RuleUpdateRow>::new())));
                            *pending.lock().unwrap() = None;
                            ui.set_rules_msg(i18n::tx(&(e.clone())).into());
                            ui.set_status_text(i18n::tx(&(format!("规则库检查未完成：{}", e))).into());
                        }
                    }
                });
            });
        });
    }

    // 回调：官方源健康自检（规则校验 + 实时源解析 + A 级下载源巡检，全部只读）
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let settings_store = settings_store.clone();
        ui.on_check_download_sources(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() || ui.get_rules_busy() {
                ui.set_rules_msg(i18n::tx(&("有任务在执行，请稍候再自检")).into());
                return;
            }
            let rules = Rules::load(&root);
            let ns = settings_store.lock().unwrap().clone();
            let proxy = settings::effective_proxy(&ns);
            ui.set_rules_busy(true);
            ui.set_rules_msg(i18n::tx(&("正在自检规则库、实时源解析与 A 级下载源…")).into());
            ui.set_status_text(i18n::tx(&("官方源自检：正在校验规则库并探测实时源与下载地址…")).into());
            let ui_weak = ui_weak.clone();
            let root = root.clone();
            std::thread::spawn(move || {
                let validation = rule_update::validate_current(&rules);
                let providers = live_check::probe_providers(&rules, proxy.as_deref());
                let out = source_check::check(&rules, proxy.as_deref());
                let prov_ok = providers.iter().filter(|p| p.ok).count();
                let prov_skip = providers.iter().filter(|p| p.skipped).count();
                let prov_checked = providers.len().saturating_sub(prov_skip);
                for p in &providers {
                    log_line(&root, &format!("[self-check] 实时源 {}：{}", p.label, p.detail));
                }
                match &validation {
                    Ok(()) => log_line(&root, "[self-check] 规则库校验通过"),
                    Err(e) => log_line(&root, &format!("[self-check] 规则库校验失败：{}", e)),
                }
                for r in &out.rows {
                    log_line(&root, &format!("[source-check] {} {}：{}", r.id, r.name, r.detail));
                }
                let mut summary = format!(
                    "规则库校验{} · 实时源解析 {}/{} 正常{} · A 级直链 {} 项可用 {} 异常 {} · 跳过 {}（winget / DISM 无固定直链）",
                    if validation.is_ok() { "通过" } else { "异常" },
                    prov_ok,
                    prov_checked,
                    if prov_skip > 0 { format!(" · 跳过 {}（官方无实时接口，按规则库兜底）", prov_skip) } else { String::new() },
                    out.direct_total,
                    out.ok_count,
                    out.fail_count,
                    out.skipped_count
                );
                if let Some(p) = &out.used_proxy {
                    summary.push_str(&format!(" · 代理 {}", p));
                }
                log_line(&root, &format!("[self-check] 汇总：{}", summary));
                let mut rows: Vec<SourceCheckRow> = Vec::new();
                if let Err(e) = &validation {
                    rows.push(SourceCheckRow {
                        title: "规则库自检".into(),
                        detail: format!("异常：{}", e).into(),
                        tone: 2,
                    });
                }
                for p in &providers {
                    rows.push(SourceCheckRow {
                        title: format!("实时源 · {}", p.label).into(),
                        detail: p.detail.clone().into(),
                        tone: if p.ok { 3 } else if p.skipped { 1 } else { 2 },
                    });
                }
                for r in &out.rows {
                    rows.push(SourceCheckRow {
                        title: r.name.clone().into(),
                        detail: r.detail.clone().into(),
                        tone: r.tone,
                    });
                }
                let brief = format!(
                    "官方源自检完成：规则库{}，实时源 {}/{} 正常{}，直链 {}/{} 可用",
                    if validation.is_ok() { "通过" } else { "异常" },
                    prov_ok,
                    prov_checked,
                    if prov_skip > 0 { format!("（另有 {} 项官方无实时接口）", prov_skip) } else { String::new() },
                    out.ok_count,
                    out.direct_total
                );
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    ui.set_rules_busy(false);
                    ui.set_source_summary(i18n::tx(&(summary.clone())).into());
                    ui.set_source_rows(ModelRc::new(VecModel::from(rows)));
                    ui.set_source_open(true);
                    ui.set_rules_msg(i18n::tx(&(brief.clone())).into());
                    ui.set_status_text(i18n::tx(&(brief)).into());
                });
            });
        });
        let ui_weak_close = ui.as_weak();
        ui.on_close_source_check(move || {
            if let Some(ui) = ui_weak_close.upgrade() {
                ui.set_source_open(false);
            }
        });
    }

    // 回调：确认应用规则库更新（备份旧规则 → 原子写入新规则）
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let pending = pending_rule_update.clone();
        ui.on_apply_rule_update(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() || ui.get_rules_busy() {
                ui.set_rules_msg(i18n::tx(&("有任务在执行，请稍候再应用")).into());
                return;
            }
            let taken = pending.lock().unwrap().take();
            let Some(u) = taken else {
                ui.set_rules_msg(i18n::tx(&("没有待应用的规则更新")).into());
                return;
            };
            let cur = Rules::load(&root);
            match rule_update::apply_verified(&root, &cur, &u) {
                Ok(backup) => {
                    let info = rule_info_text(&u.new_rules);
                    ui.set_rules_info(i18n::tx(&(info)).into());
                    ui.set_rules_has_updates(false);
                    ui.set_rules_update_rows(ModelRc::new(VecModel::from(Vec::<RuleUpdateRow>::new())));
                    ui.set_rules_preview_title(i18n::tx(&("")).into());
                    ui.set_rules_preview_text(i18n::tx(&("")).into());
                    let msg = format!("已应用规则库 v{}（旧规则已备份，重启程序后生效）", u.new_rules.rules_version);
                    ui.set_rules_msg(i18n::tx(&(msg.clone())).into());
                    ui.set_status_text(i18n::tx(&(msg)).into());
                    log_line(
                        &root,
                        &format!("[rules] 已应用规则库 v{}（旧 v{}，备份 {}）", u.new_rules.rules_version, u.preview.old_version, backup),
                    );
                }
                Err(e) => {
                    log_line(&root, &format!("[rules] 应用更新失败：{}", e));
                    ui.set_rules_msg(i18n::tx(&(format!("应用失败：{}", e))).into());
                    ui.set_status_text(i18n::tx(&(format!("规则库更新失败：{}", e))).into());
                }
            }
        });
    }

    // 回调：逐条应用选中的规则更新
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let pending = pending_rule_update.clone();
        ui.on_apply_rule_item(move |item_id| {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() || ui.get_rules_busy() {
                ui.set_rules_msg(i18n::tx(&("有任务在执行，请稍候再更新")).into());
                return;
            }
            let u = match pending.lock().unwrap().clone() {
                Some(v) => v,
                None => {
                    ui.set_rules_msg(i18n::tx(&("没有待更新的规则项")).into());
                    return;
                }
            };
            let cur = Rules::load(&root);
            match rule_update::apply_item(&root, &cur, &u, item_id.as_str()) {
                Ok((merged, remaining)) => {
                    ui.set_rules_info(i18n::tx(&(rule_info_text(&merged))).into());
                    if remaining == 0 {
                        *pending.lock().unwrap() = None;
                        ui.set_rules_has_updates(false);
                        ui.set_rules_update_rows(ModelRc::new(VecModel::from(Vec::<RuleUpdateRow>::new())));
                        ui.set_rules_preview_title(i18n::tx(&("")).into());
                        ui.set_rules_preview_text(i18n::tx(&("")).into());
                        let msg = format!("已应用全部规则更新 v{}（旧规则已备份，重启程序后生效）", merged.rules_version);
                        ui.set_rules_msg(i18n::tx(&(msg.clone())).into());
                        ui.set_status_text(i18n::tx(&(msg)).into());
                        log_line(&root, &format!("[rules] 已逐条应用完成，规则库 v{}", merged.rules_version));
                    } else {
                        apply_rule_preview_ui(&ui, &merged, &u);
                        let msg = format!("已更新该条规则，剩余 {} 项待更新（重启程序后生效）", remaining);
                        ui.set_rules_msg(i18n::tx(&(msg.clone())).into());
                        ui.set_status_text(i18n::tx(&(msg)).into());
                        log_line(&root, &format!("[rules] 已单独应用规则项 {}，剩余 {} 项", item_id, remaining));
                    }
                }
                Err(e) => {
                    log_line(&root, &format!("[rules] 单条规则更新失败（{}）：{}", item_id, e));
                    ui.set_rules_msg(i18n::tx(&(format!("更新失败：{}", e))).into());
                    ui.set_status_text(i18n::tx(&(format!("规则库单条更新失败：{}", e))).into());
                }
            }
        });
    }

    // 回调：手动检查程序更新（GitHub Release，不后台检查）
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let settings_store = settings_store.clone();
        let latest_store = latest_app_update.clone();
        ui.on_check_app_update(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() || ui.get_app_update_busy() {
                return;
            }
            let proxy = settings::effective_proxy(&settings_store.lock().unwrap().clone());
            ui.set_app_update_busy(true);
            ui.set_app_update_available(false);
            ui.set_app_update_version_text(i18n::tx(&("正在检查程序更新…")).into());
            let ui_weak = ui_weak.clone();
            let root = root.clone();
            let latest_store = latest_store.clone();
            std::thread::spawn(move || {
                let res = app_update::check_latest(proxy.as_deref());
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    ui.set_app_update_busy(false);
                    match res {
                        Ok(info) => {
                            let cur = app_update::current_version();
                            let newer = app_update::is_newer(&info.version, cur);
                            if newer {
                                *latest_store.lock().unwrap() = Some(info.clone());
                                ui.set_app_update_available(true);
                                ui.set_app_update_version_text(i18n::tx(&(format!("最新版本 v{}（当前 v{}）", info.version, cur))).into());
                                ui.set_status_text(i18n::tx(&(format!("发现程序新版本：v{}（当前 v{}）", info.version, cur))).into());
                                log_line(&root, &format!("[app-update] 发现新版本 v{}（当前 v{}）", info.version, cur));
                            } else {
                                *latest_store.lock().unwrap() = Some(info.clone());
                                ui.set_app_update_available(false);
                                ui.set_app_update_version_text(i18n::tx(&(format!("当前已是最新版本 v{}", cur))).into());
                                ui.set_status_text(i18n::tx(&(format!("程序更新检查：当前已是最新版本 v{}", cur))).into());
                                log_line(&root, &format!("[app-update] 当前已是最新版本 v{}（远端 v{}）", cur, info.version));
                            }
                        }
                        Err(e) => {
                            ui.set_app_update_available(false);
                            ui.set_app_update_version_text(i18n::tx(&(format!("检查失败：{}", e))).into());
                            ui.set_status_text(i18n::tx(&(format!("程序更新检查失败：{}", e))).into());
                            log_line(&root, &format!("[app-update] 检查失败：{}", e));
                        }
                    }
                });
            });
        });
    }

    // 回调：下载、校验并自动覆盖更新程序
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let settings_store = settings_store.clone();
        let latest_store = latest_app_update.clone();
        ui.on_apply_app_update(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() || ui.get_scanning() || ui.get_app_update_busy() {
                return;
            }
            let info = match latest_store.lock().unwrap().clone() {
                Some(v) if app_update::is_newer(&v.version, app_update::current_version()) => v,
                _ => {
                    ui.set_app_update_version_text(i18n::tx(&("请先点击「检查更新」")).into());
                    return;
                }
            };
            let proxy = settings::effective_proxy(&settings_store.lock().unwrap().clone());
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|x| x.to_path_buf()))
                .unwrap_or_else(|| root.clone());
            ui.set_app_update_busy(true);
            ui.set_app_update_version_text(i18n::tx(&(format!("正在下载并校验 v{} 安装包…", info.version))).into());
            let ui_weak = ui_weak.clone();
            let root = root.clone();
            let info_for_log = info.clone();
            std::thread::spawn(move || {
                let res = app_update::download_and_verify(&info, proxy.as_deref())
                    .and_then(|installer| app_update::launch_update(&exe_dir, &installer).map(|script| (script, installer)));
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    match res {
                        Ok((_script, _installer)) => {
                            ui.set_app_update_busy(false);
                            ui.set_app_update_available(false);
                            ui.set_app_update_version_text(i18n::tx(&(format!("校验通过，正在退出并安装 v{}…", info_for_log.version))).into());
                            ui.set_status_text(i18n::tx(&(format!("正在安装程序更新 v{}，完成后自动重新启动…", info_for_log.version))).into());
                            log_line(&root, &format!("[app-update] 安装包校验通过，启动覆盖安装 v{}", info_for_log.version));
                            std::thread::spawn(|| {
                                std::thread::sleep(Duration::from_millis(700));
                                std::process::exit(0);
                            });
                        }
                        Err(e) => {
                            ui.set_app_update_busy(false);
                            ui.set_app_update_available(true);
                            ui.set_app_update_version_text(i18n::tx(&(format!("更新失败：{}", e))).into());
                            ui.set_status_text(i18n::tx(&(format!("程序更新失败：{}", e))).into());
                            log_line(&root, &format!("[app-update] 更新失败：{}", e));
                        }
                    }
                });
            });
        });
    }

    ui.show()?;

    // 调试用环境变量（界面验收截图用，不影响正常使用）
    if let Ok(p) = std::env::var("REA_DEMO_RULE_PKG") {
        if let Ok(bytes) = std::fs::read(p.trim().trim_matches('"')) {
            let cur = Rules::load(&root);
            match rule_update::verify_and_prepare(&cur, &bytes) {
                Ok(u) => {
                    *pending_rule_update.lock().unwrap() = Some(u.clone());
                    apply_rule_preview_ui(&ui, &cur, &u);
                    ui.set_rules_msg(i18n::tx(&("发现可更新规则项，可逐条更新或一键更新")).into());
                }
                Err(e) => {
                    ui.set_rules_msg(i18n::tx(&(e.clone())).into());
                    ui.set_status_text(i18n::tx(&(format!("规则库更新未应用：{}", e))).into());
                }
            }
        }
    }
    if let Ok(p) = std::env::var("REA_START_PAGE") {
        if let Ok(n) = p.trim().parse::<i32>() {
            if n == 1 {
                let cat = std::env::var("REA_START_CAT").ok().and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(1);
                let filter = std::env::var("REA_START_FILTER").ok().and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(0);
                {
                    let mut s = state.lock().unwrap();
                    s.current_cat = cat;
                    s.filter = filter;
                }
                ui.set_filter(filter);
                ui.set_current_cat(cat);
                if cat == 0 {
                    ui.set_cat_title(i18n::tx(if filter == 5 { "常用推荐 · 待补项（跨七大类）" } else if filter == 1 { "全部缺失项（跨七大类）" } else { "全部组件（跨七大类）" }).into());
                    ui.set_cat_desc(i18n::tx(&("全局扫描汇总：把七个分类里的条目放在一起看，按状态筛选；常用推荐、按需、仅特定软件需要三档见每行标签")).into());
                } else {
                    let c = cat_def(cat);
                    ui.set_cat_title(i18n::tx(&(c.name)).into());
                    ui.set_cat_desc(i18n::tx(&(c.desc)).into());
                }
                ui.set_page(1);
            } else if n >= 2 {
                ui.set_page(n);
                if let Ok(v) = std::env::var("REA_DEMO_SCROLL_Y") {
                    if let Ok(y) = v.trim().parse::<f32>() {
                        ui.set_settings_scroll_y(y);
                    }
                }
            }
        }
    }

    if let Ok(q) = std::env::var("REA_DEMO_SEARCH") {
        let q = q.trim().to_string();
        if !q.is_empty() {
            {
                let mut s = state.lock().unwrap();
                s.current_cat = 0;
                s.filter = 0;
                s.query = q.clone();
            }
            ui.set_search_query(q.into());
            ui.set_current_cat(0);
            ui.set_filter(0);
            ui.set_page(1);
            let cur = Rules::load(&root);
            refresh_rows(&ui, &state, &cur);
        }
    }

    // 让主窗口接受从资源管理器拖入的 exe / dll（软件诊断页）
    // 注意：窗口句柄要等事件循环跑起来才可用，所以放到启动后的定时器里做
    {
        let ui_weak = ui.as_weak();
        let st = state.clone();
        let root_t = root.clone();
        slint::Timer::single_shot(Duration::from_millis(250), move || {
            use raw_window_handle::RawWindowHandle;
            let Some(ui) = ui_weak.upgrade() else { return };
            let wh = ui.window().window_handle();
            let Ok(raw) = raw_window_handle::HasWindowHandle::window_handle(&wh) else {
                log_line(&root_t, "[diag] 文件拖入支持：未获取到窗口句柄");
                return;
            };
            let RawWindowHandle::Win32(h) = raw.as_raw() else {
                log_line(&root_t, "[diag] 文件拖入支持：非 Win32 窗口");
                return;
            };
            let hwnd = h.hwnd.get();
            let ui_weak_cb = ui.as_weak();
            let st_cb = st.clone();
            let ok = drop_target::install_file_drop(hwnd, move |path| {
                let ui_weak = ui_weak_cb.clone();
                let st = st_cb.clone();
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    let p = path.trim().trim_matches('"').to_string();
                    let lower = p.to_ascii_lowercase();
                    if !(lower.ends_with(".exe") || lower.ends_with(".dll")) {
                        ui.set_diag_msg(i18n::tx(&("只支持拖入 .exe 或 .dll 文件")).into());
                        ui.set_status_text(i18n::tx(&("软件诊断：请拖入 .exe 或 .dll 文件")).into());
                        return;
                    }
                    if ui.get_busy() || ui.get_scanning() {
                        ui.set_status_text(i18n::tx(&("有任务在执行，请稍候再诊断")).into());
                        return;
                    }
                    ui.set_busy(true);
                    ui.set_busy_text(i18n::tx(&("正在分析拖入的程序…")).into());
                    ui.set_diag_msg(i18n::tx(&("")).into());
                    ui.set_status_text(i18n::tx(&("软件诊断：正在只读分析拖入的程序…")).into());
                    let ui_weak2 = ui.as_weak();
                    let st2 = st.clone();
                    std::thread::spawn(move || {
                        let res = diag::analyze(Path::new(&p));
                        let _ = ui_weak2.upgrade_in_event_loop(move |ui| {
                            ui.set_busy(false);
                            ui.set_busy_text(i18n::tx(&("")).into());
                            match res {
                                Ok(r) => {
                                    let items = st2.lock().unwrap().items.clone();
                                    let rules_now = Rules::load(&resolve_root());
                                    apply_diag_result(&ui, &r, &items, &rules_now);
                                    log_line(&resolve_root(), &format!("[diag] 拖入分析 {}：{}", r.path, r.summary));
                                    ui.set_diag_msg(i18n::tx(&("")).into());
                                    ui.set_status_text(i18n::tx(&(format!("软件诊断完成：{}", r.summary))).into());
                                }
                                Err(e) => {
                                    ui.set_diag_msg(i18n::tx(&(e.clone())).into());
                                    ui.set_status_text(i18n::tx(&(format!("软件诊断：{}", e))).into());
                                }
                            }
                        });
                    });
                });
            });
            log_line(&root_t, &format!("[diag] 文件拖入支持：{}", if ok { "已启用" } else { "初始化失败（不影响选择文件诊断）" }));
            // 调试用：REA_DEMO_DROP=<exe 路径> 投递一条 WM_DROPFILES，模拟资源管理器拖入文件（界面验收用）
            if ok {
                if let Ok(p) = std::env::var("REA_DEMO_DROP") {
                    let path = p.trim().trim_matches('"').to_string();
                    slint::Timer::single_shot(Duration::from_millis(3400), move || {
                        let _ = drop_target::simulate_drop(hwnd, &path);
                    });
                }
            }
        });
    }

    // 调试用：REA_DEMO_OFFLINE_EXPORT=<目录> 启动时直接导出离线包；REA_DEMO_OFFLINE_IMPORT=<目录> 直接导入离线包
    if let Ok(dir) = std::env::var("REA_DEMO_OFFLINE_EXPORT") {
        let r = resolve_root();
        let s = settings::load(&r);
        match offline::export_offline(&r, &rules, &s, Path::new(dir.trim())) {
            Ok(m) => ui.set_status_text(i18n::tx(&(m)).into()),
            Err(e) => ui.set_status_text(i18n::tx(&(format!("导出失败：{}", e))).into()),
        }
    }
    if let Ok(dir) = std::env::var("REA_DEMO_OFFLINE_IMPORT") {
        let r = resolve_root();
        let s = settings::load(&r);
        match offline::import_offline(&r, &rules, &s, Path::new(dir.trim())) {
            Ok(m) => {
                ui.set_status_text(i18n::tx(&(m)).into());
                let base = settings::downloads_dir(&r, &s);
                ui.set_cache_rows(ModelRc::new(VecModel::from(cache_rows(&r, &base))));
                let mb = util::dir_size_mb(&base);
                ui.set_cache_size_text(i18n::tx(&(format!("下载缓存占用 {:.1} MB", mb))).into());
            }
            Err(e) => ui.set_status_text(i18n::tx(&(format!("导入失败：{}", e))).into()),
        }
    }

    // 启动后自动只读扫描一次
    let do_scan_start = do_scan.clone();
    slint::Timer::single_shot(Duration::from_millis(300), move || {
        do_scan_start();
    });

    // 关闭主窗口即退出程序；不再创建托盘图标
    slint::run_event_loop()?;
    log_line(&root, "程序退出");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_item(id: &str, cat: i32, status: Status, level: Level) -> Item {
        Item {
            id: id.to_string(),
            category: cat,
            name: id.to_string(),
            arch: "x64".to_string(),
            version: String::new(),
            status,
            basis: String::new(),
            path: String::new(),
            level,
            action: String::new(),
            latest: String::new(),
            latest_source: String::new(),
            pinned: false,
        }
    }

    #[test]
    fn exit_code_label_hides_rust_debug_output() {
        assert_eq!(exit_code_label(Some(-9)), "-9");
        assert_eq!(exit_code_label(Some(0)), "0");
        assert_eq!(exit_code_label(None), "—");
        assert!(!exit_code_label(Some(-9)).contains("Some"));
    }

    #[test]
    fn search_origin_is_restored_after_clearing() {
        let mut s = ScanState { current_cat: 3, filter: 4, ..Default::default() };
        s.apply_search("vc++", 1);
        assert_eq!(s.query, "vc++");
        assert_eq!((s.current_cat, s.filter), (0, 0), "搜索视图不保留原分类筛选");
        // 连续输入不覆盖最初的来源分类与筛选
        s.apply_search("vc++ x64", 1);
        assert_eq!((s.search_origin_cat, s.search_origin_filter), (3, 4));
        let (page, cat, filter) = s.clear_search();
        assert_eq!((page, cat, filter), (1, 3, 4));
        assert!(s.query.is_empty());
        assert_eq!((s.search_origin_page, s.search_origin_cat, s.search_origin_filter), (0, 0, 0));
        // 从设置页发起搜索，清空后应回设置页
        s.apply_search("cuda", 4);
        let (page, _, _) = s.clear_search();
        assert_eq!(page, 4);
    }

    #[test]
    fn pinned_outdated_item_is_treated_as_installed_and_not_selectable() {
        let rules = Rules::embedded();
        let mut it = test_item("vc2015_x64", 1, Status::Outdated, Level::A);
        assert!(rules.can_auto_install(&it.id), "测试前提：vc2015_x64 应为 A 级可自动安装项");
        assert!(is_selectable(&it, &rules));
        it.pinned = true;
        assert!(ignored_update(&it));
        assert_eq!(effective_status(&it), Status::Installed);
        assert!(!is_selectable(&it, &rules), "已忽略更新的条目不应参与批量勾选");
        let sel = std::collections::HashSet::new();
        let rows = build_rows(std::slice::from_ref(&it), &rules, 0, 0, &sel, "");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].status.as_str(), "已忽略更新");
        assert!(!rows[0].checkable);
        assert!(!item_in_view(&it, 0, 4, &rules, ""));
        assert!(item_in_view(&it, 0, 2, &rules, ""));
        let line = summary_line(std::slice::from_ref(&it));
        assert!(line.contains("已安装 1") && line.contains("可更新 0"), "统计应把忽略更新按已安装计：{}", line);
        // 恢复更新检查后重新变回可更新、可勾选
        it.pinned = false;
        assert_eq!(effective_status(&it), Status::Outdated);
        assert!(item_in_view(&it, 0, 4, &rules, ""));
        assert!(is_selectable(&it, &rules));
    }

    #[test]
    fn reinstall_only_for_supported_installed_components() {
        let rules = Rules::embedded();
        let vc = test_item("vc2015_x64", 0, Status::Installed, Level::A);
        assert!(can_reinstall(&vc, &rules));
        let mut outdated = vc.clone();
        outdated.status = Status::Outdated;
        assert!(!can_reinstall(&outdated, &rules));
        let missing = test_item("vc2015_x86", 0, Status::Missing, Level::A);
        assert!(!can_reinstall(&missing, &rules));
        let other = test_item("dotnet8_desktop", 1, Status::Installed, Level::A);
        assert!(!can_reinstall(&other, &rules));
    }

    #[test]
    fn rules_tier_distribution() {
        let r = Rules::embedded();
        let mut common = 0;
        let mut optional = 0;
        let mut specific = 0;
        for c in r.components.values() {
            match c.tier_key() {
                "common" => common += 1,
                "specific" => specific += 1,
                _ => optional += 1,
            }
        }
        assert_eq!(r.components.len(), 56);
        assert_eq!(common, 7);
        assert_eq!(optional, 20);
        assert_eq!(specific, 29);
        assert_eq!(r.rules_version, "1.0.3");
    }

    #[test]
    fn build_rows_global_and_tier_filters() {
        let r = Rules::embedded();
        let items = vec![
            test_item("vc2015_x64", 1, Status::Missing, Level::A),
            test_item("vc2013_x64", 1, Status::Missing, Level::B),
            test_item("vb6_runtime", 1, Status::Outdated, Level::B),
            test_item("netfx48", 2, Status::Installed, Level::A),
        ];
        let sel = std::collections::HashSet::new();
        let all = build_rows(&items, &r, 0, 0, &sel, "");
        assert_eq!(all.len(), 4, "全局分类应显示所有分类");
        assert_eq!(all[0].tier.as_str(), "常用");
        assert_eq!(all[1].tier.as_str(), "按需");
        assert_eq!(all[2].tier.as_str(), "特定");
        let missing = build_rows(&items, &r, 0, 1, &sel, "");
        assert_eq!(missing.len(), 2);
        let common_pending = build_rows(&items, &r, 0, 5, &sel, "");
        assert_eq!(common_pending.len(), 1);
        assert_eq!(common_pending[0].name.as_str(), "vc2015_x64");
        let common_all = build_rows(&items, &r, 0, 6, &sel, "");
        assert_eq!(common_all.len(), 2, "常用全部应包含常用档位所有状态");
        let cat2 = build_rows(&items, &r, 2, 0, &sel, "");
        assert_eq!(cat2.len(), 1);
    }

    #[test]
    fn publisher_word_match_avoids_substring_false_positive() {
        assert!(has_word_ci("Intel Corporation", "intel"));
        assert!(has_word_ci("NVIDIA", "nvidia"));
        assert!(has_word_ci("英伟达有限公司", "英伟达"), "中文无空格也应按整词命中");
        assert!(!has_word_ci("Artificial Intelligence Co., Ltd.", "intel"), "intel 不应命中 intelligence");
        assert!(!has_word_ci("Intel", "int"), "发行商不支持半截词模糊匹配");
        assert!(has_word_ci("Intel Corporation", "intel corporation"), "完整短语应命中");
    }

    #[test]
    fn build_rows_keyword_search_and_filters() {
        let r = Rules::embedded();
        let mut vc = test_item("vc2015_x64", 1, Status::Missing, Level::A);
        vc.name = "Visual C++ 2015-2022 Redistributable (x64)".into();
        let mut cuda = test_item("cuda_toolkit", 4, Status::Missing, Level::B);
        cuda.name = "NVIDIA CUDA Toolkit".into();
        let mut net = test_item("netfx48", 2, Status::Installed, Level::A);
        net.name = ".NET Framework 4.8".into();
        let items = vec![vc, cuda, net];
        let sel = std::collections::HashSet::new();
        assert_eq!(build_rows(&items, &r, 0, 0, &sel, "vc++").len(), 1, "按名称关键词匹配且不区分大小写");
        assert_eq!(build_rows(&items, &r, 0, 0, &sel, "vcredist").len(), 1, "常见简称可命中 Visual C++");
        assert_eq!(build_rows(&items, &r, 0, 0, &sel, "dotnet").len(), 1, "dotnet 简称可命中 .NET");
        assert_eq!(build_rows(&items, &r, 0, 0, &sel, "CUDA").len(), 1, "大写关键词也能命中");
        assert_eq!(build_rows(&items, &r, 0, 0, &sel, "framework 4.8").len(), 1, "空格分隔多个关键词需全部命中");
        assert_eq!(build_rows(&items, &r, 0, 0, &sel, "cuda 4.8").len(), 0, "多个关键词不能跨条目拼接命中");
        assert_eq!(build_rows(&items, &r, 0, 0, &sel, "不存在的关键词").len(), 0);
        assert_eq!(build_rows(&items, &r, 4, 0, &sel, "cuda").len(), 1, "搜索可叠加分类范围");
        assert_eq!(build_rows(&items, &r, 1, 0, &sel, "cuda").len(), 0, "分类外条目不命中");
        assert_eq!(build_rows(&items, &r, 0, 2, &sel, "framework").len(), 1, "搜索可叠加状态筛选");
    }

    #[test]
    fn python_install_url_follows_live_version_only_when_live() {
        let rules = Rules::embedded();
        let rule = rules.get("python3").unwrap();
        let mut item = test_item("python3", 2, Status::Outdated, Level::A);
        item.latest_source = "live".into();
        item.latest = "3.16.0".into();
        assert_eq!(
            effective_install_url(&item, rule).as_ref(),
            "https://www.python.org/ftp/python/3.16.0/python-3.16.0-amd64.exe"
        );
        item.latest_source = "fallback".into();
        assert_eq!(effective_install_url(&item, rule).as_ref(), rule.url.as_str());
    }
}