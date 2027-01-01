//! 官方最新版本实时探测（混合模式）：
//! 扫描时并行查询 8 类组件的官方最新版本；成功标记“官方实时”，
//! 查询超时/失败/无接口则回退规则库静态最新版并标记“规则库兜底”。

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::rules::Rules;
use crate::util::ver_key;

const MAX_BODY: usize = 4 * 1024 * 1024;
const TTL_OK: Duration = Duration::from_secs(30 * 60);
const TTL_ERR: Duration = Duration::from_secs(90);
/// 磁盘缓存中的官方实时结果：6 小时内优先复用，避免每次启动都联网
const PERSIST_TTL_OK: u64 = 6 * 3600;
/// 联网失败时，最多用 7 天内的上次官方实时结果兜底
const PERSIST_TTL_STALE: u64 = 7 * 24 * 3600;
/// 磁盘缓存文件保留 30 天，过期条目在写入时裁剪
const PERSIST_KEEP: u64 = 30 * 24 * 3600;

#[derive(Clone, Debug)]
pub struct LiveResult {
    pub latest: String,
    /// "live" 官方实时 / "cached" 本地持久化缓存 / "fallback" 规则库兜底
    pub source: String,
    pub note: String,
}

fn cache() -> &'static Mutex<HashMap<String, (Instant, Result<String, String>)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, Result<String, String>)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn agent(proxy: Option<&str>, redirects: u32, overall_secs: u64) -> Result<ureq::Agent, String> {
    let mut b = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(4))
        .timeout_read(Duration::from_secs(6))
        .timeout_write(Duration::from_secs(4))
        .timeout(Duration::from_secs(overall_secs))
        .redirects(redirects)
        .user_agent(concat!("RunReady/", env!("CARGO_PKG_VERSION"), " (live-check)"));
    if let Some(p) = proxy {
        let pr = ureq::Proxy::new(p).map_err(|e| format!("代理地址无效（{}）：{}", p, e))?;
        b = b.proxy(pr);
    }
    Ok(b.build())
}

fn fetch_text(url: &str, proxy: Option<&str>, redirects: u32, overall_secs: u64) -> Result<String, String> {
    let ag = agent(proxy, redirects, overall_secs)?;
    let resp = ag
        .get(url)
        .set("Accept", "text/html,application/json,application/atom+xml,*/*")
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(code, _) => format!("HTTP {}", code),
            ureq::Error::Transport(t) => format!("网络错误：{}", t),
        })?;
    let mut buf = Vec::new();
    resp.into_reader()
        .take((MAX_BODY + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取响应失败：{}", e))?;
    if buf.len() > MAX_BODY {
        return Err("响应内容过大".to_string());
    }
    Ok(String::from_utf8_lossy(&buf).to_string())
}

fn read_version_at(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut end = 0usize;
    while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
        end += 1;
    }
    let v = s[..end].trim_matches('.');
    if v.is_empty() || !v.contains('.') || !v.as_bytes()[0].is_ascii_digit() || !v.as_bytes()[v.len() - 1].is_ascii_digit() {
        return None;
    }
    Some(v.to_string())
}

