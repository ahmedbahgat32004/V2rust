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

    /// The sentence is drawn in the window, so it has to be translatable: the
    /// gate cannot see this module, and a notice nobody translated would be the
    /// same defect as the card's English sentences in an Arabic window.
    #[test]
    fn the_sentence_the_window_keeps_is_in_the_table() {
        assert!(
            crate::lang::table_has(super::SENTENCE),
            "the mux notice has no table entry"
        );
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
}
