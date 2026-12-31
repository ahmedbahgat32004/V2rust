use v2rayrust::link::{import_config_file, parse_link, Server};
use v2rayrust::vpn::{self, Mode};
use v2rayrust::store::AppState;
use v2rayrust::sub::decode_subscription;

fn b64(s: &str) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine};
    STANDARD.encode(s)
}

#[test]
fn vmess_link_ws_plain() {
    let json = r#"{"v":"2","ps":"test node","add":"example.com","port":"80","id":"11111111-2222-3333-4444-555555555555","aid":"0","scy":"auto","net":"ws","type":"none","host":"cdn.example.com","path":"/ws","tls":"none","sni":null}"#;
    let link = format!("vmess://{}", b64(json));
    let s = parse_link(&link).unwrap();
    assert_eq!(s.protocol, "vmess");
    assert_eq!(s.name, "test node");
    assert_eq!(s.address, "example.com");
    assert_eq!(s.port, 80);
    assert_eq!(s.network, "ws");
    assert_eq!(s.security, "none");
    assert_eq!(s.path, "/ws");
    assert_eq!(s.host, "cdn.example.com");
    assert_eq!(s.uuid, "11111111-2222-3333-4444-555555555555");
}

#[test]
fn vmess_numeric_port_and_aid() {
    let json = r#"{"add":"a.example","port":443,"id":"abc","aid":2,"net":"tcp","tls":"tls","sni":"a.example"}"#;
    let s = parse_link(&format!("vmess://{}", b64(json))).unwrap();
    assert_eq!(s.port, 443);
    assert_eq!(s.alter_id, 2);
    assert_eq!(s.security, "tls");
}

#[test]
fn vless_link_ws_tls() {
    let link = "vless://aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee@1.2.3.4:443?encryption=none&security=tls&sni=front.example.com&type=ws&host=front.example.com&path=%2Fray%3Fed%3D2048&fp=chrome#My%20Node";
    let s = parse_link(link).unwrap();
    assert_eq!(s.protocol, "vless");
    assert_eq!(s.name, "My Node");
    assert_eq!(s.port, 443);
    assert_eq!(s.security, "tls");
    assert_eq!(s.network, "ws");
    assert_eq!(s.path, "/ray");
    // the ?ed=2048 in the link is early data, not part of the path the server
    // matches; it travels in the handshake header instead
    assert_eq!(s.ed, 2048);
    assert_eq!(s.host, "front.example.com");
    assert_eq!(s.sni, "front.example.com");
}

#[test]
fn vless_reality_link() {
    let link = "vless://11111111-1111-1111-1111-111111111111@5.6.7.8:8443?security=reality&sni=www.example.com&fp=chrome&pbk=PUBKEY&sid=ab12&type=tcp&flow=xtls-rprx-vision#R";
    let s = parse_link(link).unwrap();
    assert_eq!(s.security, "reality");
    assert_eq!(s.pbk, "PUBKEY");
    assert_eq!(s.sid, "ab12");
    assert_eq!(s.flow, "xtls-rprx-vision");
    let cfg =
        v2rayrust::vpn::build_config(&s, &v2rayrust::dns::Resolver::Automatic, false, false).unwrap();
    let ob = &cfg["outbounds"][0];
    assert_eq!(ob["type"], "vless");
    assert_eq!(ob["flow"], "xtls-rprx-vision");
    assert_eq!(ob["tls"]["reality"]["public_key"], "PUBKEY");
    assert_eq!(ob["tls"]["reality"]["short_id"], "ab12");
    assert_eq!(ob["tls"]["server_name"], "www.example.com");
}

