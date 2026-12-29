//! Windows 原生文件拖入支持。
//!
//! Slint 1.19 的 DropArea 在 winit 后端上收不到资源管理器拖入的外部文件
//! （winit 会产生 WindowEvent::DroppedFile，但 Slint 后端没有接）。
//! 因此这里直接对主窗口 HWND 调用 DragAcceptFiles + 子类化 WndProc，
//! 捕获 WM_DROPFILES 后取出第一个被拖入的文件路径，交给上层回调。

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, SetWindowLongPtrW, GWLP_WNDPROC, WM_DROPFILES,
};

type WndProcFn = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;
type DropCallback = Box<dyn Fn(String) + Send>;

static OLD_PROC: AtomicIsize = AtomicIsize::new(0);
static ON_DROP: OnceLock<Mutex<Option<DropCallback>>> = OnceLock::new();

unsafe extern "system" fn drop_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_DROPFILES {
        let hdrop = wparam as *mut core::ffi::c_void;
        let len = DragQueryFileW(hdrop, 0, std::ptr::null_mut(), 0);
        if len > 0 {
            let mut buf = vec![0u16; len as usize + 1];
            let n = DragQueryFileW(hdrop, 0, buf.as_mut_ptr(), len + 1);
            if n > 0 {
                let path = String::from_utf16_lossy(&buf[..n as usize]);
                if let Some(m) = ON_DROP.get() {
                    if let Ok(g) = m.lock() {
                        if let Some(cb) = g.as_ref() {
                            cb(path);
                        }
                    }
                }
            }
        }
        DragFinish(hdrop);
        return 0;
    }
    let old = OLD_PROC.load(Ordering::SeqCst);
    if old != 0 {
        let f: WndProcFn = std::mem::transmute(old);
        CallWindowProcW(Some(f), hwnd, msg, wparam, lparam)
    } else {
        0
    }
}

/// 让指定 HWND 接受资源管理器拖入的文件，并在文件落下时回调其完整路径。
/// 返回 false 表示子类化失败（不影响其他功能，只是不能拖入）。
pub fn install_file_drop(hwnd_raw: isize, cb: impl Fn(String) + Send + 'static) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    let hwnd = hwnd_raw as HWND;
    let _ = ON_DROP.set(Mutex::new(Some(Box::new(cb))));
    unsafe {
        let old = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, drop_proc as *const () as usize as isize);
        if old == 0 {
            return false;
        }
        OLD_PROC.store(old, Ordering::SeqCst);
        DragAcceptFiles(hwnd, 1);
    }
    true
}

/// 调试用：给窗口投递一条真实的 WM_DROPFILES 消息（与资源管理器拖入落下后系统
/// 发给窗口的消息完全一致），用于在无法人工鼠标拖拽的环境里验证整条链路。
/// 注意：HDROP 内存由窗口过程在 DragFinish 时释放；投递失败时这里自行释放。
pub fn simulate_drop(hwnd_raw: isize, path: &str) -> bool {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

    if hwnd_raw == 0 {
        return false;
    }
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let header = 20usize; // DROPFILES: DWORD pFiles + POINT pt + BOOL fNC + BOOL fWide
    let bytes = header + wide.len() * 2;
    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes);
        if hmem.is_null() {
            return false;
        }
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            GlobalFree(hmem);
            return false;
        }
        *(ptr as *mut u32) = header as u32;
        *(ptr.add(16) as *mut i32) = 1; // fWide = TRUE
        std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr.add(header), wide.len() * 2);
        GlobalUnlock(hmem);
        let ok = PostMessageW(hwnd_raw as HWND, WM_DROPFILES, hmem as usize, 0) != 0;
        if !ok {
            GlobalFree(hmem);
        }
        ok
    }
}