//! Notification-area UI: one icon per device (headset, mouse, microphone), tooltips,
//! right-click menu and the low-battery balloon.

use crate::bluetooth;
use crate::devices::{Reading, Shared};
use crate::icon::{self, Kind, LOW};
use crate::mic::MicState;
use crate::win::{self, fill, wide};
use ab_glyph::FontVec;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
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
    low_warned: bool,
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

        let slot = |id| Slot { id, added: false, shown: None, hicon: null_mut(), low_warned: false };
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
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                _ => {}
            }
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

unsafe fn show_menu(hwnd: HWND) {
    let Some(lines) = with_app(|a| a.menu_lines()) else { return };
    let m = CreatePopupMenu();
    for l in &lines {
        AppendMenuW(m, MF_STRING | MF_DISABLED, 0, wide(l).as_ptr());
    }
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    AppendMenuW(m, MF_STRING, ID_REFRESH as usize, wide("Refresh now").as_ptr());
    let check = if win::autostart_enabled() { MF_CHECKED } else { MF_UNCHECKED };
    AppendMenuW(m, MF_STRING | check, ID_STARTUP as usize, wide("Start with Windows").as_ptr());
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
        if self.tick.is_multiple_of(30) {
            self.bt = bluetooth::read();
        }
        self.light = win::taskbar_is_light();
        self.size = icon_size();
        self.update();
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

        // Low-battery balloon, once per discharge.
        let Some(r) = r else { return };
        let (hwnd, slot) = (self.hwnd, &mut self.slots[i]);
        if let Some(p) = r.percent.filter(|_| !r.stale) {
            if p <= LOW && !r.charging && !slot.low_warned && slot.added {
                slot.low_warned = true;
                let mut b = base_nid(hwnd, slot.id);
                b.uFlags = NIF_INFO;
                b.dwInfoFlags = NIIF_WARNING;
                fill(&mut b.szInfoTitle, "Battery low");
                fill(&mut b.szInfo, &format!("{} is at {}%", r.name, p));
                unsafe { Shell_NotifyIconW(NIM_MODIFY, &b) };
            }
            if r.charging || p > LOW + 5 {
                slot.low_warned = false;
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
