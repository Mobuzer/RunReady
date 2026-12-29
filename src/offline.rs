//! 离线包：把 data\downloads 里已缓存的官方安装包导出成可携带的离线包（含 manifest.json 哈希清单），
//! 在离线机器上导入时逐项校验：条目是否在规则库、URL 是否仍在白名单、文件名是否符合官方地址、
//! SHA-256 是否与清单一致、Authenticode 签名主体是否匹配；任一不通过就拒绝使用。

use crate::install::{sha256_file, verify_signature};
use crate::rules::Rules;
use crate::util::*;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ManifestItem {
    pub id: String,
    pub name: String,
    pub arch: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
    pub url: String,
    pub publisher: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub kind: String,
    pub created: String,
    pub rules_version: String,
    pub os: String,
    pub items: Vec<ManifestItem>,
}

/// 导出：把缓存里的安装包复制到 dest，并生成 manifest.json
pub fn export_offline(root: &Path, rules: &Rules, settings: &crate::settings::Settings, dest: &Path) -> Result<String, String> {
    let base = crate::settings::downloads_dir(root, settings);
    // 从扫描缓存里补上架构信息（可缺省）
    #[derive(Deserialize)]
    struct CacheItem {
        id: String,
        #[serde(default)]
        arch: String,
    }
    #[derive(Deserialize)]
    struct CacheFile {
        #[serde(default)]
        items: Vec<CacheItem>,
    }
    let mut arches = std::collections::HashMap::new();
    if let Ok(t) = std::fs::read_to_string(root.join("data").join("scan_cache.json")) {
        if let Ok(c) = serde_json::from_str::<CacheFile>(&t) {
            for i in c.items {
                arches.insert(i.id, i.arch);
            }
        }
    }
    let mut items: Vec<ManifestItem> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&base) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let id = e.file_name().to_string_lossy().to_string();
            let Some(rule) = rules.get(&id) else { continue };
            if !matches!(rule.kind.as_str(), "exe" | "msi") {
                continue;
            }
            for f in std::fs::read_dir(&p).into_iter().flatten().flatten() {
                let fp = f.path();
                let fname = f.file_name().to_string_lossy().to_string();
                if !fp.is_file() || fname.ends_with(".part") {
                    continue;
                }
                let size = fp.metadata().map(|m| m.len()).unwrap_or(0);
                if size == 0 {
                    continue;
                }
                let sha = sha256_file(&fp).unwrap_or_default();
                items.push(ManifestItem {
                    id: id.clone(),
                    name: rule.name.clone(),
                    arch: arches.get(&id).cloned().unwrap_or_default(),
                    file: fname,
                    size,
                    sha256: sha,
                    url: rule.url.clone(),
                    publisher: rule.publisher.clone(),
                });
            }
        }
    }
    if items.is_empty() {
        return Err("缓存目录里还没有可导出的安装包：先在 A 级条目上点「安装」并确认，下载完成后缓存里才会有官方安装包".to_string());
    }
    std::fs::create_dir_all(dest).map_err(|e| format!("无法创建导出目录：{}", e))?;
    let mut total: u64 = 0;
    for it in &items {
        let from = base.join(&it.id).join(&it.file);
        let to_dir = dest.join(&it.id);
        std::fs::create_dir_all(&to_dir).map_err(|e| format!("无法创建目录 {}：{}", to_dir.display(), e))?;
        let to = to_dir.join(&it.file);
        if !to.is_file() || sha256_file(&to).unwrap_or_default() != it.sha256 {
            std::fs::copy(&from, &to).map_err(|e| format!("复制 {} 失败：{}", it.file, e))?;
        }
        total += it.size;
    }
    let manifest = Manifest {
        schema: 1,
        kind: "runtime-env-offline-package".to_string(),
        created: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        rules_version: rules.rules_version.clone(),
        os: os_info(),
        items: items.clone(),
    };
    let mpath = dest.join("manifest.json");
    std::fs::write(&mpath, serde_json::to_string_pretty(&manifest).unwrap_or_default()).map_err(|e| format!("写 manifest.json 失败：{}", e))?;
    crate::log_line(root, &format!("[offline] 导出 {} 项（{:.1} MB）到 {}", items.len(), total as f64 / 1048576.0, dest.display()));
    Ok(format!("已导出 {} 个安装包（{:.1} MB）和 manifest.json 到 {}", items.len(), total as f64 / 1048576.0, dest.display()))
}

