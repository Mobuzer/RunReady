//! 纯视图模型与条目派生逻辑：不直接操作窗口，只负责把扫描结果整理成界面行与统计，
//! 便于复用于列表、首页概览、搜索和统计，也便于单独做单元测试。

use crate::i18n;
use crate::model::*;
use crate::rules::Rules;
use crate::{CatCard, CustomRow, DiagNeed, DiagRow, FieldRow, HistRow, ItemRow, QueueRow};
use slint::SharedString;

pub fn tx_ss(v: &SharedString) -> SharedString {
    i18n::tx(v).into()
}

pub fn tx_cats(v: Vec<CatCard>) -> Vec<CatCard> {
    v.into_iter()
        .map(|mut r| {
            r.name = tx_ss(&r.name);
            r.desc = tx_ss(&r.desc);
            r.stat_strong = tx_ss(&r.stat_strong);
            r.stat_weak = tx_ss(&r.stat_weak);
            r.summary = tx_ss(&r.summary);
            r
        })
        .collect()
}

pub fn tx_item_rows(v: Vec<ItemRow>) -> Vec<ItemRow> {
    v.into_iter()
        .map(|mut r| {
            for f in [&mut r.name, &mut r.arch, &mut r.version, &mut r.status, &mut r.basis, &mut r.level, &mut r.action, &mut r.tier] {
                *f = tx_ss(f);
            }
            r
        })
        .collect()
}

pub fn tx_field_rows(v: Vec<FieldRow>) -> Vec<FieldRow> {
    v.into_iter()
        .map(|mut r| {
            r.label = tx_ss(&r.label);
            r.value = tx_ss(&r.value);
            r
        })
        .collect()
}

pub fn tx_history_rows(v: Vec<HistRow>) -> Vec<HistRow> {
    v.into_iter()
        .map(|mut r| {
            r.title = tx_ss(&r.title);
            r.result = tx_ss(&r.result);
            r.detail = tx_ss(&r.detail);
            r
        })
        .collect()
}

pub fn tx_custom_rows(v: Vec<CustomRow>) -> Vec<CustomRow> {
    v.into_iter()
        .map(|mut r| {
            r.detail = tx_ss(&r.detail);
            r.status = tx_ss(&r.status);
            r
        })
        .collect()
}

pub fn tx_queue_rows(v: Vec<QueueRow>) -> Vec<QueueRow> {
    v.into_iter()
        .map(|mut r| {
            r.name = tx_ss(&r.name);
            r.stage = tx_ss(&r.stage);
            r.detail = tx_ss(&r.detail);
            r
        })
        .collect()
}

pub fn tx_diag_rows(v: Vec<DiagRow>) -> Vec<DiagRow> {
    v.into_iter()
        .map(|mut r| {
            r.status = tx_ss(&r.status);
            r.detail = tx_ss(&r.detail);
            r.advice = tx_ss(&r.advice);
            r
        })
        .collect()
}

pub fn tx_diag_needs(v: Vec<DiagNeed>) -> Vec<DiagNeed> {
    v.into_iter()
        .map(|mut r| {
            r.name = tx_ss(&r.name);
            r.status = tx_ss(&r.status);
            r.note = tx_ss(&r.note);
            r
        })
        .collect()
}

/// 是否处于“已忽略更新”状态：仅对检测到可更新的组件生效
pub fn ignored_update(item: &Item) -> bool {
    item.pinned && item.status == Status::Outdated
}

/// 界面与统计使用的有效状态：已忽略更新的组件按已安装对待，不再计入可更新/待补
pub fn effective_status(item: &Item) -> Status {
    if ignored_update(item) {
        Status::Installed
    } else {
        item.status
    }
}

pub fn summary_line(items: &[Item]) -> String {
    let installed = items.iter().filter(|i| effective_status(i) == Status::Installed).count();
    let missing = items.iter().filter(|i| i.status == Status::Missing).count();
    let outdated = items.iter().filter(|i| effective_status(i) == Status::Outdated).count();
    let unknown = items.iter().filter(|i| i.status == Status::Unknown).count();
    if items.is_empty() {
        "尚未扫描 · 点击右上角「扫描」开始只读检测".to_string()
    } else {
        format!("共 {} 项 · 已安装 {} · 缺失 {} · 可更新 {} · 未知 {}", items.len(), installed, missing, outdated, unknown)
    }
}

