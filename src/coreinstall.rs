//! Putting a newly downloaded core where the app runs it from.
//!
//! The order matters and it is the whole file: the release zip is downloaded to
//! a folder of its own, checked against the digest the release published, the
//! binary inside is asked for its version, and only then does anything in the
//! app's own folder change. The core that was there is renamed rather than
//! deleted, so a core that does not work can be put back by hand, and it is
//! removed only after a connection has succeeded with the new one.
//!
//! The rename is one step in each direction - the old file moves aside, the new
//! one moves in - because a copy that fails halfway leaves a half-written
//! `sing-box.exe`, which is a core that cannot start at all.

use std::path::{Path, PathBuf};

/// The name the app runs.
pub const NAME: &str = "sing-box.exe";

/// Where the core that was replaced is kept until a connection succeeds.
pub fn kept_path(exe: &Path) -> PathBuf {
    exe.with_file_name(format!("{NAME}.old"))
}

/// The `sing-box.exe` inside an unpacked release, wherever the zip put it: the
/// archive holds a folder named after the build, and the app must not care what
/// that folder is called.
pub fn find_exe(root: &Path) -> Option<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut subdirs = Vec::new();
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                subdirs.push(p);
            } else if p
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(NAME))
                .unwrap_or(false)
            {
                return Some(p);
            }
        }
        // depth first, but in a stable order so two runs pick the same file
        subdirs.sort();
        stack.extend(subdirs.into_iter().rev());
    }
    None
}

/// Whether a candidate core's own answer says that the tunnel stack it was
/// asked for no longer means anything.
///
/// A core can accept a config and ignore a field in it. sing-box 1.15 marks the
/// TUN `stack` option deprecated: `check -c` exits 0 with a warning, so the
/// digest and the config check both pass, and the switch the comparison exists
/// for silently becomes a no-op - three rows measuring the same stack under
/// three names, with a winner printed from noise. The warning is the only place
/// the core says so, so it is read as a refusal.
pub fn stack_is_deprecated(check_output: &str) -> bool {
    // the phrase itself, not two words that happen to appear in the same
    // message: "the stack is large" and "legacy outbound deprecated" are both
    // warnings this app must not refuse a core over
    let t = check_output.to_lowercase();
    t.contains("option in tun is deprecated")
}

/// A downloaded archive, opened so that nothing can change it while it is
/// checked and unpacked.
///
/// The staging folder is one this app can write as the user, so a program
/// running as the user can replace the zip between the digest check and the
/// unpack - and the binary that comes out of that unpack is asked for its
/// version and then renamed in as the core, which runs with administrator
/// rights. A digest check alone does not close that: it proves a fact about a
/// file that can still change afterwards.
///
/// This is the handle that closes it. On Windows the file is opened for reading
/// and shared for reading only, so while the handle lives no other process can
/// write it, rename over it, or delete it - a rename needs delete access, and
/// that is denied. The bytes measured through this handle are the bytes the
/// unpacker reads, and the unpacker is reading them through the same sharing
/// rules.
pub struct Pinned {
    file: std::fs::File,
}

impl Pinned {
    /// Open the archive for checking. The handle stays alive for as long as the
    /// value does; dropping it releases the sharing rules.
    pub fn open(path: &Path) -> Result<Pinned, String> {
        let mut o = std::fs::OpenOptions::new();
        o.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            /// others may read the file; nobody may write, rename or delete it
            const FILE_SHARE_READ: u32 = 0x0000_0001;
            o.share_mode(FILE_SHARE_READ);
        }
        let file = o
            .open(path)
            .map_err(|e| format!("the download could not be opened for checking: {e}"))?;
        Ok(Pinned { file })
    }

    /// The size and the sha256 of exactly the bytes the unpacker will read.
    pub fn measure(&mut self) -> Result<(u64, String), String> {
        use std::io::{Read, Seek, SeekFrom};
        self.file
            .seek(SeekFrom::Start(0))
            .map_err(|e| format!("the download could not be read back: {e}"))?;
        let mut h = crate::sha256::Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = self
                .file
                .read(&mut buf)
                .map_err(|e| format!("the download could not be read back: {e}"))?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            total += n as u64;
        }
        Ok((total, h.hex()))
    }
}

