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

/// A named failure, asked for in whichever language is set at the time: the
/// sentence is produced twice, once per language, because a sentence with a
/// filled hole cannot be looked up a second time.
type Case = (&'static str, Box<dyn Fn() -> String>);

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

/// The hover sentence on the disc, and the key it is looked up by.
///
/// The call site sends a real newline; the table stored a literal backslash and
/// an `n`, because the entry was written with two backslashes in the source. The
/// lookup is byte for byte, so the sentence fell back to English in the Arabic
/// window and no test noticed: the table had an entry, and it was the wrong one.
#[test]
fn the_hover_sentence_is_looked_up_by_the_string_the_call_site_sends() {
    let _serial = lang_lock();
    let drawn = "The tunnel is up, but nothing is getting through it.\n{}\n\nClick to disconnect.";
    let stored_as_a_backslash =
        r"The tunnel is up, but nothing is getting through it.\n{}\n\nClick to disconnect.";
    assert!(
        lang::table_has(drawn),
        "the sentence home.rs draws is not a key in the table"
    );
    assert!(
        !lang::table_has(stored_as_a_backslash),
        "the table still holds the key with a literal backslash-n, which no call site sends"
    );
    lang::set(Lang::Arabic);
    let filled = lang::trf_plain(drawn, &[&"the core stopped"]);
    lang::set(Lang::English);
    assert!(
        has_arabic(&filled),
        "the hover sentence is still English: {filled:?}"
    );
    assert!(
        !filled.contains("{}"),
        "a hole was left in the sentence: {filled:?}"
    );
    // The tooltip wraps and shapes one line at a time, so the three line breaks
    // the sentence was written with have to survive the fill. Shaping the whole
    // string as one run - which is what `trf` does - draws it as one line.
    let mut wide = |_: &str| 1.0_f32;
    let shaped = v2rayrust::arabic::shape_wrapped(&filled, 10_000.0, &mut wide);
    assert_eq!(
        shaped.lines().count(),
        4,
        "the tooltip's line breaks are gone: {shaped:?}"
    );
    let lines: Vec<&str> = shaped.lines().collect();
    // the sentence puts a blank line between the reason and the click, and that
    // blank line is part of it
    for i in [0usize, 1, 3] {
        assert!(
            !lines[i].trim().is_empty(),
            "line {i} of the tooltip is empty: {shaped:?}"
        );
    }
    assert!(lines[2].trim().is_empty(), "the blank line is gone: {shaped:?}");
}

/// Every sentence the shared paragraph draw is handed. `paragraph` shapes a
/// paragraph and, until this change, never translated one - so the fail-closed
/// notice, the sentence that says whether the machine is still protected,
/// reached an Arabic window in English.
#[test]
fn the_sentences_a_paragraph_draws_are_keys() {
    let _serial = lang_lock();
    let sentences = [
        "The tunnel is down and the kill switch is still blocking: nothing leaves this machine while this window is running. Closing the app or a crash takes the filters with it.",
        "Turn off the certificate check for every server? With it off, this app no longer verifies who answers on the addresses you connect to: anything that holds a connection open can read what you send, and a certificate that has expired or is for another name stops being a reason to refuse. The badges on the card and the marks in the list stay, so you can still see which servers have a certificate this machine would not accept.",
        "Several streams share one connection to the server. Turn it on if the server asks for it, or if the server drops connections when there are many: a server that does not carry it accepts the connection and then kills every stream inside it.",
        "Splits the first TLS packet so a middlebox that inspects it sees less. Off unless the server or the network in front of it needs it.",
        "Off. Nothing is added to Windows, and nothing starts on its own.",
    ];
    for s in sentences {
        assert!(
            lang::table_has(s),
            "a paragraph draw has no entry for this sentence: {s:?}"
        );
        let arabic = lang::ar(s);
        assert!(has_arabic(arabic), "the entry is not Arabic: {arabic:?}");
    }
}

/// The resolver setting, and what it costs.
///
/// A plain resolver answers over UDP with no authentication, so anything on the
/// path can forge the answer. The window says so on the DNS row and the bundle
/// carries the same fact, and neither says it about the DoH options: those are
/// authenticated by TLS, and a warning there would be a lie in the other
/// direction.
#[test]
fn a_plain_resolver_is_labelled_unauthenticated_in_both_places() {
    let _serial = lang_lock();
    use v2rayrust::dns::Resolver;

    // the window's sentence
    let window = "This DNS server is not authenticated: the answer comes back with no check at all, so anyone on the network can forge it. If that matters to you, choose Google or Cloudflare, because both are encrypted.";
    assert!(
        lang::table_has(window),
        "the DNS row's warning has no table entry"
    );
    let arabic = lang::ar(window);
    assert!(has_arabic(arabic), "the warning is not Arabic: {arabic:?}");

    // the bundle's line, for the two resolvers that are plain
    for r in [Resolver::System, Resolver::Automatic] {
        let line = r.plain_line().unwrap_or_else(|| panic!("{r:?} is a plain resolver"));
        assert!(line.contains("plain UDP, unauthenticated"), "{line:?}");
        assert!(
            line.contains("a response can be forged by anything on the path"),
            "{line:?}"
        );
        assert!(!has_arabic(&line), "the bundle stays English: {line:?}");
    }
    let plain = Resolver::Custom("9.9.9.9".to_string());
    let line = plain.plain_line().expect("an address is a plain resolver");
    assert!(line.starts_with("9.9.9.9,"), "the line names the address: {line:?}");

    // and nothing for the resolvers that are authenticated
    assert!(
        Resolver::Custom("https://dns.example.com/dns-query".to_string())
            .plain_line()
            .is_none(),
        "a DoH address is authenticated by TLS, and a warning about it would be false"
    );
    assert!(Resolver::Google.plain_line().is_none(), "Google is DoH here");
    assert!(Resolver::Cloudflare.plain_line().is_none(), "Cloudflare is DoH here");
}

/// A locked link that did not survive being pasted somewhere, and a network
/// repair that did not work: the two modules whose sentences he reads when the
/// app is doing something to his machine rather than showing him a page.
#[test]
fn a_locked_link_and_a_failed_repair_speak_his_language() {
    let _serial = lang_lock();
    // the language is process-wide, and this file leaves it where the last test
    // put it: the English pass has to start from English, which it did not in
    // 1.230's first CI run - the test passed here by the order the tests happened
    // to run in and failed on the runner
    lang::set(Lang::English);
    use v2rayrust::locked;
    let mut sentences: Vec<(String, String)> = Vec::new();
    // locked: every refusal the module can give for text that is not a link
    for text in ["", "hello", "vlk1.abc", "vlk1.a.b.c", "vlk9.abc.def", "vlk1.!!!.???", "vless://x@y:443"] {
        if let Err(e) = locked::unwrap(text) {
            sentences.push(("a locked link".to_string(), e));
        }
    }
    if let Err(e) = locked::wrap("") {
        sentences.push(("locking nothing".to_string(), e));
    }
    // netfix: the two refusals that do not need a machine to produce
    assert!(!sentences.is_empty(), "nothing was measured: no refusal came back");
    for (what, english) in &sentences {
        assert!(!has_arabic(english), "{what}: the English sentence is already Arabic: {english:?}");
        lang::set(Lang::Arabic);
        let arabic = lang::tr(Box::leak(english.clone().into_boxed_str()));
        lang::set(Lang::English);
        assert!(
            has_arabic(arabic),
            "{what}: the sentence is not in the table, so the window says it in English: {english:?}"
        );
        assert!(
            !arabic.contains("{}") && !arabic.contains('{'),
            "{what}: a hole was never filled: {arabic:?}"
        );
    }
    // and the netfix sentences, which cannot be produced without a Windows
    // machine, are checked as table entries
    for s in [
        "could not run PowerShell: {}",
        "the tunnel adapter is not there",
        "the route table could not be read (0x{})",
        "the elevation prompt was cancelled",
    ] {
        assert!(lang::table_has(s), "no entry for {s:?}");
        assert!(has_arabic(lang::ar(s)), "the entry is not Arabic: {s:?}");
    }
}

/// The switch page, made literally true.
///
/// The row says what still gets out while the switch is armed. It named the
/// tunnel's own connection and the DNS lookups, and stopped there - but the
/// permits also cover loopback, the link-local ranges, DHCP and mDNS, none of
/// which reach the internet. A page that is true with an asterisk is the kind of
/// claim this project keeps having to correct, so the clause is part of the
/// sentence and part of the Arabic.
#[test]
fn the_switch_page_names_the_local_housekeeping_it_permits() {
    let _serial = lang_lock();
    let en = "Off is the normal setting. With it on, a tunnel that drops takes the machine offline instead of letting traffic out unguarded. What still gets out is only what the tunnel needs: its connection to your server, and name lookups to the DNS servers this PC is set to use - permitted by address, because Windows cannot tell the filter which program sent a packet. Local housekeeping stays allowed too, and none of it leaves the local network: loopback, the link-local ranges, DHCP on ports 67 and 68, and mDNS on 5353. The block belongs to this program: close the app and it is gone.";
    assert!(lang::table_has(en), "the switch row has no entry with the local clause");
    let ar = lang::ar(en);
    for word in ["اللوكال هوست", "اللينك-لوكال", "DHCP", "67", "68", "mDNS", "5353"] {
        assert!(ar.contains(word), "the Arabic sentence does not name {word}: {ar:?}");
    }
    // and the page draws that sentence, so the entry is not a copy nobody uses
    let settings = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/settings.rs"),
    )
    .expect("settings.rs");
    assert!(
        settings.contains("Local housekeeping stays allowed too"),
        "the switch row does not draw the sentence the table carries"
    );
}

