use crate::live_check::LiveResult;
use crate::model::{Item, Level, Status};
use crate::rules::Rules;
use crate::util::*;
use std::collections::HashMap;
use std::path::PathBuf;

pub fn scan_all(rules: &Rules, live: &HashMap<String, LiveResult>) -> Vec<Item> {
    let u = UninstallIndex::load();
    let mut out = Vec::new();
    out.extend(cat1(&u));
    out.extend(cat2(&u, rules));
    out.extend(cat3(&u));
    out.extend(cat4(&u));
    out.extend(cat5(&u));
    out.extend(cat6());
    out.extend(cat7(rules));
    apply_live(&mut out, live);
    out
}

/// 提取字符串中的第一段数字版本号（如 jdk-25.0.5.1 → 25.0.5.1）
fn first_version_in(s: &str) -> String {
    let mut out = String::new();
    let mut started = false;
    for c in s.chars() {
        if c.is_ascii_digit() {
            started = true;
            out.push(c);
        } else if started && c == '.' {
            out.push(c);
        } else if started {
            break;
        }
    }
    out.trim_end_matches('.').to_string()
}

/// 针对不同组件安装版本格式做归一化后比较是否低于最新版
fn live_version_older(id: &str, installed: &str, latest: &str) -> bool {
    match id {
        // DirectX 9 已停止更新，且 DLL 文件版本（5.3.x）与安装包版本（9.29.x）不是同一套编号，不做比较
        "dx9" => false,
        "java_jre" => {
            let a = first_version_in(installed);
            let b = first_version_in(latest);
            if a.is_empty() || b.is_empty() {
                false
            } else {
                version_older(&a, &b, false)
            }
        }
        "git" => {
            let a = installed.replace(".windows.", ".");
            let b = latest.replace(".windows.", ".");
            version_older(&a, &b, false)
        }
        "python3" => version_older(installed, latest, true),
        _ => version_older(installed, latest, false),
    }
}

/// 把官方实时探测结果覆盖到检测条目：标记最新版与来源，并据此修正“可更新”状态
fn apply_live(items: &mut [Item], live: &HashMap<String, LiveResult>) {
    for item in items.iter_mut() {
        let Some(lr) = live.get(&item.id) else { continue };
        item.latest = lr.latest.clone();
        item.latest_source = lr.source.clone();
        if item.status == Status::Missing || item.version.trim().is_empty() || lr.latest.trim().is_empty() {
            continue;
        }
        if live_version_older(&item.id, &item.version, &lr.latest) {
            item.status = Status::Outdated;
            item.action = if item.level == Level::A {
                "版本较旧，可安装最新版覆盖升级".to_string()
            } else {
                "版本较旧，可到官方页面下载最新版".to_string()
            };
        } else if item.status == Status::Outdated {
            item.status = Status::Installed;
            item.action = "已安装，无需操作".to_string();
        }
    }
}

/// 比较版本号是否低于官方最新版本基准
fn version_older(installed: &str, latest: &str, python: bool) -> bool {
    let normalize = |v: &str| -> Vec<u32> {
        let mut k = ver_key(v);
        if python {
            if k.len() >= 3 && k[2] >= 1000 {
                k[2] /= 1000; // Python 文件版本形如 3.13.16150.1013，第三段高位才是补丁号
            }
            if k.len() < 3 {
                return Vec::new(); // 仅知主/次版本时不比较，避免误报
            }
            k.truncate(3);
        }
        k
    };
    let a = normalize(installed);
    let b = normalize(latest);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x < y;
        }
    }
    false
}

/// 根据规则库的官方最新版本基准给出“已安装 / 可更新”状态与建议操作
fn latest_status(rules: &Rules, id: &str, ver: &str, python: bool) -> (Status, &'static str) {
    let latest = rules.get(id).map(|r| r.latest.trim()).unwrap_or("");
    if latest.is_empty() || ver.is_empty() {
        return (Status::Installed, "已安装，无需操作");
    }
    if version_older(ver, latest, python) {
        (Status::Outdated, "版本较旧，可安装最新版覆盖升级")
    } else {
        (Status::Installed, "已安装，无需操作")
    }
}

fn python_display(ver: &str) -> String {
    let k = ver_key(ver);
    if k.len() >= 3 && k[2] >= 1000 {
        format!("{}.{}.{}", k[0], k[1], k[2] / 1000)
    } else {
        ver.to_string()
    }
}

fn mk(
    id: &str,
    cat: i32,
    name: &str,
    arch: &str,
    level: Level,
    status: Status,
    version: &str,
    basis: &str,
    path: &str,
    action: &str,
) -> Item {
    Item {
        id: id.to_string(),
        category: cat,
        name: name.to_string(),
        arch: arch.to_string(),
        version: version.to_string(),
        status,
        basis: basis.to_string(),
        path: path.to_string(),
        level,
        action: action.to_string(),
        latest: String::new(),
        latest_source: String::new(),
        pinned: false,
    }
}

// ───────────────────────── 1. C/C++ 运行库 ─────────────────────────

fn vc_gens(id: &str) -> &'static [&'static str] {
    if id.starts_with("vc2015") {
        // 2015–2022 新安装器显示名为 “Microsoft Visual C++ v14 Redistributable (x64) - 14.xx”
        &["2015", "2017", "2019", "2022", "v14 "]
    } else if id.starts_with("vc2013") {
        &["2013"]
    } else if id.starts_with("vc2012") {
        &["2012"]
    } else if id.starts_with("vc2010") {
        &["2010"]
    } else if id.starts_with("vc2008") {
        &["2008"]
    } else {
        &["2005"]
    }
}

