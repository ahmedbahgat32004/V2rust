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
    /// This machine's own resolver, which is what the browser uses. It is the
    /// default: a tunnel whose names resolve a little less privately is a tunnel,
    /// and a DoH endpoint that the network blocks is no tunnel at all - on his
    /// network cloudflare-dns.com is a first-candidate block, and when it failed
    /// every connect failed while the browser worked.
    System,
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
            // "auto" was the value this app wrote for its own default, which was
            // Cloudflare's DoH. It is read as the machine's resolver now: it was
            // never a choice he made, and the default is the thing §2.2 moves.
            "" | "auto" | "system" => Resolver::System,
            "google" => Resolver::Google,
            "cloudflare" => Resolver::Cloudflare,
            _ => match s.strip_prefix("custom:") {
                Some(v) => {
                    let v = v.trim();
                    if validate_input(v).is_ok() {
                        Resolver::Custom(v.to_string())
                    } else {
                        Resolver::System
                    }
                }
                None => Resolver::System,
            },
        }
    }

    pub fn to_stored(&self) -> String {
        match self {
            Resolver::System => "system".to_string(),
            Resolver::Automatic => "cloudflare".to_string(),
            Resolver::Google => "google".to_string(),
            Resolver::Cloudflare => "cloudflare".to_string(),
            Resolver::Custom(v) => format!("custom:{v}"),
        }
    }

    /// The line a bundle or a page carries about a resolver that answers with no
    /// authentication, or `None` when the resolver is authenticated by TLS.
    ///
    /// A plain resolver is a question to an address and the answer is whatever
    /// comes back first, so anything on the path can forge it. That is a fact
    /// about the choice, and the window and the bundle say it rather than let a
    /// resolver setting read as a security decision. An https resolver is
    /// authenticated by TLS, and a warning there would be the same lie in the
    /// other direction.
    pub fn plain_line(&self) -> Option<String> {
        let what = match self {
            Resolver::System => "this machine's resolver".to_string(),
            // the window shows Automatic as System, and it is a plain question
            // to an address inside the tunnel: the tunnel hides the path, it
            // does not authenticate the answer
            Resolver::Automatic => format!("{AUTO_ADDR} inside the tunnel"),
            Resolver::Custom(v) => {
                let v = v.trim();
                if v.to_ascii_lowercase().starts_with("https://") {
                    return None;
                }
                v.to_string()
            }
            Resolver::Google | Resolver::Cloudflare => return None,
        };
        Some(format!(
            "{what}, plain UDP, unauthenticated - a response can be forged by anything on the path"
        ))
    }

    /// The address the user would recognise, for the summary card.
    pub fn summary(&self) -> String {
        match self {
            Resolver::System => "System · this machine's own resolver, what the browser uses".to_string(),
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
            Resolver::System => return None,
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
    /// The two DNS addresses from Settings, for the server's own name. Empty
    /// means not set: every path below is then exactly what it was.
    pub server_dns: ServerDns,
    /// The DoH server could not be looked up before the core started. The
    /// attempt falls back to this machine's own resolver rather than refusing the
    /// connect: a dead DoH endpoint is a reason for one less private attempt, not
    /// a reason for no tunnel.
    pub doh_failed: bool,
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
                    // the machine's own resolver, named as the core names it
                    Resolver::System => json!({ "type": "local", "tag": "remote" }),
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
        Resolver::System => None,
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
        Resolver::System => return String::new(),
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
        Resolver::System => None,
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
        Resolver::System => return (None, String::new(), None),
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

/// The two DNS addresses the user typed in Settings, used for the one name that
/// has to resolve before the tunnel exists: the server's own.
///
/// That lookup is the one that goes to whatever the machine's network hands out,
/// and on a network that filters DNS it is the one that fails. Two addresses he
/// types himself replace it. An empty pair leaves every path exactly as it was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerDns {
    pub primary: String,
    pub secondary: String,
}

/// The addresses that resolve the server's own name, from the one DNS setting.
///
/// The resolver choice governs both lookups now: what the tunnel asks, and the
/// one that has to happen before the tunnel exists. He read the old pair as one
/// setting and was right to - two controls that both say "DNS" and disagree is
/// a page that cannot be understood.
///
/// - System: the machine's own resolver, which is what an empty pair has always
///   meant. The two fields are not in play at all.
/// - Google and Cloudflare: their own plain addresses, because this lookup
///   happens before there is a tunnel to carry DoH. The tunnel's own DNS for
///   both is DoH, as it was.
/// - Custom: exactly the two fields, in the order they were typed.
pub fn server_name_dns(r: &Resolver, primary: &str, secondary: &str) -> ServerDns {
    match r {
        Resolver::System | Resolver::Automatic => ServerDns::new("", ""),
        Resolver::Google => ServerDns::new("8.8.8.8", "8.8.4.4"),
        Resolver::Cloudflare => ServerDns::new("1.1.1.1", "1.0.0.1"),
        Resolver::Custom(_) => ServerDns::new(primary, secondary),
    }
}

/// The resolvers the server's own name is tried through, in order.
///
/// The first entry is the one the choice names; the second is the machine's own,
/// and it is there because a network that answers one resolver and not another
/// is the ordinary case, not the exception. Without it, a named choice became
/// "cannot resolve the server's name" on a network that blocks that resolver -
/// a build that fixed four things and broke connecting.
///
/// The kill switch permits every address this list can ask, so what is asked and
/// what is let out are the same list and cannot disagree.
pub fn name_lookups(r: &Resolver, primary: &str, secondary: &str) -> Vec<ServerDns> {
    let named = server_name_dns(r, primary, secondary);
    if named.is_set() {
        // the machine's own resolver last: `is_set` false is what asks it
        vec![named, ServerDns::new("", "")]
    } else {
        vec![named]
    }
}

impl ServerDns {
    pub fn new(primary: &str, secondary: &str) -> ServerDns {
        ServerDns {
            primary: primary.trim().to_string(),
            secondary: secondary.trim().to_string(),
        }
    }

    /// Both fields empty means "not set", which is the only thing that leaves
    /// the resolver path untouched.
    pub fn is_set(&self) -> bool {
        !self.primary.trim().is_empty() || !self.secondary.trim().is_empty()
    }

    /// The addresses to try, in the order he gave them. A secondary identical to
    /// the primary is asked once.
    pub fn addrs(&self) -> Vec<String> {
        let mut v = Vec::new();
        let p = self.primary.trim();
        if !p.is_empty() {
            v.push(p.to_string());
        }
        let s = self.secondary.trim();
        if !s.is_empty() && s != p {
            v.push(s.to_string());
        }
        v
    }

    /// Which of the two an address was, for a log line he can read back.
    pub fn which(&self, addr: &str) -> &'static str {
        if self.primary.trim() == addr.trim() {
            "the primary DNS from Settings"
        } else if self.secondary.trim() == addr.trim() {
            "the secondary DNS from Settings"
        } else {
            "a DNS from Settings"
        }
    }

    pub fn summary(&self) -> String {
        match (self.primary.trim(), self.secondary.trim()) {
            ("", "") => "Not set: the machine's own resolver is used for the server's name".to_string(),
            (p, "") => p.to_string(),
            (p, s) => format!("{p} then {s}"),
        }
    }
}

