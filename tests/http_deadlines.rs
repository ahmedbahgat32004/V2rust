//! No request this app makes may outlive a deadline.
//!
//! Every fetch goes through `src/net.rs` on WinHTTP. The session it opens never
//! set a timeout, so a request inherited WinHTTP's own defaults, and the default
//! for name resolution is no deadline at all. On a tunnel that carries nothing
//! that is a thread held for as long as the resolver feels like it, which is
//! what the address reading does while the window says "checking…".
//!
//! This guard is the door: the call has to be there, with a deadline on every
//! one of the four, and it has to be made on the session before anything is sent.

use std::fs;
use std::path::Path;

fn net() -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/net.rs");
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn every_session_gets_four_deadlines_before_it_is_used() {
    let s = net();
    let at = s
        .find("WinHttpSetTimeouts(")
        .expect("the session sets no timeouts: a fetch can outlive any deadline");
    let open = s.find("WinHttpOpen(").expect("WinHttpOpen is gone");
    assert!(
        at > open,
        "the timeouts are set before the session exists, so they do nothing"
    );
    // and before the first request on that session
    let first_request = s.find("WinHttpOpenRequest(").unwrap_or(usize::MAX);
    assert!(
        at < first_request,
        "the timeouts are set after the first request is opened, so that request has none"
    );
    for name in [
        "TIMEOUT_RESOLVE_MS",
        "TIMEOUT_CONNECT_MS",
        "TIMEOUT_SEND_MS",
        "TIMEOUT_RECEIVE_MS",
    ] {
        assert!(s.contains(name), "{name} is not defined or not used");
    }
}

#[test]
fn the_deadlines_are_finite_and_not_absurd() {
    let s = net();
    for (name, max) in [
        ("TIMEOUT_RESOLVE_MS", 15_000),
        ("TIMEOUT_CONNECT_MS", 30_000),
        ("TIMEOUT_SEND_MS", 30_000),
        ("TIMEOUT_RECEIVE_MS", 60_000),
    ] {
        let at = s
            .find(&format!("pub const {name}: i32 = "))
            .unwrap_or_else(|| panic!("{name} is gone"));
        let rest = &s[at..];
        let digits: String = rest
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit() || *c == '_')
            .filter(|c| *c != '_')
            .collect();
        let value: i32 = digits.parse().unwrap_or_else(|_| panic!("{name} has no number"));
        assert!(
            value > 0 && value <= max,
            "{name} is {value} ms: a request has to fail inside {max} ms, not wait"
        );
    }
}
