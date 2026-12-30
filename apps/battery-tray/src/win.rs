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

/// Daily update check, on unless `check_updates=false` is in `settings.txt` next to the exe.
pub fn update_check_enabled() -> bool {
    let text = settings_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    !text.lines().any(|l| l.replace(' ', "") == "check_updates=false")
}

pub fn set_update_check(on: bool) {
    let Some(path) = settings_path() else { return };
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut out: String = old.lines().filter(|l| !l.replace(' ', "").starts_with("check_updates=")).map(|l| format!("{l}\n")).collect();
    out += &format!("check_updates={on}\n");
    let _ = std::fs::write(path, out);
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
