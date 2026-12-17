//! The outbound dials, counted from the core's own log.
//!
//! Lives in the library so the diagnostics bundle can print the numbers and the
//! window can show them: the process that reads the core's output is the
//! binary's, and a counter that only the binary can see cannot be reported.

/// What the core's own log says about outbound dials, counted as the lines
/// arrive.
///
/// The trojan question cannot be answered from a total. Whether the server caps
/// connections per source, or whether the dials are queueing, is decided by how
/// many were in flight at the moment a timeout fired: a flat number at every
/// failure points at a limit, a number that climbs points at a queue. The core
/// already prints every outbound connection and every dial failure, so the
/// numbers come from the lines the panel shows rather than from a second
/// measurement that could disagree with them.
///
/// What it can and cannot see: a connection the core never mentions a close for
/// stays counted as open, so `open_now` is an upper bound when the log is
/// quiet. `at_last_timeout` and `max_at_timeout` are the numbers that answer
/// the question, and they do not depend on that.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DialStats {
    /// outbound connections the core opened
    pub opened: u64,
    /// dials that ended in `i/o timeout`
    pub timeouts: u64,
    /// connections the core said it closed
    pub closed: u64,
    /// opened minus closed minus timed out, as of the last line read
    pub open_now: u64,
    /// how many were in flight when the last timeout landed
    pub at_last_timeout: u64,
    /// the most that were ever in flight at a timeout
    pub max_at_timeout: u64,
}

impl DialStats {
    /// One core log line. Only the three shapes the core writes are read, so a
    /// change of log format makes the counters stand still instead of lie.
    pub fn feed(&mut self, line: &str) {
        if line.contains("outbound connection to ") || line.contains("outbound packet connection to ") {
            self.opened += 1;
            self.open_now += 1;
        } else if line.contains("i/o timeout") {
            self.timeouts += 1;
            // the snapshot is taken before the failed dial leaves the count:
            // the question is how many were in flight when it landed
            self.at_last_timeout = self.open_now;
            self.max_at_timeout = self.max_at_timeout.max(self.open_now);
            self.open_now = self.open_now.saturating_sub(1);
        } else if line.contains("connection closed") || line.contains("closed:") {
            self.closed += 1;
            self.open_now = self.open_now.saturating_sub(1);
        }
    }
}

/// The counters for this session. `None` until a line has been read.
static DIALS: std::sync::Mutex<Option<DialStats>> = std::sync::Mutex::new(None);

/// One line of the core's output, counted as it arrives.
pub fn feed(line: &str) {
    if let Ok(mut g) = DIALS.lock() {
        g.get_or_insert_with(DialStats::default).feed(line);
    }
}

pub fn stats() -> DialStats {
    DIALS.lock().ok().and_then(|g| g.clone()).unwrap_or_default()
}

/// A new session counts from zero, the same way its log does.
pub fn reset() {
    if let Ok(mut g) = DIALS.lock() {
        *g = Some(DialStats::default());
    }
}
