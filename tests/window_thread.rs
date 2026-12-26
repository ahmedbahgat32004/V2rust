//! Nothing in the frame that reads a worker's answer may wait on a process.
//!
//! The threading work of 1.159, 1.161 and 1.163 moved the bring-up, the stop and
//! the failure teardowns off the window thread. The one thing that can undo it is
//! a later edit that puts a `kill`/`wait` or a whole `release_network` back into
//! `apply_brought`, which runs inside the frame. This guard is the door.

use std::fs;
use std::path::Path;

fn session() -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/session.rs");
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn method<'a>(file: &'a str, name: &str) -> &'a str {
    let at = file
        .find(name)
        .unwrap_or_else(|| panic!("{name} is gone from the source"));
    let rest = &file[at..];
    let end = rest.find("\n    pub(crate) fn ").unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn the_frame_that_reads_a_worker_does_not_wait_on_a_process() {
    let s = session();
    let body = method(&s, "pub(crate) fn apply_brought");
    for forbidden in [".kill()", ".wait()", "release_network("] {
        assert!(
            !body.contains(forbidden),
            "apply_brought contains {forbidden:?}: that runs inside the frame, and it is the \
             freeze this release exists to remove"
        );
    }
    // the parts that do the work are the workers, and they must be what it calls
    assert!(
        body.contains("stop_async_with("),
        "apply_brought no longer hands the cancelled attempt to a worker"
    );
    assert!(
        body.contains("fail_core(") || body.contains("release_async("),
        "apply_brought no longer hands a failed attempt to a worker"
    );
}

#[test]
fn a_failure_releases_on_a_worker_and_the_window_only_says_so() {
    let s = session();
    for name in ["pub(crate) fn fail_core", "pub(crate) fn fail_connect"] {
        let body = method(&s, name);
        assert!(
            body.contains("release_async("),
            "{name} does not release on a worker: it blocks the frame again"
        );
        assert!(
            !body.contains("release_network("),
            "{name} calls release_network directly, which runs the whole teardown in the frame"
        );
    }
}

#[test]
fn a_network_move_does_not_arm_on_the_frame_thread() {
    let s = session();
    assert!(
        !s.contains("self.rearm_kill_switch("),
        "the network move arms the switch on the frame thread again: opening the session and \
         adding every filter takes about a second there, and that is the 1.234 freeze"
    );
    let start = method(&s, "pub(crate) fn start_rearm");
    assert!(
        start.contains("std::thread::spawn("),
        "start_rearm does not hand the rebuild to a worker"
    );
    let apply = method(&s, "pub(crate) fn apply_rearm");
    assert!(
        !apply.contains("arm_kill_switch_for("),
        "apply_rearm arms inside the frame: it must only apply an answer a worker sent"
    );
    let tick = method(&s, "pub(crate) fn tick_rearm");
    assert!(
        tick.contains("try_recv()"),
        "tick_rearm does not read the worker without waiting"
    );
}

#[test]
fn the_frame_asking_whether_the_switch_is_armed_takes_no_lock() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/killswitch.rs");
    let k = fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let at = k
        .find("    pub fn is_armed() -> bool {")
        .expect("is_armed is gone from the source");
    let rest = &k[at..];
    let body = &rest[..rest.find("\n    }").expect("unterminated is_armed")];
    assert!(
        !body.contains("STATE.lock()"),
        "is_armed takes the lock arm() holds for its whole duration: a frame that asks during an \
         arm then waits for it, which is the freeze 1.235 removes"
    );
    assert!(
        body.contains("ARMED.armed()"),
        "is_armed no longer reads the flag the arming thread writes"
    );
}

#[test]
fn turning_the_switch_on_while_connected_does_not_arm_on_the_frame_thread() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/settings.rs");
    let st = fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    assert!(
        !st.contains("self.arm_kill_switch("),
        "the Kill switch toggle arms inline again: that is the whole WFP arm - engine, every \
         filter - inside the frame that drew the click, the same second 1.235 moved off the frame"
    );
    assert!(
        st.contains("start_rearm("),
        "the toggle no longer hands its arm to a worker"
    );
    // and the row may not read on before the filters are in
    assert!(
        st.contains("v2rayrust::flow::ks_shown("),
        "the toggle row draws the setting itself, so it says on while its arm is still on a worker"
    );
    // the click's decision is the tested function, not an inline if
    assert!(
        st.contains("v2rayrust::flow::on_kill_switch_toggle("),
        "the toggle decides inline what a click means; the rule lives in flow"
    );
}

#[test]
fn a_frame_that_says_it_was_slow_names_the_operation_that_held_it() {
    // The line exists in the bundle; what makes it useful is that the operations
    // that can hold a frame name themselves as they happen. The two that froze
    // the window in 1.234 and 1.235 are the network move and this toggle.
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/settings.rs");
    let st = fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    assert!(
        st.contains("gaps::note(\"kill switch turned on\")"),
        "the toggle does not name itself, so a slow frame during it would name the wrong action"
    );
    let s = session();
    assert!(
        s.contains("gaps::note(\"network changed\")"),
        "a network move does not name itself for the slow-frame line"
    );
    let g = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/gaps.rs"))
        .expect("gaps.rs is gone");
    assert!(
        g.contains("SLOW_BODY_MS: f64 = 100.0"),
        "the slow-frame threshold moved; the note to the user says about 100 ms"
    );
}
