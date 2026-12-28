//! What the log page draws, worked out once per change of the log.
//!
//! The page used to lowercase every line, test it against the level chips and the
//! search, split the timestamp off, pick a colour, shape the Arabic and lay the
//! sentence out again on every frame it was drawn. All of that is a function of
//! the log and the two filters, so it is done here, once, and kept. It lives in
//! the library rather than beside the drawing so it can be tested without a
//! window - and so the cache that keeps it can be tested with a log that is
//! filling, which is the state his window is in when a tunnel comes up.
//!
//! The first version kept the rows under a key of "how many lines and what the
//! last one was", so every new line rebuilt every row: with the detailed log on
//! and the window at its 2000-line cap, one line cost 2000 lowercases, 2000
//! searches, 2000 shapes. That is the wrong shape for a log, which only ever
//! grows at the end and drops from the front. `RowBuilder` keeps the rows and
//! the window they were built from, and a new line costs that line; a line
//! leaving the front costs the one run it was part of. `build_rows` is kept as
//! the whole-log reference, and the test that matters drives both through the
//! same sequence and compares them row for row.

use std::collections::VecDeque;
use std::sync::Arc;

/// The colour a row's level calls for. Two of these are needed per row: a full
/// row reads information in the page's own ink, while the collapsed one-word row
/// reads it in the accent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ink {
    Text,
    Ok,
    Warn,
    Err,
}

/// One drawn row of the log, with everything the drawing needs already worked
/// out: the line, how many times it repeated, the timestamp split, the shaped
/// text, the count, and both colours.
#[derive(Clone)]
pub struct LogRow {
    pub text: String,
    pub n: usize,
    pub collapsed: String,
    pub ts: String,
    pub body: String,
    pub count: Option<String>,
    pub ink: Ink,
    pub collapse_ink: Ink,
    /// Where the run sits in the source, counted from the start of the session:
    /// from the first line it folded in, to one past the last line it covers.
    /// It is what lets a line leaving the window cost the run it was in and
    /// nothing else.
    src_from: usize,
    src_to: usize,
}

/// Keep what the level and the search ask for, fold each run of the same line
/// into one row with its count, and work out everything the row draws.
pub fn build_rows(lines: &[String], log_level: u8, log_search: &str) -> Vec<LogRow> {
    build_rows_from(lines.iter(), log_level, log_search, 0)
}

/// The same, over any iterator of lines, with the rows told where they start in
/// the source. The page's log is a deque, and copying 2000 lines out of it to
/// hand them over as a slice is work the page does not need to do.
fn build_rows_from<'a>(
    lines: impl Iterator<Item = &'a String>,
    log_level: u8,
    log_search: &str,
    base: usize,
) -> Vec<LogRow> {
    let q = log_search.trim().to_lowercase();
    let mut out: Vec<LogRow> = Vec::new();
    for (i, l) in lines.enumerate() {
        let abs = base + i;
        let low = l.to_lowercase();
        if !keep(&low, log_level, &q) {
            if let Some(r) = out.last_mut() {
                r.src_to = abs + 1;
            }
            continue;
        }
        if let Some(r) = out.last_mut() {
            if r.text == *l {
                r.n += 1;
                r.collapsed = collapsed(r.n, &r.text);
                r.src_to = abs + 1;
                continue;
            }
        }
        out.push(row_for(l, &low, abs));
    }
    out
}

fn collapsed(n: usize, text: &str) -> String {
    format!("\u{25b8} \u{00d7}{n}  {text}")
}

fn keep(low: &str, log_level: u8, q: &str) -> bool {
    let is_err = is_err(low);
    let is_warn = is_warn(low);
    let level_ok = match log_level {
        0 => is_err,
        1 => is_err || is_warn,
        _ => true,
    };
    level_ok && (q.is_empty() || low.contains(q))
}

fn is_err(low: &str) -> bool {
    low.contains("error") || low.contains("failed") || low.contains("rejected")
}

fn is_warn(low: &str) -> bool {
    low.contains("warning") || low.contains("retrying")
}

