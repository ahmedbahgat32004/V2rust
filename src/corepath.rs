//! Where the app is allowed to look for the binaries it starts.
//!
//! The app itself is asInvoker: it is elevated only when the user takes the
//! "Run as administrator" button, which starts a second, elevated copy. What
//! runs elevated in VPN mode is the *core* it starts from here - at every
//! connect, and once at launch just to ask its version. That is why a folder a
//! process running as the user can write must never hold one. So the search has to be narrow. It used to include the app data
//! folder, which is where the user's own settings live and which any process
//! running as that user can write to - so a core dropped there would run with
//! the admin token. The answer now comes from the folder our own exe is in and
//! its `core` subfolder, and every answer is checked to be really inside one of
//! them after both paths are resolved, so a `..` or a link in the way cannot
//! walk it back out.
//!
//! This lives in the library rather than beside the process code because it has
//! to be testable: the module that starts the core is Windows-only and its
//! tests never run in a Linux build.

use std::path::{Path, PathBuf};

/// The folders a bundled binary may come from: the folder the app was started
/// from, and the same folder again from `current_exe` when it is a different
/// one. The `core` subfolder of each is added by `candidates`.
pub fn roots(exe_dir: &Path, current_exe: Option<&Path>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![exe_dir.to_path_buf()];
    if let Some(dir) = current_exe.and_then(Path::parent) {
        if !out.iter().any(|r| r == dir) {
            out.push(dir.to_path_buf());
        }
    }
    out
}

/// A path in one spelling, for comparing two of them.
///
/// `canonicalize` on Windows answers in the verbatim form, `\\?\C:\...`, and
/// a path that cannot be resolved is compared as it is written, `C:\...`. The
/// two are the same folder written two ways, and `starts_with` on the two
/// spellings says no - so a child that does not exist yet would read as outside
/// its own root on Windows and nowhere else. Stripping the prefix is what makes
/// the comparison mean what the sentence above says it means.
fn normalise(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    // The verbatim form has two shapes, and stripping the prefix blindly mangles
    // the second one: a share resolves to `\\?\UNC\srv\share`, and what is
    // left after the prefix is `UNC\srv\share`, which is not a path to anything.
    let plain = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s.to_string()
    };
    PathBuf::from(plain)
}

/// Windows does not tell case apart in a path, so `C:\Apps` and `c:\apps` are
/// one folder and must not read as two. Everywhere else case is the file's
/// identity and folding it would invent a match.
///
/// This is a separate step on purpose: the folded text has to be the whole path,
/// including the part that was put back on the end of a resolved prefix, or two
/// halves of one path end up spelled in two cases and the comparison fails
/// again - which is how the first version of this was wrong.
fn fold(p: PathBuf) -> PathBuf {
    if !cfg!(windows) {
        return p;
    }
    PathBuf::from(p.to_string_lossy().to_lowercase())
}

