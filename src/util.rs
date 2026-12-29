use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use winreg::enums::*;
use winreg::RegKey;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn hklm() -> RegKey {
    RegKey::predef(HKEY_LOCAL_MACHINE)
}
pub fn hkcu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}

pub fn get_str(root: &RegKey, path: &str, name: &str) -> Option<String> {
    let k = root.open_subkey(path).ok()?;
    k.get_value::<String, _>(name).ok()
}

pub fn get_u32(root: &RegKey, path: &str, name: &str) -> Option<u32> {
    let k = root.open_subkey(path).ok()?;
    k.get_value::<u32, _>(name).ok()
}

pub fn get_default(root: &RegKey, path: &str) -> Option<String> {
    let k = root.open_subkey(path).ok()?;
    k.get_value::<String, _>("").ok()
}

pub fn subkeys(root: &RegKey, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(k) = root.open_subkey(path) {
        for name in k.enum_keys().flatten() {
            out.push(name);
        }
    }
    out
}

pub fn value_names(root: &RegKey, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(k) = root.open_subkey(path) {
        for (name, _) in k.enum_values().flatten() {
            if !name.is_empty() {
                out.push(name);
            }
        }
    }
    out
}

pub fn key_exists(root: &RegKey, path: &str) -> bool {
    root.open_subkey(path).is_ok()
}

/// 在 PATH 环境变量中查找可执行文件
pub fn find_in_path(exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let p = dir.join(exe);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// 读 App Paths 注册表项（HKLM 64、HKLM 32、HKCU）
pub fn app_path(exe: &str) -> Option<PathBuf> {
    let bases = [
        (hklm(), "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths"),
        (hklm(), "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\App Paths"),
        (hkcu(), "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths"),
    ];
    for (root, base) in bases {
        let p = format!("{}\\{}", base, exe);
        if let Some(v) = get_default(&root, &p) {
            let v = v.trim().trim_matches('"').to_string();
            let path = PathBuf::from(&v);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

pub fn system_root() -> PathBuf {
    PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string()))
}

pub fn system32() -> PathBuf {
    system_root().join("System32")
}

pub fn syswow64() -> PathBuf {
    system_root().join("SysWOW64")
}

pub fn program_files() -> PathBuf {
    PathBuf::from(std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string()))
}

pub fn program_files_x86() -> PathBuf {
    PathBuf::from(std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".to_string()))
}

pub fn local_app_data() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| "C:\\Users\\Public".to_string()))
}

/// 读取 exe/dll 的文件版本（VS_FIXEDFILEINFO）
pub fn file_version(path: &Path) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    if !path.is_file() {
        return None;
    }
    let wide: Vec<u16> = OsStr::new(path).encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let mut handle: u32 = 0;
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), &mut handle);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, buf.as_mut_ptr() as *mut _) == 0 {
            return None;
        }
        let sub: Vec<u16> = "\\".encode_utf16().chain(std::iter::once(0)).collect();
        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len: u32 = 0;
        if VerQueryValueW(buf.as_ptr() as *const _, sub.as_ptr(), &mut ptr, &mut len) == 0 {
            return None;
        }
        if ptr.is_null() || len < 16 {
            return None;
        }
        let ffi = ptr as *const u32;
        let ms = *ffi.add(2);
        let ls = *ffi.add(3);
        Some(format!("{}.{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16, ls & 0xffff))
    }
}

/// 解码 PowerShell 输出：优先 UTF-8，其次按系统 ANSI(GBK) 兜底
pub fn decode_console(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let lossy = String::from_utf8_lossy(bytes).to_string();
            lossy
        }
    }
}

/// 运行一段 PowerShell（只读查询/校验用），返回 stdout（失败时带 stderr）
pub fn run_ps(script: &str) -> Result<String, String> {
    let wrapped = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $OutputEncoding = [System.Text.Encoding]::UTF8; {}",
        script
    );
    // 从其他 PowerShell（如 pwsh 7）或受限环境启动时，继承来的 PSModulePath 会让 Windows PowerShell 5.1
    // 无法自动加载自带模块（Get-AuthenticodeSignature / Get-PnpDevice 等）。这里显式指定 5.1 的模块路径。
    let sysroot = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
    let module_path = format!(
        r"{}\WindowsPowerShell\Modules;{}\System32\WindowsPowerShell\v1.0\Modules",
        pf, sysroot
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &wrapped])
        .env("PSModulePath", module_path)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法启动 PowerShell：{}", e))?;
    let stdout = decode_console(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(stdout)
    } else {
        let stderr = decode_console(&out.stderr).trim().to_string();
        Err(if stderr.is_empty() { format!("PowerShell 退出码 {:?}", out.status.code()) } else { stderr })
    }
}

