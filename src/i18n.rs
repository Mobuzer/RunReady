//! 安装时选择的界面语言（中文 / English）。
//!
//! 语言来源优先级：
//! 1. 环境变量 REA_LANG（仅用于调试与自动化验证，en / zh）
//! 2. 安装程序写入的 `language.txt`（中文 / English 或 zh / en，与程序同目录）
//! 3. 注册表 HKCU / HKLM `Software\RuntimeEnvAssistant` 的 `Language`（与安装目录匹配时优先）
//! 4. 默认中文

use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

static ENGLISH: AtomicBool = AtomicBool::new(false);
static MISSING_LOG_ROOT: OnceLock<PathBuf> = OnceLock::new();
static MISSING_SEEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub fn is_en() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// 选中英文返回 en，否则返回 zh
pub fn pick<'a>(zh: &'a str, en: &'a str) -> &'a str {
    if is_en() { en } else { zh }
}

/// 给 Rust 内部直接写死的固定文案使用（不经过 Slint 回调）
pub fn tr(zh: &'static str, en: &'static str) -> &'static str {
    pick(zh, en)
}

fn parse_lang(s: &str) -> Option<bool> {
    let v = s.trim().trim_start_matches('\u{feff}').to_ascii_lowercase();
    if v.starts_with("en") || v.contains("english") || v == "1033" {
        Some(true)
    } else if v.starts_with("zh") || v.contains("中文") || v.contains("简体") || v == "2052" {
        Some(false)
    } else {
        None
    }
}

fn read_language_file(dir: &std::path::Path) -> Option<bool> {
    let p = dir.join("language.txt");
    let text = std::fs::read_to_string(p).ok()?;
    parse_lang(&text)
}

fn read_reg_language(hive: winreg::HKEY, exe_dir: Option<&str>) -> Option<bool> {
    use winreg::RegKey;
    let key = RegKey::predef(hive).open_subkey("Software\\RuntimeEnvAssistant").ok()?;
    // 如果同一注册表里有 InstallDir，优先只在安装目录与当前 exe 一致时采用，避免不同安装方式串语言
    if let Some(dir) = exe_dir {
        if let Ok(install_dir) = key.get_value::<String, _>("InstallDir") {
            if !install_dir.trim().is_empty() {
                let a = install_dir.trim().trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase();
                let b = dir.trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase();
                if a != b {
                    return None;
                }
            }
        }
    }
    let v: String = key.get_value("Language").ok()?;
    parse_lang(&v)
}

/// 在创建界面之前调用。`exe_dir` 为当前 exe 所在目录。
pub fn init(exe_dir: &std::path::Path, root: &std::path::Path) {
    let _ = MISSING_LOG_ROOT.set(root.to_path_buf());
    let mut chosen: Option<bool> = None;
    if let Ok(v) = std::env::var("REA_LANG") {
        chosen = parse_lang(&v);
    }
    if chosen.is_none() {
        chosen = read_language_file(exe_dir);
    }
    if chosen.is_none() {
        chosen = read_language_file(root);
    }
    let exe_dir_s = exe_dir.to_string_lossy().to_string();
    if chosen.is_none() {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        chosen = read_reg_language(HKEY_CURRENT_USER, Some(&exe_dir_s));
        if chosen.is_none() {
            chosen = read_reg_language(HKEY_LOCAL_MACHINE, Some(&exe_dir_s));
        }
        if chosen.is_none() {
            chosen = read_reg_language(HKEY_CURRENT_USER, None);
        }
        if chosen.is_none() {
            chosen = read_reg_language(HKEY_LOCAL_MACHINE, None);
        }
    }
    ENGLISH.store(chosen.unwrap_or(false), Ordering::Relaxed);
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c) || ('\u{3400}'..='\u{4dbf}').contains(&c))
}

fn log_missing(s: &str) {
    let Some(root) = MISSING_LOG_ROOT.get() else { return };
    let mut guard = MISSING_SEEN.lock().unwrap();
    let seen = guard.get_or_insert_with(HashSet::new);
    if !seen.insert(s.to_string()) {
        return;
    }
    let dir = root.join("data");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("i18n-missing.log")) {
        use std::io::Write;
        let _ = writeln!(f, "{}", s.replace('\n', "\\n"));
    }
}

#[derive(Deserialize)]
struct RawCatalog {
    #[serde(default)]
    exact: HashMap<String, String>,
    #[serde(default)]
    templates: HashMap<String, String>,
    #[serde(default)]
    phrases: HashMap<String, String>,
}

struct Template {
    lits: Vec<String>,
    placeholders: usize,
    en: String,
    score: usize,
}