/// A DNS server address as he would type it: an IP literal and nothing else. A
/// name here would need a resolver to resolve the resolver.
///
/// An empty string is not an error: it means "not set", which is what the field
/// looks like before he touches it.
pub fn validate_server_addr(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Ok(String::new());
    }
    if s.contains("://") {
        return Err(format!(
            "{s} is a web address, not a DNS server's address. Type an IP address like 9.9.9.9."
        ));
    }
    if s.contains(':') && s.parse::<IpAddr>().is_err() {
        return Err(format!(
            "{s} is not an IP address. A DNS server has no port here: type just the address, like 9.9.9.9."
        ));
    }
    match s.parse::<IpAddr>() {
        Ok(_) => Ok(s.to_string()),
        Err(_) => Err(format!(
            "{s} is not an IP address. Type one like 9.9.9.9, or an IPv6 address like 2620:fe::fe."
        )),
    }
}

/// Why a lookup through his own DNS did not produce an address. The two cases are
/// not the same sentence to him: one says the name is dead, the other says the
/// servers did not answer and the core can still try.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerDnsError {
    NoSuchName(String),
    NoAnswer(String),
}

/// Build a plain DNS query for `host`, type `qtype` (1 = A, 28 = AAAA).
fn dns_query(host: &str, id: u16, qtype: u16) -> Vec<u8> {
    let mut q = Vec::with_capacity(32);
    q.extend_from_slice(&id.to_be_bytes());
    q.extend_from_slice(&[0x01, 0x00]); // recursion desired
    q.extend_from_slice(&1u16.to_be_bytes()); // one question
    q.extend_from_slice(&[0, 0, 0, 0, 0, 0]); // no answer, authority, additional
    for label in host.trim_end_matches('.').split('.') {
        let b = label.as_bytes();
        let n = b.len().min(63);
        q.push(n as u8);
        q.extend_from_slice(&b[..n]);
    }
    q.push(0);
    q.extend_from_slice(&qtype.to_be_bytes());
    q.extend_from_slice(&1u16.to_be_bytes()); // class IN
    q
}

/// Step over a name, which may be a compression pointer, and return the offset
/// just past it.
/// The sentence a person reads, in the language the window is in.
///
/// Every failure this module reports is something he sees when a lookup does not
/// work, so each one goes through the table rather than reaching him in English at
/// the moment something is wrong.
fn say(en: &'static str) -> String {
    crate::lang::tr(en).to_string()
}

fn sayf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    crate::lang::trf(en, args)
}

fn skip_name(buf: &[u8], mut i: usize) -> Option<usize> {
    loop {
        let len = *buf.get(i)? as usize;
        if len == 0 {
            return Some(i + 1);
        }
        if len & 0xC0 == 0xC0 {
            // a pointer ends the name here, whatever it points at
            return Some(i + 2);
        }
        i += 1 + len;
    }
}

