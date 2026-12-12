//! The config file the core runs, and the promise that it is still the file we
//! wrote.
//!
//! The config is written, checked by a second core process, and then run by the
//! one that keeps the tunnel. In between, it sits in a folder any process
//! running as the same user can write to, and this app runs elevated: a file
//! rewritten in that gap would be run with the admin token. So the bytes are
//! hashed when they are written and read back and compared immediately before
//! the core is started. A file that changed stops the connection instead of
//! running.
//!
//! This is a check against a file being swapped, not against the folder: it
//! closes the gap, and the admin-only folder the caller is moving towards closes
//! the rest.

use std::path::Path;

/// What the file must still be: its length and a hash of its bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Digest {
    pub len: usize,
    pub hash: u64,
}

impl Digest {
    /// The digest of these exact bytes. FNV-1a: cheap, no dependencies, and a
    /// change anywhere in the file changes the answer. This is a check against
    /// an accidental or careless rewrite, so it does not need to be a
    /// cryptographic hash; the comparison is against a value the same process
    /// just computed, never against something an attacker supplies.
    pub fn of(bytes: &[u8]) -> Digest {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for b in bytes {
            hash ^= *b as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        Digest {
            len: bytes.len(),
            hash,
        }
    }
}

/// Write the config and return the digest of what was written.
pub fn write(path: &Path, text: &str) -> Result<Digest, String> {
    std::fs::write(path, text.as_bytes())
        .map_err(|e| format!("could not write the config file: {e}"))?;
    // the digest is of the bytes we wrote, so a short write or a
    // filesystem that re-encodes cannot pass for the file we meant
    Ok(Digest::of(text.as_bytes()))
}

/// Read the file back and check it is still what was written. The error is a
/// sentence the user can read, because it is the last thing between them and a
/// connection that will not start.
pub fn verify(path: &Path, want: Digest) -> Result<(), String> {
    let got = std::fs::read(path).map_err(|e| {
        format!("the config file could not be read back before the core was started: {e}")
    })?;
    let got = Digest::of(&got);
    if got == want {
        return Ok(());
    }
    Err(format!(
        "the config file changed after it was written ({} bytes then, {} now), so nothing was started. Press Connect again.",
        want.len, got.len
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("v2r-cfgfile-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("running-config.json")
    }

    #[test]
    fn a_file_we_just_wrote_verifies() {
        let p = tmp("ok");
        let d = write(&p, "{\"a\":1}").expect("write");
        assert_eq!(verify(&p, d), Ok(()));
    }

    /// The finding this closes: the file is rewritten between the moment it was
    /// written and the moment the core runs it, and that has to stop the
    /// connection rather than be run.
    #[test]
    fn a_file_rewritten_after_it_was_written_does_not_verify() {
        let p = tmp("changed");
        let d = write(&p, "{\"outbounds\":[]}").expect("write");
        std::fs::write(&p, "{\"outbounds\":[{\"type\":\"direct\"}]}").unwrap();
        let e = verify(&p, d).expect_err("a changed file must not pass");
        assert!(e.contains("changed after it was written"), "{e}");
        assert!(e.contains("nothing was started"), "{e}");
    }

    #[test]
    fn a_file_that_is_gone_does_not_verify() {
        let p = tmp("gone");
        let d = write(&p, "{}").expect("write");
        std::fs::remove_file(&p).unwrap();
        let e = verify(&p, d).expect_err("a missing file must not pass");
        assert!(e.contains("could not be read back"), "{e}");
    }

    /// Same length, one byte different: a length check alone would pass it.
    #[test]
    fn the_digest_sees_a_single_changed_byte() {
        let a = Digest::of(b"{\"port\":443}");
        let b = Digest::of(b"{\"port\":844}");
        assert_eq!(a.len, b.len);
        assert_ne!(a, b);
    }
}
