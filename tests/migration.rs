//! The migration contract for `servers.json`.
//!
//! Phase 4 reshapes `Server` from a flat bag of fields into a protocol enum.
//! The user's own file is the thing at risk, so the contract is fixed here
//! before that reshaping happens, and it is stated in terms of what the core
//! receives rather than in terms of the Rust types:
//!
//!   an old `servers.json`, loaded by the new code, must produce exactly the
//!   outbound JSON it produced before, server for server.
//!
//! Two fixtures make that checkable:
//!
//!   tests/fixtures/servers-v1.62.json    a state file written by the code as
//!                                        it was before the refactor
//!   tests/fixtures/outbounds-v1.62.json  the outbound each of those servers
//!                                        produced at that time
//!
//! Both were captured by running the ignored tests below with the old code.
//! Nothing regenerates them silently: `regenerate_the_golden` only runs when
//! asked for by name, so a refactor cannot move the target it is measured
//! against.

use std::path::{Path, PathBuf};
use v2rayrust::link::Server;
use v2rayrust::store::AppState;
use v2rayrust::vpn::{self, Mode};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn load_old_state() -> AppState {
    let p = fixture("servers-v1.62.json");
    assert!(
        p.exists(),
        "the captured old state file is missing: {}",
        p.display()
    );
    AppState::load(&p)
}

/// The servers the old file must still produce, in file order.
fn golden() -> serde_json::Value {
    let p = fixture("outbounds-v1.62.json");
    let txt = std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()));
    serde_json::from_str(&txt).expect("the golden file is JSON")
}

/// THE CONTRACT. An old file loads, keeps every server, and every server still
/// becomes the same outbound the core was given before.
#[test]
fn an_old_state_file_still_loads_and_produces_the_same_outbounds() {
    let st = load_old_state();
    let gold = golden();
    let want = gold["servers"].as_array().expect("a list of servers");

    assert_eq!(
        st.servers.len(),
        want.len(),
        "the old file has {} servers and {} were read",
        want.len(),
        st.servers.len()
    );

    for (i, w) in want.iter().enumerate() {
        let s = &st.servers[i];
        assert_eq!(
            s.name,
            w["name"].as_str().unwrap_or_default(),
            "server {i} is not the one that was stored there"
        );
        let got = vpn::outbound(s)
            .unwrap_or_else(|e| panic!("server {i} ({}) no longer builds an outbound: {e}", s.name));
        assert_eq!(
            got, w["outbound"],
            "server {i} ({}) builds a different outbound than it did before the refactor",
            s.name
        );
    }
}

/// The harder half of the same contract: the new code must be able to WRITE
/// the file it just read, and reading that back must still give the same
/// outbounds. A refactor that reads the old shape but writes a new one loses
/// his servers on the second launch, not the first.
#[test]
fn an_old_file_survives_being_saved_again_by_the_new_code() {
    let st = load_old_state();
    let gold = golden();
    let p = std::env::temp_dir().join(format!(
        "v2rayrust-migration-roundtrip-{}.json",
        std::process::id()
    ));
    st.save(&p).expect("the state file is written");
    let back = AppState::load(&p);
    let want = gold["servers"].as_array().expect("a list of servers");
    assert_eq!(back.servers.len(), want.len(), "a server went missing on save");
    for (i, w) in want.iter().enumerate() {
        let s = &back.servers[i];
        assert_eq!(s.name, w["name"].as_str().unwrap_or_default());
        let got = vpn::outbound(s)
            .unwrap_or_else(|e| panic!("server {i} ({}) is unbuildable after a save: {e}", s.name));
        assert_eq!(
            got, w["outbound"],
            "server {i} ({}) changed when it was written and read back",
            s.name
        );
    }
    // the settings have to make the same trip
    assert_eq!(back.mode, st.mode);
    assert_eq!(back.socks_port, st.socks_port);
    assert_eq!(back.selected, st.selected);
    assert_eq!(back.subs.len(), st.subs.len());
    let _ = std::fs::remove_file(&p);
}

/// The settings in the same file must survive too: a refactor that drops them
/// resets his app on the next launch.
#[test]
fn the_old_files_settings_survive() {
    let st = load_old_state();
    let gold = golden();
    let s = &gold["settings"];
    assert_eq!(st.mode, s["mode"].as_str().unwrap_or_default());
    assert_eq!(st.socks_port, s["socks_port"].as_u64().unwrap_or(0) as u16);
    assert_eq!(st.selected, s["selected"].as_u64().unwrap_or(0) as usize);
    assert_eq!(st.subs.len(), s["subs"].as_u64().unwrap_or(0) as usize);
    assert_eq!(
        st.set_system_proxy,
        s["set_system_proxy"].as_bool().unwrap_or(false)
    );
}

