//! Subscription / pasted-list decoding.

use crate::link::{b64_decode, import_config_file, parse_link, servers_from_config, Server};
use serde_json::Value;

/// Decode whatever a subscription URL or a paste box gave us into servers.
/// A subscription address must be https.
///
/// The address is the token that fetches the server list: over plain http it
/// travels in clear on every refresh, to anything on the path, and the answer it
/// brings back is a list of servers that then become the tunnel. The rule-set
/// address has been https-only for a while; this is the same rule for the same
/// reason.
pub fn check_subscription_url(url: &str) -> Result<(), String> {
    let u = url.trim();
    if u.is_empty() {
        return Err(say("Paste the subscription address first."));
    }
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("https://") {
        return Ok(());
    }
    if lower.starts_with("http://") {
        return Err(say(
            "A subscription address has to start with https://. The address is the key that fetches your servers, so over plain http it would be sent in the clear every time the list refreshes.",
        ));
    }
    Err(say("A subscription address has to start with https://"))
}

pub fn decode_subscription(text: &str) -> Result<Vec<Server>, String> {
    decode_subscription_report(text).map(|(list, _)| list)
}

/// The sentence a person reads, in the language the window is in: every failure
/// here is what he sees when a subscription does not import.
fn say(en: &'static str) -> String {
    crate::lang::tr(en).to_string()
}

fn sayf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    crate::lang::trf(en, args)
}

/// The same, with the reasons servers were left out. A server that is dropped
/// silently is a server the user thinks he has, so every skip is counted and
/// shown rather than swallowed.
/// The client names a subscription is asked as, in the order they are tried.
///
/// Panels choose what to answer by the client that asks: an unknown name can get
/// an error page, an "app not supported" entry, or a shorter list. A name is
/// what they match on, so these are names and not version strings - a version
/// invented here would be a number this app cannot stand behind, and some panels
/// echo it back into the profile.
pub const AGENTS: [&str; 2] = ["v2rayN", "clash"];

/// Fewer than this many usable servers in an answer is a reason to ask once more
/// as another client. A panel that returns a single server for an unknown client
/// is common; one that returns one for every client is a panel with one server.
pub const ENOUGH_SERVERS: usize = 3;

/// Whether an answer is thin enough to be worth a second ask.
pub fn want_a_second_try(usable: usize) -> bool {
    usable < ENOUGH_SERVERS
}

/// Whether the second answer replaces the first. A tie keeps the first: the
/// first client is the one asked as, and a second answer that says the same
/// thing adds nothing but a reason to wonder which one is showing.
pub fn keep_the_richer(first: usize, second: usize) -> bool {
    second > first
}

/// Whether an answer is a web page rather than a subscription.
///
/// A panel behind a captive portal, a CDN error page and an ISP block page all
/// answer 200 with HTML. Parsed as a subscription that is zero links, "0 added,
/// 0 updated", and a list that did not change - a plausible non-event, which is
/// the shape of failure that costs the most. Only the head of the body is read,
/// so a subscription that happens to mention HTML deep inside is not accused.
pub fn looks_like_a_web_page(text: &str) -> bool {
    let head: String = text.trim_start().chars().take(400).collect();
    let low = head.to_ascii_lowercase();
    low.starts_with("<!doctype html")
        || low.starts_with("<html")
        || (low.starts_with('<') && low.contains("<body"))
}

