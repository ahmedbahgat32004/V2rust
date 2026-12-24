//! The relaunch, which used to be able to leave him with no window at all.
//!
//! Pressing "Run as administrator" starts an elevated copy and closes this one.
//! The elevated copy found the port still held by the copy that was closing,
//! slept 250 ms and left - so the button could take the window away and give
//! nothing back.
//!
//! The state machine that fixes it is tested where it lives, in
//! `instance::tests` (a free port, a live instance, and an instance that is
//! leaving). What is checked here is the wiring between the three files, because
//! each half on its own is a green test with a broken app: the button that
//! starts the copy has to say it is a relaunch, the copy has to read that, and
//! the window may only close once the new copy has actually been started.

use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(rel: &str) -> String {
    let p = root().join(rel);
    std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        .replace("\r\n", "\n")
}

/// The flag exists, it is a flag, and the elevated copy is started with it as
/// its argument rather than with nothing.
#[test]
fn the_copy_that_is_started_is_told_it_is_a_relaunch() {
    // read from the source rather than linked: `admin` is a Windows-only module,
    // so on this platform there is nothing to link against
    let admin = read("src/admin.rs");
    let line = admin
        .lines()
        .find(|l| l.contains("pub const RELAUNCH_FLAG"))
        .expect("the relaunch flag is gone");
    let flag = line
        .split('"')
        .nth(1)
        .expect("the relaunch flag has no value");
    assert!(flag.starts_with("--"), "the relaunch flag is not a flag: {flag:?}");
    assert!(flag.len() > 3, "the relaunch flag carries no word: {flag:?}");
    assert!(
        admin.contains("let params = wide(RELAUNCH_FLAG);"),
        "the elevated copy is started without the flag"
    );
    assert!(
        admin.contains("params.as_ptr()"),
        "the flag is built and never handed to ShellExecuteW"
    );
}

/// The copy reads the flag, and only that path waits. A second launch by hand
/// must not sit for twenty seconds waiting for a port that is not going to move.
#[test]
fn only_a_relaunch_waits_for_the_port() {
    let main = read("src/main.rs");
    assert!(
        main.contains("v2rayrust::admin::RELAUNCH_FLAG"),
        "main does not read the relaunch flag"
    );
    let start = main
        .find("let relaunched =")
        .expect("the relaunch flag is not read at the launch");
    let claim = main[start..]
        .find("let listener = match claim")
        .expect("the claim does not follow the flag it was told about");
    let between = &main[start..start + claim];
    assert!(
        between.contains("claim_patiently") && between.contains("RELAUNCH_WAIT"),
        "the relaunch path does not use the patient claim: {between}"
    );
    assert!(
        between.contains("instance::claim(instance::PORT"),
        "the ordinary launch lost its single attempt"
    );
}

/// The window closes only after the new copy has been started: a failed
/// elevation leaves the old window where it is, with the reason on screen.
#[test]
fn the_window_closes_only_after_the_new_copy_started() {
    let ui = read("src/ui/mod.rs");
    let start = ui
        .find("admin::relaunch_as_admin()")
        .expect("the administrator button no longer relaunches");
    let body = &ui[start..start + 400.min(ui.len() - start)];
    let ok = body.find("Ok(())").expect("the button ignores a successful relaunch");
    let close = body
        .find("ViewportCommand::Close")
        .expect("the old window never closes, so an elevated copy would sit beside it");
    assert!(
        ok < close,
        "the window closes without waiting to hear that the new copy started"
    );
    assert!(
        body.contains("Err(e)"),
        "a refused elevation has nowhere to put its reason"
    );
}
