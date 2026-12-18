//! The gaps nobody can explain, and what was happening just before them.
//!
//! His bundles carry a ten-second line with the frame gaps in it, and for a
//! whole evening the answer to "why did the window stop for 984 ms" was "there
//! is nothing in the log" - the app recorded who *asked* for a frame, never why
//! a frame arrived late. A cause guessed from that is a guess.
//!
//! So: every gap over [`SLOW_MS`] is kept with the length of our own frame body
//! that preceded it, and the last few actions the app took, with their age. The
//! line this produces either names the holder of the frame or proves it was not
//! in our frame body at all, which is a different bug with a different fix.
//!
//! What it costs: one `Instant::now()` and one lock per action, and actions are
//! clicks, connects, stops and answers, not frames. The frame path pays nothing
//! but the comparison it already made.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Instant;

/// A gap is only worth a line when it is *late*: longer than the deadline the
/// scheduler armed plus this much slack. The tick itself is not jank - his 1.202
/// bundle showed the instrument flagging six 240-249 ms gaps in every connected
/// block, all of them the 250 ms cadence arriving on time, which is how a line
/// teaches its reader to ignore it.
pub const SLACK_MS: u64 = 50;

/// With nothing armed, a window is asleep by design, so only a gap this long is
/// worth a word: that is the shape of the stop defect, not of an idle second.
pub const UNARMED_SLOW_MS: u64 = 1500;

/// A frame body at or over this is ours, and it is the number to fix: a 410 ms
/// body is a frozen window whatever the gap around it was.
pub const SLOW_BODY_MS: f64 = 100.0;

/// How many actions are kept. The gap line prints them all, oldest first.
const ACTIONS: usize = 6;

/// How many slow gaps one ten-second block reports. Beyond this the block is
/// already telling the story and the rest is repetition.
const PER_BLOCK: usize = 6;

struct Done {
    at: Instant,
    what: &'static str,
    on_window: bool,
}

static ACTIONS_RING: Mutex<VecDeque<Done>> = Mutex::new(VecDeque::new());
static SLOW: Mutex<Vec<(u64, f64)>> = Mutex::new(Vec::new());
static SLOW_BODIES: Mutex<Vec<Body>> = Mutex::new(Vec::new());
static LAST_BODY_MS: Mutex<Option<f64>> = Mutex::new(None);

/// Note something the app did, for the next gap line to name.
pub fn note(what: &'static str) {
    let at = Instant::now();
    // where it ran, decided here rather than guessed at the report: the action
    // and the thread are known at the same moment and never again
    let on_window = crate::cpuprof::on_window_thread();
    if let Ok(mut ring) = ACTIONS_RING.lock() {
        if ring.len() == ACTIONS {
            ring.pop_front();
        }
        ring.push_back(Done { at, what, on_window });
    }
}

