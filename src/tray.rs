//! Windows 系统托盘图标（Shell_NotifyIconW）：
//! - 独立消息线程创建隐藏窗口并注册托盘图标，不阻塞 Slint 界面线程；
//! - 左键双击托盘图标：显示并还原主窗口；右键：弹出「显示主窗口 / 退出程序」菜单；
//! - 关闭主窗口时隐藏到托盘并弹一次气泡提示；右键菜单「退出程序」才真正结束进程。
//! - 监听 TaskbarCreated：资源管理器重启后自动重新添加图标。

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongPtrW, LoadIconW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow,
    SetWindowLongPtrW, TrackPopupMenu, TranslateMessage, GWLP_USERDATA, IDI_APPLICATION, MF_STRING,
    MSG, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_CONTEXTMENU,
    WM_DESTROY, WM_LBUTTONDBLCLK, WM_NULL, WM_RBUTTONUP, WNDCLASSEXW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{HICON, HMENU};

const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const WM_TRAY_NOTIFY_MIN: u32 = WM_APP + 2;
const TRAY_ICON_ID: u32 = 1;

const CMD_SHOW: u32 = 1001;
const CMD_EXIT: u32 = 1002;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    Show,
    Quit,
}

#[derive(Clone)]
pub struct Tray {
    hwnd: Arc<Mutex<isize>>,
}

impl Tray {
    /// 关闭窗口最小化到托盘时弹出一次气泡提示（不抢焦点）
    pub fn notify_minimized(&self) {
        let h = *self.hwnd.lock().unwrap();
        if h != 0 {
            unsafe {
                PostMessageW(h as HWND, WM_TRAY_NOTIFY_MIN, 0, 0);
            }
        }
    }

    /// 请求托盘线程移除图标并退出
    pub fn close(&self) {
        let h = *self.hwnd.lock().unwrap();
        if h != 0 {
            unsafe {
                PostMessageW(h as HWND, WM_CLOSE, 0, 0);
            }
        }
    }
}

struct Ctx {
    tx: Sender<TrayEvent>,
    icon: HICON,
    taskbar_msg: u32,
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_wide(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(dst.len().saturating_sub(1)).collect();
    for (i, c) in w.iter().enumerate() {
        dst[i] = *c;
    }
}

unsafe fn make_nid(hwnd: HWND, icon: HICON) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ICON_ID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY_CALLBACK;
    nid.hIcon = icon;
    copy_wide(&mut nid.szTip, "运行环境集成助手");
    nid
}

unsafe fn add_icon(hwnd: HWND, icon: HICON) {
    let nid = make_nid(hwnd, icon);
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn remove_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ICON_ID;
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn show_balloon(hwnd: HWND, icon: HICON) {
    let mut nid = make_nid(hwnd, icon);
    nid.uFlags = NIF_INFO;
    copy_wide(&mut nid.szInfoTitle, "运行环境集成助手");
    copy_wide(&mut nid.szInfo, "已最小化到系统托盘，双击托盘图标可重新打开；右键图标选择「退出程序」可完全退出。");
    nid.dwInfoFlags = 0x1; // NIIF_INFO
    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn show_menu(hwnd: HWND, ctx: &Ctx) {
    let menu: HMENU = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let show = to_wide("显示主窗口");
    let exit = to_wide("退出程序");
    AppendMenuW(menu, MF_STRING, CMD_SHOW as usize, show.as_ptr());
    AppendMenuW(menu, MF_STRING, CMD_EXIT as usize, exit.as_ptr());
    let mut pt = POINT { x: 0, y: 0 };
    let _ = GetCursorPos(&mut pt);
    // 先置前台，点击菜单外部时才能正常收起
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        hwnd,
        std::ptr::null(),
    );
    let _ = PostMessageW(hwnd, WM_NULL, 0, 0);
    let _ = DestroyMenu(menu);
    match cmd as u32 {
        CMD_SHOW => {
            let _ = ctx.tx.send(TrayEvent::Show);
        }
        CMD_EXIT => {
            let _ = ctx.tx.send(TrayEvent::Quit);
        }
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Ctx;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ctx = &*ptr;
    if msg == WM_TRAY_CALLBACK {
        let mouse = (lparam & 0xFFFF) as u32;
        match mouse {
            WM_LBUTTONDBLCLK => {
                let _ = ctx.tx.send(TrayEvent::Show);
            }
            WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd, ctx),
            _ => {}
        }
        return 0;
    }
    if msg == WM_TRAY_NOTIFY_MIN {
        show_balloon(hwnd, ctx.icon);
        return 0;
    }
    if msg == WM_COMMAND {
        let id = (wparam & 0xFFFF) as u32;
        match id {
            CMD_SHOW => {
                let _ = ctx.tx.send(TrayEvent::Show);
            }
            CMD_EXIT => {
                let _ = ctx.tx.send(TrayEvent::Quit);
            }
            _ => {}
        }
        return 0;
    }
    if ctx.taskbar_msg != 0 && msg == ctx.taskbar_msg {
        add_icon(hwnd, ctx.icon);
        return 0;
    }
    match msg {
        WM_CLOSE => {
            remove_icon(hwnd);
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn spawn() -> (Tray, Receiver<TrayEvent>) {
    let (tx, rx) = mpsc::channel::<TrayEvent>();
    let hwnd_slot: Arc<Mutex<isize>> = Arc::new(Mutex::new(0));
    let slot = hwnd_slot.clone();
    std::thread::Builder::new()
        .name("rea-tray".to_string())
        .spawn(move || unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let class_name = to_wide("ReaTrayWindow");
            let win_title = to_wide("运行环境集成助手");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                win_title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                crate::log_line(&crate::resolve_root(), "[tray] 创建托盘隐藏窗口失败");
                return;
            }
            // 优先用 exe 内嵌的程序图标（RT_GROUP_ICON id=1），调试版没有资源则退回系统默认图标
            let mut icon = LoadIconW(hinst, 1 as *const u16);
            if icon.is_null() {
                icon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
            }
            let taskbar_msg = RegisterWindowMessageW(to_wide("TaskbarCreated").as_ptr());
            let ctx = Box::new(Ctx { tx, icon, taskbar_msg });
            let ctx_ptr = Box::into_raw(ctx);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr as isize);
            *slot.lock().unwrap() = hwnd as isize;
            add_icon(hwnd, icon);
            crate::log_line(&crate::resolve_root(), "[tray] 托盘图标已创建（双击显示主窗口，右键可退出）");

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            *slot.lock().unwrap() = 0;
            drop(Box::from_raw(ctx_ptr));
        })
        .ok();
    (Tray { hwnd: hwnd_slot }, rx)
}