//! Lightweight tray process: tray icon + menu, and the auto-restore watcher.
//! No GUI toolkit or graphics context. It sleeps in a Win32 message loop and only wakes up for
//! device-change notifications, tray clicks and a slow safety timer.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::profile;
use crate::protocol;
use crate::system;

const WM_TRAY: u32 = WM_APP + 1;
const WM_NOTIFY_USER: u32 = WM_APP + 2;
const TIMER_CHECK: usize = 1; // short debounce after a device change
const TIMER_POLL: usize = 2; // slow safety net in case a notification is missed
const ID_OPEN: usize = 1;
const ID_APPLY: usize = 2;
const ID_AUTOSTART: usize = 3;
const ID_QUIT: usize = 4;
// {4D1E55B2-F16F-11CF-88CB-001111000030}
const GUID_DEVINTERFACE_HID: windows_sys::core::GUID = windows_sys::core::GUID {
    data1: 0x4D1E55B2, data2: 0xF16F, data3: 0x11CF, data4: [0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30],
};

static PRESENT: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static mut TASKBAR_CREATED: u32 = 0;
static mut HWND_MAIN: HWND = std::ptr::null_mut();
static NOTE: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn copy_wide(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

fn make_icon() -> HICON {
    let size = 32;
    let mut px = crate::icon::rgba(size);
    let mut and_mask = Vec::with_capacity((size * size) as usize);
    for p in px.chunks_exact_mut(4) {
        and_mask.push(p[3].wrapping_sub(u8::MAX));
        p.swap(0, 2); // RGBA -> BGRA
    }
    unsafe { CreateIcon(std::ptr::null_mut(), size as i32, size as i32, 1, 32, and_mask.as_ptr(), px.as_ptr()) }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid
}

fn add_icon(hwnd: HWND) {
    let mut nid = icon_data(hwnd);
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = make_icon();
    copy_wide(&mut nid.szTip, "Ajazz Local — AK820 MAX");
    unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
}

/// Small Windows notification from the tray icon (posted to the UI thread).
fn notify(title: &str, msg: &str) {
    *NOTE.lock().unwrap() = Some((title.into(), msg.into()));
    unsafe { PostMessageW(HWND_MAIN, WM_NOTIFY_USER, 0, 0) };
}

fn show_note(hwnd: HWND) {
    if let Some((title, msg)) = NOTE.lock().unwrap().take() {
        let mut nid = icon_data(hwnd);
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_INFO;
        copy_wide(&mut nid.szInfoTitle, &title);
        copy_wide(&mut nid.szInfo, &msg);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    }
}

/// Check whether the keyboard is present; when it (re)appears, push the saved profile to it.
fn check(apply_anyway: bool) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    thread::spawn(move || {
        let now = hidapi::HidApi::new().map(|a| protocol::is_present(&a)).unwrap_or(false);
        let was = PRESENT.swap(now, Ordering::SeqCst);
        if now && (!was || apply_anyway) {
            if let Some(p) = profile::load() {
                // After a plug-in the keyboard boots and calibrates its sensors; don't push a burst of writes
                // at it until it answers a tiny device-info request (retried gently for up to ~20 s).
                if !apply_anyway {
                    thread::sleep(Duration::from_secs(2));
                    let ready = (0..20).any(|i| {
                        if i > 0 {
                            thread::sleep(Duration::from_secs(1));
                        }
                        system::with_keyboard(|_kb| Ok(())).is_ok()
                    });
                    if !ready {
                        profile::log("keyboard connected but not answering yet; will retry");
                        PRESENT.store(false, Ordering::SeqCst); // the 60 s safety timer tries again
                        BUSY.store(false, Ordering::SeqCst);
                        return;
                    }
                }
                let mut ok = false;
                for attempt in 1..=3 {
                    match system::with_keyboard(|kb| profile::sync(&p, kb, true)) {
                        Ok(fixed) => {
                            let what = if apply_anyway { "apply" } else { "keyboard connected" };
                            if fixed.is_empty() {
                                profile::log(&format!("{what}: profile re-applied (nothing had drifted)"));
                                if apply_anyway {
                                    notify("Ajazz Local", "Keyboard already matches your profile.");
                                }
                            } else {
                                profile::log(&format!("{what}: restored {}", fixed.join(", ")));
                                notify("Settings restored", &format!("Put back your {}.", fixed.join(", ")));
                            }
                            ok = true;
                            break;
                        }
                        Err(e) => {
                            profile::log(&format!("sync attempt {attempt} failed: {e}"));
                            thread::sleep(Duration::from_secs(3));
                        }
                    }
                }
                if !ok {
                    PRESENT.store(false, Ordering::SeqCst); // retry on the next safety-timer tick
                }
            }
        } else if was && !now {
            profile::log("keyboard disconnected");
        }
        BUSY.store(false, Ordering::SeqCst);
    });
}

