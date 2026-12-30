//! Small Win32 helpers: wide strings, registry (theme + autostart), HICON creation.

use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, SystemParametersInfoW, HICON, ICONINFO, SPI_GETMESSAGEDURATION};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Copies `s` into a fixed-size UTF-16 buffer, truncating and NUL-terminating.
pub fn fill(dst: &mut [u16], s: &str) {
    dst.fill(0);
    for (i, c) in s.encode_utf16().take(dst.len() - 1).enumerate() {
        dst[i] = c;
    }
}

/// How long Windows keeps a notification on screen (5 s unless changed in Accessibility).
pub fn notification_time() -> std::time::Duration {
    let mut secs = 0u32;
    unsafe { SystemParametersInfoW(SPI_GETMESSAGEDURATION, 0, &mut secs as *mut u32 as *mut c_void, 0) };
    std::time::Duration::from_secs(secs.clamp(5, 300) as u64)
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
pub const APP_NAME: &str = "DeskgearBattery";

pub fn taskbar_is_light() -> bool {
    let mut v: u32 = 0;
    let mut len = 4u32;
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let name = wide("SystemUsesLightTheme");
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut u32 as *mut c_void, &mut len) == 0
            && v == 1
    }
}

pub fn autostart_enabled() -> bool {
    let (key, name) = (wide(RUN_KEY), wide(APP_NAME));
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), null_mut()) == 0 }
}

pub fn set_autostart(on: bool) {
    let (key, name) = (wide(RUN_KEY), wide(APP_NAME));
    unsafe {
        if on {
            let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
            let val = wide(&format!("\"{exe}\""));
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, val.as_ptr() as *const c_void, (val.len() * 2) as u32);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
        }
    }
}

fn settings_path() -> Option<std::path::PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name("settings.txt"))
}

/// `settings.txt` next to the exe: one `key=value` line per setting.
pub fn read_settings() -> String {
    settings_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default()
}

pub fn save_setting(key: &str, value: &str) {
    if let Some(path) = settings_path() {
        let _ = std::fs::write(path, with_setting(&read_settings(), key, value));
    }
}

pub fn setting(text: &str, key: &str) -> Option<String> {
    text.lines().rev().find_map(|l| Some(l.replace(' ', "").strip_prefix(key)?.strip_prefix('=')?.to_string()))
}

/// `text` with `key` set to `value`, keeping every other line.
fn with_setting(text: &str, key: &str, value: &str) -> String {
    let mut out: String = text.lines().filter(|l| setting(l, key).is_none()).map(|l| format!("{l}\n")).collect();
    out += &format!("{key}={value}\n");
    out
}

/// Builds an HICON from straight-alpha BGRA pixels.
pub fn make_icon(bgra: &[u8], size: u32) -> HICON {
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = size as i32;
        bi.bmiHeader.biHeight = -(size as i32); // top-down
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = null_mut();
        let hdc = GetDC(null_mut());
        let color = CreateDIBSection(hdc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ReleaseDC(null_mut(), hdc);
        if color.is_null() || bits.is_null() {
            return null_mut();
        }
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
        let stride = size.div_ceil(16) as usize * 2;
        let zeros = vec![0u8; stride * size as usize];
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, zeros.as_ptr() as *const c_void);
        let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&ii);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::{setting, with_setting};

    #[test]
    fn settings_keep_the_other_lines() {
        let old = "check_updates = false\nfuture=1\n";
        assert_eq!(setting(old, "check_updates").as_deref(), Some("false"));
        assert_eq!(setting(old, "low_battery"), None);
        let new = with_setting(old, "low_battery", "20");
        assert_eq!(new, "check_updates = false\nfuture=1\nlow_battery=20\n");
        assert_eq!(with_setting(&new, "low_battery", "off"), "check_updates = false\nfuture=1\nlow_battery=off\n");
    }
}
