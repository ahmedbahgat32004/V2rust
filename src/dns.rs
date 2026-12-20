//! DNS resolver choice: what the user picked, how it is stored, what it is
//! allowed to be, and the sing-box `dns.servers` entry it turns into.
//!
//! The resolver always sits behind the proxy (`detour: "proxy"`), so queries
//! leave through the server rather than the ISP. TCP is used for plain
//! addresses because DNS over UDP through a websocket transport is the fragile
//! path; an https:// address becomes DNS over HTTPS.

use serde_json::{json, Value};
use std::net::IpAddr;

pub const AUTO_ADDR: &str = "1.1.1.1";
/// The three built-in resolvers, as DNS-over-HTTPS endpoints. Automatic is
/// Cloudflare, which is what AUTO_ADDR has always pointed at.
pub const AUTO_DOH: &str = "https://cloudflare-dns.com/dns-query";
pub const GOOGLE_DOH: &str = "https://dns.google/dns-query";
pub const CLOUDFLARE_DOH: &str = "https://cloudflare-dns.com/dns-query";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolver {
    Automatic,
    Google,
    Cloudflare,
    Custom(String),
}

impl Resolver {
    /// Stored in the state file. Anything unrecognised falls back to Automatic
    /// so a hand-edited or corrupted state can never leave the app unable to
    /// resolve anything.
    pub fn from_stored(s: &str) -> Resolver {
        let s = s.trim();
        match s {
            "" | "auto" => Resolver::Automatic,
            "google" => Resolver::Google,
            "cloudflare" => Resolver::Cloudflare,
            _ => match s.strip_prefix("custom:") {
                Some(v) => {
                    let v = v.trim();
                    if validate_input(v).is_ok() {
                        Resolver::Custom(v.to_string())
                    } else {
                        Resolver::Automatic
                    }
                }
                None => Resolver::Automatic,
            },
        }
    }

    pub fn to_stored(&self) -> String {
        match self {
            Resolver::Automatic => "auto".to_string(),
            Resolver::Google => "google".to_string(),
            Resolver::Cloudflare => "cloudflare".to_string(),
            Resolver::Custom(v) => format!("custom:{v}"),
        }
    }

    /// The address the user would recognise, for the summary card.
    pub fn summary(&self) -> String {
        match self {
            Resolver::Automatic => format!("Automatic · {AUTO_ADDR} inside the tunnel"),
            Resolver::Google => "Google · 8.8.8.8".to_string(),
            Resolver::Cloudflare => "Cloudflare · 1.1.1.1".to_string(),
            Resolver::Custom(v) => format!("Custom · {v}"),
        }
    }

    /// The address the core sends plain queries to, when the resolver is one.
    /// An https resolver has no address of its own to name: its DoH endpoint is
    /// carried separately, and it is the one the switch permits on 443.
    pub fn plain_addr(&self) -> Option<std::net::IpAddr> {
        let s = match self {
            Resolver::Automatic => AUTO_ADDR,
            Resolver::Google => "8.8.8.8",
            Resolver::Cloudflare => "1.1.1.1",
            Resolver::Custom(v) => v.trim(),
        };
        s.parse().ok()
    }

    /// What the DNS probe should try to resolve through.
    pub fn probe_target(&self) -> &'static str {
        "example.com"
    }

    /// The `remote` entry of `dns.servers`, with no pinned address: the shape
    /// every caller that has not resolved the host itself gets.
    pub fn server_json(&self) -> Value {
        self.server_json_opts(&DnsOpts::default())
    }
}

/// The shapes the DNS section can take, as settings. Every one of them keeps
/// today's behaviour at its default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DnsOpts {
    /// plain resolvers: tcp (this app's default) or udp
    pub udp: bool,
    /// The DoH host's address, resolved before the core starts. When it is
    /// here, the entry carries the address and the name as its TLS name, and
    /// nothing has to look the resolver up at run time. When it is not, the
    /// entry falls back to `domain_resolver: local`, which is the circular path
    /// this exists to remove.
    pub doh_ip: Option<String>,
    /// an https resolver over HTTP/3 instead of HTTP/2
    pub h3: bool,
    /// a fake address per name, so the tunnel carries the name itself
    pub fakeip: bool,
}


