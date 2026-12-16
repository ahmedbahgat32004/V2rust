//! What a subscription URL sends back, and what the app is allowed to do with it.
//!
//! A payload is either base64 or plain text, one node link per line, and it may carry a
//! `subscription-userinfo:` line with the traffic and expiry the provider knows. Nothing
//! here touches the network or the device: the fetching lives in the platform layer, so
//! every rule below is a table of inputs and outputs that runs on the host.

use base64::Engine as _;

/// Traffic and expiry the provider reports for the account behind a subscription.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserInfo {
    pub upload: i64,
    pub download: i64,
    pub total: i64,
    /// Unix seconds, or 0 when the provider did not say.
    pub expire: i64,
}

impl UserInfo {
    // The traffic line on screen is the next step; until it lands this is only tested.
    #[allow(dead_code)]
    pub fn used(&self) -> i64 {
        self.upload.max(0) + self.download.max(0)
    }
}

/// A node the app can dial, with the fingerprint that survives a tag change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub link: String,
    pub tag: String,
    pub fingerprint: String,
}

/// A line the core cannot run, kept so the screen can say so instead of dropping it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsupported {
    pub link: String,
    /// The scheme or transport that is the reason, such as `xhttp` or `trojan`.
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub nodes: Vec<Node>,
    pub unsupported: Vec<Unsupported>,
    pub userinfo: Option<UserInfo>,
    /// Lines that were not a link at all, in the order they appeared.
    pub problems: Vec<String>,
}

/// The schemes the config builder can turn into an outbound.
const SCHEMES: [&str; 2] = ["vless", "vmess"];
/// The transports it can build. Anything else is reported, never guessed at.
const TRANSPORTS: [&str; 3] = ["tcp", "ws", "grpc"];

/// Whether a subscription URL may be fetched at all.
///
/// The address of a subscription is a token: anyone who reads it can pull the user's
/// server list, so it travels over TLS and nothing else. `allow_prefix` is the one
/// exception a gate build may pass - the emulator's own alias for the machine running the
/// relay - and a release build passes None, so the string is not even compiled in.
pub fn subscription_url(url: &str, allow_prefix: Option<&str>) -> Result<(), &'static str> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("ألصق رابط الاشتراك أولًا.");
    }
    if trimmed.starts_with("https://") {
        return Ok(());
    }
    if let Some(prefix) = allow_prefix {
        if trimmed.starts_with(prefix) {
            return Ok(());
        }
    }
    if trimmed.starts_with("http://") {
        return Err("رابط الاشتراك يجب أن يكون https: الرابط نفسه يفتح قائمتك، وسيرُ على الشبكة مكشوفًا.");
    }
    Err("رابط الاشتراك يجب أن يبدأ بـ https://.")
}

/// A byte count as the servers screen draws it: one decimal place, Arabic unit names,
/// Latin digits so the number keeps its shape inside a right-to-left line.
pub fn size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;
    if bytes >= GB {
        format!("{:.1} غيغابايت", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.0} ميغابايت", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.0} كيلوبايت", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} بايت")
    }
}

/// What the provider reports for the account, as one line: used of total, and the date it
/// runs out. A provider that sends nothing gets a line that says so rather than a blank.
pub fn traffic_line(download: u64, upload: u64, total: u64, expire: u64) -> String {
    let used = download.saturating_add(upload);
    let mut line = if total == 0 {
        format!("استُخدم {}", size(used))
    } else {
        format!("استُخدم {} من {}", size(used), size(total))
    };
    if expire > 0 {
        line.push_str(&format!("، ينتهي في {}", expiry_date(expire)));
    }
    line
}

/// The date a subscription runs out, as yyyy/mm/dd. Providers send a Unix timestamp; a
/// value of zero means they sent none.
pub fn expiry_date(expire: u64) -> String {
    if expire == 0 {
        return "بلا تاريخ انتهاء".to_string();
    }
    let (year, month, day) = civil((expire / 86_400) as i64);
    format!("{year:04}/{month:02}/{day:02}")
}

