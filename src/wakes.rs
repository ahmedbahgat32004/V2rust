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

/// One frame was asked for by this site.
pub fn note(site: &'static str) {
    if let Ok(mut g) = COUNTS.lock() {
        *g.entry(site).or_insert(0) += 1;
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
        note("unit-a");
        note("unit-a");
        note("unit-b");
        let line = take();
        assert!(line.starts_with("unit-a 2"), "{line}");
        assert!(line.contains("unit-b 1"), "{line}");
        assert_eq!(take(), "", "the counts are for one period, not for ever");
    }
}