fn row_for(l: &str, low: &str, abs: usize) -> LogRow {
    let (is_err, is_warn) = (is_err(low), is_warn(low));
    // the row's own level: a retry that is still going is not an error, and only
    // the last attempt of a run can be a failure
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
    // the timestamp is its own column: split off first, so the sentence never
    // carries it
    let cut = l
        .find(' ')
        .filter(|i| *i <= 9 && l[..*i].contains(':'))
        .unwrap_or(0);
    let (ts, rest) = l.split_at(cut);
    // a trailing count is drawn beside the time, where the reference puts it,
    // not inside the sentence
    // the whole line, as before: a line that ends in a count keeps its
    // timestamp at the head of the body, which is what the page has always drawn
    // and not mine to change here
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
    LogRow {
        text: l.to_string(),
        n: 1,
        collapsed: collapsed(1, l),
        ts: ts.to_string(),
        body: crate::arabic::shape(&body).into_owned(),
        count,
        ink,
        collapse_ink,
        src_from: abs,
        src_to: abs + 1,
    }
}

/// The rows for the log, kept up to date as the log grows at the end and drops
/// from the front.
///
/// The state is the rows and the window they were built from: how many lines,
/// and the two ends of it. Those three are enough to tell an append from a slide
/// from a log that was replaced, and the two ends are checked again after the
/// slide is worked out - a log whose first line repeats would otherwise look
/// like it never moved.
pub struct RowBuilder {
    rows: Arc<Vec<LogRow>>,
    level: u8,
    search: String,
    q: String,
    /// the source line the rows start at, counted from the start of the session
    base: usize,
    seen_len: usize,
    /// the log's push count when the rows were built: the difference is the
    /// lines that arrived since
    seen_pushed: u64,
    /// the source lines folded since the last rebuild: what an append costs,
    /// so a test can say the number rather than a shape of words
    folded: usize,
}

impl Default for RowBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl RowBuilder {
    pub fn new() -> Self {
        Self {
            rows: Arc::new(Vec::new()),
            level: 2,
            search: String::new(),
            q: String::new(),
            base: 0,
            seen_len: 0,
            seen_pushed: 0,
            folded: 0,
        }
    }

    /// The rows for the log as it is now, doing the work for the lines that are
    /// new and for the run the window cut into, and nothing else.
    ///
    /// `pushed` is the log's own count of every line it has ever held. With it,
    /// "what is new" is arithmetic rather than a guess: the window is the last
    /// `lines.len()` of everything pushed, so the lines since the last sync are
    /// the last `pushed - seen_pushed` of the window, and what left the front is
    /// the rest. The guess this replaces - the ends of the window - could not
    /// tell an append from a slide when two lines read alike, which in a log is
    /// most of the time.
    pub fn sync(
        &mut self,
        lines: &VecDeque<String>,
        pushed: u64,
        log_level: u8,
        log_search: &str,
    ) -> Arc<Vec<LogRow>> {
        let n = lines.len();
        let filters_changed = log_level != self.level || log_search.trim().to_lowercase() != self.q;
        if filters_changed || self.seen_len == 0 || n == 0 || pushed < self.seen_pushed {
            self.rebuild(lines, pushed, log_level, log_search);
            return self.rows.clone();
        }
        let fresh = (pushed - self.seen_pushed) as usize;
        // the window holds the last n lines of everything pushed; the rows were
        // built from the n that ended at seen_pushed
        let shift = (self.seen_len + fresh).saturating_sub(n);
        if shift > self.seen_len {
            self.rebuild(lines, pushed, log_level, log_search);
            return self.rows.clone();
        }
        // The rows have to agree with the line the window now starts at: the
        // rows carry where they sit in the source, so the first one still in the
        // window names it. A log that was emptied and filled again passes the
        // arithmetic and fails here, which is why it is checked.
        let new_start = self.base + shift;
        let row_here = self.rows.iter().find(|r| r.src_to > new_start);
        let line_here = lines
            .iter()
            .find(|l| keep(&l.to_lowercase(), log_level, &self.q));
        let agrees = match (row_here, line_here) {
            (Some(r), Some(l)) => r.text == **l,
            (None, None) => true,
            _ => false,
        };
        if !agrees {
            self.rebuild(lines, pushed, log_level, log_search);
            return self.rows.clone();
        }
        let start = n - fresh;
        if shift > 0 {
            self.drop_front(lines, shift);
        }
        self.append(lines, start);
        self.seen_len = n;
        self.seen_pushed = pushed;
        self.rows.clone()
    }

    /// The rows as they stand, without looking at the log.
    pub fn rows(&self) -> Arc<Vec<LogRow>> {
        self.rows.clone()
    }

