//! 本机偏好设置：下载目录、缓存上限、代理。保存在 data\settings.json，只影响本工具，
//! 不改动任何系统设置；代理留空时读取 Windows 当前用户系统代理（ProxyEnable/ProxyServer）。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

fn default_cache_limit() -> u32 {
    2048
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    /// 空 = 默认 data\downloads
    #[serde(default)]
    pub download_dir: String,
    /// 缓存上限（MB），0 = 不限制
    #[serde(default = "default_cache_limit")]
    pub cache_limit_mb: u32,
    /// 空 = 跟随系统代理；否则为 http://host:port
    #[serde(default)]
    pub proxy: String,
    /// 已忽略版本更新的组件 ID：这些组件即使检测到新版本也不提示更新、不参与批量勾选
    #[serde(default)]
    pub pinned_ids: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { download_dir: String::new(), cache_limit_mb: default_cache_limit(), proxy: String::new(), pinned_ids: Vec::new() }
    }
}

impl Settings {
    pub fn dir_display(&self, root: &Path) -> String {
        if self.download_dir.trim().is_empty() {
            format!("{}（默认）", root.join("data").join("downloads").to_string_lossy())
        } else {
            self.download_dir.clone()
        }
    }
    pub fn proxy_summary(&self) -> String {
        let t = self.proxy.trim();
        if t.is_empty() {
            match system_proxy() {
                Some(p) => format!("跟随系统（{}）", p),
                None => "跟随系统（当前未启用系统代理，直连）".to_string(),
            }
        } else {
            t.to_string()
        }
    }
    pub fn limit_summary(&self) -> String {
        if self.cache_limit_mb == 0 {
            "不限制（手动清理）".to_string()
        } else {
            format!("{} MB", self.cache_limit_mb)
        }
    }
    pub fn summary(&self, root: &Path) -> String {
        format!("下载目录 {} · 缓存上限 {} · 代理 {}", self.dir_display(root), self.limit_summary(), self.proxy_summary())
    }
    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned_ids.iter().any(|x| x == id)
    }
    pub fn set_pinned(&mut self, id: &str, pinned: bool) {
        self.pinned_ids.retain(|x| x != id);
        if pinned && !id.trim().is_empty() {
            self.pinned_ids.push(id.to_string());
        }
        self.pinned_ids.sort();
        self.pinned_ids.dedup();
    }
    pub fn toggle_pinned(&mut self, id: &str) -> bool {
        let now = !self.is_pinned(id);
        self.set_pinned(id, now);
        now
    }
}

fn settings_path(root: &Path) -> PathBuf {
    root.join("data").join("settings.json")
}

pub fn load(root: &Path) -> Settings {
    let mut s: Settings = std::fs::read_to_string(settings_path(root))
        .ok()
        .and_then(|t| serde_json::from_str::<Settings>(&t).ok())
        .unwrap_or_default();
    s.download_dir = s.download_dir.trim().to_string();
    s.proxy = s.proxy.trim().to_string();
    if s.cache_limit_mb != 0 && s.cache_limit_mb < 64 {
        s.cache_limit_mb = 64;
    }
    s.pinned_ids = s
        .pinned_ids
        .into_iter()
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect();
    s.pinned_ids.sort();
    s.pinned_ids.dedup();
    s
}

pub fn save(root: &Path, s: &Settings) -> Result<(), String> {
    let dir = root.join("data");
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建 data 目录：{}", e))?;
    let final_path = settings_path(root);
    let tmp = dir.join("settings.json.tmp");
    let text = serde_json::to_string_pretty(s).map_err(|e| format!("序列化设置失败：{}", e))?;
    std::fs::write(&tmp, text).map_err(|e| format!("写入设置失败：{}", e))?;
    if std::fs::rename(&tmp, &final_path).is_err() {
        let _ = std::fs::remove_file(&final_path);
        std::fs::rename(&tmp, &final_path).map_err(|e| format!("保存设置失败：{}", e))?;
    }
    Ok(())
}

