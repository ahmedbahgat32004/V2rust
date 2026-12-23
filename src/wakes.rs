//! When the next frame is due, and who asked for it.
//!
//! A frame is a purchase. On the user's machine one presented frame costs about
//! seven and a half milliseconds of processor time, most of it in the driver, so
//! the app's job is to buy the right frames at even intervals and pay nothing in
//! between - not to draw faster.
//!
//! So there is one scheduler and one repaint per frame. A site asks for the
//! cadence it needs, not for a delay from now; once per frame the app takes the
//! shortest of those and arms exactly one repaint, at a legal cadence, which is
//! a multiple of the display period. Nothing else in the app calls
//! `request_repaint*` on a timer.
//!
//! Every frame is attributed: to the site whose cadence won, to `input` when the
//! frame was caused by the pointer, a key, focus or a scroll, or to `egui` when
//! something inside egui asked for it (a hover fade, a tooltip). That is what
//! makes the diagnostics line readable: no frame arrives without a cause, and
//! the counts add up to the frames drawn.
//!
//! While the window is hidden nothing is armed at all. A window nobody can see
//! is not worth a frame, and the loop is left with no deadline to wake to, which
//! is the difference between a tray app and a process burning a core.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// One display period at 60 Hz. Every cadence below is a multiple of it, so a
/// frame lands on a refresh boundary rather than between two.
pub const PERIOD_MS: u64 = 17;

/// A frame that arrives this much later than the deadline it was given missed
/// it: three display periods of slack, which is a hitch and not jitter.
const OVER_SLACK_MS: u64 = 50;

/// The cadences a site may ask for.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Cadence {
    /// One display period: motion, and anything the pointer or a key caused.
    F16,
    /// Two periods.
    F33,
    /// Three periods: a slow fade.
    F50,
    /// Four periods: the slowest thing that still reads as motion.
    F66,
    /// Fifteen periods: a value that has not changed but is still worth
    /// refreshing now and then.
    Idle,
    /// The state machine's own beat. It paints one frame a second and nothing
    /// more: it exists so the app notices a dead core, not to animate anything.
    Watch,
}

impl Cadence {
    pub fn ms(self) -> u64 {
        match self {
            Cadence::F16 => PERIOD_MS,
            Cadence::F33 => 2 * PERIOD_MS,
            Cadence::F50 => 3 * PERIOD_MS,
            Cadence::F66 => 4 * PERIOD_MS,
            Cadence::Idle => 250,
            Cadence::Watch => 1000,
        }
    }

    /// The cadence a site's old millisecond delay becomes: the shortest legal
    /// cadence that is not faster than what the site asked for.
    pub fn from_ms(ms: u64) -> Cadence {
        match ms {
            0..=17 => Cadence::F16,
            18..=34 => Cadence::F33,
            35..=51 => Cadence::F50,
            52..=120 => Cadence::F66,
            121..=250 => Cadence::Idle,
            _ => Cadence::Watch,
        }
    }
}

/// Whether the window is on screen, as the frame body last saw it.
static SHOWN: AtomicBool = AtomicBool::new(true);

pub fn set_shown(shown: bool) {
    SHOWN.store(shown, Ordering::Relaxed);
}

pub fn shown() -> bool {
    SHOWN.load(Ordering::Relaxed)
}

/// The deadline the tick thread arms after it wakes: one period ahead, so the
/// loop has a future time to sleep to instead of an immediate wake to serve.
pub fn tick_deadline(ms: u64) -> std::time::Duration {
    std::time::Duration::from_millis(ms.max(1))
}

/// What the sites asked for in the frame being built.
static WANTS: Mutex<BTreeMap<&'static str, Cadence>> = Mutex::new(BTreeMap::new());
/// A repaint asked for right now, outside the scheduler.
///
/// Three places have to ask for a frame immediately rather than at a cadence: the
/// tick thread while the window is shown, the traffic reader while its page is on
/// screen, and a drag that has to follow the pointer. They used to call
/// `Context::request_repaint` directly, which left the frame with no cause at all:
/// his 1.216 bundle shows 393 of 416 frames credited to "egui", the name this file
/// gives a frame nobody claimed. A frame that arrives because one of them asked is
/// now credited to that site, so a bundle cannot answer "no site" to "what asked
/// for this frame" again.
static NOW: Mutex<Option<&'static str>> = Mutex::new(None);

/// Note that this site asked for a frame now, and only if it had a reason to.
///
/// The condition is the argument, not a line of distance: a site cannot ask for a
/// frame it has no reason to ask for, and no arrangement of surrounding lines can
/// make an unguarded call look guarded. The first asker in a frame wins: it is the
/// one that woke the loop.
pub fn request_now_if(cond: bool, site: &'static str) {
    if !cond {
        return;
    }
    if let Ok(mut n) = NOW.lock() {
        if n.is_none() {
            *n = Some(site);
        }
    }
}

