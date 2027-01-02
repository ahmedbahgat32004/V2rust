//! Parsing of share links (vless / vmess / trojan / ss) and of Xray client
//! config files into a single `Server` shape the rest of the app understands.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Server {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub uuid: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub method: String,
    /// The SIP003 plugin the core wraps this shadowsocks stream in, by name:
    /// "v2ray-plugin" or "obfs-local". Empty is a plain shadowsocks server.
    /// The plugin is where a shadowsocks server gets a transport and TLS at
    /// all: the core's shadowsocks outbound has neither of its own.
    #[serde(default)]
    pub plugin: String,
    /// The plugin's own options, kept as the one string the link carried:
    /// "tls;host=example.com;path=/ws". The core parses this string itself, so
    /// it is stored and handed over exactly, and the editor shows it as it is.
    #[serde(default)]
    pub plugin_opts: String,
    #[serde(default)]
    pub alter_id: u16,
    /// none | tls | reality
    #[serde(default)]
    pub security: String,
    /// tcp | ws | grpc | h2 | kcp | quic | xhttp
    #[serde(default)]
    pub network: String,
    #[serde(default)]
    pub path: String,
    /// early-data length from `?ed=N` in the WebSocket path, kept apart from
    /// the path itself: the core takes it as `max_early_data`, and a path with
    /// the query still on it is a path the server may not match
    #[serde(default)]
    pub ed: u16,
    /// carry several streams over one tunnel connection. Off by default and
    /// per server, because a server that does not carry mux breaks completely:
    /// the connection comes up and then every stream dies.
    #[serde(default)]
    pub mux: bool,
    /// split the TLS ClientHello across records. Off by default and per
    /// server: it is a way around a middlebox that dislikes the handshake, and
    /// on a server or a path that does not need it, it only adds work.
    #[serde(default)]
    pub fragment: bool,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub sni: String,
    #[serde(default)]
    pub alpn: String,
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default)]
    pub flow: String,
    #[serde(default)]
    pub pbk: String,
    #[serde(default)]
    pub sid: String,
    #[serde(default)]
    pub service_name: String,
    /// the original share link, kept so the row can be shown/exported
    #[serde(default)]
    pub raw: String,
    /// the subscription this server came from. Empty when the user added it
    /// himself, which is also what tells a refresh that this record is his.
    #[serde(default)]
    pub sub_id: Option<String>,
    /// Imported from a locked link: the address is in the record because the
    /// dial needs it, and it is never shown. See `shown_address`.
    #[serde(default)]
    pub locked: bool,
    /// the link this record was imported from, hashed. A refresh replaces the
    /// record with the same hash instead of adding a second copy, and the hash
    /// is stable across refreshes of the same subscription.
    #[serde(default)]
    pub sub_key: String,
    /// When this record entered the list, in seconds since the epoch. Written
    /// once, when it is added; a subscription refresh keeps the date it had.
    /// Zero on a file written before this existed, which sorts it with the
    /// oldest - the truth for a record that has been there all along.
    #[serde(default)]
    pub added: u64,
    /// The profile this server is in, by name. Empty is `Unfiled`, which is
    /// where every server in a file written before profiles existed lands: a
    /// field the old file does not have reads as empty, so nothing is lost and
    /// nothing has to be migrated.
    #[serde(default)]
    pub profile: String,
}

/// Whether a protocol is TLS by its own definition, so a server of it saved
/// without a TLS choice is still a TLS server.
///
/// One rule, in one place, because it was in three and only one of them was
/// right: the link parser defaulted trojan to TLS, `normalize` set it for an
/// empty field, and the form and the config builder did not - so a trojan
/// server typed in by hand could be saved with no TLS at all and the outbound
/// then carried no TLS block, which no server accepts.
pub fn tls_implied(protocol: &str) -> bool {
    protocol.trim().eq_ignore_ascii_case("trojan")
}

