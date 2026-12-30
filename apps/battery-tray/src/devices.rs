//! Polling and state for the supported devices. All HID I/O happens on one background thread
//! that owns the device handles; the UI thread only reads the published `Reading`s.
//! The protocols themselves live in the `logitech-centurion` and `mchose-hid` crates.

use crate::battery::{Policy, Tracker};
use hidapi::HidApi;
use logitech_centurion::{Event, Headset};
use mchose_hid::Receiver;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

const HEADSET_POLL: Duration = Duration::from_secs(60);
/// Faster while the value settles after unplugging, to notice when it stops moving.
const HEADSET_POLL_SETTLING: Duration = Duration::from_secs(20);
const RESCAN: Duration = Duration::from_secs(5);
/// The worker loop runs every ~200 ms, so a wall-clock jump this big means the PC slept.
const RESUME_GAP: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Reading {
    pub name: String,
    /// The receiver/device is plugged in; when false the tray icon is hidden.
    pub present: bool,
    pub percent: Option<u8>,
    pub charging: bool,
    /// The device was charging when it last answered, but that was a while ago: `charging` is
    /// no longer claimed, and it may or may not still be on the charger.
    pub charge_unknown: bool,
    /// Draw a charging glyph instead of the number (the device's figure is inflated while
    /// charging; `percent` still holds it for the tooltip).
    pub bolt: bool,
    /// Just unplugged: `percent` is still dropping towards its real value.
    pub settling: bool,
    /// `percent` is the last known value; the device hasn't answered for a long time.
    pub stale: bool,
    /// Human-readable state shown when there is no (fresh) percentage.
    pub status: String,
    /// Estimated hours left, and whether it was learned from use (vs. rated battery life).
    pub hours_left: Option<(f32, bool)>,
}

impl Reading {
    fn apply(&mut self, v: crate::battery::View) {
        self.percent = v.percent;
        self.charging = v.charging;
        self.bolt = v.bolt;
        self.settling = v.settling;
        // Rounded so the tooltip/icon don't churn on tiny changes.
        self.hours_left = v.hours_left.map(|(h, l)| ((h * 10.0).round() / 10.0, l));
    }
}

#[derive(Default)]
pub struct Shared {
    pub headset: Mutex<Reading>,
    pub mouse: Mutex<Reading>,
    pub refresh: AtomicBool,
}

pub fn start() -> Arc<Shared> {
    let shared = Arc::new(Shared::default());
    let s = shared.clone();
    std::thread::spawn(move || worker(s));
    shared
}

fn worker(shared: Arc<Shared>) {
    let mut api = loop {
        match HidApi::new() {
            Ok(api) => break api,
            Err(_) => sleep(RESCAN),
        }
    };
    let mut headset = HeadsetPoller::new();
    let mut mouse = MousePoller::new();
    let mut last_scan: Option<Instant> = None;
    let mut last_wall = SystemTime::now();

    loop {
        // After sleep the old HID handles can stay open but never answer again (writes still
        // succeed, so nothing looks broken): reopen both receivers on resume.
        let wall = SystemTime::now();
        if wall.duration_since(last_wall).is_ok_and(|d| d > RESUME_GAP) {
            crate::log::line("resumed from sleep, reopening the receivers");
            headset.reopen(&mut api);
            headset.next_poll = Instant::now();
            mouse.reopen(&mut api);
        }
        last_wall = wall;

        let now = Instant::now();
        if (headset.dev.is_none() || mouse.dev.is_none()) && last_scan.is_none_or(|t| now - t >= RESCAN) {
            last_scan = Some(now);
            let _ = api.refresh_devices();
            if headset.dev.is_none() {
                headset.attach(Headset::open(&api));
            }
            if mouse.dev.is_none() {
                mouse.attach(Receiver::open(&api));
            }
        }
        if shared.refresh.swap(false, Ordering::Relaxed) {
            headset.next_poll = now;
            mouse.next_poll = now;
        }

        mouse.tick();
        headset.tick(); // blocks up to 200 ms waiting for headset reports
        if std::mem::take(&mut headset.stale_handle) {
            headset.reopen(&mut api);
        }
        if headset.dev.is_none() {
            sleep(Duration::from_millis(200));
        }

        *shared.headset.lock().unwrap() = headset.reading();
        *shared.mouse.lock().unwrap() = mouse.reading();
    }
}

// ---------------------------------------------------------------- headset

struct HeadsetPoller {
    dev: Option<Headset>,
    next_poll: Instant,
    pending_since: Option<Instant>,
    battery: Tracker,
    off: bool,
    /// No battery reply: the headset is off, or the handle went deaf. Reopen it to be sure.
    stale_handle: bool,
}