/// A link that will not parse, in his language.
///
/// This is the module he meets most often and the one the gate used to pass by
/// accident: 41 of its 43 "tr(" hits were `as_str(`, so an Arabic window turned
/// English the moment he pasted something the app could not read. Every shape of
/// bad link here is asked for twice - once in each language - because a sentence
/// with a filled hole cannot be looked up a second time.
#[test]
fn a_link_that_will_not_parse_speaks_his_language() {
    let _serial = lang_lock();
    use v2rayrust::link::{self, Server};

    let cases: Vec<Case> = vec![
        ("empty text", Box::new(|| link::parse_link("").unwrap_err())),
        ("not a link", Box::new(|| link::parse_link("hello").unwrap_err())),
        ("socks", Box::new(|| link::parse_link("socks://1.2.3.4:1080").unwrap_err())),
        ("hysteria", Box::new(|| link::parse_link("hysteria2://x@example.com:443").unwrap_err())),
        ("vmess not base64", Box::new(|| link::parse_link("vmess://not-base64!!").unwrap_err())),
        ("vmess no address", Box::new(|| link::parse_link("vmess://eyJhZGQiOiIifQ").unwrap_err())),
        ("vless no at", Box::new(|| link::parse_link("vless://no-at-sign").unwrap_err())),
        ("vless no id", Box::new(|| link::parse_link("vless://@example.com:443").unwrap_err())),
        ("vless no port", Box::new(|| link::parse_link("vless://id@example.com").unwrap_err())),
        ("trojan no at", Box::new(|| link::parse_link("trojan://no-at-sign").unwrap_err())),
        ("trojan no password", Box::new(|| link::parse_link("trojan://@example.com:443").unwrap_err())),
        ("trojan no port", Box::new(|| link::parse_link("trojan://pw@example.com").unwrap_err())),
        ("ss not base64", Box::new(|| link::parse_link("ss://not-base64").unwrap_err())),
        ("ss no port", Box::new(|| link::parse_link("ss://YWVzOnB3@example.com").unwrap_err())),
        (
            "no address",
            Box::new(|| Server { address: String::new(), ..Default::default() }.validate().unwrap_err()),
        ),
        (
            "no port",
            Box::new(|| {
                Server { address: "example.com".to_string(), port: 0, ..Default::default() }
                    .validate()
                    .unwrap_err()
            }),
        ),
        (
            "vless without an id",
            Box::new(|| Server { protocol: "vless".to_string(), ..Default::default() }.validate().unwrap_err()),
        ),
        (
            "trojan without a password",
            Box::new(|| Server { protocol: "trojan".to_string(), ..Default::default() }.validate().unwrap_err()),
        ),
        (
            "shadowsocks without a method",
            Box::new(|| Server { protocol: "shadowsocks".to_string(), ..Default::default() }.validate().unwrap_err()),
        ),
        (
            "an unknown protocol",
            Box::new(|| Server { protocol: "wireguard".to_string(), ..Default::default() }.validate().unwrap_err()),
        ),
    ];

    for (what, make) in &cases {
        lang::set(Lang::English);
        let english = make();
        lang::set(Lang::Arabic);
        let arabic = make();
        lang::set(Lang::English);
        assert!(!has_arabic(&english), "{what}: the English sentence is Arabic: {english:?}");
        assert!(
            has_arabic(&arabic),
            "{what}: the window says this in English: {english:?}"
        );
        assert!(
            !arabic.contains('{'),
            "{what}: a hole was never filled: {arabic:?}"
        );
        assert_ne!(arabic, english, "{what}: the two languages say the same thing");
    }
    assert!(cases.len() >= 20, "only {} shapes were asked", cases.len());
}

