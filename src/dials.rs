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
    /// dials that opened and were then answered in plain text where a TLS
    /// handshake was expected. The dial succeeded; the server refused to switch
    /// to TLS. Counted apart because "timed out" is not a fact anyone can act
    /// on and "the server answered in plain text" is.
    pub plaintext: u64,
    /// dials this machine's own stack aborted (`WSAECONNABORTED`). A local
    /// abort is not a remote silence: one says something on this machine cut
    /// the connection, the other says the server never answered. Lumping them
    /// into one number hid the only one of the two that is certainly ours.
    pub aborted: u64,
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
        self.opened + self.timeouts + self.refused + self.aborted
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
        if line.contains("first record does not look like a TLS handshake") {
            // the connection opened and the server answered in plain text: not
            // a dial failure, and not counted in `asked_for`, which counts dials
            self.plaintext += 1;
            return;
        }
        // first, because an aborted line carries the dial it aborted and would
        // otherwise be read as one that opened
        if line.contains("aborted by the software in your host machine") {
            self.aborted += 1;
            return;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The three ways a dial ends are counted apart, because they are three
    /// different defects: the server answered, the server never answered, or
    /// this machine cut it.
    #[test]
    fn a_local_abort_is_not_a_timeout_and_not_an_open() {
        let mut d = DialStats::default();
        // the line his 1.216 bundle carries twelve times, verbatim in shape
        d.feed("+0200 2026-12-19 16:45:13 ERROR [502487117 2.61s] connection: open connection to 20.33.3.2:443 using outbound/vless[proxy]: dial tcp 31.76.98.170:10002: connectex: An established connection was aborted by the software in your host machine.");
        assert_eq!(d.aborted, 1, "an abort is its own count");
        assert_eq!(d.timeouts, 0, "an abort is not a timeout");
        assert_eq!(d.opened, 0, "an abort is not an open, though the line says open connection");
        assert_eq!(d.asked_for(), 1, "and it is still a dial that was asked for");

        d.feed("+0200 2026-12-19 16:45:21 ERROR [2905696255 5.0s] connection: open connection to 34.98.110.65:443 using outbound/vless[proxy]: dial tcp 31.76.98.170:10002: i/o timeout");
        d.feed("+0200 2026-12-19 16:45:34 INFO [1513983509 0ms] outbound/vless[proxy]: outbound connection to 162.159.200.1:123");
        assert_eq!((d.aborted, d.timeouts, d.opened), (1, 1, 1));
        assert_eq!(d.asked_for(), 3, "the three parts add up to the dials asked for");

        // a dial that opened and was answered in plain text is neither a timeout
        // nor a dial of its own: it is a fact about a dial that already counted
        d.feed("+0200 2026-12-19 17:02:11 ERROR [1 0ms] connection: open connection to 8.8.8.8:443 using outbound/vless[proxy]: tls: first record does not look like a TLS handshake");
        assert_eq!(d.plaintext, 1, "the plaintext answer is its own count");
        assert_eq!((d.aborted, d.timeouts, d.opened), (1, 1, 1), "and it changes none of the others");
        assert_eq!(d.asked_for(), 3, "it is not a dial of its own");
    }
}