    /// The lines folded since the rows were last rebuilt: the work an append
    /// costs, for a test to name.
    pub fn folded(&self) -> usize {
        self.folded
    }

    /// Forget everything: the next `sync` builds from scratch.
    pub fn clear(&mut self) {
        *self = Self::new();
    }

    fn rebuild(
        &mut self,
        lines: &VecDeque<String>,
        pushed: u64,
        log_level: u8,
        log_search: &str,
    ) {
        let rows = build_rows_from(lines.iter(), log_level, log_search, 0);
        self.folded += lines.len();
        self.rows = Arc::new(rows);
        self.level = log_level;
        self.search = log_search.to_string();
        self.q = log_search.trim().to_lowercase();
        self.base = 0;
        self.seen_len = lines.len();
        self.seen_pushed = pushed;
    }

    /// `shift` lines left the front of the window. The rows that were entirely
    /// in those lines go; the row the window cut into has its run recounted from
    /// what is left of it, which is the only row a dropped line can change.
    fn drop_front(&mut self, lines: &VecDeque<String>, shift: usize) {
        let new_base = self.base + shift;
        self.base = new_base;
        let gone = self
            .rows
            .iter()
            .take_while(|r| r.src_to <= new_base)
            .count();
        if gone > 0 {
            Arc::make_mut(&mut self.rows).drain(..gone);
        }
        let cut_into = self
            .rows
            .first()
            .map(|r| r.src_from < new_base)
            .unwrap_or(false);
        if !cut_into {
            return;
        }
        // recount the run from the window: the same rule the whole-log build
        // uses, so the two can be compared line for line
        let text = self.rows[0].text.clone();
        let mut n = 0usize;
        let mut first: Option<usize> = None;
        let mut end = new_base;
        // only the lines the rows were built from: the ones past them are the
        // append's to fold, and folding them here would count them twice
        let covered = self.seen_len.saturating_sub(shift);
        for (i, l) in lines.iter().take(covered).enumerate() {
            let abs = new_base + i;
            let low = l.to_lowercase();
            if !keep(&low, self.level, &self.q) {
                if n > 0 {
                    end = abs + 1;
                }
                continue;
            }
            if *l == text {
                n += 1;
                self.folded += 1;
                if first.is_none() {
                    first = Some(abs);
                }
                end = abs + 1;
            } else {
                break;
            }
        }
        let rows = Arc::make_mut(&mut self.rows);
        match first {
            Some(f) if n > 0 => {
                rows[0].n = n;
                rows[0].src_from = f;
                rows[0].src_to = end;
                rows[0].collapsed = collapsed(n, &rows[0].text);
            }
            // every line of that run has left the window
            _ => {
                rows.remove(0);
            }
        }
    }