#[test]
fn trojan_defaults_to_tls() {
    let s = parse_link("trojan://secret@t.example.com:443?sni=t.example.com#T").unwrap();
    assert_eq!(s.protocol, "trojan");
    assert_eq!(s.security, "tls");
    assert_eq!(s.password, "secret");
    let cfg =
        v2rayrust::vpn::build_config(&s, &v2rayrust::dns::Resolver::Automatic, false, false).unwrap();
    let ob = &cfg["outbounds"][0];
    assert_eq!(ob["type"], "trojan");
    assert_eq!(ob["password"], "secret");
    assert_eq!(ob["tls"]["server_name"], "t.example.com");
}

#[test]
fn ss_link_both_shapes() {
    // ss://base64(method:password)@host:port
    let a = format!("ss://{}@s.example.com:8388#A", b64("aes-256-gcm:pw1"));
    let s = parse_link(&a).unwrap();
    assert_eq!(s.protocol, "shadowsocks");
    assert_eq!(s.method, "aes-256-gcm");
    assert_eq!(s.password, "pw1");
    assert_eq!(s.port, 8388);

    // ss://base64(method:password@host:port)
    let b = format!("ss://{}#B", b64("chacha20-ietf-poly1305:pw2@s.example.com:9999"));
    let s2 = parse_link(&b).unwrap();
    assert_eq!(s2.method, "chacha20-ietf-poly1305");
    assert_eq!(s2.password, "pw2");
    assert_eq!(s2.address, "s.example.com");
    assert_eq!(s2.port, 9999);
}

#[test]
fn rejects_junk() {
    assert!(parse_link("http://example.com").is_err());
    assert!(parse_link("vmess://not-base64!!!").is_err());
    assert!(parse_link("vless://no-at-sign:443").is_err());
    assert!(parse_link("hysteria2://x@y:443").is_err());
}

#[test]
fn vmess_config_matches_link() {
    let json = r#"{"add":"example.com","port":"80","id":"11111111-2222-3333-4444-555555555555","aid":"0","net":"ws","path":"/vpn","host":"h.example.com","tls":"none","ps":"n"}"#;
    let s = parse_link(&format!("vmess://{}", b64(json))).unwrap();
    let cfg =
        v2rayrust::vpn::build_config(&s, &v2rayrust::dns::Resolver::Automatic, false, false).unwrap();
    let ob = &cfg["outbounds"][0];
    assert_eq!(ob["type"], "vmess");
    assert_eq!(ob["server"], "example.com");
    assert_eq!(ob["server_port"], 80);
    assert_eq!(ob["uuid"], "11111111-2222-3333-4444-555555555555");
    assert_eq!(ob["transport"]["type"], "ws");
    assert_eq!(ob["transport"]["path"], "/vpn");
    assert_eq!(ob["transport"]["headers"]["Host"], "h.example.com");
    assert!(ob.get("tls").is_none());
    // private destinations stay direct, and nothing here needs geo files
    let rules = cfg["route"]["rules"].as_array().unwrap();
    assert_eq!(rules[0]["ip_is_private"], true);
    let dump = cfg.to_string();
    assert!(!dump.contains("geoip:"), "config must not need geo files");
    assert!(!dump.contains("geosite:"));
}

#[test]
fn config_file_import_takes_the_server_and_leaves_the_rest_behind() {
    let src = r#"{
      "log": {"loglevel": "warning"},
      "inbounds": [{"port": 1080, "protocol": "socks"}],
      "outbounds": [
        {"tag": "my-proxy", "protocol": "vmess", "settings": {"vnext": [{"address": "x.example", "port": 443, "users": [{"id": "u-1", "alterId": 0}]}]},
         "streamSettings": {"network": "ws", "wsSettings": {"path": "/p"}}},
        {"tag": "direct", "protocol": "freedom"}
      ],
      "routing": {"rules": [{"type": "field", "domain": ["example.org"], "outboundTag": "direct"}]}
    }"#;
    let list = import_config_file(src).unwrap();
    assert_eq!(list.len(), 1);
    let s = &list[0];
    assert_eq!(s.name, "my-proxy");
    assert_eq!(s.address, "x.example");
    assert_eq!(s.network, "ws");
    assert_eq!(s.path, "/p");
    // the routing rule and the freedom outbound in that file are not carried:
    // this app builds its own config, and the import says so in the log
    let dump = serde_json::to_string(s).unwrap();
    assert!(!dump.contains("example.org"), "{dump}");
    assert!(!dump.contains("routing"), "{dump}");
}

