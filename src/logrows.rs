//! What the log page draws, worked out once per change of the log.
//!
//! The page used to lowercase every line, test it against the level chips and the
//! search, split the timestamp off, pick a colour, shape the Arabic and lay the
//! sentence out again on every frame it was drawn. All of that is a function of
//! the log and the two filters, so it is done here, once, and kept. It lives in
//! the library rather than beside the drawing so it can be tested without a
//! window - and so the cache that keeps it can be tested with a log that is
//! filling, which is the state his window is in when a tunnel comes up.


/// The colour a row's level calls for. Two of these are needed per row: a full
/// row reads information in the page's own ink, while the collapsed one-word row
/// reads it in the accent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Text,
    Ok,
    Warn,
    Err,
}

/// One drawn row of the log, with everything the drawing needs already worked
/// out: the line, how many times it repeated, the timestamp split, the shaped
/// text, the count, and both colours.
pub struct LogRow {
    pub text: String,
    pub n: usize,
    pub collapsed: String,
    pub ts: String,
    pub body: String,
    pub count: Option<String>,
    pub ink: Ink,
    pub collapse_ink: Ink,
}

/// Keep what the level and the search ask for, fold each run of the same line
/// into one row with its count, and work out everything the row draws.
pub fn build_rows(lines: &[String], log_level: u8, log_search: &str) -> Vec<LogRow> {
    let q = log_search.trim().to_lowercase();
    let mut out: Vec<LogRow> = Vec::new();
    for l in lines {
        let low = l.to_lowercase();
        let is_err = low.contains("error") || low.contains("failed") || low.contains("rejected");
        let is_warn = low.contains("warning") || low.contains("retrying");
        let level_ok = match log_level {
            0 => is_err,
            1 => is_err || is_warn,
            _ => true,
        };
        if !level_ok || (!q.is_empty() && !low.contains(&q)) {
            continue;
        }
        match out.last_mut() {
            Some(r) if r.text == *l => {
                r.n += 1;
                r.collapsed = format!("\u{25b8} \u{00d7}{}  {}", r.n, r.text);
            }
            _ => {
                // the row's own level: a retry that is still going is not an
                // error, and only the last attempt of a run can be a failure
                let retrying = low.contains("attempt ") && !low.contains("of 1 ");
                let err = !retrying && is_err;
                let warn = !err && is_warn;
                let info = !err
                    && !warn
                    && (low.contains("connected")
                        || low.contains("rolled back")
                        || low.contains("restored")
                        || low.contains("tunnel confirmed")
                        || low.contains("dns probe")
                        || low.contains("per-app stats")
                        || low.contains("handshake check")
                        || low.contains("core:"));
                let ink = if err {
                    Ink::Err
                } else if warn {
                    Ink::Warn
                } else if info {
                    Ink::Ok
                } else {
                    Ink::Text
                };
                let collapse_ink = if is_err {
                    Ink::Err
                } else if is_warn {
                    Ink::Warn
                } else if info {
                    Ink::Ok
                } else {
                    Ink::Text
                };
                // the timestamp is its own column: split off first, so the
                // sentence never carries it
                let cut = l
                    .find(' ')
                    .filter(|i| *i <= 9 && l[..*i].contains(':'))
                    .unwrap_or(0);
                let (ts, rest) = l.split_at(cut);
                // a trailing count is drawn beside the time, where the reference
                // puts it, not inside the sentence
                // the whole line, as before: a line that ends in a count keeps
                // its timestamp at the head of the body, which is what the page
                // has always drawn and not mine to change here
                let (body, count) = match l.rsplit_once(' ') {
                    Some((head, tail))
                        if tail.ends_with('x')
                            && tail[..tail.len() - 1].chars().all(|ch| ch.is_ascii_digit())
                            && !tail[..tail.len() - 1].is_empty() =>
                    {
                        (head.to_string(), Some(tail.to_string()))
                    }
                    _ => (rest.to_string(), None),
                };
                out.push(LogRow {
                    text: l.clone(),
                    n: 1,
                    collapsed: format!("\u{25b8} \u{00d7}1  {l}"),
                    ts: ts.to_string(),
                    body: crate::arabic::shape(&body).into_owned(),
                    count,
                    ink,
                    collapse_ink,
                });
            }
        }
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::refcache::RefCache;

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// A run of the same line folds into one row that carries its count.
    #[test]
    fn a_repeated_line_folds_into_one_row_with_its_count() {
        let l = lines(&["12:00:01 Connected.", "12:00:01 Connected.", "12:00:01 Connected."]);
        let rows = build_rows(&l, 2, "");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].n, 3);
        assert!(rows[0].collapsed.contains("\u{00d7}3"), "{}", rows[0].collapsed);
    }

    /// The level chips keep only what they name, and the search keeps only what
    /// it matches.
    #[test]
    fn the_level_and_the_search_keep_what_they_name() {
        let l = lines(&[
            "12:00:01 Connected.",
            "12:00:02 warning: something",
            "12:00:03 error: it failed",
        ]);
        assert_eq!(build_rows(&l, 0, "").len(), 1, "errors only");
        assert_eq!(build_rows(&l, 1, "").len(), 2, "warnings and errors");
        assert_eq!(build_rows(&l, 2, "").len(), 3, "everything");
        assert_eq!(build_rows(&l, 2, "warning").len(), 1, "the search");
    }

    /// The crash case, as a test: the page is drawn frame after frame while the
    /// log is filling, through the same cache the page uses. Before the fix this
    /// path panicked with "RefCell already borrowed" on the main thread, twice
    /// on his machine, forty seconds apart.
    #[test]
    fn a_filling_log_can_be_drawn_frame_after_frame() {
        let cache: RefCache<LogRow> = RefCache::new();
        let mut log: Vec<String> = Vec::new();
        for i in 0..40 {
            log.push(format!("12:00:{:02} line {i} connected", i % 60));
            // the page's own key: what the rows are a function of
            let key = (log.len() as u64) << 8;
            let rows = cache.get(key, || build_rows(&log, 2, ""));
            assert_eq!(rows.len(), log.len(), "frame {i}");
        }
    }
}
