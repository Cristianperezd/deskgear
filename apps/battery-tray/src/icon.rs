//! Draws the tray icon: the battery number plus a level bar.
//! Headset icons get a bar along the bottom; mouse icons get a vertical bar on the right,
//! so the two are distinguishable at a glance.

use crate::devices::Reading;
use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Headset,
    Mouse,
}

pub const LOW: u8 = 15;

pub fn load_font() -> Option<FontVec> {
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    ["segoeuib.ttf", "arialbd.ttf", "segoeui.ttf"]
        .iter()
        .find_map(|f| std::fs::read(format!("{dir}\\Fonts\\{f}")).ok())
        .and_then(|data| FontVec::try_from_vec(data).ok())
}

/// Returns straight-alpha BGRA pixels, row-major, `size * size * 4` bytes.
pub fn render(font: Option<&FontVec>, r: &Reading, kind: Kind, light: bool, size: u32) -> Vec<u8> {
    let s = size as usize;
    let mut px = vec![0u8; s * s * 4];
    let fg: [u8; 3] = if light { [0, 0, 0] } else { [255, 255, 255] };
    let thick = (size as f32 / 6.0).round().max(2.0);

    let (text, color) = match r.percent {
        None => ("–".to_string(), [140, 140, 140]),
        Some(p) => {
            let c = if r.stale {
                [140, 140, 140]
            } else if p <= LOW && !r.charging {
                [255, 80, 80]
            } else {
                fg
            };
            (p.to_string(), c)
        }
    };

    let sz = size as f32;
    let text_area = match kind {
        Kind::Headset => (0.0, 0.0, sz, sz - thick - 1.0),
        Kind::Mouse => (0.0, 0.0, sz - thick - 1.0, sz),
    };
    if let Some(font) = font {
        let cov = text_coverage(font, &text, text_area, s);
        for (i, a) in cov.iter().enumerate() {
            if *a > 0.0 {
                put(&mut px, i, color, (a.min(1.0) * 255.0) as u8);
            }
        }
    }

    if let Some(p) = r.percent {
        let level = if r.charging {
            [70, 160, 255]
        } else if p > 50 {
            [60, 200, 90]
        } else if p > LOW {
            [240, 180, 40]
        } else {
            [235, 60, 60]
        };
        let level = if r.stale { [120, 120, 120] } else { level };
        let t = thick as usize;
        let frac = p as f32 / 100.0;
        for y in 0..s {
            for x in 0..s {
                let (in_track, filled) = match kind {
                    Kind::Headset => (y >= s - t, (x as f32 + 0.5) <= (s as f32 * frac).max(1.0)),
                    Kind::Mouse => (x >= s - t, (s - y) as f32 - 0.5 <= (s as f32 * frac).max(1.0)),
                };
                if in_track {
                    if filled {
                        put(&mut px, y * s + x, level, 255);
                    } else {
                        put(&mut px, y * s + x, fg, 70);
                    }
                }
            }
        }
    }
    px
}

fn put(px: &mut [u8], i: usize, rgb: [u8; 3], a: u8) {
    px[i * 4] = rgb[2];
    px[i * 4 + 1] = rgb[1];
    px[i * 4 + 2] = rgb[0];
    px[i * 4 + 3] = a;
}

/// Lays `text` out so its ink bounds fill `area` (x, y, w, h) as much as possible, centred.
fn text_coverage(font: &FontVec, text: &str, area: (f32, f32, f32, f32), size: usize) -> Vec<f32> {
    let layout = |scale: PxScale, ox: f32, oy: f32| {
        let sf = font.as_scaled(scale);
        let mut x = 0.0;
        let mut prev = None;
        let mut out = Vec::new();
        for c in text.chars() {
            let id = sf.glyph_id(c);
            if let Some(p) = prev {
                x += sf.kern(p, id);
            }
            out.push(id.with_scale_and_position(scale, point(ox + x, oy + sf.ascent())));
            x += sf.h_advance(id);
            prev = Some(id);
        }
        out
    };

    // Measure at a large reference size, then scale to fit.
    let reference = 200.0;
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for g in layout(PxScale::from(reference), 0.0, 0.0) {
        if let Some(o) = font.outline_glyph(g) {
            let b = o.px_bounds();
            x0 = x0.min(b.min.x);
            y0 = y0.min(b.min.y);
            x1 = x1.max(b.max.x);
            y1 = y1.max(b.max.y);
        }
    }
    let mut cov = vec![0f32; size * size];
    if x1 <= x0 || y1 <= y0 {
        return cov;
    }
    let (ax, ay, aw, ah) = area;
    let k = (aw / (x1 - x0)).min(ah / (y1 - y0));
    let ox = ax + (aw - (x1 - x0) * k) / 2.0 - x0 * k;
    let oy = ay + (ah - (y1 - y0) * k) / 2.0 - y0 * k;
    for g in layout(PxScale::from(reference * k), ox, oy) {
        if let Some(o) = font.outline_glyph(g) {
            let b = o.px_bounds();
            o.draw(|x, y, c| {
                let px = b.min.x as i32 + x as i32;
                let py = b.min.y as i32 + y as i32;
                if px >= 0 && py >= 0 && (px as usize) < size && (py as usize) < size {
                    cov[py as usize * size + px as usize] += c;
                }
            });
        }
    }
    cov
}
