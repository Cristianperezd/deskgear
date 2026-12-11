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

/// Windows' icon font (Segoe Fluent Icons on Windows 11, Segoe MDL2 Assets on Windows 10).
pub fn load_icon_font() -> Option<FontVec> {
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    ["SegoeIcons.ttf", "segmdl2.ttf"]
        .iter()
        .find_map(|f| std::fs::read(format!("{dir}\\Fonts\\{f}")).ok())
        .and_then(|data| FontVec::try_from_vec(data).ok())
}

const MIC_GLYPH: &str = "\u{E720}";
const MUTED_RED: [u8; 3] = [255, 70, 70];

/// Microphone icon. Live: a plain mic in the taskbar's text color. Muted: a red rounded
/// square with a white, slashed mic, readable even at 16 px. Straight-alpha BGRA.
pub fn render_mic(icon_font: Option<&FontVec>, text_font: Option<&FontVec>, muted: bool, light: bool, size: u32) -> Vec<u8> {
    let s = size as usize;
    let sz = size as f32;
    let mut px = vec![0u8; s * s * 4];
    let fg: [u8; 3] = if light { [0, 0, 0] } else { [255, 255, 255] };
    let pad = if muted { (sz / 5.5).round() } else { (sz / 10.0).round() };
    let area = (pad, pad, sz - 2.0 * pad, sz - 2.0 * pad);
    let glyph = match (icon_font, text_font) {
        (Some(f), _) => text_coverage(f, MIC_GLYPH, area, s),
        (None, Some(f)) => text_coverage(f, "M", area, s),
        (None, None) => vec![0.0; s * s],
    };
    // The icon font's thin strokes fade at taskbar sizes; thicken them a little.
    let glyph = if size <= 24 { dilate(&glyph, s, 0.6) } else { glyph };

    if !muted {
        for (i, a) in glyph.iter().enumerate() {
            if *a > 0.0 {
                put(&mut px, i, fg, (a.min(1.0) * 255.0) as u8);
            }
        }
        return px;
    }

    // Muted: red rounded square, white mic, white slash separated from the mic by red.
    let radius = sz / 4.5;
    let (x0, y0, x1, y1) = (sz * 0.2, sz * 0.2, sz * 0.8, sz * 0.8);
    let half = (sz / 16.0).max(0.75);
    let gap = (sz / 16.0).max(0.9);
    let white = [255u8, 255, 255];
    for y in 0..s {
        for x in 0..s {
            let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
            let bg = rounded_rect_coverage(cx, cy, sz, radius);
            if bg <= 0.0 {
                continue;
            }
            let i = y * s + x;
            let d = dist_to_segment(cx, cy, x0, y0, x1, y1);
            let slash = (half + 0.5 - d).clamp(0.0, 1.0);
            // Cut the mic around the slash so the two stay distinguishable.
            let mic = if d < half + gap { 0.0 } else { glyph[i].min(1.0) };
            let w = slash.max(mic);
            let c = [
                (MUTED_RED[0] as f32 * (1.0 - w) + white[0] as f32 * w) as u8,
                (MUTED_RED[1] as f32 * (1.0 - w) + white[1] as f32 * w) as u8,
                (MUTED_RED[2] as f32 * (1.0 - w) + white[2] as f32 * w) as u8,
            ];
            put(&mut px, i, c, (bg * 255.0) as u8);
        }
    }
    px
}

/// Grows coverage into 4-connected neighbours by `amount` (0..1) of their value, then
/// boosts partial pixels so thin strokes read as solid.
fn dilate(cov: &[f32], s: usize, amount: f32) -> Vec<f32> {
    let at = |x: isize, y: isize| {
        if x < 0 || y < 0 || x >= s as isize || y >= s as isize { 0.0 } else { cov[y as usize * s + x as usize].min(1.0) }
    };
    let mut out = vec![0f32; s * s];
    for y in 0..s as isize {
        for x in 0..s as isize {
            let own = at(x, y);
            let n = at(x - 1, y).max(at(x + 1, y)).max(at(x, y - 1)).max(at(x, y + 1));
            out[y as usize * s + x as usize] = (own * 1.35).max(n * amount).min(1.0);
        }
    }
    out
}

/// Anti-aliased coverage of a `size`x`size` rounded square at pixel centre (x, y).
fn rounded_rect_coverage(x: f32, y: f32, size: f32, r: f32) -> f32 {
    let (hx, hy) = ((x - size / 2.0).abs() - (size / 2.0 - r), (y - size / 2.0).abs() - (size / 2.0 - r));
    let outside = (hx.max(0.0).powi(2) + hy.max(0.0).powi(2)).sqrt() + hx.max(hy).min(0.0) - r;
    (0.5 - outside).clamp(0.0, 1.0)
}

fn dist_to_segment(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let t = (((px - x0) * dx + (py - y0) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let (cx, cy) = (x0 + t * dx, y0 + t * dy);
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// Returns straight-alpha BGRA pixels, row-major, `size * size * 4` bytes.
pub fn render(font: Option<&FontVec>, r: &Reading, kind: Kind, light: bool, size: u32) -> Vec<u8> {
    let s = size as usize;
    let mut px = vec![0u8; s * s * 4];
    let fg: [u8; 3] = if light { [0, 0, 0] } else { [255, 255, 255] };
    let thick = (size as f32 / 6.0).round().max(2.0);

    let (text, color) = match r.percent {
        None => ("–".to_string(), [140, 140, 140]),
        Some(_) if r.bolt => (String::new(), fg),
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
    let cov = if r.bolt && r.percent.is_some() {
        Some(bolt_coverage(text_area, s))
    } else {
        font.map(|f| text_coverage(f, &text, text_area, s))
    };
    if let Some(cov) = cov {
        // Still settling after unplugging: a faded number says "not final yet".
        let alpha = if r.settling && !r.stale { 0.5 } else { 1.0 };
        for (i, a) in cov.iter().enumerate() {
            if *a > 0.0 {
                put(&mut px, i, color, (a.min(1.0) * alpha * 255.0) as u8);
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

/// A filled lightning bolt centred in `area`, anti-aliased by 4x4 supersampling.
fn bolt_coverage(area: (f32, f32, f32, f32), size: usize) -> Vec<f32> {
    const BOLT: [(f32, f32); 7] = [(0.45, 0.0), (0.86, 0.0), (0.60, 0.40), (0.90, 0.40), (0.28, 1.0), (0.44, 0.55), (0.12, 0.55)];
    let (ax, ay, aw, ah) = area;
    let h = ah.min(aw / 0.8) * 0.92;
    let w = h * 0.8;
    let (ox, oy) = (ax + (aw - w) / 2.0, ay + (ah - h) / 2.0);
    let pts: Vec<(f32, f32)> = BOLT.iter().map(|(x, y)| (ox + x * w, oy + y * h)).collect();
    let inside = |x: f32, y: f32| {
        let mut c = false;
        for i in 0..pts.len() {
            let (x0, y0) = pts[i];
            let (x1, y1) = pts[(i + 1) % pts.len()];
            if (y0 > y) != (y1 > y) && x < x0 + (y - y0) * (x1 - x0) / (y1 - y0) {
                c = !c;
            }
        }
        c
    };
    let mut cov = vec![0f32; size * size];
    for py in 0..size {
        for px in 0..size {
            let mut n = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    if inside(px as f32 + (sx as f32 + 0.5) / 4.0, py as f32 + (sy as f32 + 0.5) / 4.0) {
                        n += 1;
                    }
                }
            }
            cov[py * size + px] = n as f32 / 16.0;
        }
    }
    cov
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
