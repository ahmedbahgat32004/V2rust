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

/// The switch holds one engine for the life of the process.
///
/// 1.234 opened a second session for the new plan and closed the old one, and a
/// dynamic session's close deletes what it added - sublayer and filters together.
/// The new plan's filters died with the old session, the count and the plan
/// stayed, and the row read armed over a firewall with nothing in it. The shape
/// that cannot do that is one engine: a re-arm adds to it, and nothing is closed
/// while it holds filters.
#[test]
fn the_switch_opens_one_engine_and_never_closes_it_to_re_arm() {
    let s = source("src/killswitch.rs");
    let at = s
        .find("    pub fn arm(p: &Plan) -> Result<usize, String> {")
        .expect("arm is gone from the source");
    let rest = &s[at..];
    let body = &rest[..rest.find("\n    /// The dynamic session and the sublayer").expect("arm has no end")];
    let held = body
        .find("Some(s) => {")
        .expect("the re-arm branch is gone");
    let fresh = body.find("None => {").expect("the first-arm branch is gone");
    assert!(held < fresh);
    let rearm = &body[held..fresh];
    assert!(
        !rearm.contains("open_engine("),
        "the re-arm opens a second firewall session again: a second session cannot own a sublayer \
         that already exists, and closing the first one then takes the new filters with it"
    );
    assert!(
        !rearm.contains("FwpmEngineClose0"),
        "the re-arm closes the engine it is adding to"
    );
    assert!(
        rearm.contains("swap_plan("),
        "the re-arm does not go through the one-engine swap"
    );
    // and the swap reads the new ids back before the old ones go
    let sw = s.find("pub fn swap_plan<S, I>(").expect("swap_plan is gone");
    let swrest = &s[sw..];
    let swbody = &swrest[..swrest.find("pub fn add_all<T>(").expect("swap_plan has no end")];
    let present = swbody.find("present(&held.fw, &new)").expect("the read-back is gone");
    let remove_old = swbody
        .find("remove(&held.fw, &held.ids);")
        .expect("the removal of the old plan is gone");
    assert!(
        present < remove_old,
        "the old plan is removed before the new ids are read back: a swap the firewall did not \
         keep would leave nothing in force"
    );
}
