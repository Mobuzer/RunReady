use crate::rules::Rules;
use crate::util::*;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const PREFETCH_CANCELLED: &str = "已取消预下载";

/// 一次安装队列内共享的系统还原点状态：整批只尝试创建一次，后续项复用结果
#[derive(Default)]
pub struct RestoreState {
    attempted: bool,
    result: Option<String>,
}

pub struct Outcome {
    pub ok: bool,
    pub message: String,
    pub exit_code: Option<i32>,
    pub source: String,
    pub sha256: String,
    pub file: String,
    pub reboot: bool,
    /// MSI 等安装器生成的日志文件路径（无则为空）
    pub log_path: String,
}

impl Outcome {
    fn fail(msg: impl Into<String>) -> Self {
        Outcome { ok: false, message: msg.into(), exit_code: None, source: String::new(), sha256: String::new(), file: String::new(), reboot: false, log_path: String::new() }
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

#[cfg(windows)]
fn free_space_bytes(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut free_available: u64 = 0;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free_available, std::ptr::null_mut(), std::ptr::null_mut()) };
    if ok != 0 { Some(free_available) } else { None }
}

/// 找到路径最近的一个已存在祖先目录查询其所在卷可用空间（目录尚未创建时也能判断）
fn free_space_for_path(path: &Path) -> Option<u64> {
    let mut cur = path;
    loop {
        if cur.exists() {
            return free_space_bytes(cur);
        }
        cur = cur.parent()?;
    }
}

/// 按规则库预估大小（含 15% 冗余和 64 MB 安全余量）计算下载前最低可用空间要求
fn needed_download_bytes(size_mb: f64) -> u64 {
    if size_mb <= 0.0 {
        0
    } else {
        ((size_mb * 1.15 * 1048576.0).ceil() as u64).saturating_add(64 * 1048576)
    }
}

fn is_permanent_download_error(e: &str) -> bool {
    e.contains("404")
        || e.contains("403")
        || e.contains("代理地址无效")
        || e.contains("写入下载文件失败")
        || e.contains("创建下载目录失败")
        || e.contains("保存安装包失败")
        || e.contains(PREFETCH_CANCELLED)
}

fn cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false)
}

/// 任一层取消信号（单项跳过 / 整批取消剩余）生效即停止下载
fn cancelled_any(item: Option<&AtomicBool>, queue: Option<&AtomicBool>) -> bool {
    cancelled(item) || cancelled(queue)
}

/// 下载并在网络类错误时最多重试 2 次（总计 3 次尝试），避免偶发断流直接失败
fn download(url: &str, dest: &Path, proxy: Option<&str>, progress: &dyn Fn(String)) -> Result<(), String> {
    download_cancellable(url, dest, proxy, progress, None, None)
}

