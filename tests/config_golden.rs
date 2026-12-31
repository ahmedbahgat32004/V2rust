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
        bind_interface: String::new(),
        allow_warp: false,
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
        dial_timeout_secs: 0,
    };
    let dns = DnsOpts {
        udp: true,
        h3: false,
        fakeip: true,
        doh_ip: None,
        server_dns: Default::default(),
        doh_failed: false,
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

/// A server with multiplexing off writes no `multiplex` key at all, so the
/// config the core receives is the one 1.190 received, byte for byte. This is
/// the half of the switch that must never change anything.
#[test]
fn a_server_with_mux_off_writes_no_multiplex_block() {
    let srv = server();
    assert!(!srv.mux, "off is the default for every server");
    let ob = vpn::outbound(&srv).expect("the outbound builds");
    assert!(
        ob.get("multiplex").is_none(),
        "a mux-off outbound carries no multiplex key: {ob:#}"
    );
    // and the whole config is still the captured one
    let cfg = vpn::build_config(&srv, &Resolver::Automatic, false, false).expect("builds");
    let want = rendered("config-default", &cfg);
    let got = serde_json::to_string_pretty(&cfg).expect("serialises");
    assert_eq!(got, want, "mux off has to be the same bytes as before the switch existed");
}

/// With it on, the outbound carries the block the core reads, with the four
/// fields this app means: smux, eight streams, padding.
#[test]
fn a_server_with_mux_on_writes_the_multiplex_block() {
    let mut srv = server();
    srv.mux = true;
    let ob = vpn::outbound(&srv).expect("the outbound builds");
    assert_eq!(ob["multiplex"]["enabled"], serde_json::json!(true), "{ob:#}");
    assert_eq!(ob["multiplex"]["protocol"], serde_json::json!("smux"), "{ob:#}");
    assert_eq!(ob["multiplex"]["max_streams"], serde_json::json!(8), "{ob:#}");
    assert_eq!(ob["multiplex"]["padding"], serde_json::json!(true), "{ob:#}");
    // and the whole outbound is captured, so a field added later is a decision
    // that shows up here rather than in his connection
    let want = rendered("outbound-mux-on", &ob);
    let got = serde_json::to_string_pretty(&ob).expect("serialises");
    assert_eq!(got, want, "the mux-on outbound changed");
}

/// The longer dial timeout is written only when the switch is on, and then it is
/// the one dial field sing-box 1.14.9 reads on an outbound.
#[test]
fn the_dial_timeout_covers_the_first_retransmit_and_the_longer_wait_wins() {
    let srv = server();
    let off = vpn::RouteOpts::current();
    assert_eq!(off.dial_timeout_secs, 0, "the switch itself is off by default");
    let plain = vpn::build_config_opts(&srv, &Resolver::Automatic, false, false, &off, &Default::default())
        .expect("builds");
    assert_eq!(
        plain["outbounds"][0]["connect_timeout"],
        serde_json::json!("6s"),
        "a lost SYN gets the 3 s retransmit plus a slow round trip: {:#}",
        plain["outbounds"][0]
    );
    let mut on = vpn::RouteOpts::current();
    on.dial_timeout_secs = 10;
    let long = vpn::build_config_opts(&srv, &Resolver::Automatic, false, false, &on, &Default::default())
        .expect("builds");
    assert_eq!(
        long["outbounds"][0]["connect_timeout"],
        serde_json::json!("10s"),
        "the dial field the core reads: {:#}",
        long["outbounds"][0]
    );
}

/// The one line the log carries about multiplexing, so two runs can be told
/// apart by searching for it.
#[test]
fn the_log_line_names_the_state_of_multiplexing() {
    let mut srv = server();
    assert_eq!(vpn::mux_line(&srv), "mux off");
    srv.mux = true;
    assert_eq!(vpn::mux_line(&srv), "mux on");
}

/// The resolver the tunnel needs is not itself looked up through the tunnel.
///
/// His 18 December log: connect at 00:20:35, then from 00:20:36 to 00:20:54
/// every exchange failed with "lookup cloudflare-dns.com: context deadline
/// exceeded", and the first success came at 00:20:57. The DNS entry asked the
/// system resolver for its own host, the system resolver's query went into the
/// tun, and the core carried it through the tunnel whose DNS entry was the
/// server being looked up. With the host resolved before the core starts, the
/// entry is an address plus a TLS name and the circle is gone.
#[test]
fn the_dns_entry_needs_no_lookup_when_the_host_was_resolved_first() {
    let srv = server();
    let dns = v2rayrust::dns::DnsOpts {
        doh_ip: Some("203.0.113.10".to_string()),
        ..Default::default()
    };
    let cfg = vpn::build_config_opts(
        &srv,
        &Resolver::Cloudflare,
        false,
        false,
        &vpn::RouteOpts::current(),
        &dns,
    )
    .expect("builds");
    let servers = cfg["dns"]["servers"].as_array().expect("a server list");
    let remote = servers
        .iter()
        .find(|s| s["tag"] == serde_json::json!("remote"))
        .expect("the remote entry is there");
    assert_eq!(remote["server"], serde_json::json!("203.0.113.10"), "{remote}");
    assert_eq!(
        remote["tls"]["server_name"],
        serde_json::json!("cloudflare-dns.com"),
        "the name the certificate is checked against: {remote}"
    );
    assert!(
        remote.get("domain_resolver").is_none(),
        "nothing is left for the core to look up: {remote}"
    );
    // and the config without a pin is the one that was captured
    let plain = vpn::build_config(&srv, &Resolver::Cloudflare, false, false).expect("builds");
    let want = rendered("config-default", &plain);
    let got = serde_json::to_string_pretty(&plain).expect("serialises");
    assert_eq!(got, want, "without a pin nothing changed");
}

/// A server given as a name ends up with its address kept out of the tunnel.
///
/// This is the shape of his 18 December failure: the 1.5 s lookup gave up, the
/// config kept the name, `server_cidr` was None, no `route_exclude_address` was
/// written, and the tunnel's routes then covered the server the core had to dial.
/// `pin_dial` is the step that turns a name into an address, and it keeps the
/// name as the TLS name; the config built from its answer has to carry the
/// exclusion for the address.
///
/// `localhost` is used so the test needs no network: it resolves to 127.0.0.1 on
/// every machine this runs on.
#[test]
fn a_server_given_as_a_name_keeps_its_address_out_of_the_tunnel() {
    let mut named = server();
    named.address = "localhost".to_string();
    named.sni = String::new();
    let (pinned, note) = vpn::pin_dial(&named).expect("a name that resolves");
    assert_eq!(pinned.address, "127.0.0.1", "the address is the resolved one: {note}");
    assert_eq!(
        pinned.sni, "localhost",
        "the name stays as the TLS name, or the certificate is checked against an IP"
    );
    let cfg = vpn::build_config(&pinned, &Resolver::Automatic, false, false).expect("builds");
    let excluded = cfg["inbounds"][0]["route_exclude_address"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let list: Vec<String> = excluded.iter().filter_map(|v| v.as_str().map(|x| x.to_string())).collect();
    assert_eq!(list, vec!["127.0.0.1/32".to_string()], "the server is kept out of the tunnel: {cfg:#}");
    assert_eq!(
        cfg["outbounds"][0]["server"],
        serde_json::json!("127.0.0.1"),
        "and the outbound dials the address, not the name"
    );
}

/// A name that resolves to nothing is a failure the caller can refuse on, and
/// the line it gets names the name.
#[test]
fn a_name_that_does_not_resolve_reports_why() {
    let mut named = server();
    named.address = "this-name-does-not-exist.invalid".to_string();
    let err = vpn::pin_dial(&named).expect_err("it has to fail");
    assert!(
        err.contains("this-name-does-not-exist.invalid"),
        "the reason names the name he typed: {err}"
    );
    let pinned = vpn::pin_dial_within(&named, std::time::Duration::from_secs(5));
    assert!(pinned.why.is_some(), "and the capped version reports the failure");
    assert!(pinned.note.contains("warning:"), "with a line for the log: {}", pinned.note);
}