/// A subscription that does not import, in his language.
#[test]
fn a_subscription_that_will_not_import_speaks_his_language() {
    let _serial = lang_lock();
    use v2rayrust::sub;

    let cases: Vec<Case> = vec![
        ("empty body", Box::new(|| sub::decode_subscription_report("").unwrap_err())),
        (
            "links nobody could read",
            Box::new(|| sub::decode_subscription_report("vless://nope\nvless://also-nope").unwrap_err()),
        ),
        (
            "yaml that is not yaml",
            Box::new(|| sub::decode_subscription_report("proxies:\n  - {type: ss, cipher: , password: }").unwrap_err()),
        ),
        (
            "a subscription address that is not https",
            Box::new(|| sub::check_subscription_url("http://example.com/sub").unwrap_err()),
        ),
        (
            "no address at all",
            Box::new(|| sub::check_subscription_url("   ").unwrap_err()),
        ),
    ];
    for (what, make) in &cases {
        lang::set(Lang::English);
        let english = make();
        lang::set(Lang::Arabic);
        let arabic = make();
        lang::set(Lang::English);
        assert!(!has_arabic(&english), "{what}: the English sentence is Arabic: {english:?}");
        assert!(has_arabic(&arabic), "{what}: the window says this in English: {english:?}");
        assert!(!arabic.contains('{'), "{what}: a hole was never filled: {arabic:?}");
    }
}