fn download_cancellable(
    url: &str,
    dest: &Path,
    proxy: Option<&str>,
    progress: &dyn Fn(String),
    cancel: Option<&AtomicBool>,
    queue_cancel: Option<&AtomicBool>,
) -> Result<(), String> {
    let mut last = String::new();
    for attempt in 1..=3 {
        if cancelled_any(cancel, queue_cancel) {
            return Err(PREFETCH_CANCELLED.to_string());
        }
        if attempt > 1 {
            progress("下载中断，正在重试…".to_string());
            for _ in 0..(attempt - 1) {
                if cancelled_any(cancel, queue_cancel) {
                    return Err(PREFETCH_CANCELLED.to_string());
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        match download_once(url, dest, proxy, progress, cancel, queue_cancel) {
            Ok(()) => return Ok(()),
            Err(e) => {
                // 预下载被队列取消：不删分片，留待下次续传
                if cancelled_any(cancel, queue_cancel) || e.contains(PREFETCH_CANCELLED) {
                    return Err(PREFETCH_CANCELLED.to_string());
                }
                // 416：本地残留分片与服务器文件不匹配，删除后从头重试
                if e.contains("416") {
                    let _ = std::fs::remove_file(dest.with_extension("part"));
                }
                // 404/403、代理配置错误和本地磁盘写入错误属于确定性失败，不重试
                if is_permanent_download_error(&e) {
                    let _ = std::fs::remove_file(dest.with_extension("part"));
                    return Err(e);
                }
                last = e;
            }
        }
    }
    Err(last)
}

fn resume_plan(partial: u64, status: u16, content_length: Option<u64>) -> (bool, u64, u64) {
    let resumed = partial > 0 && status == 206;
    let base = if resumed { partial } else { 0 };
    let total = content_length.map(|n| base + n).unwrap_or(0);
    (resumed, base, total)
}

fn download_once(
    url: &str,
    dest: &Path,
    proxy: Option<&str>,
    progress: &dyn Fn(String),
    cancel: Option<&AtomicBool>,
    queue_cancel: Option<&AtomicBool>,
) -> Result<(), String> {
    if cancelled_any(cancel, queue_cancel) {
        return Err(PREFETCH_CANCELLED.to_string());
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建下载目录失败：{}", e))?;
    }
    let tmp = dest.with_extension("part");
    let partial: u64 = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    // 较短的连接/读取超时：既避免弱网长时间卡死，也让「取消剩余」能及时停止后台预下载
    let mut agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(20))
        .user_agent("RuntimeEnvAssistant/0.1");
    if let Some(p) = proxy {
        let pr = ureq::Proxy::new(p).map_err(|e| format!("代理地址无效（{}）：{}", p, e))?;
        agent = agent.proxy(pr);
    }
    let resp = {
        let mut req = agent.build().get(url);
        if partial > 0 {
            req = req.set("Range", &format!("bytes={}-", partial));
            progress(format!("继续下载（已有 {:.1} MB 缓存）…", partial as f64 / 1048576.0));
        }
        req.call().map_err(|e| format!("下载失败：{}", e))?
    };
    let content_length = resp.header("Content-Length").and_then(|v| v.parse::<u64>().ok());
    let (resumed, base, total) = resume_plan(partial, resp.status(), content_length);
    let mut reader = resp.into_reader();
    let mut file = if resumed {
        std::fs::OpenOptions::new()
            .append(true)
            .open(&tmp)
            .map_err(|e| format!("写入下载文件失败：{}", e))?
    } else {
        std::fs::File::create(&tmp).map_err(|e| format!("写入下载文件失败：{}", e))?
    };
    let mut buf = [0u8; 65536];
    let mut got: u64 = base;
    let mut last_report: u64 = got;
    let mut last_tick = Instant::now();
    let mut last_tick_bytes: u64 = got;
    let mut speed_bps: f64 = 0.0;
    loop {
        if cancelled_any(cancel, queue_cancel) {
            return Err(PREFETCH_CANCELLED.to_string());
        }
        let n = reader.read(&mut buf).map_err(|e| format!("下载中断：{}", e))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| format!("写入下载文件失败：{}", e))?;
        got += n as u64;
        if got - last_report >= 1024 * 1024 || last_tick.elapsed() >= Duration::from_secs(1) {
            let dt = last_tick.elapsed().as_secs_f64().max(0.001);
            let inst = (got - last_tick_bytes) as f64 / dt;
            speed_bps = if speed_bps <= 0.0 { inst } else { speed_bps * 0.7 + inst * 0.3 };
            last_tick = Instant::now();
            last_tick_bytes = got;
            last_report = got;
            let speed_mb = speed_bps / 1048576.0;
            if total > 0 {
                let remain_secs = total.saturating_sub(got) as f64 / speed_bps.max(1.0);
                let eta = if remain_secs >= 60.0 {
                    format!("{} 分 {} 秒", (remain_secs / 60.0).floor() as u64, (remain_secs % 60.0).ceil() as u64)
                } else {
                    format!("{} 秒", remain_secs.ceil() as u64)
                };
                progress(format!(
                    "下载中… {:.1} / {:.1} MB · {:.1} MB/s · 剩余约 {}",
                    got as f64 / 1048576.0,
                    total as f64 / 1048576.0,
                    speed_mb,
                    eta
                ));
            } else {
                progress(format!("下载中… {:.1} MB · {:.1} MB/s", got as f64 / 1048576.0, speed_mb));
            }
        }
    }
    file.flush().ok();
    drop(file);
    if total > 0 && got != total {
        return Err(format!("下载不完整（{}/{} 字节），保留分片以便重试", got, total));
    }
    // Windows 上 rename 不能覆盖已存在的目标文件：旧缓存校验失败后重新下载时先移除旧文件
    if dest.exists() {
        std::fs::remove_file(dest).map_err(|e| format!("覆盖旧缓存失败：{}", e))?;
    }
    std::fs::rename(&tmp, dest).map_err(|e| format!("保存安装包失败：{}", e))?;
    Ok(())
}

/// 把 DN 拆成 RDN 片段（处理引号与反斜杠转义，避免被值里的逗号拆坏）
fn split_dn(subject: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut escaped = false;
    for ch in subject.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
        } else if ch == '\\' {
            cur.push(ch);
            escaped = true;
        } else if ch == '"' {
            in_quotes = !in_quotes;
            cur.push(ch);
        } else if ch == ',' && !in_quotes {
            if !cur.trim().is_empty() {
                parts.push(cur.trim().to_string());
            }
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    if !cur.trim().is_empty() {
        parts.push(cur.trim().to_string());
    }
    parts
}

fn normalize_identity(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn dn_attr_equals(subject: &str, attr: &str, expected: &str) -> bool {
    let want = normalize_identity(expected);
    if want.is_empty() || subject.trim().is_empty() {
        return false;
    }
    for part in split_dn(subject) {
        let Some((k, v)) = part.split_once('=') else { continue };
        if !k.trim().eq_ignore_ascii_case(attr) {
            continue;
        }
        let mut val = v.trim().to_string();
        if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
            val = val[1..val.len() - 1].to_string();
        }
        val = val.replace("\\,", ",").replace("\\\"", "\"").replace("\\\\", "\\");
        if normalize_identity(&val) == want {
            return true;
        }
    }
    false
}

/// 发布者精确匹配：要求证书 Subject 的 CN 或 O 完整等于期望发布者（不区分大小写、折叠空白），
/// 不再接受任意字段里“包含”关键字的宽松匹配。.NET 官方签名主体是 `CN=.NET, O=Microsoft Corporation`，
/// 因此 CN / O 任一精确匹配即可覆盖微软、Python 等官方证书。
pub fn publisher_matches_subject(subject: &str, publisher: &str) -> bool {
    if publisher.trim().is_empty() {
        return true;
    }
    dn_attr_equals(subject, "CN", publisher) || dn_attr_equals(subject, "O", publisher)
}

/// 解析 PowerShell `Get-AuthenticodeSignature` 探测结果（`VALID|Subject|Thumbprint` / `INVALID|…` / `ERROR|…`），
/// 独立成纯函数便于单测覆盖篡改、未签名与非法返回等边界。
pub fn parse_signature_output(out: &str, publisher: &str) -> Result<String, String> {
    let out = out.trim();
    if let Some(rest) = out.strip_prefix("VALID|") {
        let (subject, thumb) = rest.split_once('|').unwrap_or((rest, ""));
        if !publisher_matches_subject(subject, publisher) {
            return Err(format!("签名主体不匹配：期望证书 CN 或 O 精确等于「{}」，实际为 {}，已拒绝执行", publisher, subject));
        }
        if thumb.trim().is_empty() {
            Ok(subject.to_string())
        } else {
            Ok(format!("{}（证书指纹 {}）", subject, thumb.trim()))
        }
    } else if let Some(rest) = out.strip_prefix("INVALID|") {
        Err(format!("安装包未通过数字签名校验（{}），已拒绝执行", rest))
    } else if let Some(rest) = out.strip_prefix("ERROR|") {
        Err(format!("签名校验出错：{}，已拒绝执行", rest))
    } else {
        Err(format!("签名校验返回异常结果（{}），已拒绝执行", out))
    }
}

/// 校验 Authenticode 签名：必须是 Valid，且证书 CN 或 O 完整等于期望的发布者
pub fn verify_signature(path: &Path, publisher: &str) -> Result<String, String> {
    let p = path.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference = 'Stop'; try {{ Import-Module (Join-Path $PSHOME 'Modules\\Microsoft.PowerShell.Security') -ErrorAction SilentlyContinue }} catch {{}}; try {{ $s = Get-AuthenticodeSignature -LiteralPath '{}' -ErrorAction Stop; if ($s.Status -ne 'Valid') {{ 'INVALID|' + $s.Status }} else {{ 'VALID|' + $s.SignerCertificate.Subject + '|' + $s.SignerCertificate.Thumbprint }} }} catch {{ 'ERROR|' + $_.Exception.Message }}",
        p
    );
    let out = run_ps(&script).map_err(|e| format!("签名校验失败：{}", e))?;
    parse_signature_output(&out, publisher)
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

/// 通过 UAC 提权运行一段 PowerShell 脚本，返回其退出码。
/// 外层查询进程用 CREATE_NO_WINDOW、内层提权进程用 -WindowStyle Hidden，避免蓝色控制台窗口闪现/抢焦点；
/// UAC 安全桌面提示会显示为已签名的 Windows PowerShell，这是预期行为。
fn run_elevated_ps(inner: &str) -> Result<i32, String> {
    let utf16: Vec<u8> = inner.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let enc = b64(&utf16);
    let outer = format!(
        "try {{ $p = Start-Process -FilePath 'powershell.exe' -ArgumentList @('-NoProfile','-NonInteractive','-WindowStyle','Hidden','-ExecutionPolicy','Bypass','-EncodedCommand','{}') -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ErrorAction Stop; exit $p.ExitCode }} catch {{ Write-Output ('ELEVATE|' + $_.Exception.Message); exit 1 }}",
        enc
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &outer])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法启动提权进程：{}", e))?;
    let stdout = decode_console(&out.stdout);
    let stderr = decode_console(&out.stderr);
    if stdout.contains("ELEVATE|")
        || (out.status.code() == Some(1)
            && (stdout.contains("canceled") || stderr.contains("canceled") || stdout.contains("取消") || stderr.contains("取消")))
    {
        let detail = stdout
            .lines()
            .find(|l| l.contains("取消") || l.contains("canceled"))
            .or_else(|| stderr.lines().find(|l| l.contains("取消") || l.contains("canceled")))
            .unwrap_or("");
        if detail.contains("取消") || detail.contains("canceled") {
            return Err("用户取消了管理员授权（UAC），未做任何改动".to_string());
        }
        return Err("UAC 管理员授权未通过，未做任何改动".to_string());
    }
    Ok(out.status.code().unwrap_or(-1))
}