impl Resolver {
    /// The `remote` entry with the options applied. An option that does not fit
    /// the resolver is dropped rather than sent: h3 on something that is not an
    /// https URL would be a config the core refuses, and a refused config is a
    /// connection that never comes up.
    pub fn server_json_opts(&self, o: &DnsOpts) -> Value {
        match self {
            Resolver::Custom(v) if v.starts_with("https://") => {
                let mut entry = doh(v, o.doh_ip.as_deref());
                if o.h3 {
                    entry["type"] = json!("h3");
                }
                entry
            }
            other => {
                // The built-in resolvers are DoH now, and the plain path is
                // kept for a custom address the user typed as an IP.
                match other {
                    Resolver::Automatic => doh(AUTO_DOH, o.doh_ip.as_deref()),
                    Resolver::Google => doh(GOOGLE_DOH, o.doh_ip.as_deref()),
                    Resolver::Cloudflare => doh(CLOUDFLARE_DOH, o.doh_ip.as_deref()),
                    Resolver::Custom(v) => plain_with(v, o.udp),
                }
            }
        }
    }
}

/// The fake-IP server entry and the rule that sends names to it. Kept together
/// because one without the other is a resolver nothing asks.
pub fn fakeip_server() -> Value {
    json!({
        "type": "fakeip",
        "tag": "fakeip",
        "inet4_range": "198.18.0.0/15"
    })
}

pub fn fakeip_rule() -> Value {
    json!({
        "query_type": ["A", "AAAA"],
        "server": "fakeip"
    })
}

/// A DNS-over-HTTPS resolver inside the tunnel. Every lookup shares one HTTP/2
/// connection to the resolver; a plain `tcp` resolver opens a fresh connection
/// through the tunnel for every single query, which on a slow server is the
/// difference between a page that loads and a page that hangs - his diagnostics
/// showed 1.23 s and 7.33 s for one lookup each. The DoH hostname itself has to
/// be resolved before the tunnel carries anything, so the system resolver does
/// that one and nothing else.
/// A DoH URL split into the fields sing-box wants: the hostname, the port when
/// the URL names one, and the path.
///
/// sing-box builds the request URL itself from `server` and `path`, so a whole
/// URL in `server` becomes `https://https://host/dns-query/dns-query` and every
/// lookup fails with "invalid port". That is 1.168's bug: the config passed
/// `sing-box check`, the core started, and no name ever resolved.
fn doh_parts(url: &str) -> (String, Option<u16>, String) {
    let rest = url.strip_prefix("https://").unwrap_or(url);
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/dns-query"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
            (h, p.parse::<u16>().ok())
        }
        _ => (authority, None),
    };
    let path = if path.is_empty() { "/dns-query" } else { path };
    (host.to_string(), port, path.to_string())
}

/// The DoH URL a resolver stands for, when it has one.
pub fn doh_url_of(r: &Resolver) -> Option<&str> {
    match r {
        Resolver::Automatic | Resolver::Cloudflare => Some(CLOUDFLARE_DOH),
        Resolver::Google => Some(GOOGLE_DOH),
        Resolver::Custom(v) if v.starts_with("https://") => Some(v.as_str()),
        _ => None,
    }
}

/// The same DoH server, reached directly instead of through the tunnel, for the
/// one lookup that has to happen before the tunnel exists: the name of the
/// server itself.
///
/// The ordinary entry detours through `proxy`, which is right for everything a
/// browser asks and wrong for the name the proxy is dialling: a resolver behind
/// the tunnel cannot answer before the tunnel is up. This one is used for that
/// name only, and it is written with the address the app already resolved, so it
/// needs no lookup of its own.
pub fn direct_doh_for_server_name(url: &str, pinned: &str) -> Value {
    let (host, port, path) = doh_parts(url);
    let mut v = json!({
        "type": "https",
        "tag": "server_name",
        "server": pinned,
        "path": path,
        // no detour: the core refuses one that points at a direct outbound
        // ("detour to an empty direct outbound makes no sense"), and a detour
        // through the proxy is the circle this entry exists to break. Without
        // the key the query leaves by the machine's own route, outside the
        // tunnel, which is what has to happen before the tunnel is up.
        "tls": { "enabled": true, "server_name": host }
    });
    if let Some(p) = port {
        v["server_port"] = json!(p);
    }
    v
}

