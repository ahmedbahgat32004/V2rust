//! Where the config the core runs lives, and who may write the folder it is in.
//!
//! The config is the server's credentials in clear, and in VPN mode the core
//! that reads it runs with administrator rights. The bytes are hashed when they
//! are written and read back immediately before the core is started
//! (`crate::cfgfile`), so a file swapped in that gap stops the connection.
//!
//! That check does not cover the folder. A program running as the user can
//! rewrite the file a moment after the check and a moment before the core opens
//! it, and the check would have nothing left to compare. What closes that is a
//! folder only an administrator can write to, which is what `folder_guard` asks
//! Windows for.
//!
//! So in VPN mode the config lives in its own folder, and a connection does not
//! start unless that folder could be made administrator-only. In Proxy mode the
//! core runs as the user, so a folder the user can write is not a step up in
//! privilege: the config stays where it has always been and nothing is asked of
//! Windows.
//!
//! The lock is set by the instance that is about to connect, and in VPN mode
//! that instance is always the elevated one: `connect` refuses with a sentence
//! when the app is not elevated in VPN mode, before the folder is touched, so
//! the DACL is never set by a token that would then be refused its own write.
//! Proxy mode asks for nothing, because the core runs as the user there.
//!
//! The paths and the decision are here, where a Linux build can test them; the
//! Win32 call is in `folder_guard` and has never run in a test.

use std::path::{Path, PathBuf};

/// The folder inside the data folder that only an administrator can write.
pub const FOLDER: &str = "locked";

/// The name of the config, in both modes.
pub const FILE: &str = "running-config.json";

/// Which half of the app a connection belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// The core makes a tunnel adapter and runs with administrator rights.
    Vpn,
    /// The core listens on loopback and runs as the user.
    Proxy,
}

/// The file the core is handed for this mode.
///
/// VPN mode gets its own folder because the DACL goes on a folder, and the data
/// folder itself holds the state and the logs the app writes as the user. A DACL
/// on that one would leave the user's own settings unwritable the moment the app
/// stopped running elevated.
pub fn config_path(base: &Path, mode: Mode) -> PathBuf {
    match mode {
        Mode::Vpn => base.join(FOLDER).join(FILE),
        Mode::Proxy => base.join(FILE),
    }
}

/// Whether this mode may not connect unless the folder is administrator-only.
pub fn needs_lock(mode: Mode) -> bool {
    mode == Mode::Vpn
}

/// The config of whichever mode ran last, for the pages that only read it: the
/// diagnostics bundle, and the memory line that counts its bytes.
pub fn last_config(base: &Path) -> Option<PathBuf> {
    [config_path(base, Mode::Vpn), config_path(base, Mode::Proxy)]
        .into_iter()
        .find(|p| p.is_file())
}

/// The sentence the window gets when the folder could not be made
/// administrator-only. Kept here rather than at the call site so the same words
/// are what the log line and the window both carry.
pub const REFUSED: &str = "Windows would not make the folder that holds the core's config writable only by administrators, so nothing was connected. The config the core runs with administrator rights has to be out of reach of other programs on this PC. Proxy mode still connects.";

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> PathBuf {
        std::path::PathBuf::from("/data")
    }

    /// The two modes do not share a file: the DACL is on a folder, so VPN mode
    /// needs a folder of its own, and the user's state file next to it has to
    /// stay writable by the user.
    #[test]
    fn each_mode_has_its_own_file() {
        let vpn = config_path(&base(), Mode::Vpn);
        let proxy = config_path(&base(), Mode::Proxy);
        assert_ne!(vpn, proxy);
        assert_eq!(vpn, base().join(FOLDER).join(FILE));
        assert_eq!(proxy, base().join(FILE));
        assert_eq!(vpn.parent(), Some(base().join(FOLDER).as_path()));
        assert_eq!(proxy.parent(), Some(base().as_path()));
    }

    /// The lock is asked for in VPN mode only. Proxy mode runs the core as the
    /// user, so refusing it there would take away a mode that has no gap.
    #[test]
    fn only_vpn_mode_needs_the_lock() {
        assert!(needs_lock(Mode::Vpn));
        assert!(!needs_lock(Mode::Proxy));
    }

    /// The pages that only read the config take the one that exists, and the
    /// VPN file first when both do.
    #[test]
    fn the_last_config_is_whichever_exists() {
        let d = std::env::temp_dir().join(format!("v2r-lockdir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(FOLDER)).unwrap();
        assert_eq!(last_config(&d), None, "nothing written yet");
        std::fs::write(config_path(&d, Mode::Proxy), "{}").unwrap();
        assert_eq!(last_config(&d), Some(config_path(&d, Mode::Proxy)));
        std::fs::write(config_path(&d, Mode::Vpn), "{}").unwrap();
        assert_eq!(
            last_config(&d),
            Some(config_path(&d, Mode::Vpn)),
            "the VPN config wins when both are there"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The sentence the window shows is a key in the language table, so the
    /// Arabic window gets it in Arabic rather than in English.
    #[test]
    fn the_refusal_has_an_arabic_line() {
        assert!(crate::lang::table_has(REFUSED));
    }
}