/// 提权执行：整批首次提权安装前尝试创建系统还原点，后续项复用该结果
fn run_elevated(file: &str, args: &[String], marker: &Path, restore: &mut RestoreState) -> Result<(i32, String), String> {
    let args_ps = if args.is_empty() {
        "@()".to_string()
    } else {
        format!("@({})", args.iter().map(|a| ps_quote(a)).collect::<Vec<_>>().join(","))
    };
    let inner = if restore.attempted {
        format!(
            "$ErrorActionPreference = 'Continue'\ntry {{ $p = Start-Process -FilePath {} -ArgumentList {} -Wait -PassThru -ErrorAction Stop; exit $p.ExitCode }} catch {{ exit 9009 }}",
            ps_quote(file),
            args_ps
        )
    } else {
        format!(
            "$ErrorActionPreference = 'Continue'\n$rp = '未创建（未知原因）'\ntry {{ Checkpoint-Computer -Description 'RunReady 安装前' -RestorePointType 'MODIFY_SETTINGS' -ErrorAction Stop; $rp = '已创建' }} catch {{ $rp = '未创建：' + $_.Exception.Message }}\ntry {{ Set-Content -LiteralPath {} -Value $rp -Encoding UTF8 }} catch {{}}\ntry {{ $p = Start-Process -FilePath {} -ArgumentList {} -Wait -PassThru -ErrorAction Stop; exit $p.ExitCode }} catch {{ exit 9009 }}",
            ps_quote(&marker.to_string_lossy()),
            ps_quote(file),
            args_ps
        )
    };
    let code = run_elevated_ps(&inner)?;
    if restore.attempted {
        return Ok((code, restore.result.clone().unwrap_or_else(|| "未记录".to_string())));
    }
    let rp = std::fs::read_to_string(marker)
        .map(|s| s.trim().trim_start_matches('\u{feff}').to_string())
        .unwrap_or_else(|_| "未记录".to_string());
    restore.attempted = true;
    restore.result = Some(rp.clone());
    Ok((code, rp))
}

