//! 规则库独立更新与签名校验（v1.1）：
//! - 更新包为 JSON 信封：`{ schema: 1, payload_b64, signature_b64 }`
//! - payload 是完整的 components.json 内容；signature 为对 payload 原始字节的
//!   RSASSA-PKCS1-v1_5 + SHA-256 签名（2048 位 RSA，公钥内置于程序）。
//! - 应用前校验签名、结构、来源白名单、驱动/办公红线；展示变更后由用户确认。
//! - 应用时先备份旧规则到 `data\rules-backups\`，再原子写入 `rules\components.json`。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::rules::{ComponentRule, Rules};

/// 官方规则库默认更新源（手工检查触发；指向签名规则包）
pub const DEFAULT_RULE_FEED_URL: &str =
    "https://github.com/Mobuzer/RunReady/releases/download/rules-v1/runready-rules.pkg";

/// 内置规则更新包验签公钥（RSA-2048 模数，十六进制，指数固定 65537）
const RULE_PUBLIC_MODULUS_HEX: &str = "D5FCB8976C326FCAC5BCEF786C8116282FBA29F63511E9821561C54F8033361737A346D7E2ED994D520CF20D705957E34E55F8C33542A130081F6FF9A43DD97AC8D3344922CA5B4E8ADFFC6F3BD0091BF0FD9EFF51DD8F5EB187DFC57810315099B50AD13846E885FA94816C3ABA079941510830B8E95A518D203A93B0133BD4A9B8EB6357FAA25C754C5E2F5AC6C559E03572A0E5B735AC572B95FE73710EE687A3147C3D7C655EA9F9AF84C54712C4B2432205CF1403844E129A48CA9F0077E2D52F0C22F5A6C78F55A74625DDA3C49A44A3FCD71B143ECE4798770FE61E1C8CE26327A10DFD39E27E31546E6C05E0AA0CD2C2A68A971A2F15886F8F2756C9";

const RSA_BYTES: usize = 256;
const MAX_PACKAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_PAYLOAD_BYTES: usize = 512 * 1024;

/// 允许出现在更新包白名单域名里的官方后缀（只允许这些官方来源）
const OFFICIAL_DOMAIN_SUFFIXES: &[&str] = &[
    "microsoft.com",
    "aka.ms",
    "adoptium.net",
    "nodejs.org",
    "python.org",
    "git-scm.com",
    "7-zip.org",
    "ffmpeg.org",
    "imagemagick.org",
];