pub fn downloads_dir(root: &Path, s: &Settings) -> PathBuf {
    let t = s.download_dir.trim();
    if t.is_empty() {
        root.join("data").join("downloads")
    } else {
        PathBuf::from(t)
    }
}

/// 校验并规范化下载目录输入：留空 = 默认；否则必须是可写、非系统目录的完整路径
pub fn normalize_download_dir(input: &str) -> Result<String, String> {
    let t = input.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    if t.chars().any(|c| c.is_control()) {
        return Err("下载目录包含非法字符".to_string());
    }
    let p = PathBuf::from(t);
    if !p.is_absolute() || p.components().count() < 2 || p.parent().is_none() {
        return Err("请填写完整目录路径，例如 D:\\RuntimeCache\\downloads（不能用相对路径或磁盘根目录）".to_string());
    }
    let lower = p.to_string_lossy().to_lowercase();
    if lower == "c:\\" || lower.starts_with("c:\\windows") || lower.starts_with("c:\\program files") || lower.starts_with("c:\\users\\") && lower.ends_with("\\desktop") {
        return Err("请不要把系统目录或桌面设为下载目录，建议用独立文件夹（如 D:\\RuntimeCache\\downloads）".to_string());
    }
    std::fs::create_dir_all(&p).map_err(|e| format!("无法创建下载目录：{}", e))?;
    let probe = p.join(".rea_write_test");
    std::fs::write(&probe, b"ok").map_err(|e| format!("下载目录不可写：{}", e))?;
    let _ = std::fs::remove_file(&probe);
    Ok(p.to_string_lossy().to_string())
}

pub fn validate_limit(input: &str) -> Result<u32, String> {
    let t = input.trim();
    if t.is_empty() {
        return Ok(default_cache_limit());
    }
    let n: u32 = t.parse().map_err(|_| "缓存上限请填写整数 MB（0 表示不限制）".to_string())?;
    if n != 0 && n < 64 {
        return Err("缓存上限至少 64 MB，或填 0 表示不限制".to_string());
    }
    if n > 102400 {
        return Err("缓存上限过大（最大 102400 MB）".to_string());
    }
    Ok(n)
}

pub fn validate_proxy(input: &str) -> Result<String, String> {
    let t = input.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    if t.chars().any(|c| c.is_whitespace()) {
        return Err("代理地址不能包含空格".to_string());
    }
    let lower = t.to_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err("代理地址需以 http:// 或 https:// 开头，例如 http://127.0.0.1:7890".to_string());
    }
    let rest = t.split("://").nth(1).unwrap_or("");
    if rest.is_empty() || !rest.contains(':') {
        return Err("代理地址需包含主机和端口，例如 http://127.0.0.1:7890".to_string());
    }
    match ureq::Proxy::new(t) {
        Ok(_) => Ok(t.to_string()),
        Err(e) => Err(format!("代理地址无效：{}", e)),
    }
}

/// 读取当前用户 Windows 系统代理；未启用或读取失败时返回 None（直连）
pub fn system_proxy() -> Option<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        .ok()?;
    let enabled: u32 = key.get_value("ProxyEnable").ok()?;
    if enabled == 0 {
        return None;
    }
    let server: String = key.get_value("ProxyServer").ok()?;
    let s = server.trim();
    if s.is_empty() {
        return None;
    }
    if s.contains('=') {
        for part in s.split(';') {
            if let Some((k, v)) = part.split_once('=') {
                let k = k.trim().to_lowercase();
                if k == "http" || k == "https" {
                    let v = v.trim();
                    if v.is_empty() {
                        continue;
                    }
                    return Some(if v.contains("://") { v.to_string() } else { format!("http://{}", v) });
                }
            }
        }
        None
    } else {
        Some(if s.contains("://") { s.to_string() } else { format!("http://{}", s) })
    }
}