fn run_direct(file: &str, args: &[String]) -> Result<i32, String> {
    let st = Command::new(file)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("无法启动安装程序：{}", e))?;
    Ok(st.code().unwrap_or(-1))
}

/// winget 是否可用（Windows 10/11 的「应用安装程序」）；不可用时提前给出明确提示而不是提权后报未知退出码
fn winget_available() -> bool {
    crate::util::run_ps("if (Get-Command winget.exe -ErrorAction SilentlyContinue) { 'YES' } else { 'NO' }")
        .map(|s| s.trim().eq_ignore_ascii_case("YES"))
        .unwrap_or(false)
}

/// 安装前只读预检系统还原点可用性（提权前能读到的信息有限，诚实说明而非承诺可用）
pub fn restore_preflight_note() -> &'static str {
    let disabled = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\SystemRestore")
        .ok()
        .and_then(|k| k.get_value::<u32, _>("DisableSR").ok())
        == Some(1);
    if disabled {
        "还原点预检：系统策略已禁用系统保护，本次不会创建还原点（不影响安装）"
    } else {
        "还原点预检：提权前无法确认系统保护是否开启；安装时仍会尝试创建，失败不影响继续"
    }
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
    // 系统默认 24 小时内只允许创建一个还原点（RestorePointCreationFrequency），常见的限制提示单独说明
    if rp.contains("24 小时") || rp.contains("24小时") || rp.contains("频率限制") || rp.contains("还原频率") || low.contains("24 hour") || low.contains("frequency") || low.contains("already") {
        return "系统还原点未创建（24 小时内已创建过，系统频率限制，不影响继续）".to_string();
    }
    if rp == "未记录" || rp.is_empty() {
        return "系统还原点状态未记录（不影响继续）".to_string();
    }
    // 其他失败原因：只保留第一行并截断，避免界面被长报错淹没
    let brief: String = rp.lines().next().unwrap_or(rp).chars().take(40).collect();
    format!("系统还原点未创建（{}，不影响继续）", brief)
}

