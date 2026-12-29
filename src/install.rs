use crate::rules::Rules;
use crate::util::*;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub struct Outcome {
    pub ok: bool,
    pub message: String,
    pub exit_code: Option<i32>,
    pub source: String,
    pub sha256: String,
    pub file: String,
    pub reboot: bool,
}

impl Outcome {
    fn fail(msg: impl Into<String>) -> Self {
        Outcome { ok: false, message: msg.into(), exit_code: None, source: String::new(), sha256: String::new(), file: String::new(), reboot: false }
    }
}

/// 默认下载缓存目录（未设置自定义下载目录时使用）
#[allow(dead_code)]
pub fn downloads_dir(root: &Path) -> PathBuf {
    root.join("data").join("downloads")
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

fn download(url: &str, dest: &Path, proxy: Option<&str>, progress: &dyn Fn(String)) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建下载目录失败：{}", e))?;
    }
    let tmp = dest.with_extension("part");
    let mut agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(120))
        .user_agent("RuntimeEnvAssistant/0.1");
    if let Some(p) = proxy {
        let pr = ureq::Proxy::new(p).map_err(|e| format!("代理地址无效（{}）：{}", p, e))?;
        agent = agent.proxy(pr);
    }
    let resp = agent
        .build()
        .get(url)
        .call()
        .map_err(|e| format!("下载失败：{}", e))?;
    let total: u64 = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let mut reader = resp.into_reader();
    let mut file = std::fs::File::create(&tmp).map_err(|e| format!("写入下载文件失败：{}", e))?;
    let mut buf = [0u8; 65536];
    let mut got: u64 = 0;
    let mut last_report: u64 = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("下载中断：{}", e))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| format!("写入下载文件失败：{}", e))?;
        got += n as u64;
        if got - last_report > 2 * 1024 * 1024 {
            last_report = got;
            if total > 0 {
                progress(format!("下载中… {:.1} / {:.1} MB", got as f64 / 1048576.0, total as f64 / 1048576.0));
            } else {
                progress(format!("下载中… {:.1} MB", got as f64 / 1048576.0));
            }
        }
    }
    file.flush().ok();
    drop(file);
    if total > 0 && got != total {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("下载不完整（{}/{} 字节），已删除", got, total));
    }
    std::fs::rename(&tmp, dest).map_err(|e| format!("保存安装包失败：{}", e))?;
    Ok(())
}

/// 校验 Authenticode 签名：必须是 Valid，且签名主体包含期望的发布者
pub fn verify_signature(path: &Path, publisher: &str) -> Result<String, String> {
    let p = path.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference = 'Stop'; try {{ Import-Module (Join-Path $PSHOME 'Modules\\Microsoft.PowerShell.Security') -ErrorAction SilentlyContinue }} catch {{}}; try {{ $s = Get-AuthenticodeSignature -LiteralPath '{}' -ErrorAction Stop; if ($s.Status -ne 'Valid') {{ 'INVALID|' + $s.Status }} else {{ 'VALID|' + $s.SignerCertificate.Subject }} }} catch {{ 'ERROR|' + $_.Exception.Message }}",
        p
    );
    let out = run_ps(&script).map_err(|e| format!("签名校验失败：{}", e))?;
    let out = out.trim();
    if let Some(rest) = out.strip_prefix("VALID|") {
        if !publisher.is_empty() && !rest.to_lowercase().contains(&publisher.to_lowercase()) {
            return Err(format!("签名主体不匹配：期望包含「{}」，实际为 {}，已拒绝执行", publisher, rest));
        }
        Ok(rest.to_string())
    } else if let Some(rest) = out.strip_prefix("INVALID|") {
        Err(format!("安装包未通过数字签名校验（{}），已拒绝执行", rest))
    } else if let Some(rest) = out.strip_prefix("ERROR|") {
        Err(format!("签名校验出错：{}，已拒绝执行", rest))
    } else {
        Err(format!("签名校验返回异常结果（{}），已拒绝执行", out))
    }
}