impl Server {
    /// What makes this the same server across edits to other records, a
    /// reordering, or a delete somewhere else in the list. A reading is kept
    /// under this, so it survives all of those and only goes when the record it
    /// describes actually changes. The name is left out on purpose: renaming a
    /// server does not change what a request through it would do.
    /// Identity of the *connection* this server builds, not just of its
    /// address. It keys the latency cache and the "this config already passed
    /// the core's check" cache, so a field that changes what the core dials has
    /// to be in here: an edit that only changes the SNI, or the reality key, or
    /// the flow, builds a different connection and must not be answered with
    /// the previous one's cached result.
    pub fn key(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            self.protocol,
            self.address,
            self.port,
            self.uuid,
            self.password,
            self.method,
            self.plugin,
            self.plugin_opts,
            self.network,
            self.path,
            self.security,
            self.sni,
            self.host,
            self.pbk,
            self.sid,
            self.flow,
            self.alpn,
            self.fingerprint,
            self.ed,
            self.mux,
            self.fragment
        )
    }

    /// The same identity `key` builds, hashed as it is walked instead of
    /// formatted first.
    ///
    /// `key` formats twenty-one fields into a string, and the list asks for it
    /// once per server per frame - 2,680 allocations a frame on his list. The
    /// hash has to be the hash of the same bytes, because the last-used map is
    /// keyed by it and a different answer would silently empty the column; a
    /// test holds the two together.
    pub fn key_hash(&self) -> u64 {
        fn eat(h: &mut u64, s: &str) {
            for b in s.as_bytes() {
                *h ^= *b as u64;
                *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for (i, part) in [
            self.protocol.as_str(),
            self.address.as_str(),
        ]
        .iter()
        .enumerate()
        {
            if i > 0 {
                eat(&mut h, "|");
            }
            eat(&mut h, part);
        }
        eat(&mut h, "|");
        let mut port = [0u8; 5];
        let digits = {
            use std::io::Write;
            let mut cursor = std::io::Cursor::new(&mut port[..]);
            let _ = write!(cursor, "{}", self.port);
            cursor.position() as usize
        };
        eat(&mut h, std::str::from_utf8(&port[..digits]).unwrap_or(""));
        for part in [
            self.uuid.as_str(),
            self.password.as_str(),
            self.method.as_str(),
            self.plugin.as_str(),
            self.plugin_opts.as_str(),
            self.network.as_str(),
            self.path.as_str(),
            self.security.as_str(),
            self.sni.as_str(),
            self.host.as_str(),
            self.pbk.as_str(),
            self.sid.as_str(),
            self.flow.as_str(),
            self.alpn.as_str(),
            self.fingerprint.as_str(),
        ] {
            eat(&mut h, "|");
            eat(&mut h, part);
        }
        // ed and mux are not strings in the record, and `key` formats them as
        // numbers and a bool: the same text, written the same way
        eat(&mut h, "|");
        let mut ed = [0u8; 5];
        let digits = {
            use std::io::Write;
            let mut cursor = std::io::Cursor::new(&mut ed[..]);
            let _ = write!(cursor, "{}", self.ed);
            cursor.position() as usize
        };
        eat(&mut h, std::str::from_utf8(&ed[..digits]).unwrap_or(""));
        eat(&mut h, "|");
        eat(&mut h, if self.mux { "true" } else { "false" });
        eat(&mut h, "|");
        eat(&mut h, if self.fragment { "true" } else { "false" });
        h
    }

    /// The fields a person reads or the core is handed, with every character
    /// that can change how a line looks removed. The original link is not
    /// touched: it is what a re-import parses, and cleaning it would change what
    /// the server becomes. Secrets are not touched either - they are never drawn.
    pub fn clean_text(&mut self) {
        for f in [
            &mut self.name,
            &mut self.protocol,
            &mut self.address,
            &mut self.host,
            &mut self.sni,
            &mut self.alpn,
            &mut self.network,
            &mut self.path,
            &mut self.security,
            &mut self.service_name,
            &mut self.fingerprint,
            &mut self.flow,
        ] {
            if !crate::fields::is_clean(f) {
                *f = crate::fields::clean(f);
            }
        }
    }

    pub fn normalize(&mut self) {
        self.clean_text();
        // a path that carries `?ed=N` means early data, not a query string
        let (path, ed) = split_early_data(&self.path);
        self.path = path;
        if ed > 0 {
            self.ed = ed;
        }
        if self.network.is_empty() {
            self.network = "tcp".to_string();
        }
        if self.security.is_empty() {
            // Trojan has no plaintext mode: its first bytes are a hashed
            // password and a CONNECT request inside a TLS session. The link
            // parser has always known this (`parse_link`, "trojan is TLS by
            // default; only an explicit security=none turns it off"); this is
            // the same rule for a server typed in by hand, where an empty field
            // used to become "none" and the outbound then carried no TLS block
            // at all - a config the server can only drop.
            self.security = if tls_implied(&self.protocol) {
                "tls".to_string()
            } else {
                "none".to_string()
            };
        }
        if self.fingerprint.is_empty() && self.security != "none" {
            self.fingerprint = "chrome".to_string();
        }
        if self.sni.is_empty() {
            self.sni = if !self.host.is_empty() {
                self.host.clone()
            } else {
                self.address.clone()
            };
        }
        if self.name.trim().is_empty() {
            self.name = format!("{}:{}", self.address, self.port);
        }
        self.sync_plugin();
    }

    /// Keep the transport and TLS a shadowsocks server shows in step with the
    /// plugin that really carries them.
    ///
    /// The core's shadowsocks outbound has no `transport` and no `tls` field:
    /// a shadowsocks stream gets a WebSocket and a TLS session only inside a
    /// plugin, and the plugin is configured by one options string. So the two
    /// fields this app has always shown - the transport and the security - are
    /// a reading of that string for a shadowsocks server, not a second place
    /// the connection is decided. Written once, here, so the list, the editor,
    /// the log line and the config builder cannot disagree.
    ///
    /// A server with no plugin is left exactly as it is: a TLS field with no
    /// plugin is the combination `vpn::check_supported` refuses, and a value
    /// quietly cleared here would hide the reason from the sentence that names
    /// it.
    pub fn sync_plugin(&mut self) {
        if self.protocol != "shadowsocks" {
            return;
        }
        let plugin = self.plugin.trim().to_ascii_lowercase();
        if plugin.is_empty() {
            return;
        }
        match plugin.as_str() {
            // v2ray-plugin carries the stream inside a WebSocket, and TLS is
            // one of its own options: `tls` on its own switches it on
            "v2ray-plugin" => {
                self.network = "ws".to_string();
                self.security = if plugin_tls(&self.plugin_opts) {
                    "tls".to_string()
                } else {
                    "none".to_string()
                };
            }
            // obfs-local only disguises the stream: no WebSocket, no TLS
            _ => {
                self.network = "tcp".to_string();
                self.security = "none".to_string();
            }
        }
    }

    pub fn summary(&self) -> String {
        let net = if self.network.is_empty() { "tcp" } else { self.network.as_str() };
        let sec = if self.security.is_empty() || self.security == "none" {
            String::new()
        } else {
            format!(" · {}", self.security)
        };
        format!(
            "{} · {}:{} · {}{}",
            self.protocol,
            self.shown_address(),
            self.port,
            net,
            sec
        )
    }

    /// The address as a person may see it. A locked server was shared with the
    /// address hidden, so every screen, log line and copied string goes through
    /// this: the record keeps the address because the dial needs it, and nothing
    /// that a person reads gets it.
    pub fn shown_address(&self) -> &str {
        if self.locked {
            "address hidden"
        } else {
            self.address.as_str()
        }
    }

    /// The same for a place that wants it owned, such as a row's subtitle.
    pub fn shown_host(&self) -> String {
        self.shown_address().to_string()
    }

    /// Whether this record may be edited, copied, re-shared or exported. A
    /// locked one may only be connected to and deleted.
    pub fn may_show_address(&self) -> bool {
        !self.locked
    }

    /// "(VMESS + WS + TLS)" for the server card.
    pub fn protocol_line(&self) -> String {
        let mut parts = vec![self.protocol.to_uppercase()];
        // the plugin is the only place a shadowsocks server has a transport
        // and TLS at all, so it is named on the card where they are
        if !self.plugin.trim().is_empty() {
            parts.push(self.plugin.trim().to_uppercase());
        }
        if !self.network.is_empty() {
            parts.push(self.network.to_uppercase());
        }
        if !self.security.is_empty() && self.security != "none" {
            parts.push(self.security.to_uppercase());
        }
        format!("({})", parts.join(" + "))
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.address.trim().is_empty() {
            return Err(say("server address is empty"));
        }
        if self.port == 0 {
            return Err(say(
                "the port is missing: the address needs :port after it, and it is never filled in for you",
            ));
        }
        match self.protocol.as_str() {
            "vless" | "vmess" => {
                if self.uuid.trim().is_empty() {
                    return Err(sayf("{} needs an id", &[&self.protocol]));
                }
            }
            "trojan" => {
                if self.password.is_empty() {
                    return Err(say("trojan needs a password"));
                }
            }
            "shadowsocks" => {
                if self.method.is_empty() || self.password.is_empty() {
                    return Err(say("shadowsocks needs a method and a password"));
                }
            }
            "custom" => {}
            other => return Err(sayf("unsupported protocol {}", &[&other])),
        }
        // Whether the bundled core can carry this transport is
        // `vpn::check_supported`'s question, not this one's: this function only
        // says whether the server has the fields its own protocol needs.
        Ok(())
    }
}

/// The sentence a person reads, in the language the window is in.
///
/// Every failure here is what he sees when a link will not parse: the sentence
/// names the protocol, or the missing field, or the thing to fix. A window that
/// spoke Arabic until a link failed was the defect this exists to close.
fn say(en: &'static str) -> String {
    crate::lang::tr(en).to_string()
}

fn sayf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    crate::lang::trf(en, args)
}

