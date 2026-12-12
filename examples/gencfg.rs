//! Print the configs the app writes, so the exact shape can be handed to
//! another client, or compared with what a core actually accepts, without
//! re-deriving it.
//!
//!   cargo run --example gencfg
//!
//! Writes the VPN configs for a vless and a vmess server, and the proxy-mode
//! config with its stats endpoint on, to /tmp as JSON and says what it wrote.
fn main() {
    let dns = v2rayrust::dns::Resolver::Automatic;
    let vless = v2rayrust::link::parse_link(
        "vless://11111111-2222-3333-4444-555555555555@example.com:443?type=ws&path=%2Fws&security=tls&sni=example.com#example",
    ).unwrap();
    let vmess = v2rayrust::link::parse_link(
        "vmess://eyJ2IjoiMiIsInBzIjoiZXhhbXBsZSIsImFkZCI6ImV4YW1wbGUuY29tIiwicG9ydCI6IjgwIiwiaWQiOiIxMTExMTExMS0yMjIyLTMzMzMtNDQ0NC01NTU1NTU1NTU1NTUiLCJhaWQiOiIwIiwibmV0Ijoid3MiLCJob3N0IjoiZXhhbXBsZS5jb20iLCJwYXRoIjoiL3dzIiwidGxzIjoiIn0=",
    ).unwrap();
    let proxy = v2rayrust::vpn::build_proxy_config(&vless, 10808, 10809, &dns).unwrap();
    std::fs::write("/tmp/proxy-mode.json", serde_json::to_string_pretty(&proxy).unwrap()).unwrap();
    println!("proxy-mode written");
    // the same config with the stats endpoint the per-app list needs, which is
    // the one thing that has to be provable against a core without the app
    let mut with_stats = proxy.clone();
    v2rayrust::vpn::with_stats(&mut with_stats, 47811, "appsecret");
    std::fs::write(
        "/tmp/proxy-mode-stats.json",
        serde_json::to_string_pretty(&with_stats).unwrap(),
    )
    .unwrap();
    println!("proxy-mode-stats written");
    for (name, srv, ipv6) in [
        ("vless-ws-tls-ipv6-off", &vless, false),
        ("vless-ws-tls-ipv6-on", &vless, true),
        ("vmess-ws-ipv6-off", &vmess, false),
    ] {
        let cfg = v2rayrust::vpn::build_config(srv, &dns, ipv6, false).unwrap();
        std::fs::write(format!("/tmp/{name}.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
        println!("{name} written");
    }
}
