#![windows_subsystem = "windows"]
#![allow(clippy::needless_return)]

slint::include_modules!();

mod install;
mod model;
mod offline;
mod report;
mod rules;
mod scan;
mod util;

use chrono::Local;
use model::*;
use rules::Rules;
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

/// 程序根目录：优先 exe 所在目录（绿色便携），开发时回退到 cargo 工作目录
fn resolve_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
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

fn cache_rows(root: &Path) -> Vec<CacheRow> {
    let base = install::downloads_dir(root);
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&base) {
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
                        source: format!("data\\downloads\\{}\\{}", id_dir, f.file_name().to_string_lossy()).into(),
                    });
                }
            }
        }
    }
    out
}

fn summary_line(items: &[Item]) -> String {
    let installed = items.iter().filter(|i| i.status == Status::Installed).count();
    let missing = items.iter().filter(|i| i.status == Status::Missing).count();
    let outdated = items.iter().filter(|i| i.status == Status::Outdated).count();
    let unknown = items.iter().filter(|i| i.status == Status::Unknown).count();
    if items.is_empty() {
        "尚未扫描 · 点击右上角「扫描」开始只读检测".to_string()
    } else {
        format!("共 {} 项 · 已安装 {} · 缺失 {} · 可更新 {} · 未知 {}", items.len(), installed, missing, outdated, unknown)
    }
}

fn build_cat_cards(items: &[Item]) -> Vec<CatCard> {
    CATS.iter()
        .map(|c| {
            let list: Vec<&Item> = items.iter().filter(|i| i.category == c.id).collect();
            let installed = list.iter().filter(|i| i.status == Status::Installed).count() as i32;
            let missing = list.iter().filter(|i| i.status == Status::Missing).count() as i32;
            let unknown = list.iter().filter(|i| i.status == Status::Unknown).count() as i32;
            let outdated = list.iter().filter(|i| i.status == Status::Outdated).count() as i32;
            let miss_names: Vec<String> = list.iter().filter(|i| i.status == Status::Missing).map(|i| i.name.clone()).collect();
            let out_names: Vec<String> = list.iter().filter(|i| i.status == Status::Outdated).map(|i| i.name.clone()).collect();
            let summary = if list.is_empty() {
                "尚未扫描".to_string()
            } else if !miss_names.is_empty() {
                format!("缺失：{}", miss_names.iter().take(2).cloned().collect::<Vec<_>>().join("、"))
            } else if !out_names.is_empty() {
                format!("可更新：{}", out_names.iter().take(2).cloned().collect::<Vec<_>>().join("、"))
            } else if unknown > 0 {
                format!("无缺失；{} 项为只读/说明条目", unknown)
            } else {
                "全部正常".to_string()
            };
            let stat_strong = if list.is_empty() {
                "".to_string()
            } else if missing > 0 {
                format!("缺失 {}", missing)
            } else if outdated > 0 {
                format!("可更新 {}", outdated)
            } else {
                "无缺失".to_string()
            };
            let mut weak_parts: Vec<String> = vec![format!("已装 {}", installed)];
            if outdated > 0 && missing > 0 {
                weak_parts.push(format!("可更新 {}", outdated));
            }
            if unknown > 0 {
                weak_parts.push(format!("未知 {}", unknown));
            }
            let stat_weak = weak_parts.join(" · ");
            CatCard {
                id: c.id,
                code: c.code.into(),
                name: c.name.into(),
                desc: c.desc.into(),
                installed,
                missing,
                unknown,
                outdated,
                stat_strong: stat_strong.into(),
                stat_weak: stat_weak.into(),
                summary: summary.into(),
            }
        })
        .collect()
}

fn text_w(s: &str, font: f32) -> i32 {
    let mut w = 0.0f32;
    for ch in s.chars() {
        w += if (ch as u32) >= 0x2E80 { font } else { font * 0.58 };
    }
    w.ceil() as i32
}