/// Read a name out of a question section, and the offset just past it.
///
/// A question's name is not compressed, so a pointer here is not a name: it is
/// either a malformed answer or an attempt to make the parser read somewhere else.
/// Both are refused rather than followed.
fn read_question_name(buf: &[u8], mut i: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    loop {
        let len = *buf.get(i)? as usize;
        if len == 0 {
            return Some((out.trim_end_matches('.').to_ascii_lowercase(), i + 1));
        }
        if len & 0xC0 == 0xC0 {
            return None;
        }
        let label = buf.get(i + 1..i + 1 + len)?;
        // a label is bytes, not text; anything that is not ASCII is not a name we
        // asked for
        let s = std::str::from_utf8(label).ok()?;
        if !s.is_ascii() {
            return None;
        }
        out.push_str(s);
        out.push('.');
        i += 1 + len;
    }
}

/// The addresses in a DNS answer, or the reason there are none.
fn dns_answers(
    buf: &[u8],
    id: u16,
    asked: &str,
    asked_type: u16,
) -> Result<Vec<IpAddr>, ServerDnsError> {
    if buf.len() < 12 {
        return Err(ServerDnsError::NoAnswer(say("the answer was too short to be DNS")));
    }
    if u16::from_be_bytes([buf[0], buf[1]]) != id {
        return Err(ServerDnsError::NoAnswer(say("the answer had a different query id")));
    }
    let flags = u16::from_be_bytes([buf[2], buf[3]]);
    if flags & 0x8000 == 0 {
        return Err(ServerDnsError::NoAnswer(say("the answer was not a response")));
    }
    let rcode = flags & 0x000F;
    let qd = u16::from_be_bytes([buf[4], buf[5]]) as usize;
    let an = u16::from_be_bytes([buf[6], buf[7]]) as usize;
    // The question is read and checked before any rcode is believed. An
    // NXDOMAIN that answers a different name - or a different record type - is
    // not an answer to this question: accepting it stops the attempt on this
    // resolver and reports "the name does not exist" for a name nobody asked
    // about, which is both wrong and exactly what a spoofed packet wants.
    // The answer has to be an answer to the question we asked. Without this a
    // server - or anything that can win the race to reply - answers with any name
    // it likes and the addresses go into the cache under the name we wanted, which
    // is the oldest trick in the plain-DNS book. Plain UDP has no authentication,
    // so this is the one check that costs nothing and closes the obvious door.
    if qd != 1 {
        return Err(ServerDnsError::NoAnswer(format!(
            "the answer carried {qd} questions, and exactly one was asked"
        )));
    }
    let mut i = 12;
    let (name, next) = read_question_name(buf, i)
        .ok_or_else(|| ServerDnsError::NoAnswer(say("the question was not a name")))?;
    i = next;
    let qtype = buf
        .get(i..i + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| ServerDnsError::NoAnswer(say("the question was cut short")))?;
    if name != asked.trim_end_matches('.').to_ascii_lowercase() {
        return Err(ServerDnsError::NoAnswer(
            "the answer was for a different name than the one asked".into(),
        ));
    }
    if qtype != asked_type {
        return Err(ServerDnsError::NoAnswer(
            "the answer was for a different record type than the one asked".into(),
        ));
    }
    // Now the answer is to our question, so its rcode is about our question.
    if rcode == 3 {
        return Err(ServerDnsError::NoSuchName("the name does not exist".into()));
    }
    if rcode != 0 {
        return Err(ServerDnsError::NoAnswer(sayf("the server answered with error code {}", &[&rcode])));
    }
    i += 4;
    let mut out = Vec::new();
    for _ in 0..an {
        i = skip_name(buf, i)
            .ok_or_else(|| ServerDnsError::NoAnswer(say("an answer was cut short")))?;
        let tail = buf
            .get(i..i + 10)
            .ok_or_else(|| ServerDnsError::NoAnswer(say("an answer was cut short")))?;
        let qtype = u16::from_be_bytes([tail[0], tail[1]]);
        let rdlen = u16::from_be_bytes([tail[8], tail[9]]) as usize;
        i += 10;
        let rdata = buf
            .get(i..i + rdlen)
            .ok_or_else(|| ServerDnsError::NoAnswer(say("an answer was cut short")))?;
        i += rdlen;
        match (qtype, rdlen) {
            (1, 4) => out.push(IpAddr::from([rdata[0], rdata[1], rdata[2], rdata[3]])),
            (28, 16) => {
                let mut b = [0u8; 16];
                b.copy_from_slice(rdata);
                out.push(IpAddr::from(b));
            }
            _ => {}
        }
    }
    Ok(out)
}