fn open_gui() {
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide("Ajazz Local").as_ptr());
        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
            return;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).spawn();
    }
}

fn show_menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, ID_OPEN, wide("Open Ajazz Local").as_ptr());
        AppendMenuW(menu, MF_STRING, ID_APPLY, wide("Apply profile now").as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        let auto = if system::autostart_enabled() { MF_CHECKED } else { MF_UNCHECKED };
        AppendMenuW(menu, MF_STRING | auto, ID_AUTOSTART, wide("Start with Windows").as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, ID_QUIT, wide("Quit").as_ptr());
        SetMenuDefaultItem(menu, ID_OPEN as u32, 0);
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd); // required so the menu closes when clicking elsewhere
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd,
                                 std::ptr::null()) as usize;
        DestroyMenu(menu);
        match cmd {
            ID_OPEN => open_gui(),
            ID_APPLY => check(true),
            ID_AUTOSTART => {
                let on = !system::autostart_enabled();
                if system::set_autostart(on).is_ok() {
                    profile::log(if on { "autostart enabled from tray" } else { "autostart disabled from tray" });
                }
            }
            ID_QUIT => {
                DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TRAY => {
                match (lp & 0xFFFF) as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => open_gui(),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                    _ => {}
                }
                0
            }
            WM_NOTIFY_USER => {
                show_note(hwnd);
                0
            }
            WM_DEVICECHANGE => {
                if wp == DBT_DEVICEARRIVAL as usize || wp == DBT_DEVICEREMOVECOMPLETE as usize {
                    SetTimer(hwnd, TIMER_CHECK, 2000, None); // let the keyboard finish booting / settle
                }
                1
            }
            WM_TIMER => {
                if wp == TIMER_CHECK {
                    KillTimer(hwnd, TIMER_CHECK);
                }
                check(false);
                0
            }
            WM_DESTROY => {
                let nid = icon_data(hwnd);
                Shell_NotifyIconW(NIM_DELETE, &nid);
                profile::log("tray stopped");
                PostQuitMessage(0);
                0
            }
            m if m == TASKBAR_CREATED && m != 0 => {
                add_icon(hwnd); // Explorer restarted: put the icon back
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

pub fn run() {
    let _single = unsafe { CreateMutexW(std::ptr::null(), 1, wide("Local\\AjazzLocalDaemon").as_ptr()) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return; // tray already running
    }
    profile::log("tray started");
    unsafe {
        TASKBAR_CREATED = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        let hinst = GetModuleHandleW(std::ptr::null());
        let class = wide("AjazzLocalTray");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide("Ajazz Local tray").as_ptr(), 0, 0, 0, 0, 0,
                                   std::ptr::null_mut(), std::ptr::null_mut(), hinst, std::ptr::null());
        HWND_MAIN = hwnd;
        add_icon(hwnd);
        // wake up only when HID devices come and go
        let mut filter: DEV_BROADCAST_DEVICEINTERFACE_W = std::mem::zeroed();
        filter.dbcc_size = std::mem::size_of::<DEV_BROADCAST_DEVICEINTERFACE_W>() as u32;
        filter.dbcc_devicetype = DBT_DEVTYP_DEVICEINTERFACE;
        filter.dbcc_classguid = GUID_DEVINTERFACE_HID;
        RegisterDeviceNotificationW(hwnd as _, &filter as *const _ as *const _, DEVICE_NOTIFY_WINDOW_HANDLE);
        SetTimer(hwnd, TIMER_CHECK, 1500, None); // initial check shortly after start
        SetTimer(hwnd, TIMER_POLL, 60_000, None);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
