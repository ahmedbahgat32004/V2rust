//! The sentences a failed connection puts on screen, in his language.
//!
//! They lived inline in `session.rs`, in `format!` calls, which is the bin
//! target - and the gate that checks every sentence has Arabic only reads the
//! library. So the banner he saw was "Proxy mode did not come up within 30
//! seconds" inside an Arabic window, and nothing could have caught it. The
//! sentences live here now, where a test can ask for them in both languages,
//! and `session.rs` only calls them.

use crate::lang;

/// The core would not start: the reason the core itself printed.
pub fn core_could_not_start(why: &str) -> String {
    lang::trf("the core could not start: {}", &[&why])
}

/// The attempt ran out of its thirty seconds. `mode` is the window's word for
/// the mode, which stays Latin: it is what the rest of the window calls it.
pub fn did_not_come_up(mode: &str) -> String {
    lang::trf("{} mode did not come up within 30 seconds", &[&mode])
}

/// The core was there and then was not, with nothing asked of it.
pub fn core_stopped_unexpectedly() -> String {
    lang::tr("the core stopped unexpectedly").to_string()
}

/// The same, with the facts the app already holds when it happens.
///
/// "The core stopped unexpectedly" is true and leaves him with nothing to send
/// anyone. The exit code, the last line the core wrote, and (on Windows) the
/// module the fault was attributed to are all in hand at that moment, and each
/// one narrows the cause on its own: `-1073741819` is an access violation, a
/// module name says whether it is our tunnel adapter or the core, and the last
/// line is the core's own account. Each shape is its own sentence so a missing
/// fact is never a hole in the text.
pub fn core_stopped(code: Option<i32>, last: Option<&str>, fault: Option<(&str, &str)>) -> String {
    // A negative code is a Windows exception, and Windows itself prints it in
    // hex: -1073741819 is 0xC0000005, the number the Application log's own
    // "Exception code" line carries. Written in hex the two halves of the report
    // agree, and the minus sign - which the Arabic shaping moves to the far end
    // of the number - never reaches the sentence.
    fn code_text(code: i32) -> String {
        if code < 0 {
            format!("0x{:08X}", code as u32)
        } else {
            code.to_string()
        }
    }
    match (code, last, fault) {
        (Some(code), _, Some((module, exc))) => lang::trf(
            "the core stopped unexpectedly (exit code {}). Windows names the faulting module: {} ({}).",
            &[&code_text(code), &module, &exc],
        ),
        (Some(code), Some(last), None) => lang::trf(
            "the core stopped unexpectedly (exit code {}). Its last line: {}",
            &[&code_text(code), &last],
        ),
        (Some(code), None, None) => lang::trf(
            "the core stopped unexpectedly (exit code {})",
            &[&code_text(code)],
        ),
        // a status with no code is a process a signal ended, or one that has
        // not been reaped yet: no number to print, and the plain sentence is
        // the honest one
        (None, _, _) => core_stopped_unexpectedly(),
    }
}