/// Days since the Unix epoch to a civil date, without a calendar crate.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// How long ago a group was refreshed, in the words the row uses.
pub fn ago(refreshed_at: u64, now: u64) -> String {
    let seconds = now.saturating_sub(refreshed_at);
    match seconds {
        0..=59 => "الآن".to_string(),
        60..=3599 => format!("قبل {} دقيقة", seconds / 60),
        3600..=86_399 => format!("قبل {} ساعة", seconds / 3_600),
        _ => format!("قبل {} يوم", seconds / 86_400),
    }
}

/// True when a group has not been refreshed for longer than the allowed hours. A group
/// that was never refreshed is always stale.
pub fn stale(refreshed_at: u64, now: u64, hours: u8) -> bool {
    if refreshed_at == 0 {
        return true;
    }
    now.saturating_sub(refreshed_at) >= u64::from(hours) * 3_600
}

/// The payload as text: base64 (standard or URL-safe, padded or not) or plain.
pub fn decode(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_string();
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.len() >= 8 && !compact.contains("://") {
        for engine in [
            &base64::engine::general_purpose::STANDARD,
            &base64::engine::general_purpose::STANDARD_NO_PAD,
            &base64::engine::general_purpose::URL_SAFE,
            &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        ] {
            if let Ok(bytes) = engine.decode(compact.as_bytes()) {
                if let Ok(decoded) = String::from_utf8(bytes) {
                    if decoded.contains("://") || decoded.contains("subscription-userinfo") {
                        return decoded.strip_prefix('\u{feff}').unwrap_or(&decoded).to_string();
                    }
                }
            }
        }
    }
    text
}

/// The whole payload: nodes, the lines it cannot run, and the account line.
pub fn parse(body: &[u8]) -> Parsed {
    let text = decode(body);
    let mut parsed = Parsed::default();
    for raw in text.split('\n') {
        let line = raw.trim_end_matches('\r').trim();
        if line.is_empty() {
            continue;
        }
        // The provider's account line arrives either on its own or commented out, so both
        // spellings are read before the comment rule throws the line away.
        let bare = line
            .trim_start_matches('#')
            .trim_start_matches("//")
            .trim();
        if bare.to_ascii_lowercase().starts_with("subscription-userinfo:") {
            parsed.userinfo = userinfo(&bare["subscription-userinfo:".len()..]);
            continue;
        }
        if line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        if !line.contains("://") {
            parsed.problems.push(line.chars().take(120).collect());
            continue;
        }
        match classify(line) {
            Ok(()) => parsed.nodes.push(Node {
                link: line.to_string(),
                tag: tag_of(line),
                fingerprint: fingerprint(line),
            }),
            Err(why) => parsed.unsupported.push(Unsupported {
                link: line.to_string(),
                why,
            }),
        }
    }
    parsed
}

fn userinfo(rest: &str) -> Option<UserInfo> {
    let mut info = UserInfo::default();
    let mut seen = false;
    for pair in rest.split(';') {
        let mut parts = pair.splitn(2, '=');
        let key = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        let value = parts.next().unwrap_or("").trim();
        let number: i64 = value.parse().unwrap_or(-1);
        match key.as_str() {
            "upload" => {
                info.upload = number;
                seen = true;
            }
            "download" => {
                info.download = number;
                seen = true;
            }
            "total" => {
                info.total = number;
                seen = true;
            }
            "expire" => {
                info.expire = number;
                seen = true;
            }
            _ => {}
        }
    }
    seen.then_some(info)
}

/// Ok when the app can dial this link, Err(the reason) when it cannot.
fn classify(link: &str) -> Result<(), String> {
    let (scheme, rest) = link.split_once("://").ok_or("no scheme")?;
    let scheme = scheme.to_ascii_lowercase();
    if !SCHEMES.contains(&scheme.as_str()) {
        return Err(scheme);
    }
    let transport = match scheme.as_str() {
        // vless carries its transport in the query, and an absent one means tcp.
        "vless" => query(rest, "type").unwrap_or_else(|| "tcp".into()),
        // vmess carries it inside the base64 JSON body.
        _ => vmess_transport(rest).unwrap_or_else(|| "tcp".into()),
    };
    let transport = transport.to_ascii_lowercase();
    if !TRANSPORTS.contains(&transport.as_str()) {
        return Err(transport);
    }
    Ok(())
}

