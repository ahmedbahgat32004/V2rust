//! mux that cannot connect, dropped for the session instead of taking the app down with it.
//!
//! With mux on, every flow rides one connection. That is the point of it, and it
//! is also the failure mode: his trojan server answers a fraction of its
//! ClientHellos in plain text, so without mux a bad connection costs one flow,
//! and with mux it costs everything - 4 dials asked, 0 opened, no internet, and
//! nothing in the window to say why.
//!
//! So: if the first connection with mux on cannot be established, drop mux for
//! that session, reconnect once, and say so. Once, at establishment, never
//! mid-session: a tunnel that silently re-establishes itself without mux while
//! someone is using it would leave them not knowing which state they are in.

/// The sentence the window keeps after the fallback, so the state is readable
/// later and not only at the moment it changed.
pub const SENTENCE: &str =
    "mux did not connect on this server, so it is off for this session. Reconnect to try it again.";

/// Whether this is the moment to drop mux.
///
/// Four conditions, all of them needed: mux was on, it has not already fallen
/// back, the tunnel did not prove itself (the DNS probe through it failed), and
/// the core opened no connection at all while timing out on some - which is what
/// a mux session that never came up looks like, as opposed to a tunnel that is
/// up and merely slow.
pub fn should_fall_back(
    mux_on: bool,
    already_fell_back: bool,
    probe_ok: bool,
    opened: u64,
    timeouts: u64,
) -> bool {
    mux_on && !already_fell_back && !probe_ok && opened == 0 && timeouts > 0
}

/// The file a fallback writes itself into, so the question "how often does mux
/// fail on his server" is answered by three sessions rather than by three manual
/// runs he has to remember to do.
pub fn session_file(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join("mux-fallback.txt")
}

/// One line, in the shape the document asks for: the server, when, and the three
/// numbers at that moment. The numbers are the ones the decision was made on, so
/// a reader can check the decision rather than trust the sentence.
pub fn record_line(server: &str, at: &str, opened: u64, asked: u64, timeouts: u64) -> String {
    format!("{at}  server={server}  opened={opened}  asked={asked}  timeouts={timeouts}")
}

/// Append one line. Failure is not an error worth surfacing: a diagnostics file
/// that cannot be written must never be a reason a connection does not come up.
pub fn record(path: &std::path::Path, line: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(f, "{line}")
}

/// What the diagnostics bundle shows: the file as it is, capped so a session
/// that fell back a hundred times cannot bury the rest of the report.
pub fn read_log(path: &std::path::Path, keep: usize) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return String::new();
    }
    let tail = if lines.len() > keep { &lines[lines.len() - keep..] } else { &lines[..] };
    format!("{} line(s), newest {}:\n{}\n", lines.len(), tail.len(), tail.join("\n"))
}

/// The one line the diagnostics carry, whether it fired or not.
static NOTE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn note(line: &str) {
    if let Ok(mut g) = NOTE.lock() {
        *g = Some(line.to_string());
    }
}

pub fn line() -> Option<String> {
    NOTE.lock().ok().and_then(|g| g.clone())
}

pub fn reset() {
    if let Ok(mut g) = NOTE.lock() {
        *g = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The case that cost him his internet: mux on, nothing opened, timeouts,
    /// and the tunnel never answered.
    #[test]
    fn mux_that_never_came_up_falls_back_once() {
        assert!(should_fall_back(true, false, false, 0, 4));
        // and not a second time in the same session
        assert!(!should_fall_back(true, true, false, 0, 4));
    }

    /// The three cases it must not touch: mux off, a tunnel that works, and a
    /// tunnel that opened connections and is merely slow.
    #[test]
    fn a_working_tunnel_and_a_slow_one_keep_their_mux() {
        assert!(!should_fall_back(false, false, false, 0, 4), "mux was not on");
        assert!(!should_fall_back(true, false, true, 0, 0), "the tunnel answered");
        assert!(!should_fall_back(true, false, false, 12, 3), "flows opened: slow, not absent");
        assert!(!should_fall_back(true, false, false, 0, 0), "nothing failed either");
    }

    #[test]
    fn the_note_is_one_line_and_resets() {
        reset();
        assert!(line().is_none());
        note("mux off for this session after 4 dials opened nothing");
        assert!(line().unwrap().contains("4 dials"));
        reset();
        assert!(line().is_none());
    }

    /// The line the session file carries, and the file itself: appended, never
    /// rewritten, and read back newest-last.
    #[test]
    fn a_fallback_writes_one_line_and_the_file_keeps_every_session() {
        let dir = std::env::temp_dir().join(format!("v2r-muxfb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = super::session_file(&dir);
        assert_eq!(super::read_log(&path, 40), "", "no file yet, nothing to show");
        let one = super::record_line("Berlin-02", "22 Dec 20:10", 0, 4, 4);
        assert!(one.contains("server=Berlin-02"), "{one}");
        assert!(one.contains("opened=0") && one.contains("asked=4") && one.contains("timeouts=4"), "{one}");
        super::record(&path, &one).expect("the file is writable");
        super::record(&path, &super::record_line("Oslo", "22 Dec 21:00", 0, 2, 2))
            .expect("the second line appends");
        let shown = super::read_log(&path, 40);
        assert!(shown.contains("Berlin-02"), "the first session is still there: {shown}");
        assert!(shown.contains("Oslo"), "{shown}");
        assert!(shown.starts_with("2 line(s)"), "{shown}");
        // the cap keeps the newest and says how many there were
        let capped = super::read_log(&path, 1);
        assert!(capped.starts_with("2 line(s)"), "{capped}");
        assert!(capped.contains("Oslo") && !capped.contains("Berlin-02"), "{capped}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