struct Catalog {
    exact: HashMap<String, String>,
    templates: Vec<Template>,
    phrases: Vec<(String, String)>,
}

impl Catalog {
    fn load() -> Self {
        // 编译时嵌入；文件缺失或解析失败时退化为空表（仍可用硬编码固定文案）
        let raw: RawCatalog = serde_json::from_str(include_str!("../assets/i18n/en.json")).unwrap_or(RawCatalog {
            exact: HashMap::new(),
            templates: HashMap::new(),
            phrases: HashMap::new(),
        });
        let mut templates = Vec::new();
        for (zh, en) in raw.templates {
            if let Some(t) = parse_template(&zh, &en) {
                templates.push(t);
            }
        }
        // 字面量更多、更具体的模板优先匹配，避免泛化模板抢先
        templates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| b.lits.len().cmp(&a.lits.len())));
        let mut phrases: Vec<(String, String)> = raw.phrases.into_iter().collect();
        phrases.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        Catalog { exact: raw.exact, templates, phrases }
    }
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(Catalog::load)
}

/// 把中文 Rust format 模板按 `{...}` 拆成字面量片段；`{{`/`}}` 视作转义大括号
fn parse_template(zh: &str, en: &str) -> Option<Template> {
    let chars: Vec<char> = zh.chars().collect();
    let mut lits: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut placeholders = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        match chars[i] {
            '{' => {
                if i + 1 < chars.len() && chars[i + 1] == '{' {
                    cur.push('{');
                    i += 2;
                    continue;
                }
                let mut j = i + 1;
                while j < chars.len() && chars[j] != '}' {
                    j += 1;
                }
                if j >= chars.len() {
                    cur.push('{');
                    i += 1;
                    continue;
                }
                lits.push(std::mem::take(&mut cur));
                placeholders += 1;
                i = j + 1;
            }
            '}' => {
                if i + 1 < chars.len() && chars[i + 1] == '}' {
                    cur.push('}');
                    i += 2;
                } else {
                    cur.push('}');
                    i += 1;
                }
            }
            c => {
                cur.push(c);
                i += 1;
            }
        }
    }
    lits.push(cur);
    if placeholders == 0 {
        return None;
    }
    let score: usize = lits.iter().map(|s| s.chars().filter(|c| has_cjk(&c.to_string())).count()).sum();
    if score == 0 && zh.is_ascii() {
        return None;
    }
    // 占位符数量要与英文模板中的引用不冲突；至少保证 en 里没有未知 {n}
    Some(Template { lits, placeholders, en: en.to_string(), score })
}

fn match_template<'a>(s: &'a str, t: &Template) -> Option<Vec<&'a str>> {
    let n = t.placeholders;
    if t.lits.len() != n + 1 {
        return None;
    }
    let mut caps: Vec<&str> = Vec::with_capacity(n);
    let mut pos = 0usize;
    let first = &t.lits[0];
    if !first.is_empty() {
        if !s.starts_with(first.as_str()) {
            return None;
        }
        pos = first.len();
    }
    for i in 1..=n {
        let lit = &t.lits[i];
        if i == n {
            if !s.ends_with(lit.as_str()) {
                return None;
            }
            let end = s.len().checked_sub(lit.len())?;
            if end < pos {
                return None;
            }
            caps.push(&s[pos..end]);
        } else if lit.is_empty() {
            // 两个占位符相邻：第一个取空串，交给后续字面量匹配
            caps.push("");
        } else {
            let rel = s[pos..].find(lit.as_str())?;
            let end = pos + rel;
            caps.push(&s[pos..end]);
            pos = end + lit.len();
        }
    }
    Some(caps)
}

fn fill_template(en: &str, args: &[String]) -> String {
    let chars: Vec<char> = en.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '{' {
            if i + 1 < chars.len() && chars[i + 1] == '{' {
                out.push('{');
                i += 2;
                continue;
            }
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '}' {
                j += 1;
            }
            if j < chars.len() {
                let key: String = chars[i + 1..j].iter().collect();
                if let Ok(idx) = key.trim().parse::<usize>() {
                    if let Some(a) = args.get(idx) {
                        out.push_str(a);
                    }
                    i = j + 1;
                    continue;
                }
            }
            out.push('{');
            i += 1;
        } else if chars[i] == '}' && i + 1 < chars.len() && chars[i + 1] == '}' {
            out.push('}');
            i += 2;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn normalize_punct(s: &str) -> String {
    s.replace('：', ": ")
        .replace('，', ", ")
        .replace('；', "; ")
        .replace('。', ".")
        .replace('（', " (")
        .replace('）', ") ")
        .replace('「', "\"")
        .replace('」', "\"")
        .replace('“', "\"")
        .replace('”', "\"")
        .replace('！', "!")
        .replace('？', "?")
        .replace('　', " ")
        .replace("  ", " ")
        .trim()
        .to_string()
}

fn has_wide_punct(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '：' | '，' | '；' | '。' | '（' | '）' | '「' | '」' | '“' | '”' | '！' | '？' | '　'))
}

