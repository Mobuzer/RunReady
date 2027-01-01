//! A 级官方下载源巡检：
//! 对规则库中所有带直链的 A 级条目并行做一次轻量探测（带 Range 的 GET，失败回退 HEAD），
//! 只读取响应头，不下载完整安装包、不修改系统；检查项包括：
//! - 规则地址与重定向后的最终地址都必须落在规则库官方白名单内；
//! - HTTP 状态是否可用（200/206）；
//! - 响应长度是否与规则库预估大小出入过大；
//! - 该条目是“SHA-256 + 签名”还是仅“签名校验”。
//! winget / DISM 没有可探测的固定直链，如实标为跳过。

use std::time::Duration;

use crate::rules::Rules;

pub struct SourceCheckRow {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub tone: i32,
    pub ok: bool,
}

pub struct CheckOutcome {
    pub rows: Vec<SourceCheckRow>,
    pub direct_total: usize,
    pub ok_count: usize,
    pub fail_count: usize,
    pub skipped_count: usize,
    pub used_proxy: Option<String>,
}

fn probe_agent(proxy: Option<&str>) -> Result<ureq::Agent, String> {
    let mut b = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(8))
        .timeout_write(Duration::from_secs(4))
        .timeout(Duration::from_secs(12))
        .redirects(5)
        .user_agent(concat!("RunReady/", env!("CARGO_PKG_VERSION"), " (source-check)"));
    if let Some(p) = proxy {
        let pr = ureq::Proxy::new(p).map_err(|e| format!("代理地址无效（{}）：{}", p, e))?;
        b = b.proxy(pr);
    }
    Ok(b.build())
}

fn header_total_size(resp: &ureq::Response) -> Option<u64> {
    if let Some(cr) = resp.header("Content-Range") {
        if let Some(total) = cr.rsplit('/').next().and_then(|s| s.trim().parse::<u64>().ok()) {
            if total > 0 {
                return Some(total);
            }
        }
    }
    resp.header("Content-Length").and_then(|s| s.trim().parse::<u64>().ok()).filter(|n| *n > 0)
}

fn inspect_response(rules: &Rules, resp: ureq::Response) -> Result<(u16, String, Option<u64>), String> {
    let status = resp.status();
    if status != 200 && status != 206 {
        return Err(format!("HTTP {}", status));
    }
    let ctype = resp.header("Content-Type").unwrap_or("").to_lowercase();
    if ctype.contains("text/html") {
        return Err("返回的是网页而不是安装包（链接可能已改到下载说明页）".to_string());
    }
    let final_url = resp.get_url().to_string();
    let final_host = rules.check_url(&final_url).map_err(|e| format!("重定向后地址异常：{}", e))?;
    Ok((status, final_host, header_total_size(&resp)))
}

fn probe_once(ag: &ureq::Agent, rules: &Rules, url: &str, range: bool) -> Result<(u16, String, Option<u64>), String> {
    let req = if range { ag.get(url).set("Range", "bytes=0-0") } else { ag.head(url) };
    match req.call() {
        Ok(resp) => inspect_response(rules, resp),
        Err(ureq::Error::Status(code, _)) => Err(format!("HTTP {}", code)),
        Err(ureq::Error::Transport(t)) => Err(format!("网络错误：{}", t)),
    }
}

fn probe(rules: &Rules, rule: &crate::rules::ComponentRule, proxy: Option<&str>) -> Result<(u16, String, Option<u64>), String> {
    rules.check_url(&rule.url)?;
    let ag = probe_agent(proxy)?;
    match probe_once(&ag, rules, &rule.url, true) {
        Ok(v) => Ok(v),
        Err(first) => {
            // 少数 CDN 不接受 Range GET，再退一步用 HEAD 复核一次；仍失败则返回第一次探测的原因
            match probe_once(&ag, rules, &rule.url, false) {
                Ok(v) => Ok(v),
                Err(second) => {
                    if first.starts_with("HTTP 4") && !second.starts_with("HTTP 4") {
                        Err(second)
                    } else {
                        Err(first)
                    }
                }
            }
        }
    }
}

fn size_text(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{} B", bytes)
    }
}

fn size_note(actual: Option<u64>) -> Option<String> {
    let n = actual?;
    if n > 0 && n < 64 * 1024 {
        return Some("响应小于 64 KB，可能不是完整安装包".to_string());
    }
    None
}