/// The host name inside a DoH URL, for a sentence that has to name it.
pub fn doh_host_of(r: &Resolver) -> String {
    let url = match r {
        Resolver::Automatic | Resolver::Cloudflare => CLOUDFLARE_DOH,
        Resolver::Google => GOOGLE_DOH,
        Resolver::Custom(v) if v.starts_with("https://") => v.as_str(),
        Resolver::Custom(v) => return v.to_string(),
    };
    doh_parts(url).0
}

/// The DoH host's address, resolved before the core starts, and the line to log.
///
/// The circular path this removes: `domain_resolver: local` means the core asks
/// the system resolver for the DoH host's own name. The system resolver asks the
/// address in the machine's network settings, and that query goes into the tun,
/// so the core has to carry it through the tunnel - the tunnel whose DNS entry
/// is the very server being looked up. His 18 December log is that circle: from
/// 00:20:36 to 00:20:54 every exchange failed with "lookup cloudflare-dns.com:
/// context deadline exceeded", and the first success came at 00:20:57.
///
/// Resolving it here, on the machine's own resolver before anything is captured,
/// is what the app already does for the server's own name, and it makes the DNS
/// entry an address plus a TLS name with nothing left to look up.
///
/// A resolver that is already an address needs no lookup, and a plain resolver
/// has no host name at all: both return `None` and the entry is unchanged.
/// The address a preset's DoH host is known by.
///
/// A filtered network can block a DoH hostname while ordinary names resolve,
/// which is the normal shape of the problem this app is used in. Refusing the
/// connect there turns a degraded tunnel into no tunnel, so a preset falls back
/// to the address its operator publishes, with the hostname kept as the TLS
/// name: the certificate is still checked against the name, and only the lookup
/// is skipped. The one thing this must not do is ship an address nobody
/// verified, so the list is the operators' own published addresses and nothing
/// else.
pub fn known_doh_address(r: &Resolver) -> Option<&'static str> {
    match r {
        Resolver::Automatic | Resolver::Cloudflare => Some("1.1.1.1"),
        Resolver::Google => Some("8.8.8.8"),
        // a custom URL names a server we know nothing about: there is no
        // address of ours to fall back to, and the plain shape below is the
        // honest fallback instead of a guess
        Resolver::Custom(_) => None,
    }
}

