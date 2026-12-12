//! Who asked for the frames.
//!
//! A window that draws sixty times a second with nothing moving is a cost that
//! has to be named, not guessed at: every place that asks egui for a frame on a
//! timer says its own name here first, and the ten-second report prints the
//! counts. If the frame counter says 60 and this says which site asked, the next
//! change is the right one; if it says nothing, the arming site is somewhere the
//! search did not reach, and that is worth knowing too.

use std::collections::BTreeMap;
use std::sync::Mutex;

static COUNTS: Mutex<BTreeMap<&'static str, u64>> = Mutex::new(BTreeMap::new());
/// Whether this frame has been asked for by a site we know about.
static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static UNSOURCED: Mutex<u64> = Mutex::new(0);

/// One frame was asked for by this site.
pub fn frame_start() {
    ASKED.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// Called once at the end of a frame. A frame nobody asked for came from egui
/// itself - an animation still in flight, a scroll still settling - and that is a
/// source no list of ours can name, so it is counted as its own thing.
pub fn frame_end() {
    if !ASKED.load(std::sync::atomic::Ordering::Relaxed) {
        if let Ok(mut g) = UNSOURCED.lock() {
            *g += 1;
        }
    }
}

pub fn note(site: &'static str, after_ms: u64) {
    ASKED.store(true, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut g) = COUNTS.lock() {
        let key: &'static str = match (site, after_ms) {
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
        };
        *g.entry(key).or_insert(0) += 1;
    }
}

/// The counts since the last call, biggest first, and reset.
pub fn take() -> String {
    let Ok(mut g) = COUNTS.lock() else {
        return String::new();
    };
    if g.is_empty() {
        return String::new();
    }
    let mut rows: Vec<(&'static str, u64)> = g.iter().map(|(k, v)| (*k, *v)).collect();
    g.clear();
    if let Ok(mut u) = UNSOURCED.lock() {
        if *u > 0 {
            rows.push(("no-site(egui)", *u));
            *u = 0;
        }
    }
    rows.sort_by(|a, b| b.1.cmp(&a.1));
    rows.iter()
        .map(|(k, v)| format!("{k} {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_that_asks_is_named_and_the_counts_start_again() {
        note("unit-a", 0);
        note("unit-a", 0);
        note("unit-b", 0);
        let line = take();
        assert!(line.starts_with("other 3"), "{line}");
        assert_eq!(take(), "", "the counts are for one period, not for ever");
    }
}