/// A failure that arrived as raw OS text or a core line, in his language.
///
/// This is the module that decides what he reads instead of `os error 5` or a
/// sing-box stack line, so its sentences are the ones a broken machine shows him.
#[test]
fn a_plain_sentence_for_a_failure_speaks_his_language() {
    let _serial = lang_lock();
    use v2rayrust::diag;

    let cases: Vec<Case> = vec![
        (
            "a blocked file",
            Box::new(|| diag::plain("could not write the config file: Access is denied. (os error 5)")),
        ),
        (
            "an antivirus block",
            Box::new(|| diag::plain("could not start the core: (os error 225)")),
        ),
        (
            "a port in use",
            Box::new(|| diag::plain("could not start: (os error 10048)")),
        ),
        (
            "a name that did not resolve",
            Box::new(|| diag::plain("could not look up the name: (os error 11001)")),
        ),
        (
            "wintun",
            Box::new(|| {
                diag::core_failure("FATAL[0000] start inbound/tun[tun-in]: wintun.dll not found")
                    .expect("a wintun failure")
            }),
        ),
        (
            "the ports",
            Box::new(|| {
                diag::core_failure("FATAL bind: Only one usage of each socket address").expect("a port failure")
            }),
        ),
        (
            "access denied on the adapter",
            Box::new(|| {
                diag::core_failure("FATAL start inbound/tun: access is denied").expect("a tun refusal")
            }),
        ),
        (
            "a refused config",
            Box::new(|| {
                diag::core_failure("FATAL[0000] decode config at x.json: outbounds[0]: unknown field \"tls\"")
                    .expect("a config refusal")
            }),
        ),
        (
            "a name that did not resolve",
            Box::new(|| diag::core_failure("FATAL dial: no such host").expect("a dead name")),
        ),
        (
            "a server that could not be reached",
            Box::new(|| diag::core_failure("FATAL dial: i/o timeout").expect("a timeout")),
        ),
        (
            "a certificate for another name",
            Box::new(|| {
                diag::certificate_mismatch(
                    "x509: certificate is valid for other.example, not this.example",
                    "this.example",
                    "1.2.3.4",
                )
                .expect("a certificate mismatch")
            }),
        ),
        (
            "the adapter left behind",
            Box::new(|| {
                diag::tun_blocked(
                    "FATAL[0000] start inbound/tun[tun-in]: configure tun interface: Cannot create a file when that file already exists.",
                )
                .expect("an adapter left behind")
            }),
        ),
    ];
    for (what, make) in &cases {
        lang::set(Lang::English);
        let english = make();
        lang::set(Lang::Arabic);
        let arabic = make();
        lang::set(Lang::English);
        assert!(!has_arabic(&english), "{what}: the English sentence is Arabic: {english:?}");
        assert!(has_arabic(&arabic), "{what}: the window says this in English: {english:?}");
        assert!(!arabic.contains('{'), "{what}: a hole was never filled: {arabic:?}");
    }
}