/// 简单 base64 编码（用于 PowerShell -EncodedCommand 的 UTF-16LE 脚本）
fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// 通过 UAC 提权运行一段 PowerShell 脚本，返回其退出码
fn run_elevated_ps(inner: &str) -> Result<i32, String> {
    let utf16: Vec<u8> = inner.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let enc = b64(&utf16);
    let outer = format!(
        "try {{ $p = Start-Process -FilePath 'powershell.exe' -ArgumentList @('-NoProfile','-NonInteractive','-ExecutionPolicy','Bypass','-EncodedCommand','{}') -Verb RunAs -Wait -PassThru -ErrorAction Stop; exit $p.ExitCode }} catch {{ Write-Output ('ELEVATE|' + $_.Exception.Message); exit 1 }}",
        enc
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &outer])
        .output()
        .map_err(|e| format!("无法启动提权进程：{}", e))?;
    let stdout = decode_console(&out.stdout);
    let stderr = decode_console(&out.stderr);
    if stdout.contains("ELEVATE|") || (out.status.code() == Some(1) && (stdout.contains("canceled") || stderr.contains("canceled") || stdout.contains("取消") || stderr.contains("取消"))) {
        return Err("用户取消了管理员授权（UAC），未做任何改动".to_string());
    }
    Ok(out.status.code().unwrap_or(-1))
}

/// 提权执行：先尝试创建系统还原点，再运行安装器，返回（安装器退出码，还原点状态）
fn run_elevated(file: &str, args: &[String], marker: &Path) -> Result<(i32, String), String> {
    let args_ps = if args.is_empty() {
        "@()".to_string()
    } else {
        format!("@({})", args.iter().map(|a| ps_quote(a)).collect::<Vec<_>>().join(","))
    };
    let inner = format!(
        "$ErrorActionPreference = 'Continue'\n$rp = '未创建（未知原因）'\ntry {{ Checkpoint-Computer -Description '运行环境集成助手 安装前' -RestorePointType 'MODIFY_SETTINGS' -ErrorAction Stop; $rp = '已创建' }} catch {{ $rp = '未创建：' + $_.Exception.Message }}\ntry {{ Set-Content -LiteralPath {} -Value $rp -Encoding UTF8 }} catch {{}}\ntry {{ $p = Start-Process -FilePath {} -ArgumentList {} -Wait -PassThru -ErrorAction Stop; exit $p.ExitCode }} catch {{ exit 9009 }}",
        ps_quote(&marker.to_string_lossy()),
        ps_quote(file),
        args_ps
    );
    let code = run_elevated_ps(&inner)?;
    let rp = std::fs::read_to_string(marker).map(|s| s.trim().trim_start_matches('\u{feff}').to_string()).unwrap_or_else(|_| "未记录".to_string());
    Ok((code, rp))
}

fn run_direct(file: &str, args: &[String]) -> Result<i32, String> {
    let st = Command::new(file)
        .args(args)
        .status()
        .map_err(|e| format!("无法启动安装程序：{}", e))?;
    Ok(st.code().unwrap_or(-1))
}

/// 把系统还原点标记整理成用户能看懂的短句，避免把底层英文/长错误原样顶到界面
fn restore_note(rp: &str) -> String {
    if rp.starts_with("已创建") {
        return "已创建系统还原点".to_string();
    }
    let low = rp.to_lowercase();
    if rp.contains("未创建的") || rp.contains("尚未创建") {
        return "系统还原点未创建（不影响继续）".to_string();
    }
    if rp.contains("禁用了该服务") || rp.contains("没有启用") || low.contains("disabled") || low.contains("service") {
        return "系统还原点未创建（系统保护未开启，不影响继续）".to_string();
    }
    if rp == "未记录" || rp.is_empty() {
        return "系统还原点状态未记录（不影响继续）".to_string();
    }
    // 其他失败原因：只保留第一行并截断，避免界面被长报错淹没
    let brief: String = rp.lines().next().unwrap_or(rp).chars().take(40).collect();
    format!("系统还原点未创建（{}，不影响继续）", brief)
}

