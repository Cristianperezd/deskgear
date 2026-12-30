//! Turns raw battery readings into what we show.
//!
//! Headsets and mice estimate their charge from the cell voltage, which is noisy and lies
//! while charging: the charger lifts the voltage, so the number stalls, jumps and reaches
//! 100% early, then sags for a few minutes after unplugging (PRO X 2: 100% plugged in,
//! 86% five minutes later). So:
//!  * while discharging the shown value never goes up; a rise is only believed when it is
//!    large and repeated (a small uptick is just the voltage recovering after a load);
//!  * optionally, while charging the number is replaced by a charging glyph, and after
//!    unplugging the value is flagged as "settling" until it stops moving;
//!  * the real discharge rate is learned from use (only from steady discharging, never from
//!    settling or gaps) and saved, so "time left" stops relying on the rated battery life.

use std::time::{Duration, Instant};

/// How a device's numbers behave; see the module docs.
#[derive(Clone, Copy, Debug)]
pub struct Policy {
    /// Stable id used for the learned-rate file (not shown to the user).
    pub key: &'static str,
    /// Replace the inflated percentage with a charging glyph while charging, and mark the
    /// first minutes after unplugging as "settling".
    pub voltage_lies_when_charging: bool,
    /// Longest gap between two readings that still counts as continuous use for learning.
    pub max_gap: Duration,
    /// Manufacturer-rated battery life, used until enough has been learned.
    pub rated_hours: Option<u32>,
}

/// A rise of at least this many points, seen this many times in a row, is believed.
const RISE_MIN: u8 = 5;
const RISE_TIMES: u8 = 3;
/// Settling ends once the value hasn't moved for SETTLE_QUIET (but not before SETTLE_MIN),
/// or after SETTLE_MAX at the latest.
const SETTLE_MIN: Duration = Duration::from_secs(3 * 60);
const SETTLE_QUIET: Duration = Duration::from_secs(2 * 60);
const SETTLE_MAX: Duration = Duration::from_secs(15 * 60);
/// Learning keeps roughly the last this-many hours of use.
const LEARN_WINDOW_H: f64 = 60.0;
/// Use the learned rate once this much discharge has been observed.
const LEARN_MIN_DROP: f64 = 8.0;
const LEARN_MIN_HOURS: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Discharging,
    Charging,
    Settling { since: Instant, changed: Instant, value: u8 },
}

/// What to display for a device.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// Percentage to show (while charging with `bolt`, the device's own inflated figure).
    pub percent: Option<u8>,
    pub charging: bool,
    /// Draw a charging glyph instead of the number.
    pub bolt: bool,
    /// Just unplugged: the value is still dropping to its real level.
    pub settling: bool,
    /// Estimated hours left, and whether it comes from learned usage (vs. rated life).
    pub hours_left: Option<(f32, bool)>,
}

pub struct Tracker {
    policy: Policy,
    phase: Phase,
    raw: Option<(u8, bool)>,
    shown: Option<u8>,
    rises: u8,
    /// Previous steady-discharge sample, for learning.
    prev: Option<(Instant, u8)>,
    learned: Learned,
}

impl Tracker {
    pub fn new(policy: Policy) -> Self {
        let learned = Learned::load(policy.key);
        Self::with_learned(policy, learned)
    }

    fn with_learned(policy: Policy, learned: Learned) -> Self {
        Tracker { policy, phase: Phase::Discharging, raw: None, shown: None, rises: 0, prev: None, learned }
    }

    pub fn settling(&self) -> bool {
        matches!(self.phase, Phase::Settling { .. })
    }

    /// The device went away (off, unplugged, asleep). Anything may have happened meanwhile,
    /// e.g. it was charged elsewhere, so the next reading starts fresh. The phase is kept: a
    /// headset charged while off and then unplugged still needs to settle.
    pub fn reset(&mut self) {
        self.raw = None;
        self.shown = None;
        self.rises = 0;
        self.prev = None;
    }

