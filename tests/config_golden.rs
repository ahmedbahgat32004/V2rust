//! The core's config must not move while the window is rebuilt.
//!
//! The redesign brief freezes behaviour for this release: for the same server
//! and the same settings, the JSON the core receives has to be byte-identical
//! to what the previous release produced. A layout change must never be able to
//! change one byte of it, and a golden file is the only way to notice that it
//! did.
//!
//! Two configs are captured, from the values the UI actually writes:
//!
//!   1. the default: a plain VLESS + TLS server, automatic DNS, no split rules,
//!      the local network direct, no ad rule set - what a fresh state file
//!      produces when the user presses Connect;
//!   2. everything on: split rules with both a process rule and a blocked one,
//!      LAN bypass off, an ad rule set, UDP DNS with fake-IP, QUIC allowed and
//!      IPv6 carried through the tunnel.
//!
//! The captured text is compared byte for byte. To re-capture after a change
//! that is meant to change the config, delete the fixture and run with
//! `UPDATE_GOLDEN=1`; that is a decision for a release that says so, never for
//! a refactor.

use v2rayrust::dns::{DnsOpts, Resolver};
use v2rayrust::link;
use v2rayrust::store::{SplitMode, SplitRule};
use v2rayrust::vpn::{self, RouteOpts};

const LINK: &str = "vless://11111111-2222-3333-4444-555555555555@example.com:443\
?encryption=none&security=tls&sni=example.com&type=ws&path=%2Fws&host=cdn.example.com#Berlin-02";

fn server() -> v2rayrust::link::Server {
    link::parse_link(LINK).expect("the link parses")
}

fn everything_on() -> (RouteOpts, DnsOpts) {
    let opts = RouteOpts {
        split: vec![
            SplitRule {
                exe: "chrome.exe".into(),
                mode: SplitMode::Direct,
            },
            SplitRule {
                exe: "blocked.exe".into(),
                mode: SplitMode::Block,
            },
        ],
        bypass_lan: false,
        ads: Some("https://example.org/ads.srs".into()),
        stack: vpn::TunStack::Gvisor,
    };
    let dns = DnsOpts {
        udp: true,
        h3: false,
        fakeip: true,
    };
    (opts, dns)
}

fn rendered(name: &str, json: &serde_json::Value) -> String {
    let text = serde_json::to_string_pretty(json).expect("the config serialises");
    let path = format!("tests/fixtures/{name}.json");
    if std::env::var("UPDATE_GOLDEN").is_ok() {
        std::fs::create_dir_all("tests/fixtures").expect("the fixtures folder");
        std::fs::write(&path, &text).expect("the fixture writes");
        return text;
    }
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{path} could not be read ({e}); run with UPDATE_GOLDEN=1 to capture it"))
}

/// The config a fresh install sends when Connect is pressed.
#[test]
fn the_default_config_is_byte_identical_to_the_captured_one() {
    let cfg = vpn::build_config(&server(), &Resolver::Automatic, false, false)
        .expect("the default config builds");
    let want = rendered("config-default", &cfg);
    let got = serde_json::to_string_pretty(&cfg).expect("serialises");
    assert_eq!(got, want, "the default config changed; that is a behaviour change, not a refactor");
}

/// The config with every routing and DNS choice switched on.
#[test]
fn the_everything_on_config_is_byte_identical_to_the_captured_one() {
    let (opts, dns_opts) = everything_on();
    let cfg = vpn::build_config_opts(&server(), &Resolver::Cloudflare, true, true, &opts, &dns_opts)
        .expect("the everything-on config builds");
    let want = rendered("config-everything-on", &cfg);
    let got = serde_json::to_string_pretty(&cfg).expect("serialises");
    assert_eq!(
        got, want,
        "the config with routing and DNS on changed; that is a behaviour change, not a refactor"
    );
}

/// The two rules above have to reach the core, or the golden files are guarding
/// a config that ignores them.
#[test]
fn the_split_rules_in_the_golden_config_are_the_ones_that_were_set() {
    let (opts, dns_opts) = everything_on();
    let cfg = vpn::build_config_opts(&server(), &Resolver::Cloudflare, true, true, &opts, &dns_opts)
        .expect("builds");
    let text = cfg.to_string();
    assert!(text.contains("chrome.exe"), "the direct rule is missing: {text}");
    assert!(text.contains("blocked.exe"), "the block rule is missing: {text}");
    assert!(text.contains("ads.srs"), "the ad rule set is missing: {text}");
    assert_eq!(
        vpn::split_rules_in_config(&opts.split),
        2,
        "the count the Apps header shows must be the number that reached the config"
    );
}