fn build_rows(items: &[Item], cat: i32, filter: i32) -> Vec<ItemRow> {
    items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.category == cat)
        .filter(|(_, i)| match filter {
            1 => i.status == Status::Missing,
            2 => i.status == Status::Installed,
            3 => i.status == Status::Unknown,
            4 => i.status == Status::Outdated,
            _ => true,
        })
        .map(|(idx, i)| ItemRow {
            idx: idx as i32,
            name: i.name.clone().into(),
            arch: i.arch.clone().into(),
            arch_w: text_w(&i.arch, 11.0) + 18,
            version: if i.version.is_empty() { "—".to_string() } else { i.version.clone() }.into(),
            status: i.status.label().into(),
            status_w: text_w(i.status.label(), 12.0) + 22,
            tone: i.status.tone(),
            basis: i.basis.clone().into(),
            path: i.path.clone().into(),
            level: i.level.label().into(),
            level_w: text_w(i.level.label(), 11.0) + 16,
            level_tone: i.level.tone(),
            action: i.action.clone().into(),
        })
        .collect()
}

fn refresh_rows(ui: &MainWindow, state: &Arc<Mutex<ScanState>>) {
    let (rows, count) = {
        let s = state.lock().unwrap();
        let rows = build_rows(&s.items, s.current_cat, s.filter);
        let count = rows.len();
        (rows, count)
    };
    ui.set_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_cat_count_text(format!("当前显示 {} 项", count).into());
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

fn fill_detail(ui: &MainWindow, idx: usize, items: &[Item], rules: &Rules) {
    let Some(item) = items.get(idx) else { return };
    let cat = cat_def(item.category);
    let r = rules.get(&item.id);
    let mut rows: Vec<FieldRow> = Vec::new();
    let mut push = |k: &str, v: String| {
        rows.push(FieldRow { label: k.to_string().into(), value: if v.is_empty() { "—".to_string() } else { v }.into() });
    };
    push("架构", item.arch.clone());
    push("版本", item.version.clone());
    push("处置级别", format!("{} · {}", item.level.label(), item.level.risk()));
    push("检测依据", item.basis.clone());
    push("安装位置", item.path.clone());
    push("建议操作", item.action.clone());
    if let Some(r) = r {
        push("说明", r.desc.clone());
        push("谁需要它", r.who.clone());
        let src = if r.url.is_empty() { r.source_note.clone() } else { format!("{}\n{}", r.source_note, r.url) };
        push("安装来源", src);
        push("预计大小", if r.size_mb > 0.0 { format!("约 {:.0} MB", r.size_mb) } else { "—".into() });
        push("是否需要重启", if r.reboot { "通常需要重启后生效（本工具不会自动重启）".into() } else { "一般不需要重启".into() });
        push("卸载方式", r.uninstall.clone());
        if !r.page.is_empty() {
            push("官方页面", r.page.clone());
        }
    }
    push("条目 ID", item.id.clone());

    ui.set_detail_idx(idx as i32);
    ui.set_d_title(item.name.clone().into());
    ui.set_d_category(format!("{} {} · {}", cat.code, cat.name, cat.desc).into());
    ui.set_d_status(item.status.label().into());
    ui.set_d_tone(item.status.tone());
    ui.set_d_action(item.action.clone().into());
    ui.set_detail_rows(ModelRc::new(VecModel::from(rows)));
    let can_install = item.level == Level::A
        && matches!(item.status, Status::Missing | Status::Outdated)
        && rules.can_auto_install(&item.id);
    ui.set_d_can_install(can_install);
    ui.set_d_install_label(if item.status == Status::Outdated { "更新到最新版" } else { "安装" }.into());
    ui.set_d_has_url(!detail_url(item, rules).is_empty());
    ui.set_detail_open(true);
}

fn copy_text_for_item(item: &Item) -> String {
    let cat = cat_def(item.category);
    format!(
        "【运行环境集成助手 · 检测信息】\n条目：{}（{}）\n分类：{} {}\n状态：{}\n架构：{}\n版本：{}\n级别：{}\n检测依据：{}\n路径：{}\n建议：{}",
        item.name, item.id, cat.code, cat.name, item.status.label(), item.arch,
        if item.version.is_empty() { "—" } else { &item.version }, item.level.label(), item.basis,
        if item.path.is_empty() { "—" } else { &item.path }, item.action
    )
}

fn open_confirm(ui: &MainWindow, idx: usize, items: &[Item], rules: &Rules) {
    let Some(item) = items.get(idx) else { return };
    let Some(r) = rules.get(&item.id) else { return };
    if item.level != Level::A || !rules.can_auto_install(&item.id) {
        ui.set_status_text("该条目不是 A 级可自动安装项，只提供官方页面引导".into());
        return;
    }
    let kind_text = match r.kind.as_str() {
        "exe" => "官方安装包（静默参数安装）",
        "msi" => "官方 MSI 安装包",
        "dism" => "Windows 可选功能（DISM）",
        "winget" => "官方 winget 源",
        _ => "引导",
    };
    let src = if r.url.is_empty() { r.source_note.clone() } else { format!("{}\n{}", r.source_note, r.url) };
    let size = if r.size_mb > 0.0 { format!("约 {:.0} MB", r.size_mb) } else { "未知".into() };
    let admin = if r.needs_admin || r.kind == "dism" { "需要（仅安装时弹出一次 UAC）" } else { "不需要（当前用户级）" };
    let reboot = if r.reboot { "通常需要重启后生效，不会自动重启" } else { "一般不需要" };
    let rows = vec![
        FieldRow { label: "组件".into(), value: format!("{}（{}）", item.name, item.id).into() },
        FieldRow { label: "当前状态".into(), value: format!("{}，将{}", item.status.label(), if item.status == Status::Outdated { "覆盖升级到最新版" } else { "安装官方版本" }).into() },
        FieldRow { label: "安装方式".into(), value: kind_text.into() },
        FieldRow { label: "来源".into(), value: src.into() },
        FieldRow { label: "预计大小".into(), value: size.into() },
        FieldRow { label: "风险等级".into(), value: format!("{}（签名 + 哈希校验，安装后复验）", item.level.risk()).into() },
        FieldRow { label: "管理员权限".into(), value: admin.into() },
        FieldRow { label: "是否需要重启".into(), value: reboot.into() },
    ];
    ui.set_confirm_idx(idx as i32);
    ui.set_confirm_title(format!("确认安装：{}", item.name).into());
    ui.set_confirm_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_confirm_note("流程：只从官方白名单域名下载 → 校验 SHA-256（规则库提供时）与 Authenticode 数字签名 → 尝试创建系统还原点 → 运行官方安装器 → 安装后重新检测复验。取消不会产生任何下载或系统改动；不会捆绑附加软件，不会自动重启。".into());
    ui.set_confirm_open(true);
    ui.set_detail_open(false);
}

fn main() -> Result<(), slint::PlatformError> {
    let root = resolve_root();
    for d in ["data", "data/downloads", "data/reports", "logs"] {
        let _ = std::fs::create_dir_all(root.join(d));
    }
    let rules = Rules::load(&root);
    prune_logs(&root);
    log_line(&root, "程序启动");

    let ui = MainWindow::new()?;
    let state: Arc<Mutex<ScanState>> = Arc::new(Mutex::new(ScanState::default()));

    ui.set_rules_version(rules.rules_version.clone().into());
    ui.set_data_dir(root.to_string_lossy().to_string().into());
    ui.set_sys_info(util::os_info().into());
    ui.set_status_text("就绪：默认只读扫描，不会修改系统".into());
    ui.set_cats(ModelRc::new(VecModel::from(build_cat_cards(&[]))));
    ui.set_rows(ModelRc::new(VecModel::from(Vec::<ItemRow>::new())));
    ui.set_summary_line(summary_line(&[]).into());
    ui.set_last_scan_text("尚未扫描".into());
    ui.set_history_rows(ModelRc::new(VecModel::from(history_rows(&root))));
    ui.set_cache_rows(ModelRc::new(VecModel::from(cache_rows(&root))));
    let cache_mb = util::dir_size_mb(&install::downloads_dir(&root));
    ui.set_cache_size_text(format!("下载缓存占用 {:.1} MB", cache_mb).into());

    // 上一次扫描缓存：先展示，再后台刷新
    if let Some((time, items)) = load_scan_cache(&root) {
        ui.set_cats(ModelRc::new(VecModel::from(build_cat_cards(&items))));
        ui.set_last_scan_text(format!("上次扫描：{}（显示缓存，正在后台刷新）", time).into());
        ui.set_summary_line(summary_line(&items).into());
        state.lock().unwrap().items = items;
    }

    // ── 扫描 ──
    let do_scan = {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let root = root.clone();
        let rules_scan = rules.clone();
        move || {
            let ui_weak = ui_weak.clone();
            let state = state.clone();
            let root = root.clone();
            let rules_scan = rules_scan.clone();
            if let Some(ui) = ui_weak.upgrade() {
                if ui.get_scanning() {
                    return;
                }
                ui.set_scanning(true);
                ui.set_scan_btn_text("扫描中…".into());
                ui.set_status_text("正在只读扫描七大类运行环境…".into());
            }
            std::thread::spawn(move || {
                let t0 = Instant::now();
                let items = scan::scan_all();
                let secs = t0.elapsed().as_secs_f32();
                let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
                save_scan_cache(&root, &now, &items);
                log_line(&root, &format!("[scan] 完成，共 {} 项，用时 {:.2}s", items.len(), secs));

                let weak = ui_weak.clone();
                let st = state.clone();
                let now2 = now.clone();
                let rules_ui = rules_scan.clone();
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    {
                        let mut s = st.lock().unwrap();
                        s.items = items.clone();
                    }
                    ui.set_cats(ModelRc::new(VecModel::from(build_cat_cards(&items))));
                    ui.set_summary_line(summary_line(&items).into());
                    ui.set_last_scan_text(format!("上次扫描：{}", now2).into());
                    ui.set_scanning(false);
                    ui.set_scan_btn_text("重新扫描".into());
                    ui.set_status_text(format!("扫描完成，用时 {:.1} 秒（只读，未修改系统）", secs).into());
                    refresh_rows(&ui, &st);
                    // 调试用：REA_DEMO_EXPORT=1 扫描完成后自动导出一次报告（报告导出验收用）
                    if std::env::var("REA_DEMO_EXPORT").is_ok() {
                        let root_x = resolve_root();
                        match report::export(&root_x, &items, &rules_ui) {
                            Ok((json, _html, _csv)) => {
                                log_line(&root_x, &format!("[report] 导出 {}", json.display()));
                                ui.set_status_text(format!("报告已导出：{}（含同名 HTML 与 CSV）", json.display()).into());
                            }
                            Err(e) => {
                                ui.set_status_text(format!("导出失败：{}", e).into());
                            }
                        }
                    }
                    // 调试用：REA_DEMO_DETAIL=<索引> 直接打开某条目详情（界面验收截图用）
                    if let Ok(v) = std::env::var("REA_DEMO_DETAIL") {
                        if let Ok(i) = v.trim().parse::<usize>() {
                            if std::env::var("REA_DEMO_CONFIRM").is_ok() {
                                open_confirm(&ui, i, &items, &rules_ui);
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
        let do_scan = do_scan.clone();
        ui.on_scan_clicked(move || do_scan());
    }

    // 回调：打开分类
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_open_cat(move |id| {
            let Some(ui) = ui_weak.upgrade() else { return };
            {
                let mut s = state.lock().unwrap();
                s.current_cat = id;
                s.filter = 0;
            }
            let c = cat_def(id);
            ui.set_current_cat(id);
            ui.set_filter(0);
            ui.set_cat_title(c.name.into());
            ui.set_cat_desc(c.desc.into());
            ui.set_page(1);
            refresh_rows(&ui, &state);
        });
    }

    // 回调：回首页
    {
        let ui_weak = ui.as_weak();
        ui.on_go_home(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_page(0);
            }
        });
    }

    // 回调：筛选
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        ui.on_set_filter(move |f| {
            let Some(ui) = ui_weak.upgrade() else { return };
            state.lock().unwrap().filter = f;
            ui.set_filter(f);
            refresh_rows(&ui, &state);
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
            open_confirm(&ui, idx.max(0) as usize, &items, &rules);
        });
    }

    // 回调：取消确认
    {
        let ui_weak = ui.as_weak();
        ui.on_confirm_no(move || {
            if let Some(ui) = ui_weak.upgrade() {
                ui.set_confirm_open(false);
                ui.set_status_text("已取消安装，未产生任何下载或系统改动".into());
            }
        });
    }

    // 回调：确认安装 → 后台线程执行
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        let rules = rules.clone();
        let root = root.clone();
        ui.on_confirm_yes(move |idx| {
            let Some(ui) = ui_weak.upgrade() else { return };
            ui.set_confirm_open(false);
            if ui.get_busy() {
                ui.set_status_text("已有安装任务在执行，请等待完成".into());
                return;
            }
            let items = state.lock().unwrap().items.clone();
            let Some(item) = items.get(idx.max(0) as usize).cloned() else { return };
            let item_id = item.id.clone();
            let item_name = item.name.clone();

            ui.set_busy(true);
            ui.set_busy_text("准备安装…".into());
            ui.set_status_text(format!("正在准备安装：{}", item_name).into());

            let ui_weak = ui_weak.clone();
            let state = state.clone();
            let rules = rules.clone();
            let root = root.clone();
            std::thread::spawn(move || {
                let ui_prog = ui_weak.clone();
                let progress = move |msg: String| {
                    let m = msg.clone();
                    let _ = ui_prog.upgrade_in_event_loop(move |ui| {
                        ui.set_busy_text(m.into());
                    });
                };
                let outcome = install::run_install(&root, &rules, &item_id, &progress);

                // 安装后重新检测（复验）
                let _ = ui_weak.upgrade_in_event_loop(|ui| {
                    ui.set_busy_text("正在重新检测复验…".into());
                });
                let new_items = scan::scan_all();
                let now = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
                save_scan_cache(&root, &now, &new_items);
                let after = new_items.iter().find(|i| i.id == item_id).map(|i| i.status);
                let verified = after == Some(Status::Installed);

                let (ok_flag, msg) = if !outcome.ok {
                    (false, outcome.message.clone())
                } else if verified {
                    (true, format!("安装完成，复验通过：{} 已检测到。{}", item_name, outcome.message))
                } else if outcome.reboot {
                    (true, format!("安装程序已结束，复验需要重启后确认。{}", outcome.message))
                } else {
                    (false, format!("安装程序已结束，但复验仍未检测到该组件（可能未生效或需要重启）。{}", outcome.message))
                };
                log_line(&root, &format!("[install] {} 复验={} 结果={}", item_id, verified, msg));

                let detail = format!(
                    "退出码 {:?} · 来源 {} · SHA-256 {} · 文件 {} · {}",
                    outcome.exit_code,
                    if outcome.source.is_empty() { "—" } else { &outcome.source },
                    if outcome.sha256.is_empty() { "—" } else { &outcome.sha256 },
                    if outcome.file.is_empty() { "—" } else { &outcome.file },
                    outcome.message
                );
                append_history(
                    &root,
                    HistoryEntry {
                        time: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                        title: item_name.clone(),
                        result: if ok_flag { "成功".into() } else { "失败".into() },
                        ok: ok_flag,
                        detail,
                    },
                );

                let root2 = root.clone();
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    {
                        let mut s = state.lock().unwrap();
                        s.items = new_items.clone();
                    }
                    ui.set_busy(false);
                    ui.set_busy_text("".into());
                    ui.set_cats(ModelRc::new(VecModel::from(build_cat_cards(&new_items))));
                    ui.set_summary_line(summary_line(&new_items).into());
                    ui.set_last_scan_text(format!("上次扫描：{}", now).into());
                    ui.set_status_text(msg.clone().into());
                    refresh_rows(&ui, &state);
                    ui.set_history_rows(ModelRc::new(VecModel::from(history_rows(&root2))));
                    ui.set_cache_rows(ModelRc::new(VecModel::from(cache_rows(&root2))));
                    let mb = util::dir_size_mb(&install::downloads_dir(&root2));
                    ui.set_cache_size_text(format!("下载缓存占用 {:.1} MB", mb).into());
                });
            });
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
                    ui.set_status_text("已复制该条目的检测信息到剪贴板".into());
                } else {
                    ui.set_status_text("复制失败：无法访问剪贴板".into());
                }
            }
        });
    }

    // 回调：翻页
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        ui.on_open_page(move |p| {
            let Some(ui) = ui_weak.upgrade() else { return };
            if p == 2 {
                ui.set_history_rows(ModelRc::new(VecModel::from(history_rows(&root))));
            } else if p == 3 {
                ui.set_cache_rows(ModelRc::new(VecModel::from(cache_rows(&root))));
                let mb = util::dir_size_mb(&install::downloads_dir(&root));
                ui.set_cache_size_text(format!("下载缓存占用 {:.1} MB", mb).into());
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
                ui.set_status_text("还没有扫描结果，请先扫描再导出报告".into());
                return;
            }
            match report::export(&root, &items, &rules) {
                Ok((json, html, csv)) => {
                    log_line(&root, &format!("[report] 导出 {} 和 {} 和 {}", json.display(), html.display(), csv.display()));
                    ui.set_status_text(format!("报告已导出：{}（含同名 HTML 与 CSV）", json.display()).into());
                }
                Err(e) => ui.set_status_text(format!("导出失败：{}", e).into()),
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
        ui.on_open_cache_dir(move || {
            let d = install::downloads_dir(&root);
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
        ui.on_clear_cache(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let d = install::downloads_dir(&root);
            let mut removed = 0;
            if let Ok(rd) = std::fs::read_dir(&d) {
                for e in rd.flatten() {
                    if std::fs::remove_dir_all(e.path()).is_ok() || std::fs::remove_file(e.path()).is_ok() {
                        removed += 1;
                    }
                }
            }
            log_line(&root, &format!("[cache] 清理缓存，删除 {} 项", removed));
            ui.set_cache_rows(ModelRc::new(VecModel::from(cache_rows(&root))));
            ui.set_cache_size_text("下载缓存占用 0.0 MB".into());
            ui.set_status_text(format!("已清理下载缓存（{} 项）", removed).into());
        });
    }

    // 回调：导出离线包 / 导入离线包（先弹文件夹选择，再在后台线程做校验与拷贝）
    {
        let ui_weak = ui.as_weak();
        let root = root.clone();
        let rules = rules.clone();
        ui.on_export_offline(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() {
                ui.set_status_text("有任务在执行，请稍候".into());
                return;
            }
            ui.set_busy(true);
            ui.set_busy_text("请选择导出离线包的文件夹…".into());
            let ui_weak = ui_weak.clone();
            let root = root.clone();
            let rules = rules.clone();
            std::thread::spawn(move || {
                let res = match util::pick_folder("选择导出离线包的文件夹（会生成 manifest.json 和各组件子目录）") {
                    Some(dir) => offline::export_offline(&root, &rules, Path::new(&dir)),
                    None => Err("已取消导出离线包".to_string()),
                };
                let (msg, ok) = match res {
                    Ok(m) => (m, true),
                    Err(e) => (e, false),
                };
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    ui.set_busy(false);
                    ui.set_busy_text("".into());
                    ui.set_status_text(msg.clone().into());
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
        ui.on_import_offline(move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            if ui.get_busy() {
                ui.set_status_text("有任务在执行，请稍候".into());
                return;
            }
            ui.set_busy(true);
            ui.set_busy_text("请选择离线包所在文件夹…".into());
            let ui_weak = ui_weak.clone();
            let root = root.clone();
            let rules = rules.clone();
            std::thread::spawn(move || {
                let res = match util::pick_folder("选择离线包所在文件夹（里面应有 manifest.json）") {
                    Some(dir) => offline::import_offline(&root, &rules, Path::new(&dir)),
                    None => Err("已取消导入离线包".to_string()),
                };
                let (msg, ok) = match res {
                    Ok(m) => (m, true),
                    Err(e) => (e, false),
                };
                let root3 = root.clone();
                let _ = ui_weak.upgrade_in_event_loop(move |ui| {
                    ui.set_busy(false);
                    ui.set_busy_text("".into());
                    ui.set_status_text(msg.clone().into());
                    if ok {
                        ui.set_cache_rows(ModelRc::new(VecModel::from(cache_rows(&root3))));
                        let mb = util::dir_size_mb(&install::downloads_dir(&root3));
                        ui.set_cache_size_text(format!("下载缓存占用 {:.1} MB", mb).into());
                    }
                });
            });
        });
    }

    ui.show()?;

    // 调试用环境变量（界面验收截图用，不影响正常使用）
    if let Ok(p) = std::env::var("REA_START_PAGE") {
        if let Ok(n) = p.trim().parse::<i32>() {
            if n == 1 {
                let cat = std::env::var("REA_START_CAT").ok().and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(1);
                state.lock().unwrap().current_cat = cat;
                let c = cat_def(cat);
                ui.set_current_cat(cat);
                ui.set_cat_title(c.name.into());
                ui.set_cat_desc(c.desc.into());
                ui.set_page(1);
            } else if n >= 2 {
                ui.set_page(n);
            }
        }
    }

    // 调试用：REA_DEMO_OFFLINE_EXPORT=<目录> 启动时直接导出离线包；REA_DEMO_OFFLINE_IMPORT=<目录> 直接导入离线包
    if let Ok(dir) = std::env::var("REA_DEMO_OFFLINE_EXPORT") {
        match offline::export_offline(&resolve_root(), &rules, Path::new(dir.trim())) {
            Ok(m) => ui.set_status_text(m.into()),
            Err(e) => ui.set_status_text(format!("导出失败：{}", e).into()),
        }
    }
    if let Ok(dir) = std::env::var("REA_DEMO_OFFLINE_IMPORT") {
        match offline::import_offline(&resolve_root(), &rules, Path::new(dir.trim())) {
            Ok(m) => {
                ui.set_status_text(m.into());
                ui.set_cache_rows(ModelRc::new(VecModel::from(cache_rows(&resolve_root()))));
                let mb = util::dir_size_mb(&install::downloads_dir(&resolve_root()));
                ui.set_cache_size_text(format!("下载缓存占用 {:.1} MB", mb).into());
            }
            Err(e) => ui.set_status_text(format!("导入失败：{}", e).into()),
        }
    }

    // 启动后自动只读扫描一次
    let do_scan_start = do_scan.clone();
    slint::Timer::single_shot(Duration::from_millis(300), move || {
        do_scan_start();
    });

    slint::run_event_loop()?;
    log_line(&root, "程序退出");
    Ok(())
}