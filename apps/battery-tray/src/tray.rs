//! Notification-area UI: one icon per device (headset, mouse, microphone), tooltips,
//! right-click menu and notifications.

use crate::bluetooth;
use crate::devices::{Reading, Shared};
use crate::icon::{self, Kind};
use crate::mic::MicState;
use crate::notify::{Balloon, Notifier, Queue, LOW_LEVELS};
use crate::update::{self, format_version, Release};
use crate::win::{self, fill, wide};
use ab_glyph::FontVec;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const TIMER_SLOW: usize = 1; // batteries, theme, Bluetooth
const TIMER_FAST: usize = 2; // microphone mute
const ID_REFRESH: i32 = 1;
const ID_STARTUP: i32 = 2;
const ID_EXIT: i32 = 3;
const ID_UPDATE: i32 = 4;
const ID_NOTES: i32 = 5;
const ID_CHECK: i32 = 6;
const ID_AUTO_CHECK: i32 = 7;
const ID_CHARGED: i32 = 8;
/// First of the low battery levels: this one is off, then one per `LOW_LEVELS`.
const ID_LOW_OFF: i32 = 20;
const ID_LOW_LAST: i32 = ID_LOW_OFF + LOW_LEVELS.len() as i32;

/// Posted by the update thread: check finished (`wparam` 1 = asked from the menu).
const WM_UPDATE_CHECKED: u32 = WM_APP + 2;
/// Posted by the update thread: the new exe is in place (`wparam` 1) or the update failed (0).
const WM_UPDATE_DONE: u32 = WM_APP + 3;
const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;

const REPO: &str = "Cristianperezd/deskgear";
const EXE_ASSET: &str = "deskgear-battery.exe";
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(15);
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Single-instance mutex, released right before an update starts the new version.
pub static SINGLE_INSTANCE: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());

const HEADSET: usize = 0;
const MOUSE: usize = 1;
const MIC: usize = 2;

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut b| b.as_mut().map(f)))
}

struct Slot {
    id: u32,
    added: bool,
    /// Fingerprint of what's currently shown, to skip redundant redraws.
    shown: Option<String>,
    hicon: HICON,
}

struct App {
    hwnd: HWND,
    shared: Arc<Shared>,
    mic: Arc<Mutex<MicState>>,
    font: Option<FontVec>,
    icon_font: Option<FontVec>,
    bt: Vec<Reading>,
    slots: [Slot; 3],
    tick: u32,
    light: bool,
    size: u32,
    updates: Updates,
    notifier: Notifier,
    balloons: Queue,
}

/// State of the update check, shared with its background thread.
struct Updates {
    available: Arc<Mutex<Option<Release>>>,
    /// Error of the last manual check or update, shown in a balloon.
    error: Arc<Mutex<Option<String>>>,
    busy: Arc<AtomicBool>,
    auto: bool,
    next_auto: Instant,
    /// Newest version a balloon was already shown for, so it's announced once.
    announced: Option<update::Version>,
}