/// `p` in the same spelling as a resolved path, whether or not `p` exists yet.
///
/// Resolving the leaf fails when the file has not been written, and comparing
/// the written path to a resolved one compares two spellings of the same folder:
/// on Windows the resolved side is the long form of the name and the written
/// side can be the 8.3 short form (`RUNNER~1`), which is why the case this test
/// covers kept failing after the verbatim prefix was handled. So the longest
/// part of the path that does exist is resolved, and the rest is put back on the
/// end.
///
/// A `..` in the part that could not be resolved is refused: resolving is what
/// takes a `..` out of the way, and a comparison that keeps one would let a path
/// climb out of its root and still read as inside. Nothing that fails closed
/// here can be mistaken for a path that is really inside.
fn resolve(p: &Path) -> PathBuf {
    if let Ok(c) = p.canonicalize() {
        return normalise(&c);
    }
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = p.to_path_buf();
    loop {
        if let Ok(c) = cur.canonicalize() {
            let mut out = normalise(&c);
            for part in tail.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match (
            cur.file_name().map(|n| n.to_os_string()),
            cur.parent().map(|x| x.to_path_buf()),
        ) {
            (Some(name), Some(parent)) if !parent.as_os_str().is_empty() => {
                if name == ".." || name == "." {
                    return PathBuf::new();
                }
                tail.push(name);
                cur = parent;
            }
            _ => return normalise(p),
        }
    }
}

pub fn inside(root: &Path, p: &Path) -> bool {
    let r = fold(resolve(root));
    let c = fold(resolve(p));
    c != r && c.starts_with(&r)
}

/// Every place a bundled `name` may be, in the order they are tried: the app's
/// own folder, then its `core` subfolder.
pub fn candidates(exe_dir: &Path, current_exe: Option<&Path>, name: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in roots(exe_dir, current_exe) {
        for cand in [root.join(name), root.join("core").join(name)] {
            if !out.contains(&cand) {
                out.push(cand);
            }
        }
    }
    out
}

/// The folder this app installs a core into when there is none: the `core`
/// subfolder of the folder the app runs from.
///
/// Not `%APPDATA%\V2RayRust\core`. A folder under a parent the user can write
/// can always be deleted by that user - `%APPDATA%\V2RayRust` grants
/// FILE_DELETE_CHILD - so any DACL on a folder inside it protects the contents
/// from modification, never from replacement: delete the folder, recreate it
/// with your own access, and drop your own `sing-box.exe` in. The app then runs
/// it elevated at the next launch. Beside the exe is the only place with the
/// same trust boundary as the app itself, where a swapped core is no worse than
/// a swapped V2RayRust.exe, and it is already a place `find` searches.
pub fn install_dir(exe_dir: &Path) -> PathBuf {
    exe_dir.join("core")
}

/// Whether this app can write the folder it installs a core into. Asked before
/// a download, so a folder that cannot take the file is a sentence now rather
/// than a failed install after eight megabytes.
pub fn can_install_into(exe_dir: &Path) -> Result<PathBuf, String> {
    let dir = install_dir(exe_dir);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    let probe = dir.join("write-probe.tmp");
    match std::fs::write(&probe, b"x") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            Ok(dir)
        }
        Err(e) => Err(format!("{} is not writable: {e}", dir.display())),
    }
}