fn cat1(u: &UninstallIndex) -> Vec<Item> {
    let mut out = Vec::new();
    let vcs: Vec<&UninstallEntry> = u
        .entries
        .iter()
        .filter(|e| e.name.to_lowercase().contains("visual c++") && e.name.to_lowercase().contains("redistributable"))
        .collect();

    let find_vc = |is_x64: bool, gens: &[&str]| -> Option<(String, String)> {
        let mut best: Option<(String, String)> = None;
        for e in &vcs {
            let n = &e.name;
            let has64 = n.contains("(x64)") || n.contains("x64");
            let has32 = n.contains("(x86)") || n.contains("x86");
            let is_64_item = has64 && !has32;
            let is_32_item = has32 && !has64;
            if is_x64 && !is_64_item {
                continue;
            }
            if !is_x64 && !is_32_item {
                continue;
            }
            if gens.iter().any(|g| n.contains(g)) {
                let ver = e.version.clone();
                let better = match &best {
                    None => true,
                    Some(b) => ver_key(&ver) > ver_key(&b.1),
                };
                if better {
                    best = Some((e.name.clone(), ver));
                }
            }
        }
        best
    };

    let specs: [(&str, &str, &str, bool, &str, Level); 12] = [
        ("vc2015_x64", "Visual C++ 2015–2022 运行库（x64）", "x64", true, "vcruntime140.dll", Level::A),
        ("vc2015_x86", "Visual C++ 2015–2022 运行库（x86）", "x86", false, "vcruntime140.dll", Level::A),
        ("vc2013_x64", "Visual C++ 2013 运行库（x64）", "x64", true, "msvcr120.dll", Level::B),
        ("vc2013_x86", "Visual C++ 2013 运行库（x86）", "x86", false, "msvcr120.dll", Level::B),
        ("vc2012_x64", "Visual C++ 2012 运行库（x64）", "x64", true, "msvcr110.dll", Level::B),
        ("vc2012_x86", "Visual C++ 2012 运行库（x86）", "x86", false, "msvcr110.dll", Level::B),
        ("vc2010_x64", "Visual C++ 2010 运行库（x64）", "x64", true, "msvcr100.dll", Level::B),
        ("vc2010_x86", "Visual C++ 2010 运行库（x86）", "x86", false, "msvcr100.dll", Level::B),
        ("vc2008_x64", "Visual C++ 2008 运行库（x64）", "x64", true, "msvcr90.dll", Level::B),
        ("vc2008_x86", "Visual C++ 2008 运行库（x86）", "x86", false, "msvcr90.dll", Level::B),
        ("vc2005_x64", "Visual C++ 2005 运行库（x64）", "x64", true, "msvcr80.dll", Level::B),
        ("vc2005_x86", "Visual C++ 2005 运行库（x86）", "x86", false, "msvcr80.dll", Level::B),
    ];

    for (id, label, arch, is_x64, dll, level) in specs {
        let dll_path = if is_x64 { system32().join(dll) } else { syswow64().join(dll) };
        let dll_str = dll_path.to_string_lossy().to_string();
        if let Some((regname, ver)) = find_vc(is_x64, vc_gens(id)) {
            let mut status = Status::Installed;
            let mut action = "已安装，无需操作";
            if id.starts_with("vc2015") {
                let (maj, min) = major_minor(&ver);
                if maj >= 14 && (maj, min) < (14, 40) {
                    status = Status::Outdated;
                    action = "版本较旧，可安装最新版覆盖升级";
                }
            }
            let v = if ver.is_empty() { "已安装（未登记版本号）".to_string() } else { ver };
            out.push(mk(id, 1, label, arch, level, status, &v, &format!("卸载注册表：{}", regname), "注册表 Uninstall", action));
        } else if dll_path.is_file() {
            let ver = file_version(&dll_path).unwrap_or_default();
            out.push(mk(
                id, 1, label, arch, level, Status::Installed,
                if ver.is_empty() { "已检测到运行文件" } else { &ver },
                &format!("未登记卸载项，仅检测到运行文件 {}", dll_str),
                &dll_str,
                "可能由其他软件自带；如需完整运行库可安装官方版",
            ));
        } else {
                let advice = if level == Level::A {
                    "可安装官方运行库（安装前确认）"
                } else {
                    "请打开官方页面手动下载安装（本工具不提供自动安装）"
                };
                out.push(mk(
                    id, 1, label, arch, level, Status::Missing, "",
                    &format!("未在卸载注册表登记，且 {} 不存在", dll_str),
                    "", advice,
                ));
            }
    }

    // VB6 运行库
    let vb_paths = [syswow64().join("msvbvm60.dll"), system32().join("msvbvm60.dll")];
    match vb_paths.iter().find(|p| p.is_file()) {
        Some(p) => {
            let ver = file_version(p).unwrap_or_default();
            out.push(mk("vb6_runtime", 1, "Visual Basic 6 运行库（msvbvm60.dll）", "x86", Level::B, Status::Installed, if ver.is_empty() { "已检测到文件" } else { &ver }, &format!("检测到 {}", p.display()), &p.to_string_lossy(), "已存在，无需操作；如需安装请先确认软件来源"));
        }
        None => out.push(mk("vb6_runtime", 1, "Visual Basic 6 运行库（msvbvm60.dll）", "x86", Level::B, Status::Missing, "", "System32 与 SysWOW64 均未找到 msvbvm60.dll", "", "该组件较老，请确认软件来源；只提供官方说明")),
    }

    // 旧 COM 组件
    let ocx_paths = [
        (syswow64().join("MSCOMCTL.OCX"), "MSCOMCTL.OCX（x86）"),
        (syswow64().join("MSINET.OCX"), "MSINET.OCX（x86）"),
        (system32().join("MSCOMCTL.OCX"), "MSCOMCTL.OCX（x64）"),
        (system32().join("MSINET.OCX"), "MSINET.OCX（x64）"),
    ];
    let found: Vec<_> = ocx_paths.iter().filter(|(p, _)| p.is_file()).collect();
    if found.is_empty() {
        out.push(mk("mscomctl_ocx", 1, "旧 COM 组件（MSCOMCTL.OCX / MSINET.OCX）", "x86 / x64", Level::B, Status::Missing, "", "System32 与 SysWOW64 均未找到 MSCOMCTL.OCX / MSINET.OCX", "", "该组件较老，请确认软件来源；不自动注册"));
    } else {
        let names: Vec<String> = found.iter().map(|(p, l)| format!("{}：{}", l, p.display())).collect();
        let first = found[0].0.to_string_lossy().to_string();
        out.push(mk("mscomctl_ocx", 1, "旧 COM 组件（MSCOMCTL.OCX / MSINET.OCX）", "x86 / x64", Level::B, Status::Installed, &format!("已找到 {} 个文件", found.len()), &names.join("；"), &first, "已存在，无需操作"));
    }
    out
}

// ───────────────────────── 2. 语言与框架运行时 ─────────────────────────