/// 检测 Windows Installer 是否正忙（全局 _MSIExecute 互斥量）
fn msi_installer_busy() -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::OpenMutexW;
    let name: Vec<u16> = "Global\\_MSIExecute\0".encode_utf16().collect();
    let handle = unsafe { OpenMutexW(0x0010_0000, 0, name.as_ptr()) };
    if handle.is_null() {
        false
    } else {
        unsafe {
            CloseHandle(handle);
        }
        true
    }
}

/// 安装前等待其他 Windows Installer 任务结束（最多等约 16 秒）
fn wait_msi_idle(root: &Path, progress: &dyn Fn(String)) -> Result<(), String> {
    for attempt in 0..8 {
        if !msi_installer_busy() {
            return Ok(());
        }
        if attempt == 0 {
            progress("检测到其他安装程序正在运行，等待其完成…".to_string());
            crate::log_line(root, "[install] 检测到 Global\\_MSIExecute 存在，等待其他安装程序结束");
        }
        if attempt == 7 {
            return Err("检测到其他安装程序正在运行，请稍后重试".to_string());
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    Ok(())
}

/// 结合组件给出更准确的失败说明：DirectX 安装器在部分环境会以 -9 退出，
/// 明确这是安装器返回值，避免用户误以为 RunReady 自身崩溃。
fn failure_reason_for(id: &str, code: i32) -> String {
    if id == "dx9" && code == -9 {
        return "DirectX 9 安装器返回退出码 -9，安装可能未完成。这是微软 DirectX 安装器返回的退出码，不是 RunReady 程序异常；可能由静默安装参数不兼容、系统策略或安全软件拦截、安装组件未落地导致。请先重新扫描确认状态；仍缺失时，可运行 Windows Update 后重试，或使用微软官方在线安装包手动安装 DirectX 最终用户运行时。".to_string();
    }
    failure_reason(code)
}

/// 常见安装器失败退出码的用户可读说明
fn failure_reason(code: i32) -> String {
    match code {
        112 | -2147024784 => "安装失败：系统盘（C 盘）可用空间不足，请先清理出足够空间后重试（退出码 112 / 0x80070070）".to_string(),
        5 | -2147024891 => "安装失败：权限不足或访问被拒绝（退出码 5）".to_string(),
        -2147024882 => "安装失败：系统内存或存储资源不足，请关闭占用较大的程序后重试（退出码 -2147024882）".to_string(),
        740 => "安装失败：需要管理员权限才能继续（退出码 740）".to_string(),
        1601 => "安装失败：无法访问 Windows Installer 服务（退出码 1601）".to_string(),
        1602 | -2147023294 => "安装已取消（退出码 1602）".to_string(),
        1603 => "安装失败：安装程序遇到致命错误（退出码 1603），可查看安装日志或暂时关闭安全软件后重试".to_string(),
        1618 => "安装失败：另一个安装程序正在运行，请稍后重试（退出码 1618）".to_string(),
        1619 => "安装失败：无法打开安装包，可能下载文件损坏或无访问权限（退出码 1619）".to_string(),
        1620 => "安装失败：安装包无效或已损坏（退出码 1620）".to_string(),
        1625 => "安装失败：系统策略禁止了本次安装（退出码 1625）".to_string(),
        1632 => "安装失败：系统临时目录已满或不可用（退出码 1632）".to_string(),
        1633 => "安装失败：当前系统平台不受该安装包支持（退出码 1633）".to_string(),
        _ => format!("安装程序退出码 {}（失败/被取消/需要手动处理）", code),
    }
}

pub fn run_install(
    root: &Path,
    rules: &Rules,
    id: &str,
    base_dir: &Path,
    proxy: Option<&str>,
    progress: &dyn Fn(String),
    restore: &mut RestoreState,
) -> Outcome {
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

        if need_dl && rule.size_mb > 0.0 {
            let need = needed_download_bytes(rule.size_mb);
            if let Some(free) = free_space_for_path(&dir) {
                if free < need {
                    crate::log_line(
                        root,
                        &format!(
                            "[install] 磁盘空间不足：{} 约需 {:.1} MB，当前可用 {:.1} MB",
                            dir.display(),
                            need as f64 / 1048576.0,
                            free as f64 / 1048576.0
                        ),
                    );
                    return Outcome::fail("下载缓存所在磁盘可用空间不足，请先清理空间或到设置修改下载目录后重试");
                }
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
                let _ = std::fs::remove_file(&file);
                crate::log_line(root, &format!("[install] 签名校验失败：{}", e));
                return Outcome::fail(e);
            }
        }
        file_str = file.to_string_lossy().to_string();
    }

    // 执行安装
    progress("正在执行安装（可能需要管理员授权）…".into());
    if let Err(e) = wait_msi_idle(root, progress) {
        return Outcome::fail(e);
    }
    let marker = root.join("data").join("last_restore.txt");
    let _ = std::fs::remove_file(&marker);
    let mut log_path = String::new();

    let exec_result: Result<(i32, String), String> = match kind {
        "exe" => {
            if rule.needs_admin {
                run_elevated(&file_str, &rule.silent_args, &marker, restore)
            } else {
                run_direct(&file_str, &rule.silent_args).map(|c| (c, "跳过（无需管理员）".to_string()))
            }
        }
        "msi" => {
            let log_file = root.join("logs").join(format!("msi-{}-{}.log", id, chrono::Local::now().format("%Y%m%d-%H%M%S")));
            log_path = log_file.to_string_lossy().to_string();
            let mut args = vec![
                "/i".to_string(),
                file_str.clone(),
                "/qn".to_string(),
                "/norestart".to_string(),
                "/l*v".to_string(),
                log_file.to_string_lossy().to_string(),
            ];
            args.extend(rule.silent_args.iter().cloned());
            if rule.needs_admin {
                run_elevated("msiexec.exe", &args, &marker, restore)
            } else {
                run_direct("msiexec.exe", &args).map(|c| (c, "跳过（无需管理员）".to_string()))
            }
        }
        "dism" => {
            let args = vec!["/Online".into(), "/Enable-Feature".into(), "/FeatureName:NetFx3".into(), "/All".into(), "/NoRestart".into()];
            run_elevated("dism.exe", &args, &marker, restore)
        }
        "winget" => {
            if !winget_available() {
                let msg = "未检测到 winget（Windows「应用安装程序」），无法通过 winget 自动安装；请先在 Microsoft Store 安装/修复「应用安装程序」后重试，或改用软件提供的官方入口手动下载。".to_string();
                crate::log_line(root, &format!("[install] {} 无法开始：{}", id, msg));
                return Outcome::fail(msg);
            }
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
            run_elevated_ps(&inner).map(|c| (c, "未创建（winget 不涉及系统还原点）".to_string()))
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
                format!("{}，{}", failure_reason_for(id, code), rp_note)
            };
            if ok && (rule.reboot || reboot) {
                msg.push_str(" 该组件通常需要重启后生效，本工具不会自动重启。");
            }
            crate::log_line(root, &format!("[install] {} 结束 code={} 结果={} 还原点={}", id, code, if ok { "成功" } else { "失败" }, rp_note));
            Outcome { ok, message: msg, exit_code: Some(code), source, sha256: sha_hex, file: file_str, reboot: rule.reboot || reboot, log_path }
        }
        Err(e) => {
            crate::log_line(root, &format!("[install] {} 异常：{}", id, e));
            Outcome::fail(e)
        }
    }
}

