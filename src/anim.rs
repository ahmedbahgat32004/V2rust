//! Motion, in one place.
//!
//! Every transition in the window that moves is meant to feel like the same
//! thing, so the durations and the curve are decided here rather than at each
//! call site. Three speeds: a state that changes under the pointer, a panel that
//! opens, and something the eye should follow.
//!
//! The rule that makes this safe for an app whose whole point is being light:
//! nothing here asks for a frame while nothing is moving. egui's own animation
//! clock only requests a repaint while a value is between its two ends, and the
//! idle path - which is where most of this app's life is spent - does no work at
//! all. That is a property of the caller (`glide`), and it is tested by checking
//! that a settled value reports itself settled.

use std::time::{Duration, Instant};

/// A press or a hover: the state changes under the pointer.
pub const FAST: f32 = 0.12;
/// A panel or a page: something appears or leaves.
pub const NORMAL: f32 = 0.20;
/// Something the eye should follow, like a bar growing or a disc settling.
pub const SLOW: f32 = 0.30;

/// Smoothstep: starts and ends without a jolt, which is what makes a short
/// animation read as deliberate rather than as a glitch. 0 and 1 are exact, so a
/// finished animation lands exactly on its target and never a hair off it.
pub fn curve(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far along a move is, eased: 0 at the start, 1 at the end.
pub fn progress(start: Instant, now: Instant, secs: f32) -> f32 {
    if secs <= 0.0 {
        return 1.0;
    }
    let spent = now.saturating_duration_since(start).as_secs_f32();
    curve(spent / secs)
}

/// Whether a move that started at `start` is still running, which is the only
/// thing allowed to ask for another frame.
pub fn moving(start: Instant, now: Instant, secs: f32) -> bool {
    secs > 0.0 && now.saturating_duration_since(start).as_secs_f32() < secs
}

/// A value between two ends, eased by `progress`.
pub fn between(from: f32, to: f32, start: Instant, now: Instant, secs: f32) -> f32 {
    let t = progress(start, now, secs);
    from + (to - from) * t
}

/// The span of a move, as a duration, for callers that schedule rather than
/// interpolate.
pub fn span(secs: f32) -> Duration {
    Duration::from_secs_f32(secs.max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_starts_and_ends_exactly() {
        assert_eq!(curve(0.0), 0.0);
        assert_eq!(curve(1.0), 1.0);
        // a value past either end is clamped, not extrapolated
        assert_eq!(curve(-3.0), 0.0);
        assert_eq!(curve(7.0), 1.0);
    }

    #[test]
    fn the_curve_never_goes_backwards() {
        let mut last = -1.0;
        for i in 0..=100 {
            let v = curve(i as f32 / 100.0);
            assert!(v >= last, "curve fell at {i}");
            last = v;
        }
    }

    #[test]
    fn a_move_is_done_when_it_says_it_is() {
        let now = Instant::now();
        let start = now - Duration::from_millis(500);
        assert!(!moving(start, now, NORMAL));
        assert_eq!(progress(start, now, NORMAL), 1.0);
        assert_eq!(between(10.0, 20.0, start, now, NORMAL), 20.0);
    }

    #[test]
    fn a_move_that_has_not_started_is_at_its_beginning() {
        let now = Instant::now();
        assert!(moving(now, now, FAST));
        assert_eq!(progress(now, now, FAST), 0.0);
        assert_eq!(between(10.0, 20.0, now, now, FAST), 10.0);
    }

    #[test]
    // The assertions are the test: these are constants, and the point is that
    // their values are in the order and the range the animations need. A const
    // assert would fail the build instead of the test, which is the wrong place
    // for a design rule.
    #[allow(clippy::assertions_on_constants)]
    fn the_three_speeds_are_ordered_and_short() {
        assert!(FAST < NORMAL && NORMAL < SLOW);
        // nothing in this app should take longer than a third of a second
        assert!(SLOW <= 0.35);
        // and a zero duration is finished immediately rather than dividing by it
        assert!(!moving(Instant::now(), Instant::now(), 0.0));
        assert_eq!(progress(Instant::now(), Instant::now(), 0.0), 1.0);
    }
}
