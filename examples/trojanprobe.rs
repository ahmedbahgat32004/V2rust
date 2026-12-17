//! Throwaway: print the outbound and config the app emits for a trojan link.
fn main() {
    for link in [
        "trojan://hunter2@gr6.example.com:8443?sni=gr6.example.com#t1",
        "trojan://hunter2@gr6.example.com:8443?security=tls&sni=gr6.example.com&type=tcp#t2",
    ] {
        let s = v2rayrust::link::parse_link(link).expect("parses");
        println!("== {link}\n   security={:?} network={:?} sni={:?} fp={:?} alpn={:?} mux={} frag={}", s.security, s.network, s.sni, s.fingerprint, s.alpn, s.mux, s.fragment);
        let ob = v2rayrust::vpn::outbound(&s).expect("outbound");
        println!("{}", serde_json::to_string_pretty(&ob).unwrap());
        let cfg = v2rayrust::vpn::build_config(&s, &v2rayrust::dns::Resolver::Automatic, false, true).expect("config");
        println!("--- dns/route:\n{}\n", serde_json::to_string_pretty(&cfg["outbounds"]).unwrap());
    }
}