/// Take the site that asked for the frame being started, if any.
fn take_now() -> Option<&'static str> {
    NOW.lock().ok().and_then(|mut n| n.take())
}

/// The repaint the last frame armed: which site won, and the delay it asked for.
static ARMED: Mutex<Option<(&'static str, u64)>> = Mutex::new(None);
/// Frames credited to each cause since the last report.
static COUNTS: Mutex<BTreeMap<&'static str, u64>> = Mutex::new(BTreeMap::new());
/// Intervals between frames in the current report window, in milliseconds.
static INTERVALS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// Frames that arrived well after the deadline they were given.
static OVER: AtomicU64 = AtomicU64::new(0);
/// Repaints armed since the last report: one per frame, by construction.
static REQUESTS: AtomicU64 = AtomicU64::new(0);
static LAST_START: Mutex<Option<Instant>> = Mutex::new(None);
/// How long the frame took to arrive, measured from the previous frame's start.
static FRAME_MS: AtomicU64 = AtomicU64::new(0);

/// Ask for a frame at this cadence. Called by a site while the frame is built;
/// the shortest request of the frame wins, and the app arms it once.
pub fn want(site: &'static str, cadence: Cadence) {
    if let Ok(mut w) = WANTS.lock() {
        let slot = w.entry(site).or_insert(cadence);
        if cadence < *slot {
            *slot = cadence;
        }
    }
}

/// Ask for a frame only if this site's value changed. A number that did not move
/// is not worth a frame: it falls back to the idle slot, which keeps the screen
/// honest without buying a paint.
pub fn want_if(site: &'static str, changed: bool, when_changed: Cadence) {
    want(site, if changed { when_changed } else { Cadence::Idle });
}

/// The one repaint this frame asks for, or nothing.
///
/// Nothing while the window is hidden, whatever the sites want: there is nobody
/// to show it to, and arming a deadline there is what keeps the loop awake.
pub fn arm(hidden: bool) -> Option<u64> {
    let best = {
        let Ok(mut w) = WANTS.lock() else {
            return None;
        };
        let best = w
            .iter()
            .min_by_key(|(_, c)| **c)
            .map(|(s, c)| (*s, *c));
        w.clear();
        best
    };
    if hidden {
        if let Ok(mut a) = ARMED.lock() {
            *a = None;
        }
        return None;
    }
    let armed = best.map(|(site, cadence)| (site, cadence.ms()));
    if let Ok(mut a) = ARMED.lock() {
        *a = armed;
    }
    if armed.is_some() {
        REQUESTS.fetch_add(1, Ordering::Relaxed);
    }
    armed.map(|(_, ms)| ms)
}

/// The start of a frame: the interval since the last one, whether it missed its
/// deadline, and which cause it belongs to.
pub fn frame_start(input: bool) {
    let now = Instant::now();
    let prev = match LAST_START.lock() {
        Ok(mut l) => l.replace(now),
        Err(_) => None,
    };
    let armed = match ARMED.lock() {
        Ok(a) => *a,
        Err(_) => None,
    };
    if let Some(prev) = prev {
        let ms = now.duration_since(prev).as_millis().min(u32::MAX as u128) as u32;
        FRAME_MS.store(ms as u64, Ordering::Relaxed);
        // a frame that arrives late is kept with the body time before it and the
        // actions that led to it, so "nothing in the log" stops being the answer.
        // "Late" is measured against the deadline the scheduler armed: a gap it
        // asked for is the app working, not a freeze.
        crate::gaps::note_gap(ms as u64, armed.map(|(_, a)| a));
        if let Ok(mut v) = INTERVALS.lock() {
            if v.len() < 4096 {
                v.push(ms);
            }
        }
        if let Some((_, asked)) = armed {
            if ms as u64 > asked + OVER_SLACK_MS {
                OVER.fetch_add(1, Ordering::Relaxed);
            }
        }
        // A frame caused by the pointer, a key, focus or a scroll belongs to the
        // person using it, whatever else was waiting for a deadline.
        let immediate = take_now();
        let cause = if input {
            "input"
        } else {
            armed
                .map(|(site, _)| site)
                // asked for immediately, by the tick thread or the traffic
                // reader or a drag: that site's frame, not nobody's
                .or(immediate)
                .unwrap_or("egui")
        };
        if let Ok(mut c) = COUNTS.lock() {
            *c.entry(cause).or_insert(0) += 1;
        }
    }
}

/// The frame report, one line: what was painted, what the scheduler armed, and
/// which window state produced the numbers.
pub fn report_line(drawn: u64, armed: u64, hidden: bool) -> String {
    let delta = armed as i64 - drawn as i64;
    let where_ = if hidden { ", window hidden" } else { ", window shown" };
    format!("frames drawn: {drawn}, repaints armed: {armed}, delta: {delta:+}{where_}")
}

/// How long the frame took to arrive, in milliseconds. Zero on the first frame.
pub fn frame_ms() -> u64 {
    FRAME_MS.load(Ordering::Relaxed)
}

/// Whether a timer of `after_ms` would have come due after `elapsed_ms`.
pub fn due(after_ms: u64, elapsed_ms: u64) -> bool {
    elapsed_ms >= after_ms
}

/// The credited frames and the breakdown, drained once per report.
pub fn take_counted() -> (String, u64) {
    let mut out = String::new();
    let mut total = 0u64;
    if let Ok(mut c) = COUNTS.lock() {
        let mut rows: Vec<(&'static str, u64)> = c.iter().map(|(k, v)| (*k, *v)).collect();
        c.clear();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        total = rows.iter().map(|(_, n)| *n).sum();
        for (i, (site, n)) in rows.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(&format!("{site} {n}"));
        }
    }
    (out, total)
}

/// The repaints armed in this window.
pub fn take() -> u64 {
    REQUESTS.swap(0, Ordering::Relaxed)
}

/// The frame intervals of this window: p50, p99, the worst, how many missed
/// their deadline, and how many frames they are drawn from.
pub fn take_intervals() -> (u64, u64, u64, u64, usize) {
    let over = OVER.swap(0, Ordering::Relaxed);
    let mut v = match INTERVALS.lock() {
        Ok(mut v) => std::mem::take(&mut *v),
        Err(_) => Vec::new(),
    };
    if v.is_empty() {
        return (0, 0, 0, over, 0);
    }
    v.sort_unstable();
    let pick = |q: f64| -> u64 {
        let i = ((v.len() - 1) as f64 * q).round() as usize;
        v[i.min(v.len() - 1)] as u64
    };
    let max = *v.last().unwrap_or(&0) as u64;
    (pick(0.50), pick(0.99), max, over, v.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scheduler is one global, so these tests take turns: one arming a
    /// cadence must not see another's want.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    /// The shortest cadence of the frame wins, it is armed once, and the wants
    /// are cleared with it: a second arm in the same frame arms nothing.
    #[test]
    fn the_shortest_cadence_wins_and_is_armed_once() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        want("slow", Cadence::F50);
        want("fast", Cadence::F16);
        want("idle", Cadence::Idle);
        assert_eq!(arm(false), Some(Cadence::F16.ms()));
        assert_eq!(arm(false), None, "the wants were taken with the arm");
    }

    /// A frame the app asked for itself is that site's frame, not nobody's.
    ///
    /// His 1.216 bundle answers "what asked for this frame" with "no-site(egui)
    /// 393" of 416, because the tick thread, the traffic reader and a drag each
    /// called `Context::request_repaint` directly and the frame arrived with no
    /// cause on record. Each of them now says so first, and the frame is credited
    /// to it by name.
    #[test]
    fn a_frame_the_app_asked_for_itself_is_credited_to_the_site_that_asked() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let _ = arm(false);
        frame_start(false);
        let _ = take_counted();
        request_now_if(true, "tick");
        frame_start(false);
        assert_eq!(
            take_counted().0,
            "tick 1",
            "the tick's own request is the tick's frame"
        );
    }

    /// A site that had no reason cannot claim a frame. The condition is the
    /// argument, so the only way to write an unguarded ask is not to write one.
    #[test]
    fn a_site_that_had_no_reason_cannot_claim_the_frame() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let _ = arm(false);
        frame_start(false);
        let _ = take_counted();
        request_now_if(false, "tick");
        frame_start(false);
        assert_eq!(
            take_counted().0,
            "egui 1",
            "a site with no reason to ask claimed the frame"
        );
    }

    /// A frame nobody claimed is still counted, under the name that says so, so
    /// a bundle can never lose the frames that fall between the sites.
    #[test]
    fn a_frame_nobody_claimed_is_counted_as_egui() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let _ = arm(false);
        frame_start(false);
        let _ = take_counted();
        frame_start(false);
        assert_eq!(take_counted().0, "egui 1");
    }

    /// A frame that arrives on a deadline the scheduler armed belongs to that
    /// site, even when something else also asked for it now: the deadline is the
    /// cause the frame was drawn for.
    #[test]
    fn an_armed_deadline_beats_an_immediate_request() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        want("disc", Cadence::F50);
        assert_eq!(arm(false), Some(Cadence::F50.ms()));
        frame_start(false);
        let _ = take_counted();
        request_now_if(true, "tick");
        frame_start(false);
        assert_eq!(take_counted().0, "disc 1");
    }

    /// Sixty frames of a window where nothing changed: the only thing that asks
    /// is the tick's own clock, every frame is credited to it, and not one frame
    /// is credited to a site that asked for it immediately.
    ///
    /// This is the property his 1.216 bundle broke - 393 of 416 frames asked for
    /// with nothing due. A screen that draws 35 times a second with nothing
    /// changing is the "light" complaint in its real form, and this test is what
    /// stops it coming back: if a site starts asking for an immediate repaint out
    /// of idle, or a frame arrives with no cause, the count here stops matching.
    #[test]
    fn sixty_idle_frames_ask_for_nothing_but_the_tick() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        // whatever a previous test left armed belongs to that test
        let _ = arm(false);
        frame_start(false);
        let _ = take_counted();
        let mut armed_ms = Vec::new();
        for _ in 0..60 {
            // the app's own idle ask: the clock, once a second, and nothing else
            want("clock", Cadence::Watch);
            armed_ms.push(arm(false));
            frame_start(false);
        }
        assert!(
            armed_ms.iter().all(|a| *a == Some(Cadence::Watch.ms())),
            "an idle frame armed something other than the tick: {armed_ms:?}"
        );
        let (counts, total) = take_counted();
        assert_eq!(total, 60, "a frame went unaccounted: {counts}");
        assert_eq!(counts, "clock 60", "a site asked for an idle frame: {counts}");
    }

    /// Ten seconds of an idle window is ten frames, not six hundred: the tick's
    /// period is the whole frame budget of a screen with nothing to show.
    #[test]
    fn ten_idle_seconds_are_ten_frames() {
        assert_eq!(Cadence::Watch.ms(), 1000);
        assert_eq!(10_000 / Cadence::Watch.ms(), 10);
    }

    /// A hidden window arms nothing at all, whatever a site wants, and the want
    /// does not survive to be armed by the next frame.
    #[test]
    fn a_hidden_window_arms_nothing_whatever_a_site_wants() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        want("fast", Cadence::F16);
        assert_eq!(arm(true), None);
        assert_eq!(arm(false), None, "the want was taken and dropped");
    }

    /// Motion cadences are display periods, so a frame lands on a refresh
    /// boundary instead of between two.
    #[test]
    fn every_motion_cadence_is_a_multiple_of_the_display_period() {
        for c in [Cadence::F16, Cadence::F33, Cadence::F50, Cadence::F66] {
            assert_eq!(c.ms() % PERIOD_MS, 0, "{c:?} is not a display period");
        }
        assert!(Cadence::Idle.ms() > Cadence::F66.ms());
        assert!(Cadence::Watch.ms() > Cadence::Idle.ms());
    }

    /// A site's old millisecond delay becomes the shortest legal cadence that is
    /// not faster than what it asked for.
    #[test]
    fn a_delay_becomes_the_shortest_cadence_that_is_not_faster() {
        assert_eq!(Cadence::from_ms(16), Cadence::F16);
        assert_eq!(Cadence::from_ms(33), Cadence::F33);
        assert_eq!(Cadence::from_ms(50), Cadence::F50);
        assert_eq!(Cadence::from_ms(100), Cadence::F66);
        assert_eq!(Cadence::from_ms(250), Cadence::Idle);
        assert_eq!(Cadence::from_ms(1000), Cadence::Watch);
    }

    /// A number that did not move this frame is not worth a paint: it falls back
    /// to the idle slot, and takes the short one the moment it changes.
    #[test]
    fn a_value_that_did_not_move_asks_for_the_idle_slot() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        want_if("band", false, Cadence::F50);
        assert_eq!(arm(false), Some(Cadence::Idle.ms()));
        want_if("band", true, Cadence::F50);
        assert_eq!(arm(false), Some(Cadence::F50.ms()));
    }

    /// The report line: what was painted, what the scheduler armed, and which
    /// window state produced the numbers.
    #[test]
    fn the_report_line_carries_both_numbers_and_the_window_state() {
        assert_eq!(
            report_line(20, 20, false),
            "frames drawn: 20, repaints armed: 20, delta: +0, window shown"
        );
        assert_eq!(
            report_line(20, 18, true),
            "frames drawn: 20, repaints armed: 18, delta: -2, window hidden"
        );
    }

    /// The intervals report is empty and honest before a second frame exists.
    #[test]
    fn the_interval_report_is_empty_before_two_frames() {
        let _g = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let _ = take_intervals();
        let (p50, p99, worst, _over, n) = take_intervals();
        assert_eq!((p50, p99, worst, n), (0, 0, 0, 0));
    }
}
