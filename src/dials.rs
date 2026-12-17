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
    /// dials the core asked for, whether or not they reached the server. Not
    /// counted on its own: it is the opened ones plus the two ways they end
    /// badly, so the three numbers always add up.
    pub attempted: u64,
    /// dials that got as far as opening a connection to the destination
    pub opened: u64,
    /// dials that ended in `i/o timeout`
    pub timeouts: u64,
    /// dials the other end refused outright
    pub refused: u64,
    /// outbound opens since the previous timeout, and the most that ever were.
    /// A rate, not a count in flight: the core does not log a close at this
    /// level, so anything called "in flight" would be a guess wearing a label.
    pub opens_since_timeout: u64,
    pub max_opens_since_timeout: u64,
}

impl DialStats {
    /// Every dial the core started: the ones that opened, plus the ones that
    /// timed out or were refused. Derived, so it cannot drift from the parts.
    pub fn asked_for(&self) -> u64 {
        self.opened + self.timeouts + self.refused
    }

    /// One core log line. The shapes are the ones his own sessions carry:
    ///
    /// - `connection: open connection to <dst> using outbound/...[proxy]` is a
    ///   dial being asked for, and it is where a failed dial says so;
    /// - `outbound/...[proxy]: outbound connection to <dst>` is a dial that got
    ///   as far as opening;
    /// - `i/o timeout` and `actively refused` are the two ways one ends badly.
    ///
    /// Nothing here counts a close, because the core does not print one at this
    /// log level: a counter called `open now` read 115 on a session with one
    /// timeout, which is the number that made this rewrite necessary.
    pub fn feed(&mut self, line: &str) {
        if line.contains("i/o timeout") {
            self.timeouts += 1;
            self.max_opens_since_timeout = self.max_opens_since_timeout.max(self.opens_since_timeout);
            self.opens_since_timeout = 0;
            return;
        }
        if line.contains("actively refused") {
            self.refused += 1;
            return;
        }
        if line.contains("outbound connection to ") || line.contains("outbound packet connection to ") {
            self.opened += 1;
            self.opens_since_timeout += 1;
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