pub fn pin_doh_host(r: &Resolver, cap: std::time::Duration) -> (Option<String>, String, Option<String>) {
    let url = match r {
        Resolver::Automatic | Resolver::Cloudflare => CLOUDFLARE_DOH,
        Resolver::Google => GOOGLE_DOH,
        Resolver::Custom(v) if v.starts_with("https://") => v.as_str(),
        Resolver::Custom(_) => return (None, String::new(), None),
    };
    let (host, _, _) = doh_parts(url);
    if host.parse::<std::net::IpAddr>().is_ok() {
        return (Some(host), String::new(), None);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let name = host.clone();
    std::thread::spawn(move || {
        use std::net::ToSocketAddrs;
        let found = (name.as_str(), 443u16)
            .to_socket_addrs()
            .map(|mut a| a.find(|x| x.is_ipv4()).or_else(|| a.next()).map(|x| x.ip()))
            .ok()
            .flatten();
        let _ = tx.send(found);
    });
    match rx.recv_timeout(cap) {
        Ok(Some(ip)) => (
            Some(ip.to_string()),
            format!("The DNS server {host} is {ip}, looked up before the core started."),
            None,
        ),
        Ok(None) => fallback(r, &host, "no address came back for it"),
        Err(_) => fallback(
            r,
            &host,
            &format!("looking it up took longer than {} s", cap.as_secs()),
        ),
    }
}

/// What a connect does when the DNS server's own name will not resolve.
///
/// Two answers, in this order, and a refusal only after both are impossible:
///
/// 1. A resolver we ship has an address its operator publishes. Use it, keep the
///    hostname as the TLS name so the certificate is still checked, and say so in
///    one line. A filtered network that blocks the DoH hostname while ordinary
///    names resolve is the shape of the problem this app is used in, and refusing
///    there turns a degraded tunnel into no tunnel.
/// 2. A custom resolver names a server we know nothing about, so there is no
///    address of ours to fall back to: the entry keeps its hostname and the core
///    resolves it through the proxy, which is slower at first and works.
/// 3. A preset with no address in our table is the one case left to refuse: we
///    would be guessing an address, and a guessed address is a DNS server that
///    silently is not the one he chose.
fn fallback(r: &Resolver, host: &str, reason: &str) -> (Option<String>, String, Option<String>) {
    match known_doh_address(r) {
        Some(ip) => (
            Some(ip.to_string()),
            format!(
                "warning: the DNS server {host} could not be looked up here ({reason}), so its \
                 published address {ip} is used; the certificate is still checked against {host}."
            ),
            None,
        ),
        None => match r {
            Resolver::Custom(_) => (
                None,
                format!(
                    "warning: the DNS server {host} could not be looked up here ({reason}). The \
                     tunnel will resolve it through the proxy, so name lookups may be slow at first."
                ),
                None,
            ),
            _ => (
                None,
                format!("warning: the DNS server {host} {reason}, and this app has no address to fall back to."),
                Some(reason.to_string()),
            ),
        },
    }
}

/// The `remote` entry for a DoH URL.
fn doh(url: &str, pinned: Option<&str>) -> Value {
    let (host, port, path) = doh_parts(url);
    let mut v = if let Some(ip) = pinned {
        // The address was resolved before the core started, so the entry needs
        // no lookup at all: the IP is the server and the name is the TLS name.
        // This is the difference between a connect that works and one that
        // spends twenty seconds resolving the resolver through itself.
        json!({
            "type": "https",
            "tag": "remote",
            "server": ip,
            "path": path,
            "detour": "proxy",
            "tls": { "enabled": true, "server_name": host }
        })
    } else {
        json!({
            "type": "https",
            "tag": "remote",
            "server": host,
            "path": path,
            "detour": "proxy",
            // the DoH hostname itself has to be resolved before the tunnel is
            // up, so let the system resolver do that one
            "domain_resolver": "local"
        })
    };
    if let Some(p) = port {
        v["server_port"] = json!(p);
    }
    v
}

fn plain_with(addr: &str, udp: bool) -> Value {
    json!({
        "type": if udp { "udp" } else { "tcp" },
        "tag": "remote",
        "server": addr,
        "detour": "proxy"
    })
}

/// Accepts a plain IP address or a DNS-over-HTTPS URL, and nothing else.
/// Returns the value to store, trimmed.
pub fn validate_input(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("Type a DNS address first.".into());
    }
    if s.starts_with("http://") {
        return Err("DNS over HTTPS has to start with https://, not http://.".into());
    }
    if let Some(rest) = s.strip_prefix("https://") {
        let host = rest
            .split('/')
            .next()
            .unwrap_or("")
            .split(':')
            .next()
            .unwrap_or("");
        if host.is_empty() || (!host.contains('.') && host != "localhost") {
            return Err(
                "That is not a usable DNS over HTTPS address. Use the whole URL, like https://dns.google/dns-query."
                    .into(),
            );
        }
        return Ok(s.to_string());
    }
    if s.parse::<IpAddr>().is_ok() {
        return Ok(s.to_string());
    }
    Err("Type an IP address like 1.1.1.1, or a DNS over HTTPS URL like https://dns.google/dns-query."
        .into())
}

#[cfg(test)]
mod tests {

    /// The DoH entry with the host already resolved: an address, the name as
    /// its TLS name, and nothing left to look up.
    #[test]
    fn a_pinned_doh_host_carries_its_address_and_no_lookup() {
        let o = super::DnsOpts { doh_ip: Some("203.0.113.10".to_string()), ..Default::default() };
        let j = super::Resolver::Cloudflare.server_json_opts(&o);
        assert_eq!(j["server"], "203.0.113.10", "{j}");
        assert_eq!(j["tls"]["server_name"], "cloudflare-dns.com", "{j}");
        assert_eq!(j["tls"]["enabled"], true, "{j}");
        assert_eq!(j["detour"], "proxy", "{j}");
        assert!(
            j.get("domain_resolver").is_none(),
            "with the address in hand there is nothing to resolve: {j}"
        );
        // and with no pin the shape is exactly what it was
        let plain = super::Resolver::Cloudflare.server_json_opts(&super::DnsOpts::default());
        assert_eq!(plain["server"], "cloudflare-dns.com", "{plain}");
        assert_eq!(plain["domain_resolver"], "local", "{plain}");
    }