    /// Fold the lines from `start` on, which are the ones the rows have not seen.
    fn append(&mut self, lines: &VecDeque<String>, start: usize) {
        let base = self.base;
        for (i, l) in lines.iter().enumerate().skip(start) {
            let abs = base + i;
            let low = l.to_lowercase();
            self.folded += 1;
            if !keep(&low, self.level, &self.q) {
                if let Some(r) = Arc::make_mut(&mut self.rows).last_mut() {
                    r.src_to = abs + 1;
                }
                continue;
            }
            let rows = Arc::make_mut(&mut self.rows);
            if let Some(r) = rows.last_mut() {
                if r.text == *l {
                    r.n += 1;
                    r.src_to = abs + 1;
                    r.collapsed = collapsed(r.n, &r.text);
                    continue;
                }
            }
            rows.push(row_for(l, &low, abs));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refcache::RefCache;

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }



    /// Every field a drawn row shows, so two rows can be compared without
    /// knowing where they came from.
    fn same(a: &LogRow, b: &LogRow) -> bool {
        a.text == b.text
            && a.n == b.n
            && a.collapsed == b.collapsed
            && a.ts == b.ts
            && a.body == b.body
            && a.count == b.count
            && a.ink == b.ink
            && a.collapse_ink == b.collapse_ink
    }

    fn assert_same(got: &[LogRow], want: &[LogRow], what: &str) {
        assert_eq!(got.len(), want.len(), "{what}: row count");
        for (i, (g, w)) in got.iter().zip(want).enumerate() {
            assert!(
                same(g, w),
                "{what}: row {i} differs\n  built: {:?} n={}\n  whole: {:?} n={}",
                g.text,
                g.n,
                w.text,
                w.n
            );
        }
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

    /// The rule the whole builder exists for: appending a line costs that line,
    /// not the window. A 2000-line log at its cap, one line in, one line out.
    #[test]
    fn a_line_arriving_costs_that_line_and_not_the_window() {
        let mut b = RowBuilder::new();
        let mut log: VecDeque<String> = VecDeque::new();
        let mut pushed = 0u64;
        for i in 0..2000 {
            log.push_back(format!("12:00:{:02} line {i} connected", i % 60));
            pushed += 1;
        }
        let first = b.sync(&log, pushed, 2, "");
        assert_eq!(first.len(), 2000);
        let whole = b.folded();
        assert_eq!(whole, 2000, "the first build folds the window once");
        // one more line, and the window drops its first: the cap is 2000 in the
        // app, so this is the state his page is in with the detailed log on
        log.pop_front();
        log.push_back("12:01:00 line 2000 connected".to_string());
        pushed += 1;
        let after = b.sync(&log, pushed, 2, "");
        let cost = b.folded() - whole;
        assert_eq!(
            cost, 1,
            "one line at the cap folded {cost} lines; the whole window is {} and that is what \
             it used to fold for every line",
            log.len()
        );
        assert_eq!(after.len(), 2000);
    }

    /// The builder and the whole-log build have to agree row for row, through
    /// every shape a log takes: appends, repeats that fold, lines that leave the
    /// front, filters that change, and a log that is emptied and filled again.
    #[test]
    fn the_builder_agrees_with_the_whole_log_build_line_for_line() {
        let mut b = RowBuilder::new();
        let mut log: VecDeque<String> = VecDeque::new();
        let mut level = 2u8;
        let mut search = String::new();
        let mut pushed = 0u64;
        // a fixed sequence, so a failure is the same failure twice
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = |m: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % m
        };
        let pool = [
            "12:00:01 Connected.",
            "12:00:02 warning: something",
            "12:00:03 error: it failed",
            "12:00:04 core: started",
            "12:00:05 ping 42 ms",
            "12:00:06 attempt 2 of 3 failed",
            "12:00:07 per-app stats ready",
            "12:00:08 Connected.",
        ];
        for step in 0..400 {
            match next(10) {
                0..=5 => {
                    let line = pool[next(pool.len() as u64) as usize];
                    log.push_back(format!("{line} #{}", next(3)));
                    pushed += 1;
                    if log.len() > 40 {
                        log.pop_front();
                    }
                }
                6..=7 => {
                    if log.len() > 5 {
                        let k = 1 + next(3) as usize;
                        for _ in 0..k {
                            log.pop_front();
                        }
                    }
                }
                8 => {
                    level = next(3) as u8;
                }
                _ => {
                    search = match next(3) {
                        0 => String::new(),
                        1 => "warning".to_string(),
                        _ => "connected".to_string(),
                    };
                }
            }
            let got = b.sync(&log, pushed, level, &search);
            let want: Vec<String> = log.iter().cloned().collect();
            let whole = build_rows(&want, level, &search);
            assert_same(got.as_slice(), &whole, &format!("step {step}"));
        }
        // and a log that is emptied and filled again starts over
        level = 2;
        search.clear();
        log.clear();
        let empty = b.sync(&log, pushed, level, &search);
        assert!(empty.is_empty());
        log.push_back("12:10:00 Connected.".to_string());
        pushed += 1;
        let one = b.sync(&log, pushed, level, &search);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].text, "12:10:00 Connected.");
    }

    /// A duplicate first line is the case that makes "the front did not move" a
    /// guess: the two ends are checked together, so the builder rebuilds instead
    /// of drifting.
    #[test]
    fn a_log_whose_first_line_repeats_does_not_drift() {
        let mut b = RowBuilder::new();
        let mut log: VecDeque<String> = VecDeque::new();
        let mut pushed = 0u64;
        for _ in 0..10 {
            log.push_back("12:00:00 same line".to_string());
            pushed += 1;
        }
        b.sync(&log, pushed, 2, "");
        log.pop_front();
        log.push_back("12:00:01 other line".to_string());
        pushed += 1;
        let got = b.sync(&log, pushed, 2, "");
        let want = build_rows(&log.iter().cloned().collect::<Vec<_>>(), 2, "");
        assert_same(got.as_slice(), &want, "a repeated first line");
        assert_eq!(got[0].n, 9);
    }
}
