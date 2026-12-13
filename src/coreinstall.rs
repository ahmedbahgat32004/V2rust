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
    let o = Command::new("powershell")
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