fn cat2(u: &UninstallIndex, rules: &Rules) -> Vec<Item> {
    let mut out = Vec::new();

    // .NET Framework 3.5
    let ndp = "SOFTWARE\\Microsoft\\NET Framework Setup\\NDP\\v3.5";
    let inst = get_u32(&hklm(), ndp, "Install").unwrap_or(0);
    let rel = get_u32(&hklm(), ndp, "Release").unwrap_or(0);
    if inst == 1 {
        out.push(mk("netfx35", 2, ".NET Framework 3.5（含 2.0 / 3.0）", "Any", Level::A, Status::Installed, &format!("3.5 (Release {})", rel), &format!("HKLM\\{} Install=1", ndp), "Windows 可选功能", "已启用，无需操作"));
    } else {
        out.push(mk("netfx35", 2, ".NET Framework 3.5（含 2.0 / 3.0）", "Any", Level::A, Status::Missing, "", &format!("HKLM\\{} Install 不为 1", ndp), "", "可通过 Windows 可选功能启用（需管理员，需联网或安装介质）"));
    }

    // .NET Framework 4.8.x
    let ndp4 = "SOFTWARE\\Microsoft\\NET Framework Setup\\NDP\\v4\\Full";
    match get_u32(&hklm(), ndp4, "Release") {
        Some(r) => {
            let (ver, status) = if r >= 533320 {
                ("4.8.1", Status::Installed)
            } else if r >= 528040 {
                ("4.8", Status::Installed)
            } else {
                ("4.x（较旧）", Status::Outdated)
            };
            out.push(mk("netfx48", 2, ".NET Framework 4.8 / 4.8.1", "Any", Level::B, status, &format!("{} (Release {})", ver, r), &format!("HKLM\\{} Release={}", ndp4, r), "Windows 组件", if status == Status::Installed { "已安装，无需操作" } else { "版本较旧，可从微软官方页面下载 4.8" }));
        }
        None => out.push(mk("netfx48", 2, ".NET Framework 4.8 / 4.8.1", "Any", Level::B, Status::Missing, "", "未找到 NDP\\v4\\Full Release 值", "", "从微软官方页面下载安装")),
    }

    // .NET Desktop / ASP.NET Core Runtime（目录方式检测）
    let dotnet_root = program_files().join("dotnet").join("shared");
    let rt = |id: &str, name: &str, sub: &str, major: &str| -> Item {
        let dir = dotnet_root.join(sub);
        match version_dirs(&dir, major) {
            Some(v) => {
                let (status, action) = latest_status(rules, id, &v, false);
                mk(id, 2, name, "x64", Level::A, status, &v, &format!("目录 {}", dir.join(&v).display()), &dir.join(&v).to_string_lossy(), action)
            }
            None => mk(id, 2, name, "x64", Level::A, Status::Missing, "", &format!("{} 下未找到 {}x 版本", dir.display(), major), "", "可安装官方运行时（A 级，需管理员）"),
        }
    };
    out.push(rt("dotnet8_desktop", ".NET 8 Desktop Runtime（x64）", "Microsoft.WindowsDesktop.App", "8."));
    out.push(rt("dotnet8_aspnet", ".NET 8 ASP.NET Core Runtime（x64）", "Microsoft.AspNetCore.App", "8."));
    out.push(rt("dotnet9_desktop", ".NET 9 Desktop Runtime（x64）", "Microsoft.WindowsDesktop.App", "9."));
    out.push(rt("dotnet6_desktop", ".NET 6 Desktop Runtime（x64）", "Microsoft.WindowsDesktop.App", "6."));

    // Java
    let java_dirs = [
        program_files().join("Java"),
        program_files().join("Eclipse Adoptium"),
        program_files().join("Microsoft"),
        program_files().join("Zulu"),
        program_files_x86().join("Java"),
    ];
    let mut java_found: Option<(String, PathBuf)> = None;
    for base in java_dirs.iter() {
        if let Ok(rd) = std::fs::read_dir(base) {
            for e in rd.flatten() {
                let sub = e.path();
                if sub.join("bin").join("java.exe").is_file() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.to_lowercase().contains("java") || name.to_lowercase().contains("jdk") || name.to_lowercase().contains("jre") || name.to_lowercase().contains("temurin") || name.to_lowercase().contains("zulu") {
                        java_found = Some((name, sub));
                        break;
                    }
                }
            }
        }
        if java_found.is_some() {
            break;
        }
    }
    if java_found.is_none() {
        if let Some(p) = find_in_path("java.exe") {
            let ver = file_version(&p).unwrap_or_default();
            java_found = Some((if ver.is_empty() { "已安装".into() } else { ver }, p.parent().unwrap_or(&p).to_path_buf()));
        }
    }
    match java_found {
        Some((ver, dir)) => out.push(mk("java_jre", 2, "Java 运行环境（JRE / JDK）", "x64 / x86", Level::B, Status::Installed, &ver, &format!("安装目录 {}", dir.display()), &dir.to_string_lossy(), "已安装，无需操作")),
        None => out.push(mk("java_jre", 2, "Java 运行环境（JRE / JDK）", "x64 / x86", Level::B, Status::Missing, "", "常见安装目录与 PATH 均未找到 java.exe", "", "到 Adoptium / Oracle 官方页面下载")),
    }

    // Python 3（系统级 / 用户级）
    let mut pys: Vec<(String, String)> = Vec::new();
    for (root, base) in [
        (hkcu(), "SOFTWARE\\Python\\PythonCore"),
        (hklm(), "SOFTWARE\\Python\\PythonCore"),
        (hklm(), "SOFTWARE\\WOW6432Node\\Python\\PythonCore"),
    ] {
        for ver in subkeys(&root, base) {
            if let Some(p) = get_default(&root, &format!("{}\\{}\\InstallPath", base, ver)) {
                if !p.is_empty() {
                    let fv = file_version(&PathBuf::from(&p).join("python.exe")).unwrap_or_default();
                    let v = if fv.is_empty() { ver.split(|c: char| !(c.is_ascii_digit() || c == '.')).find(|s| !s.is_empty()).unwrap_or(&ver).to_string() } else { fv };
                    pys.push((v, p));
                }
            }
        }
    }
    for base in [local_app_data().join("Programs").join("Python"), program_files()] {
        if let Ok(rd) = std::fs::read_dir(&base) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with("Python3") && e.path().join("python.exe").is_file() {
                    let digits = n.trim_start_matches("Python");
                    let dir_ver = if digits.len() == 3 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits.to_string() };
                    let fv = file_version(&e.path().join("python.exe")).unwrap_or_default();
                    pys.push((if fv.is_empty() { dir_ver } else { fv }, e.path().to_string_lossy().to_string()));
                }
            }
        }
    }
    pys.sort_by_key(|a| ver_key(&a.0));
    if let Some((ver, path)) = pys.pop() {
        let shown = python_display(&ver);
        let (status, action) = latest_status(rules, "python3", &ver, true);
        out.push(mk("python3", 2, "Python 3（系统级 / 用户级）", "x64 / x86", Level::A, status, &shown, &format!("注册表/目录：{}", path), &path, action));
    } else if let Some(p) = find_in_path("python.exe") {
        let ver = file_version(&p).unwrap_or_default();
        let shown = if ver.is_empty() { "已安装".to_string() } else { python_display(&ver) };
        let (status, action) = if ver.is_empty() { (Status::Installed, "已安装，无需操作") } else { latest_status(rules, "python3", &ver, true) };
        out.push(mk("python3", 2, "Python 3（系统级 / 用户级）", "x64 / x86", Level::A, status, &shown, &format!("PATH：{}", p.display()), &p.to_string_lossy(), action));
    } else {
        out.push(mk("python3", 2, "Python 3（系统级 / 用户级）", "x64 / x86", Level::A, Status::Missing, "", "注册表 PythonCore 与常见目录均未找到", "", "可安装 python.org 官方安装包（默认用户级，不改 PATH）"));
    }

    // Node.js
    let node_exe = get_str(&hklm(), "SOFTWARE\\Node.js", "InstallPath")
        .map(|d| PathBuf::from(d).join("node.exe"))
        .filter(|p| p.is_file())
        .or_else(|| find_in_path("node.exe"));
    match node_exe {
        Some(p) => {
            let ver = file_version(&p).unwrap_or_default();
            let (status, action) = if ver.is_empty() { (Status::Installed, "已安装，无需操作") } else { latest_status(rules, "nodejs", &ver, false) };
            out.push(mk("nodejs", 2, "Node.js LTS", "x64", Level::A, status, if ver.is_empty() { "已安装" } else { &ver }, &format!("{}", p.display()), &p.parent().map(|x| x.to_string_lossy().to_string()).unwrap_or_default(), action));
        }
        None => out.push(mk("nodejs", 2, "Node.js LTS", "x64", Level::A, Status::Missing, "", "注册表 Node.js 与 PATH 均未找到 node.exe", "", "可通过官方 winget 源按用户范围安装")),
    }
    let _ = u;
    out
}