/// `strip_residual` 为 true 时（顶层界面文本）兜底清除残留中文；
/// 模板/列表参数为 false 时保留原始文本，避免把路径、软件名里的中文误删。
fn translate_inner(s: &str, strip_residual: bool) -> String {
    if !has_cjk(s) && !has_wide_punct(s) && !s.contains('、') {
        return s.to_string();
    }
    let cat = catalog();
    if let Some(en) = cat.exact.get(s) {
        return en.clone();
    }
    // 列表连接（如 "A、B、C"）必须在模板匹配之前拆开：
    // 否则通用模板 `{}（{}）` 会先把整串当成带括号的单个短语拆坏。
    if s.contains('、') {
        let parts: Vec<String> = s.split('、').map(|p| translate_inner(p, false)).collect();
        return parts.join(", ");
    }
    for t in &cat.templates {
        if let Some(caps) = match_template(s, t) {
            let args: Vec<String> = caps.iter().map(|c| translate_inner(c, false)).collect();
            return fill_template(&t.en, &args);
        }
    }
    let mut out = s.to_string();
    for (zh, en) in &cat.phrases {
        if out.contains(zh.as_str()) {
            out = out.replace(zh.as_str(), en);
        }
    }
    if has_cjk(&out) {
        if !strip_residual {
            return s.to_string();
        }
        log_missing(s);
        // 兜底：清除仍然残留的中文字符，保证英文模式绝不夹杂中文；完整翻译表会覆盖正常路径
        out = out.chars().filter(|c| !has_cjk(&c.to_string())).collect::<String>();
        out = normalize_punct(&out);
    } else {
        out = normalize_punct(&out);
    }
    out
}

/// 把任意界面文案转成当前语言；中文模式原样返回
pub fn tx(s: &str) -> String {
    if !is_en() {
        return s.to_string();
    }
    translate_inner(s, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_values() {
        assert_eq!(parse_lang("English"), Some(true));
        assert_eq!(parse_lang("en"), Some(true));
        assert_eq!(parse_lang("简体中文"), Some(false));
        assert_eq!(parse_lang("zh-CN"), Some(false));
        assert_eq!(parse_lang("??"), None);
    }

    #[test]
    fn translate_keeps_non_chinese() {
        ENGLISH.store(true, Ordering::Relaxed);
        assert_eq!(translate_inner("Visual C++ 2015", false), "Visual C++ 2015");
        assert_eq!(translate_inner("缺失", false), "Missing");
        ENGLISH.store(false, Ordering::Relaxed);
    }

    #[test]
    fn translate_rule_component_names() {
        assert_eq!(translate_inner("Visual C++ 2012 运行库（x64）", true), "Visual C++ 2012 Runtime (x64)");
        assert_eq!(
            translate_inner("缺失：Visual C++ 2012 运行库（x64）、Visual C++ 2012 运行库（x86）", true),
            "Missing: Visual C++ 2012 Runtime (x64), Visual C++ 2012 Runtime (x86)"
        );
        assert_eq!(
            translate_inner(".NET 8 ASP.NET Core Runtime（x64）", true),
            ".NET 8 ASP.NET Core Runtime (x64)"
        );
    }

    #[test]
    fn translate_template() {
        ENGLISH.store(true, Ordering::Relaxed);
        let s = tx("共 56 项 · 已安装 14 · 缺失 36");
        assert!(!has_cjk(&s), "leftover Chinese in {s}");
        ENGLISH.store(false, Ordering::Relaxed);
    }

    #[test]
    fn en_catalog_is_valid_and_has_live_labels() {
        let raw: RawCatalog = serde_json::from_str(include_str!("../assets/i18n/en.json"))
            .expect("assets/i18n/en.json 必须是合法 JSON");
        assert!(raw.exact.contains_key("最新版"));
        assert!(raw.exact.contains_key("最新版来源"));
        assert_eq!(raw.exact.get("官方实时").map(String::as_str), Some("Official live"));
        assert_eq!(raw.exact.get("规则库兜底").map(String::as_str), Some("Rule-base fallback"));
    }
}