/// The first candidate that is a file inside one of the roots, or nothing.
pub fn find(exe_dir: &Path, current_exe: Option<&Path>, name: &str) -> Option<PathBuf> {
    let roots = roots(exe_dir, current_exe);
    candidates(exe_dir, current_exe, name)
        .into_iter()
        .find(|p| p.is_file() && roots.iter().any(|r| inside(r, p)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("v2r-corepath-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("a temp dir");
        d
    }

    /// The folder a fetched core goes into is the exe's own `core` subfolder,
    /// and the search already covers it: no new root, no new trust boundary.
    #[test]
    fn a_fetched_core_goes_in_the_exe_folders_core_subfolder() {
        let d = tmp("install");
        assert_eq!(install_dir(&d), d.join("core"));
        let dir = can_install_into(&d).expect("a writable temp folder");
        assert_eq!(dir, d.join("core"));
        let f = dir.join("sing-box.exe");
        std::fs::write(&f, b"x").unwrap();
        assert_eq!(find(&d, None, "sing-box.exe"), Some(f), "the search finds it");
    }

    /// The refusal the whole placement rests on, and it asserts on every
    /// platform: a *file* where the core folder has to go is a refusal with a
    /// sentence, not a silent fallback somewhere else. This is the portable
    /// shape of the question - the read-only attribute on a directory does not
    /// stop a file being created inside it on Windows, so the old version of
    /// this test asserted nothing on the only platform that has the problem.
    #[test]
    fn a_folder_that_cannot_be_made_is_refused() {
        let d = tmp("readonly");
        let dir = d.join("core");
        std::fs::write(&dir, b"not a folder").unwrap();
        let e = can_install_into(&d).expect_err("a file where the folder goes is a refusal");
        assert!(e.contains("could not be made"), "{e}");
    }

    /// And the unix half: a folder that exists but cannot be written.
    #[cfg(unix)]
    #[test]
    fn a_read_only_folder_is_refused() {
        let d = tmp("readonly-unix");
        let dir = d.join("core");
        std::fs::create_dir_all(&dir).unwrap();
        let mut perms = std::fs::metadata(&dir).unwrap().permissions();
        {
            use std::os::unix::fs::PermissionsExt;
            perms.set_mode(0o500);
        }
        std::fs::set_permissions(&dir, perms).unwrap();
        let r = can_install_into(&d);
        assert!(r.is_err(), "a read-only folder is refused: {r:?}");
        {
            use std::os::unix::fs::PermissionsExt;
            let mut back = std::fs::metadata(&dir).unwrap().permissions();
            back.set_mode(0o700);
            std::fs::set_permissions(&dir, back).unwrap();
        }
    }

    #[test]
    fn a_core_next_to_the_exe_is_found() {
        let d = tmp("beside");
        let f = d.join("sing-box.exe");
        std::fs::write(&f, b"x").unwrap();
        assert_eq!(find(&d, None, "sing-box.exe"), Some(f));
    }

    #[test]
    fn a_core_in_the_core_subfolder_is_found() {
        let d = tmp("sub");
        std::fs::create_dir_all(d.join("core")).unwrap();
        let f = d.join("core").join("sing-box.exe");
        std::fs::write(&f, b"x").unwrap();
        assert_eq!(find(&d, None, "sing-box.exe"), Some(f));
    }

    /// The finding this closes: a core somewhere else on the machine - the app
    /// data folder in particular, which any process running as the user can
    /// write - is never returned, however it is named.
    #[test]
    fn a_core_anywhere_else_is_not_found() {
        let d = tmp("root");
        let elsewhere = tmp("elsewhere");
        std::fs::write(elsewhere.join("sing-box.exe"), b"x").unwrap();
        assert_eq!(find(&d, None, "sing-box.exe"), None);
        assert_eq!(find(&elsewhere.join("core"), None, "sing-box.exe"), None);
    }

    /// The other two spellings Windows produces, asserted where they exist.
    /// Both of these were wrong until 1.144 and neither is reachable from the
    /// one caller today, which is exactly why they are pinned here: the next
    /// caller would have met them.
    #[cfg(windows)]
    #[test]
    fn the_verbatim_prefix_does_not_change_which_folder_a_path_is_in() {
        assert!(inside(
            Path::new(r"C:\Apps\V2RayRust"),
            Path::new(r"\\?\C:\Apps\V2RayRust\core\sing-box.exe")
        ));
        assert!(!inside(
            Path::new(r"\\?\C:\Apps\V2RayRust"),
            Path::new(r"C:\Apps\V2RayRustX\sing-box.exe")
        ));
        // a share: the verbatim form of it is \\?\UNC\srv\share
        assert!(inside(
            Path::new(r"\\srv\share\V2RayRust"),
            Path::new(r"\\?\UNC\srv\share\V2RayRust\core\sing-box.exe")
        ));
        // case is not part of a Windows path
        assert!(inside(
            Path::new(r"C:\Apps\V2RayRust"),
            Path::new(r"c:\apps\v2rayrust\core\sing-box.exe")
        ));
    }

    #[test]
    fn a_path_that_climbs_out_of_the_folder_is_not_inside_it() {
        let d = tmp("climb");
        std::fs::create_dir_all(d.join("core")).unwrap();
        let out = d.join("..").join("elsewhere");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("sing-box.exe"), b"x").unwrap();
        assert!(!inside(&d, &d.join("..").join("elsewhere").join("sing-box.exe")));
        // a child that exists, and one that does not yet: both are inside. The
        // second is the case Windows got wrong, because a path that cannot be
        // resolved is compared as it is written and the resolved one carries the
        // verbatim prefix there.
        assert!(inside(&d, &d.join("core").join("sing-box.exe")));
        assert!(
            inside(&d, &d.join("core").join("not-written-yet.exe")),
            "a child that does not exist yet is still inside its root"
        );
        // and the folder itself is not "inside" itself
        assert!(!inside(&d, &d));
        // a path that climbs and does not exist cannot be resolved, so it is
        // refused rather than compared with its `..` still in it
        assert!(!inside(&d, &d.join("core").join("..").join("..").join("out.exe")));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_pointing_out_of_the_folder_is_not_inside_it() {
        let d = tmp("link");
        let elsewhere = tmp("linktarget");
        let f = elsewhere.join("sing-box.exe");
        std::fs::write(&f, b"x").unwrap();
        let link = d.join("sing-box.exe");
        std::os::unix::fs::symlink(&f, &link).unwrap();
        assert!(!inside(&d, &link), "a link out of the folder must not pass");
        assert_eq!(find(&d, None, "sing-box.exe"), None, "and it is not returned");
    }

    #[test]
    fn the_order_is_our_own_folder_first() {
        let d = tmp("order");
        std::fs::create_dir_all(d.join("core")).unwrap();
        let c = candidates(&d, None, "sing-box.exe");
        assert_eq!(c[0], d.join("sing-box.exe"));
        assert_eq!(c[1], d.join("core").join("sing-box.exe"));
    }
}
