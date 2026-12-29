use crate::i18n;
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
    std::fs::create_dir_all(&dir).map_err(|e| i18n::tx(&format!("创建报告目录失败：{}", e)))?;
    let now = Local::now();
    let ts = now.format("%Y%m%d-%H%M%S").to_string();
    let time_str = now.format("%Y-%m-%d %H:%M:%S").to_string();
    let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| i18n::tr("未知", "Unknown").to_string());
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
                    "id": i.id, "name": i18n::tx(&i.name), "arch": i.arch, "version": i.version,
                    "status": i18n::tx(i.status.label()), "basis": i18n::tx(&i.basis), "path": i.path,
                    "level": i.level.label(), "tier": i18n::tx(rules.tier_label_of(&i.id)),
                    "tier_key": rules.tier_key_of(&i.id), "action": i18n::tx(&i.action)
                })
            })
            .collect();
        cats_json.push(serde_json::json!({ "id": c.id, "name": i18n::tx(c.name), "items": arr }));
    }
    let json = serde_json::json!({
        "tool": i18n::tr("运行环境集成助手", "Runtime Environment Assistant"),
        "version": env!("CARGO_PKG_VERSION"),
        "time": time_str,
        "machine": { "name": host, "os": os },
        "rules_version": rules.rules_version,
        "summary": { "total": items.len(), "installed": summary.0, "missing": summary.1, "outdated": summary.2, "unknown": summary.3 },
        "tier_summary": { "common": tier_total.0, "optional": tier_total.1, "specific": tier_total.2, "common_pending": common_pending },
        "categories": cats_json
    });
    let json_path = dir.join(format!("report-{}.json", ts));
    std::fs::write(&json_path, serde_json::to_string_pretty(&json).unwrap_or_default()).map_err(|e| i18n::tx(&format!("写 JSON 报告失败：{}", e)))?;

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
    if i18n::is_en() {
        let _ = write!(h, "<h1>Runtime Environment Report</h1><div class=\"sub\">Generated: {}　·　Host: {}　·　OS: {}　·　Rule base v{}　·　Read-only scan, no system changes</div>", esc(&time_str), esc(&host), esc(&os), esc(&rules.rules_version));
    } else {
        let _ = write!(h, "<h1>运行环境报告</h1><div class=\"sub\">生成时间：{}　·　主机：{}　·　系统：{}　·　规则库 v{}　·　只读扫描，未修改系统</div>", esc(&time_str), esc(&host), esc(&os), esc(&rules.rules_version));
    }
    let pill_labels = [
        i18n::tr("共", "Total"), i18n::tr("已安装", "Installed"), i18n::tr("缺失", "Missing"), i18n::tr("可更新", "Updatable"),
        i18n::tr("未知", "Unknown"), i18n::tr("常用", "Common"), i18n::tr("按需", "On demand"), i18n::tr("特定", "Specific"), i18n::tr("常用待补", "Common pending"),
    ];
    let pill_vals = [items.len(), summary.0, summary.1, summary.2, summary.3, tier_total.0, tier_total.1, tier_total.2, common_pending];
    let pills: String = pill_labels.iter().zip(pill_vals.iter()).map(|(l, v)| format!("<span class=\"pill\">{}<b>{}</b></span>", esc(l), v)).collect();
    let _ = write!(h, "<div class=\"sum\">{}</div>", pills);
    for c in CATS.iter() {
        let list: Vec<&Item> = items.iter().filter(|i| i.category == c.id).collect();
        if list.is_empty() {
            continue;
        }
        let _ = write!(h, "<div class=\"cat\">{}　{}</div>", esc(c.code), esc(&i18n::tx(c.name)));
        let _ = write!(h, "<table><tr><th style=\"width:22%\">{}</th><th style=\"width:8%\">{}</th><th style=\"width:7%\">{}</th><th style=\"width:12%\">{}</th><th style=\"width:7%\">{}</th><th style=\"width:7%\">{}</th><th>{}</th></tr>", esc(i18n::tr("条目", "Item")), esc(i18n::tr("状态", "Status")), esc(i18n::tr("架构", "Arch")), esc(i18n::tr("版本", "Version")), esc(i18n::tr("级别", "Tier")), esc(i18n::tr("档位", "Class")), esc(i18n::tr("检测依据", "Detection basis")));
        for i in list {
            let action_t = i18n::tx(&i.action);
            let _ = write!(
                h,
                "<tr><td><b>{}</b><div class=\"mono\">{}</div></td><td><span class=\"st s{}\">{}</span></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"mono\">{}</td></tr>",
                esc(&i18n::tx(&i.name)),
                esc(if i.action.is_empty() { "" } else { &action_t }),
                i.status.tone(),
                esc(&i18n::tx(i.status.label())),
                esc(&i18n::tx(&i.arch)),
                esc(if i.version.is_empty() { "—" } else { &i.version }),
                esc(&i18n::tx(i.level.label())),
                esc(&i18n::tx(rules.tier_label_of(&i.id))),
                esc(&i18n::tx(&i.basis))
            );
        }
        let _ = write!(h, "</table>");
    }
    let foot = if i18n::is_en() { "Exported by Runtime Environment Assistant · Read-only results only · No telemetry, no uploads" } else { "由「运行环境集成助手」导出 · 本报告仅包含只读检测结果 · 默认无遥测、不上传" };
    let _ = write!(h, "<div class=\"foot\">{}</div></body></html>", foot);
    let html_path = dir.join(format!("report-{}.html", ts));
    std::fs::write(&html_path, h).map_err(|e| i18n::tx(&format!("写 HTML 报告失败：{}", e)))?;

    // ── CSV（带 BOM，方便 Excel 直接打开中文不乱码）──
    let csv_head = i18n::tr("分类编号,分类,条目ID,条目,状态,架构,版本,处置级别,常见程度,检测依据,安装位置,建议操作", "Category ID,Category,Item ID,Item,Status,Arch,Version,Tier,Commonality,Detection basis,Install path,Recommended action");
    let mut c = format!("\u{feff}{}\r\n", csv_head);
    for cat in CATS.iter() {
        for i in items.iter().filter(|i| i.category == cat.id) {
            let row = [
                cat.code.to_string(),
                i18n::tx(cat.name),
                i.id.clone(),
                i18n::tx(&i.name),
                i18n::tx(i.status.label()),
                i18n::tx(&i.arch),
                if i.version.is_empty() { "—".to_string() } else { i.version.clone() },
                i18n::tx(i.level.label()),
                i18n::tx(rules.tier_label_of(&i.id)),
                i18n::tx(&i.basis),
                if i.path.is_empty() { "—".to_string() } else { i.path.clone() },
                i18n::tx(&i.action),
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
    std::fs::write(&csv_path, c).map_err(|e| i18n::tx(&format!("写 CSV 报告失败：{}", e)))?;
    Ok((json_path, html_path, csv_path))
}