//! The vendored eframe is our copy of someone else's crate, so nothing in the build
//! notices if an upgrade quietly drops the fix and the tray goes back to a spinning
//! loop. These checks are cheap and they name exactly what has to survive.

use std::fs;
use std::path::Path;

fn vendored(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/eframe").join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn the_loop_waits_when_nothing_is_scheduled_and_the_window_is_hidden() {
    let run = vendored("src/native/run.rs");
    assert!(
        run.contains("} else if dispatched && dispatched_all_hidden {"),
        "the hidden-only wait branch is gone from vendor/eframe/src/native/run.rs"
    );
    assert!(
        run.contains("event_loop.set_control_flow(ControlFlow::Wait);"),
        "the branch no longer sets ControlFlow::Wait"
    );
}

#[test]
fn the_wait_branch_is_guarded_on_a_window_that_is_not_visible() {
    let run = vendored("src/native/run.rs");
    assert!(
        run.contains("window.is_visible().unwrap_or(true)"),
        "the visibility guard is gone: the branch would now run for a shown window too"
    );
    // A minimized window is still WS_VISIBLE, so the guard has to ask the second
    // question too. Without this clause the minimize case silently goes back to
    // polling on the next eframe bump, which is the bug this release fixes.
    assert!(
        run.contains("!window.is_minimized().unwrap_or(false)"),
        "the minimize clause is gone from the hidden-window guard: a minimized window would spin the loop again"
    );
    // the dispatch that sets Poll is upstream's and must stay, the patch only adds
    assert!(
        run.contains("event_loop.set_control_flow(ControlFlow::Poll);"),
        "the dispatch that sets ControlFlow::Poll was removed; the patch is meant to add a branch, not replace one"
    );
}

#[test]
fn the_vendored_crate_is_the_pinned_version_and_cargo_points_at_it() {
    let manifest = vendored("Cargo.toml");
    assert!(
        manifest.contains("version = \"0.29.1\""),
        "the vendored eframe is no longer 0.29.1, so the patch has to be re-applied and re-read"
    );
    let ours = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
        .expect("Cargo.toml");
    assert!(
        ours.contains("eframe = { path = \"vendor/eframe\" }"),
        "Cargo.toml no longer points eframe at the vendored copy, so the fix is not in the build"
    );
}

#[test]
fn the_patch_file_still_describes_the_tree() {
    let patch = vendored("v2rayrust.patch");
    assert!(patch.contains("--- upstream/src/native/run.rs"));
    assert!(patch.contains("+++ vendor/eframe/src/native/run.rs"));
    assert!(patch.contains("--- upstream/src/epi.rs"));
    let run = vendored("src/native/run.rs");
    let epi = vendored("src/epi.rs");
    for line in patch.lines() {
        let Some(added) = line.strip_prefix('+') else { continue };
        if added.starts_with("++") || added.trim().is_empty() {
            continue;
        }
        assert!(
            run.contains(added) || epi.contains(added),
            "v2rayrust.patch adds a line the vendored tree does not have: {added:?}"
        );
    }
}