/// A query id that is not guessable from the clock.
///
/// It used to be the low sixteen bits of the clock's subsecond field, xored with
/// the record type - so the two queries of one lookup differed by two, and a
/// packet that arrived at the right microsecond could carry the id it wanted.
/// Plain UDP has no authentication, so the id is the only thing tying an answer
/// to a question: a counter mixed with the clock through splitmix64 is enough
/// to stop it being predictable from either.
pub fn next_query_id() -> u16 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static STATE: AtomicU64 = AtomicU64::new(0x243F_6A88_85A3_08D3);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    let mut x = STATE.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed) ^ nanos;
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    ((x >> 16) as u16) ^ (x as u16)
}

/// Ask one DNS server for a name, over UDP, with a cap on the wait.
///
/// UDP and not TCP: a plain query is one packet each way, and a network that
/// filters DNS usually still passes it to a server he chose. The query is built
/// here rather than through the system resolver, which is the point: the system
/// resolver is the thing that does not answer on his network.
pub fn ask_server(
    server: &str,
    host: &str,
    cap: std::time::Duration,
) -> Result<Vec<IpAddr>, ServerDnsError> {
    ask_at(server, 53, host, cap)
}

/// The same ask, at a port of the caller's choosing: the port a DNS server
/// listens on is 53 and is not something to configure, but a test has to put a
/// responder somewhere it is allowed to bind.
pub fn ask_at(
    server: &str,
    port: u16,
    host: &str,
    cap: std::time::Duration,
) -> Result<Vec<IpAddr>, ServerDnsError> {
    let ip: IpAddr = server
        .trim()
        .parse()
        .map_err(|_| ServerDnsError::NoAnswer(sayf("{} is not an IP address", &[&server])))?;
    let mut last = ServerDnsError::NoAnswer(sayf("{} did not answer", &[&server]));
    for qtype in [1u16, 28u16] {
        let id = next_query_id();
        let sock = match std::net::UdpSocket::bind(("0.0.0.0", 0)) {
            Ok(s) => s,
            Err(e) => {
                return Err(ServerDnsError::NoAnswer(sayf("could not open a socket: {}", &[&e])))
            }
        };
        let dest = std::net::SocketAddr::new(ip, port);
        if let Err(e) = sock.connect(dest) {
            return Err(ServerDnsError::NoAnswer(sayf("{} could not be reached: {}", &[&server, &e])));
        }
        let _ = sock.set_read_timeout(Some(cap));
        if let Err(e) = sock.send(&dns_query(host, id, qtype)) {
            return Err(ServerDnsError::NoAnswer(sayf("{} could not be reached: {}", &[&server, &e])));
        }
        let mut buf = [0u8; 1232];
        match sock.recv(&mut buf) {
            Ok(n) => match dns_answers(&buf[..n], id, host, qtype) {
                Ok(v) if !v.is_empty() => return Ok(v),
                Ok(_) => last = ServerDnsError::NoAnswer(sayf("{} answered with no address", &[&server])),
                Err(e) => {
                    // "does not exist" is the one answer worth stopping on: a
                    // second server cannot make the name exist
                    if matches!(e, ServerDnsError::NoSuchName(_)) {
                        return Err(e);
                    }
                    last = e;
                }
            },
            Err(_) => {
                last = ServerDnsError::NoAnswer(format!(
                    "{server} did not answer within {} ms",
                    cap.as_millis()
                ))
            }
        }
    }
    Err(last)
}

/// Resolve the server's name through the DNS addresses from Settings, primary
/// first, and say in one line which of them answered.
pub fn resolve_name(
    host: &str,
    dns: &ServerDns,
    cap: std::time::Duration,
) -> Result<(IpAddr, String), ServerDnsError> {
    resolve_name_at(host, dns, 53, cap)
}

/// The same, at a port of the caller's choosing, for a test that cannot bind 53.
pub fn resolve_name_at(
    host: &str,
    dns: &ServerDns,
    port: u16,
    cap: std::time::Duration,
) -> Result<(IpAddr, String), ServerDnsError> {
    let addrs = dns.addrs();
    if addrs.is_empty() {
        return Err(ServerDnsError::NoAnswer("no DNS address is set in Settings".into()));
    }
    let mut last = ServerDnsError::NoAnswer("no DNS address answered".into());
    for server in &addrs {
        match ask_at(server, port, host, cap) {
            Ok(found) => {
                // IPv4 first: the tunnel refuses IPv6 for everything else, so a
                // dual-stack answer that puts IPv6 first would send the dial
                // down the family nothing else uses
                let pick = found
                    .iter()
                    .find(|a| a.is_ipv4())
                    .or_else(|| found.first())
                    .copied()
                    .ok_or_else(|| {
                        ServerDnsError::NoAnswer(sayf("{} answered with no address", &[&server]))
                    })?;
                return Ok((
                    pick,
                    format!(
                        "server: {host} is {pick} (looked up through {}, {server})",
                        dns.which(server)
                    ),
                ));
            }
            Err(ServerDnsError::NoSuchName(_)) => {
                return Err(ServerDnsError::NoSuchName(format!(
                    "{host} does not exist, according to {server}, {}.",
                    dns.which(server)
                )))
            }
            Err(e) => last = e,
        }
    }
    Err(match last {
        ServerDnsError::NoSuchName(s) => ServerDnsError::NoSuchName(s),
        ServerDnsError::NoAnswer(s) => ServerDnsError::NoAnswer(format!(
            "neither DNS address in Settings answered for {host} ({s})."
        )),
    })
}

