//! 程序自身更新：手动检查 GitHub Release、下载并校验安装包、覆盖安装当前目录。
//! 不后台自动检查；仅用户点击「检查更新 / 更新」时联网。
//! 检查走 github.com 的 releases/latest 重定向，不调用有匿名限流的 GitHub API。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

pub const RELEASE_LATEST_URL: &str = "https://github.com/Mobuzer/RunReady/releases/latest";
const RELEASE_DOWNLOAD_BASE: &str = "https://github.com/Mobuzer/RunReady/releases/download";
const MAX_DOWNLOAD_BYTES: usize = 128 * 1024 * 1024;
const MAX_SUMS_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub version: String,
    pub setup_name: String,
    pub setup_url: String,
    pub sums_url: String,
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn agent(proxy: Option<&str>, max_redirects: u32) -> Result<ureq::Agent, String> {
    let mut b = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .timeout_write(Duration::from_secs(10))
        .redirects(max_redirects)
        .user_agent(&format!("RunReady/{}", current_version()));
    if let Some(p) = proxy {
        let pr = ureq::Proxy::new(p).map_err(|e| format!("代理地址无效（{}）：{}", p, e))?;
        b = b.proxy(pr);
    }
    Ok(b.build())
}

fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let t = s.trim().trim_start_matches(['v', 'V']);
    let mut nums = t.split('.');
    let a = nums.next()?.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()?;
    let b = nums.next().unwrap_or("0").chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0);
    let c = nums.next().unwrap_or("0").chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0);
    Some((a, b, c))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => latest.trim() != current.trim(),
    }
}

fn parse_tag_location(location: &str) -> Option<(String, String)> {
    let idx = location.find("/releases/tag/")?;
    let rest = &location[idx + "/releases/tag/".len()..];
    let tag = rest
        .split(['?', '#', '/'])
        .next()?
        .trim()
        .to_string();
    if tag.is_empty() {
        return None;
    }
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    if parse_version(&version).is_none() {
        return None;
    }
    Some((tag, version))
}

/// 查询 GitHub 最新正式 Release（releases/latest 会跳过预发布）；不下载安装包。
pub fn check_latest(proxy: Option<&str>) -> Result<ReleaseInfo, String> {
    let ag = agent(proxy, 0)?;
    let resp = match ag
        .get(RELEASE_LATEST_URL)
        .set("Accept", "text/html")
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) if (300..400).contains(&code) => r,
        Err(ureq::Error::Status(404, _)) => return Err("未找到已发布的 RunReady 版本".to_string()),
        Err(ureq::Error::Status(code, _)) => return Err(format!("检查程序更新失败：HTTP {}", code)),
        Err(ureq::Error::Transport(t)) => {
            return Err(format!("无法连接 GitHub（请检查网络或代理设置）：{}", t));
        }
    };
    let location = resp.header("Location").unwrap_or("").trim().to_string();
    let (tag, version) = parse_tag_location(&location)
        .ok_or_else(|| format!("未识别到最新版本号（跳转地址：{}）", if location.is_empty() { "空" } else { &location }))?;
    let setup_name = format!("RunReady-{}-x64-setup.exe", version);
    let base = format!("{}/{}", RELEASE_DOWNLOAD_BASE, tag);
    Ok(ReleaseInfo {
        setup_url: format!("{}/{}", base, setup_name),
        sums_url: format!("{}/SHA256SUMS.txt", base),
        version,
        setup_name,
    })
}

fn download_bytes(ag: &ureq::Agent, url: &str, max: usize, what: &str) -> Result<Vec<u8>, String> {
    let resp = ag.get(url).call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("下载{}失败：HTTP {}", what, code),
        ureq::Error::Transport(t) => format!("下载{}失败：{}", what, t),
    })?;
    if let Some(len) = resp.header("Content-Length").and_then(|v| v.trim().parse::<usize>().ok()) {
        if len > max {
            return Err(format!("{}文件过大", what));
        }
    }
    let mut buf = Vec::new();
    resp.into_reader()
        .take((max + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取{}失败：{}", what, e))?;
    if buf.len() > max {
        return Err(format!("{}文件过大", what));
    }
    Ok(buf)
}

/// 下载新版 setup.exe 与 SHA256SUMS.txt，并按发布清单校验 SHA-256。
pub fn download_and_verify(info: &ReleaseInfo, proxy: Option<&str>) -> Result<PathBuf, String> {
    if info.setup_url.trim().is_empty() || info.sums_url.trim().is_empty() {
        return Err("该版本缺少安装包或校验清单".to_string());
    }
    let ag = agent(proxy, 5)?;
    let sums = download_bytes(&ag, &info.sums_url, MAX_SUMS_BYTES, "校验清单")?;
    let sums_text = String::from_utf8_lossy(&sums);
    let expected = sums_text
        .lines()
        .filter_map(|line| {
            let mut it = line.split_whitespace();
            let hash = it.next()?;
            let name = it.next()?.trim_start_matches('*');
            if name == info.setup_name {
                Some(hash.to_lowercase())
            } else {
                None
            }
        })
        .next()
        .ok_or_else(|| format!("SHA256SUMS.txt 中没有 {} 的校验值", info.setup_name))?;
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("SHA256SUMS.txt 中的校验值格式非法".to_string());
    }
    let bytes = download_bytes(&ag, &info.setup_url, MAX_DOWNLOAD_BYTES, "安装包")?;
    let actual = hex::encode(Sha256::digest(&bytes));
    if actual != expected {
        return Err(format!("安装包校验失败：期望 {}，实际 {}", expected, actual));
    }
    let dir = std::env::temp_dir().join("RunReady-update");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建更新临时目录失败：{}", e))?;
    let path = dir.join(&info.setup_name);
    std::fs::write(&path, &bytes).map_err(|e| format!("写入安装包失败：{}", e))?;
    Ok(path)
}

