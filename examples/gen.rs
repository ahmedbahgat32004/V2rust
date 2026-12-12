//! Dump the config this app would run, so the test scripts can validate it
//! against the real cores.
//!   gen xray <link|-> [socks] [http]
//!   gen singbox <link|->
use std::io::Read;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let kind = args.get(1).cloned().unwrap_or_else(|| "xray".into());
    let input_arg = args.get(2).cloned().unwrap_or_else(|| "-".into());
    let socks: u16 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10808);
    let http: u16 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(10809);

    let input = if input_arg == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).unwrap();
        s
    } else {
        input_arg
    };
    let text = input.trim();
    let servers = if text.starts_with('{') {
        v2rayrust::link::import_config_file(text)
    } else {
        v2rayrust::sub::decode_subscription(text)
    };
    let servers = match servers {
        Ok(s) => s,
        Err(e) => {
            eprintln!("parse error: {e}");
            std::process::exit(1);
        }
    };
    let srv = &servers[0];
    eprintln!(
        "parsed: name={} proto={} {}:{} net={} sec={}",
        srv.name, srv.protocol, srv.address, srv.port, srv.network, srv.security
    );
    let built = match kind.as_str() {
        "singbox" => v2rayrust::vpn::build_config(srv, &v2rayrust::dns::Resolver::Automatic, false),
        "proxy" => v2rayrust::vpn::build_proxy_config(srv, socks, http, &v2rayrust::dns::Resolver::Automatic),
        _ => v2rayrust::config::build_config(srv, socks, http),
    };
    match built {
        Ok(cfg) => println!("{}", serde_json::to_string_pretty(&cfg).unwrap()),
        Err(e) => {
            eprintln!("config error: {e}");
            std::process::exit(1);
        }
    }
}
