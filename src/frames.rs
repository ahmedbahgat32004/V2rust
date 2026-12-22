//! Frames drawn while the window was not on screen.
//!
//! A minimised window is still `WS_VISIBLE` to Windows, so `is_visible()` says
//! yes and the loop keeps drawing: the app sits in the taskbar all day and
//! spends frames nobody sees. The vendored eframe patch treats minimised as not
//! shown, and this counts what still got through, so the claim is a number in
//! the diagnostics rather than a sentence in a comment.
//!
//! The number to want is zero. It is printed in the bundle as "frames drawn
//! while minimised", and a five-minute minimise that leaves anything above zero
//! means something is asking for a frame the window cannot use.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// What a frame is allowed to spend, in milliseconds.
///
/// The 1.217 regression was a 2967 ms frame, and it went through because the
/// guard looked for function names: new blocking code in a new function passed a
/// list. A list catches a regression you already had; a budget catches the one
/// you are about to write.
pub const BUDGET_MS: u128 = 50;

/// One frame, split into the parts that spent it.
///
/// Each part is closed when the next one opens, so the line names the part that
/// took the time rather than the frame that took it: "the frame took 3000 ms" is
/// a number nobody can act on.
pub struct Span {
    started: Instant,
    last: Instant,
    current: &'static str,
    parts: Vec<(&'static str, Duration)>,
}

impl Span {
    pub fn start() -> Span {
        let now = Instant::now();
        Span { started: now, last: now, current: "start", parts: Vec::new() }
    }

    /// Close the part that is running and open the next one.
    pub fn part(&mut self, name: &'static str) {
        let now = Instant::now();
        self.parts.push((self.current, now.duration_since(self.last)));
        self.last = now;
        self.current = name;
    }

    /// Close the frame. `Some(line)` when it went over the budget.
    pub fn finish(mut self) -> Option<String> {
        self.part("end");
        budget_line(self.started.elapsed(), &self.parts)
    }
}

/// The line for a frame that went over the budget, or `None` for one that did
/// not. Its own function so the rule can be tested without a window.
pub fn budget_line(total: Duration, parts: &[(&'static str, Duration)]) -> Option<String> {
    if total.as_millis() <= BUDGET_MS {
        return None;
    }
    let (slowest, took) = parts
        .iter()
        .max_by_key(|(_, d)| d.as_micros())
        .copied()
        .unwrap_or(("nothing recorded", Duration::ZERO));
    Some(format!(
        "warning: one frame took {} ms, over the {} ms budget, and the part that spent it was \
         \"{slowest}\" at {} ms.",
        total.as_millis(),
        BUDGET_MS,
        took.as_millis()
    ))
}

static HIDDEN_FRAMES: AtomicU64 = AtomicU64::new(0);

/// Whether a frame is one nobody can see.
///
/// Two ways to be unseen and only one of them was ever handled: closed to the
/// tray, and minimised. Windows keeps a minimised window `WS_VISIBLE`, so every
/// test that asked "is it visible" answered yes and the body ran at the app's
/// own cadence in the taskbar. The rule lives here, where a Linux test can
/// reach it, rather than inside the window module that only Windows compiles.
pub fn unseen(closed_to_tray: bool, minimised: bool) -> bool {
    closed_to_tray || minimised
}

/// One frame drawn while the window was minimised.
pub fn hidden_frame() {
    HIDDEN_FRAMES.fetch_add(1, Ordering::Relaxed);
}

pub fn hidden_frames() -> u64 {
    HIDDEN_FRAMES.load(Ordering::Relaxed)
}

pub fn reset() {
    HIDDEN_FRAMES.store(0, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    #[test]
    fn minimised_is_unseen_and_so_is_closed_to_the_tray() {
        assert!(super::unseen(false, true), "a minimised window is a window nobody can see");
        assert!(super::unseen(true, false), "closed to the tray is the case that already worked");
        assert!(super::unseen(true, true));
        assert!(!super::unseen(false, false), "a window on screen is drawn");
    }

    #[test]
    fn the_counter_starts_at_zero_and_counts_what_it_is_given() {
        super::reset();
        assert_eq!(super::hidden_frames(), 0, "a fresh process has drawn nothing hidden");
        for i in 1..=3 {
            super::hidden_frame();
            assert_eq!(super::hidden_frames(), i);
        }
        super::reset();
        assert_eq!(super::hidden_frames(), 0);
    }

    /// The budget catches a slow part and names it, and stays quiet on a frame
    /// that fits.
    #[test]
    fn a_frame_over_the_budget_names_the_part_that_spent_it() {
        use std::time::Duration;
        let slow = super::budget_line(
            Duration::from_millis(120),
            &[("draw", Duration::from_millis(14)), ("connect", Duration::from_millis(101))],
        )
        .expect("120 ms is over the budget");
        assert!(slow.contains("120 ms"), "{slow}");
        assert!(slow.contains("connect"), "the slow part is named: {slow}");
        assert!(slow.contains("101 ms"), "{slow}");
        assert!(
            !slow.contains("\"draw\""),
            "the part that fits is not the answer: {slow}"
        );
        assert!(
            super::budget_line(
                Duration::from_millis(40),
                &[("draw", Duration::from_millis(39))]
            )
            .is_none(),
            "a frame inside the budget says nothing"
        );
    }

    /// The span measures a real frame body, and the synthetic path a test can run
    /// is the same code the window runs.
    #[test]
    fn a_synthetic_frame_over_the_budget_is_caught_by_the_same_code() {
        use std::time::Duration;
        let mut span = super::Span::start();
        std::thread::sleep(Duration::from_millis(70));
        span.part("after the slow part");
        std::thread::sleep(Duration::from_millis(2));
        let line = span.finish().expect("70 ms is over the budget");
        assert!(line.contains("start"), "the part that slept is the one named: {line}");

        let mut fast = super::Span::start();
        fast.part("draw");
        assert!(fast.finish().is_none(), "a frame that fits reports nothing");
    }
}
