//! Battery level and charging state of MCHOSE wireless mice, read through their 2.4 GHz
//! receiver over HID. Read-only: never changes mouse settings.
//!
//! Tested: **K7 Ultra** (receiver `5253:1020`, mouse reports `3837:4150`). Other MCHOSE
//! receivers (`5253:xxxx`, `3837:xxxx`) that speak the same `0x11` protocol should work.
//!
//! The receiver exposes a vendor collection on usage page `0xFF01`. A feature report `0x11`
//! with command `0x06` ("device info", payload XOR `0xFF`) returns battery and charging state.
//! See `docs/PROTOCOLS.md` in the repository for the byte layout and its sources.
//!
//! **Idle mice rarely answer.** A 2.4 GHz mouse only talks to its receiver while it is moving
//! (plus an occasional keep-alive), so [`Receiver::query_battery`] returning `Ok(None)` is
//! normal. Measured on a K7 Ultra: ~60% of queries answer while moving, ~15% while still.
//! Keep the last value and retry; querying right after the cursor moves works best.
//!
//! ```no_run
//! let api = hidapi::HidApi::new()?;
//! if let Some(rx) = mchose_hid::Receiver::open(&api) {
//!     match rx.query_battery()? {
//!         Some(b) => println!("{}: {}% charging={}", rx.name(), b.percent, b.charging),
//!         None => println!("{}: no answer (mouse idle), try again", rx.name()),
//!     }
//! }
//! # Ok::<(), hidapi::HidError>(())
//! ```

use hidapi::{HidApi, HidDevice, HidResult};
use std::thread::sleep;
use std::time::Duration;

const VENDOR_IDS: &[u16] = &[0x5253, 0x3837];
const USAGE_PAGE: u16 = 0xFF01;
const USAGE: u16 = 0x0001;
const REPORT_ID: u8 = 0x11;
const CMD_DEVICE_INFO: u8 = 0x06;
const FEATURE_LEN: usize = 65;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

pub struct Receiver {
    dev: HidDevice,
    name: String,
}

impl Receiver {
    /// Opens the first MCHOSE receiver found, if any.
    pub fn open(api: &HidApi) -> Option<Self> {
        let info = api
            .device_list()
            .find(|d| VENDOR_IDS.contains(&d.vendor_id()) && d.usage_page() == USAGE_PAGE && d.usage() == USAGE)?;
        let dev = info.open_device(api).ok()?;
        let name = info
            .product_string()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "MCHOSE mouse".into());
        Some(Receiver { dev, name })
    }

    /// The receiver's product string, e.g. "MCHOSE K7 Ultra".
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Sends one read-only device-info request and polls the reply for about 0.5 s.
    /// `Ok(None)`: the mouse didn't answer (idle/asleep). `Err`: the receiver is gone.
    pub fn query_battery(&self) -> HidResult<Option<Battery>> {
        let mut req = [0xFFu8; FEATURE_LEN];
        req[0] = REPORT_ID;
        req[1] = CMD_DEVICE_INFO ^ 0xFF;
        self.dev.send_feature_report(&req)?;
        for _ in 0..12 {
            sleep(Duration::from_millis(40));
            let mut resp = [0u8; FEATURE_LEN];
            resp[0] = REPORT_ID;
            let n = self.dev.get_feature_report(&mut resp)?;
            if n >= 13 {
                if let Some(b) = parse_device_info(&resp) {
                    return Ok(Some(b));
                }
            }
        }
        Ok(None)
    }
}

/// Parses a `0x11 0x06` feature report. Returns `None` for empty / not-ready replies.
///
/// The receiver alternates between XOR-0xFF-encoded replies (byte 1 = `0xF9`) and plain
/// replies (byte 1 = `0x06`); both carry the same data:
/// `[0x11, cmd, vid_lo, vid_hi, pid_lo, pid_hi, fw x4, flags, battery, charging, ...]`.
pub fn parse_device_info(r: &[u8]) -> Option<Battery> {
    if r.len() < 13 {
        return None;
    }
    let key = match (r[0], r[1]) {
        (REPORT_ID, b) if b == CMD_DEVICE_INFO ^ 0xFF => 0xFF,
        (REPORT_ID, CMD_DEVICE_INFO) => 0x00,
        _ => return None,
    };
    let p = |k: usize| r[k] ^ key;
    let vid = p(2) as u16 | (p(3) as u16) << 8;
    if vid == 0 || vid == 0xFFFF {
        return None; // no fresh answer from the mouse yet
    }
    let mode = p(10) & 0x07; // 0 USB, 1 2.4G, 2 BT, 6 sleep, 7 off
    if mode == 6 || mode == 7 {
        return None;
    }
    let (percent, charge) = (p(11), p(12));
    if percent > 100 || charge == 0xFF {
        return None;
    }
    Some(Battery { percent, charging: charge == 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(bytes: &[u8]) -> [u8; 65] {
        let mut f = [0u8; 65];
        f[..bytes.len()].copy_from_slice(bytes);
        f
    }

    #[test]
    fn encoded_reply() {
        // Captured from a K7 Ultra: 46%, not charging.
        let r = frame(&[0x11, 0xF9, 0xC8, 0xC7, 0xAF, 0xBE, 0xE3, 0xFA, 0xFA, 0xFF, 0xF6, 0xD1, 0xFF, 0xCD]);
        assert_eq!(parse_device_info(&r), Some(Battery { percent: 46, charging: false }));
    }

    #[test]
    fn plain_reply_on_dock() {
        // Captured from a K7 Ultra sitting on the MagDock: 46%, charging.
        let r = frame(&[0x11, 0x06, 0x37, 0x38, 0x50, 0x41, 0x1C, 0x05, 0x05, 0x00, 0x09, 0x2E, 0x01, 0x2E]);
        assert_eq!(parse_device_info(&r), Some(Battery { percent: 46, charging: true }));
    }

    #[test]
    fn empty_replies_are_ignored() {
        let mut enc = [0xFFu8; 65];
        enc[0] = 0x11;
        enc[1] = 0xF9;
        assert_eq!(parse_device_info(&enc), None);
        assert_eq!(parse_device_info(&frame(&[0x11, 0x06])), None);
    }
}