/// .NET 官方发布元数据 releases.json：取 latest-release / latest-runtime
pub fn parse_dotnet(text: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    for key in ["latest-release", "latest-runtime"] {
        if let Some(s) = v.get(key).and_then(|x| x.as_str()) {
            let s = s.trim();
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

/// EdgeUpdates 企业接口：Edge Stable x64 最新稳定版（WebView2 Evergreen 与其同版本）
pub fn parse_webview2(text: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let arr = v.as_array()?;
    let mut best: Option<String> = None;
    for p in arr {
        if p.get("Product").and_then(|x| x.as_str()) != Some("Stable") {
            continue;
        }
        let Some(rels) = p.get("Releases").and_then(|x| x.as_array()) else { continue };
        for r in rels {
            let platform = r.get("Platform").and_then(|x| x.as_str()).unwrap_or("");
            let arch = r.get("Architecture").and_then(|x| x.as_str()).unwrap_or("");
            if !platform.eq_ignore_ascii_case("Windows") || !arch.eq_ignore_ascii_case("x64") {
                continue;
            }
            let Some(ver) = r.get("ProductVersion").and_then(|x| x.as_str()) else { continue };
            let ver = ver.trim();
            if read_version_at(ver).as_deref() != Some(ver) {
                continue;
            }
            let better = match &best {
                None => true,
                Some(b) => ver_key(ver) > ver_key(b),
            };
            if better {
                best = Some(ver.to_string());
            }
        }
    }
    best
}

/// Adoptium Temurin 最新 LTS JRE 的 assets 列表
pub fn parse_adoptium(text: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let arr = v.as_array()?;
    for a in arr {
        if let Some(sem) = a.get("version").and_then(|x| x.get("semver")).and_then(|x| x.as_str()) {
            let sem = sem.split('+').next().unwrap_or("").trim();
            if read_version_at(sem).as_deref() == Some(sem) {
                return Some(sem.to_string());
            }
        }
    }
    None
}

pub fn parse_adoptium_lts(text: &str) -> Option<u32> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    v.get("most_recent_lts").and_then(|x| x.as_u64()).map(|n| n as u32)
}

/// python.org FTP 目录列表：取最大的稳定版 x.y.z（忽略 rc/a/b/dev 目录）
pub fn parse_python(text: &str) -> Option<String> {
    let mut best: Option<String> = None;
    let mut rest = text;
    while let Some(i) = rest.find("href=\"") {
        rest = &rest[i + 6..];
        let Some(j) = rest.find('"') else { break };
        let href = rest[..j].trim().trim_end_matches('/');
        rest = &rest[j + 1..];
        let parts: Vec<&str> = href.split('.').collect();
        if parts.len() != 3 || href.len() > 20 {
            continue;
        }
        if !parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) {
            continue;
        }
        if parts[0] != "3" {
            continue;
        }
        let better = match &best {
            None => true,
            Some(b) => ver_key(href) > ver_key(b),
        };
        if better {
            best = Some(href.to_string());
        }
    }
    best
}

/// NVIDIA CUDA Toolkit 下载页标题：CUDA Toolkit 13.5.1 Downloads
pub fn parse_cuda(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let title_start = lower.find("<title>")?;
    let title_end = lower[title_start..].find("</title>")? + title_start;
    let title = &text[title_start..title_end];
    let i = title.find("CUDA Toolkit ")?;
    read_version_at(title[i + "CUDA Toolkit ".len()..].trim_start())
}

/// 微软官方 winget-pkgs 仓库提交 Atom 流：Microsoft.VCRedist.2015+.x64 version 14.x
pub fn parse_vc_atom(text: &str, arch: &str) -> Option<String> {
    let needle = format!("Microsoft.VCRedist.2015+.{} version ", arch);
    let i = text.find(&needle)?;
    read_version_at(text[i + needle.len()..].trim_start())
}

/// GitHub Releases 最新正式标签：v2.56.1.windows.2 → 2.56.1.2
pub fn parse_git_tag(location: &str) -> Option<String> {
    let idx = location.find("/releases/tag/")?;
    let rest = &location[idx + "/releases/tag/".len()..];
    let tag = rest.split(['?', '#', '/']).next()?.trim().trim_start_matches(['v', 'V']);
    let norm = tag.replace(".windows.", ".");
    let v = read_version_at(&norm)?;
    if v == norm {
        Some(v)
    } else {
        None
    }
}

fn check_provider(provider: &str, param: &str, proxy: Option<&str>) -> Result<String, String> {
    match provider {
        "dotnet" => {
            let url = format!("https://builds.dotnet.microsoft.com/dotnet/release-metadata/{}/releases.json", param);
            let body = fetch_text(&url, proxy, 3, 10)?;
            parse_dotnet(&body).ok_or_else(|| "官方元数据中未找到最新版本号".to_string())
        }
        "webview2" => {
            let body = fetch_text("https://edgeupdates.microsoft.com/api/products?view=enterprise", proxy, 3, 10)?;
            parse_webview2(&body).ok_or_else(|| "Edge 更新接口中未找到稳定版版本号".to_string())
        }
        "adoptium" => {
            let info = fetch_text("https://api.adoptium.net/v3/info/available_releases", proxy, 3, 10)?;
            let lts = parse_adoptium_lts(&info).ok_or_else(|| "Adoptium 接口中未找到最新 LTS 版本".to_string())?;
            let url = format!(
                "https://api.adoptium.net/v3/assets/latest/{}/hotspot?architecture=x64&image_type=jre&os=windows",
                lts
            );
            let body = fetch_text(&url, proxy, 3, 10)?;
            parse_adoptium(&body).ok_or_else(|| "Adoptium 资产列表中未找到 JRE 版本号".to_string())
        }
        "python" => {
            let body = fetch_text("https://www.python.org/ftp/python/", proxy, 3, 10)?;
            parse_python(&body).ok_or_else(|| "python.org 目录中未解析到稳定版".to_string())
        }
        "cuda" => {
            let body = fetch_text("https://developer.nvidia.com/cuda-downloads", proxy, 3, 10)?;
            parse_cuda(&body).ok_or_else(|| "NVIDIA 下载页中未解析到版本号".to_string())
        }
        "vc_redist" => {
            let arch = if param == "x86" { "x86" } else { "x64" };
            let url = format!(
                "https://github.com/microsoft/winget-pkgs/commits/master/manifests/m/Microsoft/VCRedist/2015%2B/{}.atom",
                arch
            );
            let body = fetch_text(&url, proxy, 3, 10)?;
            parse_vc_atom(&body, arch).ok_or_else(|| "微软官方清单提交记录中未解析到版本号".to_string())
        }
        "git" => {
            let ag = agent(proxy, 0, 10)?;
            let resp = match ag.get("https://github.com/git-for-windows/git/releases/latest").call() {
                Ok(r) => r,
                Err(ureq::Error::Status(code, r)) if (300..400).contains(&code) => r,
                Err(ureq::Error::Status(code, _)) => return Err(format!("HTTP {}", code)),
                Err(ureq::Error::Transport(t)) => return Err(format!("网络错误：{}", t)),
            };
            let loc = resp.header("Location").unwrap_or("").to_string();
            parse_git_tag(&loc).ok_or_else(|| format!("未识别到 Git 最新正式版标签（{}）", if loc.is_empty() { "空" } else { &loc }))
        }
        "dx9" => Err("微软未提供可实时查询的 DirectX 9 最新版接口".to_string()),
        other => Err(format!("未知的实时检测提供方：{}", other)),
    }
}

fn is_transient_live_error(e: &str) -> bool {
    if e.contains("HTTP 4") || e.contains("微软未提供") || e.contains("未知的实时检测提供方") || e.contains("未识别到") {
        return false;
    }
    e.contains("网络错误")
        || e.contains("读取响应失败")
        || e.contains("timed out")
        || e.contains("Connection")
        || e.contains("HTTP 5")
        || e.contains("tls")
        || e.contains("os error")
}

fn cached_check(key: &str, provider: &str, param: &str, proxy: Option<&str>) -> Result<String, String> {
    if let Ok(map) = cache().lock() {
        if let Some((at, res)) = map.get(key) {
            let ttl = if res.is_ok() { TTL_OK } else { TTL_ERR };
            if at.elapsed() < ttl {
                return res.clone();
            }
        }
    }
    let mut fresh = check_provider(provider, param, proxy);
    // 并行查询时偶发 TLS 握手失败/连接超时：网络类错误错峰重试一次，再决定是否回退规则库
    if let Err(ref e) = fresh {
        if is_transient_live_error(e) {
            std::thread::sleep(Duration::from_millis(650));
            fresh = check_provider(provider, param, proxy);
        }
    }
    if let Ok(mut map) = cache().lock() {
        map.insert(key.to_string(), (Instant::now(), fresh.clone()));
    }
    fresh
}

fn now_epoch() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn live_cache_file(root: &Path) -> PathBuf {
    root.join("data").join("live_cache.json")
}

fn read_disk_cache(root: Option<&Path>) -> HashMap<String, (u64, String)> {
    let Some(root) = root else { return HashMap::new() };
    let Ok(text) = std::fs::read_to_string(live_cache_file(root)) else { return HashMap::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return HashMap::new() };
    let Some(entries) = v.get("entries").and_then(|x| x.as_object()) else { return HashMap::new() };
    let now = now_epoch();
    let mut out = HashMap::new();
    for (k, item) in entries {
        let Some(ts) = item.get("saved_at").and_then(|x| x.as_u64()) else { continue };
        let Some(ver) = item.get("version").and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty()) else { continue };
        // 忽略未来时间戳（避免系统时间回拨导致缓存长期有效）
        if ts > now.saturating_add(300) {
            continue;
        }
        out.insert(k.clone(), (ts, ver.to_string()));
    }
    out
}