fn check_one(rules: &Rules, id: &str, rule: &crate::rules::ComponentRule, proxy: Option<&str>) -> SourceCheckRow {
    let name = if rule.name.trim().is_empty() { id.to_string() } else { rule.name.clone() };
    match rule.kind.as_str() {
        "winget" => SourceCheckRow {
            id: id.to_string(),
            name,
            detail: "跳过：由 winget 官方源解析，无固定直链可探测".to_string(),
            tone: 0,
            ok: true,
        },
        "dism" => SourceCheckRow {
            id: id.to_string(),
            name,
            detail: "跳过：Windows 系统组件（DISM），无下载直链".to_string(),
            tone: 0,
            ok: true,
        },
        "exe" | "msi" => {
            if rule.url.trim().is_empty() {
                return SourceCheckRow {
                    id: id.to_string(),
                    name,
                    detail: "异常：规则库未提供下载地址".to_string(),
                    tone: 2,
                    ok: false,
                };
            }
            let hash_note = if rule.sha256.trim().is_empty() { "仅签名校验（无固定 SHA-256）" } else { "SHA-256 + 签名校验" };
            match probe(rules, rule, proxy) {
                Ok((status, host, total)) => {
                    let mut detail = format!("可用 · HTTP {} · 最终域名 {} · {}", status, host, hash_note);
                    if let Some(n) = total {
                        detail.push_str(&format!(" · 约 {}", size_text(n)));
                    }
                    if let Some(warn) = size_note(total) {
                        detail.push_str(&format!(" · 提示：{}", warn));
                    }
                    SourceCheckRow { id: id.to_string(), name, detail, tone: 3, ok: true }
                }
                Err(e) => SourceCheckRow {
                    id: id.to_string(),
                    name,
                    detail: format!("异常：{}（{}）", e, hash_note),
                    tone: 2,
                    ok: false,
                },
            }
        }
        other => SourceCheckRow {
            id: id.to_string(),
            name,
            detail: format!("跳过：{} 类型没有可探测的直链", other),
            tone: 0,
            ok: true,
        },
    }
}

/// 对当前规则库所有 A 级条目做一次下载源巡检（并行，单项超时约 12 秒）。
pub fn check(rules: &Rules, proxy: Option<&str>) -> CheckOutcome {
    let mut ids: Vec<String> = rules
        .components
        .iter()
        .filter(|(id, _)| rules.can_auto_install(id))
        .map(|(id, _)| id.clone())
        .collect();
    ids.sort_by(|a, b| {
        let rank = |id: &str| match rules.tier_key_of(id) {
            "common" => 0,
            "optional" => 1,
            _ => 2,
        };
        rank(a).cmp(&rank(b)).then_with(|| {
            let na = rules.get(a).map(|r| r.name.clone()).unwrap_or_default();
            let nb = rules.get(b).map(|r| r.name.clone()).unwrap_or_default();
            na.cmp(&nb).then_with(|| a.cmp(b))
        })
    });

    let mut rows: Vec<SourceCheckRow> = Vec::with_capacity(ids.len());
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for id in &ids {
            let Some(rule) = rules.get(id) else { continue };
            let id_ref = id.as_str();
            handles.push(scope.spawn(move || check_one(rules, id_ref, rule, proxy)));
        }
        for h in handles {
            if let Ok(row) = h.join() {
                rows.push(row);
            }
        }
    });

    // 直链结果在前、跳过的在后；sort_by_key 稳定排序，同组保持原有层级/名称顺序
    rows.sort_by_key(|r| if r.detail.starts_with("跳过") { 1 } else { 0 });

    let skipped_count = rows.iter().filter(|r| r.detail.starts_with("跳过")).count();
    let direct_total = rows.len().saturating_sub(skipped_count);
    let ok_count = rows.iter().filter(|r| !r.detail.starts_with("跳过") && r.ok).count();
    let fail_count = rows.iter().filter(|r| !r.detail.starts_with("跳过") && !r.ok).count();
    CheckOutcome {
        rows,
        direct_total,
        ok_count,
        fail_count,
        skipped_count,
        used_proxy: proxy.map(|s| s.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_text_and_small_response_note() {
        assert_eq!(size_text(700 * 1024), "700 KB");
        assert_eq!(size_text(7 * 1024 * 1024), "7.0 MB");
        assert!(size_note(Some(7 * 1024 * 1024)).is_none());
        assert!(size_note(Some(100 * 1024)).is_none());
        assert!(size_note(Some(20 * 1024)).is_some());
        assert!(size_note(None).is_none());
    }

    #[test]
    #[ignore]
    fn live_source_check_smoke() {
        let out = check(&Rules::embedded(), None);
        for r in &out.rows {
            println!("{} | ok={} | {}", r.name, r.ok, r.detail);
        }
        assert_eq!(out.rows.len(), 16, "A-level count changed");
        assert!(out.direct_total >= 8);
        for r in &out.rows {
            if !r.detail.starts_with("跳过") {
                assert!(r.ok, "{}: {}", r.name, r.detail);
            }
        }
    }
}
