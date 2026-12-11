//! Battery level and charging state of Logitech headsets that use the "Centurion" protocol,
//! read directly from the USB receiver over HID. No G HUB needed.
//!
//! Supported: **PRO X 2 LIGHTSPEED** (receiver `046D:0AF7`).
//!
//! The receiver exposes a vendor collection on usage page `0xFFA0` with 64-byte reports
//! starting with `0x51`. Requests to the headset are forwarded through the receiver's
//! Centurion *bridge* feature. See `docs/PROTOCOLS.md` in the repository for the byte layout
//! and its sources (protocol facts from the HeadsetControl project, verified on hardware).
//!
//! ```no_run
//! let api = hidapi::HidApi::new()?;
//! if let Some(headset) = logitech_centurion::Headset::open(&api) {
//!     headset.request_battery()?;
//!     while let Some(event) = headset.read_event(1000)? {
//!         if let logitech_centurion::Event::Battery(b) = event {
//!             println!("{}: {}% charging={}", headset.name(), b.percent, b.charging);
//!             break;
//!         }
//!     }
//! }
//! # Ok::<(), hidapi::HidError>(())
//! ```
//!
//! Note: the percentage is the headset's own voltage-based estimate. While charging it reads
//! high (observed: 100% while the settled value after unplugging was 86%).

use hidapi::{HidApi, HidDevice, HidResult};

/// A supported receiver model.
#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub name: &'static str,
    pub vendor_id: u16,
    pub product_id: u16,
    /// Manufacturer-rated battery life, for rough "time left" estimates.
    pub rated_hours: u32,
}

pub const MODELS: &[Model] = &[Model { name: "PRO X 2 LIGHTSPEED", vendor_id: 0x046D, product_id: 0x0AF7, rated_hours: 50 }];

const USAGE_PAGE: u16 = 0xFFA0;
const REPORT_ID: u8 = 0x51;
const REPORT_LEN: usize = 64;

/// Bridge feature index 0x03, function 1 (send fragment), software id 0x0A, forwarding
/// `[0x00, battery feature index 0x04, function 0 | sw 0x0A]` to the headset.
const BATTERY_REQUEST: [u8; 10] = [REPORT_ID, 0x08, 0x00, 0x03, 0x1a, 0x00, 0x03, 0x00, 0x04, 0x0a];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Reply to [`Headset::request_battery`].
    Battery(Battery),
    /// The headset was switched off (the receiver stays connected).
    PoweredOff,
    /// The headset was switched on; request the battery again after a moment.
    PoweredOn,
}

pub struct Headset {
    dev: HidDevice,
    model: Model,
}

impl Headset {
    /// Opens the first supported receiver found, if any.
    pub fn open(api: &HidApi) -> Option<Self> {
        for info in api.device_list() {
            let Some(model) = MODELS
                .iter()
                .find(|m| m.vendor_id == info.vendor_id() && m.product_id == info.product_id())
            else {
                continue;
            };
            if info.usage_page() != USAGE_PAGE {
                continue;
            }
            if let Ok(dev) = info.open_device(api) {
                return Some(Headset { dev, model: *model });
            }
        }
        None
    }

    pub fn name(&self) -> &'static str {
        self.model.name
    }

    pub fn model(&self) -> Model {
        self.model
    }

    /// Asks the headset for its battery. The answer arrives as [`Event::Battery`] through
    /// [`read_event`](Self::read_event). If the headset is off, only the receiver acknowledges
    /// and no battery event follows (treat ~5 s without one as "off").
    pub fn request_battery(&self) -> HidResult<()> {
        let mut pkt = [0u8; REPORT_LEN];
        pkt[..BATTERY_REQUEST.len()].copy_from_slice(&BATTERY_REQUEST);
        self.dev.write(&pkt).map(|_| ())
    }

    /// Waits up to `timeout_ms` for the next report. `Ok(None)` means nothing relevant arrived.
    /// An `Err` usually means the receiver was unplugged.
    pub fn read_event(&self, timeout_ms: i32) -> HidResult<Option<Event>> {
        let mut buf = [0u8; REPORT_LEN];
        let n = self.dev.read_timeout(&mut buf, timeout_ms)?;
        Ok(parse_report(&buf[..n]))
    }
}

/// Decodes an input report from the receiver.
pub fn parse_report(p: &[u8]) -> Option<Event> {
    if p.len() < 13 || p[0] != REPORT_ID {
        return None;
    }
    // Battery reply: [51 0B 00 | 03 10 00 06 | 00 04 0A | level, level, state]
    if p[1] == 0x0b && p[8] == 0x04 && p[10] <= 100 {
        return Some(Event::Battery(Battery { percent: p[10], charging: matches!(p[12], 0x01 | 0x02) }));
    }
    // Power event: byte 6 is 0 when the headset turns off.
    if p[1] == 0x05 {
        return Some(if p[6] == 0x00 { Event::PoweredOff } else { Event::PoweredOn });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(bytes: &[u8]) -> [u8; 64] {
        let mut r = [0u8; 64];
        r[..bytes.len()].copy_from_slice(bytes);
        r
    }

    #[test]
    fn battery_discharging() {
        // Captured: 39%, not charging.
        let r = report(&[0x51, 0x0B, 0x00, 0x03, 0x10, 0x00, 0x06, 0x00, 0x04, 0x0A, 0x27, 0x27, 0x00]);
        assert_eq!(parse_report(&r), Some(Event::Battery(Battery { percent: 39, charging: false })));
    }

    #[test]
    fn battery_charging() {
        // Captured: 34%, charging.
        let r = report(&[0x51, 0x0B, 0x00, 0x03, 0x10, 0x00, 0x06, 0x00, 0x04, 0x0A, 0x22, 0x22, 0x02]);
        assert_eq!(parse_report(&r), Some(Event::Battery(Battery { percent: 34, charging: true })));
    }

    #[test]
    fn receiver_ack_is_ignored() {
        let r = report(&[0x51, 0x03, 0x00, 0x03, 0x1A]);
        assert_eq!(parse_report(&r), None);
    }
}
