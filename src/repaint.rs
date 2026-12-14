//! How many repaints were requested, next to how many frames were drawn.
//!
//! The frame counter says how much the window painted; it cannot say who asked
//! for the paint. A frame count with no request count is a number a report can
//! read two ways: the app painting on its own, or one site arming a timer that
//! never stops.
//!
//! egui 0.29's request callback carries the viewport and the delay, not the call
//! site, so this counts requests and nothing else. Naming the site is what
//! `wakes` does for the frames it credits, and the diagnostics print both: the
//! total here, the named breakdown there. A request that egui makes for itself
//! shows up in this total and in no site, which is exactly the gap the two lines
//! together are meant to show.
//!
//! Off by default, and off means off: the callback does one atomic load and
//! returns. The idle path in this app is the thing twelve releases were spent
//! making quiet, and a counter is not worth a wake-up.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static ON: AtomicBool = AtomicBool::new(false);
static REQUESTS: AtomicU64 = AtomicU64::new(0);

/// Turn counting on or off. Called when the detailed log setting changes, so a
/// run with diagnostics off pays one relaxed load per request and nothing else.
pub fn set_enabled(on: bool) {
    ON.store(on, Ordering::Relaxed);
    if !on {
        REQUESTS.store(0, Ordering::Relaxed);
    }
}

pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// One request for a repaint, from anywhere: the callback egui calls.
pub fn note() {
    if ON.load(Ordering::Relaxed) {
        REQUESTS.fetch_add(1, Ordering::Relaxed);
    }
}

/// The requests since the last call, and zero the counter: the diagnostics line
/// covers a window of frames, so the request count has to cover the same window.
pub fn take() -> u64 {
    if !ON.load(Ordering::Relaxed) {
        return 0;
    }
    REQUESTS.swap(0, Ordering::Relaxed)
}

/// The line the diagnostics get: frames drawn, requests made, and the
/// difference. A positive delta is requests that did not become frames (egui
/// coalesced them); a negative one is frames nobody asked for by name, which is
/// the shape of a site arming a timer.
///
/// It also says whether the window was on screen. One word, because a cost while
/// hidden and the same cost while visible are two different bugs, and a log that
/// makes a reader reconstruct which one it was from a "Window closed" line and
/// two timestamps is a log that wastes a day.
pub fn line(drawn: u64, requested: u64, hidden: bool) -> String {
    let delta = requested as i64 - drawn as i64;
    let where_ = if hidden { ", window hidden" } else { ", window shown" };
    format!("frames drawn: {drawn}, requested: {requested}, delta: {delta:+}{where_}")
}

/// Whether the breakdown is worth printing: either the requests outnumber the
/// frames by more than a fifth, or almost every frame came from somewhere other
/// than our sites. The second case is the idle window that keeps asking - one
/// request per frame, so the first rule sees nothing, and the site list is the
/// only thing that can name the armer.
pub fn worth_naming(drawn: u64, requested: u64, named: u64) -> bool {
    if drawn == 0 {
        return false; // nothing drawn is not a rate
    }
    // a site asking for more frames than were drawn: the case this line was
    // built for
    let delta = (requested as i64 - drawn as i64).unsigned_abs();
    if delta * 5 > drawn {
        return true;
    }
    // or almost every frame came from somewhere other than our sites. One
    // request per frame is an idle window that keeps asking, and the difference
    // between requests and frames is zero there, so the rule above says nothing
    // and the breakdown is the only thing that can name the armer. It printed
    // nothing in exactly that case, which is how a fifteen-frames-a-second idle
    // window reached a report with no site attached to it.
    named * 2 < drawn
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Off is off: a request with the counter disabled leaves it at zero, and
    /// that is the whole cost of the idle path.
    #[test]
    fn nothing_is_counted_when_it_is_off() {
        set_enabled(false);
        for _ in 0..100 {
            note();
        }
        assert_eq!(take(), 0);
        assert!(!enabled());
    }

    #[test]
    fn requests_are_counted_and_taken_once() {
        set_enabled(true);
        for _ in 0..7 {
            note();
        }
        assert_eq!(take(), 7);
        assert_eq!(take(), 0, "the window is read once");
        note();
        assert_eq!(take(), 1);
        set_enabled(false);
        assert_eq!(take(), 0, "turning it off clears the window");
    }

    #[test]
    fn the_line_carries_both_numbers_the_difference_and_the_window() {
        assert_eq!(
            line(336, 401, false),
            "frames drawn: 336, requested: 401, delta: +65, window shown"
        );
        assert_eq!(
            line(336, 300, false),
            "frames drawn: 336, requested: 300, delta: -36, window shown"
        );
        assert_eq!(
            line(0, 0, false),
            "frames drawn: 0, requested: 0, delta: +0, window shown"
        );
    }

    /// The word that makes a hidden-window log read without timestamps: the same
    /// numbers, and which of the two states produced them.
    #[test]
    fn a_hidden_window_says_so_on_the_line() {
        assert_eq!(
            line(2, 2, true),
            "frames drawn: 2, requested: 2, delta: +0, window hidden"
        );
        assert!(line(2, 2, true).ends_with("window hidden"));
        assert!(line(2, 2, false).ends_with("window shown"));
    }

    /// The case his idle window showed: one request per frame, so the rule
    /// above says nothing, and almost every frame came from outside our sites.
    /// That is the one case where the breakdown is the only thing that can name
    /// the armer, and it was the one case that printed nothing.
    #[test]
    fn naming_the_sites_is_worth_it_when_most_frames_are_not_ours() {
        assert!(worth_naming(154, 154, 7), "his idle window");
        assert!(!worth_naming(154, 154, 100));
        assert!(!worth_naming(154, 154, 77), "exactly half is not most");
        assert!(!worth_naming(0, 0, 0), "nothing drawn says nothing");
    }

    /// The threshold the report asked for: about twenty percent.
    #[test]
    fn naming_the_sites_is_worth_it_past_a_fifth() {
        assert!(!worth_naming(100, 100, 100));
        assert!(!worth_naming(100, 110, 100));
        assert!(worth_naming(100, 125, 100));
        assert!(worth_naming(100, 60, 100));
        assert!(!worth_naming(0, 30, 0), "nothing drawn is not a rate");
    }
}