    /// A resolver that is already an address, or a plain one, has no host to
    /// look up: nothing is resolved and nothing is logged.
    #[test]
    fn a_resolver_that_is_already_an_address_needs_no_lookup() {
        for r in [super::Resolver::Custom("1.1.1.1".to_string()), super::Resolver::Custom("9.9.9.9".to_string())] {
            let (ip, note, why) = super::pin_doh_host(&r, std::time::Duration::from_millis(5));
            assert!(ip.is_none(), "a plain resolver has no DoH host: {ip:?}");
            assert!(note.is_empty(), "and nothing to say: {note}");
            assert!(why.is_none(), "and nothing failed: {why:?}");
        }
        // a DoH URL that already names an address is handed back without a
        // lookup, which is what makes the pin idempotent
        let (ip, note, _why) = super::pin_doh_host(
            &super::Resolver::Custom("https://203.0.113.10/dns-query".to_string()),
            std::time::Duration::from_millis(5),
        );
        assert_eq!(ip.as_deref(), Some("203.0.113.10"));
        assert!(note.is_empty());
    }
    use super::*;

    #[test]
    /// The built-in resolvers are DNS-over-HTTPS, not plain TCP. A plain tcp
    /// resolver opens a fresh connection through the tunnel for every lookup,
    /// which on a slow server made DNS the bottleneck: his own log shows 1.23 s
    /// and 7.33 s for single exchanges while the tunnel itself was fine.
    fn automatic_is_doh_inside_the_tunnel() {
        for r in [Resolver::Automatic, Resolver::Google, Resolver::Cloudflare] {
            let j = r.server_json();
            assert_eq!(j["type"], "https", "{r:?} is not DoH");
            assert_eq!(j["detour"], "proxy", "{r:?} is not inside the tunnel");
            assert_eq!(j["tag"], "remote");
            assert_eq!(
                j["domain_resolver"], "local",
                "{r:?} has to resolve its own hostname before the tunnel is up"
            );
            // sing-box builds the URL from server and path, so the server is a
            // hostname and nothing else: a whole URL here is what broke every
            // lookup in 1.168
            let host = j["server"].as_str().unwrap_or_default();
            assert!(!host.contains("://"), "{r:?} hands sing-box a URL: {host}");
            assert!(!host.contains('/'), "{r:?} hands sing-box a path: {host}");
            assert!(
                j["path"].as_str().unwrap_or_default().starts_with('/'),
                "{r:?} has no path, so sing-box would query the host root"
            );
        }
    }

    /// The bug 1.168 shipped, as a test over every built-in: the value sing-box
    /// receives as `server` is a hostname, never a URL. A URL there becomes
    /// `https://https://host/dns-query/dns-query` inside the core and every
    /// lookup fails with "invalid port".
    #[test]
    fn no_built_in_hands_sing_box_a_url() {
        for r in [
            Resolver::Automatic,
            Resolver::Google,
            Resolver::Cloudflare,
            Resolver::Custom("https://dns.quad9.net:443/dns-query".into()),
            Resolver::Custom("https://dns.google/dns-query".into()),
        ] {
            for j in [
                r.server_json(),
                r.server_json_opts(&DnsOpts::default()),
                r.server_json_opts(&DnsOpts { h3: true, ..Default::default() }),
            ] {
                let v = j["server"].as_str().unwrap_or_default();
                assert!(
                    !v.contains("://"),
                    "{r:?} emitted a URL as the server: {v} in {j}"
                );
            }
        }
    }

    /// The port in a URL goes to its own field, and a plain URL gets none.
    #[test]
    fn a_port_in_the_url_is_its_own_field() {
        let j = doh("https://dns.quad9.net:443/dns-query", None);
        assert_eq!(j["server"], "dns.quad9.net");
        assert_eq!(j["server_port"], 443);
        assert_eq!(j["path"], "/dns-query");
        let j = doh("https://cloudflare-dns.com/dns-query", None);
        assert_eq!(j["server"], "cloudflare-dns.com");
        assert_eq!(j["path"], "/dns-query");
        assert!(j.get("server_port").is_none(), "a plain URL invented a port");
        // a URL with no path still asks for a path, not the host root
        assert_eq!(doh("https://dns.google", None)["path"], "/dns-query");
    }

