//! 软件级诊断（v1.1）：只读解析选中 exe 的 PE 头、位数与导入表（普通导入 + 延迟导入），
//! 在 exe 所在目录与系统目录里查找依赖 DLL，列出未找到的依赖并尽量映射到七大类组件条目。
//! 不运行 exe、不改动任何文件。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct DiagImport {
    pub dll: String,
    pub status: String,
    pub tone: i32,
    pub detail: String,
    pub suggestion: String,
    /// 对应的组件 id（用于「查看组件」跳转），没有映射时为空
    pub item_id: String,
    pub can_open: bool,
}

#[derive(Clone, Debug)]
pub struct DiagResult {
    pub path: String,
    pub file_name: String,
    pub arch: String,
    pub bits: String,
    pub managed: bool,
    pub size_text: String,
    pub import_total: usize,
    pub found_count: usize,
    pub missing_count: usize,
    pub summary: String,
    pub imports: Vec<DiagImport>,
    pub top_advice: String,
}

struct Section {
    va: u32,
    vsize: u32,
    raw: u32,
    rsize: u32,
}

fn rd_u16(b: &[u8], off: usize) -> Option<u16> {
    b.get(off..off + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}
fn rd_u32(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn rva_to_off(sections: &[Section], rva: u32) -> Option<usize> {
    for s in sections {
        let span = s.vsize.max(s.rsize);
        if rva >= s.va && rva < s.va.saturating_add(span) {
            let delta = rva - s.va;
            if delta < s.rsize {
                return Some((s.raw + delta) as usize);
            }
        }
    }
    None
}

fn cstr_at(b: &[u8], off: usize, max: usize) -> Option<String> {
    let end = (off + max).min(b.len());
    let slice = b.get(off..end)?;
    let nul = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    if nul == 0 {
        return None;
    }
    Some(String::from_utf8_lossy(&slice[..nul]).to_string())
}

fn read_import_names(b: &[u8], dir_va: u32, dir_size: u32, delay: bool, sections: &[Section]) -> Vec<String> {
    let mut out = Vec::new();
    if dir_va == 0 || dir_size == 0 {
        return out;
    }
    let Some(mut off) = rva_to_off(sections, dir_va) else { return out };
    let ent = if delay { 32usize } else { 20usize };
    for _ in 0..512 {
        if off + ent > b.len() {
            break;
        }
        let (name_rva, attrs) = if delay {
            (rd_u32(b, off + 4).unwrap_or(0), rd_u32(b, off).unwrap_or(0))
        } else {
            (rd_u32(b, off + 12).unwrap_or(0), 1)
        };
        // 全空描述符结束
        let all_zero = (0..ent).all(|k| b.get(off + k).copied().unwrap_or(0) == 0);
        if all_zero {
            break;
        }
        if name_rva != 0 && (attrs & 1 != 0) {
            if let Some(noff) = rva_to_off(sections, name_rva) {
                if let Some(name) = cstr_at(b, noff, 260) {
                    if !name.is_empty() {
                        out.push(name);
                    }
                }
            }
        }
        off += ent;
    }
    out
}

/// 解析 PE：返回 (machine, 是否 .NET 托管, 导入 DLL 名称列表)
fn parse_pe(b: &[u8]) -> Result<(u16, bool, Vec<String>), String> {
    if b.len() < 0x40 || &b[0..2] != b"MZ" {
        return Err("不是有效的 Windows 可执行文件（缺少 MZ 头）".to_string());
    }
    let pe_off = rd_u32(b, 0x3C).ok_or("文件过短")? as usize;
    if b.get(pe_off..pe_off + 4) != Some(b"PE\0\0".as_slice()) {
        return Err("不是有效的 PE 可执行文件（缺少 PE 签名）".to_string());
    }
    let machine = rd_u16(b, pe_off + 4).ok_or("PE 头不完整")?;
    let nsec = rd_u16(b, pe_off + 6).ok_or("PE 头不完整")? as usize;
    let opt_size = rd_u16(b, pe_off + 20).ok_or("PE 头不完整")? as usize;
    let opt = pe_off + 24;
    if opt + opt_size > b.len() {
        return Err("PE 可选头不完整".to_string());
    }
    let magic = rd_u16(b, opt).ok_or("PE 可选头不完整")?;
    let (dd_off, num_off) = match magic {
        0x10b => (opt + 96, opt + 92),
        0x20b => (opt + 112, opt + 108),
        _ => return Err(format!("未知的 PE 可选头类型 0x{:X}", magic)),
    };
    let num_dirs = rd_u32(b, num_off).unwrap_or(0).min(16) as usize;
    let dir = |idx: usize| -> (u32, u32) {
        if idx >= num_dirs {
            return (0, 0);
        }
        let o = dd_off + idx * 8;
        (rd_u32(b, o).unwrap_or(0), rd_u32(b, o + 4).unwrap_or(0))
    };
    let sec_off = opt + opt_size;
    let mut sections = Vec::new();
    for i in 0..nsec {
        let o = sec_off + i * 40;
        if o + 40 > b.len() {
            break;
        }
        sections.push(Section {
            vsize: rd_u32(b, o + 8).unwrap_or(0),
            va: rd_u32(b, o + 12).unwrap_or(0),
            rsize: rd_u32(b, o + 16).unwrap_or(0),
            raw: rd_u32(b, o + 20).unwrap_or(0),
        });
    }
    let (clr_rva, clr_size) = dir(14);
    let managed = clr_rva != 0 && clr_size != 0;
    let mut names: Vec<String> = Vec::new();
    let (imp_rva, imp_size) = dir(1);
    names.extend(read_import_names(b, imp_rva, imp_size, false, &sections));
    let (dl_rva, dl_size) = dir(13);
    names.extend(read_import_names(b, dl_rva, dl_size, true, &sections));
    Ok((machine, managed, names))
}

fn arch_text(machine: u16) -> (&'static str, &'static str, bool) {
    match machine {
        0x14c => ("x86", "32 位", true),
        0x8664 => ("x64", "64 位", false),
        0xaa64 => ("ARM64", "64 位", false),
        _ => ("未知", "未知", false),
    }
}

/// 把依赖 DLL 映射到七大类组件（没有可靠对应时返回空）
pub fn map_component(dll: &str, x86: bool) -> Option<(&'static str, &'static str)> {
    let d = dll.to_lowercase();
    let vc = |id64: &'static str, id86: &'static str| Some((if x86 { id86 } else { id64 }, ""));
    if d == "vcruntime140.dll"
        || d == "vcruntime140_1.dll"
        || d == "msvcp140.dll"
        || d == "msvcp140_1.dll"
        || d == "msvcp140_2.dll"
        || d == "msvcp140_atomic_wait.dll"
        || d == "msvcp140_codecvt_ids.dll"
        || d == "concrt140.dll"
        || d == "vcamp140.dll"
        || d == "vccorlib140.dll"
        || d == "mfc140.dll"
        || d == "mfc140u.dll"
        || d == "mfc140chs.dll"
    {
        return vc("vc2015_x64", "vc2015_x86");
    }
    if d == "msvcr120.dll" || d == "msvcp120.dll" || d == "mfc120.dll" || d == "mfc120u.dll" {
        return vc("vc2013_x64", "vc2013_x86");
    }
    if d == "msvcr110.dll" || d == "msvcp110.dll" || d == "mfc110.dll" || d == "mfc110u.dll" {
        return vc("vc2012_x64", "vc2012_x86");
    }
    if d == "msvcr100.dll" || d == "msvcp100.dll" || d == "mfc100.dll" || d == "mfc100u.dll" {
        return vc("vc2010_x64", "vc2010_x86");
    }
    if d == "msvcr90.dll" || d == "msvcp90.dll" || d == "mfc90.dll" || d == "mfc90u.dll" {
        return vc("vc2008_x64", "vc2008_x86");
    }
    if d == "msvcr80.dll" || d == "msvcp80.dll" || d == "mfc80.dll" || d == "mfc80u.dll" {
        return vc("vc2005_x64", "vc2005_x86");
    }
    if d == "msvbvm60.dll" {
        return Some(("vb6_runtime", ""));
    }
    if d == "mscomctl.ocx" || d == "msinet.ocx" || d == "comctl32.ocx" || d == "richtx32.ocx" {
        return Some(("mscomctl_ocx", ""));
    }
    if d == "mscoree.dll" || d == "mscorwks.dll" || d == "clr.dll" || d == "mscorlib.dll" {
        return Some(("netfx48", "需 .NET Framework（具体版本看程序要求，通常 4.8 可覆盖 4.x）"));
    }
    if d == "hostfxr.dll" || d == "hostpolicy.dll" || d == "coreclr.dll" || d == "system.runtime.dll" {
        return Some(("", "需要对应版本的 .NET Runtime；框架依赖型程序需安装对应 .NET Desktop Runtime，自带运行时（self-contained）时应与 exe 同目录"));
    }
    if d == "webview2loader.dll" || d == "microsoft.web.webview2.core.dll" {
        return Some(("webview2", "程序使用 WebView2，可安装 Microsoft Edge WebView2 Runtime"));
    }
    if d.starts_with("d3dx9_") || d == "d3dcompiler_43.dll" || d == "xinput1_3.dll" {
        return Some(("dx9", "旧版 DirectX 9 组件，可安装 DirectX 9.0c End-User Runtime"));
    }
    if d == "xnaframework.dll" || d == "xnatypes.dll" || d == "microsoft.xna.framework.dll" || d == "microsoft.xna.framework.game.dll" {
        return Some(("xna40", "XNA 游戏依赖，可安装 XNA Framework 4.0"));
    }
    if d == "openal32.dll" || d == "wrap_oal.dll" {
        return Some(("openal", "可安装 OpenAL 运行时"));
    }
    if d.starts_with("qt5") || d.starts_with("qt6") {
        return Some(("qt_runtime", "Qt 运行库通常随程序自带，应位于 exe 同目录或 plugins 目录"));
    }
    if d == "libcef.dll" || d == "cef_binary.dll" || d == "electron.dll" {
        return Some(("electron_runtime", "Electron/CEF 内核通常随程序自带，缺失时建议重新安装或修复该软件"));
    }
    if d.starts_with("python3") && d.ends_with(".dll") {
        return Some(("python3", "Python 嵌入运行库，通常随程序自带；也可安装 Python 3"));
    }
    if d == "libmysql.dll" || d == "mysqlclient.dll" {
        return Some(("mysql_client", "需要 MySQL 客户端库（通常随程序自带，或由 MySQL 安装提供）"));
    }
    if d == "libpq.dll" {
        return Some(("pg_client", "需要 PostgreSQL 客户端库（通常随程序自带，或由 PostgreSQL 安装提供）"));
    }
    if d.starts_with("cudart64_") || d.starts_with("cublas64_") || d.starts_with("cudart32_") {
        return Some(("cuda_toolkit", "CUDA 运行库随 CUDA Toolkit 或显卡计算软件提供"));
    }
    if d.starts_with("cudnn") && d.ends_with(".dll") {
        return Some(("cudnn", "cuDNN 需与 CUDA 版本匹配，由 cuDNN 安装包提供"));
    }
    if d.starts_with("gstreamer") || d.starts_with("gst") && d.ends_with(".dll") {
        return Some(("gstreamer", "GStreamer 运行库，通常随程序自带或需安装 GStreamer"));
    }
    if d == "libgcc_s_seh-1.dll" || d == "libgcc_s_dw2-1.dll" || d == "libstdc++-6.dll" || d == "libwinpthread-1.dll" {
        return Some(("", "MinGW/GCC 运行库，通常应与 exe 放在同一目录（随程序自带），不是 Windows 系统组件"));
    }
    None
}

enum Resolved {
    Local(PathBuf),
    System(PathBuf),
    ApiSet,
    WrongBit(PathBuf),
    Missing,
}

fn resolve_dll(exe_dir: &Path, dll: &str, x86: bool) -> Resolved {
    let d = dll.to_lowercase();
    if d.starts_with("api-ms-win-") || d.starts_with("ext-ms-win-") {
        return Resolved::ApiSet;
    }
    let local = exe_dir.join(dll);
    if local.is_file() {
        return Resolved::Local(local);
    }
    let (preferred, other) = if x86 { (crate::util::syswow64(), crate::util::system32()) } else { (crate::util::system32(), crate::util::syswow64()) };
    let p = preferred.join(dll);
    if p.is_file() {
        return Resolved::System(p);
    }
    let o = other.join(dll);
    if o.is_file() {
        return Resolved::WrongBit(o);
    }
    Resolved::Missing
}

/// 分析一个 exe / dll 文件的依赖（纯只读）
pub fn analyze(path: &Path) -> Result<DiagResult, String> {
    if !path.is_file() {
        return Err("文件不存在或不是文件".to_string());
    }
    let name_lower = path.file_name().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !(name_lower.ends_with(".exe") || name_lower.ends_with(".dll")) {
        return Err("请选择 .exe 或 .dll 文件（例如打不开的软件主程序）".to_string());
    }
    let md = std::fs::metadata(path).map_err(|e| format!("读取文件信息失败：{}", e))?;
    if md.len() > 300 * 1024 * 1024 {
        return Err("文件超过 300 MB，跳过解析（通常不是普通桌面程序）".to_string());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("读取文件失败：{}", e))?;
    let (machine, managed, raw_names) = parse_pe(&bytes)?;
    let (arch, bits, x86) = arch_text(machine);
    let exe_dir = path.parent().unwrap_or_else(|| Path::new("."));
    // 去重（保持首次出现顺序，不区分大小写）
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for n in raw_names {
        let k = n.to_lowercase();
        seen.entry(k).or_insert(n);
    }
    let mut rows: Vec<DiagImport> = Vec::new();
    let mut found_count = 0usize;
    let mut missing_count = 0usize;
    for dll in seen.values() {
        let resolved = resolve_dll(exe_dir, dll, x86);
        let map = map_component(dll, x86);
        let (status, tone, detail, found) = match &resolved {
            Resolved::Local(p) => ("已找到", 0, format!("随程序目录：{}", p.display()), true),
            Resolved::System(p) => ("已找到", 0, format!("系统目录：{}", p.display()), true),
            Resolved::ApiSet => ("系统 API", 0, "Windows API 集（由系统按需解析，不是独立文件）".to_string(), true),
            Resolved::WrongBit(p) => ("位数不符", 1, format!("只在另一位数系统目录找到：{}，当前程序为{}，加载器可能找不到", p.display(), bits), false),
            Resolved::Missing => ("未找到", 1, "exe 同目录与系统目录均未找到（可在本机搜索同名 DLL 确认是否随软件放在子目录）".to_string(), false),
        };
        if found {
            found_count += 1;
        } else {
            missing_count += 1;
        }
        let suggestion = if found {
            "—".to_string()
        } else if let Some((_, tip)) = map {
            if tip.is_empty() {
                "建议补装对应运行库（见右侧组件）".to_string()
            } else {
                tip.to_string()
            }
        } else {
            "可能是软件自带或第三方 DLL：确认它是否应放在 exe 同目录，必要时重新安装该软件".to_string()
        };
        rows.push(DiagImport {
            dll: dll.clone(),
            status: status.into(),
            tone,
            detail,
            suggestion,
            item_id: map.map(|(id, _)| id.to_string()).unwrap_or_default(),
            can_open: map.map(|(id, _)| !id.is_empty()).unwrap_or(false),
        });
    }
    // 未找到的排前面，其余按名称排序
    rows.sort_by(|a, b| b.tone.cmp(&a.tone).then_with(|| a.dll.to_lowercase().cmp(&b.dll.to_lowercase())));

    let summary = if seen.is_empty() {
        format!("共解析到 0 个导入依赖{}", if managed { "（.NET 托管程序，依赖主要来自 .NET 运行时与程序自带 DLL）" } else { "" })
    } else {
        format!("共解析到 {} 个导入依赖：找到 {} 个，未找到 {} 个", seen.len(), found_count, missing_count)
    };
    let top_advice = if missing_count == 0 {
        if managed {
            "该程序是 .NET 托管程序，当前解析到的本机 DLL 依赖均能找到。若仍打不开，优先检查对应 .NET 版本是否已安装、是否 32/64 位匹配，或程序自身配置文件/权限问题。".to_string()
        } else {
            "导入表里的依赖在本机都能找到（同目录或系统目录）。若程序仍打不开，问题可能在程序内部 DLL 的延迟加载、配置文件、权限，或依赖表外的组件（如 .NET/WebView2 运行时）。".to_string()
        }
    } else if managed {
        format!("有 {} 个导入依赖未找到；该程序是 .NET 托管程序，请结合下方缺失项与 .NET 运行时版本检查。", missing_count)
    } else {
        format!("有 {} 个导入依赖未找到，可能是缺少对应的运行库或程序自带 DLL 不完整；先看下方「未找到 / 位数不符」项。", missing_count)
    };

    let size_text = if md.len() >= 1048576 {
        format!("{:.1} MB", md.len() as f64 / 1048576.0)
    } else {
        format!("{:.0} KB", md.len() as f64 / 1024.0)
    };
    Ok(DiagResult {
        path: path.to_string_lossy().to_string(),
        file_name: path.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default(),
        arch: arch.to_string(),
        bits: bits.to_string(),
        managed,
        size_text,
        import_total: seen.len(),
        found_count,
        missing_count,
        summary,
        imports: rows,
        top_advice,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_covers_runtime_dlls() {
        assert_eq!(map_component("VCRUNTIME140.dll", false).unwrap().0, "vc2015_x64");
        assert_eq!(map_component("msvcp140.dll", true).unwrap().0, "vc2015_x86");
        assert_eq!(map_component("MSVCR120.dll", false).unwrap().0, "vc2013_x64");
        assert_eq!(map_component("msvbvm60.dll", true).unwrap().0, "vb6_runtime");
        assert_eq!(map_component("d3dx9_43.dll", false).unwrap().0, "dx9");
        assert_eq!(map_component("WebView2Loader.dll", false).unwrap().0, "webview2");
        assert_eq!(map_component("hostfxr.dll", false).unwrap().0, "");
        assert!(map_component("unknown_thing_xyz.dll", false).is_none());
    }

    #[test]
    fn analyze_own_test_binary_and_bad_input() {
        let exe = std::env::current_exe().unwrap();
        let r = analyze(&exe).expect("解析自身测试程序");
        assert!(r.arch == "x64" || r.arch == "x86" || r.arch == "ARM64", "arch={}", r.arch);
        assert!(r.import_total > 0, "测试程序应有导入依赖");
        assert!(r.imports.iter().any(|i| i.dll.to_lowercase().contains("kernel32")), "应包含 kernel32 导入");
        // 非 PE 文件应报错
        let tmp = std::env::temp_dir().join(format!("rea-diag-test-{}.exe", std::process::id()));
        std::fs::write(&tmp, b"not a pe file").unwrap();
        assert!(analyze(&tmp).is_err());
        let _ = std::fs::remove_file(&tmp);
        assert!(analyze(&std::env::temp_dir().join("rea-not-exists.exe")).is_err());
    }
}