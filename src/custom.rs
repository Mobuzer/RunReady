//! 自定义检测项：用户手动添加要检测的 exe / 目录 / 服务名，仅本地保存（data\custom_items.json）
//! 仅只读检测，不提供自动安装，不启停服务、不改启动类型。

use crate::model::{Item, Level, Status};
use crate::util::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MAX_ENTRIES: usize = 50;

#[derive(Clone, Serialize, Deserialize)]
pub struct CustomEntry {
    pub id: String,
    pub name: String,
    /// exe / dir / service
    pub kind: String,
    pub target: String,
}

#[derive(Serialize, Deserialize, Default)]
struct CustomFile {
    schema: u32,
    items: Vec<CustomEntry>,
}

pub fn store_path(root: &Path) -> PathBuf {
    root.join("data").join("custom_items.json")
}

pub fn load(root: &Path) -> Vec<CustomEntry> {
    std::fs::read_to_string(store_path(root))
        .ok()
        .and_then(|s| serde_json::from_str::<CustomFile>(&s).ok())
        .map(|f| f.items)
        .unwrap_or_default()
}

fn save(root: &Path, items: &[CustomEntry]) -> Result<(), String> {
    let f = CustomFile { schema: 1, items: items.to_vec() };
    let s = serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(root.join("data")).map_err(|e| format!("创建数据目录失败：{}", e))?;
    // 先写临时文件再改名，避免写一半损坏
    let tmp = root.join("data").join("custom_items.json.tmp");
    std::fs::write(&tmp, s).map_err(|e| format!("写入失败：{}", e))?;
    std::fs::rename(&tmp, store_path(root)).map_err(|e| format!("保存失败：{}", e))
}

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "exe" => "exe 文件",
        "dir" => "目录",
        "service" => "Windows 服务",
        _ => "未知类型",
    }
}

/// 校验并新增一条自定义检测项。返回新条目。
pub fn add(root: &Path, name: &str, kind: &str, target: &str) -> Result<CustomEntry, String> {
    let name = name.trim();
    let target = target.trim().trim_matches('"');
    if !matches!(kind, "exe" | "dir" | "service") {
        return Err("请选择检测类型（exe 文件 / 目录 / Windows 服务）".into());
    }
    if name.is_empty() {
        return Err("请填写名称（例如：我的工具）".into());
    }
    if name.chars().count() > 40 {
        return Err("名称最多 40 个字符".into());
    }
    if target.is_empty() {
        return Err(match kind {
            "exe" => "请填写 exe 路径或文件名（例如 D:\\Tools\\app.exe 或 app.exe）".into(),
            "dir" => "请填写目录路径（例如 D:\\MyTools）".into(),
            _ => "请填写 Windows 服务名（例如 MySQL80）".into(),
        });
    }
    if target.chars().count() > 260 {
        return Err("目标内容过长（最多 260 个字符）".into());
    }
    match kind {
        "exe" => {
            if target.contains('/') || target.contains('\\') && target.ends_with('\\') {
                return Err("exe 目标应是文件路径或文件名，不能是目录".into());
            }
            let lower = target.to_lowercase();
            if !(lower.ends_with(".exe") || lower.ends_with(".com") || lower.ends_with(".bat") || lower.ends_with(".cmd")) {
                return Err("exe 目标需要以 .exe（或 .com/.bat/.cmd）结尾".into());
            }
        }
        "dir" => {
            // 允许盘符路径或 UNC 路径；不接受仅文件名
            let ok = target.len() >= 3 && (target.as_bytes()[1] == b':' || target.starts_with("\\\\"));
            if !ok {
                return Err("目录请填写完整路径（例如 D:\\MyTools）".into());
            }
        }
        _ => {
            // 服务名：不能包含路径分隔符
            if target.contains('\\') || target.contains('/') {
                return Err("服务名不能包含路径分隔符（例如 MySQL80）".into());
            }
        }
    }
    let mut items = load(root);
    if items.len() >= MAX_ENTRIES {
        return Err(format!("最多添加 {} 条自定义检测项，请先删除不用的条目", MAX_ENTRIES));
    }
    let dup = items.iter().any(|e| e.kind == kind && e.target.eq_ignore_ascii_case(target));
    if dup {
        return Err("已经添加过相同类型、相同目标的检测项".into());
    }
    let entry = CustomEntry {
        id: format!("c{}", chrono::Local::now().timestamp_millis()),
        name: name.to_string(),
        kind: kind.to_string(),
        target: target.to_string(),
    };
    items.push(entry.clone());
    save(root, &items)?;
    Ok(entry)
}