pub fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        return Err(say("empty base64"));
    }
    let mut t = cleaned.replace('-', "+").replace('_', "/");
    t = t.trim_end_matches('=').to_string();
    while !t.len().is_multiple_of(4) {
        t.push('=');
    }
    STANDARD
        .decode(t.as_bytes())
        .map_err(|e| sayf("bad base64: {}", &[&e]))
}

fn hexval(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

pub fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hexval(b[i + 1]), hexval(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Percent-decoding, repeated until the value stops changing.
///
/// A share link can carry a path that was encoded twice. `path=%252panel`
/// decodes once to `%2panel` and once more to `/panel`, which is the
/// path the server was configured with; stopping at one round leaves the
/// literal `%2f` in the request target and the server refuses it. The loop is
/// bounded and stops as soon as a round changes nothing, so a value that holds
/// a real `%` is left as it is.
pub fn pct_decode_deep(s: &str) -> String {
    let mut cur = pct_decode(s);
    for _ in 0..3 {
        if !cur.contains('%') {
            break;
        }
        let next = pct_decode(&cur);
        if next == cur {
            break;
        }
        cur = next;
    }
    cur
}

fn split_frag(s: &str) -> (&str, Option<&str>) {
    match s.split_once('#') {
        Some((a, b)) => (a, Some(b)),
        None => (s, None),
    }
}

fn split_query(s: &str) -> (&str, Option<&str>) {
    match s.split_once('?') {
        Some((a, b)) => (a, Some(b)),
        None => (s, None),
    }
}

fn query_map(q: Option<&str>) -> HashMap<String, String> {
    let mut m = HashMap::new();
    if let Some(q) = q {
        for pair in q.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (k, v) = match pair.split_once('=') {
                Some((k, v)) => (k, v),
                None => (pair, ""),
            };
            m.insert(k.to_ascii_lowercase(), pct_decode_deep(v));
        }
    }
    m
}

/// The digits at the start of `s`, ignoring whatever follows them. An empty or
/// non-numeric start is 0, which the callers treat as "no port given" instead
/// of guessing one.
fn leading_digits(s: &str) -> u16 {
    let digits: String = s
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u16>().unwrap_or(0)
}

/// The address and port from a link's `host:port` part.
///
/// The port is the digits that follow the last colon and nothing else. Some
/// link generators write `host:8443/` or `host:8443/?path`, and parsing that
/// whole tail as a number fails; that used to fall back to 443, which sends
/// the connection to a different port and a different place on the CDN. 0
/// means no port was given, and the caller says so rather than defaulting.
fn split_host_port(hp: &str) -> (String, u16) {
    let hp = hp.trim();
    if let Some(stripped) = hp.strip_prefix('[') {
        if let Some(end) = stripped.find(']') {
            let host = stripped[..end].to_string();
            let rest = &stripped[end + 1..];
            return (host, leading_digits(rest.trim_start_matches(':')));
        }
    }
    match hp.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), leading_digits(p)),
        None => (hp.to_string(), 0),
    }
}

fn js(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// A link that says `flow=none` means "no flow": it is normalised to empty on
/// import so nothing downstream has to know about the placeholder, and it is
/// never written back into a link or a core config.
pub fn clean_flow(f: &str) -> String {
    let t = f.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("none") {
        String::new()
    } else {
        t.to_string()
    }
}

/// Split a WebSocket path into the path the server matches and the early-data
/// length a link can carry on it: `/ray?ed=2048` is path `/ray` and 2048 bytes
/// of early data. The two go to different keys in the config, so they are
/// separated here, once, where the link is read.
pub fn split_early_data(path: &str) -> (String, u16) {
    match path.split_once("?ed=") {
        Some((p, rest)) => {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            (p.to_string(), digits.parse::<u16>().unwrap_or(0))
        }
        None => (path.to_string(), 0),
    }
}

/// Split a SIP003 `plugin=` value into the plugin's name and its options:
/// `v2ray-plugin;tls;host=x;path=/y` is `"v2ray-plugin"` and
/// `"tls;host=x;path=/y"`. The options stay one string, exactly as the link
/// carried them, because that is the string the core parses itself.
///
/// The newer shape some clients write, `plugin=v2ray-plugin;mode=websocket;…`,
/// splits the same way: `mode=websocket` is one more option, and websocket is
/// what the plugin does when no mode is named.
///
/// Both halves are cleaned of characters that can change how a line looks: they
/// are drawn in the editor and written into a config, and a newline in either
/// would be a line neither the app nor the core wrote.
pub fn split_plugin(value: &str) -> (String, String) {
    let v = value.trim();
    if v.is_empty() {
        return (String::new(), String::new());
    }
    let (name, opts) = match v.split_once(';') {
        Some((name, opts)) => (name, opts),
        None => (v, ""),
    };
    (
        crate::fields::clean(name.trim()),
        crate::fields::clean(opts.trim()),
    )
}

/// One option out of a SIP003 options string: the value of `key`, or `None`
/// when the string does not carry it.
///
/// The core's own parser splits on `;` and `=`, and a key with no `=` is a flag
/// that is on - that is why `tls` alone means TLS. This reads the same shape,
/// so the sentence a person reads and the config the core is given agree about
/// what the options say.
pub fn plugin_option(opts: &str, key: &str) -> Option<String> {
    for part in opts.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        match part.split_once('=') {
            Some((k, v)) if k.trim().eq_ignore_ascii_case(key) => {
                return Some(v.trim().to_string())
            }
            None if part.eq_ignore_ascii_case(key) => return Some("1".to_string()),
            _ => {}
        }
    }
    None
}

