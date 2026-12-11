//! Polling and state for the supported devices. All HID I/O happens on one background thread
//! that owns the device handles; the UI thread only reads the published `Reading`s.
//! The protocols themselves live in the `logitech-centurion` and `mchose-hid` crates.

use hidapi::HidApi;
use logitech_centurion::{Event, Headset};
use mchose_hid::Receiver;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

const HEADSET_POLL: Duration = Duration::from_secs(60);
const RESCAN: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Reading {
    pub name: String,
    /// The receiver/device is plugged in; when false the tray icon is hidden.
    pub present: bool,
    pub percent: Option<u8>,
    pub charging: bool,
    /// `percent` is the last known value; the device hasn't answered for a long time.
    pub stale: bool,
    /// Human-readable state shown when there is no (fresh) percentage.
    pub status: String,
    /// Rated battery life, used for a rough "time left" estimate.
    pub rated_hours: Option<u32>,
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

    loop {
        let now = Instant::now();
        if (headset.dev.is_none() || mouse.dev.is_none()) && last_scan.map_or(true, |t| now - t >= RESCAN) {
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
    percent: Option<u8>,
    charging: bool,
    off: bool,
}

impl HeadsetPoller {
    fn new() -> Self {
        HeadsetPoller { dev: None, next_poll: Instant::now(), pending_since: None, percent: None, charging: false, off: false }
    }

    fn attach(&mut self, dev: Option<Headset>) {
        if dev.is_some() {
            self.dev = dev;
            self.next_poll = Instant::now();
            self.pending_since = None;
            self.off = false;
        }
    }

    fn tick(&mut self) {
        let Some(dev) = &self.dev else { return };
        let now = Instant::now();
        if now >= self.next_poll {
            self.next_poll = now + HEADSET_POLL;
            if dev.request_battery().is_err() {
                self.disconnect();
                return;
            }
            self.pending_since.get_or_insert(now);
        }

        match dev.read_event(200) {
            Ok(Some(Event::Battery(b))) => {
                self.percent = Some(b.percent);
                self.charging = b.charging;
                self.off = false;
                self.pending_since = None;
            }
            Ok(Some(Event::PoweredOff)) => {
                self.off = true;
                self.percent = None;
            }
            Ok(Some(Event::PoweredOn)) => self.next_poll = Instant::now() + Duration::from_millis(1500),
            Ok(None) => {}
            Err(_) => {
                self.disconnect();
                return;
            }
        }

        // The receiver acks requests itself; no battery reply means the headset is off.
        if self.pending_since.map_or(false, |t| t.elapsed() > Duration::from_secs(5)) {
            self.pending_since = None;
            self.off = true;
            self.percent = None;
        }
    }

    fn disconnect(&mut self) {
        self.dev = None;
        self.percent = None;
        self.pending_since = None;
    }

    fn reading(&self) -> Reading {
        let model = logitech_centurion::MODELS[0];
        let (name, rated) = match &self.dev {
            Some(d) => (d.name(), d.model().rated_hours),
            None => (model.name, model.rated_hours),
        };
        let mut r = Reading { name: name.into(), present: self.dev.is_some(), rated_hours: Some(rated), ..Default::default() };
        match self.percent {
            Some(p) if !self.off => {
                r.percent = Some(p);
                r.charging = self.charging;
            }
            _ => r.status = if self.off { "off" } else { "reading..." }.into(),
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
            let reading_old = self.last_ok.map_or(true, |t| now - t >= MOUSE_POLL);
            // Moving while "charging" means it was just lifted off the dock.
            let lifted = self.last.map_or(false, |(_, c)| c) && now - self.last_query >= MOUSE_SETTLE_RETRY;
            if reading_old || lifted {
                self.next_poll = now; // mouse is talking right now: best moment to ask
            }
        } else if self.moved_since_query
            && self.last_move.map_or(false, |t| now - t >= Duration::from_secs(1))
            && now - self.last_query >= MOUSE_RETRY
        {
            self.next_poll = now;
            if self.last.map_or(true, |(_, c)| !c) {
                crate::log::line("mouse: put down, polling quickly");
                self.settle_until = Some(now + MOUSE_SETTLE);
            }
        }
        let settling = self.settle_until.map_or(false, |t| now < t);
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
            }
        }
    }

    fn reading(&self) -> Reading {
        let mut r = Reading { name: self.name.clone(), present: self.dev.is_some(), ..Default::default() };
        match (self.last, self.last_ok) {
            (Some((p, c)), Some(t)) => {
                let age = t.elapsed();
                r.percent = Some(p);
                r.stale = age >= MOUSE_STALE_AFTER;
                // Don't keep claiming "charging" long after we last heard from the mouse.
                r.charging = c && age < Duration::from_secs(3 * 60);
                if r.stale {
                    r.status = format!("no answer for {} min, last reading", age.as_secs() / 60);
                }
            }
            _ => r.status = "move the mouse to read it".into(),
        }
        r
    }
}
