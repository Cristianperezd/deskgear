//! Tiny diagnostic log next to the exe (`log.txt`), capped at ~512 KB.

use std::io::Write;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

pub fn line(msg: &str) {
    let Ok(exe) = std::env::current_exe() else { return };
    let path = exe.with_file_name("log.txt");
    if std::fs::metadata(&path).map_or(false, |m| m.len() > 512 * 1024) {
        let _ = std::fs::remove_file(&path);
    }
    let t = unsafe {
        let mut st = std::mem::zeroed();
        GetLocalTime(&mut st);
        st
    };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{:02}:{:02}:{:02} {msg}", t.wHour, t.wMinute, t.wSecond);
    }
}