    pub fn sample(&mut self, now: Instant, percent: u8, charging: bool) {
        let was_charging = self.phase == Phase::Charging;
        self.raw = Some((percent, charging));

        if charging {
            self.phase = Phase::Charging;
            self.shown = Some(percent);
            self.rises = 0;
            self.prev = None;
            return;
        }

        if was_charging {
            self.phase = if self.policy.voltage_lies_when_charging {
                Phase::Settling { since: now, changed: now, value: percent }
            } else {
                Phase::Discharging
            };
        }

        if let Phase::Settling { since, changed, value } = self.phase {
            let changed = if percent != value { now } else { changed };
            let done = (now - since >= SETTLE_MIN && now - changed >= SETTLE_QUIET) || now - since >= SETTLE_MAX;
            if done {
                crate::log::line(&format!("{}: settled at {}% after {} s", self.policy.key, percent, (now - since).as_secs()));
                self.phase = Phase::Discharging;
            } else {
                self.phase = Phase::Settling { since, changed, value: percent };
                self.shown = Some(percent);
                self.prev = None;
                return;
            }
        }

        // Steady discharge: the shown value only goes down.
        let (shown, believed_rise) = match self.shown {
            None => (percent, true),
            Some(s) if percent <= s => {
                self.rises = 0;
                (percent, false)
            }
            Some(s) if percent >= s.saturating_add(RISE_MIN) => {
                self.rises += 1;
                if self.rises >= RISE_TIMES {
                    self.rises = 0;
                    (percent, true)
                } else {
                    (s, false)
                }
            }
            Some(s) => {
                self.rises = 0;
                (s, false)
            }
        };
        self.shown = Some(shown);

        if believed_rise {
            self.prev = Some((now, shown));
            return;
        }
        if let Some((t, p)) = self.prev {
            let dt = now - t;
            if dt <= self.policy.max_gap {
                self.learned.add(dt.as_secs_f64() / 3600.0, p.saturating_sub(shown) as f64);
                if shown < p {
                    self.learned.save(self.policy.key);
                }
            }
        }
        self.prev = Some((now, shown));
    }

    pub fn view(&self) -> View {
        let Some((_, charging)) = self.raw else { return View::default() };
        let percent = self.shown;
        let settling = self.settling();
        let bolt = charging && self.policy.voltage_lies_when_charging;
        let hours_left = match (percent, charging || settling) {
            (Some(p), false) => match self.learned.hours_per_percent() {
                Some(h) => Some(((p as f64 * h) as f32, true)),
                None => self.policy.rated_hours.map(|r| ((p as u32 * r) as f32 / 100.0, false)),
            },
            _ => None,
        };
        View { percent, charging, bolt, settling, hours_left }
    }
}

/// Observed discharge: `drop` percentage points over `hours` of continuous use.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Learned {
    hours: f64,
    drop: f64,
}

impl Learned {
    fn add(&mut self, hours: f64, drop: f64) {
        self.hours += hours;
        self.drop += drop;
        if self.hours > LEARN_WINDOW_H {
            let k = LEARN_WINDOW_H / self.hours;
            self.hours *= k;
            self.drop *= k;
        }
    }

    fn hours_per_percent(&self) -> Option<f64> {
        (self.drop >= LEARN_MIN_DROP && self.hours >= LEARN_MIN_HOURS).then_some(self.hours / self.drop)
    }

    fn path() -> Option<std::path::PathBuf> {
        Some(std::env::current_exe().ok()?.with_file_name("learned.txt"))
    }

    /// `learned.txt` next to the exe: one `key hours drop` line per device.
    fn load(key: &str) -> Learned {
        if cfg!(test) {
            return Learned::default();
        }
        let text = Self::path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        text.lines()
            .filter_map(|l| {
                let mut f = l.split_whitespace();
                (f.next()? == key).then_some(())?;
                let hours: f64 = f.next()?.parse().ok()?;
                let drop: f64 = f.next()?.parse().ok()?;
                (hours.is_finite() && drop.is_finite() && hours >= 0.0 && drop >= 0.0).then_some(Learned { hours, drop })
            })
            .next_back()
            .unwrap_or_default()
    }

