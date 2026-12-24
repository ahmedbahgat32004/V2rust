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