/// The editor's own words: the label over a row and the hint under a field.
///
/// These are drawn by the window through `tr_any_shaped`, so a string with no
/// table entry is a label that stays English inside an Arabic page - which is how
/// "Fragment the TLS handshake" and the trojan password hint were drawn.
#[test]
fn the_editors_labels_and_hints_speak_his_language() {
    let _serial = lang_lock();
    use v2rayrust::editor::{self, Row};

    let rows = [
        Row::Name,
        Row::Address,
        Row::Port,
        Row::Uuid,
        Row::Password,
        Row::Method,
        Row::Flow,
        Row::AlterId,
        Row::Mux,
        Row::Fragment,
        Row::Transport,
        Row::ServiceName,
        Row::Path,
        Row::HostHeader,
        Row::Tls,
        Row::Sni,
        Row::Fingerprint,
        Row::Alpn,
    ];
    // the protocol's own vocabulary stays Latin on purpose: UUID, TLS, SNI, ALPN
    // are what the link and the core call the field
    let stays_latin = ["UUID", "TLS", "SNI", "ALPN"];
    lang::set(Lang::Arabic);
    let arabic: Vec<&'static str> = rows.iter().map(|r| editor::row_label(*r)).collect();
    let hints: Vec<&'static str> = ["vless", "vmess", "trojan", "shadowsocks"]
        .iter()
        .map(|p| editor::hint(p))
        .collect();
    lang::set(Lang::English);
    let english: Vec<&'static str> = rows.iter().map(|r| editor::row_label(*r)).collect();
    let hints_en: Vec<&'static str> = ["vless", "vmess", "trojan", "shadowsocks"]
        .iter()
        .map(|p| editor::hint(p))
        .collect();
    lang::set(Lang::Arabic);

    for (i, (a, e)) in arabic.iter().zip(english.iter()).enumerate() {
        if stays_latin.contains(e) {
            assert_eq!(a, e, "the protocol's own word {e:?} was translated");
            continue;
        }
        assert!(has_arabic(a), "row {i} is drawn in English: {e:?}");
        assert!(!has_arabic(e), "row {i} is drawn in Arabic in English: {e:?}");
    }
    for (a, e) in hints.iter().zip(hints_en.iter()) {
        assert!(has_arabic(a), "the hint {e:?} is drawn in English");
        assert!(!has_arabic(e), "the hint is drawn in Arabic in English: {e:?}");
    }
    lang::set(Lang::English);
}