impl HeadsetPoller {
    fn new() -> Self {
        let model = logitech_centurion::MODELS[0];
        let policy = Policy {
            key: "headset",
            voltage_lies_when_charging: true,
            max_gap: Duration::from_secs(3 * 60),
            rated_hours: Some(model.rated_hours),
        };
        HeadsetPoller { dev: None, next_poll: Instant::now(), pending_since: None, battery: Tracker::new(policy), off: false, stale_handle: false }
    }

    fn attach(&mut self, dev: Option<Headset>) {
        if dev.is_some() {
            self.dev = dev;
            self.next_poll = Instant::now();
            self.pending_since = None;
            self.off = false;
        }
    }

    /// Swaps the device handle for a fresh one, keeping the on/off state and the poll schedule.
    fn reopen(&mut self, api: &mut HidApi) {
        if self.dev.is_none() {
            return; // the regular rescan attaches it
        }
        self.dev = None; // close the old handle first
        let _ = api.refresh_devices();
        self.dev = Headset::open(api);
        self.pending_since = None;
        if self.dev.is_none() {
            self.battery.reset();
        }
    }

    fn tick(&mut self) {
        let Some(dev) = &self.dev else { return };
        let now = Instant::now();
        if now >= self.next_poll {
            self.next_poll = now + if self.battery.settling() { HEADSET_POLL_SETTLING } else { HEADSET_POLL };
            if dev.request_battery().is_err() {
                self.disconnect();
                return;
            }
            self.pending_since.get_or_insert(now);
        }

        match dev.read_event(200) {
            Ok(Some(Event::Battery(b))) => {
                self.battery.sample(Instant::now(), b.percent, b.charging);
                if self.battery.settling() {
                    self.next_poll = self.next_poll.min(Instant::now() + HEADSET_POLL_SETTLING);
                }
                self.off = false;
                self.pending_since = None;
            }
            Ok(Some(Event::PoweredOff)) => {
                self.off = true;
                self.battery.reset();
            }
            Ok(Some(Event::PoweredOn)) => self.next_poll = Instant::now() + Duration::from_millis(1500),
            Ok(None) => {}
            Err(_) => {
                self.disconnect();
                return;
            }
        }

        // The receiver acks requests itself; no battery reply means the headset is off.
        if self.pending_since.is_some_and(|t| t.elapsed() > Duration::from_secs(5)) {
            if !self.off {
                crate::log::line("headset: no answer, off (reopening the receiver to be sure)");
            }
            self.no_answer(Instant::now());
        }
    }

    /// Marks the headset as off and asks for a fresh handle. Only the first miss is checked
    /// again right away: a headset that is really off keeps the normal poll interval, or the
    /// receiver would be reopened every few seconds for as long as it stays off.
    fn no_answer(&mut self, now: Instant) {
        if !self.off {
            self.next_poll = now;
        }
        self.pending_since = None;
        self.off = true;
        self.battery.reset();
        self.stale_handle = true;
    }

    fn disconnect(&mut self) {
        self.dev = None;
        self.battery.reset();
        self.pending_since = None;
    }

    fn reading(&self) -> Reading {
        let name = self.dev.as_ref().map_or(logitech_centurion::MODELS[0].name, |d| d.name());
        let mut r = Reading { name: name.into(), present: self.dev.is_some(), ..Default::default() };
        let v = self.battery.view();
        if v.percent.is_some() && !self.off {
            r.apply(v);
        } else {
            r.status = if self.off { "off" } else { "reading..." }.into();
        }
        r
    }
}

// ---------------------------------------------------------------- mouse

// A 2.4 GHz mouse only talks to its receiver while it is being moved (plus an occasional
// keep-alive when still), so most queries against an idle mouse come back empty. Therefore:
//  * an empty answer is normal and does NOT invalidate the last reading;
//  * we retry every few seconds until we get one, and immediately when the cursor moves;
//  * we poll quickly right after the mouse stops moving (it was just put down, e.g. on the
//    charging dock, and takes a few seconds to report "charging");
//  * the reading only turns "stale" (grey) after a long time without any answer.
const MOUSE_POLL: Duration = Duration::from_secs(20);
const MOUSE_RETRY: Duration = Duration::from_secs(5);
const MOUSE_STALE_AFTER: Duration = Duration::from_secs(30 * 60);
const MOUSE_SETTLE: Duration = Duration::from_secs(45);
const MOUSE_SETTLE_RETRY: Duration = Duration::from_secs(3);

struct MousePoller {
    dev: Option<Receiver>,
    name: String,
    next_poll: Instant,
    last: Option<(u8, bool)>,
    last_ok: Option<Instant>,
    battery: Tracker,
    cursor: (i32, i32),
    last_move: Option<Instant>,
    moved_since_query: bool,
    last_query: Instant,
    settle_until: Option<Instant>,
}