/// 用系统默认程序打开 URL 或文件夹
pub fn open_path(target: &str) {
    let _ = Command::new("cmd")
        .args(["/C", "start", "", target])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// 打开资源管理器并定位到目录
pub fn open_dir(dir: &Path) {
    let _ = Command::new("explorer.exe").arg(dir).spawn();
}

/// 弹出系统「选择文件夹」对话框，返回用户选中的路径；取消返回 None
pub fn pick_folder(title: &str) -> Option<String> {
    let t = title.replace('\'', "''");
    let script = format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; $o = New-Object System.Windows.Forms.Form; $o.TopMost = $true; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = '{}'; $d.ShowNewFolderButton = $true; if ($d.ShowDialog($o) -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output ('PICKED|' + $d.SelectedPath) }}",
        t
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let s = decode_console(&out.stdout);
    s.lines().find_map(|l| l.trim().strip_prefix("PICKED|").map(|x| x.trim().to_string())).filter(|x| !x.is_empty())
}

/// 弹出系统「选择文件」对话框（用于软件级诊断选择 exe/dll）；取消返回 None
pub fn pick_exe_file(title: &str) -> Option<String> {
    let t = title.replace('\'', "''");
    let script = format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; $o = New-Object System.Windows.Forms.Form; $o.TopMost = $true; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Title = '{}'; $d.Filter = '可执行文件 (*.exe;*.dll)|*.exe;*.dll|所有文件 (*.*)|*.*'; $d.Multiselect = $false; $d.CheckFileExists = $true; if ($d.ShowDialog($o) -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output ('PICKED|' + $d.FileName) }}",
        t
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let s = decode_console(&out.stdout);
    s.lines().find_map(|l| l.trim().strip_prefix("PICKED|").map(|x| x.trim().to_string())).filter(|x| !x.is_empty())
}

/// 弹出系统「选择文件」对话框选择规则库更新包（*.json / *.pkg / *.rea-rules）；取消返回 None
pub fn pick_rule_package(title: &str) -> Option<String> {
    let t = title.replace('\'', "''");
    let script = format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; $o = New-Object System.Windows.Forms.Form; $o.TopMost = $true; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Title = '{}'; $d.Filter = '规则库更新包 (*.json;*.pkg;*.rea-rules)|*.json;*.pkg;*.rea-rules|所有文件 (*.*)|*.*'; $d.Multiselect = $false; $d.CheckFileExists = $true; if ($d.ShowDialog($o) -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output ('PICKED|' + $d.FileName) }}",
        t
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let s = decode_console(&out.stdout);
    s.lines().find_map(|l| l.trim().strip_prefix("PICKED|").map(|x| x.trim().to_string())).filter(|x| !x.is_empty())
}

