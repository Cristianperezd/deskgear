//! deskgear-battery: headset and mouse battery levels in the Windows taskbar.
#![windows_subsystem = "windows"]

mod bluetooth;
mod devices;
mod icon;
mod log;
mod tray;
mod win;

use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetProcessDPIAware;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "--test" {
        self_test(std::path::Path::new(&args[2]));
        return;
    }
    unsafe {
        let name = win::wide("Local\\DeskgearBattery.SingleInstance");
        CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        SetProcessDPIAware();
    }
    tray::run(devices::start());
}

/// `deskgear-battery.exe --test <dir>`: writes `status.txt` with what was detected and
/// `icons.bmp`, a preview sheet of the icons on dark and light taskbars.
fn self_test(dir: &std::path::Path) {
    use devices::Reading;
    use icon::Kind;

    let shared = devices::start();
    let started = Instant::now();
    // An idle mouse only answers now and then, so allow a while for the first reading.
    while started.elapsed() < Duration::from_secs(45) {
        let h = shared.headset.lock().unwrap().clone();
        let m = shared.mouse.lock().unwrap().clone();
        if (h.percent.is_some() || !h.present) && (m.percent.is_some() || !m.present) && started.elapsed() > Duration::from_secs(1) {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let h = shared.headset.lock().unwrap().clone();
    let m = shared.mouse.lock().unwrap().clone();
    let mut out = format!("headset: {h:?}\nmouse:   {m:?}\n");
    for b in bluetooth::read() {
        out += &format!("bluetooth: {b:?}\n");
    }
    let _ = std::fs::write(dir.join("status.txt"), out);

    // Preview sheet: columns of samples, rows = (dark, light) x (headset, mouse).
    let font = icon::load_font();
    let r = |p: Option<u8>, charging, stale| Reading { percent: p, charging, stale, ..Default::default() };
    let samples = [
        h.clone(),
        m.clone(),
        r(Some(100), false, false),
        r(Some(42), true, false),
        r(Some(9), false, false),
        r(Some(63), false, true),
        r(None, false, false),
    ];
    let (size, zoom, pad) = (32usize, 2usize, 12usize);
    let cell = size * zoom + pad;
    let (w, hgt) = (samples.len() * cell + pad, 4 * cell + pad);
    let mut rgb = vec![0u8; w * hgt * 3];
    for (row, (light, kind)) in [(false, Kind::Headset), (false, Kind::Mouse), (true, Kind::Headset), (true, Kind::Mouse)].iter().enumerate() {
        let bg: [u8; 3] = if *light { [243, 243, 243] } else { [32, 32, 32] };
        for y in row * cell..(row + 1) * cell {
            for x in 0..w {
                rgb[(y * w + x) * 3..][..3].copy_from_slice(&bg);
            }
        }
        for (col, s) in samples.iter().enumerate() {
            let px = icon::render(font.as_ref(), s, *kind, *light, size as u32);
            for y in 0..size * zoom {
                for x in 0..size * zoom {
                    let i = ((y / zoom) * size + x / zoom) * 4;
                    let a = px[i + 3] as u32;
                    let (dx, dy) = (pad + col * cell + x, pad + row * cell + y);
                    let o = (dy * w + dx) * 3;
                    for c in 0..3 {
                        let src = px[i + 2 - c] as u32; // BGRA -> RGB
                        rgb[o + c] = ((src * a + bg[c] as u32 * (255 - a)) / 255) as u8;
                    }
                }
            }
        }
    }
    let _ = std::fs::write(dir.join("icons.bmp"), bmp24(&rgb, w, hgt));
}

fn bmp24(rgb: &[u8], w: usize, h: usize) -> Vec<u8> {
    let stride = (w * 3).div_ceil(4) * 4;
    let size = 54 + stride * h;
    let mut f = Vec::with_capacity(size);
    f.extend_from_slice(b"BM");
    f.extend_from_slice(&(size as u32).to_le_bytes());
    f.extend_from_slice(&[0; 4]);
    f.extend_from_slice(&54u32.to_le_bytes());
    f.extend_from_slice(&40u32.to_le_bytes());
    f.extend_from_slice(&(w as i32).to_le_bytes());
    f.extend_from_slice(&(h as i32).to_le_bytes());
    f.extend_from_slice(&1u16.to_le_bytes());
    f.extend_from_slice(&24u16.to_le_bytes());
    f.extend_from_slice(&[0; 24]);
    for y in (0..h).rev() {
        for x in 0..w {
            let i = (y * w + x) * 3;
            f.extend_from_slice(&[rgb[i + 2], rgb[i + 1], rgb[i]]);
        }
        f.extend(std::iter::repeat(0).take(stride - w * 3));
    }
    f
}
