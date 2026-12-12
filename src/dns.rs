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

    /// What the DNS probe should try to resolve through.
    pub fn probe_target(&self) -> &'static str {
        "example.com"
    }

    /// The `remote` entry of `dns.servers`.
    pub fn server_json(&self) -> Value {
        match self {
            Resolver::Automatic => plain(AUTO_ADDR),
            Resolver::Google => plain("8.8.8.8"),
            Resolver::Cloudflare => plain("1.1.1.1"),
            Resolver::Custom(v) if v.starts_with("https://") => json!({
                "type": "https",
                "tag": "remote",
                "server": v,
                "detour": "proxy",
                // the DoH hostname itself has to be resolved before the
                // tunnel is up, so let the system resolver do that one
                "domain_resolver": "local"
            }),
            Resolver::Custom(v) => plain(v),
        }
    }
}

/// The shapes the DNS section can take, as settings. Every one of them keeps
/// today's behaviour at its default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DnsOpts {
    /// plain resolvers: tcp (this app's default) or udp
    pub udp: bool,
    /// an https resolver over HTTP/3 instead of HTTP/2
    pub h3: bool,
    /// a fake address per name, so the tunnel carries the name itself
    pub fakeip: bool,
}

impl Default for DnsOpts {
    fn default() -> Self {
        DnsOpts {
            udp: false,
            h3: false,
            fakeip: false,
        }
    }
}

impl Resolver {
    /// The `remote` entry with the options applied. An option that does not fit
    /// the resolver is dropped rather than sent: h3 on something that is not an
    /// https URL would be a config the core refuses, and a refused config is a
    /// connection that never comes up.
    pub fn server_json_opts(&self, o: &DnsOpts) -> Value {
        match self {
            Resolver::Custom(v) if v.starts_with("https://") => json!({
                "type": if o.h3 { "h3" } else { "https" },
                "tag": "remote",
                "server": v,
                "detour": "proxy",
                // the DoH hostname itself has to be resolved before the
                // tunnel is up, so let the system resolver do that one
                "domain_resolver": "local"
            }),
            other => {
                let addr = match other {
                    Resolver::Automatic => AUTO_ADDR.to_string(),
                    Resolver::Google => "8.8.8.8".to_string(),
                    Resolver::Cloudflare => "1.1.1.1".to_string(),
                    Resolver::Custom(v) => v.clone(),
                };
                json!({
                    "type": if o.udp { "udp" } else { "tcp" },
                    "tag": "remote",
                    "server": addr,
                    "detour": "proxy"
                })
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

fn plain(addr: &str) -> Value {
    json!({
        "type": "tcp",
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
    use super::*;

    #[test]
    fn automatic_keeps_todays_behaviour() {
        let j = Resolver::Automatic.server_json();
        assert_eq!(j["type"], "tcp");
        assert_eq!(j["server"], "1.1.1.1");
        assert_eq!(j["detour"], "proxy");
        assert_eq!(j["tag"], "remote");
    }

    #[test]
    fn presets_point_at_the_right_resolvers() {
        assert_eq!(Resolver::Google.server_json()["server"], "8.8.8.8");
        assert_eq!(Resolver::Cloudflare.server_json()["server"], "1.1.1.1");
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
        assert_eq!(r.server_json()["server"], "https://dns.google/dns-query");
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
}