/// Whether the plugin's options switch TLS on. The core reads the key being
/// there as the answer, whatever it is set to, and so does this.
pub fn plugin_tls(opts: &str) -> bool {
    plugin_option(opts, "tls").is_some()
}

pub fn parse_link(link: &str) -> Result<Server, String> {
    let s = link.trim();
    let low = s.to_ascii_lowercase();
    let mut srv = if low.starts_with("vmess://") {
        parse_vmess(s)?
    } else if low.starts_with("vless://") {
        parse_vless(s)?
    } else if low.starts_with("trojan://") {
        parse_trojan(s)?
    } else if low.starts_with("ss://") {
        parse_ss(s)?
    } else if low.starts_with("socks://") || low.starts_with("socks5://") {
        return Err(say("SOCKS upstream links are not supported yet"));
    } else if low.starts_with("hysteria") || low.starts_with("hy2://") || low.starts_with("tuic") {
        // The core can do these; this build of it cannot. The QUIC part is
        // left out to keep the download small, and saying "a different core" is
        // wrong in a way that sends the user looking for the wrong thing.
        return Err(say(
            "Hysteria and TUIC links need the QUIC part of the core, and this build leaves it out: it adds 5.3 MB to the exe and 2.5 MB to the zip. The core itself supports them; this build is what does not.",
        ));
    } else {
        return Err(say("Not a link I can read. Supported: vless://, vmess://, trojan://, ss://"));
    };
    srv.raw = s.to_string();
    srv.normalize();
    Ok(srv)
}

fn parse_vmess(link: &str) -> Result<Server, String> {
    let body = &link[8..];
    let body = body.split('#').next().unwrap_or(body).trim();
    let raw = b64_decode(body)?;
    let txt = String::from_utf8(raw).map_err(|_| say("vmess link is not base64 JSON"))?;
    let v: Value = serde_json::from_str(&txt).map_err(|_| say("vmess link JSON is malformed"))?;

    let address = js(&v, "add");
    if address.is_empty() {
        return Err(say("vmess link has no address"));
    }
    let port: u16 = js(&v, "port")
        .parse()
        .map_err(|_| say("vmess link has a bad port"))?;
    let id = js(&v, "id");
    if id.is_empty() {
        return Err(say("vmess link has no id"));
    }
    let tls = js(&v, "tls").to_ascii_lowercase();
    let security = if tls == "tls" || tls == "reality" {
        tls
    } else {
        "none".to_string()
    };
    let net = js(&v, "net").to_ascii_lowercase();
    let mut host = js(&v, "host");
    let path = js(&v, "path");
    // vmess links often put several hosts in `host`, separated by commas
    if let Some(first) = host.split(',').next() {
        host = first.trim().to_string();
    }
    let alter_id = js(&v, "aid").parse::<u16>().unwrap_or(0);
    Ok(Server {
        name: js(&v, "ps"),
        protocol: "vmess".to_string(),
        address,
        port,
        uuid: id,
        alter_id,
        security,
        network: if net.is_empty() { "tcp".to_string() } else { net },
        path,
        host,
        sni: js(&v, "sni"),
        alpn: js(&v, "alpn"),
        fingerprint: js(&v, "fp"),
        ..Default::default()
    })
}

fn parse_vless(link: &str) -> Result<Server, String> {
    let rest = &link[8..];
    let (main, frag) = split_frag(rest);
    let (body, query) = split_query(main);
    let (userinfo, hostport) = body
        .rsplit_once('@')
        .ok_or_else(|| say("vless link is missing '@'"))?;
    let uuid = pct_decode(userinfo);
    if uuid.is_empty() {
        return Err(say("vless link has no id"));
    }
    let (address, port) = split_host_port(hostport);
    if port == 0 {
        return Err(sayf(
            "the vless link has no port: put it right after the address, as in {}:443",
            &[&address],
        ));
    }
    let q = query_map(query);
    let security = q
        .get("security")
        .cloned()
        .unwrap_or_else(|| "none".to_string())
        .to_ascii_lowercase();
    let network = q
        .get("type")
        .cloned()
        .unwrap_or_else(|| "tcp".to_string())
        .to_ascii_lowercase();
    Ok(Server {
        name: frag.map(pct_decode).unwrap_or_default(),
        protocol: "vless".to_string(),
        address,
        port,
        uuid,
        security,
        network,
        path: q.get("path").cloned().unwrap_or_default(),
        host: q.get("host").cloned().unwrap_or_default(),
        sni: q.get("sni").cloned().unwrap_or_default(),
        alpn: q.get("alpn").cloned().unwrap_or_default(),
        fingerprint: q.get("fp").cloned().unwrap_or_default(),
        flow: clean_flow(&q.get("flow").cloned().unwrap_or_default()),
        pbk: q.get("pbk").cloned().unwrap_or_default(),
        sid: q.get("sid").cloned().unwrap_or_default(),
        service_name: q.get("servicename").cloned().unwrap_or_default(),
        ..Default::default()
    })
}

fn parse_trojan(link: &str) -> Result<Server, String> {
    let rest = &link[9..];
    let (main, frag) = split_frag(rest);
    let (body, query) = split_query(main);
    let (userinfo, hostport) = body
        .rsplit_once('@')
        .ok_or_else(|| say("trojan link is missing '@'"))?;
    let password = pct_decode(userinfo);
    if password.is_empty() {
        return Err(say("trojan link has no password"));
    }
    let (address, port) = split_host_port(hostport);
    if port == 0 {
        return Err(sayf(
            "the trojan link has no port: put it right after the address, as in {}:443",
            &[&address],
        ));
    }
    let q = query_map(query);
    // trojan is TLS by default; only an explicit security=none turns it off
    let security = q
        .get("security")
        .cloned()
        .unwrap_or_else(|| "tls".to_string())
        .to_ascii_lowercase();
    let network = q
        .get("type")
        .cloned()
        .unwrap_or_else(|| "tcp".to_string())
        .to_ascii_lowercase();
    Ok(Server {
        name: frag.map(pct_decode).unwrap_or_default(),
        protocol: "trojan".to_string(),
        address,
        port,
        password,
        security,
        network,
        path: q.get("path").cloned().unwrap_or_default(),
        host: q.get("host").cloned().unwrap_or_default(),
        sni: q.get("sni").cloned().unwrap_or_default(),
        alpn: q.get("alpn").cloned().unwrap_or_default(),
        fingerprint: q.get("fp").cloned().unwrap_or_default(),
        service_name: q.get("servicename").cloned().unwrap_or_default(),
        ..Default::default()
    })
}