// ───────────────────────── 3. 界面框架与浏览器内核 ─────────────────────────

fn cat3(u: &UninstallIndex) -> Vec<Item> {
    let mut out = Vec::new();
    let wv_guid = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    let wv_keys = [
        (hklm(), format!("SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{}", wv_guid)),
        (hklm(), format!("SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\{}", wv_guid)),
        (hkcu(), format!("SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\{}", wv_guid)),
    ];
    let mut wv_ver: Option<(String, String)> = None;
    for (root, path) in wv_keys.iter() {
        if let Some(pv) = get_str(root, path, "pv") {
            if !pv.is_empty() && pv != "0.0.0.0" {
                wv_ver = Some((pv, format!("HKLM/HKCU\\{} pv", path)));
                break;
            }
        }
    }
    match wv_ver {
        Some((pv, basis)) => out.push(mk("webview2", 3, "Microsoft Edge WebView2 Runtime", "x64 / x86", Level::A, Status::Installed, &pv, &basis, "EdgeUpdate 注册表", "已安装，无需操作")),
        None => out.push(mk("webview2", 3, "Microsoft Edge WebView2 Runtime", "x64 / x86", Level::A, Status::Missing, "", "EdgeUpdate\\Clients 注册表项不存在或版本为 0", "", "可安装微软官方 Evergreen 安装器（A 级）")),
    }

    // Windows App SDK Runtime
    let wa = u.find_all("windows app runtime");
    let wa2 = u.find_all("windows app sdk");
    let mut all: Vec<&UninstallEntry> = Vec::new();
    all.extend(wa);
    all.extend(wa2);
    all.dedup_by(|a, b| a.name == b.name);
    if all.is_empty() {
        out.push(mk("winappsdk", 3, "Windows App SDK Runtime", "x64 / x86", Level::B, Status::Missing, "", "卸载注册表未找到 Windows App Runtime", "", "从微软官方页面安装"));
    } else {
        let ver = all.iter().map(|e| e.version.clone()).filter(|v| !v.is_empty()).collect::<Vec<_>>().join(" / ");
        let names = all.iter().map(|e| e.name.clone()).collect::<Vec<_>>().join("；");
        out.push(mk("winappsdk", 3, "Windows App SDK Runtime", "x64 / x86", Level::B, Status::Installed, if ver.is_empty() { "已安装" } else { &ver }, &format!("卸载注册表：{}", names), "注册表 Uninstall", "已安装，无需操作"));
    }

    out.push(mk("qt_runtime", 3, "Qt 运行库（随软件自带）", "Any", Level::C, Status::Unknown, "", "Qt 由各软件自行打包，系统无统一安装项", "", "无需系统级安装；若某软件提示缺 Qt 文件，请重装该软件"));
    out.push(mk("electron_runtime", 3, "Electron / CEF / Tauri 内核（随软件自带）", "Any", Level::C, Status::Unknown, "", "随应用自身打包，系统无统一版本", "", "无需处理"));
    out
}

// ───────────────────────── 4. 图形、多媒体与 AI ─────────────────────────

