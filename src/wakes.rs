//! Who asked for the frames.
//!
//! A window that draws sixty times a second with nothing moving is a cost that
//! has to be named, not guessed at: every place that asks egui for a frame on a
//! timer says its own name here first, and the ten-second report prints the
//! counts. If the frame counter says 60 and this says which site asked, the next
//! change is the right one; if it says nothing, the arming site is somewhere the
//! search did not reach, and that is worth knowing too.
//!
//! The count is frames, not calls. A site that arms a one-second repaint from
//! inside a frame arms it again on the next frame, so counting calls made the
//! clock look like the cause of a burst it could not have caused: 418 frames in
//! ten seconds cannot have come from a timer set to 1000 ms. A frame is credited
//! to a site only when that site's timer was actually due - its delay no longer
//! than the interval the frame arrived in - and every other arming is reported
//! separately as armed but not due, which is what it is.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// Whether the window is on screen, as the frame body last saw it.
///
/// The threads that wake the event loop read this instead of a field they cannot
/// reach. While it is false nothing of ours asks for a frame at all, and the loop
/// has no deadline to wake to - which is the difference between a tray app and a
/// process burning a core.
static SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Record whether the window is on screen. Called once per frame by the frame
/// body, from the one place that knows.
pub fn set_shown(shown: bool) {
    SHOWN.store(shown, Ordering::Relaxed);
}

/// Is the window on screen?
pub fn shown() -> bool {
    SHOWN.load(Ordering::Relaxed)
}

/// What a site's request for a frame becomes: the delay it asked for, or nothing
/// at all when the window is hidden.
///
/// A window in the tray has nobody looking at it. The tunnel, the counters, the
/// tray menu and the single-instance hand-off all live on their own threads, so
/// no frame is needed to keep any of them working.
///
/// `None` rather than a long delay is the point, and it was measured: a hidden
/// window that arms even a one-second repaint costs about a whole core. eframe
/// 0.29 keeps one repaint time per window; when it comes due the loop is put in
/// `ControlFlow::Poll`, the window is asked for a redraw, and the time is
/// dropped. A hidden window does not paint on that request, so the frame that
/// would have armed the next time never runs, nothing sets `WaitUntil` again,
/// and the loop spins on wakeups until some other thread asks for a frame. With
/// nothing armed there is nothing to come due, and the loop sleeps in `Wait`
/// until the operating system hands it an event - a tray click, a second
/// instance, a quit.
pub fn paced(hidden: bool, ms: u64) -> Option<u64> {
    if hidden {
        None
    } else {
        Some(ms)
    }
}

/// The deadline the tick thread arms after it wakes: one period ahead, so the
/// loop has a future time to sleep to instead of an immediate wake to serve.
///
/// This is the thread's own cadence, not a cap on it. The state machine keeps
/// running once per period, hidden or not, because a dead core, a reconnect
/// timer and a finishing download are its work and a closed window is no reason
/// to stop noticing them. What it must not do is ask for a frame *now* every
/// period: that leaves the loop with nothing to wait for, and while the window
/// is hidden nothing paints the result.
pub fn tick_deadline(ms: u64) -> std::time::Duration {
    std::time::Duration::from_millis(ms.max(1))
}