pub fn decode_subscription_report(text: &str) -> Result<(Vec<Server>, Vec<String>), String> {
    let body = text.trim();
    if body.is_empty() {
        return Err(say("nothing to import"));
    }
    // Before the other readers, but only when there is no link in the body at
    // all: a panel that wraps a real subscription in a page still has to be
    // read as a subscription, and a doctype above a list of links is not a
    // reason to refuse the list.
    if !body.contains("://") && looks_like_a_web_page(body) {
        return Err(say(
            "the server answered a web page, not a subscription. Check the address in a browser: if it asks you to sign in, or it is a provider's home page, the subscription link is a different one.",
        ));
    }

    // Clash / ClashMeta: a `proxies:` list in YAML.
    if looks_like_clash(body) {
        return clash_servers(body);
    }
    // A JSON object: SIP008, a sing-box config, or an Xray config. The first
    // one that yields a server wins, and the rest are never reached.
    if body.starts_with('{') {
        if let Ok(v) = serde_json::from_str::<Value>(body) {
            if v.get("servers").is_some() {
                if let Ok(list) = sip008_servers(body) {
                    if !list.is_empty() {
                        return Ok((list, Vec::new()));
                    }
                }
            }
            let from_singbox = crate::link::servers_from_singbox(&v);
            if !from_singbox.is_empty() {
                return Ok((from_singbox, Vec::new()));
            }
        }
        return import_config_file(body).map(|l| (l, Vec::new()));
    }
    // A JSON array of servers or of links.
    if body.starts_with('[') {
        if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(body) {
            let mut out = Vec::new();
            for it in items {
                match it {
                    Value::String(s) => {
                        if let Ok(srv) = parse_link(&s) {
                            out.push(srv);
                        }
                    }
                    Value::Object(o) => {
                        let one = servers_from_config(&Value::Object(o.clone()));
                        if one.is_empty() {
                            // a flat record (v2rayN and SIP008 both use this
                            // shape): the same reader as a SIP008 list
                            let wrapped = serde_json::json!({ "servers": [o.clone()] });
                            if let Ok(list) = sip008_servers(&wrapped.to_string()) {
                                out.extend(list);
                            }
                        } else {
                            out.extend(one);
                        }
                    }
                    _ => {}
                }
            }
            if !out.is_empty() {
                return Ok((out, Vec::new()));
            }
        }
    }
    // A plain list of links.
    if body.contains("://") {
        let (out, first_error) = parse_lines_and_error(body);
        if !out.is_empty() {
            return Ok((out, Vec::new()));
        }
        // the reason matters: a link with no port has to say so, not just fail
        return Err(first_error
            .unwrap_or_else(|| say("found links but none of them could be read")));
    }
    // Otherwise assume a base64 subscription body. A body that is not base64
    // and holds no link is not a subscription; the decoder's own complaint
    // ("Invalid symbol 60") names a byte, not a cause.
    let decoded = match b64_decode(body) {
        Ok(d) => d,
        Err(e) => {
            return Err(if body.contains("://") { e } else { say("that subscription did not contain any servers") });
        }
    };
    let txt = String::from_utf8_lossy(&decoded).to_string();
    if txt.contains("://") || txt.trim_start().starts_with('{') || looks_like_clash(&txt) {
        return decode_subscription_report(&txt);
    }
    Err(say("that subscription did not contain any servers"))
}

/// Parse every share link in a block of text, ignoring blank lines and comments.
/// The candidates in a pasted block, one per link, with the line each started
/// on.
///
/// A URI cannot contain whitespace, so a word that does not start with a scheme
/// is the rest of the link before it, put there by whoever wrapped the text -
/// but only if the link before it is not already complete, or trailing prose
/// would be glued onto a good link. Splitting on lines alone turned one wrapped
/// link into two fragments that both failed, and a block where that happened to
/// every link came back empty.
pub fn candidates(text: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut line = 1usize;
    let mut at = 0usize;
    for word in text.split_whitespace() {
        if let Some(i) = text[at..].find(word) {
            let start = at + i;
            line = text[..start].matches('\n').count() + 1;
            at = start + word.len();
        }
        let w = word.trim_start_matches('\u{feff}');
        if w.is_empty() {
            continue;
        }
        let starts_link = ["vless://", "vmess://", "trojan://", "ss://", "hy2://", "hysteria2://", "tuic://"]
            .iter()
            .any(|p| w.starts_with(p));
        match out.last_mut() {
            Some((_, last)) if !starts_link => {
                // a continuation, unless the link before it already reads on its
                // own: then this word is its own (bad) candidate, not its tail
                if parse_link(last).is_ok() {
                    out.push((line, w.to_string()));
                } else {
                    last.push_str(w);
                }
            }
            _ => out.push((line, w.to_string())),
        }
    }
    out
}

/// Every link in the text, parsed on its own, with the line each one started on
/// and why it could not be read when it could not.
pub fn parse_candidates(text: &str) -> (Vec<Server>, Vec<(usize, String)>) {
    let mut kept = Vec::new();
    let mut skipped = Vec::new();
    for (line, cand) in candidates(text) {
        if cand.starts_with("//") || cand.starts_with('#') || !cand.contains("://") {
            continue;
        }
        match parse_link(&cand) {
            Ok(srv) => kept.push(srv),
            Err(e) => skipped.push((line, e)),
        }
    }
    (kept, skipped)
}

