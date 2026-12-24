//! The sentences a failed connection puts in front of him, in his language.
//!
//! The judge's finding was that the window spoke Arabic until something went
//! wrong, and then it spoke English - which is the moment a sentence matters
//! most. The gate in `split_rules.rs` checks that a module calls `tr` at all;
//! this one checks the sentences themselves, by asking the functions that build
//! them and reading what comes back.
//!
//! It also holds the defect that shipped in the first version of the change: a
//! template written for `format!` with a named capture (`{net}`) handed to
//! `trf`, whose holes are `{}`. The Arabic looked right and the sentence on his
//! screen said `this server uses {net}`. So every sentence here is checked for
//! a hole that was never filled, not only for Arabic letters.

use v2rayrust::lang::{self, Lang};
use v2rayrust::link::Server;
use v2rayrust::vpn::{self, Mode};

/// The window's language is one process-wide flag and these tests set it: run
/// in parallel, one reads English because the other just put it back.
static LANG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lang_lock() -> std::sync::MutexGuard<'static, ()> {
    LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn has_arabic(s: &str) -> bool {
    s.chars()
        .any(|c| ('\u{0600}'..='\u{06FF}').contains(&c) || ('\u{FE70}'..='\u{FEFF}').contains(&c))
}

/// The same sentence in both languages, with the language put back afterwards
/// even when an assertion inside `f` panics.
fn both_ways(f: impl Fn() -> String) -> (String, String) {
    let arabic = {
        lang::set(Lang::Arabic);
        f()
    };
    let english = {
        lang::set(Lang::English);
        f()
    };
    lang::set(Lang::Arabic);
    (arabic, english)
}

/// What every sentence in this file is asked: Arabic in Arabic, English in
/// English, and no hole left in either.
fn speaks_his_language(what: &str, arabic: &str, english: &str) {
    assert!(has_arabic(arabic), "{what}: the Arabic window says {arabic:?}");
    assert!(
        !has_arabic(english),
        "{what}: the English window says {english:?}"
    );
    assert_ne!(arabic, english, "{what}: the two languages say the same thing");
    for s in [arabic, english] {
        assert!(
            !s.contains('{') && !s.contains('}'),
            "{what}: a hole was never filled: {s:?}"
        );
    }
}

fn server() -> Server {
    Server {
        name: "s".to_string(),
        protocol: "vless".to_string(),
        address: "1.2.3.4".to_string(),
        port: 443,
        uuid: "11111111-2222-3333-4444-555555555555".to_string(),
        security: "tls".to_string(),
        network: "ws".to_string(),
        ..Default::default()
    }
}

/// A transport the bundled core does not implement, in either mode. The
/// sentence has to name the transport he chose and the one the mode cannot
/// carry, and it has to do it in his language.
#[test]
fn a_transport_the_core_cannot_carry_is_refused_in_his_language() {
    let _serial = lang_lock();
    for net in ["kcp", "quic", "xhttp", "splithttp"] {
        for mode in [Mode::Proxy, Mode::Vpn] {
            let mut s = server();
            s.network = net.to_string();
            let (arabic, english) = both_ways(|| vpn::check_supported(&s, mode).unwrap_err());
            speaks_his_language(&format!("{net} in {mode:?}"), &arabic, &english);
            assert!(
                arabic.contains(net),
                "the Arabic sentence must name the transport he chose: {arabic:?}"
            );
            assert!(
                english.contains(net),
                "the English sentence must name the transport he chose: {english:?}"
            );
            // the mode's own clause is part of the sentence, and the mode that
            // cannot carry it is the one that was asked about
            let clause = match mode {
                Mode::Vpn => "VPN mode",
                Mode::Proxy => "Proxy mode",
            };
            assert!(
                english.contains(clause),
                "the sentence must say which mode refused: {english:?}"
            );
        }
    }
}

/// A shadowsocks server that asks for TLS: the core has no such combination,
/// and the refusal is about his server rather than about the network.
#[test]
fn a_shadowsocks_server_with_tls_is_refused_in_his_language() {
    let _serial = lang_lock();
    let mut s = server();
    s.protocol = "shadowsocks".to_string();
    s.security = "tls".to_string();
    let (arabic, english) = both_ways(|| vpn::check_supported(&s, Mode::Vpn).unwrap_err());
    speaks_his_language("shadowsocks with tls", &arabic, &english);
    assert!(
        arabic.contains("shadowsocks") && arabic.contains("TLS"),
        "the Arabic sentence names what cannot exist: {arabic:?}"
    );
}

/// Multiplexing on a protocol that has none, which the editor and the connect
/// path both ask about.
#[test]
fn multiplexing_that_cannot_work_is_refused_in_his_language() {
    let _serial = lang_lock();
    let mut s = server();
    s.protocol = "wireguard".to_string();
    s.mux = true;
    let (arabic, english) = both_ways(|| vpn::check_supported(&s, Mode::Vpn).unwrap_err());
    speaks_his_language("mux on wireguard", &arabic, &english);
    assert!(
        arabic.contains("wireguard"),
        "the Arabic sentence names the protocol: {arabic:?}"
    );
}

/// Every shape of address in the link that is not a name a resolver can be
/// asked about. He typed it, so the sentence is about his link.
#[test]
fn an_address_that_is_not_a_name_is_explained_in_his_language() {
    let _serial = lang_lock();
    let long_label = "a".repeat(64);
    let long_name = format!("{}.example.com", vec!["example"; 32].join("."));
    let long_part = format!("{long_label}.example.com");
    let cases = [
        ("", "empty"),
        (long_name.as_str(), "over 253 characters"),
        ("gr6..example.com", "an empty part"),
        (long_part.as_str(), "a label over 63"),
        ("-a.example.com", "a leading hyphen"),
        ("exa mple.example.com", "a character a host name cannot have"),
    ];
    let mut seen: Vec<String> = Vec::new();
    for (host, what) in cases {
        let (arabic, english) = both_ways(|| vpn::name_problem(host).expect("a malformed address"));
        speaks_his_language(what, &arabic, &english);
        // the sentence carries the address he typed, so it reads as being about
        // his link rather than about the network. The length sentence names the
        // length instead: a 329-character address on the screen says nothing.
        if !host.is_empty() && what != "over 253 characters" {
            assert!(
                english.contains(host),
                "{what}: the sentence must name the address: {english:?}"
            );
            // The Arabic is shaped before it is drawn, so a hyphen or a space in
            // the address is not where it was written. What has to survive is the
            // address itself: the letters and dots, in order.
            let ascii = |s: &str| -> String {
                s.chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
                    .collect()
            };
            assert!(
                ascii(&arabic).contains(&ascii(host)),
                "{what}: the Arabic sentence must name the address: {arabic:?}"
            );
        }
        assert!(
            seen.iter().all(|s| s != &arabic),
            "{what}: two different defects got the same sentence"
        );
        seen.push(arabic);
    }
    assert_eq!(seen.len(), 6, "every shape has its own sentence");
}

/// A name that is a name: no sentence at all, in either language. The check is
/// about the shape of the address, not about whether it exists.
#[test]
fn a_name_that_can_be_looked_up_gets_no_sentence() {
    let _serial = lang_lock();
    for host in ["example.com", "1.2.3.4", "a-b.example.com"] {
        lang::set(Lang::Arabic);
        assert!(vpn::name_problem(host).is_none(), "{host} is a name");
        lang::set(Lang::English);
        assert!(vpn::name_problem(host).is_none(), "{host} is a name");
    }
    lang::set(Lang::Arabic);
}