#[cfg(test)]
mod tests {

    /// A response with one question and no answers, built by hand: the tests
    /// below are about what the reader does with it, not about the network.
    fn response(id: u16, rcode: u16, name: &str, qtype: u16) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(&id.to_be_bytes());
        b.extend_from_slice(&(0x8000u16 | rcode).to_be_bytes()); // a response, this rcode
        b.extend_from_slice(&1u16.to_be_bytes()); // one question
        b.extend_from_slice(&0u16.to_be_bytes()); // no answers
        b.extend_from_slice(&0u16.to_be_bytes());
        b.extend_from_slice(&0u16.to_be_bytes());
        for label in name.split('.') {
            b.push(label.len() as u8);
            b.extend_from_slice(label.as_bytes());
        }
        b.push(0);
        b.extend_from_slice(&qtype.to_be_bytes());
        b.extend_from_slice(&1u16.to_be_bytes()); // IN
        b
    }

    /// A spoofed NXDOMAIN is not an answer to this question.
    ///
    /// The branch used to return NoSuchName for rcode 3 before reading the
    /// question at all, so one forged packet naming a different domain stopped
    /// the attempt on this resolver and put "the name does not exist" in front
    /// of the user for a name nobody asked about.
    #[test]
    fn a_mismatched_nxdomain_is_ignored() {
        let id = 0x1234;
        let buf = response(id, 3, "attacker.example", 1);
        match dns_answers(&buf, id, "real.example", 1) {
            Err(ServerDnsError::NoAnswer(_)) => {}
            Err(other) => panic!("a mismatched NXDOMAIN was believed: {other:?}"),
            Ok(v) => panic!("a mismatched NXDOMAIN produced addresses: {v:?}"),
        }
        // and the same answer with a different record type is ignored too
        let buf = response(id, 3, "real.example", 28);
        match dns_answers(&buf, id, "real.example", 1) {
            Err(ServerDnsError::NoAnswer(_)) => {}
            other => panic!("an NXDOMAIN for another record type was believed: {other:?}"),
        }
    }

    /// A matching NXDOMAIN is an answer, and the reason it gives is the right
    /// one: the name really does not exist, so the next resolver is not asked.
    #[test]
    fn a_matching_nxdomain_is_accepted_as_no_such_name() {
        let id = 0x4321;
        let buf = response(id, 3, "gone.example", 1);
        match dns_answers(&buf, id, "gone.example", 1) {
            Err(ServerDnsError::NoSuchName(_)) => {}
            other => panic!("a matching NXDOMAIN was not taken as no such name: {other:?}"),
        }
    }

    /// The id is not the clock's low bits xored with the record type any more:
    /// the two queries of one lookup used to differ by exactly two, and a packet
    /// that arrived at the right microsecond could carry the id it wanted.
    ///
    /// A sixteen-bit id collides by chance - 500 draws over 65,536 expect about
    /// two - so this counts and compares against a line, instead of asserting
    /// zero. It asserted zero until 1.236's windows run drew one and failed on
    /// nothing: a real generator hits "differs by two" about 0.008 times in 500
    /// draws, and the defect this guards hit it in almost every pair, so the line
    /// sits where chance cannot reach and the defect cannot miss.
    #[test]
    fn query_ids_are_not_predictable_from_the_clock_or_the_type() {
        let mut seen = std::collections::HashSet::new();
        let mut last = next_query_id();
        let mut off_by_two = 0;
        let mut repeated = 0;
        for _ in 0..500 {
            let id = next_query_id();
            if id == last {
                repeated += 1;
            }
            if id ^ last == 2 {
                off_by_two += 1;
            }
            seen.insert(id);
            last = id;
        }
        assert!(
            off_by_two <= 2,
            "{off_by_two} of 499 consecutive ids differed by exactly the record type's two: the id \
             is the clock's low bits xored with the type again"
        );
        assert!(
            repeated <= 2,
            "{repeated} of 499 consecutive ids were the same one: that is a constant, not a draw"
        );
        assert!(
            seen.len() > 480,
            "only {} distinct ids in 500 draws, which is a clock or a constant, not a generator",
            seen.len()
        );
    }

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
            Resolver::System,
            Resolver::Google,
            Resolver::Cloudflare,
            Resolver::Custom("9.9.9.9".into()),
            Resolver::Custom("https://dns.google/dns-query".into()),
        ] {
            assert_eq!(Resolver::from_stored(&r.to_stored()), r);
        }
    }

    #[test]
    fn a_corrupt_state_falls_back_to_the_systems_own_resolver() {
        assert_eq!(Resolver::from_stored(""), Resolver::System);
        assert_eq!(Resolver::from_stored("nonsense"), Resolver::System);
        assert_eq!(Resolver::from_stored("custom:not a dns"), Resolver::System);
    }

    /// The default resolver is this machine's own, not a DoH endpoint.
    ///
    /// On his network cloudflare-dns.com is a first-candidate block, and while it
    /// was the default every connect failed while the browser worked. The stored
    /// value "auto" was this app's own default, never a choice he made, and it
    /// reads as the machine's resolver now; "cloudflare" is what a DoH choice
    /// stores, so a choice he makes stays a choice.
    #[test]
    fn the_default_resolver_is_the_machines_own_and_doh_is_a_choice() {
        for stored in ["", "auto", "system"] {
            assert_eq!(Resolver::from_stored(stored), Resolver::System, "{stored:?}");
        }
        let st = crate::store::AppState::default();
        assert_eq!(
            Resolver::from_stored(&st.dns),
            Resolver::System,
            "a fresh state file does not default to a DoH endpoint"
        );
        let entry = Resolver::from_stored(&st.dns).server_json_opts(&DnsOpts::default());
        assert_eq!(entry["type"], json!("local"), "{entry}");
        assert_eq!(entry["tag"], json!("remote"), "{entry}");
        assert_eq!(Resolver::Cloudflare.to_stored(), "cloudflare");
        assert_eq!(Resolver::from_stored("cloudflare"), Resolver::Cloudflare);
        assert_eq!(Resolver::Google.to_stored(), "google");
        assert_eq!(Resolver::System.to_stored(), "system");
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

    // ---- the two DNS addresses from Settings -------------------------------

    use std::net::{IpAddr, Ipv4Addr, UdpSocket};
    use std::time::Duration;

    /// Answer one query, then stop. The answer names the question with a
    /// compression pointer, which is what a real server sends and what the
    /// parser has to step over.
    fn answer_once(sock: UdpSocket, ip: Option<IpAddr>, rcode: u8) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            let (n, from) = match sock.recv_from(&mut buf) {
                Ok(v) => v,
                Err(_) => return,
            };
            let _ = n;
            let mut i = 12;
            loop {
                let l = buf[i] as usize;
                if l == 0 {
                    i += 1;
                    break;
                }
                if l & 0xC0 == 0xC0 {
                    i += 2;
                    break;
                }
                i += 1 + l;
            }
            let qend = i + 4;
            let mut r = Vec::new();
            r.extend_from_slice(&buf[0..2]);
            r.extend_from_slice(&[0x81, 0x80 | rcode]);
            r.extend_from_slice(&[0, 1]);
            r.extend_from_slice(&[0, if ip.is_some() { 1 } else { 0 }]);
            r.extend_from_slice(&[0, 0, 0, 0]);
            r.extend_from_slice(&buf[12..qend]);
            if let Some(a) = ip {
                r.extend_from_slice(&[0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 60]);
                match a {
                    IpAddr::V4(v4) => {
                        r.extend_from_slice(&[0, 4]);
                        r.extend_from_slice(&v4.octets());
                    }
                    IpAddr::V6(v6) => {
                        r.extend_from_slice(&[0, 16]);
                        r.extend_from_slice(&v6.octets());
                    }
                }
            }
            let _ = sock.send_to(&r, from);
        })
    }

    /// The query this app sends is a real DNS question, and the answer to it is
    /// read back as an address.
    #[test]
    fn a_dns_server_he_typed_answers_the_servers_name() {
        let sock = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let port = sock.local_addr().unwrap().port();
        let h = answer_once(sock, Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9))), 0);
        let got = super::ask_at("127.0.0.1", port, "gr6.example.com", Duration::from_millis(600));
        h.join().unwrap();
        assert_eq!(
            got,
            Ok(vec![IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9))]),
            "the address the server gave is the address the app uses"
        );
    }

    /// Primary first. When it does not answer, the secondary is asked and the
    /// line says which of the two answered, so his log answers it for him.
    #[test]
    fn the_primary_is_asked_first_and_the_secondary_answers_when_it_does_not() {
        // the secondary's socket first, to learn a free port both can share
        let secondary = UdpSocket::bind(("127.0.0.2", 0)).unwrap();
        let port = secondary.local_addr().unwrap().port();
        let h = answer_once(secondary, Some(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7))), 0);
        // a primary that is listening and never answers: bound, held, silent
        let _silent = UdpSocket::bind(("127.0.0.1", port)).unwrap();
        let pair = super::ServerDns::new("127.0.0.1", "127.0.0.2");
        let got = super::resolve_name_at("gr6.example.com", &pair, port, Duration::from_millis(150));
        h.join().unwrap();
        let (ip, line) = got.expect("the secondary answered, so there is an address");
        assert_eq!(ip, IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7)));
        assert!(line.contains("the secondary DNS from Settings"), "{line}");
        assert!(line.contains("198.51.100.7"), "the line names the address: {line}");
    }

    /// And when the primary answers, the line says so - the other half of the
    /// same sentence, so "which one was used" is never a guess.
    #[test]
    fn a_primary_that_answers_is_named_as_the_one_that_answered() {
        let primary = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let port = primary.local_addr().unwrap().port();
        let h = answer_once(primary, Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 11))), 0);
        let pair = super::ServerDns::new("127.0.0.1", "127.0.0.2");
        let got = super::resolve_name_at("gr6.example.com", &pair, port, Duration::from_millis(300));
        h.join().unwrap();
        let (ip, line) = got.expect("the primary answered");
        assert_eq!(ip, IpAddr::V4(Ipv4Addr::new(203, 0, 113, 11)));
        assert!(line.contains("the primary DNS from Settings"), "{line}");
    }

    /// "No such host" is a different answer from "nobody answered", and only the
    /// second one leaves the core a way forward.
    #[test]
    fn a_name_that_does_not_exist_is_not_the_same_as_silence() {
        let sock = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let port = sock.local_addr().unwrap().port();
        let h = answer_once(sock, None, 3);
        let pair = super::ServerDns::new("127.0.0.1", "127.0.0.2");
        let got = super::resolve_name_at("dead.invalid", &pair, port, Duration::from_millis(200));
        h.join().unwrap();
        match got {
            Err(super::ServerDnsError::NoSuchName(line)) => {
                assert!(line.contains("does not exist"), "{line}");
                assert!(line.contains("dead.invalid"), "the sentence names the name: {line}");
            }
            other => panic!("a nonexistent name is not silence: {other:?}"),
        }
    }

    /// Two addresses that do not answer give one sentence naming both, and no
    /// invented address.
    #[test]
    fn two_silent_servers_give_a_sentence_and_no_address() {
        let a = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let port = a.local_addr().unwrap().port();
        let _b = UdpSocket::bind(("127.0.0.2", port)).unwrap();
        let pair = super::ServerDns::new("127.0.0.1", "127.0.0.2");
        let got = super::resolve_name_at("gr6.example.com", &pair, port, Duration::from_millis(120));
        match got {
            Err(super::ServerDnsError::NoAnswer(line)) => {
                assert!(line.contains("neither DNS address in Settings answered"), "{line}");
                assert!(line.contains("gr6.example.com"), "{line}");
            }
            other => panic!("silence is not an address: {other:?}"),
        }
    }

    /// What the fields accept: an address, IPv4 or IPv6, and empty for not set.
    /// Anything else is refused with a sentence rather than dropped quietly.
    #[test]
    fn the_dns_fields_take_an_address_and_refuse_everything_else() {
        assert_eq!(super::validate_server_addr(" 8.8.8.8 "), Ok("8.8.8.8".to_string()));
        assert_eq!(super::validate_server_addr("1.1.1.1"), Ok("1.1.1.1".to_string()));
        assert_eq!(super::validate_server_addr("2620:fe::fe"), Ok("2620:fe::fe".to_string()));
        assert_eq!(super::validate_server_addr(""), Ok(String::new()), "empty is not set");
        for bad in ["dns.google", "1.1.1.1:53", "https://dns.google/dns-query", "8.8.8", "1.1.1.300"] {
            let e = match super::validate_server_addr(bad) {
                Err(e) => e,
                Ok(v) => panic!("{bad} must be refused, but was accepted as {v:?}"),
            };
            assert!(e.contains(bad), "the sentence names what was typed: {e}");
        }
    }

    /// An empty pair is not set, and it is the only thing that leaves the
    /// resolver path exactly as it was.
    #[test]
    fn an_empty_pair_is_not_set_and_a_filled_one_is() {
        assert!(!super::ServerDns::new("", " ").is_set());
        assert!(super::ServerDns::new("8.8.8.8", "").is_set());
        assert_eq!(super::ServerDns::new("8.8.8.8", "8.8.8.8").addrs(), vec!["8.8.8.8".to_string()]);
        assert_eq!(
            super::ServerDns::new("8.8.8.8", "1.1.1.1").addrs(),
            vec!["8.8.8.8".to_string(), "1.1.1.1".to_string()]
        );
        assert!(super::ServerDns::new("", "").summary().contains("Not set"));
        assert_eq!(super::ServerDns::new("8.8.8.8", "1.1.1.1").summary(), "8.8.8.8 then 1.1.1.1");
    }
    /// A named choice is tried first and the machine's own resolver after it: a
    /// network that blocks 1.1.1.1 must not become "cannot resolve the server's
    /// name", and the machine's resolver is the one that network clearly answers.
    #[test]
    fn the_name_is_tried_through_the_choice_and_then_this_machine() {
        let l = name_lookups(&Resolver::Cloudflare, "8.8.8.8", "");
        assert_eq!(l.len(), 2, "no fallback: a blocked resolver would refuse the connect");
        assert_eq!(l[0].addrs(), vec!["1.1.1.1".to_string(), "1.0.0.1".to_string()]);
        assert!(!l[1].is_set(), "the fallback must be this machine's own resolver");

        // Custom: his two fields, then the machine's own
        let c = name_lookups(&Resolver::Custom("1.1.1.1".into()), "9.9.9.9", "1.0.0.1");
        assert_eq!(c[0].addrs(), vec!["9.9.9.9".to_string(), "1.0.0.1".to_string()]);
        assert!(!c[1].is_set());

        // System asks the machine and nothing else: there is nothing to fall back to
        let s = name_lookups(&Resolver::System, "8.8.8.8", "8.8.4.4");
        assert_eq!(s.len(), 1);
        assert!(!s[0].is_set());
    }

    /// One setting, both lookups. Before this, the resolver decided the tunnel's
    /// DNS and the two fields decided the server's name, so a page could read
    /// "Cloudflare" while 8.8.8.8 resolved the server.
    #[test]
    fn the_resolver_choice_also_decides_how_the_server_name_is_resolved() {
        let sys = server_name_dns(&Resolver::System, "8.8.8.8", "8.8.4.4");
        assert!(!sys.is_set(), "System must leave the machine's own resolver alone");
        assert!(sys.addrs().is_empty());
        // the old "auto" value reads as System
        assert!(!server_name_dns(&Resolver::Automatic, "8.8.8.8", "").is_set());

        assert_eq!(
            server_name_dns(&Resolver::Google, "", "").addrs(),
            vec!["8.8.8.8".to_string(), "8.8.4.4".to_string()]
        );
        assert_eq!(
            server_name_dns(&Resolver::Cloudflare, "", "").addrs(),
            vec!["1.1.1.1".to_string(), "1.0.0.1".to_string()]
        );
        // Custom is exactly the two fields, in his order
        assert_eq!(
            server_name_dns(&Resolver::Custom("1.1.1.1".into()), "9.9.9.9", "1.0.0.1").addrs(),
            vec!["9.9.9.9".to_string(), "1.0.0.1".to_string()]
        );
        // and the fields are not consulted for a named choice, whatever is left
        // in them from before
        assert_eq!(
            server_name_dns(&Resolver::Google, "9.9.9.9", "1.0.0.1").addrs(),
            vec!["8.8.8.8".to_string(), "8.8.4.4".to_string()]
        );
    }
}