static COUNTS: Mutex<BTreeMap<&'static str, u64>> = Mutex::new(BTreeMap::new());
/// Sites that armed a repaint that was not due yet, and how many frames that
/// happened on. Reported apart from the frames they did not cause.
static NOT_DUE: Mutex<BTreeMap<&'static str, u64>> = Mutex::new(BTreeMap::new());
static UNSOURCED: Mutex<u64> = Mutex::new(0);
/// What the sites in the frame being drawn asked for: the site's label and the
/// delay it asked for.
static SITES: Mutex<Vec<(&'static str, u64)>> = Mutex::new(Vec::new());
static LAST_START: Mutex<Option<Instant>> = Mutex::new(None);
/// How long this frame took to arrive, in milliseconds, measured from the
/// previous frame's start. Zero on the first frame of a run.
static FRAME_MS: AtomicU64 = AtomicU64::new(0);
/// How many frames the last `take` credited to a named site, so the report can
/// put that beside the frame counter. Counted from the rows themselves rather
/// than parsed out of the printed line.
static LAST_NAMED: AtomicU64 = AtomicU64::new(0);
/// Frames credited to a site of ours since the last report: one per frame, not
/// one per credited site.
static CREDITED_FRAMES: AtomicU64 = AtomicU64::new(0);

/// Can a timer set to `after_ms` have produced a frame that arrived
/// `elapsed_ms` after the previous one? Only if the delay had already run out.
pub fn due(after_ms: u64, elapsed_ms: u64) -> bool {
    after_ms <= elapsed_ms
}

/// A frame is starting: remember how long it took to arrive and clear what the
/// last frame's sites said.
pub fn frame_start() {
    let now = Instant::now();
    let ms = match LAST_START.lock() {
        Ok(mut last) => {
            let ms = last.map(|t| now.duration_since(t).as_millis() as u64).unwrap_or(0);
            *last = Some(now);
            ms
        }
        Err(_) => 0,
    };
    FRAME_MS.store(ms, Ordering::Relaxed);
    if let Ok(mut s) = SITES.lock() {
        s.clear();
    }
}

/// Called once at the end of a frame. A frame nobody's timer was due for came
/// from egui itself - a pointer moving, an animation still in flight, a scroll
/// still settling - and that is a source no list of ours can name, so it is
/// counted as its own thing.
pub fn frame_end() {
    frame_end_after(FRAME_MS.load(Ordering::Relaxed));
}

/// The same, with the frame's interval given: the decision itself, so it can be
/// tested without a clock.
pub fn frame_end_after(elapsed_ms: u64) {
    let sites: Vec<(&'static str, u64)> = match SITES.lock() {
        Ok(mut s) => std::mem::take(&mut *s),
        Err(_) => Vec::new(),
    };
    let shortest = sites.iter().map(|(_, d)| *d).min();
    match shortest {
        Some(m) if due(m, elapsed_ms) => {
            // the timers that were due: the shortest one is the one that woke
            // the frame, and a site that armed twice in the frame counts once
            let mut credited: Vec<&'static str> = Vec::new();
            for (site, d) in sites {
                if d == m && !credited.contains(&site) {
                    credited.push(site);
                }
            }
            if let Ok(mut g) = COUNTS.lock() {
                for site in credited {
                    *g.entry(site).or_insert(0) += 1;
                }
            }
            // One frame is one frame, however many sites armed it: the per-site
            // rows are for naming the armer, and summing them counts a frame
            // twice when two sites sit at the same delay - which they do, three
            // of them at 16 ms and two at 33 ms.
            CREDITED_FRAMES.fetch_add(1, Ordering::Relaxed);
        }
        Some(_) => {
            // armed, but nothing of ours could have asked for this frame
            if let Ok(mut g) = UNSOURCED.lock() {
                *g += 1;
            }
            if let Ok(mut g) = NOT_DUE.lock() {
                let mut seen: Vec<&'static str> = Vec::new();
                for (site, _) in sites {
                    if !seen.contains(&site) {
                        seen.push(site);
                        *g.entry(site).or_insert(0) += 1;
                    }
                }
            }
        }
        None => {
            if let Ok(mut g) = UNSOURCED.lock() {
                *g += 1;
            }
        }
    }
}

/// This site is asking for a frame `after_ms` from now.
pub fn note(site: &'static str, after_ms: u64) {
    let label = label(site, after_ms);
    if let Ok(mut s) = SITES.lock() {
        if !s.iter().any(|(k, d)| *k == label && *d == after_ms) {
            s.push((label, after_ms));
        }
    }
}

/// The name the report prints for an arming site.
fn label(site: &'static str, after_ms: u64) -> &'static str {
    match (site, after_ms) {
        ("dialogs:59", 16) => "dialogs:59@16ms",
        ("home:453", 100) => "home:453@100ms",
        ("home:952", 16) => "home:952@16ms",
        ("home:993", 33) => "home:993@33ms",
        ("home:1253", 33) => "home:1253@33ms",
        ("mod:852", 200) => "mod:852@200ms",
        ("mod:930", 50) => "mod:930@50ms",
        ("mod:1084", 16) => "mod:1084@16ms",
        ("mod:1143", 1000) => "mod:1143@1000ms",
        ("traffic", 250) => "traffic@250ms",
        _ => "other",
    }
}

/// The counts since the last call, biggest first, and reset - and how many
/// frames they account for, so the report can put that beside the frame counter
/// and print the difference. A line that names fewer requests than frames were
/// drawn is the honest state of the accounting: the rest came from egui itself,
/// which no site of ours can claim.
pub fn take_counted() -> (String, u64) {
    let text = take();
    (text, LAST_NAMED.load(Ordering::Relaxed))
}

/// The counts since the last call, biggest first, and reset.
pub fn take() -> String {
    let mut rows: Vec<(&'static str, u64)> = match COUNTS.lock() {
        Ok(mut g) => {
            let rows = g.iter().map(|(k, v)| (*k, *v)).collect();
            g.clear();
            rows
        }
        Err(_) => Vec::new(),
    };
    // the frames a named site of ours accounted for, before egui's own are
    // added: the difference against the frame counter is what egui asked for
    LAST_NAMED.store(CREDITED_FRAMES.swap(0, Ordering::Relaxed), Ordering::Relaxed);
    if let Ok(mut u) = UNSOURCED.lock() {
        if *u > 0 {
            rows.push(("no-site(egui)", *u));
            *u = 0;
        }
    }
    if rows.is_empty() {
        if let Ok(mut n) = NOT_DUE.lock() {
            n.clear();
        }
        return String::new();
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.1));
    let mut out = rows
        .iter()
        .map(|(k, v)| format!("{k} {v}"))
        .collect::<Vec<_>>()
        .join(", ");
    if let Ok(mut n) = NOT_DUE.lock() {
        if !n.is_empty() {
            let mut armed: Vec<(&'static str, u64)> = n.iter().map(|(k, v)| (*k, *v)).collect();
            n.clear();
            armed.sort_by_key(|r| std::cmp::Reverse(r.1));
            out.push_str(" (armed, not due: ");
            out.push_str(
                &armed
                    .iter()
                    .map(|(k, v)| format!("{k} {v}"))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            out.push(')');
        }
    }
    out
}

#[cfg(test)]
mod tests {

    /// A hidden window is asked for no frame at all, whatever a site wants; a
    /// window on screen gets exactly what the site asked for.
    #[test]
    fn a_hidden_window_is_asked_for_no_frames() {
        for ms in [0u64, 16, 33, 50, 100, 200, 250, 1000, 5000] {
            assert_eq!(paced(false, ms), Some(ms), "visible, asking {ms}");
            assert_eq!(paced(true, ms), None, "hidden, asking {ms}");
        }
    }

    /// The tick arms one period ahead: a deadline the loop can sleep to, never
    /// an instant wake, and never a zero period that would be one again.
    #[test]
    fn the_tick_arms_a_deadline_a_period_ahead() {
        assert_eq!(tick_deadline(1000), std::time::Duration::from_secs(1));
        assert_eq!(tick_deadline(250), std::time::Duration::from_millis(250));
        assert!(tick_deadline(0) >= std::time::Duration::from_millis(1));
    }

    /// The flag the other threads read is the one the frame body writes.
    #[test]
    fn the_shown_flag_is_shared_and_starts_shown() {
        set_shown(false);
        assert!(!shown());
        set_shown(true);
        assert!(shown());
    }
    use super::*;

    /// The named total the report puts beside the frame counter: the frames a
    /// site of ours accounted for, with egui's own left out, so the difference
    /// printed with it is what egui asked for.
    #[test]
    fn the_named_total_is_the_sites_own_frames() {
        note("unit-a", 0);
        frame_end_after(20);
        let (line, named) = take_counted();
        assert_eq!(named, 1, "{line}");
        // a frame nobody of ours asked for is not named
        frame_end_after(20);
        let (line, named) = take_counted();
        assert_eq!(named, 0, "{line}");
        assert!(line.contains("no-site(egui) 1"), "{line}");
    }

    /// A timer that had run out is what woke the frame, and it gets the credit.
    #[test]
    fn a_timer_that_was_due_gets_the_frame() {
        note("unit-a", 0);
        frame_end_after(20);
        let line = take();
        assert_eq!(line, "other 1", "{line}");
        assert_eq!(take(), "", "the counts are for one period, not for ever");
    }

    /// The case that misread his log: a one-second timer armed on every frame of
    /// a 24 ms burst. It cannot have caused those frames, so the frames are the
    /// framework's and the arming is reported as what it was.
    #[test]
    fn a_timer_that_was_not_due_does_not_get_the_frames() {
        note("mod:1143", 1000);
        frame_end_after(24);
        note("mod:1143", 1000);
        frame_end_after(24);
        let line = take();
        assert!(line.starts_with("no-site(egui) 2"), "{line}");
        assert!(line.contains("armed, not due: mod:1143@1000ms 2"), "{line}");
    }

    /// One frame is one frame: a site that arms the same delay several times
    /// inside it is counted once.
    #[test]
    fn arming_twice_in_one_frame_counts_once() {
        note("unit-b", 0);
        note("unit-b", 0);
        note("unit-b", 0);
        frame_end_after(16);
        let line = take();
        assert_eq!(line, "other 1", "{line}");
    }

    /// A frame with nothing armed at all is the framework's, and is counted as
    /// such rather than being credited to whatever armed last frame.
    #[test]
    fn a_frame_nobody_armed_is_counted_as_the_frameworks() {
        note("unit-c", 0);
        frame_end_after(16);
        frame_end_after(16);
        let line = take();
        assert_eq!(line, "other 1, no-site(egui) 1", "{line}");
    }

    #[test]
    fn due_is_the_timer_having_run_out() {
        assert!(due(16, 16));
        assert!(due(16, 17));
        assert!(!due(1000, 24));
        assert!(due(0, 0));
    }
}
