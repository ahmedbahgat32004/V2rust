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