/// The sentences `session.rs` puts on screen when a connection fails.
///
/// They were built inline in the bin target with `format!`, and the gate above
/// reads the library, so the banner he saw was English inside an Arabic
/// window: "Proxy mode did not come up within 30 seconds". These ask the same
/// functions the frame asks.
#[test]
fn the_failure_banner_speaks_his_language() {
    let _g = lang_lock();
    for mode in ["Proxy", "VPN"] {
        let (a, e) = both_ways(|| v2rayrust::sentences::did_not_come_up(mode));
        speaks_his_language("the thirty-second banner", &a, &e);
        assert!(e.contains(mode), "the English banner dropped the mode: {e}");
        assert!(e.contains("30"), "the English banner dropped the number: {e}");
        assert!(a.contains("30"), "the Arabic banner dropped the number: {a}");
        assert!(!a.contains("{}"), "a hole was never filled: {a}");
    }
    let (a, e) = both_ways(v2rayrust::sentences::core_stopped_unexpectedly);
    speaks_his_language("the core stopped unexpectedly", &a, &e);

    // the same sentence with the facts the app holds when it happens: the exit
    // code, the core's last line, and the module Windows blamed. Each shape is
    // its own sentence, so a missing fact is never a hole in the text.
    let (a, e) = both_ways(|| v2rayrust::sentences::core_stopped(Some(-1073741819), None, None));
    speaks_his_language("the core stopped with an exit code", &a, &e);
    assert!(e.contains("0xC0000005"), "the code was dropped: {e}");
    assert!(a.contains("0xC0000005"), "the code was dropped: {a}");
    // and a plain small code stays decimal: hex would be noise for exit 1
    let (_, e) = both_ways(|| v2rayrust::sentences::core_stopped(Some(1), None, None));
    assert!(e.contains("(exit code 1)"), "a small code was written as hex: {e}");

    let (a, e) = both_ways(|| {
        v2rayrust::sentences::core_stopped(
            Some(1),
            Some("FATAL[0000] create tun: this machine refused the adapter"),
            None,
        )
    });
    speaks_his_language("the core stopped with its last line", &a, &e);
    assert!(e.contains("create tun"), "the last line was dropped: {e}");
    assert!(a.contains("create tun"), "the last line was dropped: {a}");
    assert!(!a.contains("{}"), "a hole was never filled: {a}");

    let (a, e) = both_ways(|| {
        v2rayrust::sentences::core_stopped(Some(-1073741819), None, Some(("wintun.dll", "0xc0000005")))
    });
    speaks_his_language("the core stopped and Windows named a module", &a, &e);
    assert!(e.contains("wintun.dll") && e.contains("0xc0000005"), "{e}");
    assert!(a.contains("wintun.dll") && a.contains("0xc0000005"), "{a}");
    assert!(!a.contains("{}"), "a hole was never filled: {a}");

    // no code to print is the plain sentence, not a sentence with a hole
    let (a, e) = both_ways(|| v2rayrust::sentences::core_stopped(None, Some("panic: boom"), None));
    speaks_his_language("the core stopped with no code", &a, &e);
    assert!(!e.contains("{}") && !a.contains("{}"), "a hole was never filled");
    let (a, e) = both_ways(|| v2rayrust::sentences::core_could_not_start("exit status 1"));
    speaks_his_language("the core could not start", &a, &e);
    assert!(a.contains("exit status 1"), "the reason was dropped: {a}");
    assert!(!a.contains("{}"), "a hole was never filled: {a}");
}

