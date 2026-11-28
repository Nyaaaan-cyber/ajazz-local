//! Windows glue: named mutexes, autostart (HKCU Run key) and the background watcher.


use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

use crate::protocol::{self, Keyboard};

const APP_NAME: &str = "AjazzLocal";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

struct Mutex(HANDLE);
unsafe impl Send for Mutex {}
unsafe impl Sync for Mutex {}

fn hid_mutex() -> HANDLE {
    static M: std::sync::OnceLock<Mutex> = std::sync::OnceLock::new();
    M.get_or_init(|| Mutex(unsafe { CreateMutexW(std::ptr::null(), 0, wide("Local\\AjazzLocalHID").as_ptr()) }))
        .0
}

/// Run `f` with exclusive access to the keyboard (shared between the GUI and the watcher).
pub fn with_keyboard<T>(f: impl FnOnce(&Keyboard) -> protocol::Result<T>) -> protocol::Result<T> {
    let m = hid_mutex();
    unsafe { WaitForSingleObject(m, 15_000) };
    let r = Keyboard::open().and_then(|kb| f(&kb));
    unsafe { ReleaseMutex(m) };
    r
}

fn exe_path() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
}

fn autostart_command() -> String {
    format!("\"{}\" --tray", exe_path())
}

pub fn autostart_enabled() -> bool {
    let run = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    run.open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(APP_NAME))
        // enabled if registered for any copy of the app that still exists
        .map(|v| v.split('"').nth(1).is_some_and(|exe| std::path::Path::new(exe).exists()))
        .unwrap_or(false)
}

pub fn set_autostart(on: bool) -> std::io::Result<()> {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    let key = hkcu.open_subkey_with_flags(RUN_KEY, winreg::enums::KEY_SET_VALUE)?;
    if on {
        key.set_value(APP_NAME, &autostart_command())
    } else {
        match key.delete_value(APP_NAME) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// Ensure only one configurator window runs. If one is already open, bring it to the front and
/// return false (the caller should exit).
pub fn claim_gui_instance() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE};
    let handle = unsafe { CreateMutexW(std::ptr::null(), 1, wide("Local\\AjazzLocalGUI").as_ptr()) };
    if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
        std::mem::forget(Mutex(handle)); // held for the lifetime of the process
        return true;
    }
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide("Ajazz Local").as_ptr());
        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
    false
}

/// Make sure the tray process is running (it exits immediately if one already is).
pub fn start_tray() {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new(exe_path()).arg("--tray").creation_flags(0x0000_0008).spawn();
}