fn parse_ss(link: &str) -> Result<Server, String> {
    let rest = &link[5..];
    let (main, frag) = split_frag(rest);
    let (body, query) = split_query(main);
    let body = body.trim();
    // Two shapes: ss://base64(method:password)@host:port  and  ss://base64(method:password@host:port)
    let inner: String = if body.contains('@') {
        body.to_string()
    } else {
        String::from_utf8_lossy(&b64_decode(body)?).to_string()
    };
    let (userinfo, hostport) = inner
        .rsplit_once('@')
        .ok_or_else(|| say("ss link is malformed"))?;
    let creds = if userinfo.contains(':') {
        pct_decode(userinfo)
    } else {
        String::from_utf8_lossy(&b64_decode(userinfo)?).to_string()
    };
    let (method, password) = creds
        .split_once(':')
        .ok_or_else(|| say("ss link is missing method:password"))?;
    let (address, port) = split_host_port(hostport);
    if port == 0 {
        return Err(sayf(
            "the ss link has no port: put it right after the address, as in {}:8388",
            &[&address],
        ));
    }
    let q = query_map(query);
    // The SIP003 plugin, which is the only way a shadowsocks link carries a
    // transport, a Host header or TLS: `plugin=v2ray-plugin;tls;host=…`. The
    // query is decoded the same way every other link value is, and the options
    // keep the order and spelling the link gave them.
    let (plugin, plugin_opts) = split_plugin(&q.get("plugin").cloned().unwrap_or_default());
    Ok(Server {
        name: frag.map(pct_decode).unwrap_or_default(),
        protocol: "shadowsocks".to_string(),
        address,
        port,
        method: method.trim().to_string(),
        password: password.to_string(),
        plugin,
        plugin_opts,
        security: "none".to_string(),
        network: "tcp".to_string(),
        ..Default::default()
    })
}

/// Pull every server out of a full Xray client config.
pub fn servers_from_config(v: &Value) -> Vec<Server> {
    let mut out = Vec::new();
    let list = v
        .get("outbounds")
        .and_then(|o| o.as_array())
        .cloned()
        .unwrap_or_default();
    for ob in list {
        if let Some(mut s) = server_from_outbound(&ob) {
            s.normalize();
            out.push(s);
        }
    }
    out
}

fn server_from_outbound(ob: &Value) -> Option<Server> {
    let protocol = ob.get("protocol").and_then(|p| p.as_str())?.to_string();
    let settings = ob.get("settings")?;
    let tag = ob.get("tag").and_then(|t| t.as_str()).unwrap_or("").to_string();
    let stream = ob.get("streamSettings");

    let (address, port, uuid, password, method, flow, alter_id) = match protocol.as_str() {
        "vless" | "vmess" => {
            let node = settings.get("vnext")?.as_array()?.first()?.clone();
            let user = node
                .get("users")
                .and_then(|u| u.as_array())
                .and_then(|u| u.first())
                .cloned()
                .unwrap_or(Value::Null);
            (
                node.get("address").and_then(|a| a.as_str())?.to_string(),
                node.get("port").and_then(|p| p.as_u64()).unwrap_or(0) as u16,
                user.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string(),
                String::new(),
                String::new(),
                clean_flow(user.get("flow").and_then(|f| f.as_str()).unwrap_or("")),
                user.get("alterId").and_then(|a| a.as_u64()).unwrap_or(0) as u16,
            )
        }
        "trojan" | "shadowsocks" => {
            let node = settings.get("servers")?.as_array()?.first()?.clone();
            (
                node.get("address").and_then(|a| a.as_str())?.to_string(),
                node.get("port").and_then(|p| p.as_u64()).unwrap_or(0) as u16,
                String::new(),
                node.get("password").and_then(|p| p.as_str()).unwrap_or("").to_string(),
                node.get("method").and_then(|m| m.as_str()).unwrap_or("").to_string(),
                String::new(),
                0,
            )
        }
        _ => return None,
    };

    let network = stream
        .and_then(|s| s.get("network"))
        .and_then(|n| n.as_str())
        .unwrap_or("tcp")
        .to_string();
    let security = stream
        .and_then(|s| s.get("security"))
        .and_then(|n| n.as_str())
        .unwrap_or("none")
        .to_string();
    let sni = stream
        .and_then(|s| s.get("tlsSettings"))
        .and_then(|t| t.get("serverName"))
        .and_then(|n| n.as_str())
        .or_else(|| {
            stream
                .and_then(|s| s.get("realitySettings"))
                .and_then(|t| t.get("serverName"))
                .and_then(|n| n.as_str())
        })
        .unwrap_or("")
        .to_string();
    let path = stream
        .and_then(|s| s.get("wsSettings"))
        .and_then(|w| w.get("path"))
        .and_then(|p| p.as_str())
        .unwrap_or("")
        .to_string();
    let host = stream
        .and_then(|s| s.get("wsSettings"))
        .and_then(|w| w.get("headers"))
        .and_then(|h| h.get("Host"))
        .and_then(|p| p.as_str())
        .unwrap_or("")
        .to_string();
    let service_name = stream
        .and_then(|s| s.get("grpcSettings"))
        .and_then(|g| g.get("serviceName"))
        .and_then(|p| p.as_str())
        .unwrap_or("")
        .to_string();

    let mut srv = Server {
        name: if tag.is_empty() {
            format!("{address}:{port}")
        } else {
            tag
        },
        protocol: if protocol == "shadowsocks" {
            "shadowsocks".to_string()
        } else {
            protocol
        },
        address,
        port,
        uuid,
        password,
        method,
        alter_id,
        security,
        network,
        path,
        host,
        sni,
        flow,
        service_name,
        ..Default::default()
    };
    srv.normalize();
    Some(srv)
}

