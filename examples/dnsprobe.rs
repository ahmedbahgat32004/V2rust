//! Ask the core to resolve a name with the app's own DNS block.
//!
//!   cargo run --example dnsprobe -- <out.json> [resolver]
//!
//! Writes a sing-box config whose `dns` section is the one the app emits
//! (`vpn::dns_block`, the same function `build_config_opts` calls), with a
//! SOCKS inbound and a direct outbound tagged `proxy` so the block's `detour`
//! has something to point at. Then a caller starts the core on it and resolves
//! a name through the SOCKS port.
//!
//! This exists because 1.168 shipped a DoH entry that passed `sing-box check`,
//! started the core and failed every lookup: the URL went into `server`, where
//! sing-box prepends its own scheme and path. Nothing in the pipeline had ever
//! asked the core to resolve a name, so nothing could have caught it.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or_else(|| "dnsprobe.json".into());
    let which = args.get(2).map(|s| s.as_str()).unwrap_or("cloudflare");
    let dns = match which {
        // the default the app now ships: this machine's own resolver. It was the one
        // shape nothing resolved a name through, because the probe had no case for it.
        "system" => v2rayrust::dns::Resolver::System,
        "google" => v2rayrust::dns::Resolver::Google,
        "automatic" => v2rayrust::dns::Resolver::Automatic,
        "custom" => v2rayrust::dns::Resolver::Custom("https://dns.quad9.net:443/dns-query".into()),
        _ => v2rayrust::dns::Resolver::Cloudflare,
    };
    // The entry as it ships: the DoH host is resolved here, before the block is
    // built, exactly the way the app does it at bring-up. A probe that skipped
    // this would be testing a shape the app no longer emits.
    let (doh_ip, note, why) = v2rayrust::dns::pin_doh_host(&dns, std::time::Duration::from_secs(3));
    if !note.is_empty() {
        println!("{note}");
    }
    if let Some(reason) = why {
        // the probe is a gate, not a product: it says the pin failed and keeps
        // going, because what it checks is the entry the app would refuse
        println!("pin failed: {reason}");
    }
    let opts = v2rayrust::dns::DnsOpts { doh_ip, ..Default::default() };
    let mut block = v2rayrust::vpn::dns_block(&dns, &opts, true);
    // One field is dropped, and only this one: the app points its DoH at the
    // tunnel's own outbound (`detour: "proxy"`), and a runner has no server to
    // put behind that name. The core refuses the whole config when the detour
    // is a bare direct outbound - "detour to an empty direct outbound makes no
    // sense" - so the probe lets the DoH take the default route instead. What
    // the probe is guarding is the entry's shape, and that is unchanged.
    if let Some(list) = block["servers"].as_array_mut() {
        for entry in list.iter_mut() {
            if entry["tag"] == "remote" {
                entry.as_object_mut().map(|o| o.remove("detour"));
            }
        }
    }
    // The 1.195 shape, on purpose: the machine's own resolver as the block's `final`,
    // not as a DoH entry. That is the arrangement that shipped broken once - a name with
    // no rule of its own is handed to the local resolver while the route sends everything
    // to `proxy`, and the question this answers is whether the core comes back with an
    // address or keeps asking itself.
    if which == "system" {
        block["final"] = serde_json::json!("local");
    }
    // the server sing-box is handed, printed before anything runs: when the
    // probe fails, this line says whether the config or the network is the
    // problem
    for entry in block["servers"].as_array().cloned().unwrap_or_default() {
        if entry["tag"] == "remote" {
            println!(
                "remote: type {} server {} path {} tls_name {}",
                entry["type"].as_str().unwrap_or("?"),
                entry["server"].as_str().unwrap_or("?"),
                entry["path"].as_str().unwrap_or("-"),
                entry["tls"]["server_name"].as_str().unwrap_or("-")
            );
            let server = entry["server"].as_str().unwrap_or_default();
            if server.contains("://") {
                eprintln!("FAIL: the server handed to the core is a URL: {server}");
                std::process::exit(2);
            }
        }
    }
    let cfg = serde_json::json!({
        "log": { "level": "debug", "timestamp": true },
        "inbounds": [{
            "type": "socks",
            "tag": "probe-in",
            "listen": "127.0.0.1",
            "listen_port": 18080
        }],
        "outbounds": [
            { "type": "direct", "tag": "proxy" },
            { "type": "direct", "tag": "direct" }
        ],
        "dns": block,
        "route": { "final": "proxy", "default_domain_resolver": "local" }
    });
    match std::fs::write(&out, serde_json::to_string_pretty(&cfg).unwrap()) {
        Ok(()) => println!("written: {out}"),
        Err(e) => {
            eprintln!("FAIL: could not write {out}: {e}");
            std::process::exit(1);
        }
    }
}
