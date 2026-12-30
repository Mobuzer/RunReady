use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const DEFAULT_RULES_JSON: &str = include_str!("../rules/components.json");

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rules {
    pub schema: u32,
    pub rules_version: String,
    pub updated: String,
    pub allowed_domains: Vec<String>,
    pub components: HashMap<String, ComponentRule>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ComponentRule {
    /// 名称（仅说明用）
    #[serde(default)]
    pub name: String,
    /// 官方当前最新版本基准（用于“可更新”比较，留空则不提示更新）
    #[serde(default)]
    pub latest: String,
    /// 期望的签名主体关键字（Authenticode SignerCertificate.Subject 或 CN）
    #[serde(default)]
    pub publisher: String,
    /// 官方下载地址（仅 A 级、且允许域名内）
    #[serde(default)]
    pub url: String,
    /// exe / msi / dism / winget
    #[serde(default)]
    pub kind: String,
    /// 静默安装参数
    #[serde(default)]
    pub silent_args: Vec<String>,
    /// 固定 SHA-256（规则库未提供时为空，此时仅以签名校验为准并如实记录）
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub needs_admin: bool,
    #[serde(default)]
    pub reboot: bool,
    #[serde(default)]
    pub size_mb: f64,
    /// 官方页面（引导安装 / 下载地址失效时的兜底）
    #[serde(default)]
    pub page: String,
    /// winget 包 ID（kind = winget 时使用）
    #[serde(default)]
    pub winget_id: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default)]
    pub who: String,
    #[serde(default)]
    pub uninstall: String,
    /// 界面展示的安装来源说明
    #[serde(default)]
    pub source_note: String,
    /// 常见程度分层：common（常用推荐）/ optional（按需）/ specific（仅特定软件/硬件需要）
    #[serde(default)]
    pub tier: String,
}

impl ComponentRule {
    pub fn tier_key(&self) -> &str {
        match self.tier.as_str() {
            "common" => "common",
            "specific" => "specific",
            _ => "optional",
        }
    }
}

impl Rules {
    pub fn embedded() -> Self {
        serde_json::from_str(DEFAULT_RULES_JSON).expect("内置规则库解析失败")
    }

    /// 优先使用程序目录 rules\components.json，损坏时回退到内置规则
    pub fn load(root: &Path) -> Self {
        let p = root.join("rules").join("components.json");
        if let Ok(text) = std::fs::read_to_string(&p) {
            if let Ok(r) = serde_json::from_str::<Rules>(&text) {
                return r;
            }
        }
        Self::embedded()
    }

    pub fn get(&self, id: &str) -> Option<&ComponentRule> {
        self.components.get(id)
    }

    /// 获取条目所属常见程度分层键：common / optional / specific
    pub fn tier_key_of(&self, id: &str) -> &str {
        self.get(id).map(|r| r.tier_key()).unwrap_or("optional")
    }

    /// 获取分层中文标签
    pub fn tier_label_of(&self, id: &str) -> &'static str {
        match self.tier_key_of(id) {
            "common" => "常用",
            "specific" => "特定",
            _ => "按需",
        }
    }

    /// 校验 URL 是否 https 且落在官方白名单域名内
    pub fn check_url(&self, url: &str) -> Result<String, String> {
        if !url.starts_with("https://") {
            return Err("下载地址不是 HTTPS，已拒绝".to_string());
        }
        let host = crate::util::url_host(url).ok_or_else(|| "无法解析下载地址域名".to_string())?;
        for d in &self.allowed_domains {
            let d = d.to_lowercase();
            if host == d || host.ends_with(&format!(".{}", d)) {
                return Ok(host);
            }
        }
        Err(format!("下载域名 {} 不在官方白名单内，已拒绝", host))
    }

    /// 该条目是否有可用的 A 级自动安装方案
    pub fn can_auto_install(&self, id: &str) -> bool {
        if let Some(r) = self.get(id) {
            match r.kind.as_str() {
                "exe" | "msi" => !r.url.is_empty() && self.check_url(&r.url).is_ok(),
                "dism" => true,
                "winget" => !r.winget_id.is_empty(),
                _ => false,
            }
        } else {
            false
        }
    }
}