    #[test]
    fn presets_point_at_the_right_resolvers() {
        assert_eq!(Resolver::Google.server_json()["server"], "dns.google");
        assert_eq!(Resolver::Google.server_json()["path"], "/dns-query");
        assert_eq!(
            Resolver::Cloudflare.server_json()["server"],
            "cloudflare-dns.com"
        );
        assert_eq!(Resolver::Cloudflare.server_json()["path"], "/dns-query");
        assert_eq!(Resolver::Google.server_json()["detour"], "proxy");
    }

    #[test]
    fn custom_ip_goes_over_tcp() {
        let r = Resolver::Custom("9.9.9.9".into());
        assert_eq!(r.server_json()["type"], "tcp");
        assert_eq!(r.server_json()["server"], "9.9.9.9");
    }

    #[test]
    fn custom_doh_url_goes_over_https() {
        let r = Resolver::Custom("https://dns.google/dns-query".into());
        assert_eq!(r.server_json()["type"], "https");
        assert_eq!(r.server_json()["server"], "dns.google");
        assert_eq!(r.server_json()["path"], "/dns-query");
        assert_eq!(r.server_json()["detour"], "proxy");
    }

    #[test]
    fn validation_accepts_what_it_should() {
        assert_eq!(validate_input(" 1.1.1.1 ").unwrap(), "1.1.1.1");
        assert_eq!(validate_input("9.9.9.9").unwrap(), "9.9.9.9");
        assert!(validate_input("https://dns.google/dns-query").is_ok());
        assert!(validate_input("https://cloudflare-dns.com/dns-query").is_ok());
        assert!(validate_input("https://dns.quad9.net:443/dns-query").is_ok());
    }

    #[test]
    fn validation_rejects_garbage() {
        assert!(validate_input("").is_err());
        assert!(validate_input("   ").is_err());
        assert!(validate_input("dns.google").is_err());
        assert!(validate_input("999.1.1.1").is_err());
        assert!(validate_input("http://dns.google/dns-query").is_err());
        assert!(validate_input("https://").is_err());
        assert!(validate_input("https:///dns-query").is_err());
        assert!(validate_input("hello world").is_err());
    }

    #[test]
    fn stored_values_round_trip() {
        for r in [
            Resolver::Automatic,
            Resolver::Google,
            Resolver::Cloudflare,
            Resolver::Custom("9.9.9.9".into()),
            Resolver::Custom("https://dns.google/dns-query".into()),
        ] {
            assert_eq!(Resolver::from_stored(&r.to_stored()), r);
        }
    }

    #[test]
    fn a_corrupt_state_falls_back_to_automatic() {
        assert_eq!(Resolver::from_stored(""), Resolver::Automatic);
        assert_eq!(Resolver::from_stored("nonsense"), Resolver::Automatic);
        assert_eq!(
            Resolver::from_stored("custom:not a dns"),
            Resolver::Automatic
        );
    }

    /// A blocked DoH hostname does not stop the connect: a preset falls back to
    /// the address its operator publishes, with the name kept for the
    /// certificate, and a custom resolver keeps its name for the core to resolve.
    #[test]
    fn a_dns_host_that_will_not_resolve_falls_back_instead_of_refusing() {
        let (ip, note, failed) = fallback(&Resolver::Cloudflare, "cloudflare-dns.com", "no address");
        assert_eq!(ip.as_deref(), Some("1.1.1.1"), "the published address is used");
        assert!(failed.is_none(), "a preset never refuses the connect");
        assert!(note.contains("certificate is still checked"), "{note}");

        let (ip, note, failed) =
            fallback(&Resolver::Custom("https://dns.example/dns-query".into()), "dns.example", "no address");
        assert!(ip.is_none(), "nothing is invented for a custom resolver");
        assert!(failed.is_none(), "the core resolves it through the proxy instead of refusing");
        assert!(note.contains("through the proxy"), "{note}");
    }

    /// The address the app falls back to is the operator's own, and Google's is
    /// not Cloudflare's.
    #[test]
    fn each_preset_falls_back_to_its_own_address() {
        assert_eq!(known_doh_address(&Resolver::Automatic), Some("1.1.1.1"));
        assert_eq!(known_doh_address(&Resolver::Cloudflare), Some("1.1.1.1"));
        assert_eq!(known_doh_address(&Resolver::Google), Some("8.8.8.8"));
        assert_eq!(known_doh_address(&Resolver::Custom("1.2.3.4".into())), None);
    }
}
