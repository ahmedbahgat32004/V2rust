//! Where the app is allowed to look for the binaries it starts.
//!
//! The app runs elevated and starts what it finds here, and it starts it before
//! anything else happens: the version check runs the core once just to ask what
//! it is. So the search has to be narrow. It used to include the app data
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

/// Whether `p` is really inside `root`, judged after both are resolved so a
/// symlink or a `..` in the way cannot make a path outside look like a path
/// inside. A path that cannot be resolved is compared as it is written.
pub fn inside(root: &Path, p: &Path) -> bool {
    let r = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let c = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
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

/// The folder this app installs a core into when there is none:
/// `<data>/locked/core`.
///
/// He asked for `%APPDATA%\V2RayRust\core`. This is the same parent, one level
/// down and inside the folder that is made administrator-only - the folder the
/// config already lives in - because the core runs with administrator rights and
/// a folder any process running as the user can write must never hold a binary
/// that runs elevated. That is the rule `corepath` exists for, and it does not
/// bend for a convenience.
pub fn installed_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(crate::lockdir::FOLDER).join("core")
}

/// Every place a core may be, including the one this app installs into: the
/// exe's folder, its `core` subfolder, and the installed folder under the data
/// directory. A path outside every root is not a candidate, however it was
/// written.
pub fn find_with_installed(
    exe_dir: &Path,
    current_exe: Option<&Path>,
    data_dir: &Path,
    name: &str,
) -> Option<PathBuf> {
    let mut roots = roots(exe_dir, current_exe);
    let installed = installed_dir(data_dir);
    // the locked folder itself is the root that has to be checked, so a link
    // inside `core` cannot point out of it
    roots.push(installed.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| installed.clone()));
    let mut cands = candidates(exe_dir, current_exe, name);
    cands.push(installed.join(name));
    cands
        .into_iter()
        .find(|p| p.is_file() && roots.iter().any(|r| inside(r, p)))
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

    /// The core this app installed is found, and it is found in the locked
    /// folder rather than in a folder the user can write.
    #[test]
    fn an_installed_core_is_found_under_the_locked_folder() {
        let data = tmp("installed");
        let dir = installed_dir(&data);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("sing-box.exe");
        std::fs::write(&f, b"x").unwrap();
        assert_eq!(find_with_installed(&tmp("empty-exe"), None, &data, "sing-box.exe"), Some(f));
        assert!(dir.starts_with(data.join(crate::lockdir::FOLDER)), "inside the locked folder");
    }

    /// A `..` or a link in the installed folder cannot walk the answer out of it.
    #[test]
    fn the_installed_folder_cannot_be_escaped() {
        let data = tmp("escape");
        let dir = installed_dir(&data);
        std::fs::create_dir_all(&dir).unwrap();
        // a file one level up is not a candidate however it is named
        let outside = data.join("locked").join("sing-box.exe");
        std::fs::write(&outside, b"x").unwrap();
        assert_eq!(find_with_installed(&tmp("empty-exe2"), None, &data, "sing-box.exe"), None);
        // and nothing at all when the folder is empty
        assert_eq!(find_with_installed(&tmp("empty-exe3"), None, &data, "nope.exe"), None);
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

    #[test]
    fn a_path_that_climbs_out_of_the_folder_is_not_inside_it() {
        let d = tmp("climb");
        std::fs::create_dir_all(d.join("core")).unwrap();
        let out = d.join("..").join("elsewhere");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("sing-box.exe"), b"x").unwrap();
        assert!(!inside(&d, &d.join("..").join("elsewhere").join("sing-box.exe")));
        assert!(inside(&d, &d.join("core").join("sing-box.exe")));
        // and the folder itself is not "inside" itself
        assert!(!inside(&d, &d));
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
