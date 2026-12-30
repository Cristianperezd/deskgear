//! Which notifications to show and when. No Win32 here: `tray.rs` displays them.

use crate::devices::Reading;
use crate::win;
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Balloon {
    pub title: &'static str,
    pub text: String,
    pub warning: bool,
    /// Clicking it opens the update dialog.
    pub offers_update: bool,
    /// Icon to show it on, if visible.
    pub slot: usize,
}

/// Pause between two notifications, on top of the time each one stays on screen.
const GAP: Duration = Duration::from_secs(2);

/// Shows notifications one at a time, in order.
#[derive(Default)]
pub struct Queue {
    waiting: VecDeque<Balloon>,
    /// The last one shown, and when.
    last: Option<(Instant, Balloon)>,
}

impl Queue {
    pub fn push(&mut self, b: Balloon) {
        if !self.waiting.contains(&b) {
            self.waiting.push_back(b);
        }
    }

    /// The notification to show now, if any. `on_screen`: how long each one stays visible.
    pub fn next(&mut self, now: Instant, on_screen: Duration) -> Option<Balloon> {
        if self.last.as_ref().is_some_and(|(t, _)| now.saturating_duration_since(*t) < on_screen + GAP) {
            return None;
        }
        let b = self.waiting.pop_front()?;
        self.last = Some((now, b.clone()));
        Some(b)
    }

    /// Whether a click belongs to an update notification (it is about the last one shown).
    pub fn offers_update(&self) -> bool {
        self.last.as_ref().is_some_and(|(_, b)| b.offers_update)
    }
}

/// Low battery warning levels offered in the menu.
pub const LOW_LEVELS: [u8; 4] = [10, 15, 20, 30];
const LOW_DEFAULT: u8 = 15;
/// A level has to move by more than this to start a new cycle. Smaller changes are noise in
/// the voltage, or a short stay on the charger.
const NEW_CYCLE: u8 = 5;

/// `off`, or one of `LOW_LEVELS`; anything else is the default.
fn parse_low_level(value: Option<&str>) -> Option<u8> {
    match value {
        Some("off") => None,
        v => LOW_LEVELS.into_iter().find(|l| v == Some(&l.to_string())).or(Some(LOW_DEFAULT)),
    }
}

/// A reading that says something about the real battery level.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    percent: u8,
    charging: bool,
}

/// `None` when the figure can't be used: missing, old, inflated by the charger or still
/// settling after it, or from a device that may or may not still be on its charger.
fn sample(r: &Reading) -> Option<Sample> {
    let usable = !(r.stale || r.charge_unknown || r.bolt || r.settling);
    r.percent.filter(|_| usable).map(|percent| Sample { percent, charging: r.charging })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Low,
    Charged,
}

/// What has been announced for a device.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Announced {
    /// The low battery warning was shown; holds the lowest level seen since.
    low: Option<u8>,
    charged: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct State {
    announced: Announced,
    /// The previous sample was charging. Not saved.
    was_charging: bool,
}

impl State {
    /// Decides what to announce, once per discharge or charge.
    fn step(&mut self, s: Sample, low_level: Option<u8>, charged_on: bool) -> Option<Event> {
        let a = &mut self.announced;
        // A clear rise means it was charged. A warning given at a higher level than the one
        // chosen now doesn't count either.
        a.low = a
            .low
            .filter(|&min| s.percent <= min.saturating_add(NEW_CYCLE) && low_level.is_none_or(|l| min <= l))
            .map(|min| min.min(s.percent));
        a.charged &= s.percent >= 100 - NEW_CYCLE;
        // Also right after charging, in case the mouse stops reporting it once full.
        let on_charger = s.charging || self.was_charging;
        self.was_charging = s.charging;

        if !s.charging && a.low.is_none() && low_level.is_some_and(|l| s.percent <= l) {
            a.low = Some(s.percent);
            return Some(Event::Low);
        }
        if charged_on && on_charger && !a.charged && s.percent == 100 {
            a.charged = true;
            return Some(Event::Charged);
        }
        None
    }
}