pub fn build_cat_cards(items: &[Item]) -> Vec<CatCard> {
    CATS.iter()
        .map(|c| {
            let list: Vec<&Item> = items.iter().filter(|i| i.category == c.id).collect();
            let installed = list.iter().filter(|i| effective_status(i) == Status::Installed).count() as i32;
            let missing = list.iter().filter(|i| i.status == Status::Missing).count() as i32;
            let unknown = list.iter().filter(|i| i.status == Status::Unknown).count() as i32;
            let outdated = list.iter().filter(|i| effective_status(i) == Status::Outdated).count() as i32;
            let miss_names: Vec<String> = list.iter().filter(|i| i.status == Status::Missing).map(|i| i.name.clone()).collect();
            let out_names: Vec<String> = list.iter().filter(|i| effective_status(i) == Status::Outdated).map(|i| i.name.clone()).collect();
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
            let mut weak_parts: Vec<String> = vec![i18n::tx(&format!("已装 {}", installed))];
            if outdated > 0 && missing > 0 {
                weak_parts.push(i18n::tx(&format!("可更新 {}", outdated)));
            }
            if unknown > 0 {
                weak_parts.push(i18n::tx(&format!("未知 {}", unknown)));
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

/// 是否可以勾选加入安装队列：A 级 + 缺失/可更新 + 规则库有可用的自动安装方案
pub fn is_selectable(item: &Item, rules: &Rules) -> bool {
    item.level == Level::A
        && matches!(effective_status(item), Status::Missing | Status::Outdated)
        && rules.can_auto_install(&item.id)
}

/// 跨七大类关键词匹配：空格分隔的多个关键词需全部命中（名称、ID、分类、检测依据、建议、规则说明/适用对象）
pub fn item_matches_query(i: &Item, rules: &Rules, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    let cat = cat_def(i.category);
    let mut hay = format!("{} {} {} {} {} {}", i.name, i.id, i.arch, i.basis, i.action, cat.name).to_lowercase();
    if let Some(r) = rules.get(&i.id) {
        hay.push(' ');
        hay.push_str(&r.desc.to_lowercase());
        hay.push(' ');
        hay.push_str(&r.who.to_lowercase());
        if i18n::is_en() {
            // 英文界面下也允许按英文名称、分类与说明搜索
            let extra = format!(
                "{} {} {} {} {} {} {}",
                i18n::tx(&i.name), i18n::tx(cat.name), i18n::tx(cat.desc),
                i18n::tx(&i.basis), i18n::tx(&i.action), i18n::tx(&r.desc), i18n::tx(&r.who)
            );
            hay.push(' ');
            hay.push_str(&extra.to_lowercase());
        }
    }
    query_lower.split_whitespace().all(|t| term_matches(&hay, t))
}

/// 单个关键词命中判断，支持常见简称（VC++ / VC / VCRedist → Visual C++，dotnet / netfx → .NET）
pub fn term_matches(hay: &str, term: &str) -> bool {
    if hay.contains(term) {
        return true;
    }
    let alias = match term {
        "vc++" | "vc" | "vcredist" | "visualc++" => "visual c++",
        "dotnet" | "netfx" => ".net",
        _ => return false,
    };
    hay.contains(alias)
}

pub fn item_in_view(i: &Item, cat: i32, filter: i32, rules: &Rules, query_lower: &str) -> bool {
    if cat != 0 && i.category != cat {
        return false;
    }
    let pass_filter = match filter {
        1 => effective_status(i) == Status::Missing,
        2 => effective_status(i) == Status::Installed,
        3 => i.status == Status::Unknown,
        4 => effective_status(i) == Status::Outdated,
        5 => tier_key_for(rules, &i.id) == "common" && matches!(effective_status(i), Status::Missing | Status::Outdated),
        6 => tier_key_for(rules, &i.id) == "common",
        _ => true,
    };
    pass_filter && item_matches_query(i, rules, query_lower)
}

pub fn build_rows(
    items: &[Item],
    rules: &Rules,
    cat: i32,
    filter: i32,
    selected: &std::collections::HashSet<String>,
    query: &str,
) -> Vec<ItemRow> {
    let q = query.trim().to_lowercase();
    items
        .iter()
        .enumerate()
        .filter(|(_, i)| item_in_view(i, cat, filter, rules, &q))
        .map(|(idx, i)| {
            let tk = tier_key_for(rules, &i.id);
            let ignored = ignored_update(i);
            let st = effective_status(i);
            ItemRow {
                idx: idx as i32,
                name: i.name.clone().into(),
                arch: i.arch.clone().into(),
                version: if i.version.is_empty() { "—".to_string() } else { i.version.clone() }.into(),
                status: if ignored { "已忽略更新".to_string() } else { st.label().to_string() }.into(),
                tone: if ignored { 2 } else { st.tone() },
                basis: i.basis.clone().into(),
                path: i.path.clone().into(),
                level: i.level.label().into(),
                level_tone: i.level.tone(),
                tier: tier_short(tk).into(),
                tier_tone: tier_tone(tk),
                action: if ignored {
                    "已忽略此组件的版本更新（详情页可恢复更新检查）".to_string()
                } else {
                    i.action.clone()
                }
                .into(),
                checkable: is_selectable(i, rules),
                checked: selected.contains(&i.id),
            }
        })
        .collect()
}

pub fn tier_key_for<'a>(rules: &'a Rules, id: &str) -> &'a str {
    rules.get(id).map(|r| r.tier_key()).unwrap_or("optional")
}

pub fn tier_short(key: &str) -> &'static str {
    match key {
        "common" => "常用",
        "specific" => "特定",
        _ => "按需",
    }
}

pub fn tier_tone(key: &str) -> i32 {
    match key {
        "common" => 0,
        "specific" => 1,
        _ => 2,
    }
}

pub fn tier_full(key: &str) -> &'static str {
    match key {
        "common" => "常用推荐：大多数电脑容易缺失，建议优先补齐，不必等报错",
        "specific" => "仅特定软件或硬件需要：一般不用装，等对应软件或设备提示缺失再补",
        _ => "按需：看具体软件或使用场景再装，不用全装",
    }
}