fn cat4(u: &UninstallIndex) -> Vec<Item> {
    let mut out = Vec::new();

    // DirectX 9 旧版 d3dx9_*.dll
    let dx9_files = ["d3dx9_43.dll", "d3dx9_42.dll", "d3dx9_41.dll", "d3dx9_39.dll", "d3dx9_36.dll", "d3dx9_31.dll", "d3dx9_26.dll", "d3dx9_24.dll", "d3dx9.dll", "d3dx9_32.dll"];
    let mut found = Vec::new();
    for f in dx9_files {
        let p = system32().join(f);
        if p.is_file() {
            found.push(f);
        }
    }
    if found.is_empty() {
        out.push(mk("dx9", 4, "DirectX 9.0c End-User Runtime（d3dx9 系列）", "x64 / x86", Level::A, Status::Missing, "", "System32 未找到任何 d3dx9_*.dll", "", "老游戏缺失时可安装微软官方 DirectX 最终用户运行时（A 级）"));
    } else {
        let first = system32().join(found[0]);
        let ver = file_version(&first).unwrap_or_default();
        let ver_text = if ver.is_empty() { format!("已检测到 {} 个 d3dx9 文件", found.len()) } else { ver };
        out.push(mk("dx9", 4, "DirectX 9.0c End-User Runtime（d3dx9 系列）", "x64 / x86", Level::A, Status::Installed, &ver_text, &format!("System32 检测到：{}", found.join("、")), &first.to_string_lossy(), "已存在，无需操作"));
    }

    // DirectX 12
    let d3d12 = system32().join("d3d12.dll");
    let dxgi = system32().join("dxgi.dll");
    if d3d12.is_file() && dxgi.is_file() {
        let ver = file_version(&dxgi).unwrap_or_default();
        out.push(mk("dx12", 4, "DirectX 12 / DXGI（系统自带）", "x64", Level::C, Status::Installed, if ver.is_empty() { "系统自带" } else { &ver }, "System32 存在 d3d12.dll 与 dxgi.dll", &dxgi.to_string_lossy(), "无需操作"));
    } else {
        out.push(mk("dx12", 4, "DirectX 12 / DXGI（系统自带）", "x64", Level::C, Status::Unknown, "", "未同时找到 d3d12.dll 与 dxgi.dll", "", "系统组件异常，建议运行 Windows 更新或 sfc /scannow"));
    }

    // XNA 4.0
    let xna = u.find("xna framework redistributable 4.0");
    let xna_gac = system_root().join("Microsoft.NET").join("assembly").join("GAC_32").join("Microsoft.Xna.Framework");
    if xna.is_some() || xna_gac.is_dir() {
        let ver = xna.map(|e| e.version.clone()).unwrap_or_default();
        let basis = match xna {
            Some(e) => format!("卸载注册表：{}", e.name),
            None => format!("GAC 目录 {}", xna_gac.display()),
        };
        out.push(mk("xna40", 4, "XNA Framework 4.0", "x86", Level::A, Status::Installed, if ver.is_empty() { "已安装" } else { &ver }, &basis, "GAC / 注册表", "已安装，无需操作"));
    } else {
        out.push(mk("xna40", 4, "XNA Framework 4.0", "x86", Level::A, Status::Missing, "", "卸载注册表与 GAC 均未找到 XNA Framework 4.0", "微软官方 MSI（xnafx40_redist.msi）", "缺失：可从微软官方 MSI 静默安装（需确认）"));
    }

    // OpenAL
    let oal = u.find("openal");
    let oal_dll = syswow64().join("OpenAL32.dll");
    let oal_dll64 = system32().join("OpenAL32.dll");
    if let Some(e) = oal {
        out.push(mk("openal", 4, "OpenAL 运行时", "x86 / x64", Level::B, Status::Installed, if e.version.is_empty() { "已安装" } else { &e.version }, &format!("卸载注册表：{}", e.name), "注册表 Uninstall", "已安装，无需操作"));
    } else if oal_dll.is_file() || oal_dll64.is_file() {
        let p = if oal_dll.is_file() { oal_dll } else { oal_dll64 };
        out.push(mk("openal", 4, "OpenAL 运行时", "x86 / x64", Level::B, Status::Installed, "已检测到运行文件", &format!("未登记卸载项，仅检测到 {}", p.display()), &p.to_string_lossy(), "可能由游戏或软件自带"));
    } else {
        out.push(mk("openal", 4, "OpenAL 运行时", "x86 / x64", Level::B, Status::Missing, "", "未登记卸载项，System32 / SysWOW64 均无 OpenAL32.dll", "", "优先用游戏自带，或到官网下载"));
    }

    // 显卡驱动（只读）
    let cls = "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let mut gpus: Vec<(String, String)> = Vec::new();
    for sk in subkeys(&hklm(), cls) {
        if sk.chars().all(|c| c.is_ascii_digit()) {
            let p = format!("{}\\{}", cls, sk);
            if let Some(desc) = get_str(&hklm(), &p, "DriverDesc") {
                if !desc.is_empty() {
                    let ver = get_str(&hklm(), &p, "DriverVersion").unwrap_or_default();
                    gpus.push((desc, ver));
                }
            }
        }
    }
    if gpus.is_empty() {
        out.push(mk("gpu_driver", 4, "显卡驱动", "x64", Level::C, Status::Unknown, "", "未从注册表显示适配器类读取到驱动信息", "", "打开设备管理器查看显示适配器"));
    } else {
        let ver = gpus.iter().map(|g| g.1.clone()).filter(|v| !v.is_empty()).collect::<Vec<_>>().join(" / ");
        let basis = gpus.iter().map(|g| format!("{} · 驱动 {}", g.0, g.1)).collect::<Vec<_>>().join("；");
        out.push(mk("gpu_driver", 4, "显卡驱动", "x64", Level::C, Status::Installed, if ver.is_empty() { "已检测到" } else { &ver }, &basis, "显示适配器（注册表 Class 读取，只读）", "如需更新请打开 NVIDIA / AMD / Intel 官方工具或 Windows Update"));
    }

    // CUDA Toolkit
    let cuda_root = program_files().join("NVIDIA GPU Computing Toolkit").join("CUDA");
    match version_dirs(&cuda_root, "v") {
        Some(dirname) => {
            let ver = dirname.trim_start_matches('v').to_string();
            out.push(mk("cuda_toolkit", 4, "NVIDIA CUDA Toolkit", "x64", Level::C, Status::Installed, &ver, &format!("目录 {}", cuda_root.join(&dirname).display()), &cuda_root.join(&dirname).to_string_lossy(), "只读检测；如需安装请到 NVIDIA 官方归档页"));
        }
        None => out.push(mk("cuda_toolkit", 4, "NVIDIA CUDA Toolkit", "x64", Level::C, Status::Missing, "", &format!("{} 下未找到 v* 版本目录", cuda_root.display()), "", "只读检测；如需安装请到 NVIDIA 官方归档页")),
    }

    // cuDNN
    let mut cudnn: Option<(String, String)> = None;
    for base in [
        program_files().join("NVIDIA").join("CUDNN"),
        program_files().join("NVIDIA").join("CUDNN").join("v9.0"),
    ] {
        if let Some(v) = version_dirs(&base, "v") {
            cudnn = Some((v.trim_start_matches('v').to_string(), base.join(&v).to_string_lossy().to_string()));
            break;
        }
    }
    if cudnn.is_none() {
        if let Some(v) = version_dirs(&cuda_root, "v") {
            let cd = cuda_root.join(&v).join("include");
            if cd.join("cudnn.h").is_file() {
                cudnn = Some((v.trim_start_matches('v').to_string(), cd.to_string_lossy().to_string()));
            }
        }
    }
    match cudnn {
        Some((v, p)) => out.push(mk("cudnn", 4, "NVIDIA cuDNN", "x64", Level::C, Status::Installed, &v, &format!("检测到 {}", p), &p, "只读检测；cuDNN 需 NVIDIA 账号并遵守其许可")),
        None => out.push(mk("cudnn", 4, "NVIDIA cuDNN", "x64", Level::C, Status::Missing, "", "未在 CUDA / NVIDIA 目录找到 cuDNN", "", "只读检测；需到 NVIDIA 官网登录后下载")),
    }

    // GStreamer
    if let Some(e) = u.find("gstreamer") {
        out.push(mk("gstreamer", 4, "GStreamer 运行时", "x64 / x86", Level::B, Status::Installed, if e.version.is_empty() { "已安装" } else { &e.version }, &format!("卸载注册表：{}", e.name), "注册表 Uninstall", "已安装，无需操作"));
    } else {
        out.push(mk("gstreamer", 4, "GStreamer 运行时", "x64 / x86", Level::B, Status::Missing, "", "卸载注册表未找到 GStreamer", "", "如确需，请到 GStreamer 官方页面按需下载"));
    }

    // Windows N 版媒体功能包
    let product = get_str(&hklm(), "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "ProductName").unwrap_or_default();
    let is_n = product.contains(" N ") || product.ends_with(" N") || product.contains(" N\n");
    if is_n {
        if let Some(e) = u.find("media feature pack") {
            out.push(mk("media_feature_pack", 4, "Windows N 版媒体功能包", "x64", Level::B, Status::Installed, if e.version.is_empty() { "已安装" } else { &e.version }, &format!("卸载注册表：{}", e.name), "注册表 Uninstall", "已安装，无需操作"));
        } else {
            out.push(mk("media_feature_pack", 4, "Windows N 版媒体功能包", "x64", Level::B, Status::Missing, "", &format!("当前系统为 N 版（{}），未找到媒体功能包", product), "", "从微软官方页面下载媒体功能包"));
        }
    } else {
        out.push(mk("media_feature_pack", 4, "Windows N 版媒体功能包", "x64", Level::B, Status::Installed, "无需安装", &format!("当前系统为非 N 版（{}）", product), "", "无需操作"));
    }
    out
}

// ───────────────────────── 5. 数据库与办公 ─────────────────────────

fn cat5(u: &UninstallIndex) -> Vec<Item> {
    let mut out = Vec::new();

    // SQL Server 实例
    let inst_path = "SOFTWARE\\Microsoft\\Microsoft SQL Server\\Instance Names\\SQL";
    let insts = value_names(&hklm(), inst_path);
    if !insts.is_empty() {
        let names = insts.iter().map(|n| get_str(&hklm(), inst_path, n).unwrap_or(n.clone())).collect::<Vec<_>>().join("、");
        out.push(mk("sql_express", 5, "SQL Server Express / 本地实例", "x64", Level::B, Status::Installed, &format!("{} 个实例", insts.len()), &format!("HKLM\\{}：{}", inst_path, insts.join("、")), &format!("实例：{}", names), "已安装，无需操作；本工具不创建数据库实例"));
    } else if let Some(e) = u.find("sql server") {
        out.push(mk("sql_express", 5, "SQL Server Express / 本地实例", "x64", Level::B, Status::Installed, if e.version.is_empty() { "已安装" } else { &e.version }, &format!("卸载注册表：{}", e.name), "注册表 Uninstall", "已安装，无需操作"));
    } else {
        out.push(mk("sql_express", 5, "SQL Server Express / 本地实例", "x64", Level::B, Status::Missing, "", "未找到 SQL Server 实例注册信息", "", "可从微软官方页面下载 SQL Server Express"));
    }

    // LocalDB
    let mut localdb: Option<(String, String)> = None;
    let mssql_base = program_files().join("Microsoft SQL Server");
    if let Ok(rd) = std::fs::read_dir(&mssql_base) {
        for e in rd.flatten() {
            let exe = e.path().join("Tools").join("Binn").join("SqlLocalDB.exe");
            if exe.is_file() {
                localdb = Some((e.file_name().to_string_lossy().to_string(), exe.to_string_lossy().to_string()));
                break;
            }
        }
    }
    if localdb.is_none() {
        if let Some(e) = u.find("localdb") {
            localdb = Some((e.version.clone(), format!("卸载注册表：{}", e.name)));
        }
    }
    match localdb {
        Some((v, p)) => out.push(mk("localdb", 5, "SQL Server Express LocalDB", "x64", Level::B, Status::Installed, if v.is_empty() { "已安装" } else { &v }, &format!("检测到 {}", p), &p, "已安装，无需操作")),
        None => out.push(mk("localdb", 5, "SQL Server Express LocalDB", "x64", Level::B, Status::Missing, "", "未找到 SqlLocalDB.exe 或 LocalDB 卸载项", "", "从微软官方页面下载")),
    }

    // Access Database Engine
    if let Some(e) = u.find("access database engine") {
        out.push(mk("ace_oledb", 5, "Microsoft Access Database Engine（ACE / ODBC）", "x64 / x86", Level::B, Status::Installed, if e.version.is_empty() { "已安装" } else { &e.version }, &format!("卸载注册表：{}", e.name), "注册表 Uninstall", "已安装，无需操作；注意 32/64 位要与调用程序一致"));
    } else {
        out.push(mk("ace_oledb", 5, "Microsoft Access Database Engine（ACE / ODBC）", "x64 / x86", Level::B, Status::Missing, "", "卸载注册表未找到 Access Database Engine", "", "从微软官方下载页获取；安装前请关闭 Office 等占用程序"));
    }

    // Office
    let office = app_path("winword.exe").or_else(|| app_path("excel.exe"));
    let off_entry = u.find("microsoft office").or_else(|| u.find("microsoft 365"));
    if office.is_some() || off_entry.is_some() {
        let basis = match &office {
            Some(p) => format!("App Paths：{}", p.display()),
            None => format!("卸载注册表：{}", off_entry.as_ref().map(|e| e.name.clone()).unwrap_or_default()),
        };
        let ver = off_entry.map(|e| e.version.clone()).unwrap_or_default();
        out.push(mk("office", 5, "Microsoft Office（Word / Excel COM）", "x86 / x64", Level::C, Status::Installed, if ver.is_empty() { "已安装" } else { &ver }, &basis, &office.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(), "已安装，无需操作；只读检测"));
    } else {
        out.push(mk("office", 5, "Microsoft Office（Word / Excel COM）", "x86 / x64", Level::C, Status::Missing, "", "App Paths 与卸载注册表均未找到 Office", "", "只读检测，不安装不修复"));
    }

    // WPS
    let wps = app_path("wps.exe");
    let wps_entry = u.find("wps office");
    if wps.is_some() || wps_entry.is_some() {
        let basis = match &wps {
            Some(p) => format!("App Paths：{}", p.display()),
            None => format!("卸载注册表：{}", wps_entry.as_ref().map(|e| e.name.clone()).unwrap_or_default()),
        };
        let ver = wps_entry.map(|e| e.version.clone()).unwrap_or_default();
        out.push(mk("wps", 5, "WPS Office（COM）", "x86 / x64", Level::C, Status::Installed, if ver.is_empty() { "已安装" } else { &ver }, &basis, &wps.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(), "已安装，无需操作；只读检测"));
    } else {
        out.push(mk("wps", 5, "WPS Office（COM）", "x86 / x64", Level::C, Status::Missing, "", "App Paths 与卸载注册表均未找到 WPS", "", "只读检测，不安装不修复"));
    }

    // MySQL 客户端库
    let mysql_dir = program_files().join("MySQL");
    if mysql_dir.is_dir() {
        let vers = subkeys(&hklm(), "SOFTWARE\\MySQL AB").join("、");
        let v = if vers.is_empty() { "已检测到目录".to_string() } else { vers };
        out.push(mk("mysql_client", 5, "MySQL 客户端库", "x64 / x86", Level::C, Status::Installed, &v, &format!("目录 {}", mysql_dir.display()), &mysql_dir.to_string_lossy(), "只读检测"));
    } else {
        out.push(mk("mysql_client", 5, "MySQL 客户端库", "x64 / x86", Level::C, Status::Unknown, "", "C:\\Program Files\\MySQL 不存在（通常随软件自带）", "", "一般无需处理"));
    }

    // PostgreSQL 客户端库
    let pg_dir = program_files().join("PostgreSQL");
    if pg_dir.is_dir() {
        let v = version_dirs(&pg_dir, "").unwrap_or_else(|| "已检测到目录".to_string());
        out.push(mk("pg_client", 5, "PostgreSQL 客户端库", "x64 / x86", Level::C, Status::Installed, &v, &format!("目录 {}", pg_dir.display()), &pg_dir.to_string_lossy(), "只读检测"));
    } else {
        out.push(mk("pg_client", 5, "PostgreSQL 客户端库", "x64 / x86", Level::C, Status::Unknown, "", "C:\\Program Files\\PostgreSQL 不存在（通常随软件自带）", "", "一般无需处理"));
    }
    out
}

// ───────────────────────── 6. 驱动与硬件接口（永久只读） ─────────────────────────

fn cat6() -> Vec<Item> {
    let mut out = Vec::new();

    // USB 串口设备（CH340 / CP210x / FTDI）
    let usb_base = "SYSTEM\\CurrentControlSet\\Enum\\USB";
    let mut devs = Vec::new();
    for d in subkeys(&hklm(), usb_base) {
        let up = d.to_uppercase();
        if up.contains("VID_1A86") {
            devs.push(format!("{}（CH340/CH341 类）", d));
        } else if up.contains("VID_10C4") {
            devs.push(format!("{}（CP210x）", d));
        } else if up.contains("VID_0403") {
            devs.push(format!("{}（FTDI）", d));
        }
    }
    if devs.is_empty() {
        out.push(mk("usb_serial", 6, "USB 串口驱动（CH340 / CP210x / FTDI）", "x86 / x64", Level::C, Status::Missing, "", "Enum\\USB 下未发现已知串口芯片设备（当前可能未插入设备）", "", "插入设备后由 Windows Update 或厂商官方驱动安装（本工具绝不自动装驱动）"));
    } else {
        out.push(mk("usb_serial", 6, "USB 串口驱动（CH340 / CP210x / FTDI）", "x86 / x64", Level::C, Status::Installed, &format!("{} 个设备", devs.len()), &format!("Enum\\USB：{}", devs.join("；")), "", "只读信息；本工具绝不自动下载/安装驱动"));
    }

    // Npcap
    if key_exists(&hklm(), "SYSTEM\\CurrentControlSet\\Services\\npcap") {
        let v = UninstallIndex::load().find("npcap").map(|e| e.version.clone()).unwrap_or_default();
        out.push(mk("npcap", 6, "Npcap（抓包驱动）", "x64 / x86", Level::C, Status::Installed, if v.is_empty() { "服务存在" } else { &v }, "服务 npcap 存在", "", "只读信息"));
    } else {
        out.push(mk("npcap", 6, "Npcap（抓包驱动）", "x64 / x86", Level::C, Status::Missing, "", "服务 npcap 不存在", "", "如需请到 npcap.com 官方下载（本工具不代下）"));
    }

    // WinDivert
    let drv = system32().join("drivers");
    let mut wd = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&drv) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.starts_with("windivert") && n.ends_with(".sys") {
                wd.push(e.file_name().to_string_lossy().to_string());
            }
        }
    }
    let wd_svc = subkeys(&hklm(), "SYSTEM\\CurrentControlSet\\Services").iter().any(|s| s.to_lowercase().starts_with("windivert"));
    if wd_svc || !wd.is_empty() {
        let basis = format!("Services: WinDivert 前缀={}；drivers 文件：{}", if wd_svc { "有" } else { "无" }, wd.join("、"));
        let ver_text = if wd.is_empty() { "服务存在".to_string() } else { wd.join(" / ") };
        out.push(mk("windivert", 6, "WinDivert 驱动", "x64 / x86", Level::C, Status::Installed, &ver_text, &basis, "", "只读信息"));
    } else {
        out.push(mk("windivert", 6, "WinDivert 驱动", "x64 / x86", Level::C, Status::Missing, "", "未发现 WinDivert 服务或驱动文件", "", "随宿主软件安装（本工具不代下）"));
    }

    // ViGEmBus
    if key_exists(&hklm(), "SYSTEM\\CurrentControlSet\\Services\\ViGEmBus") {
        let v = UninstallIndex::load().find("vigem").map(|e| e.version.clone()).unwrap_or_default();
        out.push(mk("vigembus", 6, "ViGEmBus 虚拟手柄驱动", "x64", Level::C, Status::Installed, if v.is_empty() { "服务存在" } else { &v }, "服务 ViGEmBus 存在", "", "只读信息"));
    } else {
        out.push(mk("vigembus", 6, "ViGEmBus 虚拟手柄驱动", "x64", Level::C, Status::Missing, "", "服务 ViGEmBus 不存在", "", "如需请到官方 GitHub 发布页下载（本工具不代下）"));
    }

    // 蓝牙
    if key_exists(&hklm(), "SYSTEM\\CurrentControlSet\\Services\\BTHPORT") {
        out.push(mk("bluetooth", 6, "蓝牙支持（BTHPORT）", "x64", Level::C, Status::Installed, "系统自带", "服务 BTHPORT 存在", "", "无需操作"));
    } else {
        out.push(mk("bluetooth", 6, "蓝牙支持（BTHPORT）", "x64", Level::C, Status::Unknown, "", "未找到 BTHPORT 服务", "", "打开设备管理器查看蓝牙适配器"));
    }

    // 打印机
    let printers = subkeys(&hklm(), "SYSTEM\\CurrentControlSet\\Control\\Print\\Printers");
    if printers.is_empty() {
        out.push(mk("printers", 6, "打印机 / 打印队列", "Any", Level::C, Status::Missing, "", "Print\\Printers 下无打印机", "", "在系统设置中添加打印机"));
    } else {
        let shown: Vec<String> = printers.iter().take(6).cloned().collect();
        out.push(mk("printers", 6, "打印机 / 打印队列", "Any", Level::C, Status::Installed, &format!("{} 台", printers.len()), &format!("Print\\Printers：{}{}", shown.join("、"), if printers.len() > 6 { " 等" } else { "" }), "", "只读信息"));
    }

    // 异常设备（只读 PowerShell 查询）
    match run_ps("Get-PnpDevice -PresentOnly -Status Error -ErrorAction SilentlyContinue | Select-Object -First 12 -ExpandProperty FriendlyName") {
        Ok(s) => {
            let names: Vec<String> = s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
            if names.is_empty() {
                out.push(mk("unknown_devices", 6, "设备管理器异常设备", "Any", Level::C, Status::Installed, "0 个异常", "Get-PnpDevice -Status Error 无结果", "", "无需操作"));
            } else {
                out.push(mk("unknown_devices", 6, "设备管理器异常设备", "Any", Level::C, Status::Unknown, &format!("{} 个异常", names.len()), &format!("Get-PnpDevice -Status Error：{}", names.join("、")), "", "打开设备管理器查看黄色感叹号设备，右键安装厂商驱动"));
            }
        }
        Err(e) => out.push(mk("unknown_devices", 6, "设备管理器异常设备", "Any", Level::C, Status::Unknown, "", &format!("只读查询失败：{}", e), "", "打开设备管理器手动查看")),
    }
    out
}

