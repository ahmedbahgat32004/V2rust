//! The Windows programs this app starts, by their full path.
//!
//! Every one of these used to be started by name: `powershell`, `schtasks`, `reg`,
//! `explorer`. Windows resolves a bare name by searching the directory the program
//! is in and then the current directory before it looks at System32, and both of
//! those are writable by the user - so a file dropped beside the app named
//! `powershell.exe` was started instead of the real one, in a process that is
//! elevated. A full path removes the search entirely.
//!
//! The app is 64-bit, so `System32` is the real System32 and not the redirected
//! view a 32-bit process would get; `Sysnative` exists for that case and is not
//! needed here.

use std::path::PathBuf;

/// The full path of a Windows tool, from the system root the machine reports.
///
/// The root is read rather than written down because a Windows install is not
/// always on C:, and the fallback is the usual one rather than a guess about the
/// machine.
pub fn path(name: &str) -> PathBuf {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    PathBuf::from(root).join("System32").join(name)
}

/// The same, as a string for a `Command`, with `.exe` added when the name has no
/// extension: the registry and the task scheduler are both happy with either, and
/// one shape is easier to test.
pub fn exe(name: &str) -> String {
    let name = if name.to_ascii_lowercase().ends_with(".exe") {
        name.to_string()
    } else {
        format!("{name}.exe")
    };
    path(&name).to_string_lossy().to_string()
}

/// A tool that lives in the Windows root rather than in System32.
///
/// `explorer.exe` is the one this app needs: it is at `%SystemRoot%\explorer.exe`,
/// and the full-path rule that hardened the other three tools pointed it at
/// System32, where it does not exist - so "Open folder" spawned nothing and the
/// error was thrown away. A tool that is not in System32 needs its own door.
pub fn root_exe(name: &str) -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    let name = if name.to_ascii_lowercase().ends_with(".exe") {
        name.to_string()
    } else {
        format!("{name}.exe")
    };
    PathBuf::from(root).join(name).to_string_lossy().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_is_named_by_a_full_path_under_system32() {
        let p = exe("powershell");
        assert!(p.ends_with("System32\\powershell.exe"), "{p}");
        assert!(p.starts_with("C:\\Windows") || p.contains(":\\"), "{p}");
        assert_eq!(exe("reg.exe"), path("reg.exe").to_string_lossy());
        // no bare name survives: a path always has a separator in it
        for name in ["powershell", "schtasks", "reg"] {
            assert!(exe(name).contains('\\'), "{name} was not resolved to a path");
        }
    }

    /// explorer.exe is not in System32, and naming it there is what made "Open
    /// folder" do nothing at all: the spawn failed and the answer was dropped.
    #[test]
    fn explorer_is_named_where_it_actually_is() {
        let p = root_exe("explorer");
        assert!(p.ends_with("explorer.exe"), "{p}");
        assert!(
            !p.contains("System32"),
            "explorer.exe named under System32, where it does not exist: {p}"
        );
        assert_eq!(root_exe("explorer.exe"), p);
    }
}