fn query(rest: &str, key: &str) -> Option<String> {
    let query = rest.split_once('?')?.1.split('#').next().unwrap_or("");
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=')?;
        if name.eq_ignore_ascii_case(key) {
            return Some(percent_decode(value));
        }
    }
    None
}

fn vmess_transport(rest: &str) -> Option<String> {
    let body = rest.split('#').next().unwrap_or(rest);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(body.trim())
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(body.trim()))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(body.trim()))
        .ok()?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    json.get("net")
        .and_then(|value| value.as_str())
        .map(|value| value.to_string())
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&value[index + 1..index + 3], 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn tag_of(link: &str) -> String {
    link.split_once('#')
        .map(|(_, tag)| percent_decode(tag))
        .unwrap_or_default()
}

/// The outbound a link describes, without its tag and with its query in a fixed order, so
/// two links that dial the same server compare equal even when their names differ.
pub fn canonical(link: &str) -> String {
    let without_tag = link.split('#').next().unwrap_or(link);
    let (head, query) = match without_tag.split_once('?') {
        Some((head, query)) => (head, query),
        None => (without_tag, ""),
    };
    let mut pairs: Vec<String> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| pair.to_ascii_lowercase())
        .collect();
    pairs.sort();
    format!("{head}?{}", pairs.join("&"))
}