#[cfg(test)]
mod question_tests {
    use super::*;

    /// A reply carrying one A record for `name`, with the question section written
    /// as `asked`: the two differ in the tests that matter.
    fn reply(id: u16, asked: &str, name: &str, qtype: u16, addr: [u8; 4]) -> Vec<u8> {
        let mut v = dns_query(asked, id, qtype);
        v[2] = 0x81; // response, recursion available
        v[3] = 0x80;
        v[6] = 0;
        v[7] = 1; // one answer
        // answer: a pointer to the question's name, type, class, ttl, length, address
        v.extend_from_slice(&[0xC0, 0x0C]);
        v.extend_from_slice(&qtype.to_be_bytes());
        v.extend_from_slice(&1u16.to_be_bytes());
        v.extend_from_slice(&60u32.to_be_bytes());
        v.extend_from_slice(&4u16.to_be_bytes());
        v.extend_from_slice(&addr);
        let _ = name;
        v
    }

    #[test]
    fn an_answer_to_the_question_we_asked_is_read() {
        let v = reply(7, "example.com", "example.com", 1, [192, 0, 2, 5]);
        let got = dns_answers(&v, 7, "example.com", 1).expect("the answer should be read");
        assert_eq!(got, vec!["192.0.2.5".parse::<IpAddr>().unwrap()]);
        // case and a trailing dot are not a different name
        assert!(dns_answers(&v, 7, "Example.COM.", 1).is_ok());
    }

