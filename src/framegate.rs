//! How often this window is allowed to present while the pointer is moving.
//!
//! egui repaints on every pointer move by design, so a mouse crossing the
//! server list asks for a frame per move. A frame of this window costs about
//! 7.6 ms of processor time on his machine, 6.0 ms of it kernel time in the
//! driver, and the rate the mouse reports at is around fifty a second: more than
//! a third of a core spent redrawing a hover highlight that is the only thing
//! changing.
//!
//! The answer here is not to stop drawing the hover, and not to stop waiting for
//! the screen either: it is to present at most thirty times a second while the
//! pointer is moving. Half the presents, half the cost, no tearing, and nothing
//! for the user to configure. A frame that arrives inside the gap waits for the
//! end of it, so the frame that is drawn is the newest one and a second frame for
//! the same input event is folded into the next slot rather than presented twice.
//!
//! Nothing is capped while an animation is running: a page change or a dialog
//! fade is the one case where a frame every 16 ms is what makes the motion look
//! like motion, and the pointer is not the reason those frames exist.
//!
//! This lives in the library because it is a rule with an arithmetic answer, and
//! the window code that sleeps on it cannot be tested off Windows.

use std::time::{Duration, Instant};

/// The shortest gap between two presents while the pointer is moving: thirty a
/// second, which is the rate a hover highlight needs and no more.
pub const MIN_GAP: Duration = Duration::from_millis(33);

/// How long this frame must wait before it is drawn, or nothing when it may be
/// drawn now.
///
/// `last` is when the previous frame ended, which is the closest thing the app
/// has to when the previous frame reached the screen.
pub fn wait(
    last: Option<Instant>,
    now: Instant,
    pointer_moving: bool,
    animating: bool,
) -> Option<Duration> {
    if !pointer_moving || animating {
        return None;
    }
    let last = last?;
    let since = now.saturating_duration_since(last);
    if since >= MIN_GAP {
        None
    } else {
        Some(MIN_GAP - since)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A burst of pointer moves is held to thirty presents a second: the frame
    /// that arrives 10 ms after the last one waits 23 ms, and the frame that
    /// arrives after the gap does not wait at all.
    #[test]
    fn a_hover_burst_is_held_to_thirty_a_second() {
        let t0 = Instant::now();
        assert_eq!(
            wait(Some(t0), t0 + Duration::from_millis(10), true, false),
            Some(Duration::from_millis(23))
        );
        assert_eq!(
            wait(Some(t0), t0 + Duration::from_millis(33), true, false),
            None,
            "the gap is the gap, not one millisecond more"
        );
        assert_eq!(wait(Some(t0), t0 + Duration::from_millis(60), true, false), None);
    }

    /// The three frames that are not a hover: a still pointer, an animation, and
    /// the very first frame of a run. None of them waits.
    #[test]
    fn only_a_moving_pointer_is_capped() {
        let t0 = Instant::now();
        let soon = t0 + Duration::from_millis(1);
        assert_eq!(wait(Some(t0), soon, false, false), None, "a still pointer");
        assert_eq!(wait(Some(t0), soon, true, true), None, "an animation is not a hover");
        assert_eq!(wait(None, soon, true, false), None, "the first frame");
    }

    /// Thirty a second is the whole budget, so ten seconds of hovering is about
    /// three hundred presents however many moves the mouse reports: the count is
    /// the cost, and the count is what the cap is for.
    ///
    /// The model includes the reason this works at all: the wait happens on the
    /// thread that pumps the window's messages, and Windows keeps one pending
    /// mouse move rather than a queue of them, so the moves that arrive during
    /// the wait are folded into the next frame instead of each getting one of
    /// their own. Without that, a wait would only delay every frame and the
    /// window would fall further and further behind the pointer.
    #[test]
    fn ten_seconds_of_hovering_is_about_three_hundred_presents() {
        let start = Instant::now();
        let mut last_present = start;
        let mut last_event = start;
        let mut presents = 1;
        let mut offered = 0;
        let mut t = start;
        while t.duration_since(start) < Duration::from_secs(10) {
            // the next move the mouse reports, and never one from before the
            // wait that has just ended
            t = (last_event + Duration::from_millis(20)).max(last_present);
            last_event = t;
            offered += 1;
            match wait(Some(last_present), t, true, false) {
                Some(w) => {
                    let at = t + w;
                    if at.duration_since(start) >= Duration::from_secs(10) {
                        break;
                    }
                    last_present = at;
                    presents += 1;
                }
                None => {
                    last_present = t;
                    presents += 1;
                }
            }
        }
        assert!(offered > 300, "the offered rate was above the cap: {offered}");
        // 303 is 10 s / 33 ms, and one present can land just inside the tenth
        // second, so the bound is 30.5 a second rather than exactly 30
        assert!(
            presents as f64 <= 30.5 * 10.0,
            "{presents} presents in ten seconds is more than thirty a second"
        );
        assert!(presents >= 295, "{presents} is fewer than the cap allows");
    }
}
