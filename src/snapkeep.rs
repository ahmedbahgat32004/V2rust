//! What a page draws when a reading arrives with nothing in it.
//!
//! Two pages read the same per-app snapshot - Apps and Traffic - and both of
//! them flickered: full in one frame, empty in the next, with the header still
//! drawn. That is one list being replaced by an empty one, not two pages
//! repainting differently, so the decision lives here, in the library, where a
//! test can hold it and where the next page that reads the snapshot gets it
//! without doing anything.
//!
//! The rule is one line long: an empty reading never replaces a populated one.
//! A probe that answers with nothing is not evidence that every program
//! stopped, and the age of the reading that is on screen is what the page shows
//! instead of a blank list.

/// What to draw, and whether it is older than the poll that should have
/// replaced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keep {
    /// true: draw the reading already on screen instead of the new one
    pub keep_last: bool,
    /// how old the reading on screen is, when it is being kept
    pub stale_secs: Option<u64>,
}

/// The decision, from the shape of the two readings: how many live rows and how
/// many session rows each one has.
pub fn decide(prev: (usize, usize), fresh: (usize, usize), age_secs: u64) -> Keep {
    let fresh_has_rows = fresh.0 > 0 || fresh.1 > 0;
    let prev_has_rows = prev.0 > 0 || prev.1 > 0;
    if fresh_has_rows || !prev_has_rows {
        Keep {
            keep_last: false,
            stale_secs: None,
        }
    } else {
        Keep {
            keep_last: true,
            stale_secs: Some(age_secs),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The flicker the owner reported on two pages at once: a populated list,
    /// then a failure, then an answer that came back with nothing in it. The
    /// rows stay, and the page knows how old they are.
    #[test]
    fn an_empty_reading_never_replaces_a_populated_one() {
        let populated = (2, 2);
        // a failed probe: nothing new arrived at all
        let after_failure = decide(populated, (0, 0), 2);
        assert!(after_failure.keep_last, "a failure blanked a populated list");
        assert_eq!(after_failure.stale_secs, Some(2), "the age is not shown");
        // and an answer that arrived with nothing in it is the same thing
        let after_empty = decide(populated, (0, 0), 3);
        assert!(after_empty.keep_last, "an empty answer blanked a populated list");
        assert_eq!(after_empty.stale_secs, Some(3));
        // one live row with no session rows is still a reading
        assert!(!decide(populated, (1, 0), 4).keep_last);
        assert!(!decide(populated, (0, 1), 4).keep_last);
    }

    /// Nothing has ever been read: an empty answer is the truth, and the page
    /// says it is waiting for its first reading.
    #[test]
    fn an_empty_reading_is_the_truth_before_the_first_one() {
        let k = decide((0, 0), (0, 0), 1);
        assert!(!k.keep_last);
        assert_eq!(k.stale_secs, None);
    }

    /// A real reading always replaces what is on screen, whatever it holds.
    #[test]
    fn a_reading_with_rows_replaces_the_list() {
        let k = decide((5, 5), (3, 3), 0);
        assert!(!k.keep_last);
        assert_eq!(k.stale_secs, None);
    }
}