/// Servers out of a sing-box config: the shape this app writes itself, and the
/// one a sing-box user is most likely to paste. Only the outbound types this
/// app can build are taken; anything else is left for the caller to report.
pub fn servers_from_singbox(v: &Value) -> Vec<Server> {
    let mut out = Vec::new();
    let Some(list) = v.get("outbounds").and_then(|o| o.as_array()) else {
        return out;
    };
    for ob in list {
        let ty = ob.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let protocol = match ty {
            "vless" | "vmess" | "trojan" | "shadowsocks" => ty,
            _ => continue,
        };
        let Some(address) = ob.get("server").and_then(|s| s.as_str()) else {
            continue;
        };
        let port = ob.get("server_port").and_then(|p| p.as_u64()).unwrap_or(0) as u16;
        if address.is_empty() || port == 0 {
            continue;
        }
        let mut s = Server {
            name: ob
                .get("tag")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string(),
            protocol: protocol.to_string(),
            address: address.to_string(),
            port,
            ..Default::default()
        };
        let text = |k: &str| -> String {
            ob.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
        };
        match protocol {
            "vless" => {
                s.uuid = text("uuid");
                s.flow = text("flow");
            }
            "vmess" => {
                s.uuid = text("uuid");
                s.alter_id = ob.get("alter_id").and_then(|x| x.as_u64()).unwrap_or(0) as u16;
                s.method = {
                    let m = text("security");
                    if m.is_empty() { "auto".to_string() } else { m }
                };
            }
            "trojan" => s.password = text("password"),
            _ => {
                s.method = text("method");
                s.password = text("password");
            }
        }
        if let Some(tls) = ob.get("tls") {
            if tls.get("enabled").and_then(|b| b.as_bool()).unwrap_or(false) {
                s.security = "tls".into();
                s.sni = tls
                    .get("server_name")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                if let Some(u) = tls.get("utls") {
                    if u.get("enabled").and_then(|b| b.as_bool()).unwrap_or(false) {
                        s.fingerprint = u
                            .get("fingerprint")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                    }
                }
                if let Some(a) = tls.get("alpn").and_then(|x| x.as_array()) {
                    s.alpn = a
                        .iter()
                        .filter_map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(",");
                }
                if let Some(r) = tls.get("reality") {
                    if r.get("enabled").and_then(|b| b.as_bool()).unwrap_or(false) {
                        s.security = "reality".into();
                        s.pbk = r
                            .get("public_key")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                        s.sid = r
                            .get("short_id")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                    }
                }
            }
        }
        // A trojan outbound whose config left the tls block out is still a
        // trojan server: the protocol has no plaintext mode, so an import that
        // dropped the block must not turn into a server that can never connect.
        // Only an explicit security of none is left alone, and `check_supported`
        // refuses that one with the fix in the sentence.
        if s.security.is_empty() && tls_implied(&s.protocol) {
            s.security = "tls".to_string();
        }
        if let Some(tr) = ob.get("transport") {
            let t = tr.get("type").and_then(|x| x.as_str()).unwrap_or("tcp");
            s.network = match t {
                "ws" => {
                    s.path = tr.get("path").and_then(|x| x.as_str()).unwrap_or("/").to_string();
                    if let Some(h) = tr.get("headers") {
                        s.host = h
                            .get("Host")
                            .or_else(|| h.get("host"))
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                    }
                    "ws".to_string()
                }
                "grpc" => {
                    s.service_name = tr
                        .get("service_name")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    "grpc".to_string()
                }
                "http" => {
                    s.path = tr.get("path").and_then(|x| x.as_str()).unwrap_or("/").to_string();
                    "h2".to_string()
                }
                "httpupgrade" => {
                    s.path = tr.get("path").and_then(|x| x.as_str()).unwrap_or("/").to_string();
                    if let Some(h) = tr.get("host").and_then(|x| x.as_str()) {
                        s.host = h.to_string();
                    } else if let Some(h) = tr.get("headers") {
                        s.host = h
                            .get("Host")
                            .or_else(|| h.get("host"))
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string();
                    }
                    "httpupgrade".to_string()
                }
                _ => "tcp".to_string(),
            };
        }
        out.push(s);
    }
    out
}

/// Import a full Xray/v2ray client config file. The server is taken out of it
/// and nothing else is: this app builds its own config, so the file's routing,
/// inbounds and other settings do not come along, and the caller says so in the
/// log rather than letting the user believe they did.
pub fn import_config_file(text: &str) -> Result<Vec<Server>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    let servers = servers_from_config(&v);
    if servers.is_empty() {
        return Err(say("no vless/vmess/trojan/shadowsocks outbound found in that config"));
    }
    Ok(servers)
}

fn pct(s: &str) -> String {
    s.replace('%', "%25")
        .replace(' ', "%20")
        .replace('#', "%23")
        .replace('&', "%26")
}

