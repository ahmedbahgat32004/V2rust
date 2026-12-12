//! Print the proxy-mode config the app writes, with the stats endpoint on, for
//! a dummy server. Used to prove the endpoint starts on a config the app itself
//! generates.
fn main() {
    let srv = v2rayrust::link::parse_link(
        "vless://11111111-2222-3333-4444-555555555555@127.0.0.1:1?type=ws&path=%2F&security=none#dummy",
    )
    .expect("server");
    let dns = v2rayrust::dns::Resolver::from_stored("auto");
    let mut cfg = v2rayrust::vpn::build_proxy_config(&srv, 10899, 10898, &dns).expect("config");
    v2rayrust::vpn::with_stats(&mut cfg, 47811, "appsecret");
    println!("{}", serde_json::to_string_pretty(&cfg).unwrap());
}
