//! The wiring behind item 4: a machine that slept, or a network that moved.
//!
//! The state machine is tested where it lives, in `resume::tests`. What is
//! checked here is that the app actually asks it, and that the answer is a check
//! rather than a verdict: nothing in the app's own state changes when the machine
//! sleeps or the network moves, so a watcher nobody calls is a green disc over a
//! dead tunnel.

use std::path::PathBuf;

fn read(rel: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        .replace("\r\n", "\n")
}

#[test]
fn the_frame_asks_whether_the_machine_moved() {
    let session = read("src/session.rs");
    let tick = session
        .find("pub(crate) fn tick(&mut self)")
        .expect("the frame's tick is gone");
    let body = &session[tick..tick + 2_500.min(session.len() - tick)];
    assert!(
        body.contains("self.resume.tick("),
        "the frame never asks the watcher, so a sleep or a network change is invisible"
    );
    assert!(
        body.contains("net_fingerprint"),
        "the watcher is asked without a fingerprint of the network"
    );
    assert!(
        body.contains("start_handshake_probe"),
        "a change is noticed and nothing is checked"
    );
    assert!(
        body.contains("ip_due = Some("),
        "a change does not make the public-address read due, so 'traffic goes through' is never re-proved"
    );
    assert!(
        body.contains("Phase::Connected"),
        "a change is answered with a check even when no tunnel is up"
    );
}

/// Both observations are on the struct that outlives a frame: a watcher made per
/// frame would compare the network with itself and never see a change.
#[test]
fn the_watcher_outlives_the_frame() {
    let main = read("src/main.rs");
    assert!(
        main.contains("resume: v2rayrust::resume::Watch,"),
        "the watcher is not part of the app's state"
    );
    let session = read("src/session.rs");
    assert!(
        session.contains("resume: v2rayrust::resume::Watch::new()"),
        "the watcher is never built"
    );
}