/// Put `new` where `current` is, keeping the old one beside it. Both steps are
/// renames inside one folder, so neither can leave a half-written core.
pub fn swap(current: &Path, new: &Path) -> Result<(), String> {
    let kept = kept_path(current);
    if current.exists() {
        // a previous update's leftover is not worth keeping over this one
        let _ = std::fs::remove_file(&kept);
        std::fs::rename(current, &kept)
            .map_err(|e| format!("the core in place could not be moved aside: {e}"))?;
    }
    if let Err(e) = std::fs::rename(new, current) {
        // put the old one back rather than leave the app with no core at all
        let _ = std::fs::rename(&kept, current);
        return Err(format!("the new core could not be put in place: {e}"));
    }
    Ok(())
}

/// Drop the kept copy, once a connection has worked with the new core.
pub fn commit(exe: &Path) -> bool {
    std::fs::remove_file(kept_path(exe)).is_ok()
}

/// Whether a replaced core is still waiting to prove itself.
pub fn kept_exists(exe: &Path) -> bool {
    kept_path(exe).is_file()
}

/// Unpack the release zip into `out`. PowerShell does it: the archive is
/// deflate, and a deflate decoder is a library this app does not carry for one
/// button. The paths are quoted, so a folder with an apostrophe in its name
/// cannot end the string and become code.
#[cfg(windows)]
pub fn extract(zip: &Path, out: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = format!(
        "$ErrorActionPreference='Stop'\n\
         Expand-Archive -LiteralPath {} -DestinationPath {} -Force\n",
        crate::psscript::quote(&zip.display().to_string()),
        crate::psscript::quote(&out.display().to_string()),
    );
    let encoded = {
        use base64::engine::general_purpose::STANDARD;
        use base64::Engine;
        let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        STANDARD.encode(utf16)
    };
    let o = Command::new(crate::sysbin::exe("powershell"))
        .arg("-NoProfile")
        .arg("-NonInteractive")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-EncodedCommand")
        .arg(encoded)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("could not run PowerShell: {e}"))?;
    if o.status.success() {
        return Ok(());
    }
    let mut msg = String::from_utf8_lossy(&o.stderr).to_string();
    msg.push_str(&String::from_utf8_lossy(&o.stdout));
    Err(format!("the release zip could not be unpacked: {}", msg.trim()))
}