pub fn remove(root: &Path, id: &str) -> Result<(), String> {
    let mut items = load(root);
    let before = items.len();
    items.retain(|e| e.id != id);
    if items.len() == before {
        return Err("未找到该自定义检测项".into());
    }
    save(root, &items)
}

fn probe_exe(target: &str) -> (Status, String, String, String) {
    let p = PathBuf::from(target);
    let found: Option<PathBuf> = if p.is_file() {
        Some(p.clone())
    } else if !target.contains('\\') && !target.contains('/') {
        find_in_path(target)
    } else {
        None
    };
    match found {
        Some(f) => {
            let ver = file_version(&f).unwrap_or_default();
            let version = if ver.is_empty() { "文件存在".to_string() } else { ver };
            (Status::Installed, version, format!("自定义检测 · 文件存在：{}", f.display()), f.to_string_lossy().to_string())
        }
        None => {
            let basis = if target.contains('\\') || target.contains('/') {
                format!("自定义检测 · 文件不存在：{}", target)
            } else {
                format!("自定义检测 · 当前目录与 PATH 均未找到 {}", target)
            };
            (Status::Missing, String::new(), basis, String::new())
        }
    }
}

fn probe_dir(target: &str) -> (Status, String, String, String) {
    let p = PathBuf::from(target);
    if p.is_dir() {
        (Status::Installed, "目录存在".to_string(), format!("自定义检测 · 目录存在：{}", target), target.to_string())
    } else if p.exists() {
        (Status::Unknown, String::new(), format!("自定义检测 · 路径存在但不是目录：{}", target), target.to_string())
    } else {
        (Status::Missing, String::new(), format!("自定义检测 · 目录不存在：{}", target), String::new())
    }
}

fn probe_service(target: &str) -> (Status, String, String, String) {
    let svcs = subkeys(&hklm(), "SYSTEM\\CurrentControlSet\\Services");
    let hit = svcs.iter().find(|s| s.eq_ignore_ascii_case(target));
    match hit {
        Some(real) => {
            let key = format!("SYSTEM\\CurrentControlSet\\Services\\{}", real);
            let start = get_u32(&hklm(), &key, "Start");
            let st = match start {
                Some(2) => "自动启动",
                Some(3) => "手动启动",
                Some(4) => "已禁用",
                Some(0) | Some(1) => "引导/系统启动",
                _ => "启动类型未知",
            };
            (Status::Installed, format!("启动类型：{}", st), format!("自定义检测 · 服务已注册：{}（{}）", real, st), String::new())
        }
        None => (Status::Missing, String::new(), format!("自定义检测 · 服务未注册：{}", target), String::new()),
    }
}

/// 把一条自定义检测项探测成界面条目（仅只读）
pub fn probe(e: &CustomEntry) -> Item {
    let (status, version, basis, path) = match e.kind.as_str() {
        "exe" => probe_exe(&e.target),
        "dir" => probe_dir(&e.target),
        "service" => probe_service(&e.target),
        _ => (Status::Unknown, String::new(), format!("未知的自定义类型：{}", e.kind), String::new()),
    };
    let action = match e.kind.as_str() {
        "service" => "自定义只读检测项：不启停服务、不改启动类型，不提供自动安装",
        "dir" => "自定义只读检测项：仅检查目录是否存在，不清理、不修改其中文件",
        _ => "自定义只读检测项：仅检查文件是否存在并读取版本，不自动安装/更新",
    };
    Item {
        id: format!("custom:{}", e.id),
        category: 7,
        name: e.name.clone(),
        arch: "Any".to_string(),
        version,
        status,
        basis,
        path,
        level: Level::C,
        action: action.to_string(),
        latest: String::new(),
        latest_source: String::new(),
        pinned: false,
    }
}

