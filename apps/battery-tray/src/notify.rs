//! Which notifications to show and when. No Win32 here: `tray.rs` displays them.

use std::collections::VecDeque;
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

#[cfg(test)]
mod tests {
    use super::*;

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