/// One line for the person who pasted the block: what came in, and what did not
/// with the line it was on. A batch that half worked says so rather than looking
/// like a batch that did nothing.
pub fn batch_summary(added: usize, skipped: &[(usize, String)]) -> String {
    if skipped.is_empty() {
        return crate::lang::trf("Added {} server(s).", &[&added]);
    }
    let why: Vec<String> = skipped
        .iter()
        .map(|(line, e)| if *line == 0 { e.clone() } else { format!("{line}: {e}") })
        .collect();
    let joined = why.join(" · ");
    if added == 0 {
        crate::lang::trf("Nothing was added. {} line(s) could not be read: {}", &[&skipped.len(), &joined])
    } else {
        crate::lang::trf(
            "Added {} server(s). {} line(s) could not be read: {}",
            &[&added, &skipped.len(), &joined],
        )
    }
}

pub fn parse_lines(text: &str) -> Vec<Server> {
    parse_lines_and_error(text).0
}

/// The same, keeping the first reason a link could not be read, so the user is
/// told why instead of only that it failed.
fn parse_lines_and_error(text: &str) -> (Vec<Server>, Option<String>) {
    let mut out = Vec::new();
    let mut first_error: Option<String> = None;
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with("//") || line.starts_with('#') {
            continue;
        }
        if !line.contains("://") {
            continue;
        }
        match parse_link(line) {
            Ok(srv) => out.push(srv),
            Err(e) => {
                if first_error.is_none() {
                    first_error = Some(e);
                }
            }
        }
    }
    (out, first_error)
}


/// A Clash / ClashMeta config: every one of them starts a `proxies:` list at
/// the left margin, and nothing else this app reads does.
pub fn looks_like_clash(text: &str) -> bool {
    text.lines().any(|l| {
        let t = l.trim_start();
        t.starts_with("proxies:") && l.len() - t.len() <= 4
    })
}