impl MousePoller {
    fn new() -> Self {
        let now = Instant::now();
        MousePoller {
            dev: None,
            name: "MCHOSE mouse".into(),
            next_poll: now,
            last: None,
            last_ok: None,
            // Rated life unknown; "time left" appears once it has been learned.
            battery: Tracker::new(Policy { key: "mouse", voltage_lies_when_charging: false, max_gap: Duration::from_secs(10 * 60), rated_hours: None }),
            cursor: (0, 0),
            last_move: None,
            moved_since_query: false,
            last_query: now,
            settle_until: None,
        }
    }

    fn attach(&mut self, dev: Option<Receiver>) {
        if let Some(d) = dev {
            self.name = d.name().to_string();
            self.dev = Some(d);
            self.next_poll = Instant::now();
        }
    }

    /// Swaps the receiver handle for a fresh one, keeping the last reading.
    fn reopen(&mut self, api: &mut HidApi) {
        if self.dev.is_none() {
            return;
        }
        self.dev = None;
        let _ = api.refresh_devices();
        self.attach(Receiver::open(api));
    }

    /// True when the cursor moved since the last call (i.e. the mouse is awake and talking).
    fn cursor_moved(&mut self) -> bool {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut pt = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut pt) } == 0 {
            return false;
        }
        let moved = (pt.x, pt.y) != self.cursor;
        self.cursor = (pt.x, pt.y);
        moved
    }

    fn tick(&mut self) {
        if self.dev.is_none() {
            return;
        }
        let now = Instant::now();
        if self.cursor_moved() {
            self.last_move = Some(now);
            self.moved_since_query = true;
            let reading_old = self.last_ok.is_none_or(|t| now - t >= MOUSE_POLL);
            // Moving while "charging" means it was just lifted off the dock.
            let lifted = self.last.is_some_and(|(_, c)| c) && now - self.last_query >= MOUSE_SETTLE_RETRY;
            if reading_old || lifted {
                self.next_poll = now; // mouse is talking right now: best moment to ask
            }
        } else if self.moved_since_query
            && self.last_move.is_some_and(|t| now - t >= Duration::from_secs(1))
            && now - self.last_query >= MOUSE_RETRY
        {
            self.next_poll = now;
            if self.last.is_none_or(|(_, c)| !c) {
                crate::log::line("mouse: put down, polling quickly");
                self.settle_until = Some(now + MOUSE_SETTLE);
            }
        }
        let settling = self.settle_until.is_some_and(|t| now < t);
        if now < self.next_poll {
            return;
        }
        self.moved_since_query = false;
        self.last_query = now;
        let answer = self.dev.as_ref().map(|d| d.query_battery());
        match answer {
            Some(Ok(Some(b))) => {
                let v = (b.percent, b.charging);
                if self.last != Some(v) {
                    crate::log::line(&format!("mouse: {}% charging={}", b.percent, b.charging));
                }
                self.last = Some(v);
                self.last_ok = Some(Instant::now());
                self.battery.sample(Instant::now(), b.percent, b.charging);
                if b.charging {
                    self.settle_until = None; // charging detected, back to the normal pace
                }
                let wait = if settling && !b.charging { MOUSE_SETTLE_RETRY } else { MOUSE_POLL };
                self.next_poll = Instant::now() + wait;
            }
            Some(Ok(None)) => {
                self.next_poll = Instant::now() + if settling { MOUSE_SETTLE_RETRY } else { MOUSE_RETRY };
            }
            Some(Err(_)) | None => {
                crate::log::line("mouse: receiver gone");
                self.dev = None;
                self.last = None;
                self.last_ok = None;
                self.battery.reset();
            }
        }
    }

    fn reading(&self) -> Reading {
        let mut r = Reading { name: self.name.clone(), present: self.dev.is_some(), ..Default::default() };
        match self.last_ok {
            Some(t) if self.last.is_some() => {
                let age = t.elapsed();
                r.apply(self.battery.view());
                r.stale = age >= MOUSE_STALE_AFTER;
                // Don't keep claiming "charging" long after we last heard from the mouse.
                r.charge_unknown = r.charging && age >= Duration::from_secs(3 * 60);
                r.charging &= !r.charge_unknown;
                if r.stale {
                    r.hours_left = None;
                    r.status = format!("no answer for {} min, last reading", age.as_secs() / 60);
                }
            }
            _ => r.status = "move the mouse to read it".into(),
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_headset_is_rechecked_once_then_at_the_normal_pace() {
        let mut h = HeadsetPoller::new();
        let now = Instant::now();
        let scheduled = now + HEADSET_POLL;

        h.next_poll = scheduled;
        h.no_answer(now);
        assert!(h.off && h.stale_handle);
        assert_eq!(h.next_poll, now); // could be a deaf handle: ask again on a fresh one

        h.next_poll = scheduled;
        h.no_answer(now);
        assert!(h.off && h.stale_handle);
        assert_eq!(h.next_poll, scheduled); // really off
    }
}
