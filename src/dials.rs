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
    /// The last dial the core logged a reason for, and that reason verbatim.
    ///
    /// The Clash delay endpoint throws the underlying error away and renders a
    /// fixed sentence (`experimental/clashapi/proxies.go:262-265` in v1.14.9),
    /// so a ping can never say why it failed. The core does print the reason
    /// when a connection fails, at ERROR, wrapped with the outbound it used.
    /// This keeps that line's own words instead of counting and dropping them.
    pub last_error: Option<DialError>,
}

/// One failed dial, in the core's own words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DialError {
    /// the outbound tag the core named. `proxy` in this app, because one
    /// outbound carries whichever server is connected; the tag is parsed rather
    /// than assumed so a second outbound would not be misattributed.
    pub tag: String,
    /// everything the core said after the tag. This is the only place the real
    /// reason exists, so it is kept unedited. The log line carries its own
    /// timestamp; the panel shows it there rather than inventing a second clock.
    pub text: String,
}

/// The tag and the reason out of a line the core logged at ERROR for a dial
/// that failed: `connection: open connection to <dst> using outbound/<type>[<tag>]: <why>`.
///
/// `None` for every line that is not that shape, including the INFO line that
/// says a dial opened: an open is not a failure and must not overwrite one.
fn failure(line: &str) -> Option<DialError> {
    if !line.contains("ERROR") || !line.contains("open connection to ") {
        return None;
    }
    let at = line.find("using outbound/")?;
    let rest = &line[at + "using outbound/".len()..];
    let open = rest.find('[')?;
    let close = rest[open..].find(']')? + open;
    let tag = rest[open + 1..close].trim().to_string();
    let text = rest[close + 1..].strip_prefix(": ")?.trim().to_string();
    if tag.is_empty() || text.is_empty() {
        return None;
    }
    Some(DialError { tag, text })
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
        // first, and before every early return below: each of those counts a
        // failure and drops its reason, and the reason is the point
        if let Some(e) = failure(line) {
            self.last_error = Some(e);
        }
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

/// The last failed dial's own reason, if the core has logged one this session.
pub fn last_error() -> Option<DialError> {
    DIALS.lock().ok().and_then(|g| g.as_ref().and_then(|d| d.last_error.clone()))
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

/// What a stability run's core log says about its dials, and why it is not a pass.
///
/// The five-cycle gate used to assert only "no i/o timeout", a sentence that
/// cannot be false when the core never dials: an empty log satisfied it. This is
/// the check that can fail for the reason it names - nothing measured, a refused
/// dial, or a timed-out one - so a green run means dials happened and none of
/// them died on the way out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    /// lines that say a dial was asked for, whatever became of it
    pub attempts: usize,
    /// how those dials ended
    pub stats: DialStats,
}

/// Judge one run's log. `Err` names the reason the run measured nothing or
/// measured a failure, in that order of certainty: a timeout or a refusal is a
/// fact about a dial that happened, and an empty log is the absence of one.
pub fn judge(lines: &[String]) -> Result<Verdict, String> {
    let mut stats = DialStats::default();
    let mut attempts = 0usize;
    for line in lines {
        // counted here rather than in `feed`, because a dial that never got an
        // answer leaves only this line: it is the ask, not the outcome
        if line.contains("open connection to ") {
            attempts += 1;
        }
        stats.feed(line);
    }
    if stats.timeouts > 0 {
        return Err(format!(
            "{} of {} dial(s) ended in i/o timeout: a dial that times out against this machine's \
             own listener is the defect this gate exists for",
            stats.timeouts, attempts
        ));
    }
    if stats.refused > 0 {
        return Err(format!(
            "{} of {} dial(s) were refused: nothing was listening, so this run measured a closed \
             port rather than a tunnel",
            stats.refused, attempts
        ));
    }
    if attempts == 0 {
        return Err(
            "the core logged no dial at all: nothing was measured, and an empty log must not read \
             as a pass"
                .to_string(),
        );
    }
    Ok(Verdict { attempts, stats })
}

#[cfg(test)]
mod judge_tests {
    use super::*;

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// The shape of the defect this replaces: five green cycles over a log with
    /// nothing in it.
    #[test]
    fn an_empty_log_is_not_a_pass() {
        let e = judge(&lines(&[])).unwrap_err();
        assert!(e.contains("no dial"), "{e}");
        let e = judge(&lines(&[
            "+0200 2026-12-19 16:45:13 INFO [1 0ms] inbound/tun[tun-in]: started at tun0",
        ]))
        .unwrap_err();
        assert!(e.contains("no dial"), "{e}");
    }

    #[test]
    fn a_timed_out_dial_fails_the_gate_by_name() {
        let e = judge(&lines(&[
            "+0200 2026-12-19 16:45:21 ERROR [2905696255 5.0s] connection: open connection to 34.98.110.65:443 using outbound/vless[proxy]: dial tcp 31.76.98.170:10002: i/o timeout",
        ]))
        .unwrap_err();
        assert!(e.contains("i/o timeout"), "{e}");
        assert!(e.contains("1 of 1"), "{e}");
    }

    #[test]
    fn a_refused_dial_fails_the_gate_by_name() {
        let e = judge(&lines(&[
            "+0200 2026-12-19 16:45:21 ERROR [1 0ms] connection: open connection to example.com:80 using outbound/vless[proxy]: dial tcp 127.0.0.1:20041: connectex: No connection could be made because the target machine actively refused it.",
        ]))
        .unwrap_err();
        assert!(e.contains("refused"), "{e}");
    }

    #[test]
    fn a_dial_that_opened_passes_and_is_counted() {
        let v = judge(&lines(&[
            "+0200 2026-12-19 16:45:13 INFO [1 0ms] connection: open connection to example.com:80 using outbound/vless[proxy]",
            "+0200 2026-12-19 16:45:13 INFO [1 1ms] outbound/vless[proxy]: outbound connection to example.com:80",
        ]))
        .expect("a dial that opened is a pass");
        assert_eq!(v.attempts, 1);
        assert_eq!(v.stats.opened, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reason the core already prints, kept instead of counted and thrown
    /// away. Before this, a failed dial was one of five numbers and the sentence
    /// that said why was in the panel and nowhere else.
    #[test]
    fn a_failed_dial_keeps_the_cores_own_reason_and_its_tag() {
        let mut d = DialStats::default();
        assert_eq!(d.last_error, None, "nothing read yet is not an error");

        // an INFO line that says a dial opened must not overwrite a reason
        d.feed("+0200 2026-12-19 16:45:34 INFO [1513983509 0ms] outbound/vless[proxy]: outbound connection to 162.159.200.1:123");
        assert_eq!(d.last_error, None, "an open is not a failure");

        d.feed("+0200 2026-12-19 16:45:21 ERROR [2905696255 5.0s] connection: open connection to 34.98.110.65:443 using outbound/vless[proxy]: dial tcp 31.76.98.170:10002: i/o timeout");
        let e = d.last_error.clone().expect("the reason is kept");
        assert_eq!(e.tag, "proxy", "the tag the core named");
        assert!(e.text.contains("i/o timeout"), "{}", e.text);
        assert_eq!(d.timeouts, 1, "and it is still counted");

        // a certificate failure is the case this exists for: the Clash API
        // says only "the request through this server failed"
        d.feed("+0200 2026-12-19 16:46:02 ERROR [1 0ms] connection: open connection to my.server:443 using outbound/vless[proxy]: tls: failed to verify certificate: x509: certificate is valid for www.microsoft.com, not my.server");
        let e = d.last_error.expect("the newer reason wins");
        assert!(e.text.contains("certificate is valid for"), "{}", e.text);

        // and a line that is not that shape never becomes an error
        let mut d = DialStats::default();
        d.feed("+0200 2026-12-19 16:45:13 INFO [1 0ms] inbound/tun[tun-in]: started at tun0");
        d.feed("FATAL[0000] create service: the core could not start");
        assert_eq!(d.last_error, None, "a line with no outbound tag is not a dial failure");
    }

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