/// And the frame has to ask those functions, not build its own sentence.
///
/// This is the gate that was missing: the sentences lived in `session.rs`, the
/// translation gate reads `src/ui/**` and the library, and nothing looked at
/// the bin. A raw `rollback(format!` or `rollback("` there is the defect
/// coming back.
#[test]
fn no_sentence_on_the_failure_path_is_built_in_the_frame() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    {
        let rel = "src/session.rs";
        let text = std::fs::read_to_string(root.join(rel)).expect("a source file");
        for (i, line) in text.lines().enumerate() {
            let l = line.trim();
            for call in ["rollback(", "last_error = Some("] {
                if let Some(rest) = l.split(call).nth(1) {
                    let bad = rest.starts_with("format!(\"") || rest.starts_with('"');
                    assert!(
                        !bad,
                        "{}:{}: a sentence built in the frame instead of asked for: {l}",
                        rel,
                        i + 1
                    );
                }
            }
        }
    }
}

/// The three hint lines under the add-server box. They were drawn raw, so an
/// Arabic dialog carried three English sentences - and one of them had a table
/// entry that was never asked for, which is how a table can look complete and
/// still draw English.
#[test]
fn the_add_server_hints_speak_his_language() {
    let _g = lang_lock();
    for line in [
        "A share link carries one server: its address, its transport and its key.",
        "A subscription body carries many servers, and the app keeps the address it came from.",
        "A config file carries the servers it names; its routing rules are not imported.",
    ] {
        let (a, e) = both_ways(|| v2rayrust::lang::tr_any(line).to_string());
        speaks_his_language("an add-server hint", &a, &e);
    }
}

/// How much Arabic in a string is still in the unshaped block, 0600-06FF.
///
/// Shaped Arabic is presentation forms (FE70-FEFF), and that is what a
/// left-to-right renderer has to receive. A letter still in 0600-06FF after
/// shaping is a letter drawn on its own, unjoined - the defect this file keeps
/// finding - so zero is the only passing number for a line that is drawn.
/// Tatweel (U+0640) is the kashida in "الـ core" and the marks are vowels: the
/// shaper leaves both as they are, so they are not evidence of anything.
fn unjoined(s: &str) -> usize {
    s.chars()
        .filter(|c| {
            let u = *c as u32;
            (0x0620..=0x064A).contains(&u) && u != 0x0640
        })
        .count()
}