/// Everything but the unreserved characters, percent-encoded. A SIP003 plugin
/// value is one query value made of `;`, `=` and `/`, and every one of those
/// has to travel encoded or the link's own parser would read the options as
/// query keys.
fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Turn a stored server back into a share link, for the copy button.
/// The original link is reused when we still have it, because that keeps every
/// option the user pasted; otherwise the fields are re-encoded.
pub fn to_link(s: &Server) -> Result<String, String> {
    let raw = s.raw.trim();
    if raw.contains("://") {
        return Ok(raw.to_string());
    }
    let net = if s.network.is_empty() {
        "tcp"
    } else {
        s.network.as_str()
    };
    let sec = if s.security.is_empty() {
        "none"
    } else {
        s.security.as_str()
    };
    match s.protocol.as_str() {
        "vmess" => {
            let o = serde_json::json!({
                "v": "2",
                "ps": s.name,
                "add": s.address,
                "port": s.port.to_string(),
                "id": s.uuid,
                "aid": s.alter_id.to_string(),
                "scy": "auto",
                "net": net,
                "type": "none",
                "host": s.host,
                "path": s.path,
                "tls": if sec == "none" { "" } else { sec },
                "sni": s.sni,
                "alpn": s.alpn,
                "fp": s.fingerprint
            });
            use base64::Engine as _;
            let body = serde_json::to_vec(&o).map_err(|e| e.to_string())?;
            let b = base64::engine::general_purpose::STANDARD.encode(body);
            Ok(format!("vmess://{b}"))
        }
        "vless" => {
            let mut q = vec![format!("security={sec}"), format!("type={net}")];
            if !s.host.is_empty() {
                q.push(format!("host={}", pct(&s.host)));
            }
            if !s.path.is_empty() {
                q.push(format!("path={}", pct(&s.path)));
            }
            if !s.sni.is_empty() {
                q.push(format!("sni={}", pct(&s.sni)));
            }
            if !s.fingerprint.is_empty() {
                q.push(format!("fp={}", pct(&s.fingerprint)));
            }
            if !s.flow.is_empty() {
                q.push(format!("flow={}", pct(&s.flow)));
            }
            if !s.pbk.is_empty() {
                q.push(format!("pbk={}", pct(&s.pbk)));
            }
            if !s.sid.is_empty() {
                q.push(format!("sid={}", pct(&s.sid)));
            }
            Ok(format!(
                "vless://{}@{}:{}?{}#{}",
                s.uuid,
                s.address,
                s.port,
                q.join("&"),
                pct(&s.name)
            ))
        }
        "trojan" => {
            let pw = if s.password.is_empty() {
                s.uuid.as_str()
            } else {
                s.password.as_str()
            };
            let mut q = vec![format!("security={sec}"), format!("type={net}")];
            if !s.host.is_empty() {
                q.push(format!("host={}", pct(&s.host)));
            }
            if !s.path.is_empty() {
                q.push(format!("path={}", pct(&s.path)));
            }
            if !s.sni.is_empty() {
                q.push(format!("sni={}", pct(&s.sni)));
            }
            Ok(format!(
                "trojan://{}@{}:{}?{}#{}",
                pw,
                s.address,
                s.port,
                q.join("&"),
                pct(&s.name)
            ))
        }
        // "shadowsocks" is what the parser stores, "ss" is what a hand-written
        // record can say: both are the same protocol, and a server edited in
        // the form has no raw link left to hand back, so this arm is the only
        // way it can be copied at all.
        "ss" | "shadowsocks" => {
            use base64::Engine as _;
            let cred = format!("{}:{}", s.method, s.password);
            let b = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(cred.as_bytes());
            // The plugin rides in the query, as one value: name, then its own
            // options separated by `;`. Written back exactly as it is stored,
            // so a server that came in from a link goes out as the same server.
            let mut out = format!("ss://{}@{}:{}", b, s.address, s.port);
            let plugin = s.plugin.trim();
            if !plugin.is_empty() {
                let opts = s.plugin_opts.trim();
                let value = if opts.is_empty() {
                    plugin.to_string()
                } else {
                    format!("{plugin};{opts}")
                };
                out.push_str(&format!("?plugin={}", pct_encode(&value)));
            }
            out.push('#');
            out.push_str(&pct(&s.name));
            Ok(out)
        }
        other => Err(sayf("a {} server cannot be exported as a link", &[&other])),
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;

    /// Trojan has no plaintext mode. A server typed in by hand, whose TLS field
    /// was left empty, used to become "none" - and the outbound then carried no
    /// TLS block at all. The link parser has always known the rule; this is the
    /// same rule on the manual path.
    #[test]
    fn a_trojan_server_typed_in_by_hand_is_tls_unless_it_says_otherwise() {
        let mut t = Server {
            protocol: "trojan".into(),
            address: "t.example.com".into(),
            port: 443,
            password: "hunter2".into(),
            ..Default::default()
        };
        t.normalize();
        assert_eq!(t.security, "tls", "a hand-typed trojan server saved without TLS");
        // an explicit none is the user's choice and stays
        let mut n = Server {
            protocol: "trojan".into(),
            address: "t.example.com".into(),
            port: 443,
            password: "hunter2".into(),
            security: "none".into(),
            ..Default::default()
        };
        n.normalize();
        assert_eq!(n.security, "none");
        // and every other protocol keeps the old default
        let mut v = Server {
            protocol: "vless".into(),
            address: "v.example.com".into(),
            port: 443,
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            ..Default::default()
        };
        v.normalize();
        assert_eq!(v.security, "none");
    }

    fn srv(protocol: &str) -> Server {
        Server {
            name: "Test".into(),
            protocol: protocol.into(),
            address: "example.com".into(),
            port: 443,
            uuid: "11111111-2222-3333-4444-555555555555".into(),
            password: "pw".into(),
            method: "aes-256-gcm".into(),
            network: "ws".into(),
            path: "/ws".into(),
            host: "example.com".into(),
            security: "tls".into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_double_encoded_path_decodes_to_the_path_the_user_types() {
        // a link whose path is /panel, encoded, the link carries it encoded
        // twice as %252fpanel, and the value must end up as /panel,
        // not as the literal /%2fpanel
        let link = "vless://11111111-2222-3333-4444-555555555555@example.com:8443\
                    ?encryption=none&security=tls&sni=example.com&fp=chrome&type=ws\
                    &host=example.com&path=%252fpanel#srv";
        let s = parse_link(link).unwrap();
        assert_eq!(s.path, "/panel");
        assert_eq!(s.alpn, "");
        // and the same arithmetic with a different name: %252f is a doubled
        // %2f, which decodes to /, so this one is /node
        let short = "vless://11111111-2222-3333-4444-555555555555@example.com:8443\
                     ?security=tls&type=ws&path=%252fnode";
        assert_eq!(parse_link(short).unwrap().path, "/node");
    }

    #[test]
    fn a_single_encoded_path_is_not_decoded_twice_into_nothing() {
        let link = "vless://11111111-2222-3333-4444-555555555555@example.com:443\
                    ?security=tls&type=ws&path=%2Fws";
        assert_eq!(parse_link(link).unwrap().path, "/ws");
        let plain = "vless://11111111-2222-3333-4444-555555555555@example.com:443\
                     ?security=tls&type=ws&path=/wsnode";
        assert_eq!(parse_link(plain).unwrap().path, "/wsnode");
        let alpn = "vless://11111111-2222-3333-4444-555555555555@example.com:443\
                    ?security=tls&type=tcp&alpn=h2%252Chttp%252F1.1";
        assert_eq!(parse_link(alpn).unwrap().alpn, "h2,http/1.1");
    }

    #[test]
    fn a_port_survives_however_the_link_writes_it() {
        // the port used to be parsed from everything after the last colon, so a
        // trailing slash made the number unreadable and it fell back to 443
        for port in ["8443", "2053", "2087", "2096", "8080", "1080"] {
            let shapes = [
                format!("vless://id@example.com:{port}?type=ws&path=%2Fws"),
                format!("vless://id@example.com:{port}/?type=ws&path=%2Fws"),
                format!("vless://id@example.com:{port}#name"),
                format!("trojan://pw@example.com:{port}?type=ws&path=%2Fws"),
                format!("trojan://pw@example.com:{port}/?type=ws"),
            ];
            for shape in shapes {
                let s = parse_link(&shape).unwrap_or_else(|e| panic!("{shape}: {e}"));
                assert_eq!(s.port, port.parse::<u16>().unwrap(), "{shape}");
            }
        }
    }

    #[test]
    fn a_link_with_no_port_says_so_instead_of_guessing_443() {
        let e = parse_link("vless://id@example.com?type=ws&path=%2Fws").unwrap_err();
        assert!(e.contains("no port"), "{e}");
        let e = parse_link("vless://id@example.com/ws?type=ws").unwrap_err();
        assert!(e.contains("no port"), "{e}");
        let e = parse_link("trojan://pw@example.com").unwrap_err();
        assert!(e.contains("no port"), "{e}");
    }

    #[test]
    fn raw_link_is_preferred() {
        let mut s = srv("vmess");
        s.raw = "vmess://abc".into();
        assert_eq!(to_link(&s).unwrap(), "vmess://abc");
    }

    #[test]
    fn vmess_round_trips_through_the_parser() {
        let s = srv("vmess");
        let link = to_link(&s).unwrap();
        let back = parse_link(&link).unwrap();
        assert_eq!(back.address, "example.com");
        assert_eq!(back.port, 443);
        assert_eq!(back.uuid, s.uuid);
        assert_eq!(back.network, "ws");
    }

    #[test]
    fn vless_and_trojan_round_trip() {
        for p in ["vless", "trojan"] {
            let s = srv(p);
            let link = to_link(&s).unwrap();
            assert!(link.starts_with(&format!("{p}://")), "{link}");
            let back = parse_link(&link).unwrap();
            assert_eq!(back.address, "example.com");
            assert_eq!(back.port, 443);
        }
    }

    /// The link a shadowsocks panel hands out when the server is wrapped in
    /// v2ray-plugin: the plugin rides in the query as one value, and its own
    /// options are a semicolon-separated string inside it.
    const SS_PLUGIN: &str = "ss://YWVzLTI1Ni1nY206cHc@d.example.com:8388/?plugin=v2ray-plugin%3Btls%3Bhost%3Dcdn.example.com%3Bpath%3D%2Fws#Suez";

    /// The plugin is where a shadowsocks server gets a WebSocket and TLS at
    /// all, so both are read out of its options and shown: a server that says
    /// tcp and no TLS while it really runs inside a WebSocket with TLS is a row
    /// that lies about what it dials.
    #[test]
    fn a_v2ray_plugin_link_carries_its_options_and_its_tls() {
        let s = parse_link(SS_PLUGIN).expect("the link parses");
        assert_eq!(s.plugin, "v2ray-plugin");
        assert_eq!(s.plugin_opts, "tls;host=cdn.example.com;path=/ws");
        assert_eq!(s.network, "ws");
        assert_eq!(s.security, "tls");
        assert!(s.protocol_line().contains("V2RAY-PLUGIN"), "{}", s.protocol_line());
    }

    /// The newer shape names the mode, and it is the same plugin: mode is one
    /// more option, and websocket is what the plugin does without one.
    #[test]
    fn the_newer_plugin_shape_is_the_same_plugin() {
        let s = parse_link(
            "ss://YWVzLTI1Ni1nY206cHc@d.example.com:8388/?plugin=v2ray-plugin%3Bmode%3Dwebsocket%3Btls%3Bhost%3Dcdn.example.com%3Bpath%3D%2Fws#S",
        )
        .expect("the link parses");
        assert_eq!(s.plugin, "v2ray-plugin");
        assert_eq!(
            s.plugin_opts,
            "mode=websocket;tls;host=cdn.example.com;path=/ws"
        );
        assert_eq!(s.security, "tls");
    }

    /// A plugin without tls is a WebSocket and nothing more: the row says ws,
    /// and it does not claim a TLS session the plugin never opens.
    #[test]
    fn a_plugin_without_tls_does_not_claim_one() {
        let s = parse_link(
            "ss://YWVzLTI1Ni1nY206cHc@d.example.com:8388/?plugin=v2ray-plugin%3Bhost%3Dcdn.example.com%3Bpath%3D%2Fws#S",
        )
        .expect("the link parses");
        assert_eq!(s.plugin, "v2ray-plugin");
        assert_eq!(s.security, "none");
        assert_eq!(s.network, "ws");
    }

    /// A plain shadowsocks link has no plugin, and its export carries none.
    #[test]
    fn a_plain_ss_link_has_no_plugin() {
        let s = parse_link("ss://YWVzLTI1Ni1nY206cHc@d.example.com:8388#S").expect("the link parses");
        assert!(s.plugin.is_empty());
        assert!(s.plugin_opts.is_empty());
        assert_eq!(s.network, "tcp");
        assert_eq!(s.security, "none");
        let link = to_link(&s).expect("a link");
        assert!(!link.contains("plugin="), "{link}");
    }

    /// The gate: a server that came in from a link goes out as the same server.
    /// The plugin's options are one string the core parses, so the round trip
    /// has to keep it byte for byte, not merely close.
    #[test]
    fn a_share_link_keeps_the_plugin_options_byte_for_byte() {
        let mut s = parse_link(SS_PLUGIN).expect("the link parses");
        // the raw link is what a copy normally hands back; clearing it is the
        // rebuilt path, which is what a server edited in the form takes
        s.raw.clear();
        let link = to_link(&s).expect("a link");
        assert!(
            link.contains("plugin=v2ray-plugin%3Btls%3Bhost%3Dcdn.example.com%3Bpath%3D%2Fws"),
            "{link}"
        );
        let back = parse_link(&link).expect("the exported link parses");
        assert_eq!(back.plugin, s.plugin);
        assert_eq!(back.plugin_opts, s.plugin_opts, "the options changed on the way out");
        assert_eq!(back.method, "aes-256-gcm");
        assert_eq!(back.password, "pw");
        assert_eq!(back.address, "d.example.com");
        assert_eq!(back.port, 8388);
    }

    #[test]
    fn ss_round_trips() {
        let s = srv("ss");
        let link = to_link(&s).unwrap();
        let back = parse_link(&link).unwrap();
        assert_eq!(back.method, "aes-256-gcm");
        assert_eq!(back.password, "pw");
    }
}