/// 常见安装器失败退出码的用户可读说明
fn failure_reason(code: i32) -> String {
    match code {
        112 | -2147024784 => "安装失败：系统盘（C 盘）可用空间不足，请先清理出足够空间后重试（退出码 112 / 0x80070070）".to_string(),
        5 | -2147024891 => "安装失败：权限不足或访问被拒绝（退出码 5）".to_string(),
        1602 | -2147024882 => "安装已取消（退出码 1602）".to_string(),
        1618 | 1619 => "安装失败：另一个安装程序正在运行，请稍后重试（退出码 1618）".to_string(),
        _ => format!("安装程序退出码 {}（失败/被取消/需要手动处理）", code),
    }
}

pub fn run_install(root: &Path, rules: &Rules, id: &str, base_dir: &Path, proxy: Option<&str>, progress: &dyn Fn(String)) -> Outcome {
    let Some(rule) = rules.get(id) else {
        return Outcome::fail("规则库中没有该组件的安装信息，无法自动安装");
    };
    let kind = rule.kind.as_str();
    if !matches!(kind, "exe" | "msi" | "dism" | "winget") {
        return Outcome::fail("该组件不是 A 级可自动安装项，只提供官方入口引导");
    }

    crate::log_line(root, &format!("[install] 开始处理 {} （kind={}）", id, kind));

    let mut sha_hex = String::new();
    let mut file_str = String::new();
    let mut source = rule.source_note.clone();

    if kind == "exe" || kind == "msi" {
        let host = match rules.check_url(&rule.url) {
            Ok(h) => h,
            Err(e) => return Outcome::fail(e),
        };
        source = format!("{}（{}）", rule.url, host);
        let dir = base_dir.join(id);
        let file = dir.join(url_file_name(&rule.url));
        let mut need_dl = true;

        if file.is_file() {
            progress("发现已缓存安装包，校验中…".into());
            let h = sha256_file(&file).unwrap_or_default();
            if !rule.sha256.is_empty() {
                if h.eq_ignore_ascii_case(&rule.sha256) {
                    need_dl = false;
                    sha_hex = h;
                }
            } else if verify_signature(&file, &rule.publisher).is_ok() {
                need_dl = false;
                sha_hex = h;
            }
        }

        if need_dl {
            progress(format!("正在从官方域名 {} 下载…", host));
            crate::log_line(root, &format!("[install] 下载 {} → {}", rule.url, file.display()));
            if let Err(e) = download(&rule.url, &file, proxy, progress) {
                crate::log_line(root, &format!("[install] 下载失败：{}", e));
                return Outcome::fail(e);
            }
            sha_hex = sha256_file(&file).unwrap_or_default();
            if !rule.sha256.is_empty() && !sha_hex.eq_ignore_ascii_case(&rule.sha256) {
                let _ = std::fs::remove_file(&file);
                return Outcome::fail("SHA-256 与规则库不一致，已删除安装包并拒绝安装");
            }
            if rule.sha256.is_empty() {
                crate::log_line(root, &format!("[install] 规则库未提供固定 SHA-256，仅以签名校验为准；实际 SHA-256={}", sha_hex));
            }
        }

        progress("正在校验数字签名（Authenticode）…".into());
        match verify_signature(&file, &rule.publisher) {
            Ok(subject) => crate::log_line(root, &format!("[install] 签名有效：{}；SHA-256={}", subject, sha_hex)),
            Err(e) => {
                crate::log_line(root, &format!("[install] 签名校验失败：{}", e));
                return Outcome::fail(e);
            }
        }
        file_str = file.to_string_lossy().to_string();
    }

    // 执行安装
    progress("正在执行安装（可能需要管理员授权）…".into());
    let marker = root.join("data").join("last_restore.txt");
    let _ = std::fs::remove_file(&marker);

    let exec_result: Result<(i32, String), String> = match kind {
        "exe" => {
            if rule.needs_admin {
                run_elevated(&file_str, &rule.silent_args, &marker)
            } else {
                run_direct(&file_str, &rule.silent_args).map(|c| (c, "跳过（无需管理员）".to_string()))
            }
        }
        "msi" => {
            let mut args = vec!["/i".to_string(), file_str.clone(), "/qn".to_string(), "/norestart".to_string()];
            args.extend(rule.silent_args.iter().cloned());
            if rule.needs_admin {
                run_elevated("msiexec.exe", &args, &marker)
            } else {
                run_direct("msiexec.exe", &args).map(|c| (c, "跳过（无需管理员）".to_string()))
            }
        }
        "dism" => {
            let args = vec!["/Online".into(), "/Enable-Feature".into(), "/FeatureName:NetFx3".into(), "/All".into(), "/NoRestart".into()];
            run_elevated("dism.exe", &args, &marker)
        }
        "winget" => {
            let mut args = vec![
                "install".to_string(), "--id".into(), rule.winget_id.clone(), "-e".into(),
                "--source".into(), "winget".into(),
                "--accept-package-agreements".into(), "--accept-source-agreements".into(),
                "--disable-interactivity".into(), "--silent".into(),
            ];
            args.extend(rule.silent_args.iter().cloned());
            // 用 cmd /c 包装以便 ExitCode 正确返回
            let ps = format!("winget {}", args.iter().map(|a| if a.contains(' ') { ps_quote(a) } else { a.clone() }).collect::<Vec<_>>().join(" "));
            let inner = format!(
                "$ErrorActionPreference = 'Continue'\ntry {{ Set-Content -LiteralPath {} -Value '未创建（winget 不涉及系统还原点）' -Encoding UTF8 }} catch {{}}\n$p = Start-Process -FilePath 'cmd.exe' -ArgumentList @('/c', {}) -Wait -PassThru\nif ($p.ExitCode -eq 0) {{ exit 0 }} else {{ exit $p.ExitCode }}",
                ps_quote(&marker.to_string_lossy()),
                ps_quote(&ps)
            );
            let res = run_elevated_ps(&inner).map(|c| (c, "未创建（winget 不涉及系统还原点）".to_string()));
            res
        }
        _ => Err("不支持的安装类型".to_string()),
    };

    match exec_result {
        Ok((code, rp)) => {
            let reboot = code == 3010;
            let ok = code == 0 || code == 1641 || code == 3010;
            let rp_note = restore_note(&rp);
            let mut msg = if ok {
                format!("安装程序已结束（退出码 {}），{}。正在复验…", code, rp_note)
            } else if code == 9009 {
                format!("安装程序启动失败（退出码 9009），{}", rp_note)
            } else {
                format!("{}，{}", failure_reason(code), rp_note)
            };
            if ok && (rule.reboot || reboot) {
                msg.push_str(" 该组件通常需要重启后生效，本工具不会自动重启。");
            }
            crate::log_line(root, &format!("[install] {} 结束 code={} 结果={} 还原点={}", id, code, if ok { "成功" } else { "失败" }, rp_note));
            Outcome { ok, message: msg, exit_code: Some(code), source, sha256: sha_hex, file: file_str, reboot: rule.reboot || reboot }
        }
        Err(e) => {
            crate::log_line(root, &format!("[install] {} 异常：{}", id, e));
            Outcome::fail(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_reason_disk_full_is_explained() {
        let s = failure_reason(112);
        assert!(s.contains("磁盘") || s.contains("空间不足"), "got: {}", s);
        assert!(failure_reason(-2147024784).contains("0x80070070"));
        assert!(failure_reason(1602).contains("取消"));
        assert!(failure_reason(42).contains("42"));
    }

    #[test]
    fn restore_note_short_and_friendly() {
        assert_eq!(restore_note("已创建"), "已创建系统还原点");
        let s = restore_note("未创建：由于以下错误，无法运行此命令: 由于禁用了该服务或没有启用与该服务关联的设备，无法启动该服务。");
        assert_eq!(s, "系统还原点未创建（系统保护未开启，不影响继续）");
        assert!(restore_note("未创建：Some very long error\nsecond line").contains("不影响继续"));
        assert!(!restore_note("未创建：Some very long error\nsecond line").contains('\n'));
    }
}