#[test]
fn subscription_base64_and_plain() {
    let links = "vless://aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee@1.2.3.4:443?security=tls&type=tcp#one\nvmess://".to_string()
        + &b64(r#"{"add":"b.example","port":"8080","id":"id2","net":"tcp","ps":"two"}"#);
    // plain text
    let list = decode_subscription(&links).unwrap();
    assert_eq!(list.len(), 2);
    // base64 wrapped, as most subscriptions send it
    let list2 = decode_subscription(&b64(&links)).unwrap();
    assert_eq!(list2.len(), 2);
    assert_eq!(list2[0].name, "one");
    assert_eq!(list2[1].name, "two");
    // CRLF line endings
    let crlf = links.replace('\n', "\r\n");
    assert_eq!(decode_subscription(&b64(&crlf)).unwrap().len(), 2);
}

#[test]
fn state_round_trip() {
    let dir = std::env::temp_dir().join(format!("v2rayrust-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("servers.json");
    let mut st = AppState::default();
    st.servers.push(Server {
        name: "n".into(),
        protocol: "vmess".into(),
        address: "a".into(),
        port: 1,
        uuid: "u".into(),
        ..Default::default()
    });
    st.socks_port = 20000;
    st.save(&path).unwrap();
    let back = AppState::load(&path);
    assert_eq!(back.servers.len(), 1);
    assert_eq!(back.socks_port, 20000);
    assert!(back.set_system_proxy);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_file_gives_defaults() {
    let st = AppState::load(std::path::Path::new("/nonexistent/whatever/servers.json"));
    assert_eq!(st.servers.len(), 0);
    assert_eq!(st.socks_port, 10808);
    assert_eq!(st.http_port, 10809);
}

#[test]
fn empty_server_is_rejected() {
    let s = Server::default();
    assert!(s.validate().is_err());
    assert!(
        v2rayrust::vpn::build_config(&s, &v2rayrust::dns::Resolver::Automatic, false, false)
            .is_err()
    );
}

fn vless_ws() -> Server {
    parse_link(
        "vless://11111111-2222-3333-4444-555555555555@example.com:443?security=tls&type=ws&path=%2Fws&sni=example.com#one",
    )
    .unwrap()
}

fn resolver() -> v2rayrust::dns::Resolver {
    v2rayrust::dns::Resolver::from_stored("auto")
}

#[test]
fn the_key_moves_with_every_field_that_changes_the_connection() {
    let base = vless_ws();
    let key = base.key();

    // the name is the one thing that must not move it: renaming a server does
    // not change what a request through it does
    let mut renamed = base.clone();
    renamed.name = "another name".into();
    assert_eq!(renamed.key(), key, "a rename must not drop the cached delay");

    let mut sni = base.clone();
    sni.sni = "other.example".into();
    let mut host = base.clone();
    host.host = "cdn.example".into();
    let mut path = base.clone();
    path.path = "/other".into();
    let mut pbk = base.clone();
    pbk.pbk = "KEYKEYKEY".into();
    let mut sid = base.clone();
    sid.sid = "ab12".into();
    let mut flow = base.clone();
    flow.flow = "xtls-rprx-vision".into();
    let mut alpn = base.clone();
    alpn.alpn = "h2".into();
    let mut fp = base.clone();
    fp.fingerprint = "firefox".into();
    let mut ed = base.clone();
    ed.ed = 2048;
    let mut port = base.clone();
    port.port = 8443;
    let mut mux = base.clone();
    mux.mux = true;
    let mut fragment = base.clone();
    fragment.fragment = true;

    for (what, s) in [
        ("sni", sni),
        ("host", host),
        ("path", path),
        ("pbk", pbk),
        ("sid", sid),
        ("flow", flow),
        ("alpn", alpn),
        ("fingerprint", fp),
        ("ed", ed),
        ("port", port),
        ("mux", mux),
        ("fragment", fragment),
    ] {
        assert_ne!(s.key(), key, "a change to {what} must be a different key");
    }
}

#[test]
fn the_config_check_key_follows_the_server_and_the_settings() {
    let srv = vless_ws();
    let base = vpn::config_check_key(&srv, false, false, false, false, 10808, 10809, "auto", true);
    assert_eq!(
        base,
        vpn::config_check_key(&srv, false, false, false, false, 10808, 10809, "auto", true),
        "the same inputs must hit the cache"
    );

    // an edit that only changes the SNI builds a different connection, so the
    // config has to be checked again
    let mut sni = srv.clone();
    sni.sni = "other.example".into();
    assert_ne!(
        vpn::config_check_key(&sni, false, false, false, false, 10808, 10809, "auto", true),
        base
    );
    // and so does every setting that goes into the config
    assert_ne!(
        vpn::config_check_key(&srv, true, false, false, false, 10808, 10809, "auto", true),
        base
    );
    assert_ne!(
        vpn::config_check_key(&srv, false, false, false, true, 10808, 10809, "auto", true),
        base
    );
    assert_ne!(
        vpn::config_check_key(&srv, false, false, false, false, 10808, 10809, "auto", false),
        base,
        "proxy and vpn build different configs"
    );
}

#[test]
fn the_support_check_gives_the_same_answer_in_both_modes() {
    for net in ["tcp", "ws", "grpc", "h2", "http"] {
        for mode in [Mode::Proxy, Mode::Vpn] {
            let mut s = vless_ws();
            s.network = net.into();
            assert!(
                vpn::check_supported(&s, mode).is_ok(),
                "{net} must be carried in {mode:?}"
            );
        }
    }
    for net in ["kcp", "mkcp", "quic", "xhttp", "splithttp"] {
        for mode in [Mode::Proxy, Mode::Vpn] {
            let mut s = vless_ws();
            s.network = net.into();
            let err = vpn::check_supported(&s, mode).unwrap_err();
            assert!(
                err.contains(net),
                "the message must name the transport the user chose: {err}"
            );
        }
    }
    // an empty transport is tcp, which every mode carries
    let mut empty = vless_ws();
    empty.network = String::new();
    assert!(vpn::check_supported(&empty, Mode::Vpn).is_ok());

    // mux is for the protocols whose core implementation carries it
    for proto in ["vless", "vmess", "trojan", "shadowsocks"] {
        let mut s = vless_ws();
        s.protocol = proto.into();
        s.mux = true;
        if proto == "shadowsocks" {
            // a shadowsocks outbound in this core has no TLS settings at all, so
            // the TLS the vless fixture carries would be refused for that reason
            // and this line is about mux
            s.security = "none".into();
        }
        assert!(
            vpn::check_supported(&s, Mode::Proxy).is_ok(),
            "{proto} carries mux"
        );
    }
    for proto in ["socks", "http"] {
        let mut s = vless_ws();
        s.protocol = proto.into();
        s.mux = true;
        assert!(
            vpn::check_supported(&s, Mode::Vpn).is_err(),
            "{proto} has no mux to turn on"
        );
    }
}

#[test]
fn mux_and_fragment_reach_the_config_only_when_they_are_on() {
    let srv = vless_ws();
    let plain = vpn::build_proxy_config(&srv, 10808, 10809, &resolver()).unwrap();
    let dump = serde_json::to_string(&plain).unwrap();
    assert!(!dump.contains("multiplex"), "off must emit nothing: {dump}");
    assert!(!dump.contains("fragment"), "off must emit nothing: {dump}");

    let mut on = srv.clone();
    on.mux = true;
    on.fragment = true;
    let cfg = vpn::build_proxy_config(&on, 10808, 10809, &resolver()).unwrap();
    let ob = &cfg["outbounds"][0];
    assert_eq!(ob["multiplex"]["enabled"], true);
    assert_eq!(ob["multiplex"]["protocol"], "smux");
    assert_eq!(ob["multiplex"]["max_streams"], 8);
    assert_eq!(ob["multiplex"]["padding"], true);
    assert_eq!(ob["tls"]["fragment"], true);
    assert_eq!(ob["tls"]["fragment_fallback_delay"], "500ms");

    // the same two fields reach the vpn config, which is built by a different
    // function: one place decides what they mean
    let vpn_cfg = vpn::build_config(&on, &resolver(), false, false).unwrap();
    let vpn_ob = vpn_cfg["outbounds"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["tag"] == "proxy")
        .expect("the proxy outbound");
    assert_eq!(vpn_ob["multiplex"]["enabled"], true);
    assert_eq!(vpn_ob["tls"]["fragment"], true);
}

fn fixture(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p:?}: {e}"))
}

#[test]
fn a_four_server_clash_yaml_yields_exactly_four_servers() {
    let (list, notes) = v2rayrust::sub::decode_subscription_report(&fixture("clash4.yaml")).unwrap();
    assert_eq!(list.len(), 4, "{notes:?}");
    assert!(notes.is_empty(), "nothing was skipped: {notes:?}");
    let reality = &list[0];
    assert_eq!(reality.protocol, "vless");
    assert_eq!(reality.security, "reality");
    assert_eq!(reality.pbk, "PUBKEYPUBKEYPUBKEYPUBKEYPUBKEYPUBKEYPUBKE");
    assert_eq!(reality.sid, "ab12");
    assert_eq!(reality.flow, "xtls-rprx-vision");
    assert_eq!(reality.fingerprint, "chrome");
    assert_eq!(reality.address, "r.example.com");
    let ws = &list[1];
    assert_eq!(ws.protocol, "vmess");
    assert_eq!(ws.network, "ws");
    assert_eq!(ws.path, "/ray");
    assert_eq!(ws.host, "cdn.example.com");
    assert_eq!(ws.sni, "cdn.example.com");
    let grpc = &list[2];
    assert_eq!(grpc.protocol, "trojan");
    assert_eq!(grpc.network, "grpc");
    assert_eq!(grpc.service_name, "tunnel");
    assert_eq!(grpc.alpn, "h2");
    assert_eq!(grpc.password, "hunter2");
    let ss = &list[3];
    assert_eq!(ss.protocol, "shadowsocks");
    assert_eq!(ss.method, "aes-256-gcm");
    assert_eq!(ss.port, 8388);
}

#[test]
fn a_clash_list_counts_what_it_left_out_instead_of_dropping_it() {
    let (list, notes) =
        v2rayrust::sub::decode_subscription_report(&fixture("clash_mixed.yaml")).unwrap();
    assert_eq!(list.len(), 2, "two are supported: {notes:?}");
    let joined = notes.join(" | ");
    assert!(joined.contains("hysteria2 is not supported"), "{joined}");
    assert!(joined.contains("tuic is not supported"), "{joined}");
    assert!(joined.contains("skip-cert-verify is not supported"), "{joined}");
    assert!(notes.iter().any(|n| n.starts_with('1')), "one of each: {notes:?}");
}

#[test]
fn sip008_singbox_and_v2rayn_arrays_all_read() {
    let sip = v2rayrust::sub::decode_subscription(&fixture("sip008.json")).unwrap();
    assert_eq!(sip.len(), 2);
    assert_eq!(sip[0].protocol, "shadowsocks");
    assert_eq!(sip[0].name, "ss one");
    assert_eq!(sip[1].port, 8389);

    let sb = v2rayrust::sub::decode_subscription(&fixture("singbox_outbounds.json")).unwrap();
    assert_eq!(sb.len(), 1, "the direct outbound is not a server");
    assert_eq!(sb[0].protocol, "vless");
    assert_eq!(sb[0].address, "v.example.com");

    let n = v2rayrust::sub::decode_subscription(&fixture("v2rayn.json")).unwrap();
    assert_eq!(n.len(), 2);
    assert_eq!(n[0].name, "n1");
}

#[test]
fn a_plain_link_list_still_wins_over_the_yaml_path() {
    let text = "vless://11111111-2222-3333-4444-555555555555@a.example:443?type=ws&path=%2Fws#a";
    let list = v2rayrust::sub::decode_subscription(text).unwrap();
    assert_eq!(list.len(), 1);
    assert!(!v2rayrust::sub::looks_like_clash(text));
}

fn vless_plain() -> Server {
    parse_link("vless://11111111-2222-3333-4444-555555555555@example.com:443?security=tls&type=ws&path=%2Fws#one")
        .unwrap()
}

fn split(exe: &str, mode: v2rayrust::store::SplitMode) -> v2rayrust::store::SplitRule {
    v2rayrust::store::SplitRule { exe: exe.to_string(), mode }
}

#[test]
fn three_split_rules_are_three_route_rules_in_order_before_the_final_outbound() {
    use v2rayrust::store::SplitMode;
    let opts = vpn::RouteOpts {
        split: vec![
            split("chrome.exe", SplitMode::Direct),
            split("Telegram.exe", SplitMode::Block),
            split("game.exe", SplitMode::Proxy),
        ],
        bypass_lan: true,
        ads: None,
        stack: vpn::TunStack::Gvisor,
        dial_timeout_secs: 0,
        bind_interface: String::new(),
        allow_warp: false,
    };
    let cfg = vpn::build_config_opts(&vless_plain(), &resolver(), false, false, &opts, &v2rayrust::dns::DnsOpts::default()).unwrap();
    let rules = cfg["route"]["rules"].as_array().unwrap();
    let first = rules.iter().position(|r| r["process_name"].is_array()).expect("a process rule");
    let three: Vec<&serde_json::Value> = rules
        .iter()
        .filter(|r| r["process_name"].is_array())
        .collect();
    assert_eq!(three.len(), 3, "{rules:?}");
    assert_eq!(three[0]["process_name"][0], "chrome.exe");
    assert_eq!(three[0]["outbound"], "direct");
    assert_eq!(three[1]["process_name"][0], "Telegram.exe");
    assert_eq!(three[1]["action"], "reject");
    assert_eq!(three[2]["process_name"][0], "game.exe");
    assert_eq!(three[2]["outbound"], "proxy");
    // and they come after the sniff that makes process matching possible, and
    // before the final outbound
    let sniff = rules.iter().position(|r| r["action"] == "sniff").unwrap();
    assert!(sniff < first);
    assert_eq!(cfg["route"]["final"], "proxy");
}

#[test]
fn a_program_name_that_is_not_a_plain_exe_can_never_become_a_rule() {
    use v2rayrust::store::SplitMode;
    // every one of these would either match nothing or match something the
    // user did not mean, so none of them may reach the config: no rule means
    // the traffic stays in the tunnel
    for bad in [
        "",
        "   ",
        "chrome",
        "C:\\Program Files\\chrome.exe",
        "*/chrome.exe",
        "chr?me.exe",
        ".exe",
        "chrome.exe\nother.exe",
    ] {
        let opts = vpn::RouteOpts {
            split: vec![split(bad, SplitMode::Direct)],
            bypass_lan: true,
            ads: None,
            stack: vpn::TunStack::Gvisor,
            dial_timeout_secs: 0,
            bind_interface: String::new(),
        allow_warp: false,
        };
        let cfg = vpn::build_config_opts(&vless_plain(), &resolver(), false, false, &opts, &v2rayrust::dns::DnsOpts::default()).unwrap();
        let rules = cfg["route"]["rules"].as_array().unwrap();
        assert!(
            !rules.iter().any(|r| r["process_name"].is_array()),
            "{bad:?} became a rule"
        );
    }
}

#[test]
fn the_local_network_switch_only_removes_the_direct_rule() {
    let mut opts = vpn::RouteOpts::current();
    let on = vpn::build_config_opts(&vless_plain(), &resolver(), false, false, &opts, &v2rayrust::dns::DnsOpts::default()).unwrap();
    assert!(on["route"]["rules"].as_array().unwrap().iter().any(|r| r["ip_is_private"] == true));
    opts.bypass_lan = false;
    let off = vpn::build_config_opts(&vless_plain(), &resolver(), false, false, &opts, &v2rayrust::dns::DnsOpts::default()).unwrap();
    assert!(!off["route"]["rules"].as_array().unwrap().iter().any(|r| r["ip_is_private"] == true));
}

#[test]
fn the_ads_rule_set_is_only_https_and_is_refused_before_anything_the_user_named() {
    use v2rayrust::store::SplitMode;
    assert!(vpn::valid_ads_url("https://example.com/ads.srs"));
    assert!(!vpn::valid_ads_url("http://example.com/ads.srs"), "plain http is not a rule set source");
    assert!(!vpn::valid_ads_url("example.com/ads.srs"));
    assert!(!vpn::valid_ads_url(""));

    let opts = vpn::RouteOpts {
        split: vec![split("chrome.exe", SplitMode::Direct)],
        bypass_lan: true,
        ads: Some("https://example.com/ads.srs".to_string()),
        stack: vpn::TunStack::Gvisor,
        dial_timeout_secs: 0,
        bind_interface: String::new(),
        allow_warp: false,
    };
    let cfg = vpn::build_config_opts(&vless_plain(), &resolver(), false, false, &opts, &v2rayrust::dns::DnsOpts::default()).unwrap();
    let sets = cfg["route"]["rule_set"].as_array().unwrap();
    assert_eq!(sets.len(), 1);
    assert_eq!(sets[0]["tag"], "ads");
    assert_eq!(sets[0]["format"], "binary");
    assert_eq!(sets[0]["download_detour"], "proxy");
    let rules = cfg["route"]["rules"].as_array().unwrap();
    let ads_at = rules.iter().position(|r| r["rule_set"] == "ads").unwrap();
    let proc_at = rules.iter().position(|r| r["process_name"].is_array()).unwrap();
    assert!(ads_at < proc_at, "a domain he asked to block is blocked even for a direct program");
    // no rule set, no rule_set key in the config at all: an empty or null key is
    // a key some cores refuse (1.66, item 7)
    let plain = vpn::build_config_opts(&vless_plain(), &resolver(), false, false, &vpn::RouteOpts::current(), &v2rayrust::dns::DnsOpts::default()).unwrap();
    assert!(
        plain["route"].get("rule_set").is_none(),
        "an empty rule_set must not be written: {}",
        plain["route"]
    );
    assert!(!plain["route"]["rules"].as_array().unwrap().iter().any(|r| r["rule_set"] == "ads"));
}

#[test]
fn the_dns_shapes_are_what_the_settings_ask_for() {
    use v2rayrust::dns::{DnsOpts, Resolver};
    // The built-in resolvers are DoH now, whatever the plain-transport options
    // say: the udp/tcp switch belongs to a custom address the user typed, and
    // h3 belongs to a DoH endpoint. One connection for every lookup is the
    // whole point, and a plain resolver cannot do that.
    let plain = Resolver::Automatic;
    assert_eq!(plain.server_json_opts(&DnsOpts::default())["type"], "https");
    assert_eq!(
        plain.server_json_opts(&DnsOpts { udp: true, h3: false, fakeip: false, doh_ip: None, server_dns: Default::default(), doh_failed: false })["type"],
        "https"
    );
    let ip = Resolver::Custom("9.9.9.9".to_string());
    assert_eq!(ip.server_json_opts(&DnsOpts::default())["type"], "tcp");
    assert_eq!(
        ip.server_json_opts(&DnsOpts { udp: true, h3: false, fakeip: false, doh_ip: None, server_dns: Default::default(), doh_failed: false })["type"],
        "udp"
    );
    let doh = Resolver::Custom("https://dns.google/dns-query".to_string());
    assert_eq!(doh.server_json_opts(&DnsOpts::default())["type"], "https");
    assert_eq!(doh.server_json_opts(&DnsOpts { udp: false, h3: true, fakeip: false, doh_ip: None, server_dns: Default::default(), doh_failed: false })["type"], "h3");

    // fakeip is a server plus the rule that sends names to it
    let cfg = vpn::build_config_opts(
        &vless_plain(),
        &plain,
        false,
        false,
        &vpn::RouteOpts::current(),
        &DnsOpts { udp: false, h3: false, fakeip: true, doh_ip: None, server_dns: Default::default(), doh_failed: false },
    )
    .unwrap();
    let servers = cfg["dns"]["servers"].as_array().unwrap();
    assert_eq!(servers[0]["type"], "fakeip");
    assert!(cfg["dns"]["rules"].as_array().unwrap().iter().any(|r| r["server"] == "fakeip"));
}

/// The dial counters read the shapes the core actually writes.
///
/// The lines are the format of a real session log, taken from his own files: a
/// timestamp, a level, a connection id with elapsed time, then the sentence. The
/// addresses are the documentation ranges, so nothing here points at a server.
/// The last part is the reason this was rewritten: the core logs no close at
/// this level, so a counter that subtracted closes reported 115 connections
/// open on a session with one timeout.
#[test]
fn the_dial_counters_read_the_core_log_the_way_it_writes_it() {
    use v2rayrust::dials::DialStats;
    let mut d = DialStats::default();
    // a dial that got as far as opening
    d.feed("+0200 2026-12-18 00:20:39 INFO [1791650657 2ms] outbound/vmess[proxy]: outbound connection to 198.51.100.10:443");
    d.feed("+0200 2026-12-18 00:20:39 INFO [2100875582 0ms] outbound/vmess[proxy]: outbound packet connection to 198.51.100.11:500");
    assert_eq!((d.opened, d.asked_for()), (2, 2), "two dials opened, so two were asked for");
    // a dial that timed out: one line, both a request and a failure
    d.feed("+0200 2026-12-18 00:20:46 ERROR [1303919350 10.0s] connection: open connection to 203.0.113.20:443 using outbound/trojan[proxy]: dial tcp 198.51.100.10:8443: i/o timeout");
    assert_eq!(d.timeouts, 1);
    assert_eq!(d.asked_for(), 3, "a dial that timed out is still a dial the core asked for");
    assert_eq!(d.max_opens_since_timeout, 2, "two opens happened before it failed");
    assert_eq!(d.opens_since_timeout, 0, "and the count starts again from the timeout");
    // a refusal is its own shape
    d.feed("+0200 2026-12-18 00:07:12 ERROR [1 0ms] connection: open connection to 203.0.113.30:443 using outbound/vless[proxy]: connectex: No connection could be made because the target machine actively refused it.");
    assert_eq!((d.refused, d.asked_for()), (1, 4));
    // and nothing else moves the numbers
    for line in [
        "+0200 2026-12-18 00:20:28 INFO [1303919350 0ms] inbound/tun[tun-in]: inbound connection from 172.19.0.1:63552",
        "+0200 2026-12-18 00:20:53 ERROR [3772588636 9.86s] dns: exchange failed for example.com. IN A: use of closed network connection",
    ] {
        let before = d.clone();
        d.feed(line);
        assert_eq!(d, before, "a line that is not a dial changed the counters: {line}");
    }
    v2rayrust::dials::reset();
    assert_eq!(v2rayrust::dials::stats(), DialStats::default(), "a new session counts from zero");
}