/// 永久只读红线：这些条目绝不允许通过规则更新变成可自动安装
const READONLY_REDLINE_IDS: &[&str] = &[
    "gpu_driver",
    "cuda_toolkit",
    "cudnn",
    "usb_serial",
    "npcap",
    "windivert",
    "vigembus",
    "bluetooth",
    "printers",
    "unknown_devices",
    "office",
    "wps",
    "sql_express",
    "localdb",
    "ace_oledb",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RulePackage {
    schema: u32,
    #[serde(default)]
    payload_b64: String,
    #[serde(default)]
    signature_b64: String,
}

/// 单条可选的规则库变更（界面按条展示，可单独应用）
#[derive(Clone, Debug)]
pub struct UpdateItem {
    pub id: String,
    pub name: String,
    /// added / changed / removed
    pub kind: String,
    pub detail: String,
    pub action_label: String,
}

/// 更新内容摘要（在界面展示，确认后才写入）
#[derive(Clone, Debug, Default)]
pub struct UpdatePreview {
    pub old_version: String,
    pub new_version: String,
    pub updated: String,
    pub components_before: usize,
    pub components_after: usize,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<String>,
    pub items: Vec<UpdateItem>,
    pub domain_notes: Vec<String>,
    pub signer_fp: String,
}

/// 已通过签名与安全校验、等待用户确认的更新
#[derive(Clone, Debug)]
pub struct VerifiedUpdate {
    pub payload: Vec<u8>,
    pub new_rules: Rules,
    pub preview: UpdatePreview,
}

// ───────────────────────── 简易 Base64 解码 ─────────────────────────

fn b64_val(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    let mut padding = 0usize;
    for &c in s.as_bytes() {
        if c == b'\r' || c == b'\n' || c == b' ' || c == b'\t' {
            continue;
        }
        if c == b'=' {
            padding += 1;
            continue;
        }
        if padding > 0 {
            return Err("Base64 填充位置非法".to_string());
        }
        let v = b64_val(c).ok_or_else(|| "Base64 含非法字符".to_string())? as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    if bits >= 6 || padding > 2 {
        return Err("Base64 长度非法".to_string());
    }
    Ok(out)
}

// ───────────────────────── 大整数与 RSA 验签 ─────────────────────────

/// 小端 u32 表示的非负大整数（去掉高位 0 后按长度比较）
type Big = Vec<u32>;

fn big_trim(a: &mut Big) {
    while a.last() == Some(&0) {
        a.pop();
    }
}

fn big_from_be(bytes: &[u8]) -> Big {
    let mut a: Big = Vec::new();
    let mut i = bytes.len();
    while i > 0 {
        let start = i.saturating_sub(4);
        let mut v: u32 = 0;
        for &b in &bytes[start..i] {
            v = (v << 8) | b as u32;
        }
        a.push(v);
        i = start;
    }
    big_trim(&mut a);
    a
}

fn big_from_hex(hexs: &str) -> Option<Big> {
    if hexs.len() % 2 != 0 {
        return None;
    }
    let mut bytes = Vec::with_capacity(hexs.len() / 2);
    let hb = hexs.as_bytes();
    let hv = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let mut i = 0;
    while i < hb.len() {
        let hi = hv(hb[i])?;
        let lo = hv(hb[i + 1])?;
        bytes.push((hi << 4) | lo);
        i += 2;
    }
    Some(big_from_be(&bytes))
}

fn big_cmp(a: &Big, b: &Big) -> std::cmp::Ordering {
    if a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    for i in (0..a.len()).rev() {
        if a[i] != b[i] {
            return a[i].cmp(&b[i]);
        }
    }
    std::cmp::Ordering::Equal
}

fn big_sub(a: &Big, b: &Big) -> Big {
    // 要求 a >= b
    let mut out = Vec::with_capacity(a.len());
    let mut borrow: i64 = 0;
    for (i, &ai) in a.iter().enumerate() {
        let bv = *b.get(i).unwrap_or(&0) as i64;
        let mut d = ai as i64 - bv - borrow;
        if d < 0 {
            d += 1i64 << 32;
            borrow = 1;
        } else {
            borrow = 0;
        }
        out.push(d as u32);
    }
    big_trim(&mut out);
    out
}

fn big_mul(a: &Big, b: &Big) -> Big {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0u32; a.len() + b.len() + 1];
    for (i, &ai) in a.iter().enumerate() {
        let mut carry: u64 = 0;
        for (j, &bj) in b.iter().enumerate() {
            let idx = i + j;
            let cur = out[idx] as u64 + ai as u64 * bj as u64 + carry;
            out[idx] = cur as u32;
            carry = cur >> 32;
        }
        let mut k = i + b.len();
        while carry > 0 {
            let cur = out[k] as u64 + carry;
            out[k] = cur as u32;
            carry = cur >> 32;
            k += 1;
        }
    }
    big_trim(&mut out);
    out
}

fn big_bit_len(a: &Big) -> usize {
    match a.last() {
        Some(&top) if top != 0 => (a.len() - 1) * 32 + (32 - top.leading_zeros() as usize),
        _ => 0,
    }
}

fn big_bit(a: &Big, i: usize) -> bool {
    let w = i / 32;
    if w >= a.len() {
        return false;
    }
    (a[w] >> (i % 32)) & 1 == 1
}

fn big_shl1_add(a: &Big, bit: bool) -> Big {
    let mut out = Vec::with_capacity(a.len() + 1);
    let mut carry: u32 = if bit { 1 } else { 0 };
    for &w in a {
        let nw = (w << 1) | carry;
        carry = w >> 31;
        out.push(nw);
    }
    if carry != 0 {
        out.push(carry);
    }
    big_trim(&mut out);
    out
}

fn big_mod_reduce(a: &Big, m: &Big) -> Big {
    // 逐位长除法；进入每轮前余数 < m，移位加位后 < 2m，最多减一次
    let bits = big_bit_len(a);
    let mut r: Big = Vec::new();
    for i in (0..bits).rev() {
        r = big_shl1_add(&r, big_bit(a, i));
        if big_cmp(&r, m) != std::cmp::Ordering::Less {
            r = big_sub(&r, m);
        }
    }
    r
}

fn big_modpow(base: &Big, exp: u32, m: &Big) -> Big {
    if m.is_empty() || (m.len() == 1 && m[0] == 1) {
        return Vec::new();
    }
    let mut result: Big = vec![1];
    let mut b = big_mod_reduce(base, m);
    let mut e = exp;
    while e > 0 {
        if e & 1 == 1 {
            result = big_mod_reduce(&big_mul(&result, &b), m);
        }
        e >>= 1;
        if e > 0 {
            b = big_mod_reduce(&big_mul(&b, &b), m);
        }
    }
    result
}

fn big_to_be_fixed(a: &Big, len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    for (i, &w) in a.iter().enumerate() {
        for b in 0..4 {
            let byte = ((w >> (8 * b)) & 0xFF) as u8;
            let pos_from_end = i * 4 + b;
            if pos_from_end < len {
                out[len - 1 - pos_from_end] = byte;
            }
        }
    }
    out
}

fn modulus() -> Option<Big> {
    big_from_hex(RULE_PUBLIC_MODULUS_HEX)
}

/// 验证 RSASSA-PKCS1-v1_5(SHA-256) 签名（2048 位）
pub fn verify_signature(payload: &[u8], sig: &[u8]) -> Result<(), String> {
    if sig.len() != RSA_BYTES {
        return Err(format!("签名长度应为 {} 字节（实际 {} 字节）", RSA_BYTES, sig.len()));
    }
    let n = modulus().ok_or_else(|| "内置公钥损坏".to_string())?;
    let s = big_from_be(sig);
    if big_cmp(&s, &n) != std::cmp::Ordering::Less {
        return Err("签名数值超出模数范围".to_string());
    }
    let em = big_to_be_fixed(&big_modpow(&s, 65537, &n), RSA_BYTES);
    // EM = 0x00 || 0x01 || PS(0xFF * >=8) || 0x00 || DigestInfo(SHA-256)
    if em.len() != RSA_BYTES || em[0] != 0x00 || em[1] != 0x01 {
        return Err("签名填充格式不正确".to_string());
    }
    let mut i = 2usize;
    while i < em.len() && em[i] == 0xFF {
        i += 1;
    }
    if i - 2 < 8 || i >= em.len() || em[i] != 0x00 {
        return Err("签名填充格式不正确".to_string());
    }
    let digest_info = &em[i + 1..];
    const PREFIX: [u8; 19] = [
        0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01,
        0x05, 0x00, 0x04, 0x20,
    ];
    if digest_info.len() != PREFIX.len() + 32 || digest_info[..PREFIX.len()] != PREFIX {
        return Err("签名摘要头不匹配".to_string());
    }
    let digest = Sha256::digest(payload);
    if digest_info[PREFIX.len()..] != digest[..] {
        return Err("签名内容校验失败（文件可能被篡改）".to_string());
    }
    Ok(())
}

/// 公钥指纹（模数 SHA-256 前 8 字节，形如 ABCD-EF01-2345-6789）
pub fn signer_fingerprint() -> String {
    let n = modulus().unwrap_or_default();
    let bytes = big_to_be_fixed(&n, RSA_BYTES);
    let d = Sha256::digest(&bytes);
    let h = hex::encode(&d[..8]).to_uppercase();
    format!("{}-{}-{}-{}", &h[0..4], &h[4..8], &h[8..12], &h[12..16])
}

// ───────────────────────── 校验更新包与规则内容 ─────────────────────────

fn validate_domain(d: &str) -> Result<(), String> {
    let dl = d.trim().to_lowercase();
    if dl.is_empty() || dl.contains('/') || dl.contains(':') || dl.contains(' ') {
        return Err(format!("白名单域名格式非法：{}", d));
    }
    let ok = OFFICIAL_DOMAIN_SUFFIXES
        .iter()
        .any(|s| dl == *s || dl.ends_with(&format!(".{}", s)));
    if ok {
        Ok(())
    } else {
        Err(format!("白名单域名 {} 不在官方来源范围内，已拒绝", d))
    }
}

/// 维护者自检：按规则更新的同一套约束校验当前规则库内容本身。
pub fn validate_current(rules: &Rules) -> Result<(), String> {
    validate_rules(rules, rules)
}

fn validate_rules(new: &Rules, current: &Rules) -> Result<(), String> {
    if new.schema != 1 {
        return Err(format!("不支持的规则 schema：{}（仅支持 1）", new.schema));
    }
    let v = new.rules_version.trim();
    if v.is_empty() || v.len() > 24 || !v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) {
        return Err("规则库版本号格式非法（仅允许字母数字 . _ -，≤24 字符）".to_string());
    }
    if new.updated.trim().is_empty() {
        return Err("规则库缺少更新时间".to_string());
    }
    if new.allowed_domains.is_empty() || new.allowed_domains.len() > 40 {
        return Err("白名单域名数量非法".to_string());
    }
    let mut seen_domains = std::collections::BTreeSet::new();
    for d in &new.allowed_domains {
        validate_domain(d)?;
        let dl = d.trim().to_lowercase();
        if !seen_domains.insert(dl) {
            return Err(format!("白名单域名重复：{}", d));
        }
    }
    if new.components.is_empty() || new.components.len() > 1000 {
        return Err("组件条目数量非法".to_string());
    }
    let embedded = Rules::embedded();
    let mut auto_ids: Vec<&str> = Vec::new();
    for (id, r) in &new.components {
        if id.trim().is_empty() || id.len() > 64 {
            return Err("存在空或过长的组件 id".to_string());
        }
        if r.name.trim().is_empty() {
            return Err(format!("组件 {} 缺少名称", id));
        }
        let kind = r.kind.as_str();
        if !matches!(kind, "exe" | "msi" | "dism" | "winget" | "guide") {
            return Err(format!("组件 {} 的安装方式非法：{}", id, r.kind));
        }
        if !r.latest.is_empty() {
            let v = r.latest.trim();
            if v.len() > 32 || !v.chars().all(|c| c.is_ascii_digit() || c == '.') {
                return Err(format!("组件 {} 的最新版本基准非法（仅允许数字和点）", id));
            }
        }
        if !matches!(r.tier.trim(), "" | "common" | "optional" | "specific") {
            return Err(format!("组件 {} 的常见程度分层非法：{}（仅允许 common / optional / specific）", id, r.tier));
        }
        if r.after.len() > 8 {
            return Err(format!("组件 {} 的安装依赖顺序约束过多（最多 8 项）", id));
        }
        for dep in &r.after {
            if dep == id || !new.components.contains_key(dep) {
                return Err(format!("组件 {} 的安装顺序约束引用了无效依赖：{}", id, dep));
            }
        }
        if READONLY_REDLINE_IDS.contains(&id.as_str()) && kind != "guide" {
            return Err(format!(
                "组件 {} 属于驱动/硬件或办公数据库只读红线，不允许通过规则更新变成可自动安装",
                id
            ));
        }
        if kind == "dism" && id != "netfx35" {
            return Err(format!("组件 {} 不允许使用 dism 自动启用系统功能", id));
        }
        if !current.components.contains_key(id) && !embedded.components.contains_key(id) && kind != "guide" {
            return Err(format!("新组件 {} 只能以只读说明（guide）形式加入，不允许新增自动安装项", id));
        }
        if kind == "exe" || kind == "msi" {
            if r.publisher.trim().is_empty() {
                return Err(format!("组件 {} 缺少期望签名发布者（publisher）", id));
            }
            new.check_url(&r.url).map_err(|e| format!("组件 {}：{}", id, e))?;
        }
        if !r.sha256.trim().is_empty() {
            let s = r.sha256.trim();
            if s.len() != 64 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(format!("组件 {} 的 SHA-256 不是 64 位十六进制", id));
            }
        }
        if kind == "winget" {
            let w = r.winget_id.trim();
            if w.is_empty() || w.len() > 80 || !w.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+')) {
                return Err(format!("组件 {} 的 winget_id 非法", id));
            }
        }
        if r.silent_args.len() > 20 {
            return Err(format!("组件 {} 的安装参数过多", id));
        }
        for a in &r.silent_args {
            if a.is_empty() || a.len() > 200 || a.contains('\0') || a.contains('\n') || a.contains('\r') {
                return Err(format!("组件 {} 含非法安装参数", id));
            }
        }
        if r.url.len() > 500 || r.page.len() > 500 {
            return Err(format!("组件 {} 的链接过长", id));
        }
        if matches!(kind, "exe" | "msi" | "dism" | "winget") {
            auto_ids.push(id);
        }
    }
    if auto_ids.is_empty() {
        return Err("更新包没有任何可用组件，已拒绝".to_string());
    }
    Ok(())
}