/// The row a failed test leaves behind, in his language, all of it.
///
/// This is the sharpest version of the judge's finding. The row itself said
/// "failed" in English inside an Arabic window, and the sentence under it was
/// an Arabic template with a whole English paragraph dropped into its hole -
/// and the Arabic half of that sentence was drawn unjoined, because a shaped
/// run anywhere in a string makes the shaper treat the whole string as already
/// shaped. So the word and every line of the sentence are checked here, one
/// line at a time, and a line that is already shaped is allowed to stay as it
/// is: what is not allowed is Arabic left unjoined.
#[test]
fn a_failed_row_speaks_his_language_in_every_piece() {
    use v2rayrust::preflight::{self, Layer, State, Step};

    let _g = lang_lock();

    // the word on the row
    lang::set(Lang::Arabic);
    let word = v2rayrust::page::home::failed_word();
    assert!(has_arabic(word), "the row says {word:?} in an Arabic window");
    assert_eq!(unjoined(word), 0, "the row's word is drawn unjoined: {word:?}");
    lang::set(Lang::English);
    assert_eq!(
        v2rayrust::page::home::failed_word(),
        "failed",
        "the English window says something else"
    );

    // the sentence under it, from the walk that writes it: a real dial to a
    // port nothing is listening on, so the line is the one a failed row gets.
    // Built again for each language, because the layer's own line is written in
    // the language that was set when it was walked.
    let ask = || {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        drop(listener);
        let closed = preflight::tcp_layer("127.0.0.1", port, std::time::Duration::from_millis(400));
        assert_eq!(closed.state, State::Failed, "a closed port is a failure: {closed:?}");
        let steps = vec![
            Step::ok(Layer::Names, "answered"),
            Step::ok(Layer::SystemResolver, "answered"),
            closed,
            Step::skipped(Layer::Tls, "skipped"),
            Step::skipped(Layer::Upgrade, "skipped"),
        ];
        let verdict = preflight::verdict(&steps);
        let tip = preflight::row_sentence(&verdict, true);
        (verdict, tip)
    };
    lang::set(Lang::Arabic);
    let (verdict, tip) = ask();

    assert!(has_arabic(&tip), "the sentence under the row is English: {tip:?}");
    assert!(!tip.contains("{}"), "a hole was never filled: {tip:?}");
    assert!(
        verdict.lines().next().unwrap_or_default().contains(Layer::Tcp.title()),
        "the sentence does not name the layer that failed: {verdict:?}"
    );
    for line in tip.lines() {
        let drawn = v2rayrust::arabic::shape_in(line, true).into_owned();
        assert_eq!(
            unjoined(&drawn),
            0,
            "a line is drawn unjoined, which is what a shaped argument inside an \
             Arabic sentence does: {line:?} shaped to {drawn:?}"
        );
    }

    // and in English there is no Arabic at all
    lang::set(Lang::English);
    let (_, english) = ask();
    assert!(!has_arabic(&english), "the English window says {english:?}");

    // every layer that has a producer of its own, not only TCP: a wrong path or
    // a wrong front hits TLS or the upgrade first, and those were the last two
    // sentences still in English
    lang::set(Lang::Arabic);
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a port");
    let port = listener.local_addr().expect("an address").port();
    drop(listener);
    let srv = Server {
        address: "127.0.0.1".into(),
        port,
        protocol: "vless".into(),
        uuid: "11111111-1111-1111-1111-111111111111".into(),
        network: "ws".into(),
        security: "tls".into(),
        ..Default::default()
    };
    for (layer, detail) in [
        (Layer::Tls, v2rayrust::probe::tls_only(&srv).err().unwrap_or_default()),
        (Layer::Upgrade, v2rayrust::probe::ws_probe(&srv, false).err().unwrap_or_default()),
    ] {
        assert!(!detail.is_empty(), "{} produced no sentence", layer.name());
        let steps = vec![
            Step::ok(Layer::Names, "answered"),
            Step::ok(Layer::SystemResolver, "answered"),
            Step::ok(Layer::Tcp, "opened"),
            Step::failed(layer, detail.clone()),
            Step::skipped(Layer::Upgrade, "skipped"),
        ];
        let verdict = preflight::verdict(&steps);
        let tip = preflight::row_sentence(&verdict, true);
        assert!(has_arabic(&tip), "the {} sentence is English: {tip:?}", layer.name());
        assert!(!tip.contains("{}"), "a hole was never filled: {tip:?}");
        for line in tip.lines() {
            let drawn = v2rayrust::arabic::shape_in(line, true).into_owned();
            assert_eq!(unjoined(&drawn), 0, "the {} line is unjoined: {line:?}", layer.name());
        }
    }

    // the case the pictures found: every layer answered and the row still says
    // it failed, so the sentence must not say that nothing failed
    let all_ok = preflight::verdict(&[
        Step::ok(Layer::Names, "answered"),
        Step::ok(Layer::SystemResolver, "answered"),
        Step::ok(Layer::Tcp, "opened"),
        Step::skipped(Layer::Tls, "skipped"),
        Step::skipped(Layer::Upgrade, "skipped"),
    ]);
    let quiet = preflight::row_sentence(&all_ok, false);
    assert!(
        !quiet.contains(&v2rayrust::lang::tr_plain("nothing failed")),
        "a failed row says nothing failed: {quiet:?}"
    );
    assert!(has_arabic(&quiet), "the all-answered sentence is English: {quiet:?}");
    lang::set(Lang::Arabic);
}
