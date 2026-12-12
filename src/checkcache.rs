//! The `sing-box check` answer, kept from one run to the next.
//!
//! The check is a whole second core process - 100 to 300 ms of a launch, before
//! the tunnel can come up. What it decides is a property of exactly two things:
//! the text handed to the core, and the core binary that would run it. The
//! config refers to no file on the machine - the one rule set it can carry is a
//! remote URL - so the same text and the same binary cannot give a different
//! answer, and asking again is asking the same question.
//!
//! The safety property is unchanged. A config the core has not accepted is
//! still checked before it is run: only the key of a config that actually
//! connected is written down, and a core that changed - a new sing-box.exe,
//! another size, another time - makes a different key, so a new core checks
//! everything once.

use std::path::{Path, PathBuf};

/// Where the key of the config that last connected is kept.
pub fn path() -> PathBuf {
    crate::store::data_dir().join("config-checked")
}

/// The core's length and modification time: what makes a key say "this same
/// binary" rather than only "this same text". A core that cannot be read gets
/// zeroes, which matches nothing that was ever written down.
pub fn core_id(core: &Path) -> (u64, u64) {
    match std::fs::metadata(core) {
        Ok(m) => {
            let when = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (m.len(), when)
        }
        Err(_) => (0, 0),
    }
}

/// The key for this exact text and this exact core. A change anywhere in the
/// text, in the core's size or in its time is a different key.
pub fn key(cfg_text: &str, core_len: u64, core_modified: u64) -> String {
    let mut buf = Vec::with_capacity(cfg_text.len() + 48);
    buf.extend_from_slice(cfg_text.as_bytes());
    buf.extend_from_slice(format!("\n#core {core_len} {core_modified}").as_bytes());
    let d = crate::cfgfile::Digest::of(&buf);
    format!("{:016x}-{:x}", d.hash, d.len)
}

/// Does the file say this config is the one that last connected? A missing or
/// unreadable file says no, which is the safe answer: the check runs.
pub fn known(at: &Path, key: &str) -> bool {
    match std::fs::read_to_string(at) {
        Ok(t) => t.trim() == key,
        Err(_) => false,
    }
}

/// Write down the key of a config that connected. Returns whether the file
/// changed, so a reconnect with the same config does not rewrite it.
pub fn remember(at: &Path, key: &str) -> bool {
    if known(at, key) {
        return false;
    }
    if let Some(dir) = at.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(at, format!("{key}\n")).is_ok()
}

/// Forget it, for the case where the core's own answer said the config was bad.
pub fn forget(at: &Path) {
    let _ = std::fs::remove_file(at);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("v2r-checkcache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    /// The whole point: the same question has the same answer, so the second
    /// launch does not pay for it.
    #[test]
    fn the_same_text_and_core_give_the_same_key() {
        let a = key("{\"log\":{}}", 41_000_000, 1_700_000_000);
        let b = key("{\"log\":{}}", 41_000_000, 1_700_000_000);
        assert_eq!(a, b);
    }

    /// One byte anywhere in the config is a different question.
    #[test]
    fn a_changed_config_is_a_different_key() {
        let a = key("{\"log\":{}}", 41_000_000, 1_700_000_000);
        let b = key("{\"log\":{\"level\":\"info\"}}", 41_000_000, 1_700_000_000);
        assert_ne!(a, b);
    }

    /// A new core checks everything once: its own size or time changes the key
    /// even when the config text is identical.
    #[test]
    fn a_changed_core_is_a_different_key() {
        let base = key("{\"log\":{}}", 41_000_000, 1_700_000_000);
        assert_ne!(base, key("{\"log\":{}}", 41_000_001, 1_700_000_000));
        assert_ne!(base, key("{\"log\":{}}", 41_000_000, 1_700_000_001));
    }

    /// A file that is not there is not a reason to trust a config.
    #[test]
    fn a_missing_file_knows_nothing() {
        let at = tmp("missing");
        assert!(!known(&at, &key("{}", 1, 1)));
    }

    #[test]
    fn what_connected_is_remembered_and_nothing_else_is() {
        let at = tmp("remember");
        let k = key("{\"log\":{}}", 41_000_000, 1_700_000_000);
        assert!(!known(&at, &k));
        assert!(remember(&at, &k));
        assert!(known(&at, &k));
        // a second write of the same key says nothing new
        assert!(!remember(&at, &k));
        // a config that differs is not covered by what was written
        assert!(!known(&at, &key("{\"log\":{}}", 41_000_000, 1_700_000_001)));
        forget(&at);
        assert!(!known(&at, &k));
    }

    /// A trailing newline in the file must not stop a match: the file is written
    /// with one, and read back with it.
    #[test]
    fn the_written_newline_does_not_change_the_answer() {
        let at = tmp("newline");
        let k = key("{\"a\":1}", 7, 9);
        remember(&at, &k);
        let raw = std::fs::read_to_string(&at).unwrap();
        assert!(raw.ends_with('\n'), "{raw:?}");
        assert!(known(&at, &k));
    }
}
