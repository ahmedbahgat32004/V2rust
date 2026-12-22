//! What this machine learned about a server's certificate, and the words the
//! window uses for it.
//!
//! The report said server 185.65.202.122 has an expired certificate and the app
//! runs insecure. Both facts were true and neither was anywhere he could see: an
//! expired certificate was a line in a log he does not read, and "insecure" was a
//! switch in Settings with no connection to the server it applies to. This module
//! is the vocabulary for saying it on the card, on the row and in the dialog, and
//! it is pure so the words are tested off Windows.
//!
//! The state is only ever set from a line the core or a real handshake produced.
//! Nothing here guesses that a certificate is expired because a server looks
//! unusual.

/// What a certificate check said about one server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CertState {
    /// Nothing has been checked yet: no handshake with verification has run, and
    /// no connection has failed on a certificate.
    #[default]
    Unknown,
    /// A verifying handshake completed: the certificate is accepted for this name.
    Ok,
    /// The certificate's own dates are wrong for this machine's clock.
    Expired,
    /// The certificate is valid, but for a different name than the one dialled.
    WrongName,
    /// No authority this machine trusts signed it.
    Untrusted,
}

impl CertState {
    /// Stored in the state file. Anything unrecognised reads as `Unknown`, so a
    /// hand-edited file cannot make the window claim a check that never ran.
    pub fn to_stored(self) -> &'static str {
        match self {
            CertState::Unknown => "unknown",
            CertState::Ok => "ok",
            CertState::Expired => "expired",
            CertState::WrongName => "wrong-name",
            CertState::Untrusted => "untrusted",
        }
    }

    pub fn from_stored(s: &str) -> CertState {
        match s.trim() {
            "ok" => CertState::Ok,
            "expired" => CertState::Expired,
            "wrong-name" => CertState::WrongName,
            "untrusted" => CertState::Untrusted,
            _ => CertState::Unknown,
        }
    }

    /// The state the core's own x509 line proves, or `None` when the line is not
    /// about a certificate at all.
    ///
    /// The three shapes are the core's: "certificate has expired or is not yet
    /// valid", "certificate is valid for a.example, not b.example", and
    /// "certificate signed by unknown authority".
    pub fn from_core_line(line: &str) -> Option<CertState> {
        let low = line.to_ascii_lowercase();
        if !low.contains("x509") && !low.contains("certificate") {
            return None;
        }
        if low.contains("has expired") || low.contains("not yet valid") {
            return Some(CertState::Expired);
        }
        if low.contains("is valid for") || low.contains("not valid for") {
            return Some(CertState::WrongName);
        }
        if low.contains("unknown authority")
            || low.contains("self-signed")
            || low.contains("unknown issuer")
            || low.contains("verify failed")
            || low.contains("not trusted")
        {
            return Some(CertState::Untrusted);
        }
        None
    }

    /// Whether this is a state he has to be told about: a certificate that is
    /// not accepted is a fact about who answers, not a detail.
    pub fn is_bad(self) -> bool {
        matches!(self, CertState::Expired | CertState::WrongName | CertState::Untrusted)
    }

    /// The badge that sits on the card while such a server is active. Short on
    /// purpose: it has to fit on the card beside the connection state without a
    /// tooltip.
    pub fn badge(self) -> Option<&'static str> {
        match self {
            CertState::Expired => Some("Certificate expired"),
            CertState::WrongName => Some("Certificate: wrong name"),
            CertState::Untrusted => Some("Certificate not trusted"),
            _ => None,
        }
    }

    /// The mark on the server's row, before any connection: one glyph, so a list
    /// of twenty rows stays a list.
    pub fn row_mark(self) -> Option<&'static str> {
        match self {
            CertState::Expired => Some("cert expired"),
            CertState::WrongName => Some("cert name"),
            CertState::Untrusted => Some("cert untrusted"),
            _ => None,
        }
    }
}

/// The sentence the confirmation says when insecure is turned on for a server.
///
/// It names the server and what is given up: with the check off, the app cannot
/// tell who answers. It does not promise that the server is unsafe - it says what
/// is no longer verified, which is the fact.
pub fn confirmation(server: &str, state: CertState) -> String {
    let what = match state {
        CertState::Expired => "its certificate has expired",
        CertState::WrongName => "its certificate is for a different name",
        CertState::Untrusted => "no authority this machine trusts signed its certificate",
        CertState::Ok => "its certificate is accepted",
        CertState::Unknown => "its certificate has not been checked",
    };
    format!(
        "Turn off the certificate check for {server}? {what}. With it off, this app no longer \
         verifies who answers on that address: anything that holds the connection open can read \
         what you send. The setting applies to this server only."
    )
}

/// The line the log gets when he turns the check off for a server.
pub fn turned_off_line(server: &str) -> String {
    format!(
        "warning: the certificate check is off for {server}. This app no longer verifies who \
         answers on that address."
    )
}