fn rule_field_diff(old: &ComponentRule, new: &ComponentRule) -> Vec<String> {
    let mut d: Vec<String> = Vec::new();
    if old.name != new.name {
        d.push("名称".into());
    }
    if old.kind != new.kind {
        d.push("安装方式".into());
    }
    if old.latest != new.latest {
        d.push("最新版本基准".into());
    }
    if old.url != new.url {
        d.push("下载地址".into());
    }
    if old.winget_id != new.winget_id {
        d.push("winget 包 ID".into());
    }
    if old.silent_args != new.silent_args {
        d.push("静默参数".into());
    }
    if old.publisher != new.publisher {
        d.push("签名发布者".into());
    }
    if old.sha256 != new.sha256 {
        d.push("SHA-256".into());
    }
    if old.needs_admin != new.needs_admin {
        d.push("管理员权限".into());
    }
    if old.reboot != new.reboot {
        d.push("需重启".into());
    }
    if (old.size_mb - new.size_mb).abs() > f64::EPSILON {
        d.push("预估大小".into());
    }
    if old.page != new.page {
        d.push("官方页面".into());
    }
    if old.desc != new.desc {
        d.push("说明".into());
    }
    if old.who != new.who {
        d.push("适用人群".into());
    }
    if old.uninstall != new.uninstall {
        d.push("卸载方式".into());
    }
    if old.source_note != new.source_note {
        d.push("来源说明".into());
    }
    if old.tier != new.tier {
        d.push("常见程度分层".into());
    }
    if old.after != new.after {
        d.push("安装顺序约束".into());
    }
    d
}