fn write_disk_cache(root: &Path, updates: &HashMap<String, String>) {
    if updates.is_empty() {
        return;
    }
    let now = now_epoch();
    let mut map = read_disk_cache(Some(root));
    for (k, ver) in updates {
        if !ver.trim().is_empty() {
            map.insert(k.clone(), (now, ver.trim().to_string()));
        }
    }
    map.retain(|_, (ts, _)| now.saturating_sub(*ts) <= PERSIST_KEEP);
    let mut entries = serde_json::Map::new();
    for (k, (ts, ver)) in map {
        entries.insert(k, serde_json::json!({ "saved_at": ts, "version": ver }));
    }
    let body = serde_json::json!({ "schema": 1, "entries": entries });
    let path = live_cache_file(root);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, body.to_string()).is_ok() {
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

fn provider_label(provider: &str) -> &'static str {
    match provider {
        "dotnet" => ".NET 官方发布元数据",
        "webview2" => "EdgeUpdates 官方更新接口",
        "adoptium" => "Adoptium 官方 API（最新 LTS JRE）",
        "python" => "python.org 官方目录",
        "cuda" => "NVIDIA CUDA 官方下载页",
        "vc_redist" => "微软官方 winget-pkgs 清单",
        "git" => "GitHub git-for-windows 最新正式版",
        "dx9" => "DirectX 官方页面",
        _ => "官方接口",
    }
}