pub fn items(root: &Path) -> Vec<Item> {
    load(root).iter().map(probe).collect()
}

/// 供界面展示：标题 = 名称，内容 = 类型 · 目标
pub fn describe(e: &CustomEntry) -> String {
    format!("{} · {}", kind_label(&e.kind), e.target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_root(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rea_custom_test_{}_{}", tag, chrono::Local::now().timestamp_millis()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn add_probe_remove_roundtrip() {
        let root = tmp_root("round");
        // exe：真实存在的文件
        let e = add(&root, "记事本", "exe", "C:\\Windows\\System32\\notepad.exe").unwrap();
        assert_eq!(probe(&e).status, Status::Installed);
        // exe：不存在的文件
        let e2 = add(&root, "不存在的工具", "exe", "D:\\NoSuchDir\\nope.exe").unwrap();
        assert_eq!(probe(&e2).status, Status::Missing);
        // exe：只给文件名从 PATH 找
        let e3 = add(&root, "cmd", "exe", "cmd.exe").unwrap();
        assert_eq!(probe(&e3).status, Status::Installed);
        // 目录：存在的
        let e4 = add(&root, "系统目录", "dir", "C:\\Windows").unwrap();
        assert_eq!(probe(&e4).status, Status::Installed);
        // 目录：不存在的
        let e5 = add(&root, "不存在的目录", "dir", "D:\\NoSuchDir_xyz\\sub").unwrap();
        assert_eq!(probe(&e5).status, Status::Missing);
        // 服务：系统里一定存在的 Tcpip
        let e6 = add(&root, "TCP/IP 协议驱动", "service", "Tcpip").unwrap();
        let it6 = probe(&e6);
        assert_eq!(it6.status, Status::Installed);
        assert!(it6.version.contains("启动类型"));
        // 服务：不存在的
        let e7 = add(&root, "不存在的服务", "service", "NoSuchService_REA_xyz").unwrap();
        assert_eq!(probe(&e7).status, Status::Missing);

        // 全部落盘且可重新读出
        let all = load(&root);
        assert_eq!(all.len(), 7);
        // 所有自定义条目的 id 以 custom: 开头、大类 7、C 级、不可自动安装
        for e in &all {
            let it = probe(e);
            assert!(it.id.starts_with("custom:"));
            assert_eq!(it.category, 7);
            assert_eq!(it.level, Level::C);
        }
        // 删除
        remove(&root, &e.id).unwrap();
        assert_eq!(load(&root).len(), 6);
        assert!(remove(&root, &e.id).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn validation_rejects_bad_input() {
        let root = tmp_root("valid");
        assert!(add(&root, "", "exe", "C:\\Windows\\System32\\notepad.exe").is_err());
        assert!(add(&root, "x", "exe", "D:\\Tools\\").is_err());
        assert!(add(&root, "x", "exe", "D:\\Tools\\readme.txt").is_err());
        assert!(add(&root, "x", "dir", "justname").is_err());
        assert!(add(&root, "x", "service", "C:\\Windows\\notepad.exe").is_err());
        assert!(add(&root, "x", "weird", "abc").is_err());
        // 重复目标拒绝
        add(&root, "记事本", "exe", "C:\\Windows\\System32\\notepad.exe").unwrap();
        assert!(add(&root, "又一个记事本", "exe", "c:\\windows\\system32\\NOTEPAD.EXE").is_err());
        // 校验失败不应留下任何数据
        assert_eq!(load(&root).len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }
}