/// 对比两份规则库，生成按组件排列的可选更新条目
pub fn diff_items(current: &Rules, new_rules: &Rules) -> Vec<UpdateItem> {
    let mut items = Vec::new();
    let mut ids: Vec<&String> = new_rules.components.keys().collect();
    ids.sort();
    for id in &ids {
        let nr = &new_rules.components[*id];
        match current.components.get(*id) {
            None => items.push(UpdateItem {
                id: (*id).clone(),
                name: nr.name.clone(),
                kind: "added".into(),
                detail: format!("新增条目 · {}", if nr.kind.trim().is_empty() { "只读说明" } else { nr.kind.as_str() }),
                action_label: "更新".into(),
            }),
            Some(or) => {
                let d = rule_field_diff(or, nr);
                if !d.is_empty() {
                    items.push(UpdateItem {
                        id: (*id).clone(),
                        name: nr.name.clone(),
                        kind: "changed".into(),
                        detail: format!("变更：{}", d.join("、")),
                        action_label: "更新".into(),
                    });
                }
            }
        }
    }
    let mut old_ids: Vec<&String> = current.components.keys().collect();
    old_ids.sort();
    for id in old_ids {
        if !new_rules.components.contains_key(id) {
            let on = &current.components[id];
            items.push(UpdateItem {
                id: id.clone(),
                name: on.name.clone(),
                kind: "removed".into(),
                detail: "新规则中已移除该条目".into(),
                action_label: "移除".into(),
            });
        }
    }
    items
}