    fn save(&self, key: &str) {
        if cfg!(test) {
            return;
        }
        let Some(path) = Self::path() else { return };
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        let mut out: String = old.lines().filter(|l| l.split_whitespace().next() != Some(key)).map(|l| format!("{l}\n")).collect();
        out += &format!("{key} {:.4} {:.4}\n", self.hours, self.drop);
        let _ = std::fs::write(path, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADSET: Policy = Policy { key: "test-headset", voltage_lies_when_charging: true, max_gap: Duration::from_secs(180), rated_hours: Some(50) };
    const MOUSE: Policy = Policy { key: "test-mouse", voltage_lies_when_charging: false, max_gap: Duration::from_secs(600), rated_hours: None };

    fn min(m: u64) -> Duration {
        Duration::from_secs(m * 60)
    }

    #[test]
    fn small_upticks_are_ignored_while_discharging() {
        let t0 = Instant::now();
        let mut t = Tracker::with_learned(HEADSET, Learned::default());
        for (i, p) in [80, 79, 81, 80, 82, 78, 79].into_iter().enumerate() {
            t.sample(t0 + min(i as u64), p, false);
        }
        assert_eq!(t.view().percent, Some(78));
    }

    #[test]
    fn a_large_repeated_rise_is_believed() {
        let t0 = Instant::now();
        let mut t = Tracker::with_learned(MOUSE, Learned::default());
        t.sample(t0, 40, false);
        t.sample(t0 + min(1), 60, false);
        t.sample(t0 + min(2), 60, false);
        assert_eq!(t.view().percent, Some(40));
        t.sample(t0 + min(3), 60, false);
        assert_eq!(t.view().percent, Some(60));
    }

    #[test]
    fn charging_shows_bolt_then_settles_after_unplug() {
        let t0 = Instant::now();
        let mut t = Tracker::with_learned(HEADSET, Learned::default());
        t.sample(t0, 100, true);
        let v = t.view();
        assert!(v.bolt && v.charging && v.hours_left.is_none());

        // Unplugged: voltage sags 100 -> 86 over a few minutes, then holds.
        let sag = [97, 94, 92, 90, 89, 88, 87, 86, 86, 86, 86, 86, 86, 86];
        let mut now = t0;
        for p in sag {
            now += Duration::from_secs(20);
            t.sample(now, p, false);
            if t.settling() {
                assert!(t.view().settling && t.view().hours_left.is_none());
            }
        }
        // 14 samples * 20 s = 280 s; quiet for 2 min since 86 first appeared at 160 s.
        assert!(!t.settling());
        let v = t.view();
        assert_eq!(v.percent, Some(86));
        assert!(!v.bolt && !v.settling);
        assert_eq!(v.hours_left, Some((43.0, false))); // rated 50 h * 86%
    }

    #[test]
    fn settling_gives_up_after_the_maximum() {
        let t0 = Instant::now();
        let mut t = Tracker::with_learned(HEADSET, Learned::default());
        t.sample(t0, 100, true);
        let mut p = 99;
        let mut now = t0;
        while now - t0 < SETTLE_MAX + min(1) {
            now += Duration::from_secs(20);
            t.sample(now, p, false);
            p = if p == 99 { 98 } else { 99 }; // keeps flapping
        }
        assert!(!t.settling());
    }

    #[test]
    fn mouse_shows_its_number_while_charging() {
        let mut t = Tracker::with_learned(MOUSE, Learned::default());
        t.sample(Instant::now(), 51, true);
        let v = t.view();
        assert!(v.charging && !v.bolt);
        assert_eq!(v.percent, Some(51));
    }

    #[test]
    fn learns_the_real_discharge_rate() {
        let t0 = Instant::now();
        let mut t = Tracker::with_learned(HEADSET, Learned::default());
        // 1% every 15 minutes (25 h for 100%), polled every minute, for 4 hours.
        for m in 0..=240u64 {
            t.sample(t0 + min(m), 90 - (m / 15) as u8, false);
        }
        let v = t.view();
        assert_eq!(v.percent, Some(74));
        let (h, learned) = v.hours_left.unwrap();
        assert!(learned);
        assert!((h - 18.5).abs() < 0.6, "{h}"); // 74% * 0.25 h
    }

    #[test]
    fn gaps_and_settling_do_not_count_as_usage() {
        let t0 = Instant::now();
        let mut t = Tracker::with_learned(HEADSET, Learned::default());
        t.sample(t0, 80, false);
        t.sample(t0 + min(60), 70, false); // an hour-long gap: skipped
        assert_eq!(t.learned, Learned::default());
        t.reset();
        t.sample(t0 + min(61), 100, true);
        t.sample(t0 + min(62), 95, false); // settling: skipped
        assert_eq!(t.learned, Learned::default());
    }

    #[test]
    fn learning_window_keeps_the_rate() {
        let mut l = Learned::default();
        for _ in 0..100 {
            l.add(1.0, 2.0);
        }
        assert!((l.hours - LEARN_WINDOW_H).abs() < 1e-9);
        assert!((l.hours_per_percent().unwrap() - 0.5).abs() < 1e-9);
    }
}
