//! Configuration persistence, autostart registry management, and Windows firewall helper.
//!
//! Added for the AI-assisted HomePod Cast changes on 2026-11-21.

use std::path::{Path, PathBuf};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub const DEFAULT_VOLUME: f32 = 0.25;
const CF_UNICODETEXT: u32 = 13;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn app_dir() -> Option<PathBuf> {
    let appdata = std::env::var("APPDATA").ok()?;
    let path = Path::new(&appdata).join("HomePodCast");
    let _ = std::fs::create_dir_all(&path);
    Some(path)
}

pub fn get_current_exe() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

// --- Volume ---

pub fn load_volume() -> f32 {
    app_dir()
        .map(|d| d.join("volume.txt"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| s.trim().parse::<f32>().ok())
        .map(|v| v.clamp(0.0, 1.0))
        .unwrap_or(DEFAULT_VOLUME)
}

pub fn save_volume(v: f32) {
    if let Some(dir) = app_dir() {
        let p = dir.join("volume.txt");
        let _ = std::fs::write(p, format!("{:.3}", v.clamp(0.0, 1.0)));
    }
}

// --- Hotkey ---

pub fn load_hotkey() -> Option<(u32, u32)> {
    let dir = app_dir()?;
    let s = std::fs::read_to_string(dir.join("hotkey.txt")).ok()?;
    let (m, v) = s.trim().split_once(',')?;
    Some((m.trim().parse().ok()?, v.trim().parse().ok()?))
}

pub fn save_hotkey(mods: u32, vk: u32) {
    if let Some(dir) = app_dir() {
        let _ = std::fs::write(dir.join("hotkey.txt"), format!("{mods},{vk}"));
    }
}

// --- Last selected device name ---

pub fn load_last_device() -> Option<String> {
    let dir = app_dir()?;
    let s = std::fs::read_to_string(dir.join("last_device.txt")).ok()?;
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn save_last_device(name: &str) {
    if let Some(dir) = app_dir() {
        let _ = std::fs::write(dir.join("last_device.txt"), name.trim());
    }
}

// --- Minimize on close option ---

pub fn load_minimize_on_close() -> bool {
    app_dir()
        .map(|d| d.join("minimize_on_close.txt"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.trim() != "0")
        .unwrap_or(true) // Default to true for tray app
}

pub fn save_minimize_on_close(enabled: bool) {
    if let Some(dir) = app_dir() {
        let val = if enabled { "1" } else { "0" };
        let _ = std::fs::write(dir.join("minimize_on_close.txt"), val);
    }
}

// --- Windows Autostart Registry ---

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VAL_NAME: &str = "HomePodCast";

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        let subkey = wide(RUN_KEY);
        let val_name = wide(RUN_VAL_NAME);
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }

        let mut buf = [0u16; 512];
        let mut buf_len = (buf.len() * 2) as u32;
        let res = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut u8,
            &mut buf_len,
        );
        RegCloseKey(hkey);
        res == 0
    }
}

pub fn set_autostart(enable: bool) -> bool {
    let exe = match get_current_exe() {
        Some(p) => p,
        None => return false,
    };
    let cmd = format!("\"{}\" --minimized", exe.display());

    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        let subkey = wide(RUN_KEY);
        let val_name = wide(RUN_VAL_NAME);
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey) != 0 {
            return false;
        }

        let res = if enable {
            let cmd_wide = wide(&cmd);
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                cmd_wide.as_ptr() as *const u8,
                (cmd_wide.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(hkey, val_name.as_ptr())
        };
        RegCloseKey(hkey);
        res == 0
    }
}

// --- Windows Firewall Helper ---

pub fn get_firewall_command() -> String {
    let exe = get_current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "C:\\path\\to\\homepod-cast.exe".to_string());
    format!(
        "netsh advfirewall firewall add rule name=\"HomePod Cast\" dir=in action=allow program=\"{}\" enable=yes profile=any",
        exe
    )
}

pub fn copy_to_clipboard(text: &str) -> bool {
    let wide_text = wide(text);
    let bytes_len = wide_text.len() * 2;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();

        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes_len);
        if !hmem.is_null() {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide_text.as_ptr(), ptr, wide_text.len());
                GlobalUnlock(hmem);
                SetClipboardData(CF_UNICODETEXT, hmem);
            }
        }
        CloseClipboard();
        true
    }
}

pub fn apply_firewall_rule() -> bool {
    let exe = match get_current_exe() {
        Some(p) => p.display().to_string(),
        None => return false,
    };
    let params = format!(
        "advfirewall firewall add rule name=\"HomePod Cast\" dir=in action=allow program=\"{}\" enable=yes profile=any",
        exe
    );

    unsafe {
        let op = wide("runas");
        let file = wide("netsh");
        let args = wide(&params);
        let res = ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            SW_HIDE,
        );
        // ShellExecute returns HINSTANCE > 32 on success
        res as usize > 32
    }
}
