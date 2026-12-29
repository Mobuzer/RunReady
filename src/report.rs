use crate::model::*;
use crate::rules::Rules;
use crate::util::*;
use chrono::Local;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn csv_cell(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn export(root: &Path, items: &[Item], rules: &Rules) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let dir = root.join("data").join("reports");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建报告目录失败：{}", e))?;
    let now = Local::now();
    let ts = now.format("%Y%m%d-%H%M%S").to_string();
    let time_str = now.format("%Y-%m-%d %H:%M:%S").to_string();
    let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "未知".to_string());
    let os = os_info();

    let mut summary = (0, 0, 0, 0);
    let mut tier_total = (0usize, 0usize, 0usize);
    let mut common_pending = 0usize;
    for it in items {
        match it.status {
            Status::Installed => summary.0 += 1,
            Status::Missing => summary.1 += 1,
            Status::Outdated => summary.2 += 1,
            Status::Unknown => summary.3 += 1,
        }
        match rules.tier_key_of(&it.id) {
            "common" => {
                tier_total.0 += 1;
                if matches!(it.status, Status::Missing | Status::Outdated) {
                    common_pending += 1;
                }
            }
            "specific" => tier_total.2 += 1,
            _ => tier_total.1 += 1,
        }
    }

    // ── JSON ──
    let mut cats_json = Vec::new();
    for c in CATS.iter() {
        let arr: Vec<serde_json::Value> = items
            .iter()
            .filter(|i| i.category == c.id)
            .map(|i| {
                serde_json::json!({
                    "id": i.id, "name": i.name, "arch": i.arch, "version": i.version,
                    "status": i.status.label(), "basis": i.basis, "path": i.path,
                    "level": i.level.label(), "tier": rules.tier_label_of(&i.id),
                    "tier_key": rules.tier_key_of(&i.id), "action": i.action
                })
            })
            .collect();
        cats_json.push(serde_json::json!({ "id": c.id, "name": c.name, "items": arr }));
    }
    let json = serde_json::json!({
        "tool": "运行环境集成助手",
        "version": env!("CARGO_PKG_VERSION"),
        "time": time_str,
        "machine": { "name": host, "os": os },
        "rules_version": rules.rules_version,
        "summary": { "total": items.len(), "installed": summary.0, "missing": summary.1, "outdated": summary.2, "unknown": summary.3 },
        "tier_summary": { "common": tier_total.0, "optional": tier_total.1, "specific": tier_total.2, "common_pending": common_pending },
        "categories": cats_json
    });
    let json_path = dir.join(format!("report-{}.json", ts));
    std::fs::write(&json_path, serde_json::to_string_pretty(&json).unwrap_or_default()).map_err(|e| format!("写 JSON 报告失败：{}", e))?;

    // ── HTML ──
    let mut h = String::new();
    let _ = write!(
        h,
        r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><title>运行环境报告 {time}</title>
<style>
*{{box-sizing:border-box}}
body{{margin:0;background:#fff;color:#111;font-family:"Microsoft YaHei UI","Microsoft YaHei",sans-serif;padding:40px 48px;}}
h1{{font-size:24px;font-weight:700;margin:0 0 6px;}}
.sub{{color:#666;font-size:13px;margin-bottom:22px;}}
.sum{{display:flex;gap:10px;flex-wrap:wrap;margin-bottom:26px;}}
.pill{{border:1px solid #d9d9d9;border-radius:999px;padding:6px 14px;font-size:13px;}}
.pill b{{font-weight:600;margin-left:4px;}}
.cat{{margin:26px 0 10px;font-size:17px;font-weight:600;border-bottom:1px solid #e5e5e5;padding-bottom:8px;}}
table{{width:100%;border-collapse:collapse;font-size:13px;}}
th{{text-align:left;color:#777;font-weight:500;padding:8px 10px;border-bottom:1px solid #e5e5e5;white-space:nowrap;}}
td{{padding:9px 10px;border-bottom:1px solid #efefef;vertical-align:top;}}
.st{{display:inline-block;border-radius:6px;padding:2px 8px;font-size:12px;white-space:nowrap;}}
.s0{{background:#f1f1f1;color:#333;}}
.s1{{background:#111;color:#fff;}}
.s2{{background:#fafafa;color:#888;border:1px dashed #cfcfcf;}}
.s3{{border:1px solid #111;color:#111;}}
.mono{{font-family:Consolas,"Courier New",monospace;font-size:12px;color:#555;word-break:break-all;}}
.foot{{margin-top:34px;color:#888;font-size:12px;border-top:1px solid #e5e5e5;padding-top:12px;}}
</style></head><body>"#,
        time = esc(&time_str)
    );
    let _ = write!(h, "<h1>运行环境报告</h1><div class=\"sub\">生成时间：{}　·　主机：{}　·　系统：{}　·　规则库 v{}　·　只读扫描，未修改系统</div>", esc(&time_str), esc(&host), esc(&os), esc(&rules.rules_version));
    let _ = write!(
        h,
        "<div class=\"sum\"><span class=\"pill\">共<b>{}</b></span><span class=\"pill\">已安装<b>{}</b></span><span class=\"pill\">缺失<b>{}</b></span><span class=\"pill\">可更新<b>{}</b></span><span class=\"pill\">未知<b>{}</b></span><span class=\"pill\">常用<b>{}</b></span><span class=\"pill\">按需<b>{}</b></span><span class=\"pill\">特定<b>{}</b></span><span class=\"pill\">常用待补<b>{}</b></span></div>",
        items.len(), summary.0, summary.1, summary.2, summary.3, tier_total.0, tier_total.1, tier_total.2, common_pending
    );
    for c in CATS.iter() {
        let list: Vec<&Item> = items.iter().filter(|i| i.category == c.id).collect();
        if list.is_empty() {
            continue;
        }
        let _ = write!(h, "<div class=\"cat\">{}　{}</div>", esc(c.code), esc(c.name));
        let _ = write!(h, "<table><tr><th style=\"width:22%\">条目</th><th style=\"width:8%\">状态</th><th style=\"width:7%\">架构</th><th style=\"width:12%\">版本</th><th style=\"width:7%\">级别</th><th style=\"width:7%\">档位</th><th>检测依据</th></tr>");
        for i in list {
            let _ = write!(
                h,
                "<tr><td><b>{}</b><div class=\"mono\">{}</div></td><td><span class=\"st s{}\">{}</span></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"mono\">{}</td></tr>",
                esc(&i.name),
                esc(if i.action.is_empty() { "" } else { &i.action }),
                i.status.tone(),
                esc(i.status.label()),
                esc(&i.arch),
                esc(if i.version.is_empty() { "—" } else { &i.version }),
                esc(i.level.label()),
                esc(rules.tier_label_of(&i.id)),
                esc(&i.basis)
            );
        }
        let _ = write!(h, "</table>");
    }
    let _ = write!(h, "<div class=\"foot\">由「运行环境集成助手」导出 · 本报告仅包含只读检测结果 · 默认无遥测、不上传</div></body></html>");
    let html_path = dir.join(format!("report-{}.html", ts));
    std::fs::write(&html_path, h).map_err(|e| format!("写 HTML 报告失败：{}", e))?;

    // ── CSV（带 BOM，方便 Excel 直接打开中文不乱码）──
    let mut c = String::from("\u{feff}分类编号,分类,条目ID,条目,状态,架构,版本,处置级别,常见程度,检测依据,安装位置,建议操作\r\n");
    for cat in CATS.iter() {
        for i in items.iter().filter(|i| i.category == cat.id) {
            let row = [
                cat.code.to_string(),
                cat.name.to_string(),
                i.id.clone(),
                i.name.clone(),
                i.status.label().to_string(),
                i.arch.clone(),
                if i.version.is_empty() { "—".to_string() } else { i.version.clone() },
                i.level.label().to_string(),
                rules.tier_label_of(&i.id).to_string(),
                i.basis.clone(),
                if i.path.is_empty() { "—".to_string() } else { i.path.clone() },
                i.action.clone(),
            ]
            .iter()
            .map(|s| csv_cell(s))
            .collect::<Vec<_>>()
            .join(",");
            c.push_str(&row);
            c.push_str("\r\n");
        }
    }
    let csv_path = dir.join(format!("report-{}.csv", ts));
    std::fs::write(&csv_path, c).map_err(|e| format!("写 CSV 报告失败：{}", e))?;
    Ok((json_path, html_path, csv_path))
}