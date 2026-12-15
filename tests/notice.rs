//! The notice describes the binary in the package, or it is worse than nothing.
//!
//! It said v1.14.8 while the tree pinned v1.14.9, and the package carried a third
//! binary again. Three statements about one file is how a notice stops being a
//! notice, so the version and the digest are read from the same two places the
//! code reads them from, and a mismatch fails here rather than in his hands.

use std::fs;
use std::path::Path;

fn notice() -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("dist/NOTICE.txt");
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn the_notice_names_the_core_version_the_build_pins() {
    let n = notice();
    assert!(
        n.contains(&format!("sing-box v{}", v2rayrust::coresrc::VERSION)),
        "the notice does not name the core version this build pins ({})",
        v2rayrust::coresrc::VERSION
    );
}

#[test]
fn the_notice_carries_the_digest_the_app_checks() {
    let n = notice();
    assert!(
        n.contains(v2rayrust::coresrc::SHA256),
        "the notice does not carry the digest the app checks before it starts the core"
    );
    // the notice writes it the way a person reads it, with commas
    let flat = n.replace(',', "");
    assert!(
        flat.contains(&v2rayrust::coresrc::SIZE.to_string()),
        "the notice does not carry the size the app checks ({})",
        v2rayrust::coresrc::SIZE
    );
}

#[test]
fn the_notice_does_not_name_a_version_this_build_does_not_ship() {
    let n = notice();
    // every "v1." in the sing-box block has to be the pinned one
    for token in ["v1.14.8", "v1.13.", "v1.12."] {
        assert!(
            !n.contains(token),
            "the notice still names {token}, which this build does not ship"
        );
    }
}
