//! Every transport from the string the user pastes to the JSON the core gets.
//!
//! The 1.66 split-tunnel bug survived nine releases because the tests chose
//! their own inputs: they fed `split_route_rules` a value the UI never
//! produces. These tests start where the user acts, at a share link, and end at
//! the outbound object, so a transport that the builder cannot write shows up
//! here rather than on his machine.
//!
//! The five the core accepts in 1.14.8 are http, ws, quic, grpc and
//! httpupgrade (`option/v2ray_transport.go`); xhttp is not one of them.

use v2rayrust::link;
use v2rayrust::vpn;

fn outbound_of(link_text: &str) -> serde_json::Value {
    let srv = link::parse_link(link_text).expect("the link parses");
    vpn::outbound(&srv).expect("the outbound builds")
}

/// The one that was missing until 1.70: a link that asks for HTTPUpgrade now
/// reaches the core as an HTTPUpgrade transport, with the path and the host it
/// carries.
#[test]
fn an_httpupgrade_link_reaches_the_core_as_an_httpupgrade_transport() {
    let link = "vless://11111111-2222-3333-4444-555555555555@example.com:443\
?encryption=none&security=tls&sni=example.com&type=httpupgrade&path=%2Fup&host=cdn.example.com#h";
    let ob = outbound_of(link);
    let t = &ob["transport"];
    assert_eq!(t["type"], "httpupgrade", "the transport the link asked for: {ob:#}");
    assert_eq!(t["path"], "/up", "the path survives the link: {ob:#}");
    assert_eq!(t["host"], "cdn.example.com", "the host survives the link: {ob:#}");
}

/// And the reverse direction: a subscription that describes an HTTPUpgrade
/// server is read back as one, not silently as plain TCP, which is what used to
/// happen because the reader had no arm for it.
#[test]
fn an_httpupgrade_outbound_in_a_subscription_is_read_back_as_httpupgrade() {
    let cfg = serde_json::json!({
        "outbounds": [{
            "type": "vless",
            "tag": "s",
            "server": "example.com",
            "server_port": 443,
            "uuid": "11111111-2222-3333-4444-555555555555",
            "tls": { "enabled": true, "server_name": "example.com" },
            "transport": { "type": "httpupgrade", "path": "/up", "host": "cdn.example.com" }
        }]
    });
    let servers = link::servers_from_singbox(&cfg);
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].network, "httpupgrade", "{:?}", servers[0]);
    assert_eq!(servers[0].path, "/up");
    assert_eq!(servers[0].host, "cdn.example.com");
    // and it builds again, so a round trip through a subscription is stable
    let ob = vpn::outbound(&servers[0]).expect("builds");
    assert_eq!(ob["transport"]["type"], "httpupgrade", "{ob:#}");
}

/// The transports that already worked keep working, and plain TCP still writes
/// no transport object at all: a connection that does not use one must not
/// carry any extra work.
#[test]
fn the_transports_that_worked_still_do_and_tcp_writes_nothing() {
    let base = "vless://11111111-2222-3333-4444-555555555555@example.com:443?encryption=none&security=tls";
    let tcp = outbound_of(&format!("{base}&type=tcp#t"));
    assert!(tcp.get("transport").is_none(), "plain TCP needs no transport: {tcp:#}");
    let ws = outbound_of(&format!("{base}&type=ws&path=%2Fws#t"));
    assert_eq!(ws["transport"]["type"], "ws");
    let grpc = outbound_of(&format!("{base}&type=grpc&serviceName=svc#t"));
    assert_eq!(grpc["transport"]["type"], "grpc");
    assert_eq!(grpc["transport"]["service_name"], "svc");
    let h2 = outbound_of(&format!("{base}&type=http&path=%2Fh2#t"));
    assert_eq!(h2["transport"]["type"], "http");
}

/// xhttp is Xray-only and this core has no such transport, so a link that asks
/// for it must be refused with a sentence rather than built as something else.
#[test]
fn an_xhttp_link_is_refused_with_a_sentence() {
    let link = "vless://11111111-2222-3333-4444-555555555555@example.com:443\
?encryption=none&security=tls&type=xhttp#h";
    let srv = link::parse_link(link).expect("the link still parses");
    let err = vpn::outbound(&srv).expect_err("xhttp must not build");
    assert!(
        err.to_lowercase().contains("cannot") || err.to_lowercase().contains("carry"),
        "the refusal has to say the core cannot carry it: {err}"
    );
}