/// `notified.txt`: one `<lowest level or -> <charged 0/1> <device name>` line per device.
fn parse_states(text: &str) -> BTreeMap<String, State> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.splitn(3, ' ');
            let low = f.next()?.parse().ok().filter(|p| *p <= 100);
            let charged = f.next()? == "1";
            let state = State { announced: Announced { low, charged }, was_charging: false };
            Some((f.next()?.to_string(), state))
        })
        .collect()
}

fn format_states(states: &BTreeMap<String, State>) -> String {
    states
        .iter()
        .filter(|(_, s)| s.announced != Announced::default())
        .map(|(name, State { announced: a, .. })| {
            let low = a.low.map_or("-".into(), |p| p.to_string());
            format!("{low} {} {name}\n", a.charged as u8)
        })
        .collect()
}

/// The user's choices, and what was already announced (kept in `notified.txt` next to the
/// exe, so a restart doesn't repeat it).
pub struct Notifier {
    pub low_level: Option<u8>,
    pub charged: bool,
    states: BTreeMap<String, State>,
}

impl Notifier {
    pub fn load() -> Self {
        let settings = win::read_settings();
        let states = Self::path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        Notifier {
            low_level: parse_low_level(win::setting(&settings, "low_battery").as_deref()),
            charged: win::setting(&settings, "notify_charged").as_deref() == Some("true"),
            states: parse_states(&states),
        }
    }

    fn path() -> Option<std::path::PathBuf> {
        Some(std::env::current_exe().ok()?.with_file_name("notified.txt"))
    }

    pub fn set_low_level(&mut self, level: Option<u8>) {
        self.low_level = level;
        win::save_setting("low_battery", &level.map_or("off".into(), |l| l.to_string()));
    }

    pub fn set_charged(&mut self, on: bool) {
        self.charged = on;
        win::save_setting("notify_charged", &on.to_string());
    }