#[cfg(not(windows))]
pub fn extract(_zip: &Path, _out: &Path) -> Result<(), String> {
    Err("unpacking is Windows-only".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("v2r-coreinstall-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A core that takes the config and warns that the tunnel stack is
    /// deprecated is refused, and one that takes it quietly is not. The text is
    /// the real one 1.15.0-beta.1 prints.
    #[test]
    fn a_deprecated_stack_is_a_refusal() {
        let real = "WARN[0000] `stack` option in TUN is deprecated in sing-box 1.15.0 and will be removed in sing-box 1.17.0, checkout documentation for migration: https://sing-box.sagernet.org/migration/#migrate-tun-stack";
        assert!(stack_is_deprecated(real));
        assert!(stack_is_deprecated(&real.to_lowercase()));
        // the empty output of a core that had nothing to say
        assert!(!stack_is_deprecated(""));
        // a warning about something else is not this warning
        assert!(!stack_is_deprecated("WARN legacy outbound deprecated"));
        assert!(!stack_is_deprecated("WARN the stack is large"));
        // and neither is a message that merely mentions both words
        assert!(!stack_is_deprecated("WARN stack option deprecated, see the migration page"));
        assert!(!stack_is_deprecated("WARN the tun device is deprecated"));
        // the exact phrase is what counts, in either case
        assert!(stack_is_deprecated("`STACK` OPTION IN TUN IS DEPRECATED in sing-box 1.16.0"));
    }

    /// What is measured is the file on disk, read back through the handle that
    /// stops anyone changing it: the size and the digest are of the bytes the
    /// unpacker will read, not of the bytes that came down the socket.
    #[test]
    fn the_archive_is_measured_from_the_file_the_unpacker_reads() {
        let dir = tmp("pinned");
        let zip = dir.join("core.zip");
        std::fs::write(&zip, b"PK\x03\x04 not really a zip").unwrap();
        let mut p = Pinned::open(&zip).unwrap();
        let (size, digest) = p.measure().unwrap();
        assert_eq!(size, 21);
        // the sha256 of those exact bytes, from the crate's own implementation
        let mut h = crate::sha256::Sha256::new();
        h.update(b"PK\x03\x04 not really a zip");
        assert_eq!(digest, h.hex());
        // measured again, it starts from the beginning rather than the end
        assert_eq!(p.measure().unwrap(), (size, digest));
        // a file that is not there is an error, not an empty measurement
        assert!(Pinned::open(&dir.join("nothing.zip")).is_err());
    }

    /// The kept copy sits next to the core it replaced, under one name, so
    /// "put the old one back" is a rename a person can do by hand.
    #[test]
    fn the_kept_core_is_next_to_the_one_in_use() {
        let dir = tmp("kept");
        let exe = dir.join(NAME);
        assert_eq!(kept_path(&exe), dir.join("sing-box.exe.old"));
    }

    /// A release zip holds a folder named after the build; the core is inside
    /// it and the app must not care what the folder is called.
    #[test]
    fn the_core_is_found_inside_whatever_folder_the_zip_made() {
        let dir = tmp("find");
        let inner = dir.join("sing-box-1.14.9-windows-amd64");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(inner.join(NAME), b"MZ").unwrap();
        assert_eq!(find_exe(&dir), Some(inner.join(NAME)));
        // and nothing when the archive has no core in it
        let empty = tmp("find-empty");
        assert_eq!(find_exe(&empty), None);
    }

    /// The swap keeps the old core and puts the new one in its place, which is
    /// the state after a good update: a working core, and the one it replaced
    /// still there to go back to.
    #[test]
    fn the_swap_keeps_the_old_core_and_installs_the_new_one() {
        let dir = tmp("swap");
        let exe = dir.join(NAME);
        std::fs::write(&exe, b"OLD").unwrap();
        let new = dir.join("new").join(NAME);
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        std::fs::write(&new, b"NEW").unwrap();
        swap(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"NEW");
        assert_eq!(std::fs::read(kept_path(&exe)).unwrap(), b"OLD");
        assert!(!new.exists(), "the new file moved, it was not copied");
        assert!(kept_exists(&exe));
        // and once a connection has worked, the kept one goes
        assert!(commit(&exe));
        assert!(!kept_exists(&exe));
        assert_eq!(std::fs::read(&exe).unwrap(), b"NEW", "the core in use stays");
    }

    /// A second update over a kept copy replaces the kept one rather than
    /// failing because it is there.
    #[test]
    fn a_second_update_over_a_kept_core_works() {
        let dir = tmp("again");
        let exe = dir.join(NAME);
        std::fs::write(&exe, b"V1").unwrap();
        let n1 = dir.join("n1").join(NAME);
        std::fs::create_dir_all(n1.parent().unwrap()).unwrap();
        std::fs::write(&n1, b"V2").unwrap();
        swap(&exe, &n1).unwrap();
        let n2 = dir.join("n2").join(NAME);
        std::fs::create_dir_all(n2.parent().unwrap()).unwrap();
        std::fs::write(&n2, b"V3").unwrap();
        swap(&exe, &n2).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"V3");
        assert_eq!(std::fs::read(kept_path(&exe)).unwrap(), b"V2", "the last good one");
    }

    /// A new file that cannot be moved in leaves the old core exactly where it
    /// was: no update is better than no core.
    #[test]
    fn a_failed_swap_puts_the_old_core_back() {
        let dir = tmp("fail");
        let exe = dir.join(NAME);
        std::fs::write(&exe, b"OLD").unwrap();
        let missing = dir.join("nothing").join(NAME);
        assert!(swap(&exe, &missing).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"OLD", "the core still runs");
    }
}