/// A 64-bit FNV-1a over the canonical link: stable across runs and independent of the tag.
pub fn fingerprint(link: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in canonical(link).as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// A refresh replaces the nodes it brought, keeps the ones the user pinned, and drops the
/// ones the same subscription no longer carries. A node that appears in both is taken from
/// the fresh list, so the last refresh wins.
// The refresh button and the on-foreground refresh use this; until they land it is only
// exercised by the tests below.
#[allow(dead_code)]
pub fn merge(previous: &[Node], fresh: &[Node], pinned: &[String]) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::with_capacity(previous.len() + fresh.len());
    for node in previous {
        if pinned.iter().any(|value| *value == node.fingerprint) {
            // A node the user edited by hand survives every refresh untouched.
            out.push(node.clone());
            continue;
        }
        // A node the subscription still carries is updated where it stands, so the list
        // does not jump around under the user's finger; one it dropped is gone.
        if let Some(updated) = fresh.iter().find(|other| other.fingerprint == node.fingerprint) {
            out.push(updated.clone());
        }
    }
    for node in fresh {
        if out.iter().any(|kept| kept.fingerprint == node.fingerprint) {
            continue;
        }
        out.push(node.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(text: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(text)
    }

    const VLESS: &str = "vless://11111111-2222-3333-4444-555555555555@relay.example:8443?encryption=none&security=none&type=tcp#Relay";

    #[test]
    fn base64_payload_yields_its_nodes() {
        let body = b64(&format!("{VLESS}\nvless://uuid@a.example:443?type=ws&security=tls#A\n"));
        let parsed = parse(body.as_bytes());
        assert_eq!(parsed.nodes.len(), 2, "{:?}", parsed);
        assert_eq!(parsed.nodes[0].tag, "Relay");
        assert!(parsed.unsupported.is_empty());
        assert!(parsed.problems.is_empty());
    }

    #[test]
    fn plain_payload_is_read_as_text() {
        let body = format!("{VLESS}\n");
        let parsed = parse(body.as_bytes());
        assert_eq!(parsed.nodes.len(), 1);
        assert_eq!(parsed.nodes[0].link, VLESS);
    }

    #[test]
    fn crlf_line_endings_do_not_leave_a_carriage_return_in_the_link() {
        let body = format!("{VLESS}\r\nvless://uuid@b.example:443?type=grpc#B\r\n");
        let parsed = parse(body.as_bytes());
        assert_eq!(parsed.nodes.len(), 2);
        assert!(!parsed.nodes[0].link.ends_with('\r'));
        assert_eq!(parsed.nodes[1].tag, "B");
    }

    #[test]
    fn a_bom_is_stripped_before_the_first_link() {
        let body = format!("\u{feff}{VLESS}\n");
        let parsed = parse(body.as_bytes());
        assert_eq!(parsed.nodes.len(), 1, "{:?}", parsed);
        assert!(parsed.nodes[0].link.starts_with("vless://"));
    }

    #[test]
    fn a_malformed_line_in_the_middle_does_not_cost_the_other_nodes() {
        let body = format!("{VLESS}\nthis is not a link\nvless://uuid@c.example:443?type=ws#C\n");
        let parsed = parse(body.as_bytes());
        assert_eq!(parsed.nodes.len(), 2);
        assert_eq!(parsed.problems, vec!["this is not a link".to_string()]);
    }

    #[test]
    fn an_xhttp_node_is_reported_with_its_transport() {
        let body = "vless://uuid@d.example:443?type=xhttp&security=tls#D\n".to_string();
        let parsed = parse(body.as_bytes());
        assert!(parsed.nodes.is_empty());
        assert_eq!(parsed.unsupported.len(), 1);
        assert_eq!(parsed.unsupported[0].why, "xhttp");
    }

    #[test]
    fn splithttp_is_reported_the_same_way() {
        let body = "vless://uuid@e.example:443?type=splithttp&security=tls#E\n".to_string();
        let parsed = parse(body.as_bytes());
        assert_eq!(parsed.unsupported[0].why, "splithttp");
    }

    #[test]
    fn an_empty_body_is_an_empty_list_and_no_complaints() {
        let parsed = parse(b"");
        assert_eq!(parsed, Parsed::default());
    }

    #[test]
    fn an_error_page_body_is_reported_rather_than_parsed_into_nodes() {
        let parsed = parse(b"<html><body>404 Not Found</body></html>");
        assert!(parsed.nodes.is_empty());
        assert_eq!(parsed.problems.len(), 1);
        assert!(parsed.problems[0].starts_with("<html>"));
    }

    #[test]
    fn userinfo_is_read_when_it_is_there() {
        let body = format!(
            "#subscription-userinfo: upload=1024; download=2048; total=10737418240; expire=1767225600\n{VLESS}\n"
        );
        let parsed = parse(body.as_bytes());
        let info = parsed.userinfo.expect("userinfo");
        assert_eq!(info.upload, 1024);
        assert_eq!(info.download, 2048);
        assert_eq!(info.total, 10_737_418_240);
        assert_eq!(info.expire, 1_767_225_600);
        assert_eq!(info.used(), 3072);
        assert_eq!(parsed.nodes.len(), 1);
    }

    #[test]
    fn userinfo_is_none_when_the_provider_does_not_send_it() {
        let parsed = parse(format!("{VLESS}\n").as_bytes());
        assert_eq!(parsed.userinfo, None);
    }

    #[test]
    fn url_safe_base64_without_padding_is_decoded_too() {
        let payload = format!("{VLESS}\n");
        let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload.as_bytes());
        let parsed = parse(encoded.as_bytes());
        assert_eq!(parsed.nodes.len(), 1, "{:?}", parsed);
    }

    #[test]
    fn a_vmess_node_reports_the_transport_inside_its_json() {
        let json = r#"{"v":"2","ps":"W","add":"w.example","port":"443","id":"11111111-2222-3333-4444-555555555555","net":"ws","tls":"tls"}"#;
        let body = format!("vmess://{}\n", b64(json));
        let parsed = parse(body.as_bytes());
        assert_eq!(parsed.nodes.len(), 1, "{:?}", parsed);
        let json_h2 = r#"{"v":"2","ps":"H","add":"h.example","port":"443","id":"11111111-2222-3333-4444-555555555555","net":"h2"}"#;
        let body = format!("vmess://{}\n", b64(json_h2));
        let parsed = parse(body.as_bytes());
        assert_eq!(parsed.unsupported[0].why, "h2");
    }

    #[test]
    fn a_scheme_the_core_cannot_dial_is_named_not_dropped() {
        let body = "trojan://secret@t.example:443?type=tcp#T\nss://YWVzOnBhc3M@1.2.3.4:8388#S\n".to_string();
        let parsed = parse(body.as_bytes());
        assert!(parsed.nodes.is_empty());
        assert_eq!(parsed.unsupported.len(), 2);
        assert_eq!(parsed.unsupported[0].why, "trojan");
        assert_eq!(parsed.unsupported[1].why, "ss");
    }

    #[test]
    fn the_fingerprint_ignores_the_tag_and_the_query_order() {
        let a = "vless://uuid@host.example:443?type=ws&security=tls#Name%20one";
        let b = "vless://uuid@host.example:443?security=tls&type=ws#Name%20two";
        assert_eq!(fingerprint(a), fingerprint(b));
        let c = "vless://uuid@host.example:443?type=grpc&security=tls#Name%20one";
        assert_ne!(fingerprint(a), fingerprint(c));
    }

    #[test]
    fn a_refresh_replaces_its_own_nodes_and_keeps_pinned_ones() {
        let old = parse(format!("{VLESS}\nvless://uuid@old.example:443?type=ws#Old\n").as_bytes());
        let pinned = vec![old.nodes[1].fingerprint.clone()];
        let fresh = parse(format!("{VLESS}\nvless://uuid@new.example:443?type=ws#New\n").as_bytes());
        let merged = merge(&old.nodes, &fresh.nodes, &pinned);
        let tags: Vec<&str> = merged.iter().map(|node| node.tag.as_str()).collect();
        assert_eq!(tags, vec!["Relay", "Old", "New"]);
    }

    #[test]
    fn the_last_refresh_wins_for_a_node_that_appears_in_both() {
        let old = parse(b"vless://uuid@same.example:443?type=ws#Before\n");
        let fresh = parse(b"vless://uuid@same.example:443?type=ws#After\n");
        let merged = merge(&old.nodes, &fresh.nodes, &[]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].tag, "After");
    }

    #[test]
    fn a_size_reads_as_the_units_it_belongs_to() {
        assert_eq!(size(512), "512 بايت");
        assert_eq!(size(2048), "2 كيلوبايت");
        assert_eq!(size(5 * 1024 * 1024), "5 ميغابايت");
        assert_eq!(size(3 * 1024 * 1024 * 1024 / 2), "1.5 غيغابايت");
    }

    #[test]
    fn the_traffic_line_says_used_of_total_and_the_date() {
        let line = traffic_line(1024 * 1024 * 1024, 0, 50 * 1024 * 1024 * 1024, 1_767_225_600);
        assert!(line.contains("1.0 غيغابايت من 50.0 غيغابايت"), "{line}");
        assert!(line.contains("2026/01/01"), "{line}");
        assert_eq!(traffic_line(10, 5, 0, 0), "استُخدم 15 بايت");
    }

    #[test]
    fn an_expiry_without_a_timestamp_says_so() {
        assert_eq!(expiry_date(0), "بلا تاريخ انتهاء");
        assert_eq!(expiry_date(86_400), "1970/01/02");
    }

    #[test]
    fn a_group_is_stale_after_the_allowed_hours_and_never_fresh_when_unrefreshed() {
        assert!(stale(0, 1_000_000, 12));
        assert!(!stale(1_000_000, 1_000_000 + 11 * 3600, 12));
        assert!(stale(1_000_000, 1_000_000 + 12 * 3600, 12));
    }

    #[test]
    fn how_long_ago_reads_in_the_units_a_person_uses() {
        assert_eq!(ago(1000, 1010), "الآن");
        assert_eq!(ago(1000, 1000 + 120), "قبل 2 دقيقة");
        assert_eq!(ago(1000, 1000 + 3 * 3600), "قبل 3 ساعة");
        assert_eq!(ago(1000, 1000 + 2 * 86_400), "قبل 2 يوم");
    }

    #[test]
    fn a_subscription_url_has_to_be_https() {
        assert!(subscription_url("https://example.com/sub", None).is_ok());
        assert!(subscription_url("  https://example.com/sub  ", None).is_ok());
        assert!(subscription_url("http://example.com/sub", None).is_err());
        assert!(subscription_url("ftp://example.com/sub", None).is_err());
        assert!(subscription_url("", None).is_err());
    }

    #[test]
    fn only_the_gate_may_use_the_emulator_host_over_plain_http() {
        let url = "http://10.0.2.2:8081/sub";
        assert!(subscription_url(url, Some("http://10.0.2.2:")).is_ok());
        assert!(subscription_url(url, None).is_err());
        assert!(subscription_url("http://10.0.2.3:8081/sub", Some("http://10.0.2.2:")).is_err());
    }
}