    /// The notification this reading calls for, if any.
    pub fn check(&mut self, r: &Reading, slot: usize) -> Option<Balloon> {
        let s = sample(r)?;
        let state = self.states.entry(r.name.clone()).or_default();
        let before = state.announced;
        let event = state.step(s, self.low_level, self.charged);
        if state.announced != before {
            if let Some(path) = Self::path() {
                let _ = std::fs::write(path, format_states(&self.states));
            }
        }
        let text = format!("{} is at {}%", r.name, s.percent);
        event.map(|e| match e {
            Event::Low => Balloon { title: "Battery low", text, warning: true, slot, ..Default::default() },
            Event::Charged => Balloon { title: "Battery charged", text, slot, ..Default::default() },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds `(percent, charging)` samples and returns the position and kind of each event.
    fn run(state: &mut State, low_level: Option<u8>, samples: &[(u8, bool)]) -> Vec<(usize, Event)> {
        let step = |(i, &(percent, charging))| Some((i, state.step(Sample { percent, charging }, low_level, true)?));
        samples.iter().enumerate().filter_map(step).collect()
    }

    fn restart(state: State) -> State {
        let states = BTreeMap::from([("PRO X 2 LIGHTSPEED".to_string(), state)]);
        parse_states(&format_states(&states)).remove("PRO X 2 LIGHTSPEED").unwrap_or_default()
    }

    #[test]
    fn low_level_setting() {
        assert_eq!(parse_low_level(None), Some(15));
        assert_eq!(parse_low_level(Some("off")), None);
        for l in LOW_LEVELS {
            assert_eq!(parse_low_level(Some(&l.to_string())), Some(l));
        }
        for bad in ["", "12", "0", "200", "yes", "015"] {
            assert_eq!(parse_low_level(Some(bad)), Some(15), "{bad}");
        }
    }

    #[test]
    fn warns_once_per_discharge() {
        let mut s = State::default();
        let d = |p| (p, false);
        assert_eq!(run(&mut s, Some(15), &[d(17), d(16), d(15), d(14), d(16), d(18), d(15), d(9)]), [(2, Event::Low)]);
        // Charged, then low again.
        assert_eq!(run(&mut s, Some(15), &[(9, true), (60, true), d(60), d(15), d(14)]), [(3, Event::Low)]);
    }

    #[test]
    fn warning_is_not_repeated_after_a_restart() {
        let mut s = State::default();
        assert_eq!(run(&mut s, Some(15), &[(15, false), (12, false)]).len(), 1);
        s = restart(s);
        // The first reading after a restart can be a little higher.
        assert_eq!(run(&mut s, Some(15), &[(16, false), (14, false), (11, false)]), []);
        // Charged while the app wasn't running.
        s = restart(s);
        assert_eq!(run(&mut s, Some(15), &[(80, false), (15, false)]), [(1, Event::Low)]);
    }

    #[test]
    fn touching_the_charger_does_not_repeat_the_warning() {
        let mut s = State::default();
        let samples = [(12, false), (12, true), (12, false), (13, true), (13, false)];
        assert_eq!(run(&mut s, Some(15), &samples), [(0, Event::Low)]);
        // A short charge that still ends below the level is a new discharge.
        assert_eq!(run(&mut s, Some(15), &[(3, false), (10, true), (10, false)]), [(2, Event::Low)]);
    }

    #[test]
    fn changing_the_level() {
        let mut s = State::default();
        assert_eq!(run(&mut s, None, &[(25, false), (5, false)]), []);
        s = State::default();
        assert_eq!(run(&mut s, Some(30), &[(30, false), (25, false)]), [(0, Event::Low)]);
        // Lowered: the new level still warns. Raised again below it: already warned.
        assert_eq!(run(&mut s, Some(10), &[(24, false), (10, false)]), [(1, Event::Low)]);
        assert_eq!(run(&mut s, Some(20), &[(10, false)]), []);
    }

    #[test]
    fn charged_is_announced_once_per_charge() {
        let mut s = State::default();
        assert_eq!(run(&mut s, Some(15), &[(98, true), (99, true), (100, true), (99, true), (100, true)]), [(2, Event::Charged)]);
        s = restart(s);
        assert_eq!(run(&mut s, Some(15), &[(100, true), (100, false), (98, false), (100, true)]), []);
        assert_eq!(run(&mut s, Some(15), &[(70, false), (90, true), (100, true)]), [(2, Event::Charged)]);
    }

    #[test]
    fn charged_needs_a_charger_and_the_option() {
        let mut s = State::default();
        assert_eq!(run(&mut s, Some(15), &[(100, false), (100, false)]), []);
        // Lifted before it was full.
        assert_eq!(run(&mut s, Some(15), &[(99, true), (99, false), (100, false)]), []);
        // Charging no longer reported once full.
        assert_eq!(run(&mut s, Some(15), &[(99, true), (100, false)]), [(1, Event::Charged)]);
        s = State::default();
        assert_eq!(s.step(Sample { percent: 100, charging: true }, Some(15), false), None);
    }

    #[test]
    fn unreliable_readings_are_skipped() {
        let r = Reading { percent: Some(100), ..Default::default() };
        assert_eq!(sample(&r), Some(Sample { percent: 100, charging: false }));
        assert_eq!(sample(&Reading { charging: true, bolt: true, ..r.clone() }), None); // headset on the cable
        assert_eq!(sample(&Reading { settling: true, ..r.clone() }), None);
        assert_eq!(sample(&Reading { stale: true, ..r.clone() }), None);
        assert_eq!(sample(&Reading { charge_unknown: true, ..r.clone() }), None);
        assert_eq!(sample(&Reading { percent: None, ..r }), None); // off or disconnected
    }

    #[test]
    fn damaged_state_file_is_ignored() {
        assert_eq!(parse_states("\nnonsense\n12\n- 0").len(), 0);
        assert_eq!(parse_states("250 1 Mouse")["Mouse"].announced, Announced { low: None, charged: true });
    }

    #[test]
    fn notifications_wait_for_the_one_on_screen() {
        let (t0, five) = (Instant::now(), Duration::from_secs(5));
        let update = Balloon { title: "update", offers_update: true, ..Default::default() };
        let low = Balloon { title: "low", ..Default::default() };
        let mut q = Queue::default();
        q.push(update.clone());
        q.push(low.clone());
        q.push(low.clone()); // already waiting

        assert_eq!(q.next(t0, five), Some(update));
        assert_eq!(q.next(t0 + five, five), None);
        assert!(q.offers_update());
        assert_eq!(q.next(t0 + five + GAP, five), Some(low));
        assert!(!q.offers_update());
        assert_eq!(q.next(t0 + 3 * five, five), None);
    }
}