/// A server that came from a subscription must still point at it, and a server
/// the user added must still point at nothing: that difference is what tells a
/// refresh which records are his.
#[test]
fn the_old_file_keeps_who_owns_each_server() {
    let st = load_old_state();
    let gold = golden();
    for (i, w) in gold["servers"].as_array().unwrap().iter().enumerate() {
        assert_eq!(
            st.servers[i].sub_id.as_deref(),
            w["sub_id"].as_str(),
            "server {i} changed owner"
        );
    }
}

/// Every protocol the old file contains must still be accepted in both modes,
/// so an old file cannot load and then refuse to connect.
#[test]
fn every_protocol_in_the_old_file_is_still_supported() {
    let st = load_old_state();
    for s in &st.servers {
        for mode in [Mode::Vpn, Mode::Proxy] {
            assert!(
                vpn::check_supported(s, mode).is_ok(),
                "{} ({}) is no longer supported in {mode:?}",
                s.name,
                s.protocol
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The capture. Run these by hand, with the code as it is at the moment the
// fixture is meant to represent. They are ignored by default so no test run
// can quietly rewrite the target.
// ---------------------------------------------------------------------------

/// The old servers.json: a realistic file with one server of each protocol the
/// app could build before the refactor, a subscription, and settings that are
/// easy to check.
#[test]
#[ignore = "capture only: writes tests/fixtures/servers-v1.62.json"]
fn capture_the_old_state() {
    let mut st = AppState::default();
    st.mode = "proxy".to_string();
    st.socks_port = 2080;
    st.set_system_proxy = true;
    st.selected = 2;
    st.subs.push(v2rayrust::store::Subscription {
        id: "sub-a".to_string(),
        url: "https://example.invalid/sub".to_string(),
        name: "Provider One".to_string(),
        ..Default::default()
    });
    st.servers = vec![
        Server {
            name: "reality ws".to_string(),
            protocol: "vless".to_string(),
            address: "nl1.example.com".to_string(),
            port: 443,
            uuid: "11111111-2222-3333-4444-555555555555".to_string(),
            security: "reality".to_string(),
            network: "ws".to_string(),
            path: "/ray".to_string(),
            ed: 2048,
            host: "cdn.example.com".to_string(),
            sni: "www.example.com".to_string(),
            fingerprint: "chrome".to_string(),
            pbk: "PUBLIC-KEY-BASE64".to_string(),
            sid: "ab12".to_string(),
            flow: "xtls-rprx-vision".to_string(),
            mux: true,
            raw: "vless://11111111-2222-3333-4444-555555555555@nl1.example.com:443?security=reality".to_string(),
            ..Default::default()
        },
        Server {
            name: "vmess tls".to_string(),
            protocol: "vmess".to_string(),
            address: "de.example.com".to_string(),
            port: 8443,
            uuid: "66666666-7777-8888-9999-000000000000".to_string(),
            alter_id: 0,
            security: "tls".to_string(),
            network: "tcp".to_string(),
            sni: "de.example.com".to_string(),
            alpn: "h2,http/1.1".to_string(),
            fragment: true,
            sub_id: Some("sub-a".to_string()),
            sub_key: "abc123".to_string(),
            ..Default::default()
        },
        Server {
            name: "trojan grpc".to_string(),
            protocol: "trojan".to_string(),
            address: "fr.example.com".to_string(),
            port: 443,
            password: "s3cret".to_string(),
            security: "tls".to_string(),
            network: "grpc".to_string(),
            service_name: "trojan-grpc".to_string(),
            sni: "fr.example.com".to_string(),
            sub_id: Some("sub-a".to_string()),
            ..Default::default()
        },
        Server {
            name: "ss 2022".to_string(),
            protocol: "shadowsocks".to_string(),
            address: "5.6.7.8".to_string(),
            port: 8388,
            method: "2022-blake3-aes-128-gcm".to_string(),
            password: "cGFzc3dvcmQ=".to_string(),
            ..Default::default()
        },
    ];
    let p = fixture("servers-v1.62.json");
    st.save(&p).expect("written");
    eprintln!("captured {}", p.display());
}

/// The outbound each captured server produced, with the code as it was before
/// the refactor.
#[test]
#[ignore = "capture only: writes tests/fixtures/outbounds-v1.62.json"]
fn regenerate_the_golden() {
    let st = load_old_state();
    let mut servers = Vec::new();
    for s in &st.servers {
        let out = vpn::outbound(s).expect("the captured server builds an outbound");
        servers.push(serde_json::json!({
            "name": s.name,
            "protocol": s.protocol,
            "sub_id": s.sub_id,
            "outbound": out,
        }));
    }
    let gold = serde_json::json!({
        "note": "captured from the code before the phase 4 protocol refactor; do not edit by hand",
        "settings": {
            "mode": st.mode,
            "socks_port": st.socks_port,
            "selected": st.selected,
            "subs": st.subs.len(),
            "set_system_proxy": st.set_system_proxy,
        },
        "servers": servers,
    });
    let p = fixture("outbounds-v1.62.json");
    std::fs::write(&p, serde_json::to_string_pretty(&gold).unwrap()).expect("written");
    eprintln!("captured {}", p.display());
}

/// The secrets migration, as the one thing that matters: his file, which holds
/// the values in clear, must load, come back identical in memory, be written
/// back sealed once, and load again with the same values. The copy taken before
/// that first sealed save is beside it.
#[test]
fn a_plaintext_secret_is_sealed_once_and_still_loads() {
    let dir = std::env::temp_dir().join(format!("v2rr-seal-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("servers.json");
    let uuid = "11111111-2222-3333-4444-555555555555";
    let password = "hunter2-trojan";
    let legacy = serde_json::json!({
        "servers": [
            {
                "name": "old vless",
                "protocol": "vless",
                "address": "1.2.3.4",
                "port": 443,
                "uuid": uuid,
                "security": "tls"
            },
            {
                "name": "old trojan",
                "protocol": "trojan",
                "address": "5.6.7.8",
                "port": 443,
                "password": password,
                "security": "tls"
            }
        ]
    });
    std::fs::write(&path, serde_json::to_string_pretty(&legacy).unwrap()).unwrap();

    // load: the values are exactly what the file holds
    let st = v2rayrust::store::AppState::load(&path);
    assert_eq!(st.servers.len(), 2);
    assert_eq!(st.servers[0].uuid, uuid, "the uuid has to survive the load");
    assert_eq!(st.servers[1].password, password, "the password has to survive the load");

    // save: the file no longer holds either value in clear, and a copy of the
    // file as it was sits beside it
    st.save(&path).expect("saved");
    let after: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let u = after["servers"][0]["uuid"].as_str().unwrap();
    let p = after["servers"][1]["password"].as_str().unwrap();
    assert_ne!(u, uuid, "the uuid must not be written in clear: {u}");
    assert_ne!(p, password, "the password must not be written in clear: {p}");
    assert!(v2rayrust::secret::is_sealed(u), "{u}");
    assert!(v2rayrust::secret::is_sealed(p), "{p}");
    // The copy taken before that save held the clear value, and it is gone once
    // the file beside it holds nothing in clear: it exists only for a sealed
    // value that cannot be read back, and it is itself a plaintext copy of
    // every credential.
    let bak = v2rayrust::store::seal_backup_path(&path);
    assert!(!bak.exists(), "the plaintext copy must not outlive its need: {}", bak.display());

    // a second save is still a sealed save, and still leaves no copy behind
    st.save(&path).expect("saved again");
    assert!(!bak.exists());

    // load again: the sealed file reads back to the same values
    let again = v2rayrust::store::AppState::load(&path);
    assert_eq!(again.servers[0].uuid, uuid);
    assert_eq!(again.servers[1].password, password);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The language a file with no language key loads as.
///
/// The fixture is not a captured 1.97 file: no real one exists on this machine,
/// and a real one would carry a server list and a window rectangle, none of
/// which this test is about. It is a minimal state file written by hand with the
/// `lang` key absent, which is exactly the shape 1.97 wrote, and the test says
/// so rather than pretending to be a capture.
#[test]
fn an_old_file_loads_as_arabic() {
    let p = fixture("servers-v1.97-minimal-no-lang.json");
    let st = AppState::load(&p);
    assert_eq!(
        st.lang,
        v2rayrust::lang::Lang::Arabic,
        "a file written before the language existed must open as Arabic"
    );
}

/// And the other direction, so the default cannot eat a real choice: a file that
/// says English opens in English, and says so again after a save.
#[test]
fn a_file_with_english_stays_english() {
    let dir = std::env::temp_dir().join(format!("v2rust-lang-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    let p = dir.join("servers.json");
    std::fs::write(&p, r#"{"servers":[],"lang":"English","mode":"vpn"}"#).expect("written");
    let st = AppState::load(&p);
    assert_eq!(
        st.lang,
        v2rayrust::lang::Lang::English,
        "an English choice in the file must survive the default"
    );
    st.save(&p).expect("saved");
    let again = AppState::load(&p);
    assert_eq!(again.lang, v2rayrust::lang::Lang::English, "and must survive a save");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A backup copy is not allowed to be a plaintext copy of every credential.
///
/// `bak-v1.71` was written on purpose to hold the file as it was before sealing
/// began, and it was kept until the first save that sealed everything - which a
/// list that is never saved again never reaches. It is our file, in our folder,
/// and it is fixed where it is found rather than warned about.
mod backups_never_hold_a_clear_secret {
    use v2rayrust::store::{has_clear_secret, sealed_copy};

    /// A state file as an older build wrote it: the uuid in clear.
    const CLEAR: &str = r#"{"servers":[{"name":"A","address":"a.example","port":443,"uuid":"11111111-2222-3333-4444-555555555555","password":"","raw":"vless://11111111-2222-3333-4444-555555555555@a.example:443","profile":""}],"subs":[],"selected":0}"#;

    /// The transform, held on both branches by a sealer the test owns: a build
    /// with DPAPI seals the copy, and a build without one refuses to keep it.
    #[test]
    fn a_copy_with_a_clear_secret_is_sealed_when_it_can_be() {
        let seal = |v: &str| format!("dpapi:v1:{v}");
        let out = sealed_copy(CLEAR, Some(&seal)).expect("a copy it can seal");
        assert!(
            !has_clear_secret(&out),
            "the sealed copy still reads as a clear secret: {out}"
        );
        assert!(out.contains("dpapi:v1:11111111"), "the uuid was not sealed: {out}");
        // and everything that is not a secret survives untouched, so the copy
        // can still do the one job it exists for
        assert!(out.contains("\"name\":\"A\""), "the row was lost: {out}");
        assert!(out.contains("\"address\":\"a.example\""), "the address was lost: {out}");
    }

    #[test]
    fn a_copy_that_cannot_be_sealed_is_not_kept_at_all() {
        assert_eq!(
            sealed_copy(CLEAR, None),
            None,
            "a build that cannot seal must not keep a copy holding a password in clear"
        );
    }

    #[test]
    fn a_copy_with_nothing_to_hide_is_left_exactly_as_it_is() {
        let sealed = sealed_copy(CLEAR, Some(&|v: &str| format!("dpapi:v1:{v}"))).unwrap();
        let again = sealed_copy(&sealed, Some(&|v: &str| format!("dpapi:v1:{v}"))).unwrap();
        assert_eq!(again, sealed, "a sealed copy was rewritten for no reason");
        // and a copy that cannot be read is not deleted: unknown contents are
        // not the same as known-clear ones
        assert_eq!(sealed_copy("{not json", None).as_deref(), Some("{not json"));
    }

    /// The startup pass, end to end on a real folder: the file beside the list
    /// comes back sealed, and the line it produces names it.
    #[test]
    fn the_startup_pass_seals_the_copy_beside_the_file() {
        let dir = std::env::temp_dir().join(format!("v2r-bak-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("servers.json");
        std::fs::write(&path, CLEAR).unwrap();
        let bak = v2rayrust::store::seal_backup_path(&path);
        std::fs::write(&bak, CLEAR).unwrap();

        let notes = v2rayrust::store::seal_backups(&path);
        if v2rayrust::secret::can_seal() {
            let txt = std::fs::read_to_string(&bak).expect("the copy is still there");
            assert!(!has_clear_secret(&txt), "the copy still holds a clear secret");
            assert!(notes.iter().any(|n| n.contains("Sealed")), "nothing said it: {notes:?}");
        } else {
            // a test build has no DPAPI, and the honest answer there is to
            // remove the copy rather than keep a readable password
            assert!(!bak.exists(), "a copy that cannot be sealed was kept");
            assert!(notes.iter().any(|n| n.contains("Removed")), "nothing said it: {notes:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