/// 并行探测所有启用 live_check 的组件；返回按组件 id 索引的结果
#[allow(dead_code)]
pub fn run(rules: &Rules, proxy: Option<&str>) -> HashMap<String, LiveResult> {
    run_with_root(rules, proxy, None)
}

pub struct ProviderCheck {
    pub key: String,
    pub label: String,
    pub ok: bool,
    /// 官方明确没有实时查询接口、按设计回退规则库静态版本的源（不计入异常）
    pub skipped: bool,
    pub detail: String,
}

/// 维护者自检：绕过内存/磁盘缓存，直接请求每个实时源并解析一次，用来发现官方页面/接口改版。
pub fn probe_providers(rules: &Rules, proxy: Option<&str>) -> Vec<ProviderCheck> {
    let mut seen = std::collections::HashSet::new();
    let mut tasks: Vec<(String, String, String, String)> = Vec::new();
    for rule in rules.components.values() {
        let lc = &rule.live_check;
        if !lc.enabled || lc.provider.trim().is_empty() {
            continue;
        }
        let provider = lc.provider.trim().to_string();
        let param = lc.param.trim().to_string();
        let key = format!("{}|{}", provider, param);
        if !seen.insert(key.clone()) {
            continue;
        }
        let base = provider_label(&provider);
        let label = if param.is_empty() || matches!(param.as_str(), "static" | "latest" | "stable" | "lts") {
            base.to_string()
        } else {
            format!("{}（{}）", base, param)
        };
        tasks.push((key, provider, param, label));
    }
    tasks.sort_by(|a, b| a.0.cmp(&b.0));
    let proxy_owned = proxy.map(|s| s.to_string());
    let mut out: Vec<ProviderCheck> = std::thread::scope(|s| {
        let handles: Vec<_> = tasks
            .into_iter()
            .map(|(key, provider, param, label)| {
                let proxy_owned = proxy_owned.clone();
                s.spawn(move || {
                    let mut r = check_provider(&provider, &param, proxy_owned.as_deref());
                    if let Err(ref e) = r {
                        if is_transient_live_error(e) {
                            std::thread::sleep(Duration::from_millis(500));
                            r = check_provider(&provider, &param, proxy_owned.as_deref());
                        }
                    }
                    match r {
                        Ok(v) => ProviderCheck {
                            key,
                            label,
                            ok: true,
                            skipped: false,
                            detail: format!("实时解析正常 · 最新版本 {}", v),
                        },
                        Err(e) if e.contains("未提供可实时查询") => ProviderCheck {
                            key,
                            label,
                            ok: false,
                            skipped: true,
                            detail: format!("官方无实时接口，按规则库静态版本兜底：{}", e),
                        },
                        Err(e) => ProviderCheck {
                            key,
                            label,
                            ok: false,
                            skipped: false,
                            detail: format!("实时解析失败，已回退规则库：{}", e),
                        },
                    }
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

enum Fetched {
    /// 本次联网实时获取
    Live(String),
    /// 磁盘缓存中的上次官方实时结果（秒数表示缓存年龄）
    Cached(String, u64),
}

/// 带本地持久化缓存的实时探测入口：6 小时内复用磁盘缓存；
/// 联网失败时用 7 天内上次官方实时结果兜底；都没有才回退规则库静态版本。
pub fn run_with_root(rules: &Rules, proxy: Option<&str>, root: Option<&Path>) -> HashMap<String, LiveResult> {
    let mut tasks: Vec<(String, String, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for rule in rules.components.values() {
        let lc = &rule.live_check;
        if !lc.enabled || lc.provider.trim().is_empty() {
            continue;
        }
        let key = format!("{}|{}", lc.provider.trim(), lc.param.trim());
        if seen.insert(key.clone()) {
            tasks.push((key, lc.provider.trim().to_string(), lc.param.trim().to_string()));
        }
    }
    let disk = read_disk_cache(root);
    let now = now_epoch();
    let mut fetched: HashMap<String, Result<Fetched, String>> = HashMap::new();
    let mut to_fetch: Vec<(String, String, String)> = Vec::new();
    for (key, provider, param) in tasks {
        if let Some((ts, ver)) = disk.get(&key) {
            let age = now.saturating_sub(*ts);
            if age <= PERSIST_TTL_OK {
                fetched.insert(key, Ok(Fetched::Cached(ver.clone(), age)));
                continue;
            }
        }
        to_fetch.push((key, provider, param));
    }
    if !to_fetch.is_empty() {
        let proxy_owned = proxy.map(|s| s.to_string());
        let raw: Vec<(String, Result<String, String>)> = std::thread::scope(|s| {
            let handles: Vec<_> = to_fetch
                .into_iter()
                .map(|(key, provider, param)| {
                    let proxy_owned = proxy_owned.clone();
                    s.spawn(move || {
                        let r = cached_check(&key, &provider, &param, proxy_owned.as_deref());
                        (key, r)
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        for (key, r) in raw {
            let item = match r {
                Ok(ver) => Ok(Fetched::Live(ver)),
                Err(e) => {
                    if let Some((ts, ver)) = disk.get(&key) {
                        let age = now.saturating_sub(*ts);
                        if age <= PERSIST_TTL_STALE {
                            Ok(Fetched::Cached(ver.clone(), age))
                        } else {
                            Err(e)
                        }
                    } else {
                        Err(e)
                    }
                }
            };
            fetched.insert(key, item);
        }
    }

    let mut out = HashMap::new();
    let mut updates: HashMap<String, String> = HashMap::new();
    for (id, rule) in &rules.components {
        let lc = &rule.live_check;
        if !lc.enabled || lc.provider.trim().is_empty() {
            continue;
        }
        let key = format!("{}|{}", lc.provider.trim(), lc.param.trim());
        match fetched.get(&key) {
            Some(Ok(Fetched::Live(ver))) => {
                updates.insert(key.clone(), ver.clone());
                out.insert(
                    id.clone(),
                    LiveResult {
                        latest: ver.clone(),
                        source: "live".to_string(),
                        note: provider_label(lc.provider.trim()).to_string(),
                    },
                );
            }
            Some(Ok(Fetched::Cached(ver, age))) => {
                let age_txt = if *age < 60 {
                    "刚刚".to_string()
                } else if *age < 3600 {
                    format!("{} 分钟前", age / 60)
                } else {
                    format!("{} 小时前", age / 3600)
                };
                let note = if *age <= PERSIST_TTL_OK {
                    format!("本地缓存（{}） · {}", age_txt, provider_label(lc.provider.trim()))
                } else {
                    format!("上次官方实时结果（{}，未联网复核） · {}", age_txt, provider_label(lc.provider.trim()))
                };
                out.insert(
                    id.clone(),
                    LiveResult {
                        latest: ver.clone(),
                        source: "cached".to_string(),
                        note,
                    },
                );
            }
            Some(Err(e)) => {
                out.insert(
                    id.clone(),
                    LiveResult {
                        latest: rule.latest.trim().to_string(),
                        source: "fallback".to_string(),
                        note: e.clone(),
                    },
                );
            }
            None => {}
        }
    }
    if let Some(root) = root {
        write_disk_cache(root, &updates);
    }
    out
}

/// Python 动态下载地址（仅当 live 检测到合法稳定版本号时使用）
pub fn python_url(version: &str) -> String {
    format!("https://www.python.org/ftp/python/{0}/python-{0}-amd64.exe", version)
}

pub fn is_valid_python_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_live_error_classification() {
        assert!(is_transient_live_error("读取响应失败：连接方在一段时间后没有正确答复 (os error 10060)"));
        assert!(is_transient_live_error("网络错误：Connection Failed: tls connection init failed: unexpected end of file"));
        assert!(is_transient_live_error("HTTP 503 Service Unavailable"));
        assert!(!is_transient_live_error("HTTP 404 Not Found"));
        assert!(!is_transient_live_error("微软未提供可实时查询的 DirectX 9 最新版接口"));
        assert!(!is_transient_live_error("未识别到 Git 最新正式版标签"));
    }

    #[test]
    fn disk_cache_roundtrip_and_prunes_old_entries() {
        let dir = std::env::temp_dir().join(format!("runready-live-cache-test-{}-{}", std::process::id(), now_epoch()));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        let mut up = HashMap::new();
        up.insert("python|".to_string(), "3.99.1".to_string());
        write_disk_cache(&dir, &up);
        let map = read_disk_cache(Some(&dir));
        assert_eq!(map.get("python|").map(|(_, v)| v.as_str()), Some("3.99.1"));

        // 超过 30 天的旧条目在下次写入时被裁剪，新更新保留
        let now = now_epoch();
        let body = serde_json::json!({
            "schema": 1,
            "entries": {
                "python|": { "saved_at": 1, "version": "3.0.0" },
                "git|": { "saved_at": now, "version": "2.0.0" }
            }
        });
        std::fs::write(live_cache_file(&dir), body.to_string()).unwrap();
        let mut up2 = HashMap::new();
        up2.insert("dotnet|8.0".to_string(), "8.0.99".to_string());
        write_disk_cache(&dir, &up2);
        let map = read_disk_cache(Some(&dir));
        assert!(!map.contains_key("python|"));
        assert!(map.contains_key("git|"));
        assert_eq!(map.get("dotnet|8.0").map(|(_, v)| v.as_str()), Some("8.0.99"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_dotnet_metadata() {
        let s = r#"{"channel-version":"8.0","latest-release":"8.0.34","latest-runtime":"8.0.34"}"#;
        assert_eq!(parse_dotnet(s).as_deref(), Some("8.0.34"));
    }

    #[test]
    fn parses_webview2_stable_x64() {
        let s = r#"[{"Product":"Beta","Releases":[{"Platform":"Windows","Architecture":"x64","ProductVersion":"200.0.1.1"}]},
        {"Product":"Stable","Releases":[{"Platform":"Windows","Architecture":"x64","ProductVersion":"159.0.4402.78"},{"Platform":"Windows","Architecture":"x86","ProductVersion":"159.0.4402.99"}]}]"#;
        assert_eq!(parse_webview2(s).as_deref(), Some("159.0.4402.78"));
    }

    #[test]
    fn parses_adoptium_semver() {
        let s = r#"[{"version":{"semver":"25.0.5+100000002.0.LTS"}}]"#;
        assert_eq!(parse_adoptium(s).as_deref(), Some("25.0.5"));
        assert_eq!(parse_adoptium_lts(r#"{"most_recent_lts":25}"#), Some(25));
    }

    #[test]
    fn parses_python_stable_only() {
        let s = r#"<a href="3.14.9/">3.14.9/</a><a href="3.15.3/">3.15.3/</a><a href="3.16.0rc1/">3.16.0rc1/</a><a href="2.7.18/">2.7.18/</a>"#;
        assert_eq!(parse_python(s).as_deref(), Some("3.15.3"));
    }

    #[test]
    fn parses_cuda_title() {
        let s = "<html><head><title>CUDA Toolkit 13.5.1 Downloads | NVIDIA Developer</title></head></html>";
        assert_eq!(parse_cuda(s).as_deref(), Some("13.5.1"));
    }

    #[test]
    fn parses_vc_atom_and_git_tag() {
        let s = "<entry><title>Added 1 tag: Microsoft.VCRedist.2015+.x64 version 14.52.37029.0 (#518…</title></entry>";
        assert_eq!(parse_vc_atom(s, "x64").as_deref(), Some("14.52.37029.0"));
        assert_eq!(parse_git_tag("https://github.com/git-for-windows/git/releases/tag/v2.56.1.windows.2").as_deref(), Some("2.56.1.2"));
    }

    #[test]
    fn validates_python_url_version() {
        assert!(is_valid_python_version("3.15.3"));
        assert!(!is_valid_python_version("3.15.3rc1"));
        assert_eq!(python_url("3.15.3"), "https://www.python.org/ftp/python/3.15.3/python-3.15.3-amd64.exe");
    }

    /// 离线回归样本：用固定的官方响应样本锁定当前解析契约，不依赖联网。
    /// 官方页面/接口改版后如果这里先失败，就能在发版前发现并更新解析器。
    #[test]
    fn offline_fixture_samples_lock_provider_shapes() {
        let dotnet = include_str!("../tests/fixtures/live/dotnet_releases.json");
        assert_eq!(parse_dotnet(dotnet).as_deref(), Some("8.0.34"));
        // 缺 latest-release 时仍能回退 latest-runtime
        assert_eq!(parse_dotnet(r#"{"latest-runtime":"8.0.35"}"#).as_deref(), Some("8.0.35"));
        assert_eq!(parse_dotnet("{}"), None);
        assert_eq!(parse_dotnet("not json"), None);

        let edge = include_str!("../tests/fixtures/live/edge_products.json");
        assert_eq!(parse_webview2(edge).as_deref(), Some("141.0.3537.85"));
        assert_eq!(parse_webview2("[]"), None);
        assert_eq!(parse_webview2(r#"{"unexpected":true}"#), None);

        let lts = include_str!("../tests/fixtures/live/adoptium_available_releases.json");
        assert_eq!(parse_adoptium_lts(lts), Some(25));
        let assets = include_str!("../tests/fixtures/live/adoptium_latest_assets.json");
        assert_eq!(parse_adoptium(assets).as_deref(), Some("25.0.1"));
        assert_eq!(parse_adoptium("[]"), None);

        let py = include_str!("../tests/fixtures/live/python_index.html");
        assert_eq!(parse_python(py).as_deref(), Some("3.15.3"));
        // 目录页结构变化（不再有 href="x.y.z"）时返回 None，交给上层回退规则库
        assert_eq!(parse_python("<html><body>moved</body></html>"), None);

        let cuda = include_str!("../tests/fixtures/live/cuda_downloads.html");
        assert_eq!(parse_cuda(cuda).as_deref(), Some("13.5.1"));
        assert_eq!(parse_cuda("<html><title>NVIDIA</title></html>"), None);

        let vc_atom = include_str!("../tests/fixtures/live/vc_redist_x64.atom");
        assert_eq!(parse_vc_atom(vc_atom, "x64").as_deref(), Some("14.52.37029.0"));
        assert_eq!(parse_vc_atom(vc_atom, "x86").as_deref(), Some("14.52.37029.0"));
        assert_eq!(parse_vc_atom("<feed></feed>", "x64"), None);

        assert_eq!(
            parse_git_tag("https://github.com/git-for-windows/git/releases/tag/v2.56.1.windows.2").as_deref(),
            Some("2.56.1.2")
        );
        assert_eq!(parse_git_tag("https://github.com/git-for-windows/git/releases/tag/not-a-version"), None);
        assert_eq!(parse_git_tag("https://github.com/git-for-windows/git"), None);
    }

    #[test]
    fn embedded_rules_live_providers_are_all_known() {
        let rules = Rules::embedded();
        let mut seen = std::collections::HashSet::new();
        for (id, rule) in &rules.components {
            let lc = &rule.live_check;
            if !lc.enabled || lc.provider.trim().is_empty() {
                continue;
            }
            let p = lc.provider.trim();
            assert!(
                matches!(p, "dotnet" | "webview2" | "adoptium" | "python" | "cuda" | "vc_redist" | "git" | "dx9"),
                "规则 {} 启用了未知实时源 {}（自检会报未知提供方）",
                id,
                p
            );
            seen.insert(p.to_string());
        }
        assert!(seen.len() >= 8, "内置规则启用的实时源数量异常：{:?}", seen);
        // DirectX 9 没有官方实时接口，属于按设计回退规则库的预期情况
        assert!(check_provider("dx9", "", None).unwrap_err().contains("未提供可实时查询"));
    }

    #[test]
    #[ignore]
    fn live_smoke_all_providers() {
        let rules = Rules::embedded();
        let res = run(&rules, None);
        for id in [
            "vc2015_x64", "vc2015_x86", "dotnet8_desktop", "dotnet8_aspnet", "dotnet9_desktop",
            "dotnet6_desktop", "webview2", "cuda_toolkit", "java_jre", "python3", "git", "dx9",
        ] {
            match res.get(id) {
                Some(v) => println!("{} => {} [{}] {}", id, v.latest, v.source, v.note),
                None => println!("{} => MISSING", id),
            }
        }
        for id in [
            "vc2015_x64", "vc2015_x86", "dotnet8_desktop", "dotnet8_aspnet", "dotnet9_desktop",
            "dotnet6_desktop", "webview2", "cuda_toolkit", "java_jre", "python3", "git",
        ] {
            assert_eq!(res.get(id).map(|v| v.source.as_str()), Some("live"), "{} should be live", id);
            assert!(!res.get(id).map(|v| v.latest.is_empty()).unwrap_or(true), "{} version empty", id);
        }
        assert_eq!(res.get("dx9").map(|v| v.source.as_str()), Some("fallback"));
        assert_eq!(res.get("dx9").map(|v| v.latest.as_str()), Some("9.29.1974"));
    }
}