/// 预下载下一个队列项的安装包到缓存（不执行安装，不弹 UAC）：
/// 仅做网络下载 + SHA-256 / 签名校验，真正安装时会再次校验；失败不影响主流程。
pub fn prefetch(
    root: &Path,
    rules: &Rules,
    id: &str,
    base_dir: &Path,
    proxy: Option<&str>,
    cancel: Option<&AtomicBool>,
    queue_cancel: Option<&AtomicBool>,
) -> Result<(), String> {
    if cancelled_any(cancel, queue_cancel) {
        return Err(PREFETCH_CANCELLED.to_string());
    }
    let Some(rule) = rules.get(id) else {
        return Err(format!("未知组件 {}", id));
    };
    if !matches!(rule.kind.as_str(), "exe" | "msi") || !rules.can_auto_install(id) {
        return Ok(());
    }
    let host = rules.check_url(&rule.url)?;
    let dir = base_dir.join(id);
    let file = dir.join(url_file_name(&rule.url));
    if file.is_file() {
        let h = sha256_file(&file).unwrap_or_default();
        let cached_ok = if !rule.sha256.is_empty() {
            h.eq_ignore_ascii_case(&rule.sha256)
        } else {
            verify_signature(&file, &rule.publisher).is_ok()
        };
        if cached_ok {
            return Ok(());
        }
        let _ = std::fs::remove_file(&file);
    }
    if rule.size_mb > 0.0 {
        let need = needed_download_bytes(rule.size_mb);
        if let Some(free) = free_space_for_path(&dir) {
            if free < need {
                crate::log_line(
                    root,
                    &format!(
                        "[prefetch] 磁盘空间不足：{} 约需 {:.1} MB，当前可用 {:.1} MB",
                        dir.display(),
                        need as f64 / 1048576.0,
                        free as f64 / 1048576.0
                    ),
                );
                return Err("下载缓存所在磁盘可用空间不足，请先清理空间或到设置修改下载目录后重试".to_string());
            }
        }
    }
    crate::log_line(root, &format!("[prefetch] 开始预下载 {} → {}（{}）", id, file.display(), host));
    download_cancellable(&rule.url, &file, proxy, &|_| {}, cancel, queue_cancel)?;
    if cancelled_any(cancel, queue_cancel) {
        return Err(PREFETCH_CANCELLED.to_string());
    }
    let sha = sha256_file(&file).unwrap_or_default();
    if !rule.sha256.is_empty() && !sha.eq_ignore_ascii_case(&rule.sha256) {
        let _ = std::fs::remove_file(&file);
        return Err("预下载校验失败：SHA-256 与规则库不一致".to_string());
    }
    if let Err(e) = verify_signature(&file, &rule.publisher) {
        let _ = std::fs::remove_file(&file);
        return Err(format!("预下载签名校验失败：{}", e));
    }
    crate::log_line(root, &format!("[prefetch] {} 预下载完成", id));
    Ok(())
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
        assert!(failure_reason(1603).contains("1603"));
        assert!(failure_reason(1618).contains("另一个安装程序"));
        assert!(failure_reason(1619).contains("无法打开安装包"));
        assert!(failure_reason(-2147023294).contains("取消"));
        assert!(failure_reason(-2147024882).contains("资源不足"));
        assert!(failure_reason(42).contains("42"));
    }

    #[test]
    fn dx9_minus_nine_explains_installer_not_app_crash() {
        let s = failure_reason_for("dx9", -9);
        assert!(s.contains("DirectX 9"), "got: {}", s);
        assert!(s.contains("-9"), "got: {}", s);
        assert!(s.contains("不是 RunReady 程序异常"), "got: {}", s);
        assert!(s.contains("重新扫描") && s.contains("Windows Update"), "got: {}", s);
        assert_eq!(failure_reason_for("git", -9), failure_reason(-9));
    }

    #[test]
    fn resume_plan_handles_206_and_fallback_200() {
        assert_eq!(resume_plan(100, 206, Some(900)), (true, 100, 1000));
        assert_eq!(resume_plan(100, 200, Some(1000)), (false, 0, 1000));
        assert_eq!(resume_plan(0, 206, Some(1000)), (false, 0, 1000));
        assert_eq!(resume_plan(100, 206, None), (true, 100, 0));
    }

    #[test]
    fn needed_download_bytes_adds_margin() {
        assert_eq!(needed_download_bytes(0.0), 0);
        assert_eq!(needed_download_bytes(-1.0), 0);
        let n = needed_download_bytes(100.0);
        assert!(n > 100 * 1048576);
        assert!(n < 200 * 1048576);
        assert!(free_space_for_path(&std::env::temp_dir()).map(|v| v > 0).unwrap_or(true));
    }

    #[test]
    fn download_error_classification() {
        assert!(is_permanent_download_error("HTTP status 403"));
        assert!(is_permanent_download_error("HTTP status 404"));
        assert!(is_permanent_download_error("写入下载文件失败：磁盘空间不足"));
        assert!(is_permanent_download_error("代理地址无效（x）：bad"));
        assert!(is_permanent_download_error("已取消预下载"));
        assert!(!is_permanent_download_error("下载中断：connection reset"));
        assert!(!is_permanent_download_error("下载不完整（1/2 字节）"));
    }

    #[test]
    fn restore_note_short_and_friendly() {
        assert_eq!(restore_note("已创建"), "已创建系统还原点");
        let s = restore_note("未创建：由于以下错误，无法运行此命令: 由于禁用了该服务或没有启用与该服务关联的设备，无法启动该服务。");
        assert_eq!(s, "系统还原点未创建（系统保护未开启，不影响继续）");
        assert!(restore_note("未创建：Some very long error\nsecond line").contains("不影响继续"));
        assert!(!restore_note("未创建：Some very long error\nsecond line").contains('\n'));
    }

    #[test]
    fn publisher_matching_requires_exact_cn_or_o() {        // 微软普通证书：CN 精确匹配
        let xna = "CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US";
        assert!(publisher_matches_subject(xna, "Microsoft Corporation"));
        // .NET 证书：CN=.NET，O=Microsoft Corporation，仍然应通过
        let dotnet = "CN=.NET, O=Microsoft Corporation, L=Redmond, S=Washington, C=US";
        assert!(publisher_matches_subject(dotnet, "Microsoft Corporation"));
        // 大小写与多余空白不敏感
        assert!(publisher_matches_subject(xna, "  microsoft   corporation "));
        // 引号与转义逗号
        assert!(publisher_matches_subject("CN=\"Python Software Foundation\", O=Python Software Foundation", "Python Software Foundation"));
        // 旧版“任意字段包含”会放过的伪造/边缘情况，现在必须拒绝
        assert!(!publisher_matches_subject("CN=Evil Corp, O=Evil Corp, OU=Microsoft Corporation", "Microsoft Corporation"));
        assert!(!publisher_matches_subject("CN=Microsoft Corporation Fake, O=Other", "Microsoft Corporation"));
        assert!(!publisher_matches_subject("CN=Not Microsoft Corporation Ltd, O=Other", "Microsoft Corporation"));
        assert!(!publisher_matches_subject("CN=Microsoft Corporation", "Microsoft"));
        assert!(!publisher_matches_subject("", "Microsoft Corporation"));
        // 未配置 publisher 时保持原行为（不额外限制）
        assert!(publisher_matches_subject(xna, ""));
    }

    #[test]
    fn restore_preflight_note_is_honest() {
        let s = restore_preflight_note();
        assert!(s.starts_with("还原点预检："));
        assert!(s.contains("不影响安装") || s.contains("失败不影响继续"));
    }

    #[test]
    fn parse_signature_output_rejects_bad_states_and_wrong_publishers() {
        let good = "VALID|CN=.NET, O=Microsoft Corporation, L=Redmond|BB793DB742624269BB5F4515BBE9A3DF418F588D";
        let ok = parse_signature_output(good, "Microsoft Corporation").expect("合法微软签名应通过");
        assert!(ok.contains("证书指纹 BB793DB742624269BB5F4515BBE9A3DF418F588D"));
        // 没有指纹时仍通过但不伪造
        let ok2 = parse_signature_output("VALID|CN=7-Zip, O=Igor Pavlov|", "Igor Pavlov").unwrap();
        assert_eq!(ok2, "CN=7-Zip, O=Igor Pavlov");
        // 发布者不匹配（仅 OU 包含关键字）必须拒绝
        let bad_pub = "VALID|CN=Evil, O=Evil Corp, OU=Microsoft Corporation|ABCDEF";
        let err = parse_signature_output(bad_pub, "Microsoft Corporation").unwrap_err();
        assert!(err.contains("签名主体不匹配") && err.contains("已拒绝执行"));
        // 篡改 / 未签名 / 无签名证书
        for st in ["INVALID|HashMismatch", "INVALID|NotSigned", "INVALID|UnknownError"] {
            let err = parse_signature_output(st, "Microsoft Corporation").unwrap_err();
            assert!(err.contains("未通过数字签名校验"), "got: {}", err);
        }
        // 探测失败与异常输出
        assert!(parse_signature_output("ERROR|拒绝访问", "Microsoft Corporation").unwrap_err().contains("签名校验出错"));
        assert!(parse_signature_output("", "Microsoft Corporation").unwrap_err().contains("异常结果"));
        assert!(parse_signature_output("garbage", "Microsoft Corporation").unwrap_err().contains("异常结果"));
        assert!(parse_signature_output("VALID|CN=Microsoft Corporation|", "Microsoft").unwrap_err().contains("签名主体不匹配"));
    }

    #[test]
    fn cancel_any_flag_stops_prefetch_for_both_signals() {
        let none: Option<&AtomicBool> = None;
        let item = AtomicBool::new(false);
        let queue = AtomicBool::new(false);
        assert!(!cancelled_any(None, None));
        assert!(!cancelled_any(Some(&item), Some(&queue)));
        queue.store(true, Ordering::SeqCst);
        assert!(cancelled_any(Some(&item), Some(&queue)), "整批取消应立即停止后台预下载");
        queue.store(false, Ordering::SeqCst);
        item.store(true, Ordering::SeqCst);
        assert!(cancelled_any(Some(&item), Some(&queue)), "单项跳过应停止该预下载线程");
        assert!(!cancelled_any(none, None));
    }

    #[test]
    fn restore_note_explains_24h_frequency_limit() {
        let s = restore_note("未创建：A new system restore point cannot be created because one has already been created within the past 24 hours.");
        assert_eq!(s, "系统还原点未创建（24 小时内已创建过，系统频率限制，不影响继续）");
        let s2 = restore_note("未创建：由于以下错误，无法运行此命令: 系统还原频率限制。");
        assert!(s2.contains("24 小时内已创建过"));
    }
}