/// 校验更新包并生成变更预览（不改动磁盘）
pub fn verify_and_prepare(current: &Rules, pkg_bytes: &[u8]) -> Result<VerifiedUpdate, String> {
    if pkg_bytes.is_empty() {
        return Err("更新包为空".to_string());
    }
    if pkg_bytes.len() > MAX_PACKAGE_BYTES {
        return Err("更新包过大（上限 2 MB）".to_string());
    }
    let pkg: RulePackage =
        serde_json::from_slice(pkg_bytes).map_err(|e| format!("更新包不是合法 JSON：{}", e))?;
    if pkg.schema != 1 {
        return Err(format!("不支持的更新包 schema：{}（仅支持 1）", pkg.schema));
    }
    if pkg.payload_b64.trim().is_empty() || pkg.signature_b64.trim().is_empty() {
        return Err("更新包缺少 payload 或 signature".to_string());
    }
    let payload = b64_decode(&pkg.payload_b64).map_err(|e| format!("payload 解码失败：{}", e))?;
    if payload.is_empty() || payload.len() > MAX_PAYLOAD_BYTES {
        return Err("payload 大小非法".to_string());
    }
    let sig = b64_decode(&pkg.signature_b64).map_err(|e| format!("signature 解码失败：{}", e))?;
    verify_signature(&payload, &sig).map_err(|e| format!("签名校验失败：{}", e))?;
    let new_rules: Rules =
        serde_json::from_slice(&payload).map_err(|e| format!("payload 不是合法规则库：{}", e))?;
    validate_rules(&new_rules, current)?;

    let mut preview = UpdatePreview {
        old_version: current.rules_version.clone(),
        new_version: new_rules.rules_version.clone(),
        updated: new_rules.updated.clone(),
        components_before: current.components.len(),
        components_after: new_rules.components.len(),
        signer_fp: signer_fingerprint(),
        ..Default::default()
    };
    let mut ids: Vec<&String> = new_rules.components.keys().collect();
    ids.sort();
    for id in &ids {
        let nr = &new_rules.components[*id];
        match current.components.get(*id) {
            None => preview.added.push(format!("{}（{}）", id, nr.name)),
            Some(or) => {
                let d = rule_field_diff(or, nr);
                if !d.is_empty() {
                    preview.changed.push(format!("{}：{}", id, d.join("、")));
                }
            }
        }
    }
    let mut old_ids: Vec<&String> = current.components.keys().collect();
    old_ids.sort();
    for id in old_ids {
        if !new_rules.components.contains_key(id) {
            let on = &current.components[id];
            preview.removed.push(format!("{}（{}）", id, on.name));
        }
    }
    preview.items = diff_items(current, &new_rules);
    let old_dom: std::collections::BTreeSet<String> = current
        .allowed_domains
        .iter()
        .map(|d| d.trim().to_lowercase())
        .collect();
    let new_dom: std::collections::BTreeSet<String> = new_rules
        .allowed_domains
        .iter()
        .map(|d| d.trim().to_lowercase())
        .collect();
    for d in new_dom.difference(&old_dom) {
        preview.domain_notes.push(format!("新增白名单域名：{}", d));
    }
    for d in old_dom.difference(&new_dom) {
        preview.domain_notes.push(format!("移除白名单域名：{}", d));
    }
    Ok(VerifiedUpdate {
        payload,
        new_rules,
        preview,
    })
}