/// 复制文本到剪贴板（通过 clip 命令的标准输入）
pub fn copy_to_clipboard(text: &str) -> bool {
    use std::io::Write;
    use std::process::Stdio;
    let child = Command::new("cmd")
        .args(["/C", "clip"])
        .stdin(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    match child {
        Ok(mut c) => {
            if let Some(mut stdin) = c.stdin.take() {
                // clip 按系统 ANSI 代码页接收，转成 UTF-16LE 用 PowerShell Set-Clipboard 更稳
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = c.wait();
            // 用 PowerShell 再写一遍，保证中文不乱码
            let escaped = text.replace('\'', "''");
            run_ps(&format!("Set-Clipboard -Value '{}'", escaped)).is_ok()
        }
        Err(_) => false,
    }
}

/// 系统版本信息
pub fn os_info() -> String {
    let name = get_str(&hklm(), "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "ProductName")
        .unwrap_or_else(|| "Windows".to_string());
    let build = get_str(&hklm(), "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "CurrentBuild")
        .unwrap_or_default();
    let disp = get_str(&hklm(), "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "DisplayVersion")
        .unwrap_or_default();
    let mut s = name;
    if build.parse::<u32>().map(|b| b >= 22000).unwrap_or(false) {
        s = s.replace("Windows 10", "Windows 11");
    }
    if !disp.is_empty() {
        s.push_str(&format!(" {}", disp));
    }
    if !build.is_empty() {
        s.push_str(&format!("（Build {}）", build));
    }
    s
}

/// 卸载项索引
#[derive(Clone, Debug, Default)]
pub struct UninstallEntry {
    pub name: String,
    pub version: String,
    #[allow(dead_code)]
    pub publisher: String,
    #[allow(dead_code)]
    pub location: String,
}

pub struct UninstallIndex {
    pub entries: Vec<UninstallEntry>,
}

impl UninstallIndex {
    pub fn load() -> Self {
        let mut entries = Vec::new();
        let sources = [
            (hklm(), "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
            (hklm(), "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
            (hkcu(), "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        ];
        for (root, base) in sources {
            let names = subkeys(&root, base);
            for n in names {
                let p = format!("{}\\{}", base, n);
                let name = get_str(&root, &p, "DisplayName").unwrap_or_default();
                if name.is_empty() {
                    continue;
                }
                let version = get_str(&root, &p, "DisplayVersion").unwrap_or_default();
                let publisher = get_str(&root, &p, "Publisher").unwrap_or_default();
                let location = get_str(&root, &p, "InstallLocation").unwrap_or_default();
                entries.push(UninstallEntry { name, version, publisher, location });
            }
        }
        UninstallIndex { entries }
    }

    pub fn find(&self, needle: &str) -> Option<&UninstallEntry> {
        let n = needle.to_lowercase();
        self.entries.iter().find(|e| e.name.to_lowercase().contains(&n))
    }

    pub fn find_all(&self, needle: &str) -> Vec<&UninstallEntry> {
        let n = needle.to_lowercase();
        self.entries.iter().filter(|e| e.name.to_lowercase().contains(&n)).collect()
    }
}

/// 列出目录中用版本号命名的子目录（如 8.0.1、v12.4），按版本排序取最大
pub fn version_dirs(dir: &Path, prefix: &str) -> Option<String> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut vers: Vec<String> = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false)
            && name.starts_with(prefix)
            && name.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
        {
            vers.push(name);
        }
    }
    vers.sort_by_key(|v| ver_key(v));
    vers.pop()
}

pub fn ver_key(v: &str) -> Vec<u32> {
    v.trim_start_matches('v')
        .split('.')
        .filter_map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>().ok())
        .collect()
}

/// 解析 "14.42.34438" → (14, 42)
pub fn major_minor(v: &str) -> (u32, u32) {
    let mut it = v.split('.');
    let a = it.next().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0);
    let b = it.next().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0);
    (a, b)
}

/// 目录大小（MB）
pub fn dir_size_mb(dir: &Path) -> f64 {
    let mut total = 0u64;
    for e in walkdir::WalkDir::new(dir).into_iter().flatten() {
        if e.file_type().is_file() {
            if let Ok(m) = e.metadata() {
                total += m.len();
            }
        }
    }
    total as f64 / 1024.0 / 1024.0
}

/// 把文件名从 URL 路径里取出来
pub fn url_file_name(url: &str) -> String {
    let no_q = url.split('?').next().unwrap_or(url);
    let name = no_q.rsplit('/').next().unwrap_or(no_q);
    if name.is_empty() { "download.bin".to_string() } else { name.to_string() }
}

pub fn url_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split('/').next()?;
    Some(host.split('@').next().unwrap_or(host).split(':').next().unwrap_or(host).to_lowercase())
}

/// 已安装软件（软件诊断用：从本机注册表读取，只读）
#[derive(Clone, Debug)]
pub struct InstalledApp {
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub path: String,
}

fn expand_env_simple(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        out.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        if let Some(b) = after.find('%') {
            let var = &after[..b];
            if let Ok(v) = std::env::var(var) {
                out.push_str(&v);
            } else {
                out.push('%');
                out.push_str(var);
                out.push('%');
            }
            rest = &after[b + 1..];
        } else {
            out.push_str(&rest[a..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn exe_name_ok(stem_lower: &str) -> bool {
    const BAD: [&str; 18] = [
        "unins", "uninstall", "setup", "update", "updater", "upgrade", "crash", "helper", "report", "repair", "install",
        "installer", "elevate", "cleanup", "telemetry", "benchmark", "vc_redist", "vcredist",
    ];
    !BAD.iter().any(|b| stem_lower.contains(b))
}

fn norm_name(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

fn find_exe_in_location(loc: &str, app_name: &str) -> Option<PathBuf> {
    let dir = Path::new(loc);
    if !dir.is_dir() {
        return None;
    }
    let target = norm_name(app_name);
    let mut best: Option<(i64, PathBuf)> = None;
    for e in walkdir::WalkDir::new(dir).max_depth(3).into_iter().flatten() {
        if !e.file_type().is_file() {
            continue;
        }
        let p = e.path();
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
        if ext != "exe" {
            continue;
        }
        let stem = p.file_stem().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
        if stem.is_empty() || !exe_name_ok(&stem) {
            continue;
        }
        let nstem = norm_name(&stem);
        let mut score = 0i64;
        if !target.is_empty() {
            if nstem == target {
                score += 200_000;
            } else if nstem.len() >= 3 && (target.contains(&nstem) || nstem.contains(&target)) {
                score += 80_000;
            }
        }
        let depth = e.depth() as i64;
        score -= depth * 3000;
        // 主程序通常体积较大
        let size = e.metadata().map(|m| m.len()).unwrap_or(0) as i64;
        score += (size / 4096).min(20_000);
        if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best = Some((score, p.to_path_buf()));
        }
    }
    best.map(|(_, p)| p)
}

fn lnk_skip_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    const BAD: [&str; 12] = [
        "uninstall", "卸载", "help", "帮助", "readme", "说明", "license", "许可", "website", "官网", "主页", "文档",
    ];
    BAD.iter().any(|b| lower.contains(b))
}

fn parse_lnk_line(line: &str) -> Option<(String, String)> {
    let mut parts = line.trim().splitn(3, '|');
    if parts.next()? != "LNK" {
        return None;
    }
    let name = parts.next()?.trim().to_string();
    let target = parts.next()?.trim().to_string();
    if name.is_empty() || target.is_empty() || lnk_skip_name(&name) {
        return None;
    }
    let p = PathBuf::from(&target);
    if !p.is_file() {
        return None;
    }
    if p.extension().map(|e| e.to_string_lossy().eq_ignore_ascii_case("exe")) != Some(true) {
        return None;
    }
    let stem = p.file_stem().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
    if stem.is_empty() || !exe_name_ok(&stem) {
        return None;
    }
    Some((name, target))
}

/// 读取当前用户与所有用户的开始菜单快捷方式（.lnk），作为注册表扫描的兜底来源。
/// 主要补齐只有 MSI 卸载项、没有 DisplayIcon/InstallLocation/可定位卸载程序的软件。
fn list_start_menu_shortcuts() -> Vec<(String, String)> {
    let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
try {
  $ws = New-Object -ComObject WScript.Shell
  $dirs = @([Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('CommonPrograms')) | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -Unique
  foreach ($d in $dirs) {
    Get-ChildItem -LiteralPath $d -Recurse -Filter *.lnk -File -ErrorAction SilentlyContinue | ForEach-Object {
      try {
        $s = $ws.CreateShortcut($_.FullName)
        $t = $s.TargetPath
        if ($t -and $t.ToLower().EndsWith('.exe') -and (Test-Path -LiteralPath $t)) {
          Write-Output ('LNK|' + $_.BaseName + '|' + $t)
        }
      } catch {}
    }
  }
} catch {}
"#;
    match run_ps(script) {
        Ok(out) => out.lines().filter_map(parse_lnk_line).collect(),
        Err(_) => Vec::new(),
    }
}

/// 列出本机已安装软件（从卸载注册表读取），尽量定位到可分析的主程序 exe
pub fn list_installed_apps() -> Vec<InstalledApp> {
    let sources = [
        (hklm(), "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        (hklm(), "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
        (hkcu(), "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"),
    ];
    let mut out: Vec<InstalledApp> = Vec::new();
    let mut seen_paths: Vec<String> = Vec::new();
    let mut seen_names: Vec<String> = Vec::new();
    for (root, base) in sources {
        for n in subkeys(&root, base) {
            let p = format!("{}\\{}", base, n);
            let name = get_str(&root, &p, "DisplayName").unwrap_or_default().trim().to_string();
            if name.is_empty() {
                continue;
            }
            if get_u32(&root, &p, "SystemComponent").unwrap_or(0) == 1 {
                continue;
            }
            if !get_str(&root, &p, "ParentKeyName").unwrap_or_default().is_empty() {
                continue;
            }
            let lower_name = name.to_lowercase();
            if lower_name.starts_with("update for") || lower_name.starts_with("security update") || lower_name.contains("hotfix") {
                continue;
            }
            let version = get_str(&root, &p, "DisplayVersion").unwrap_or_default().trim().to_string();
            let publisher = get_str(&root, &p, "Publisher").unwrap_or_default().trim().to_string();
            // 1) 优先用 DisplayIcon 指向的 exe
            let mut exe: Option<PathBuf> = None;
            let mut icon_note = String::new();
            if let Some(di) = get_str(&root, &p, "DisplayIcon") {
                let raw = expand_env_simple(di.trim().trim_matches('"'));
                let part = raw.split(',').next().unwrap_or("").trim().trim_matches('"').to_string();
                icon_note = part.clone();
                let pp = PathBuf::from(&part);
                if part.to_lowercase().ends_with(".exe") && pp.is_file() {
                    let stem = pp.file_stem().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
                    if !stem.is_empty() && exe_name_ok(&stem) {
                        exe = Some(pp);
                    }
                }
            }
            // 2) 否则从 InstallLocation 里找主程序 exe
            if exe.is_none() {
                if let Some(loc) = get_str(&root, &p, "InstallLocation") {
                    let loc = expand_env_simple(loc.trim().trim_matches('"'));
                    if !loc.is_empty() {
                        exe = find_exe_in_location(&loc, &name);
                    }
                }
            }
            // 3) 再退一步：DisplayIcon 指向的是目录时，在目录里找
            if exe.is_none() && !icon_note.is_empty() {
                let ip = PathBuf::from(&icon_note);
                if let Some(dir) = ip.parent() {
                    if dir.is_dir() {
                        exe = find_exe_in_location(&dir.to_string_lossy(), &name);
                    }
                }
            }
            // 4) 再看卸载程序所在目录（例如 7-Zip 这类没有 DisplayIcon/InstallLocation 的条目）
            if exe.is_none() {
                let un = get_str(&root, &p, "UninstallString").unwrap_or_default();
                let un = expand_env_simple(un.trim().trim_matches('"'));
                let first = if un.starts_with('"') {
                    un.trim_start_matches('"').split('"').next().unwrap_or("").to_string()
                } else {
                    un.split_whitespace().next().unwrap_or("").to_string()
                };
                let pp = PathBuf::from(&first);
                if pp.is_file() {
                    if let Some(dir) = pp.parent() {
                        exe = find_exe_in_location(&dir.to_string_lossy(), &name);
                    }
                }
            }
            // 5) 最后按软件名首个词在 Program Files / Program Files (x86) 里找同名目录
            if exe.is_none() {
                let token = name.split_whitespace().next().unwrap_or("");
                let ntok = norm_name(token);
                if ntok.len() >= 2 {
                    let bases = [program_files(), program_files_x86()];
                    'outer: for base in bases {
                        if let Ok(rd) = std::fs::read_dir(&base) {
                            for e in rd.flatten() {
                                if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                                    continue;
                                }
                                let dname = e.file_name().to_string_lossy().to_string();
                                let nd = norm_name(&dname);
                                if nd == ntok || (ntok.len() >= 4 && (nd.contains(&ntok) || ntok.contains(&nd))) {
                                    if let Some(x) = find_exe_in_location(&e.path().to_string_lossy(), &name) {
                                        exe = Some(x);
                                        break 'outer;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let Some(exe) = exe else { continue };
            let path = exe.to_string_lossy().to_string();
            let path_key = path.to_lowercase();
            if seen_paths.contains(&path_key) {
                continue;
            }
            let name_key = norm_name(&name);
            if !name_key.is_empty() && seen_names.contains(&name_key) {
                continue;
            }
            seen_paths.push(path_key);
            if !name_key.is_empty() {
                seen_names.push(name_key);
            }
            out.push(InstalledApp { name, version, publisher, path });
        }
    }
    // 6) 兜底：开始菜单 .lnk 快捷方式（补齐注册表条目缺少可定位主程序的 MSI/绿色软件）
    // 跳过指向 Windows 系统目录的内置工具快捷方式，避免命令提示符/字符映射表等淹没已装软件列表
    let win_dir = format!("{}\\", std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string()).to_lowercase());
    for (name, path) in list_start_menu_shortcuts() {
        if path.to_lowercase().starts_with(&win_dir) {
            continue;
        }
        let path_key = path.to_lowercase();
        if seen_paths.contains(&path_key) {
            continue;
        }
        let name_key = norm_name(&name);
        if !name_key.is_empty() && seen_names.contains(&name_key) {
            continue;
        }
        seen_paths.push(path_key);
        if !name_key.is_empty() {
            seen_names.push(name_key);
        }
        out.push(InstalledApp { name, version: String::new(), publisher: String::new(), path });
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out.truncate(160);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lnk_lines_filter_skip_names_and_bad_format() {
        assert!(lnk_skip_name("Uninstall Foo"));
        assert!(lnk_skip_name("卸载 Foo"));
        assert!(lnk_skip_name("Foo 帮助"));
        assert!(lnk_skip_name("Foo Website"));
        assert!(!lnk_skip_name("7-Zip File Manager"));
        assert!(!lnk_skip_name("Visual Studio Code"));
        assert!(parse_lnk_line("not-a-lnk|name|C:\\x.exe").is_none());
        assert!(parse_lnk_line("LNK|Uninstall Foo|C:\\Windows\\notepad.exe").is_none());
        assert!(parse_lnk_line("LNK|Missing Target|C:\\definitely\\not\\here\\x.exe").is_none());
    }
}