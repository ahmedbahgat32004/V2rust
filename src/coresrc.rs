//! The core this app installs, and the digest it must have.
//!
//! The app used to ask the sing-box project for its newest release and trust the
//! digest that release published. That made the vendor the source of the binary
//! and the proof of it at the same time: a core built without the tunnel stack,
//! the clash api or a transport this app writes into its config arrived looking
//! perfectly good, and the only thing that caught it was the config check after
//! the download.
//!
//! Now the core comes from our own release, and the proof is a digest written
//! into this tree. That is the difference that matters: a release can be
//! rewritten by whoever can reach it, and a constant in this source cannot be
//! changed without a commit that says so.
//!
//! Everything here is a constant or a pure function, so the rule can be tested
//! without a network and without Windows.

use crate::update::version_of;

/// The release our core is published in. Its own release, so the app's releases
/// and the core's move independently and one can be rolled back without the
/// other.
pub const TAG: &str = "core-v1.14.9";

/// The asset in that release: the bare binary, not a zip. The app is the only
/// thing that consumes it, so there is nothing to unpack and no PowerShell in
/// the path of an update.
pub const ASSET: &str = "sing-box.exe";

/// The size and the sha256 of that asset, as our pipeline built it. The build is
/// reproducible enough to pin: the recipe pins the Go toolchain, the tags and
/// the version, and CI prints this digest next to the artifact.
pub const SIZE: u64 = 58_306_560;
pub const SHA256: &str = "02426fb25900d002b2ec1d42419b4c847a36abc707c196f14d0670642ef0a6c1";

/// The version the binary must answer when asked.
pub const VERSION: &str = "1.14.9";

/// The repository the release is in.
pub const REPO: &str = "ahmedbahgat32004/V2rust";

/// Where the download comes from: a release asset address, not the API, so the
/// request is the file and nothing else.
pub fn url() -> String {
    format!("https://github.com/{REPO}/releases/download/{TAG}/{ASSET}")
}

/// Whether the pin in this tree is a pin at all: a 64-character lowercase hex
/// digest, a positive size, an asset name that ends in `.exe`, and an https
/// address. A build whose pin is empty or malformed must refuse to install
/// anything rather than fall back to trusting whatever comes down the wire.
pub fn pin_is_usable() -> bool {
    SHA256.len() == 64
        && SHA256
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
        && SIZE > 0
        && ASSET.to_ascii_lowercase().ends_with(".exe")
        && crate::update::is_https(&url())
}

/// Check a download against the pin. Size and digest are both checked because
/// they fail differently: a wrong size is a transfer that stopped, and a wrong
/// digest is a different file.
pub fn check(size: u64, sha256: &str) -> Result<(), String> {
    if !pin_is_usable() {
        return Err(
            "this build carries no usable digest for its core, so nothing was installed".to_string(),
        );
    }
    if size != SIZE {
        return Err(format!(
            "the download is {size} bytes and the core this build expects is {SIZE} bytes, so nothing was replaced"
        ));
    }
    if !sha256.trim().eq_ignore_ascii_case(SHA256) {
        return Err(
            "the download does not match the digest built into this copy, so it was deleted and nothing was replaced"
                .to_string(),
        );
    }
    Ok(())
}

/// Whether the version a core answered is the version this build expects. Asked
/// of the binary itself after the digest matched: a digest proves which file it
/// is, and this proves the file is the one that runs.
pub fn answers_ours(said: &str) -> bool {
    version_of(said).as_deref() == Some(VERSION)
}

/// The sentence the window shows about the core in the folder, compared with the
/// one this build expects. No network, so it cannot fail and cannot hang.
pub fn state(local: Option<&str>) -> String {
    match local {
        Some(v) if answers_ours(v) => format!(
            "The core in this folder is {v}, which is the one this build expects."
        ),
        Some(v) => format!(
            "The core in this folder is {v}; this build expects {VERSION}. Updating replaces it with the core built for this release."
        ),
        None => format!(
            "The core in this folder did not report a version, so it cannot be compared. This build expects {VERSION}."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pin is a pin: if any part of it is missing the app must refuse to
    /// install, so this test is the guard on the guard.
    #[test]
    fn the_pin_is_well_formed() {
        // the same facts `pin_is_usable` asks, spelled out one at a time so a
        // failure names the part that broke
        assert_eq!(SHA256.len(), 64);
        assert!(SHA256.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)));
        assert!(std::hint::black_box(SIZE) > 0, "a core of zero bytes is not a core");
        assert!(ASSET.to_ascii_lowercase().ends_with(".exe"));
    }

    /// The address is ours, is a release asset, and is not the vendor's. This is
    /// the whole change in one assertion: the file comes from our release.
    #[test]
    fn the_address_is_our_own_release_asset() {
        let u = url();
        assert!(u.starts_with("https://github.com/ahmedbahgat32004/V2rust/releases/download/"));
        assert!(u.ends_with("/core-v1.14.9/sing-box.exe"), "{u}");
        assert!(!u.contains("sagernet"), "the vendor is not the source any more");
        assert!(is_https_like(&u));
    }

    fn is_https_like(u: &str) -> bool {
        crate::update::is_https(u)
    }

    /// A file that matches the pin passes; one byte more or less, or one
    /// character of the digest different, does not.
    #[test]
    fn a_download_has_to_match_the_pin_exactly() {
        assert!(check(SIZE, SHA256).is_ok());
        assert!(check(SIZE, &SHA256.to_uppercase()).is_ok(), "case is not a difference");
        assert!(check(SIZE + 1, SHA256).is_err());
        assert!(check(SIZE - 1, SHA256).is_err());
        let mut other = SHA256.to_string();
        other.replace_range(63..64, if SHA256.ends_with('1') { "2" } else { "1" });
        assert!(check(SIZE, &other).is_err(), "one character is a different file");
        assert!(check(SIZE, "").is_err());
        assert!(check(SIZE, "not a digest").is_err());
    }

    /// The version has to be answered by the binary, parsed rather than matched
    /// as text: "1.14.9" is inside "1.14.90" and that is a different core.
    #[test]
    fn the_version_has_to_be_ours() {
        assert!(answers_ours("sing-box version 1.14.9"));
        assert!(answers_ours("sing-box version 1.14.9\nenvironment"));
        assert!(!answers_ours("sing-box version 1.14.90"));
        assert!(!answers_ours("sing-box version 1.15.0"));
        assert!(!answers_ours("sing-box version unknown"));
        assert!(!answers_ours(""));
    }

    /// The sentence never leaves a hole, and it names both versions when they
    /// differ.
    #[test]
    fn the_sentence_says_which_core_is_where() {
        let same = state(Some("1.14.9"));
        assert!(same.contains("1.14.9") && same.contains("expects"), "{same}");
        let older = state(Some("1.14.8"));
        assert!(older.contains("1.14.8") && older.contains(VERSION), "{older}");
        let unknown = state(None);
        assert!(unknown.contains(VERSION) && unknown.contains("did not report"), "{unknown}");
        for s in [same, older, unknown] {
            assert!(!s.contains("{}"), "a hole was left unfilled: {s}");
        }
    }
}
