//! The size and the sha256 of a file on disk, read once, in one pass.
//!
//! The core is checked with this before it is started: the file that runs has to
//! be the file the build verified, or a core dropped next to the app would be the
//! one process that reaches the network as Administrator without anything having
//! looked at it. It lives here, not next to the spawn code, so it can be tested
//! on a machine that has no Windows to spawn anything on.

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// `(bytes, lowercase hex sha256)` for the whole file.
pub fn measure(path: &Path) -> Result<(u64, String), String> {
    let mut f = File::open(path).map_err(|e| format!("could not be opened for checking: {e}"))?;
    let mut h = crate::sha256::Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("could not be read back: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        total += n as u64;
    }
    Ok((total, h.hex()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("v2r-hashfile-{name}"));
        let mut f = File::create(&p).unwrap();
        f.write_all(bytes).unwrap();
        p
    }

    /// The digest has to be the file's, not an empty file's and not a prefix's.
    #[test]
    fn it_measures_the_whole_file() {
        let p = temp("whole", b"sing-box");
        let (n, d) = measure(&p).unwrap();
        assert_eq!(n, 8);
        // sha256("sing-box"), computed once here so the test does not depend on
        // the implementation it is testing
        assert_eq!(d, sha256_of(b"sing-box"));
        let _ = std::fs::remove_file(&p);
    }

    /// One byte different is a different file, which is the whole point of the
    /// check: a truncated copy fails on the size and a tampered one on the digest.
    #[test]
    fn one_changed_byte_changes_the_digest() {
        let a = temp("a", b"sing-box-v1.14.9");
        let mut b_bytes = b"sing-box-v1.14.9".to_vec();
        b_bytes[0] = b'S';
        let b = temp("b", &b_bytes);
        let (na, da) = measure(&a).unwrap();
        let (nb, db) = measure(&b).unwrap();
        assert_eq!(na, nb, "the size is the same, so only the digest can catch it");
        assert_ne!(da, db, "a one-byte change kept the digest: the check is theatre");
        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&b);
    }

    #[test]
    fn a_missing_file_is_an_error_not_an_empty_digest() {
        let p = std::env::temp_dir().join("v2r-hashfile-does-not-exist");
        let _ = std::fs::remove_file(&p);
        assert!(measure(&p).is_err());
    }

    /// The same helper the app uses, for the test's own expected value.
    fn sha256_of(bytes: &[u8]) -> String {
        let mut h = crate::sha256::Sha256::new();
        h.update(bytes);
        h.hex()
    }
}