fn ps_quote(p: &Path) -> String {
    p.to_string_lossy().replace('\'', "''")
}

fn build_update_script(tmp: &Path, pid: u32, exe_dir: &Path, installer: &Path) -> String {
    let log = tmp.join("update.log");
    format!(
        "$ErrorActionPreference = 'SilentlyContinue'\r\n\
$log = '{log}'\r\n\
\"[$(Get-Date -Format o)] wait pid {pid}\" | Out-File -LiteralPath $log -Append -Encoding utf8\r\n\
$pidToWait = {pid}\r\n\
while (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue) {{ Start-Sleep -Milliseconds 300 }}\r\n\
Start-Sleep -Milliseconds 800\r\n\
$dir = '{dir}'\r\n\
$installer = '{installer}'\r\n\
\"[$(Get-Date -Format o)] run installer $installer -> $dir\" | Out-File -LiteralPath $log -Append -Encoding utf8\r\n\
$p = Start-Process -FilePath $installer -ArgumentList @('/S', ('/D=' + $dir)) -Wait -WindowStyle Hidden -PassThru\r\n\
\"[$(Get-Date -Format o)] installer exit $($p.ExitCode)\" | Out-File -LiteralPath $log -Append -Encoding utf8\r\n\
if (Test-Path -LiteralPath (Join-Path $dir 'runtime-env-assistant.exe')) {{\r\n\
  Start-Process -FilePath (Join-Path $dir 'runtime-env-assistant.exe') -WorkingDirectory $dir\r\n\
  \"[$(Get-Date -Format o)] restarted\" | Out-File -LiteralPath $log -Append -Encoding utf8\r\n\
}}\r\n",
        log = ps_quote(&log),
        pid = pid,
        dir = ps_quote(exe_dir),
        installer = ps_quote(installer),
    )
}

/// 启动后台更新脚本，等待当前进程退出后静默覆盖安装并重新启动。
/// 安装器升级时会保留现有 rules\components.json 与 language.txt，脚本不再回写旧备份。
/// 调用方随后应立刻退出当前进程。
pub fn launch_update(exe_dir: &Path, installer: &Path) -> Result<PathBuf, String> {
    let exe = exe_dir.join("runtime-env-assistant.exe");
    if !exe.is_file() {
        return Err("找不到当前程序路径，无法自动更新".to_string());
    }
    if !exe_dir.join("uninstall.exe").is_file() {
        return Err("当前是便携版，无法自动覆盖更新，请手动下载新版安装包".to_string());
    }
    let tmp = installer
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::env::temp_dir().join("RunReady-update"));
    let script = tmp.join("run-update.ps1");
    let body = build_update_script(&tmp, std::process::id(), exe_dir, installer);
    std::fs::write(&script, body).map_err(|e| format!("写入更新脚本失败：{}", e))?;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
            &script.to_string_lossy(),
        ])
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|e| format!("启动更新脚本失败：{}", e))?;
    Ok(script)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare_works() {
        assert!(is_newer("1.2.1", "1.2.0"));
        assert!(is_newer("v1.10.0", "1.9.9"));
        assert!(!is_newer("1.2.0", "1.2.0"));
        assert!(!is_newer("1.1.9", "1.2.0"));
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
    }

    #[test]
    fn parse_tag_location_works() {
        assert_eq!(
            parse_tag_location("https://github.com/Mobuzer/RunReady/releases/tag/v1.2.3"),
            Some(("v1.2.3".to_string(), "1.2.3".to_string()))
        );
        assert_eq!(
            parse_tag_location("/Mobuzer/RunReady/releases/tag/v1.2.3?expanded=true"),
            Some(("v1.2.3".to_string(), "1.2.3".to_string()))
        );
        assert_eq!(parse_tag_location("https://github.com/other"), None);
        assert_eq!(parse_tag_location("/releases/tag/rules-v1"), None);
    }

    #[test]
    fn update_script_is_valid_powershell() {
        let tmp = std::env::temp_dir().join(format!("runready-update-script-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let script = build_update_script(
            &tmp,
            4242,
            Path::new(r"D:\Software\RunReady"),
            &tmp.join("RunReady-9.9.9-x64-setup.exe"),
        );
        assert!(script.contains("Start-Process -FilePath $installer -ArgumentList @('/S', ('/D=' + $dir))"));
        assert!(script.contains(r"D:\Software\RunReady"));
        let p = tmp.join("run-update.ps1");
        std::fs::write(&p, &script).unwrap();
        let cmd = format!(
            "$null = [scriptblock]::Create([IO.File]::ReadAllText('{}')); exit 0",
            p.to_string_lossy().replace('\'', "''")
        );
        let status = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &cmd])
            .status()
            .expect("spawn powershell");
        assert!(status.success(), "generated update script should parse: {}", script);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}