pub fn run(shared: Arc<Shared>, mic: Arc<Mutex<MicState>>) {
    unsafe {
        let hinst = GetModuleHandleW(null());
        let class = wide("DeskgearBatteryTray");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = hinst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), hinst, null());
        TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);

        let slot = |id| Slot { id, added: false, shown: None, hicon: null_mut() };
        let app = App {
            hwnd,
            shared,
            mic,
            font: icon::load_font(),
            icon_font: icon::load_icon_font(),
            bt: bluetooth::read(),
            slots: [slot(1), slot(2), slot(3)],
            tick: 0,
            light: win::taskbar_is_light(),
            size: icon_size(),
            updates: Updates {
                available: Arc::new(Mutex::new(None)),
                error: Arc::new(Mutex::new(None)),
                busy: Arc::new(AtomicBool::new(false)),
                auto: win::setting(&win::read_settings(), "check_updates").as_deref() != Some("false"),
                next_auto: Instant::now() + FIRST_CHECK_AFTER,
                announced: None,
            },
            notifier: Notifier::load(),
            balloons: Queue::default(),
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        SetTimer(hwnd, TIMER_SLOW, 1000, None);
        SetTimer(hwnd, TIMER_FAST, 200, None);
        with_app(|a| a.update());

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn icon_size() -> u32 {
    unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wp == TIMER_FAST {
                with_app(|a| a.update_mic());
            } else {
                with_app(|a| a.on_timer());
            }
            0
        }
        WM_TRAY => {
            match (lp & 0xFFFF) as u32 {
                WM_LBUTTONUP => {
                    with_app(|a| a.refresh());
                }
                NIN_BALLOONUSERCLICK => {
                    let release = with_app(|a| if a.balloons.offers_update() { a.updates.available.lock().unwrap().clone() } else { None });
                    if let Some(Some(r)) = release {
                        confirm_update(hwnd, r);
                    }
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_UPDATE_CHECKED => {
            with_app(|a| a.on_update_checked(wp == 1));
            0
        }
        WM_UPDATE_DONE => {
            if wp == 1 {
                restart();
            }
            with_app(|a| {
                let e = a.updates.error.lock().unwrap().take().unwrap_or_default();
                a.balloon(Balloon { title: "Update failed", text: e, warning: true, ..Default::default() });
            });
            0
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            // Explorer restarted: our icons are gone, add them again.
            with_app(|a| {
                for s in a.slots.iter_mut() {
                    s.added = false;
                    s.shown = None;
                }
                a.update();
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn describe(r: &Reading) -> String {
    match r.percent {
        Some(p) if r.bolt => format!("{}: charging (reads {}%, too high while plugged in)", r.name, p),
        Some(p) => {
            let mut s = format!("{}: {}%", r.name, p);
            if r.charging {
                s += " (charging)";
            } else if r.stale {
                s += &format!(" ({})", r.status);
            } else if r.settling {
                s += ", settling after unplugging";
            } else if let Some((h, learned)) = r.hours_left {
                s += &format!(", ~{} left", hours(h));
                if learned {
                    s += " (from your usage)";
                }
            }
            s
        }
        None => format!("{}: {}", r.name, r.status),
    }
}

fn hours(h: f32) -> String {
    if h < 1.0 {
        format!("{} min", ((h * 60.0).round() as u32).max(1))
    } else if h < 10.0 {
        format!("{:.1} h", h)
    } else {
        format!("{} h", h.round() as u32)
    }
}

fn describe_mic(m: &MicState) -> String {
    let state = if !m.in_use {
        "not in use"
    } else if m.windows_muted {
        "MUTED (in Windows)"
    } else if m.muted {
        "MUTED"
    } else {
        "live"
    };
    format!("{}: {}", m.name, state)
}

unsafe fn notifications_menu(low: Option<u8>, charged: bool) -> HMENU {
    let m = CreatePopupMenu();
    AppendMenuW(m, MF_STRING, ID_LOW_OFF as usize, wide("Low battery: off").as_ptr());
    let mut current = ID_LOW_OFF;
    for (id, level) in (ID_LOW_OFF + 1..).zip(LOW_LEVELS) {
        AppendMenuW(m, MF_STRING, id as usize, wide(&format!("Low battery: {level}%")).as_ptr());
        if low == Some(level) {
            current = id;
        }
    }
    CheckMenuRadioItem(m, ID_LOW_OFF as u32, ID_LOW_LAST as u32, current as u32, MF_BYCOMMAND);
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    let check = if charged { MF_CHECKED } else { MF_UNCHECKED };
    AppendMenuW(m, MF_STRING | check, ID_CHARGED as usize, wide("Mouse charged").as_ptr());
    m
}

unsafe fn show_menu(hwnd: HWND) {
    let Some(lines) = with_app(|a| a.menu_lines()) else { return };
    let m = CreatePopupMenu();
    for l in &lines {
        AppendMenuW(m, MF_STRING | MF_DISABLED, 0, wide(l).as_ptr());
    }
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    let (available, auto, busy) =
        with_app(|a| (a.updates.available.lock().unwrap().clone(), a.updates.auto, a.updates.busy.load(Ordering::Relaxed))).unwrap_or((None, false, false));
    if let Some(r) = &available {
        let v = format_version(r.version);
        AppendMenuW(m, MF_STRING, ID_UPDATE as usize, wide(&format!("Update to {v}")).as_ptr());
        AppendMenuW(m, MF_STRING, ID_NOTES as usize, wide(&format!("What's new in {v}")).as_ptr());
        AppendMenuW(m, MF_SEPARATOR, 0, null());
    }
    AppendMenuW(m, MF_STRING, ID_REFRESH as usize, wide("Refresh now").as_ptr());
    let check = if win::autostart_enabled() { MF_CHECKED } else { MF_UNCHECKED };
    AppendMenuW(m, MF_STRING | check, ID_STARTUP as usize, wide("Start with Windows").as_ptr());
    let (low, charged) = with_app(|a| (a.notifier.low_level, a.notifier.charged)).unwrap_or_default();
    AppendMenuW(m, MF_POPUP, notifications_menu(low, charged) as usize, wide("Battery notifications").as_ptr());
    let check_label = format!("Check for updates now (v{})", env!("CARGO_PKG_VERSION"));
    AppendMenuW(m, MF_STRING | if busy { MF_GRAYED } else { 0 }, ID_CHECK as usize, wide(&check_label).as_ptr());
    let auto_flag = if auto { MF_CHECKED } else { MF_UNCHECKED };
    AppendMenuW(m, MF_STRING | auto_flag, ID_AUTO_CHECK as usize, wide("Check for updates daily").as_ptr());
    AppendMenuW(m, MF_STRING, ID_EXIT as usize, wide("Exit").as_ptr());

    let mut pt: POINT = std::mem::zeroed();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(m);

    match cmd {
        ID_REFRESH => {
            with_app(|a| a.refresh());
        }
        ID_STARTUP => win::set_autostart(!win::autostart_enabled()),
        ID_UPDATE => {
            if let Some(r) = available {
                confirm_update(hwnd, r);
            }
        }
        ID_NOTES => {
            if let Some(r) = available {
                let _ = std::process::Command::new("explorer").arg(r.page_url()).spawn();
            }
        }
        ID_CHECK => {
            with_app(|a| a.check_updates(true));
        }
        ID_AUTO_CHECK => {
            with_app(|a| {
                a.updates.auto = !a.updates.auto;
                win::save_setting("check_updates", &a.updates.auto.to_string());
            });
        }
        ID_CHARGED => {
            with_app(|a| a.notifier.set_charged(!a.notifier.charged));
        }
        ID_LOW_OFF..=ID_LOW_LAST => {
            let level = LOW_LEVELS.iter().copied().nth((cmd - ID_LOW_OFF - 1) as usize);
            with_app(|a| a.notifier.set_low_level(level));
        }
        ID_EXIT => {
            with_app(|a| a.remove_all());
            std::process::exit(0);
        }
        _ => {}
    }
}

impl App {
    fn on_timer(&mut self) {
        self.tick += 1;
        if self.updates.auto && Instant::now() >= self.updates.next_auto {
            self.updates.next_auto = Instant::now() + CHECK_EVERY;
            self.check_updates(false);
        }
        if self.tick.is_multiple_of(30) {
            self.bt = bluetooth::read();
        }
        self.light = win::taskbar_is_light();
        self.size = icon_size();
        self.update();
        self.show_next_balloon();
    }

    fn refresh(&mut self) {
        self.shared.refresh.store(true, Ordering::Relaxed);
        self.bt = bluetooth::read();
        self.update();
    }

    fn readings(&self) -> [Option<Reading>; 2] {
        let headset = self.shared.headset.lock().unwrap().clone();
        let mouse = self.shared.mouse.lock().unwrap().clone();
        let bt_headset = self.bt.iter().find(|b| !b.name.to_lowercase().contains("controller"));
        let headset = if headset.percent.is_some() {
            Some(headset)
        } else if let Some(b) = bt_headset {
            Some(b.clone())
        } else if headset.present {
            Some(headset)
        } else {
            None
        };
        [headset, mouse.present.then_some(mouse)]
    }

    fn menu_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let [h, m] = self.readings();
        for r in [h, m].into_iter().flatten() {
            lines.push(describe(&r));
        }
        for b in &self.bt {
            if !lines.iter().any(|l| l.starts_with(&format!("{}:", b.name))) {
                lines.push(format!("{} (Bluetooth)", describe(b)));
            }
        }
        let mic = self.mic.lock().unwrap().clone();
        if mic.present {
            lines.push(describe_mic(&mic));
        }
        if lines.is_empty() {
            lines.push("No supported device found".into());
        }
        lines
    }

    fn update(&mut self) {
        let [headset, mouse] = self.readings();
        self.update_battery(HEADSET, Kind::Headset, headset);
        self.update_battery(MOUSE, Kind::Mouse, mouse);
        self.update_mic();
    }

    fn update_mic(&mut self) {
        let m = self.mic.lock().unwrap().clone();
        if !(m.present && m.in_use) {
            self.show(MIC, None);
            return;
        }
        let key = format!("{}|{}|{}|{}|{}", m.name, m.muted, m.windows_muted, self.light, self.size);
        if self.is_shown(MIC, &key) {
            return;
        }
        let pixels = icon::render_mic(self.icon_font.as_ref(), self.font.as_ref(), m.muted, self.light, self.size);
        self.show(MIC, Some((key, pixels, describe_mic(&m))));
    }

    fn is_shown(&self, i: usize, key: &str) -> bool {
        self.slots[i].added && self.slots[i].shown.as_deref() == Some(key)
    }

    fn update_battery(&mut self, i: usize, kind: Kind, r: Option<Reading>) {
        match &r {
            None => self.show(i, None),
            Some(r) => {
                let key = format!("{r:?}|{}|{}", self.light, self.size);
                if !self.is_shown(i, &key) {
                    let pixels = icon::render(self.font.as_ref(), r, kind, self.light, self.size);
                    self.show(i, Some((key, pixels, describe(r))));
                }
            }
        }

        let Some(r) = r else { return };
        if self.slots[i].added {
            if let Some(b) = self.notifier.check(&r, i) {
                self.balloon(b);
            }
        }
    }

    /// Adds, updates or removes a tray icon. `content` = (fingerprint, BGRA pixels, tooltip).
    fn show(&mut self, i: usize, content: Option<(String, Vec<u8>, String)>) {
        let (hwnd, size) = (self.hwnd, self.size);
        let slot = &mut self.slots[i];
        let Some((key, pixels, tip)) = content else {
            if slot.added {
                let nid = base_nid(hwnd, slot.id);
                unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
                slot.added = false;
                slot.shown = None;
            }
            return;
        };
        let hicon = win::make_icon(&pixels, size);
        let mut nid = base_nid(hwnd, slot.id);
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = hicon;
        fill(&mut nid.szTip, &tip);
        unsafe {
            if !slot.added || Shell_NotifyIconW(NIM_MODIFY, &nid) == 0 {
                slot.added = Shell_NotifyIconW(NIM_ADD, &nid) != 0;
            }
            if !slot.hicon.is_null() {
                DestroyIcon(slot.hicon);
            }
        }
        slot.hicon = hicon;
        slot.shown = Some(key);
    }

    /// Looks for a newer release on a background thread; the result comes back as
    /// `WM_UPDATE_CHECKED`.
    fn check_updates(&mut self, manual: bool) {
        if self.updates.busy.swap(true, Ordering::Relaxed) {
            return;
        }
        let (available, error, busy) = (self.updates.available.clone(), self.updates.error.clone(), self.updates.busy.clone());
        let hwnd = self.hwnd as isize;
        std::thread::spawn(move || {
            match update::check(REPO) {
                Ok(r) => *available.lock().unwrap() = r,
                Err(e) => *error.lock().unwrap() = Some(e),
            }
            busy.store(false, Ordering::Relaxed);
            unsafe { PostMessageW(hwnd as HWND, WM_UPDATE_CHECKED, manual as usize, 0) };
        });
    }

    fn on_update_checked(&mut self, manual: bool) {
        let error = self.updates.error.lock().unwrap().take();
        let available = self.updates.available.lock().unwrap().clone();
        match (available, error) {
            (_, Some(e)) if manual => self.balloon(Balloon { title: "Could not check for updates", text: e, warning: true, ..Default::default() }),
            (Some(r), _) if manual || self.updates.announced != Some(r.version) => {
                self.updates.announced = Some(r.version);
                let text = format!("Version {} is available. Click here, or use the menu, to update.", format_version(r.version));
                self.balloon(Balloon { title: "deskgear update", text, offers_update: true, ..Default::default() });
            }
            (None, None) if manual => {
                let text = format!("deskgear {} is the latest version.", env!("CARGO_PKG_VERSION"));
                self.balloon(Balloon { title: "Up to date", text, ..Default::default() });
            }
            _ => {}
        }
    }

    /// Queues a notification: Windows replaces the one on screen when another arrives.
    fn balloon(&mut self, b: Balloon) {
        self.balloons.push(b);
        self.show_next_balloon();
    }

    /// Shows the next queued notification once the previous one has had its time, on its
    /// device's icon or else the first visible one (there must be one to anchor it).
    fn show_next_balloon(&mut self) {
        let Some(visible) = self.slots.iter().position(|s| s.added) else { return };
        let Some(next) = self.balloons.next(Instant::now(), win::notification_time()) else { return };
        let slot = if self.slots[next.slot].added { next.slot } else { visible };
        let mut b = base_nid(self.hwnd, self.slots[slot].id);
        b.uFlags = NIF_INFO;
        b.dwInfoFlags = if next.warning { NIIF_WARNING } else { NIIF_INFO };
        fill(&mut b.szInfoTitle, next.title);
        fill(&mut b.szInfo, &next.text);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &b) };
    }

    fn remove_all(&mut self) {
        for s in &self.slots {
            if s.added {
                let nid = base_nid(self.hwnd, s.id);
                unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
            }
        }
    }
}

fn base_nid(hwnd: HWND, id: u32) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = id;
    nid
}

/// Asks before updating, then downloads and swaps the exe on a background thread; the result
/// comes back as `WM_UPDATE_DONE`.
fn confirm_update(hwnd: HWND, r: Release) {
    let busy = with_app(|a| a.updates.busy.clone());
    let Some(busy) = busy else { return };
    let text = format!(
        "Update deskgear from {} to {}?\n\nThe new version is downloaded from GitHub, checked against its published checksum, and the app restarts. Your settings and learned battery rates are kept.",
        env!("CARGO_PKG_VERSION"),
        format_version(r.version)
    );
    let answer = unsafe { MessageBoxW(hwnd, wide(&text).as_ptr(), wide("deskgear update").as_ptr(), MB_YESNO | MB_ICONQUESTION) };
    if answer != IDYES || busy.swap(true, Ordering::Relaxed) {
        return;
    }
    let error = with_app(|a| a.updates.error.clone());
    let Some(error) = error else { return };
    let hwnd = hwnd as isize;
    std::thread::spawn(move || {
        let result = r.download_verified(EXE_ASSET).and_then(|bytes| update::replace_running_exe(&bytes));
        let ok = match result {
            Ok(_) => true,
            Err(e) => {
                *error.lock().unwrap() = Some(e);
                busy.store(false, Ordering::Relaxed);
                false
            }
        };
        unsafe { PostMessageW(hwnd as HWND, WM_UPDATE_DONE, ok as usize, 0) };
    });
}

/// Hands over to the freshly installed exe: icons removed, single-instance mutex released.
fn restart() -> ! {
    with_app(|a| a.remove_all());
    let mutex = SINGLE_INSTANCE.swap(null_mut(), Ordering::Relaxed);
    if !mutex.is_null() {
        unsafe { CloseHandle(mutex) };
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).spawn();
    }
    std::process::exit(0);
}
