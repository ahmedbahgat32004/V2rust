// Print the configs the app writes for a dummy server, so the exact shape can
// be handed to another client without re-deriving it.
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
    for (name, srv, ipv6) in [
        ("vless-ws-tls-ipv6-off", &vless, false),
        ("vless-ws-tls-ipv6-on", &vless, true),
        ("vmess-ws-ipv6-off", &vmess, false),
    ] {
        let cfg = v2rayrust::vpn::build_config(srv, &dns, ipv6).unwrap();
        std::fs::write(format!("/tmp/{name}.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
        println!("{name} written");
    }
}
