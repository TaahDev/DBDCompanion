//! Small Win32 helpers of the app itself (single instance, console, main window show/hide).
//! Everything window-overlay related lives in the `overlay-win` crate.

#![allow(unsafe_code)]

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsIconic, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
};
use windows::core::HSTRING;

/// Holds the named mutex of the running instance; released on drop.
pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by CreateMutexW and is closed exactly once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub enum Instance {
    /// We are the first instance for this data directory.
    First(InstanceGuard),
    /// Another instance with the same name is already running.
    AlreadyRunning,
}

/// Single-instance guard: a named mutex whose name contains `key` (the app derives it from the
/// data directory so a test instance with `DBD_OVERLAYS_DATA_DIR` does not collide with the
/// user's real one).
pub fn acquire_instance(key: &str) -> Instance {
    let name = HSTRING::from(format!("Local\\DBDOverlays-{key}"));
    // SAFETY: plain call with a valid, NUL-terminated name; the handle is owned by the guard.
    unsafe {
        match CreateMutexW(None, false, &name) {
            Ok(h) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = CloseHandle(h);
                    Instance::AlreadyRunning
                } else {
                    Instance::First(InstanceGuard(h))
                }
            }
            // cannot decide -> do not block the start
            Err(e) => {
                log::warn!("single-instance mutex failed: {e}");
                Instance::First(InstanceGuard(HANDLE::default()))
            }
        }
    }
}

/// Brings the main window of the running instance to the front (by its exact title).
/// Returns `false` if no such window was found.
pub fn raise_window_by_title(title: &str) -> bool {
    let title = HSTRING::from(title);
    // SAFETY: plain window queries/commands with valid arguments.
    unsafe {
        let Ok(h) = FindWindowW(None, &title) else { return false };
        if h.0.is_null() {
            return false;
        }
        show_window(h.0 as isize);
        true
    }
}

/// Shows (and restores if minimized) a window and puts it in the foreground.
pub fn show_window(raw: isize) {
    let h = HWND(raw as *mut core::ffi::c_void);
    // SAFETY: plain window commands; invalid handles just fail.
    unsafe {
        let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(h);
    }
}

/// Lets a GUI-subsystem release build print to the console it was started from (`--log`).
pub fn attach_parent_console() {
    // SAFETY: no pointers; fails harmlessly without a parent console.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Hides a window (stays alive; `show_window` brings it back).
pub fn hide_window(raw: isize) {
    let h = HWND(raw as *mut core::ffi::c_void);
    // SAFETY: plain window command; an invalid handle just fails.
    unsafe {
        let _ = ShowWindow(h, SW_HIDE);
    }
}

// ---- autostart (HKCU\Software\Microsoft\Windows\CurrentVersion\Run) -------------------------
// Only ever called when the user flips the switch in the settings; the tests never call it
// (they must not touch the real registry).

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "DBDOverlays";

/// The command line written to the Run key: quoted exe path + `--minimized` (start in the tray).
pub fn autostart_command(exe: &std::path::Path) -> String {
    format!("\"{}\" --minimized", exe.display())
}

pub fn autostart_enabled() -> bool {
    use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW};
    let key = HSTRING::from(RUN_KEY);
    let value = HSTRING::from(RUN_VALUE);
    // SAFETY: valid NUL-terminated strings; the opened key is closed again.
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &key, None, KEY_READ, &mut hkey).is_err() {
            return false;
        }
        let found = RegQueryValueExW(hkey, &value, None, None, None, None).is_ok();
        let _ = RegCloseKey(hkey);
        found
    }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
    };
    let key = HSTRING::from(RUN_KEY);
    let value = HSTRING::from(RUN_VALUE);
    // SAFETY: valid NUL-terminated strings/buffers; the opened key is closed again.
    unsafe {
        let mut hkey = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, &key, None, KEY_SET_VALUE, &mut hkey).ok().map_err(|e| e.to_string())?;
        let result = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd: Vec<u16> = autostart_command(&exe).encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(cmd.as_ptr().cast::<u8>(), cmd.len() * 2);
            RegSetValueExW(hkey, &value, None, REG_SZ, Some(bytes)).ok()
        } else {
            // already gone is fine
            let r = RegDeleteValueW(hkey, &value);
            if r == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND { Ok(()) } else { r.ok() }
        };
        let _ = RegCloseKey(hkey);
        result.map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autostart_command_is_quoted_and_minimized() {
        let c = autostart_command(std::path::Path::new(r"C:\Program Files\DBDCompanion\dbdcompanion.exe"));
        assert_eq!(c, "\"C:\\Program Files\\DBDCompanion\\dbdcompanion.exe\" --minimized");
    }
}