/// 导入：从 src 读取 manifest.json，逐项校验后写入 data\downloads\{id}\
pub fn import_offline(root: &Path, rules: &Rules, settings: &crate::settings::Settings, src: &Path) -> Result<String, String> {
    let mpath = src.join("manifest.json");
    let text = std::fs::read_to_string(&mpath).map_err(|e| format!("读取 manifest.json 失败：{}（请选择离线包所在文件夹）", e))?;
    let manifest: Manifest = serde_json::from_str(&text).map_err(|e| format!("manifest.json 格式不正确：{}", e))?;
    if manifest.schema != 1 || manifest.kind != "runtime-env-offline-package" {
        return Err("不是本工具导出的离线包（manifest 类型或版本不匹配）".to_string());
    }
    if manifest.items.is_empty() {
        return Err("离线包清单里没有任何组件".to_string());
    }
    let base = crate::settings::downloads_dir(root, settings);
    let mut ok_n = 0usize;
    let mut errors: Vec<String> = Vec::new();
    for it in &manifest.items {
        let label = if it.name.is_empty() { it.id.clone() } else { it.name.clone() };
        let check = (|| -> Result<(), String> {
            let rule = rules.get(&it.id).ok_or_else(|| "规则库中没有该条目".to_string())?;
            if !matches!(rule.kind.as_str(), "exe" | "msi") {
                return Err("该条目不是离线安装包类型".to_string());
            }
            let host = rules.check_url(&it.url)?;
            if it.url != rule.url {
                return Err(format!("清单中的下载地址与规则库不一致（{}）", host));
            }
            if !rule.sha256.is_empty() && !rule.sha256.eq_ignore_ascii_case(&it.sha256) {
                return Err("清单中的 SHA-256 与规则库不一致".to_string());
            }
            let expect_name = url_file_name(&rule.url);
            if it.file != expect_name || it.file.contains('/') || it.file.contains('\\') || it.file.contains("..") {
                return Err("文件名与官方下载地址不符".to_string());
            }
            let fp = src.join(&it.id).join(&it.file);
            if !fp.is_file() {
                return Err("离线包中缺少该文件".to_string());
            }
            let size = fp.metadata().map(|m| m.len()).unwrap_or(0);
            if size == 0 || size != it.size {
                return Err(format!("文件大小不符（清单 {}，实际 {}）", it.size, size));
            }
            let sha = sha256_file(&fp).map_err(|e| format!("读取文件失败：{}", e))?;
            if it.sha256.is_empty() || !sha.eq_ignore_ascii_case(&it.sha256) {
                return Err("SHA-256 与清单不一致（文件可能被篡改或损坏）".to_string());
            }
            verify_signature(&fp, &rule.publisher).map_err(|e| format!("签名校验未通过：{}", e))?;
            // 校验通过 → 写入下载缓存（先写 .part 再改名）
            let to_dir = base.join(&it.id);
            std::fs::create_dir_all(&to_dir).map_err(|e| format!("创建缓存目录失败：{}", e))?;
            let tmp = to_dir.join(format!("{}.part", it.file));
            std::fs::copy(&fp, &tmp).map_err(|e| format!("写入缓存失败：{}", e))?;
            std::fs::rename(&tmp, to_dir.join(&it.file)).map_err(|e| format!("保存到缓存失败：{}", e))?;
            Ok(())
        })();
        match check {
            Ok(()) => {
                ok_n += 1;
                crate::log_line(root, &format!("[offline] 导入校验通过：{}（{}）sha256={}", it.id, it.file, it.sha256));
            }
            Err(e) => {
                crate::log_line(root, &format!("[offline] 拒绝导入 {}：{}", it.id, e));
                errors.push(format!("{}（{}）", label, e));
            }
        }
    }
    if ok_n == 0 {
        return Err(format!("离线包校验未通过，未导入任何文件：{}", errors.join("；")));
    }
    if errors.is_empty() {
        Ok(format!("导入完成：{} 个安装包全部校验通过并写入缓存", ok_n))
    } else {
        Ok(format!("导入完成：{} 项校验通过已写入缓存；{} 项被拒绝：{}", ok_n, errors.len(), errors.join("；")))
    }
}