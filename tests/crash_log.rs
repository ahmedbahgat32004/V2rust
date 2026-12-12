//! The crash log has to exist before anything can go wrong, and it has to name
//! the fault. This drives a real panic through the installed hook.
//!
//! The file is written to a folder of this test's own: `V2RAYRUST_DATA_DIR` is
//! checked before `%APPDATA%`, so running the tests on a real machine cannot
//! overwrite the crash log the user is about to send.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[test]
fn a_panic_leaves_a_readable_file_and_ends_the_run() {
    let tmp = std::env::temp_dir().join(format!("v2rayrust-crashlog-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    std::env::set_var("V2RAYRUST_DATA_DIR", &tmp);
    let path = v2rayrust::crash::path();
    assert!(path.starts_with(&tmp), "the test must write inside its own folder: {path:?}");
    let _ = std::fs::remove_file(&path);

    v2rayrust::crash::init();
    assert!(v2rayrust::crash::previous_run_was_clean());

    let logs: v2rayrust::crash::Logs = Arc::new(Mutex::new(VecDeque::new()));
    logs.lock().unwrap().push_back("a line before the fault".to_string());
    v2rayrust::crash::attach_logs(logs);

    let caught = std::panic::catch_unwind(|| panic!("boom for the crash log"));
    assert!(caught.is_err());

    let text = std::fs::read_to_string(&path).expect("the crash log was written");
    assert!(text.contains("==== crash"), "{text}");
    assert!(text.contains("boom for the crash log"), "{text}");
    assert!(text.contains("a line before the fault"), "{text}");
    assert!(text.contains("thread:"), "{text}");
    assert!(!v2rayrust::crash::ended_cleanly(&text));

    // The run has already written how it ended: the crash block. A clean-exit
    // line after it would be a second ending, and a file with two endings says
    // nothing about what happened. So the hook owns the ending, and asking for
    // a clean one afterwards must change nothing.
    assert!(v2rayrust::crash::ended());
    v2rayrust::crash::note_clean_exit();
    let after = std::fs::read_to_string(&path).expect("still there");
    assert_eq!(text, after, "nothing may be appended after the crash block");
    assert!(!after.contains("==== clean exit"), "{after}");

    // And the next start reads it as a run that died, which is the point.
    assert!(!v2rayrust::crash::ended_cleanly(&after));

    let _ = std::fs::remove_dir_all(&tmp);
}