fn backup_current(root: &Path, cur_version: &str) -> Option<PathBuf> {
    let target = root.join("rules").join("components.json");
    if !target.is_file() {
        return None;
    }
    let dir = root.join("data").join("rules-backups");
    if std::fs::create_dir_all(&dir).is_err() {
        return None;
    }
    let safe_ver: String = cur_version
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let ts = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backup = dir.join(format!("components-{}-{}.json", safe_ver, ts));
    if std::fs::copy(&target, &backup).is_ok() {
        Some(backup)
    } else {
        None
    }
}

fn atomic_write(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("创建规则目录失败：{}", e))?;
    }
    let tmp = target.with_extension("json.tmp");
    std::fs::write(&tmp, bytes).map_err(|e| format!("写入临时文件失败：{}", e))?;
    if target.exists() {
        let _ = std::fs::remove_file(target);
    }
    std::fs::rename(&tmp, target).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("替换规则文件失败：{}", e)
    })
}

/// 应用已校验的更新：备份旧规则 → 原子写入新规则 → 记录上次更新信息；返回备份路径
pub fn apply_verified(root: &Path, current: &Rules, upd: &VerifiedUpdate) -> Result<String, String> {
    let backup = backup_current(root, &current.rules_version);
    let target = root.join("rules").join("components.json");
    atomic_write(&target, &upd.payload)?;
    let backup_txt = backup
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "（无旧规则文件可备份）".to_string());
    let rec = serde_json::json!({
        "schema": 1,
        "rules_version": upd.new_rules.rules_version,
        "prepared_for_old_version": current.rules_version,
        "updated": upd.new_rules.updated,
        "applied_at": chrono::Local::now().to_rfc3339(),
        "signer_fingerprint": upd.preview.signer_fp,
        "backup": backup_txt,
        "added": upd.preview.added.len(),
        "removed": upd.preview.removed.len(),
        "changed": upd.preview.changed.len(),
    });
    let _ = std::fs::write(
        root.join("data").join("rules-last-update.json"),
        serde_json::to_string_pretty(&rec).unwrap_or_default(),
    );
    Ok(backup_txt)
}

/// 只应用用户选中的一条变更；若全部条目都已更新，则同时写入新版本号。
/// 返回（更新后的规则，剩余待更新条数）。
pub fn apply_item(root: &Path, current: &Rules, upd: &VerifiedUpdate, item_id: &str) -> Result<(Rules, usize), String> {
    let items = diff_items(current, &upd.new_rules);
    let item = items.iter().find(|it| it.id == item_id);
    let version_only = item_id.trim().is_empty()
        && items.is_empty()
        && upd.new_rules.rules_version != current.rules_version;
    if item.is_none() && !version_only {
        return Err("这条更新已不存在（可能已应用）".to_string());
    }
    let mut merged = current.clone();
    if version_only {
        // 规则包只调整了版本/元信息，没有组件级差异：整包应用
        merged = upd.new_rules.clone();
    } else {
        let item = item.unwrap();
        merged.allowed_domains = upd.new_rules.allowed_domains.clone();
        merged.updated = upd.new_rules.updated.clone();
        match item.kind.as_str() {
            "removed" => {
                merged.components.remove(item_id);
            }
            _ => {
                let nr = upd
                    .new_rules
                    .components
                    .get(item_id)
                    .ok_or_else(|| "更新包缺少对应组件".to_string())?;
                merged.components.insert(item_id.to_string(), nr.clone());
            }
        }
    }
    let remaining = diff_items(&merged, &upd.new_rules);
    if remaining.is_empty() {
        merged.rules_version = upd.new_rules.rules_version.clone();
    }
    let backup = backup_current(root, &current.rules_version);
    let bytes = serde_json::to_vec_pretty(&merged).map_err(|e| format!("序列化规则失败：{}", e))?;
    let target = root.join("rules").join("components.json");
    atomic_write(&target, &bytes)?;
    let backup_txt = backup
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "（无旧规则文件可备份）".to_string());
    let rec = serde_json::json!({
        "schema": 1,
        "action": if version_only { "apply_version" } else { "apply_item" },
        "item_id": if version_only { String::new() } else { item.unwrap().id.clone() },
        "item_name": if version_only { "规则库版本与元信息".to_string() } else { item.unwrap().name.clone() },
        "item_detail": if version_only { format!("v{} → v{}", current.rules_version, upd.new_rules.rules_version) } else { item.unwrap().detail.clone() },
        "rules_version": merged.rules_version,
        "prepared_for_old_version": current.rules_version,
        "applied_at": chrono::Local::now().to_rfc3339(),
        "signer_fingerprint": upd.preview.signer_fp,
        "backup": backup_txt,
        "remaining": remaining.len(),
    });
    let _ = std::fs::write(
        root.join("data").join("rules-last-update.json"),
        serde_json::to_string_pretty(&rec).unwrap_or_default(),
    );
    Ok((merged, remaining.len()))
}