// ───────────────────────── 7. 外部工具与服务依赖 ─────────────────────────

fn cat7(rules: &Rules) -> Vec<Item> {
    let mut out = Vec::new();

    // Git
    let git = app_path("git.exe")
        .or_else(|| {
            let p = program_files().join("Git").join("cmd").join("git.exe");
            if p.is_file() { Some(p) } else { None }
        })
        .or_else(|| find_in_path("git.exe"));
    match git {
        Some(p) => {
            let ver = file_version(&p).unwrap_or_default();
            let (status, action) = if ver.is_empty() { (Status::Installed, "已安装，无需操作") } else { latest_status(rules, "git", &ver, false) };
            out.push(mk("git", 7, "Git for Windows", "x64", Level::A, status, if ver.is_empty() { "已安装" } else { &ver }, &format!("{}", p.display()), &p.to_string_lossy(), action));
        }
        None => out.push(mk("git", 7, "Git for Windows", "x64", Level::A, Status::Missing, "", "App Paths、默认目录、PATH 均未找到 git.exe", "", "可通过官方 winget 源安装（A 级）")),
    }

    // 7-Zip
    let seven = app_path("7zFM.exe")
        .or_else(|| {
            let p = program_files().join("7-Zip").join("7z.exe");
            if p.is_file() { Some(p) } else { None }
        });
    match seven {
        Some(p) => {
            let ver = file_version(&p).unwrap_or_default();
            let (status, action) = if ver.is_empty() { (Status::Installed, "已安装，无需操作") } else { latest_status(rules, "7zip", &ver, false) };
            out.push(mk("7zip", 7, "7-Zip", "x64", Level::A, status, if ver.is_empty() { "已安装" } else { &ver }, &format!("{}", p.display()), &p.parent().map(|x| x.to_string_lossy().to_string()).unwrap_or_default(), action));
        }
        None => out.push(mk("7zip", 7, "7-Zip", "x64", Level::A, Status::Missing, "", "App Paths 与 C:\\Program Files\\7-Zip 均未找到", "", "可通过官方 winget 源安装（A 级）")),
    }

    // FFmpeg
    let ff = find_in_path("ffmpeg.exe").or_else(|| {
        let p = PathBuf::from("C:\\ffmpeg\\bin\\ffmpeg.exe");
        if p.is_file() { Some(p) } else { None }
    });
    match ff {
        Some(p) => out.push(mk("ffmpeg", 7, "FFmpeg", "x64", Level::A, Status::Installed, "已安装", &format!("PATH / 目录：{}", p.display()), &p.to_string_lossy(), "已安装，无需操作")),
        None => out.push(mk("ffmpeg", 7, "FFmpeg", "x64", Level::A, Status::Missing, "", "PATH 与 C:\\ffmpeg\\bin 均未找到 ffmpeg.exe", "", "可通过官方 winget 源安装（A 级）")),
    }

    // ImageMagick
    let magick = app_path("magick.exe").or_else(|| {
        let base = program_files();
        if let Ok(rd) = std::fs::read_dir(&base) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with("ImageMagick") && e.path().join("magick.exe").is_file() {
                    return Some(e.path().join("magick.exe"));
                }
            }
        }
        None
    });
    match magick {
        Some(p) => {
            let ver = file_version(&p).unwrap_or_default();
            let (status, action) = if ver.is_empty() { (Status::Installed, "已安装，无需操作") } else { latest_status(rules, "imagemagick", &ver, false) };
            out.push(mk("imagemagick", 7, "ImageMagick", "x64", Level::A, status, if ver.is_empty() { "已安装" } else { &ver }, &format!("{}", p.display()), &p.to_string_lossy(), action));
        }
        None => out.push(mk("imagemagick", 7, "ImageMagick", "x64", Level::A, Status::Missing, "", "App Paths 与 C:\\Program Files\\ImageMagick* 均未找到", "", "可通过官方 winget 源安装（A 级）")),
    }

    // curl（系统自带）
    let curl = system32().join("curl.exe");
    if curl.is_file() {
        let ver = file_version(&curl).unwrap_or_default();
        out.push(mk("curl", 7, "curl（系统自带）", "x64", Level::C, Status::Installed, if ver.is_empty() { "系统自带" } else { &ver }, &format!("{}", curl.display()), &curl.to_string_lossy(), "无需操作"));
    } else {
        out.push(mk("curl", 7, "curl（系统自带）", "x64", Level::C, Status::Missing, "", "System32\\curl.exe 不存在", "", "运行 Windows 更新或系统文件检查"));
    }

    // 数据库相关服务（只读）
    let svcs = subkeys(&hklm(), "SYSTEM\\CurrentControlSet\\Services");
    let hits: Vec<String> = svcs
        .into_iter()
        .filter(|s| {
            let l = s.to_lowercase();
            l.contains("mysql") || l.contains("postgresql") || l.contains("mssql") || l.contains("mongodb") || l.contains("redis") || l.starts_with("sqlserver")
        })
        .collect();
    if hits.is_empty() {
        out.push(mk("db_services", 7, "数据库相关后台服务（只读）", "Any", Level::C, Status::Unknown, "", "Services 下未发现 MySQL / PostgreSQL / SQL Server / MongoDB / Redis 服务项", "", "只读信息；不启停服务、不改启动类型"));
    } else {
        out.push(mk("db_services", 7, "数据库相关后台服务（只读）", "Any", Level::C, Status::Installed, &format!("{} 个服务", hits.len()), &format!("Services：{}", hits.join("、")), "", "只读信息；不启停服务、不改启动类型"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_version_handles_component_specific_formats() {
        assert!(live_version_older("git", "2.56.1.windows.1", "2.56.1.2"));
        assert!(!live_version_older("git", "2.56.1.windows.2", "2.56.1.2"));
        assert!(live_version_older("java_jre", "jdk-21.0.5.1", "25.0.5"));
        assert!(!live_version_older("java_jre", "jdk-25.0.5.1", "25.0.5"));
        assert!(live_version_older("vc2015_x64", "14.52.37025.0", "14.52.37029.0"));
        assert!(!live_version_older("dx9", "9.29.952.3111", "9.29.1974"));
        assert!(live_version_older("python3", "3.13.16", "3.16.0"));
    }

    #[test]
    fn apply_live_marks_source_and_flips_status() {
        let mut items = vec![mk("git", 7, "Git", "x64", Level::A, Status::Outdated, "2.56.1.windows.2", "", "", "旧文案")];
        let mut live = HashMap::new();
        live.insert("git".to_string(), LiveResult { latest: "2.56.1.2".into(), source: "live".into(), note: String::new() });
        apply_live(&mut items, &live);
        assert_eq!(items[0].latest, "2.56.1.2");
        assert_eq!(items[0].latest_source, "live");
        assert_eq!(items[0].status, Status::Installed);

        let mut items = vec![mk("python3", 2, "Python", "x64", Level::A, Status::Installed, "3.13.16", "", "", "已安装")];
        let mut live = HashMap::new();
        live.insert("python3".to_string(), LiveResult { latest: "3.16.0".into(), source: "live".into(), note: String::new() });
        apply_live(&mut items, &live);
        assert_eq!(items[0].status, Status::Outdated);
        assert_eq!(items[0].action, "版本较旧，可安装最新版覆盖升级");
    }

    #[test]
    fn version_older_compares_padded_components() {
        assert!(version_older("8.0.20", "8.0.34", false));
        assert!(!version_older("8.0.34", "8.0.34", false));
        assert!(!version_older("9.0.0", "8.0.34", false));
        assert!(!version_older("2.56.1.2", "2.56.1.2", false));
        assert!(!version_older("26.6.0.0", "26.6", false));
        assert!(version_older("22.23.2.0", "26.15.1", false));
        assert!(!version_older("7.1.2.39", "7.1.2.39", false));
        assert!(version_older("7.1.2.38", "7.1.2.39", false));
    }

    #[test]
    fn version_older_handles_python_file_version() {
        assert!(version_older("3.13.16150.1013", "3.15.3", true));
        assert!(!version_older("3.15.3150.1013", "3.15.3", true));
        assert!(!version_older("3.15", "3.15.3", true), "仅知主次版本时不误报");
        assert_eq!(python_display("3.13.16150.1013"), "3.13.16");
    }
}