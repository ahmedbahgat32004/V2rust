//! The quit path, guarded where it can be guarded from here.
//!
//! The code these checks protect only runs on Windows with a window open, so a
//! behavioural test cannot reach it from CI's Linux job. What can be checked is
//! the order the quit does its work in, and that is exactly what went wrong: a
//! bring-up left running past the quit arms the kill switch and spawns the core
//! after the window has released the network, and the core it leaves behind
//! holds the fixed ports. A text guard fails loudly the day someone reorders it.

use std::fs;
use std::path::Path;

fn src(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The body of one method, from its signature to the next method at the same
/// indentation, so a check cannot accidentally read a neighbouring function.
fn method<'a>(file: &'a str, name: &str) -> &'a str {
    let at = file
        .find(name)
        .unwrap_or_else(|| panic!("{name} is gone from the source"));
    let rest = &file[at..];
    let end = rest.find("\n    pub(crate) fn ").unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn hard_quit_stops_the_bring_up_before_it_tears_anything_down() {
    let s = src("src/session.rs");
    let quit = method(&s, "pub(crate) fn hard_quit");
    let cancel = quit.find("bringup_cancel").expect(
        "hard_quit no longer sets bringup_cancel: a quit during a connect leaves the worker \
         running, and it arms the kill switch and spawns a core after the network is released",
    );
    let drain = quit
        .find("rx_bringup.take()")
        .expect("hard_quit no longer drains the bring-up: the worker's answer is dropped");
    let kill = quit
        .find("c.kill()")
        .expect("hard_quit no longer kills the core it holds");
    assert!(
        cancel < drain,
        "hard_quit drains the bring-up before it sets the flag: the worker cannot see the stop"
    );
    assert!(
        drain < kill,
        "hard_quit kills its own child before it drains the worker: a child the worker started \
         in the meantime is not the one being killed"
    );
}

#[test]
fn the_core_is_put_in_a_job_that_dies_with_this_process() {
    let s = src("src/core_proc.rs");
    assert!(
        s.contains("JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE"),
        "the job object no longer kills its members on close: a crash or a kill from Task \
         Manager would leave a core holding the ports again"
    );
    let start = method(&s, "pub fn start(core: &Path");
    let adopt = start
        .find("job::adopt(&child)")
        .expect("start() no longer puts the core in the job object");
    let pump = start
        .find("pump(out")
        .expect("start() no longer reads the core's output");
    assert!(
        adopt < pump,
        "the core is adopted after its output is read, so a failed adopt cannot be reported \
         before the log is already being pumped"
    );
}