/// 实际生效的代理：自定义优先，否则跟随系统
pub fn effective_proxy(s: &Settings) -> Option<String> {
    let t = s.proxy.trim();
    if !t.is_empty() {
        return Some(t.to_string());
    }
    system_proxy()
}

pub fn dir_size_bytes(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// 超出缓存上限时按「最旧优先」清理下载缓存（跳过近期 .part 临时文件；超过 7 天的过期分片单独清理）
pub fn enforce_cache_limit(root: &Path, s: &Settings) -> (usize, u64) {
    let dir = downloads_dir(root, s);
    if s.cache_limit_mb == 0 {
        return (0, dir_size_bytes(&dir));
    }
    let limit = s.cache_limit_mb as u64 * 1024 * 1024;
    let now = SystemTime::now();
    let stale_part_age = std::time::Duration::from_secs(7 * 24 * 3600);
    let mut total: u64 = 0;
    let mut files: Vec<(SystemTime, PathBuf, u64)> = Vec::new();
    let mut stale_parts = 0usize;
    for e in walkdir::WalkDir::new(&dir).into_iter().filter_map(|e| e.ok()) {
        if e.file_type().is_file() {
            if let Ok(md) = e.metadata() {
                let t = md.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                let is_part = e.path().extension().map(|x| x == "part").unwrap_or(false);
                if is_part && now.duration_since(t).map(|d| d > stale_part_age).unwrap_or(false) {
                    if std::fs::remove_file(e.path()).is_ok() {
                        stale_parts += 1;
                        continue;
                    }
                }
                total += md.len();
                files.push((t, e.path().to_path_buf(), md.len()));
            }
        }
    }
    if stale_parts > 0 {
        crate::log_line(root, &format!("[cache] 已清理 {} 个超过 7 天的过期下载分片（.part）", stale_parts));
    }
    if total <= limit {
        return (0, total);
    }
    files.sort_by_key(|x| x.0);
    let mut removed = 0usize;
    for (_, p, sz) in files {
        if total <= limit {
            break;
        }
        if p.extension().map(|x| x == "part").unwrap_or(false) {
            continue;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(sz);
            removed += 1;
            if let Some(parent) = p.parent() {
                if parent != dir && std::fs::read_dir(parent).map(|mut it| it.next().is_none()).unwrap_or(false) {
                    let _ = std::fs::remove_dir(parent);
                }
            }
        }
    }
    if removed > 0 {
        crate::log_line(
            root,
            &format!("[cache] 超出缓存上限 {} MB，按最旧优先清理 {} 个缓存文件，剩余 {:.1} MB", s.cache_limit_mb, removed, total as f64 / 1048576.0),
        );
    }
    (removed, total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("rea-settings-test-{}-{}-{}", std::process::id(), tag, chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn save_load_roundtrip_and_validation() {
        let root = temp_dir("roundtrip");
        let d = root.join("logs");
        let s = Settings { download_dir: d.to_string_lossy().to_string(), cache_limit_mb: 512, proxy: "http://127.0.0.1:7890".into(), ..Settings::default() };
        save(&root, &s).unwrap();
        let got = load(&root);
        assert_eq!(got.cache_limit_mb, 512);
        assert_eq!(got.proxy, "http://127.0.0.1:7890");
        assert_eq!(downloads_dir(&root, &got), d);
        // 缺省值
        let def = Settings::default();
        assert_eq!(downloads_dir(&root, &def), root.join("data").join("downloads"));
        assert_eq!(def.cache_limit_mb, 2048);
        // 代理校验
        assert_eq!(validate_proxy("").unwrap(), "");
        assert!(validate_proxy("http://127.0.0.1:7890").is_ok());
        assert!(validate_proxy("127.0.0.1:7890").is_err());
        assert!(validate_proxy("http://127.0.0.1").is_err());
        assert!(validate_proxy("http://a b:1").is_err());
        // 上限校验
        assert_eq!(validate_limit("").unwrap(), 2048);
        assert_eq!(validate_limit("0").unwrap(), 0);
        assert!(validate_limit("32").is_err());
        assert!(validate_limit("abc").is_err());
        // 下载目录校验
        assert_eq!(normalize_download_dir("").unwrap(), "");
        assert!(normalize_download_dir("relative\\dir").is_err());
        assert!(normalize_download_dir("C:\\Windows\\Temp").is_err());
        let okdir = temp_dir("okdir");
        assert_eq!(normalize_download_dir(&okdir.to_string_lossy()).unwrap(), okdir.to_string_lossy());
    }

    #[test]
    fn enforce_limit_removes_oldest_files() {
        let root = temp_dir("limit");
        let s = Settings { download_dir: String::new(), cache_limit_mb: 0, proxy: String::new(), ..Settings::default() };
        let base = root.join("data").join("downloads");
        std::fs::create_dir_all(base.join("a")).unwrap();
        std::fs::create_dir_all(base.join("b")).unwrap();
        let old = base.join("a").join("old.bin");
        let new = base.join("b").join("new.bin");
        std::fs::write(&old, vec![1u8; 1024 * 1024]).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(&new, vec![2u8; 1024 * 1024]).unwrap();
        // 限制 1.5 MB：应只删最旧的 old.bin
        let s1 = Settings { cache_limit_mb: 1, ..s.clone() };
        let (removed, total) = enforce_cache_limit(&root, &s1);
        assert_eq!(removed, 1);
        assert!(!old.exists());
        assert!(new.exists());
        assert!(total <= 1024 * 1024);
        // 不限制时不删
        let s0 = Settings { cache_limit_mb: 0, ..s };
        let (removed0, _) = enforce_cache_limit(&root, &s0);
        assert_eq!(removed0, 0);
        assert!(new.exists());
    }

    #[test]
    fn enforce_limit_cleans_only_stale_parts() {
        let root = temp_dir("stale-part");
        let s = Settings { download_dir: String::new(), cache_limit_mb: 10, proxy: String::new(), ..Settings::default() };
        let base = root.join("data").join("downloads");
        std::fs::create_dir_all(base.join("a")).unwrap();
        std::fs::create_dir_all(base.join("b")).unwrap();
        let stale = base.join("a").join("old.part");
        let fresh = base.join("b").join("new.part");
        std::fs::write(&stale, b"stale").unwrap();
        std::fs::write(&fresh, b"fresh").unwrap();
        let old_time = SystemTime::now() - Duration::from_secs(8 * 24 * 3600);
        std::fs::OpenOptions::new().write(true).open(&stale).unwrap().set_modified(old_time).unwrap();
        let (removed, _) = enforce_cache_limit(&root, &s);
        assert_eq!(removed, 0);
        assert!(!stale.exists(), "超过 7 天的过期分片应被清理");
        assert!(fresh.exists(), "近期分片应保留，避免影响正在进行的下载");
    }

    #[test]
    fn pinned_ids_toggle_and_normalize() {
        let mut s = Settings::default();
        assert!(!s.is_pinned("vc2015_x64"));
        assert!(s.toggle_pinned("vc2015_x64"));
        assert!(s.is_pinned("vc2015_x64"));
        // 重复设置不产生重复项，取消后干净移除
        s.set_pinned("vc2015_x64", true);
        assert_eq!(s.pinned_ids, vec!["vc2015_x64".to_string()]);
        assert!(!s.toggle_pinned("vc2015_x64"));
        assert!(s.pinned_ids.is_empty());
        // 旧版 settings.json 没有 pinned_ids 字段时按空列表兼容
        let root = temp_dir("pin-compat");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::write(root.join("data").join("settings.json"), r#"{"cache_limit_mb":2048,"proxy":""}"#).unwrap();
        let got = load(&root);
        assert!(got.pinned_ids.is_empty());
    }
}