fn ystr(v: &serde_yaml::Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn ynum(v: &serde_yaml::Value, key: &str) -> Option<i64> {
    match v.get(key) {
        Some(serde_yaml::Value::Number(n)) => n.as_i64(),
        Some(serde_yaml::Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

fn ybool(v: &serde_yaml::Value, key: &str) -> bool {
    matches!(v.get(key), Some(serde_yaml::Value::Bool(true)))
}

/// The `Host` header a Clash ws-opts block carries, in either case.
fn y_host(v: &serde_yaml::Value) -> Option<String> {
    let headers = v.get("headers")?;
    for k in ["Host", "host", "HOST"] {
        if let Some(h) = headers.get(k).and_then(|x| x.as_str()) {
            if !h.trim().is_empty() {
                return Some(h.trim().to_string());
            }
        }
    }
    None
}

fn y_alpn(v: &serde_yaml::Value) -> String {
    match v.get("alpn") {
        Some(serde_yaml::Value::Sequence(seq)) => seq
            .iter()
            .filter_map(|x| x.as_str())
            .collect::<Vec<_>>()
            .join(","),
        Some(serde_yaml::Value::String(s)) => s.trim().to_string(),
        _ => String::new(),
    }
}

/// One entry of a Clash `proxies:` list, or the reason it was left out.
fn clash_one(v: &serde_yaml::Value) -> Result<Server, String> {
    let ty = ystr(v, "type").unwrap_or_default().to_lowercase();
    let address = ystr(v, "server").ok_or_else(|| say("no server address"))?;
    let port = ynum(v, "port").unwrap_or(0);
    if port <= 0 || port > 65535 {
        return Err(say("no usable port"));
    }
    let mut s = Server {
        name: ystr(v, "name").unwrap_or_default(),
        address,
        port: port as u16,
        ..Default::default()
    };
    match ty.as_str() {
        "vmess" => {
            s.protocol = "vmess".into();
            s.uuid = ystr(v, "uuid").ok_or_else(|| say("vmess with no uuid"))?;
            s.alter_id = ynum(v, "alterId").unwrap_or(0).max(0) as u16;
            s.method = ystr(v, "cipher").unwrap_or_else(|| "auto".into());
        }
        "vless" => {
            s.protocol = "vless".into();
            s.uuid = ystr(v, "uuid").ok_or_else(|| say("vless with no uuid"))?;
            s.flow = ystr(v, "flow").unwrap_or_default();
        }
        "trojan" => {
            s.protocol = "trojan".into();
            s.password = ystr(v, "password").ok_or_else(|| say("trojan with no password"))?;
        }
        "ss" => {
            s.protocol = "shadowsocks".into();
            s.method = ystr(v, "cipher").ok_or_else(|| say("ss with no cipher"))?;
            s.password = ystr(v, "password").ok_or_else(|| say("ss with no password"))?;
        }
        other => return Err(sayf("{} is not supported", &[&other])),
    }
    // the certificate check is not something one server can switch off here:
    // that is a setting of the whole app, so a server that asks for it is
    // reported instead of being imported with a promise this app will not keep
    if ybool(v, "skip-cert-verify") {
        return Err(say("skip-cert-verify is not supported"));
    }
    // transport
    let net = ystr(v, "network").unwrap_or_else(|| "tcp".into()).to_lowercase();
    s.network = match net.as_str() {
        "ws" => {
            if let Some(o) = v.get("ws-opts") {
                s.path = ystr(o, "path").unwrap_or_default();
                s.host = y_host(o).unwrap_or_default();
            }
            "ws".to_string()
        }
        "grpc" => {
            if let Some(o) = v.get("grpc-opts") {
                s.service_name = ystr(o, "grpc-service-name").unwrap_or_default();
            }
            "grpc".to_string()
        }
        "h2" | "http" => {
            if let Some(o) = v.get("h2-opts") {
                s.path = ystr(o, "path").unwrap_or_default();
                if let Some(serde_yaml::Value::Sequence(seq)) = o.get("host") {
                    s.host = seq
                        .iter()
                        .filter_map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(",");
                }
            }
            "h2".to_string()
        }
        _ => "tcp".to_string(),
    };
    // tls, reality, fingerprint, alpn
    s.security = "none".into();
    if ybool(v, "tls") {
        s.security = "tls".into();
        s.sni = ystr(v, "servername").or_else(|| ystr(v, "sni")).unwrap_or_default();
        s.fingerprint = ystr(v, "client-fingerprint").unwrap_or_default();
        s.alpn = y_alpn(v);
    }
    if let Some(r) = v.get("reality-opts") {
        let pbk = ystr(r, "public-key").unwrap_or_default();
        if !pbk.is_empty() {
            s.security = "reality".into();
            s.pbk = pbk;
            s.sid = ystr(r, "short-id").unwrap_or_default();
            s.sni = ystr(v, "servername")
                .or_else(|| ystr(v, "sni"))
                .unwrap_or_else(|| s.address.clone());
            s.fingerprint = ystr(v, "client-fingerprint").unwrap_or_default();
            s.alpn = y_alpn(v);
        }
    }
    if s.network == "ws" && s.path.is_empty() {
        s.path = "/".into();
    }
    Ok(s)
}

/// A Clash / ClashMeta config into servers, with every skip counted by reason.
/// The deepest nesting this app will hand to the YAML parser.
///
/// A Clash config nests a handful of levels. serde_yaml 0.9 is a
/// recursive-descent parser in a crate nobody maintains any more, so a body
/// that is nothing but opening brackets is a stack overflow in a process the
/// app cannot catch, not an error it can report. The 8 MB body cap makes the
/// attack cheap but not free, and this makes it a sentence instead of an abort.
pub const MAX_YAML_DEPTH: usize = 64;

/// How deep this text nests: the longest run of open brackets in flow style, or
/// the deepest indent in block style, whichever is deeper. Quoted text does not
/// count, so a server name with a bracket in it is not a level.
pub fn yaml_depth(text: &str) -> usize {
    let mut flow: usize = 0;
    let mut deepest_flow: usize = 0;
    let mut deepest_indent: usize = 0;
    let mut quote: Option<char> = None;
    for line in text.lines() {
        let indent = line.len() - line.trim_start().len();
        deepest_indent = deepest_indent.max(indent / 2 + 1);
        for c in line.chars() {
            match quote {
                Some(q) => {
                    if c == q {
                        quote = None;
                    }
                }
                None => match c {
                    '"' | '\'' => quote = Some(c),
                    '[' | '{' => {
                        flow += 1;
                        deepest_flow = deepest_flow.max(flow);
                    }
                    ']' | '}' => flow = flow.saturating_sub(1),
                    _ => {}
                },
            }
        }
    }
    deepest_flow.max(deepest_indent)
}

pub fn clash_servers(text: &str) -> Result<(Vec<Server>, Vec<String>), String> {
    let depth = yaml_depth(text);
    if depth > MAX_YAML_DEPTH {
        return Err(sayf(
            "that YAML is nested {} levels deep, and this app reads {}, so nothing was imported",
            &[&depth, &MAX_YAML_DEPTH],
        ));
    }
    let doc: serde_yaml::Value =
        serde_yaml::from_str(text).map_err(|e| sayf("that YAML could not be read: {}", &[&e]))?;
    let list = doc
        .get("proxies")
        .and_then(|p| p.as_sequence())
        .ok_or_else(|| say("that YAML has no proxies list"))?;
    let mut out: Vec<Server> = Vec::new();
    let mut reasons: Vec<(String, usize)> = Vec::new();
    for item in list {
        match clash_one(item) {
            Ok(srv) => out.push(srv),
            Err(reason) => {
                match reasons.iter_mut().find(|(r, _)| *r == reason) {
                    Some((_, n)) => *n += 1,
                    None => reasons.push((reason, 1)),
                }
            }
        }
    }
    if out.is_empty() && !reasons.is_empty() {
        let (reason, n) = &reasons[0];
        return Err(sayf("{} server(s) skipped: {}", &[n, reason]));
    }
    Ok((out, reasons.into_iter().map(|(r, n)| sayf("{} server(s) skipped: {}", &[&n, &r])).collect()))
}

/// SIP008: the JSON format shadowsocks clients share, a `servers` array.
pub fn sip008_servers(text: &str) -> Result<Vec<Server>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    let arr = v
        .get("servers")
        .and_then(|s| s.as_array())
        .ok_or_else(|| say("no servers list"))?;
    let mut out = Vec::new();
    for it in arr {
        let address = it.get("server").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
        let port = it.get("server_port").and_then(|x| x.as_u64()).unwrap_or(0) as u16;
        let method = it.get("method").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let password = it.get("password").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if address.is_empty() || port == 0 || method.is_empty() {
            continue;
        }
        let name = it
            .get("remarks")
            .or_else(|| it.get("name"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        out.push(Server {
            name,
            protocol: "shadowsocks".into(),
            address,
            port,
            method,
            password,
            ..Default::default()
        });
    }
    if out.is_empty() {
        return Err(say("no usable server in that SIP008 list"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_with_no_port_says_why_it_could_not_be_read() {
        let e = decode_subscription("vless://id@example.com?type=ws&path=%2Fws").unwrap_err();
        assert!(e.contains("no port"), "{e}");
    }

    #[test]
    fn a_list_with_one_bad_link_keeps_the_good_ones() {
        let out = decode_subscription(
            "vless://id@a.example:8443?type=ws&path=%2Fws\nvless://id@b.example?type=ws",
        )
        .unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].port, 8443);
    }
}

#[cfg(test)]
mod depth_tests {
    use super::*;

    /// The finding this closes: a subscription body is somebody else's text, and
    /// a body that is nothing but brackets is a stack overflow in a parser this
    /// app cannot catch. It is refused before it is parsed.
    #[test]
    fn a_body_nested_past_the_cap_is_refused_and_a_real_one_is_not() {
        let deep = format!("proxies: {}{}", "[".repeat(5000), "]".repeat(5000));
        assert!(yaml_depth(&deep) > MAX_YAML_DEPTH);
        let e = clash_servers(&deep).expect_err("too deep to read");
        assert!(e.contains("nested"), "{e}");
        assert!(e.contains("nothing was imported"), "{e}");

        let deep_block = (0..200)
            .map(|i| format!("{}key{i}: 1", " ".repeat(i * 2)))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(yaml_depth(&deep_block) > MAX_YAML_DEPTH, "indent counts too");

        let real = "proxies:\n  - name: Berlin\n    type: ss\n    server: b.example.com\n    port: 8388\n    cipher: aes-256-gcm\n    password: pw\n";
        assert!(yaml_depth(real) < MAX_YAML_DEPTH, "a real config is nowhere near it");
        assert!(clash_servers(real).is_ok());
    }

    /// A bracket inside a server's name is not a level of nesting.
    #[test]
    fn a_bracket_in_a_quoted_name_does_not_count() {
        let body = "proxies:\n  - name: \"[fast] Berlin\"\n    type: ss\n    server: b.example.com\n    port: 8388\n    cipher: aes-256-gcm\n    password: pw\n";
        assert_eq!(yaml_depth(body), 3, "the deepest indent, nothing from the name");
    }
}

#[cfg(test)]
mod url_tests {
    use super::*;

    #[test]
    fn a_subscription_must_be_https_and_the_reason_is_given() {
        assert!(check_subscription_url("https://example.com/sub?token=x").is_ok());
        assert!(check_subscription_url("HTTPS://EXAMPLE.COM/sub").is_ok());
        let e = check_subscription_url("http://example.com/sub?token=x").expect_err("plain http");
        assert!(e.contains("https://"), "{e}");
        assert!(e.contains("in the clear"), "the reason has to be in the sentence: {e}");
        assert!(check_subscription_url("example.com/sub").is_err());
        assert!(check_subscription_url("  ").is_err());
    }
}
