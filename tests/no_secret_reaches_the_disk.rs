//! The class guard: no secret this app holds reaches the state file.
//!
//! The 1.136 leak happened because a new map was added a few lines below the
//! code that seals the record, and the tests used `k1` and `k2`. The 1.138 fix
//! keys that map by a hash, which is right, but nothing in the suite would have
//! caught any *other* field added the same way. This is that rule: a state the
//! app itself would build, saved through the app's own save path, with four
//! values chosen so a byte search cannot miss them.
//!
//! It is an integration test on purpose: it runs against the built library, not
//! as a unit inside the module it is guarding, so it cannot be satisfied by the
//! module's own idea of what it seals.
//!
//! It is honest on both platforms. On a build that can seal, the file must hold
//! none of the four values in any form. On a build that cannot - a Linux build
//! with no DPAPI - the file legitimately carries `plain:v1:` values, because
//! such a build says so rather than pretending; there the four values must all
//! be present *and* carry that marker, so the marker is proven to mean what it
//! says.

use v2rayrust::link::Server;
use v2rayrust::secret;
use v2rayrust::store::{AppState, Subscription};

const UUID: &str = "UUID-7f3c9a";
const PASS: &str = "PASS-11b4d2";
const RAW: &str = "RAW-9d2e41-vless-link";
const URL: &str = "https://sub.example/tok-5510";

fn state() -> AppState {
    let mut st = AppState::default();
    st.servers.push(Server {
        name: "Berlin-02".into(),
        protocol: "vless".into(),
        address: "de2.example.com".into(),
        port: 443,
        uuid: UUID.into(),
        password: PASS.into(),
        raw: RAW.into(),
        security: "tls".into(),
        ..Default::default()
    });
    st.subs.push(Subscription {
        id: "sub-1".into(),
        url: URL.into(),
        name: "Warsaw-Panel".into(),
        ..Default::default()
    });
    // the connect that put the uuid and the password in clear once
    let key = st.servers[0].key();
    st.note_connected(&key, 1_700_000_000);
    st
}

/// Base64, standard alphabet with padding: the form the plain marker carries a
/// value in. Written out here rather than pulling a crate into the tests, and
/// it is five lines.
fn b64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(A[(n >> 18) as usize & 63] as char);
        out.push(A[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { A[n as usize & 63] as char } else { '=' });
    }
    out
}

fn tmp(name: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "v2r-no-secret-{name}-{}.json",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&p);
    p
}

fn assert_clean(bytes: &[u8], what: &str) {
    let text = String::from_utf8_lossy(bytes);
    if secret::can_seal() {
        for (name, v) in [("uuid", UUID), ("password", PASS), ("raw", RAW), ("url", URL)] {
            assert!(
                !text.contains(v),
                "{what}: the {name} is in the file: {text}"
            );
        }
        // the file really holds sealed values: absence alone would pass on an
        // empty file, or one with no servers in it at all
        let sealed = text.matches(secret::SEALED).count();
        assert!(
            sealed >= 4,
            "{what}: only {sealed} sealed value(s); the uuid, the password, the raw link and the url are four"
        );
        // and absence of the raw form in the sealed branch too: a build that
        // base64-encoded instead of sealing would still fail
        for (name, v) in [("uuid", UUID), ("password", PASS), ("raw", RAW), ("url", URL)] {
            assert!(
                !text.contains(&b64(v.as_bytes())),
                "{what}: the {name} is in the file base64-encoded: {text}"
            );
        }
    } else {
        // No sealing on this build, so every value is written under the plain
        // marker - and the marker carries the value base64-encoded, which is
        // what the code does and what the file actually holds. Asserting the
        // literal value would fail on a file that is behaving exactly as
        // designed.
        for (name, v) in [("uuid", UUID), ("password", PASS), ("raw", RAW), ("url", URL)] {
            let marked = format!("{}{}", secret::PLAIN, b64(v.as_bytes()));
            assert!(
                text.contains(&marked),
                "{what}: the {name} is not written under the plain marker: {text}"
            );
        }
        // and the absence assertion holds here too: a new field carrying a raw
        // value, added the way the 1.136 map was, must not pass on this build
        // either. Safe because none of the four can appear inside base64 output:
        // they carry `-`, `:` and `.`, which the alphabet does not.
        for (name, v) in [("uuid", UUID), ("password", PASS), ("raw", RAW), ("url", URL)] {
            assert!(
                !text.contains(v),
                "{what}: the {name} is in the file in clear: {text}"
            );
        }
    }
}

#[test]
fn no_secret_reaches_the_disk() {
    let path = tmp("first");
    let st = state();
    st.save(&path).expect("the state is written");
    assert_clean(&std::fs::read(&path).unwrap(), "the first save");

    // a loaded file must not resurrect one either: what comes back is unsealed
    // in memory and must be sealed again on the way out. This writes to a
    // second path on purpose - save() returns early when the path and the
    // fingerprint both match, so saving to the same file would re-read the
    // first save's bytes and prove nothing about a re-seal.
    let again = tmp("second");
    let back = AppState::load(&path);
    back.save(&again).expect("the state is written again");
    assert_clean(&std::fs::read(&again).unwrap(), "the second save");
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&again);
}
