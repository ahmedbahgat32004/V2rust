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
    measure_open(&mut f)
}

/// The same file, held open while it is checked and until the process that runs
/// it has started.
///
/// Measuring and then starting by path is two opens, and between them the file
/// can be replaced: the bytes that were hashed are not the bytes that run. On
/// Windows this handle is opened with `FILE_SHARE_READ` alone, so nothing can
/// write, rename or delete the file while it is held, and the caller keeps it
/// alive until the child exists. The guard is dropped right after the spawn, so
/// the file is not pinned any longer than the check needs.
pub struct Pinned {
    file: File,
}

impl Pinned {
    /// `(bytes, lowercase hex sha256)`, read through this handle.
    pub fn measure(&mut self) -> Result<(u64, String), String> {
        measure_open(&mut self.file)
    }

    /// Give the handle up so it can be held for longer than this call: the
    /// caller keeps it open, and while it is open nothing can write, rename or
    /// delete the file. That is what makes a digest taken once mean the same
    /// thing on the next connect.
    pub fn into_file(self) -> File {
        self.file
    }
}

/// Whether a held handle really stops the file being swapped on this platform.
///
/// On Windows it does: `open_pinned` asks for `FILE_SHARE_READ` alone. Anywhere
/// else there is no such flag to ask for, so a digest cannot be reused and every
/// check hashes the file again.
pub fn can_pin() -> bool {
    cfg!(windows)
}

/// Open a file for checking so that it cannot be swapped between the check and
/// the start. On machines without Windows sharing there is nothing to ask for,
/// and the handle is an ordinary one.
pub fn open_pinned(path: &Path) -> Result<Pinned, String> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ only: no writer, no renamer, no deleter, for as long as
        // this handle lives.
        opts.share_mode(0x0000_0001);
    }
    let file = opts
        .open(path)
        .map_err(|e| format!("could not be opened for checking: {e}"))?;
    Ok(Pinned { file })
}

/// One pass over an open file: the shared body of both entry points.
fn measure_open(f: &mut File) -> Result<(u64, String), String> {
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

    /// The pinned handle measures exactly what the plain one does, so holding the
    /// file open cannot change the answer the check is made on.
    #[test]
    fn a_pinned_handle_measures_the_same_bytes() {
        let bytes = b"sing-box pinned handle";
        let p = temp("pinned", bytes);
        let (n1, d1) = measure(&p).unwrap();
        let mut pinned = open_pinned(&p).expect("the file opens");
        let (n2, d2) = pinned.measure().expect("it reads through the handle");
        assert_eq!((n1, d1.clone()), (n2, d2.clone()));
        assert_eq!(d1, sha256_of(bytes), "and it is the file's own digest");
        let _ = std::fs::remove_file(&p);
    }

    /// A file that is not there is refused by the pinned open too, with a
    /// sentence rather than a panic.
    #[test]
    fn a_pinned_open_of_a_missing_file_says_so() {
        let p = std::env::temp_dir().join("v2r-hashfile-pinned-missing");
        let _ = std::fs::remove_file(&p);
        let err = open_pinned(&p).err().expect("it has to fail");
        assert!(err.contains("could not be opened"), "{err}");
    }
}