/// 从内置规则更新源在线拉取签名更新包原始字节（仅 HTTPS，最多 2 MB；不自动应用）。
pub fn fetch_feed(url: &str, proxy: Option<&str>) -> Result<Vec<u8>, String> {
    let url = url.trim();
    if !(url.to_lowercase().starts_with("https://")
        || url.to_lowercase().starts_with("http://127.0.0.1")
        || url.to_lowercase().starts_with("http://localhost"))
    {
        return Err("更新源地址必须是 HTTPS 直链（本机调试可用 http://127.0.0.1 或 http://localhost）".to_string());
    }
    let mut agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .timeout_write(Duration::from_secs(10))
        .user_agent("RuntimeEnvAssistant/1.2");
    if let Some(p) = proxy {
        let pr = ureq::Proxy::new(p).map_err(|e| format!("代理地址无效（{}）：{}", p, e))?;
        agent = agent.proxy(pr);
    }
    let resp = agent.build().get(url).call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("更新源返回 HTTP {}（请稍后重试，或改用本地更新包）", code),
        ureq::Error::Transport(t) => format!("无法连接规则更新源（请检查网络或代理设置）：{}", t),
    })?;
    if let Some(len) = resp.header("Content-Length").and_then(|v| v.trim().parse::<usize>().ok()) {
        if len > MAX_PACKAGE_BYTES {
            return Err("更新源返回的更新包过大（上限 2 MB），已拒绝下载".to_string());
        }
    }
    let mut buf = Vec::new();
    resp.into_reader()
        .take((MAX_PACKAGE_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取规则更新包失败：{}", e))?;
    if buf.len() > MAX_PACKAGE_BYTES {
        return Err("更新源返回的更新包过大（上限 2 MB），已拒绝".to_string());
    }
    if buf.is_empty() {
        return Err("更新源返回了空内容".to_string());
    }
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SELFTEST_MSG: &[u8] = b"runtime-env-assistant-rules-selftest-v1";
    const SELFTEST_SIG_B64: &str = "h9ntm+vXtPBnK2tzrEJo4q1YTKpy3x+MbD9xlNnIG86FC4EpRxd7kf6erBwQ30UG2L7Wxon/OxX0W67oXeSUkr77XkE2Q/ML5Xp0feIrJwnYAM7iLycb621w5zJkdStYrP5kqfqWuH1Ot5CKaNG6OX0OnvO1kAmhmPGhMotVX3HIob3eMeoDbLmthnqCg5z4f56Z8aMRWajKo8yVmXC0xO0srx5uY6gRiOYniMQtMtMTQ5qwQfKJHhk6SY2yL6I5OnlkrqSN9dsQQnSXYsHXmt2Wvq7FFKvk4x09VfeW0mtXB0x/bEr55LjOouFOWFqGA53dOZVEAslTTsv6qUbqew==";

    #[test]
    fn rsa_signature_selftest_and_tamper_rejected() {
        let sig = b64_decode(SELFTEST_SIG_B64).unwrap();
        assert_eq!(sig.len(), 256);
        verify_signature(SELFTEST_MSG, &sig).expect("内置自测签名应通过");
        // 改一个字节必须失败
        assert!(verify_signature(b"runtime-env-assistant-rules-selftest-v2", &sig).is_err());
        let mut bad = sig.clone();
        bad[10] ^= 0xFF;
        assert!(verify_signature(SELFTEST_MSG, &bad).is_err());
        assert!(verify_signature(SELFTEST_MSG, &sig[..100]).is_err());
        assert_eq!(signer_fingerprint().len(), 19);
    }

    #[test]
    fn b64_decode_cases() {
        assert_eq!(b64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(b64_decode("YQ==").unwrap(), b"a");
        assert_eq!(b64_decode("YWJj").unwrap(), b"abc");
        assert!(b64_decode("a*bc").is_err());
    }

    #[test]
    fn embedded_rules_pass_validation_and_redline_blocks_updates() {
        let cur = Rules::embedded();
        validate_rules(&cur, &cur).expect("内置规则应通过校验");
        // 红线：把显卡驱动改成 exe 必须被拒
        let mut bad = cur.clone();
        bad.rules_version = "9.9.9".into();
        if let Some(r) = bad.components.get_mut("gpu_driver") {
            r.kind = "exe".into();
            r.publisher = "NVIDIA Corporation".into();
            r.url = "https://www.microsoft.com/x.exe".into();
        }
        assert!(validate_rules(&bad, &cur).is_err());
        // 非官方域名必须被拒
        let mut bad2 = cur.clone();
        bad2.rules_version = "9.9.9".into();
        bad2.allowed_domains.push("evil.example.com".into());
        assert!(validate_rules(&bad2, &cur).is_err());
        // 新组件不允许直接自动安装
        let mut bad3 = cur.clone();
        bad3.rules_version = "9.9.9".into();
        let nr = ComponentRule { name: "新组件".into(), kind: "winget".into(), winget_id: "Foo.Bar".into(), ..Default::default() };
        bad3.components.insert("new_auto".into(), nr);
        assert!(validate_rules(&bad3, &cur).is_err());
    }

    #[test]
    fn fetch_feed_local_http_and_scheme_guard() {
        use std::io::Write;
        assert!(fetch_feed("http://example.com/rules.pkg", None).is_err());
        assert!(fetch_feed("ftp://example.com/rules.pkg", None).is_err());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let mut req = [0u8; 512];
                let _ = s.read(&mut req);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello");
            }
        });
        let got = fetch_feed(&format!("http://127.0.0.1:{}/rules.pkg", port), None).unwrap();
        assert_eq!(got, b"hello");
        handle.join().unwrap();
    }

    #[test]
    fn apply_item_version_only_and_single_component() {
        let base = std::env::temp_dir().join(format!("runready-rules-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("rules")).unwrap();
        let cur = Rules::embedded();
        std::fs::write(base.join("rules").join("components.json"), serde_json::to_vec_pretty(&cur).unwrap()).unwrap();

        // 仅版本变化：可用空 id 单条应用
        let mut newer = cur.clone();
        newer.rules_version = "9.9.9".into();
        let upd = VerifiedUpdate {
            payload: Vec::new(),
            new_rules: newer.clone(),
            preview: UpdatePreview {
                old_version: cur.rules_version.clone(),
                new_version: newer.rules_version.clone(),
                signer_fp: "TEST".into(),
                ..Default::default()
            },
        };
        assert!(diff_items(&cur, &newer).is_empty());
        let (merged, remaining) = apply_item(&base, &cur, &upd, "").expect("version-only apply");
        assert_eq!(merged.rules_version, "9.9.9");
        assert_eq!(remaining, 0);
        let on_disk = Rules::load(&base);
        assert_eq!(on_disk.rules_version, "9.9.9");

        // 组件字段变更：只应用指定组件，其余保持旧值
        let mut newer2 = cur.clone();
        newer2.rules_version = "9.9.10".into();
        let first_id = cur.components.keys().next().unwrap().clone();
        newer2.components.get_mut(&first_id).unwrap().desc.push_str("（测试）");
        let items = diff_items(&cur, &newer2);
        assert_eq!(items.len(), 1);
        let upd2 = VerifiedUpdate {
            payload: Vec::new(),
            new_rules: newer2.clone(),
            preview: UpdatePreview {
                old_version: cur.rules_version.clone(),
                new_version: newer2.rules_version.clone(),
                signer_fp: "TEST".into(),
                ..Default::default()
            },
        };
        let (merged2, remaining2) = apply_item(&base, &cur, &upd2, &first_id).expect("single component apply");
        assert_eq!(merged2.components[&first_id].desc, newer2.components[&first_id].desc);
        assert_eq!(remaining2, 0);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn prepare_preview_detects_changes_and_rejects_tampered_pkg() {
        // 构造一个合法签名测试包：用自测消息只能测签名，无法伪造规则 payload；
        // 因此这里用库内规则生成篡改包，确认签名失败被拒。
        let cur = Rules::embedded();
        let payload = serde_json::to_vec(&cur).unwrap();
        let pkg = serde_json::json!({
            "schema": 1,
            "payload_b64": base64_encode_test(&payload),
            "signature_b64": SELFTEST_SIG_B64,
        });
        let raw = serde_json::to_vec(&pkg).unwrap();
        let err = verify_and_prepare(&cur, &raw).unwrap_err();
        assert!(err.contains("签名校验失败"), "err={}", err);
    }

    fn base64_encode_test(data: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in data.chunks(3) {
            let b0 = c[0] as u32;
            let b1 = *c.get(1).unwrap_or(&0) as u32;
            let b2 = *c.get(2).unwrap_or(&0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(T[((n >> 18) & 63) as usize] as char);
            out.push(T[((n >> 12) & 63) as usize] as char);
            out.push(if c.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
            out.push(if c.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
        }
        out
    }
}