/// The line the log gets when a certificate turns out not to be accepted.
pub fn log_line(server: &str, state: CertState) -> String {
    let what = match state {
        CertState::Expired => "the certificate has expired",
        CertState::WrongName => "the certificate is for a different name than the one dialled",
        CertState::Untrusted => "no authority this machine trusts signed the certificate",
        CertState::Ok => "the certificate is accepted",
        CertState::Unknown => "the certificate has not been checked",
    };
    format!("warning: {server}: {what}.")
}

/// The state a connection or a check just learned, waiting to be written against
/// the server it belongs to.
///
/// A shared slot rather than a return value because the two places that learn it
/// are a log reader and a worker thread, and neither one owns the state file.
static LEARNED: std::sync::Mutex<Option<CertState>> = std::sync::Mutex::new(None);

/// Note what a line says, if it says anything about a certificate.
pub fn note_line(line: &str) -> Option<CertState> {
    let state = CertState::from_core_line(line)?;
    note(state);
    Some(state)
}

pub fn note(state: CertState) {
    if let Ok(mut g) = LEARNED.lock() {
        *g = Some(state);
    }
}

/// Take what was learned since the last look. `None` means nothing new.
pub fn take_learned() -> Option<CertState> {
    LEARNED.lock().ok().and_then(|mut g| g.take())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three x509 shapes the core writes, and nothing invented for a line
    /// that is not about a certificate.
    #[test]
    fn the_cores_own_lines_are_read_and_nothing_else_is() {
        assert_eq!(
            CertState::from_core_line(
                "x509: certificate has expired or is not yet valid: current time 2026-12-22T10:00:00Z is after 2026-11-30T00:00:00Z"
            ),
            Some(CertState::Expired)
        );
        assert_eq!(
            CertState::from_core_line("x509: certificate is valid for a.example, not gr6.example"),
            Some(CertState::WrongName)
        );
        assert_eq!(
            CertState::from_core_line("x509: certificate signed by unknown authority"),
            Some(CertState::Untrusted)
        );
        assert_eq!(CertState::from_core_line("connection refused"), None);
        assert_eq!(CertState::from_core_line("i/o timeout"), None);
        // a line that says "certificate" but names no failure is not a state
        assert_eq!(CertState::from_core_line("tls: certificate accepted"), None);
    }

    /// A stored state round-trips, and anything else reads as unknown: a
    /// hand-edited file cannot make the window claim a check that never ran.
    #[test]
    fn a_stored_state_round_trips_and_garbage_is_unknown() {
        for s in [
            CertState::Unknown,
            CertState::Ok,
            CertState::Expired,
            CertState::WrongName,
            CertState::Untrusted,
        ] {
            assert_eq!(CertState::from_stored(s.to_stored()), s);
        }
        assert_eq!(CertState::from_stored("fine"), CertState::Unknown);
        assert_eq!(CertState::from_stored(""), CertState::Unknown);
    }

    /// Only the three bad states are bad, and only they have a badge or a row
    /// mark: an accepted certificate is not a warning, and an unchecked one is
    /// not a claim.
    #[test]
    fn only_a_certificate_that_is_not_accepted_is_marked() {
        for bad in [CertState::Expired, CertState::WrongName, CertState::Untrusted] {
            assert!(bad.is_bad(), "{bad:?}");
            assert!(bad.badge().is_some(), "{bad:?} has a badge for the card");
            assert!(bad.row_mark().is_some(), "{bad:?} has a mark for the row");
            // short enough to sit on the card without a tooltip
            let b = bad.badge().unwrap();
            assert!(b.len() <= 24, "the badge is a badge, not a sentence: {b:?}");
        }
        for fine in [CertState::Ok, CertState::Unknown] {
            assert!(!fine.is_bad(), "{fine:?}");
            assert!(fine.badge().is_none(), "{fine:?} is not a warning");
            assert!(fine.row_mark().is_none());
        }
    }

    /// The confirmation names the server and says what is given up. It does not
    /// say the server is unsafe, because that is not what the app knows.
    #[test]
    fn the_confirmation_names_the_server_and_what_is_given_up() {
        let c = confirmation("Berlin-02", CertState::Expired);
        assert!(c.contains("Berlin-02"), "the server is named: {c}");
        assert!(c.contains("certificate has expired"), "{c}");
        assert!(
            c.contains("no longer verifies who answers"),
            "the sentence says what is given up: {c}"
        );
        assert!(!c.contains("unsafe"), "the app does not claim the server is unsafe: {c}");
        // and the unchecked case says so rather than borrowing the expired one
        assert!(confirmation("x", CertState::Unknown).contains("has not been checked"));
        assert!(log_line("Berlin-02", CertState::Expired).contains("Berlin-02"));
    }
}
