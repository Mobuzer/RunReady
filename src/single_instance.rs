//! 单实例保护：同一 Windows 会话里只允许运行一个 RunReady 窗口。
//! 重复双击时不再创建第二个窗口，而是把已有窗口还原并切到前台。

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::System::Threading::{AttachThreadInput, CreateMutexW, GetCurrentThreadId};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, FindWindowW, GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
    SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
};

pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn focus_existing_window() {
    // 第一次启动时窗口可能还在初始化，给它一点时间出现，避免第二次双击没有任何反馈。
    for _ in 0..25 {
        let title = wide("RunReady");
        let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
        if !hwnd.is_null() {
            unsafe {
                let foreground = GetForegroundWindow();
                let fg_tid = GetWindowThreadProcessId(foreground, std::ptr::null_mut());
                let cur_tid = GetCurrentThreadId();
                let attached = fg_tid != 0
                    && fg_tid != cur_tid
                    && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                } else {
                    ShowWindow(hwnd, SW_SHOW);
                }
                BringWindowToTop(hwnd);
                SetForegroundWindow(hwnd);
                if attached {
                    AttachThreadInput(cur_tid, fg_tid, 0);
                }
            }
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// 取得单实例锁；已有实例运行时返回 None（并已尝试激活原窗口）。
pub fn acquire() -> Option<InstanceGuard> {
    let name = wide("Local\\RunReady_SingleInstance");
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        // 锁创建失败时不必阻止用户使用程序
        return Some(InstanceGuard(handle));
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe { CloseHandle(handle) };
        focus_existing_window();
        return None;
    }
    Some(InstanceGuard(handle))
}