/// The end of a frame: how long our own body took. The gap that follows is
/// either ours (the body ran long) or not (the body was cheap and the frame
/// still did not arrive), and that difference decides which fix is the real one.
pub fn note_body(body_ms: f64) {
    if let Ok(mut last) = LAST_BODY_MS.lock() {
        *last = Some(body_ms);
    }
    // A body this long is our own code taking the time, and the actions before
    // it are the only clue to which part: kept with the same ring the gaps use.
    if body_ms >= SLOW_BODY_MS {
        let now = Instant::now();
        let recent = ACTIONS_RING
            .lock()
            .map(|r| {
                r.iter()
                    .map(|a| (a.what, now.duration_since(a.at).as_millis() as u64, a.on_window))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if let Ok(mut v) = SLOW_BODIES.lock() {
            if v.len() < PER_BLOCK {
                v.push((body_ms, recent));
            }
        }
    }
}

/// A frame started `gap_ms` after the last one: keep it if it is slow.
pub fn note_gap(gap_ms: u64, armed_ms: Option<u64>) {
    // Late, not merely long: a gap the scheduler asked for is the app working.
    let late = match armed_ms {
        Some(a) => gap_ms > a + SLACK_MS,
        None => gap_ms > UNARMED_SLOW_MS,
    };
    if !late {
        return;
    }
    let body = LAST_BODY_MS
        .lock()
        .ok()
        .and_then(|b| *b)
        .unwrap_or(0.0);
    if let Ok(mut slow) = SLOW.lock() {
        if slow.len() < PER_BLOCK {
            slow.push((gap_ms, body));
        }
    }
}

/// One slow gap: its length in milliseconds, and the length of our own frame
/// body that ended just before it.
pub type Gap = (u64, f64);

/// One action: its name, how long ago it happened, and whether it ran on the
/// window's own thread.
pub type Action = (&'static str, u64, bool);

/// A frame of ours that took too long, and what ran before it.
pub type Body = (f64, Vec<Action>);

/// The slow gaps of this block, and the actions that led to them, drained once
/// per report. The actions are printed with their age at the report, which is
/// enough to line them up with a gap inside the same ten seconds.
pub fn take_slow() -> (Vec<Gap>, Vec<Action>) {
    let gaps = SLOW.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default();
    let now = Instant::now();
    let actions = ACTIONS_RING
        .lock()
        .map(|r| {
            r.iter()
                .map(|a| (a.what, now.duration_since(a.at).as_millis() as u64, a.on_window))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    (gaps, actions)
}

/// The slow bodies of this block: a frame whose own code took the time, with the
/// actions before it.
pub fn take_bodies() -> Vec<Body> {
    SLOW_BODIES
        .lock()
        .map(|mut v| std::mem::take(&mut *v))
        .unwrap_or_default()
}

/// One line per block, or nothing when no frame was late.
///
/// The shape is chosen so the answer is readable without a chart: the longest
/// gap first, then whether our own body was the cost, then what the app had
/// just done.
pub fn report_bodies(bodies: &[Body], phase: &str) -> Option<String> {
    if bodies.is_empty() {
        return None;
    }
    let worst = bodies.iter().map(|(b, _)| *b).fold(0.0, f64::max);
    let mut out = format!(
        "slow bodies: {} frame(s) of ours over {SLOW_BODY_MS:.0} ms in this block, worst {worst:.1} ms, phase {phase}",
        bodies.len()
    );
    if let Some((ms, acts)) = bodies.iter().max_by(|a, b| a.0.total_cmp(&b.0)) {
        out.push_str(&format!("; the {ms:.1} ms frame ran after: "));
        if acts.is_empty() {
            out.push_str("nothing recorded");
        } else {
            let list: Vec<String> = acts
                .iter()
                .map(|(w, age, on_window)| {
                    format!(
                        "{w} {age} ms before it on the {}",
                        if *on_window { "window thread" } else { "worker" }
                    )
                })
                .collect();
            out.push_str(&list.join(", "));
        }
    }
    Some(out)
}

pub fn report(gaps: &[Gap], actions: &[Action], phase: &str) -> Option<String> {
    if gaps.is_empty() {
        return None;
    }
    let worst = gaps.iter().map(|(g, _)| *g).max().unwrap_or(0);
    let bodies: Vec<String> = gaps
        .iter()
        .map(|(g, b)| format!("{g} ms (our body before it {b:.1} ms)"))
        .collect();
    let mut out = format!(
        "late frames: {} in this block, worst {worst} ms late, phase {phase}; {}",
        gaps.len(),
        bodies.join(", ")
    );
    if !actions.is_empty() {
        let list: Vec<String> = actions
            .iter()
            .map(|(w, age, on_window)| {
                format!(
                    "{w} {age} ms ago on the {}",
                    if *on_window { "window thread" } else { "worker" }
                )
            })
            .collect();
        out.push_str("; before it: ");
        out.push_str(&list.join(", "));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gaps below the threshold are dropped, and the slow ones keep the body
    /// time of the frame that ended them: a 900 ms gap after a 2 ms body is not
    /// our frame's fault, and the line has to be able to say so.
    #[test]
    fn a_slow_gap_keeps_the_body_time_of_the_frame_before_it() {
        let _ = take_slow();
        note_body(2.5);
        note_gap(99, Some(250));
        note_gap(984, Some(250));
        let (gaps, _) = take_slow();
        assert_eq!(gaps.len(), 1, "only the slow gap is kept: {gaps:?}");
        assert_eq!(gaps[0], (984, 2.5));
        // and a gap the scheduler asked for is not late at all
        let _ = take_slow();
        note_gap(249, Some(250));
        note_gap(320, Some(250));
        let (gaps, _) = take_slow();
        assert_eq!(gaps.len(), 1, "the tick itself is not a slow frame: {gaps:?}");
        assert_eq!(gaps[0].0, 320);
    }

    /// The ring keeps the last few actions in order and forgets the oldest, so a
    /// long session cannot grow it.
    #[test]
    fn the_action_ring_keeps_the_newest_actions() {
        let _ = take_slow();
        for w in ["one", "two", "three", "four", "five", "six", "seven"] {
            note(w);
        }
        let (_, actions) = take_slow();
        assert_eq!(actions.len(), ACTIONS);
        assert_eq!(actions.last().map(|(w, _, _)| *w), Some("seven"));
        assert!(
            !actions.iter().any(|(w, _, _)| *w == "one"),
            "the oldest action is gone: {actions:?}"
        );
    }

    /// The line names the gap, the body and the phase, and says nothing at all
    /// when no frame was late.
    #[test]
    fn the_line_reads_as_an_answer_or_does_not_exist() {
        assert!(report(&[], &[], "idle").is_none());
        let s = report(&[(984, 1.3), (537, 0.7)], &[("stop clicked", 900, true)], "up")
            .expect("a line");
        assert!(s.contains("worst 984 ms late"), "{s}");
        assert!(s.contains("phase up"), "{s}");
        assert!(s.contains("our body before it 1.3 ms"), "{s}");
        assert!(s.contains("stop clicked"), "{s}");
        assert!(s.contains("on the window thread"), "the action says where it ran: {s}");
    }

    /// An action records where it ran, and the line says so: "stop clicked" on
    /// the window thread is the click handler's cost, the same action on a
    /// worker is not, and a line that does not distinguish them is not an answer.
    #[test]
    fn an_action_says_which_thread_it_ran_on() {
        let _ = take_slow();
        crate::cpuprof::register_here("ui");
        note("on the window");
        let (_, actions) = take_slow();
        let (_, _, on_window) = *actions.last().expect("the action was kept");
        assert!(on_window, "the window's own thread is recognised as such: {actions:?}");
        let line = report(&[(120, 1.0)], &actions, "idle").expect("a line");
        assert!(line.contains("on the window thread"), "{line}");
    }

    /// A slow body is reported on its own, with the actions before it: his 1.202
    /// bundle has one frame of ours at 410.8 ms in a block whose gaps were all
    /// on time, and that frame is the real cost.
    #[test]
    fn a_slow_body_is_its_own_line() {
        let _ = take_bodies();
        note("stats answer");
        note_body(410.8);
        note_body(0.4);
        let bodies = take_bodies();
        assert_eq!(bodies.len(), 1, "only the slow body is kept: {bodies:?}");
        let line = report_bodies(&bodies, "up").expect("a line");
        assert!(line.contains("410.8 ms"), "{line}");
        assert!(line.contains("stats answer"), "{line}");
        assert!(report_bodies(&[], "up").is_none(), "nothing slow, nothing said");
    }
}
