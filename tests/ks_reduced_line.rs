//! A switch armed at reduced coverage has to say so in the window, not in the log.
//!
//! When the server's address could not be resolved before connecting, the packet
//! layer cannot be armed - nothing there knows the process, so its block would
//! take the core's own dial with it - and the session is covered by the
//! authorisation layer alone. The owner chose fail-closed, so that is a smaller
//! promise than the page makes, and a line he can only find by opening the log is
//! not a line at all.
//!
//! This guard is the door on it: the state has to be set from the plan the arm
//! actually used, it has to be cleared on every way the switch can end, and the
//! page has to draw the line while it is set.

use std::fs;
use std::path::Path;

fn source(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn the_reduced_state_comes_from_the_plan_the_arm_used() {
    let s = source("src/session.rs");
    let sets = s.matches("self.ks_reduced = v2rayrust::killswitch::last_was_one_layer();").count();
    assert!(
        sets >= 2,
        "only {sets} arm site(s) record the reduced state: both the connect path and the \
         settings toggle arm the switch, and both can arm at one layer"
    );
    // and it must not be guessed at the call site from the address string
    assert!(
        !s.contains("ks_reduced = !v2rayrust::killswitch::packet_layer_covers"),
        "the reduced state is being re-derived in the window instead of taken from the arm"
    );
}

#[test]
fn every_way_the_switch_ends_clears_the_reduced_state() {
    let s = source("src/session.rs");
    let disarm = s
        .find("pub(crate) fn disarm_kill_switch")
        .expect("disarm_kill_switch is gone from the source");
    let body = &s[disarm..];
    let end = body.find("\n    pub(crate) fn ").unwrap_or(body.len());
    assert!(
        body[..end].contains("self.ks_reduced = false;"),
        "disarming leaves the reduced state set, so the window would keep saying the switch \
         covers new connections only after it is off"
    );
    let refusals = s.matches("self.ks_reduced = false;").count();
    assert!(
        refusals >= 3,
        "only {refusals} place(s) clear the reduced state: a refused arm and a disarm both \
         have to, on both arm sites"
    );
}

#[test]
fn the_page_draws_the_line_while_the_state_is_set() {
    let s = source("src/ui/settings.rs");
    // The chip's decision moved into ksstate so it could be tested on its own; what
    // this guards is unchanged - an arm at one layer still reads differently from a
    // full one, and the reduced state is what decides it.
    assert!(
        s.contains("v2rayrust::ksstate::chip("),
        "the switch's own state chip no longer asks the one decision function"
    );
    assert!(
        s.contains("Chip::NewOnly"),
        "the switch's own state chip no longer distinguishes an arm at one layer"
    );
    assert!(
        s.contains("self.ks_reduced,"),
        "the chip is no longer decided from the reduced state"
    );
    let at = s
        .find("if self.st.kill_switch && self.ks_reduced {")
        .expect("the one line is not drawn from the reduced state");
    let rest = &s[at..];
    assert!(
        rest[..400.min(rest.len())].contains("new connections only"),
        "the line under the switch does not say what is missing"
    );
}

#[test]
fn both_strings_are_translated() {
    let s = source("src/lang.rs");
    for text in [
        "armed · new connections only",
        "The switch is covering new connections only: the server's address could not be resolved before connecting, so a connection that was already open is not held back.",
    ] {
        assert!(
            s.contains(text),
            "the translation table has no entry for {text:?}, so the page would show English in \
             an Arabic window"
        );
    }
}