    #[test]
    fn an_answer_for_another_name_is_refused() {
        // the defect this pins: the reply is well formed, the id matches, and the
        // question in it is a name nobody asked about
        let v = reply(7, "attacker.test", "attacker.test", 1, [203, 0, 113, 9]);
        let err = dns_answers(&v, 7, "example.com", 1).expect_err("a different name must be refused");
        assert!(
            format!("{err:?}").contains("different name"),
            "refused for the wrong reason: {err:?}"
        );
    }

    #[test]
    fn an_answer_of_another_record_type_is_refused() {
        let v = reply(7, "example.com", "example.com", 28, [192, 0, 2, 5]);
        let err = dns_answers(&v, 7, "example.com", 1).expect_err("a different type must be refused");
        assert!(format!("{err:?}").contains("different record type"), "{err:?}");
    }

    #[test]
    fn a_reply_with_no_question_or_with_two_is_refused() {
        let mut v = reply(7, "example.com", "example.com", 1, [192, 0, 2, 5]);
        v[4] = 0;
        v[5] = 0;
        assert!(dns_answers(&v, 7, "example.com", 1).is_err());
        let mut two = reply(7, "example.com", "example.com", 1, [192, 0, 2, 5]);
        two[5] = 2;
        assert!(dns_answers(&two, 7, "example.com", 1).is_err());
    }

    #[test]
    fn a_compressed_question_name_is_refused_rather_than_followed() {
        // a pointer where a question's name should be: either broken or an attempt
        // to make the parser read somewhere else
        let mut v = dns_query("example.com", 7, 1);
        v[2] = 0x81;
        v[3] = 0x80;
        v[12] = 0xC0;
        v[13] = 0x0C;
        assert!(dns_answers(&v, 7, "example.com", 1).is_err());
    }
}
