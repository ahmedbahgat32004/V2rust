//! Plain sentences for failures that would otherwise reach the screen as raw
//! OS text or a core stack line.
//!
//! The log keeps the exact text, because that is what a diagnosis needs. The
//! window shows a sentence a person can act on, and nothing here invents a
//! cause: each sentence names only what the error itself proves.

/// Windows error numbers worth translating. Anything else keeps its number, so
/// nothing is guessed at.
const CODE_TEXT: [(u16, &str); 14] = [
    (2, "the file is not there"),
    (3, "the folder is not there"),
    (5, "access denied (antivirus or a permission is blocking the file)"),
    (32, "the file is being used by another program"),
    (193, "the file is not a Windows program"),
    (225, "Windows blocked the file as unsafe (antivirus)"),
    (10013, "the port is blocked or already in use"),
    (10048, "the port is already in use"),
    (10049, "that address cannot be used"),
    (10060, "the connection timed out"),
    (10061, "the connection was refused"),
    (10065, "the server could not be reached"),
    (11001, "the name did not resolve"),
    (11002, "the name did not resolve"),
];

/// Rewrite the parts of an error string a person cannot use. Anything not
/// recognised is left exactly as it came, so nothing is hidden.
pub fn plain(msg: &str) -> String {
    const MARK: &str = "os error ";
    let mut out = String::with_capacity(msg.len());
    let mut rest = msg;
    while let Some(pos) = rest.find(MARK) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + MARK.len()..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        match digits
            .parse::<u16>()
            .ok()
            .and_then(|n| CODE_TEXT.iter().find(|(c, _)| *c == n))
        {
            Some((_, text)) => {
                // the phrase is drawn inside a sentence he reads, so it goes
                // through the table like the sentence around it
                out.push_str(crate::lang::tr(text));
                rest = &after[digits.len()..];
            }
            None => {
                out.push_str(MARK);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The sentence a person reads, in the language the window is in.
///
/// Everything this module produces is a sentence for a failure that would
/// otherwise reach the screen as raw OS text, so each one goes through the table:
/// an Arabic window that turned English exactly when something failed was the
/// defect this exists to close.
fn say(en: &'static str) -> String {
    crate::lang::tr(en).to_string()
}

fn sayf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    crate::lang::trf(en, args)
}

/// A sentence for a core failure, or None when the core's own words are the
/// clearest thing available.
pub fn core_failure(output: &str) -> Option<String> {
    // the core's own words, with anything that looks like a credential taken
    // out: this sentence can end up in a bundle he sends
    let output = &crate::scrub::scrub(output);
    let low = output.to_lowercase();
    if low.contains("wintun") {
        return Some(say(
            "wintun.dll is missing or blocked, so VPN mode cannot create the tunnel adapter. Put wintun.dll back next to V2RayRust.exe, or switch to Proxy mode.",
        ));
    }
    if low.contains("only one usage of each socket address") || low.contains("bind:") {
        return Some(say(
            "One of the local ports is already in use by another program. Change the SOCKS and HTTP ports in Settings.",
        ));
    }
    if low.contains("access is denied") && low.contains("tun") {
        return Some(say(
            "Windows refused to create the tunnel adapter. Run the app as administrator (the button at the top), or switch to Proxy mode.",
        ));
    }
    // A shadowsocks method the bundled core does not implement is a fact about
    // the link, not about the server: the core answers "unknown method: x" and
    // the generic config sentence below would read as "this server is dead".
    if low.contains("shadowsocks") && (low.contains("method") || low.contains("cipher")) {
        return Some(match named_method(output) {
            Some(m) => sayf(
                "This build's core does not carry the shadowsocks method \"{}\", which is what this server asks for. Change the method in the link, or use a server whose method this build supports - the server itself may be fine.",
                &[&m],
            ),
            None => say(
                "This build's core does not carry the shadowsocks method this server asks for. Change the method in the link, or use a server whose method this build supports - the server itself may be fine.",
            ),
        });
    }
    // A plugin the core does not have, or options it cannot read, are facts
    // about the link: the core's own line is "plugin not found: x" or
    // "parse plugin_opts: ...", and neither says what the core does carry.
    if low.contains("plugin not found") {
        let named = named_after(output, "plugin not found:");
        return Some(match named {
            Some(p) => sayf(
                "the bundled core carries two plugins: v2ray-plugin, which puts the shadowsocks stream inside a WebSocket and can add TLS, and obfs-local, which only disguises it. This server asks for \"{}\", which it does not have.",
                &[&p],
            ),
            None => say(
                "the bundled core carries two plugins: v2ray-plugin, which puts the shadowsocks stream inside a WebSocket and can add TLS, and obfs-local, which only disguises it. This server asks for one it does not have.",
            ),
        });
    }
    if low.contains("plugin_opts") || (low.contains("v2ray-plugin") && low.contains("unknown mode")) {
        return Some(say(
            "the core could not read this server's plugin options. They are one string of key=value pairs separated by semicolons - tls;host=example.com;path=/ws - and the core's own line is in the log.",
        ));
    }
    if low.contains("decode config")
        || low.contains("unknown field")
        || low.contains("invalid config")
        || low.contains("initialize config")
    {
        // Name the part the core refused, in the core's own words. "The core
        // refused the config" is not a diagnosable sentence: the core says which
        // field, and until this line said so too, a future core change would
        // read as a blank "connection failed".
        let named = refused_part(output);
        return Some(match named {
            Some(part) => sayf(
                "The core refused the config this server produces: {}. The full line is in the log; check the link, or try Proxy mode.",
                &[&part],
            ),
            None => say(
                "The core refused the config this server produces. The exact line is in the log; check the link, or try Proxy mode.",
            ),
        });
    }
    if low.contains("no such host") || low.contains("lookup ") {
        return Some(say(
            "The server's name did not resolve. Check the address in the link, or try another DNS resolver in Settings.",
        ));
    }
    if low.contains("connection refused") || low.contains("i/o timeout") || low.contains("timeout") {
        return Some(say(
            "The core could not reach the server. The tunnel was not started, so nothing on this machine was changed.",
        ));
    }
    None
}

/// The shadowsocks method the core named, when it named one.
///
/// sing-box prints `initialize outbound[0]: shadowsocks: unknown method: foo`
/// and `decode config: shadowsocks: unsupported cipher: foo`. The token after
/// the word is the method, and it is the only part of that line worth keeping:
/// a method is not a credential.
fn named_method(output: &str) -> Option<String> {
    for line in output.lines() {
        let low = line.to_lowercase();
        let Some(at) = low.rfind("method").or_else(|| low.rfind("cipher")) else {
            continue;
        };
        let tail = line[at..]
            .trim_start_matches(|c: char| c.is_ascii_alphabetic())
            .trim_start_matches([':', '=', ' ', '"']);
        let token: String = tail
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if token.len() >= 3 {
            return Some(token);
        }
    }
    None
}

/// The word after `marker` on the core's own line, when it names one: the
/// plugin in `initialize outbound[0]: plugin not found: foo`. Trimmed to a name
/// and never invented - an empty answer is no answer.
fn named_after(output: &str, marker: &str) -> Option<String> {
    for line in output.lines() {
        let low = line.to_lowercase();
        let Some(at) = low.find(marker) else { continue };
        let tail = &line[at + marker.len()..];
        let token: String = tail
            .trim_start_matches([' ', '"', '\''])
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
            .collect();
        if !token.is_empty() {
            return Some(token);
        }
    }
    None
}

/// The part of a config the core named when it refused it.
///
/// sing-box prints `decode config at <path>: outbounds[0]: unknown field "tls"`,
/// and the useful half is after the path: the section and the field. Kept short
/// and never invented: what comes back is a slice of the core's own line, or
/// nothing at all when the line does not carry one.
fn refused_part(output: &str) -> Option<String> {
    let line = output
        .lines()
        .find(|l| {
            let low = l.to_lowercase();
            low.contains("decode config") || low.contains("unknown field") || low.contains("invalid config")
                || low.contains("initialize config")
        })?;
    // after the last ".json" or after the last ": " that follows it, whichever
    // leaves something to read
    let tail = match line.rfind(".json") {
        Some(i) => &line[i + 5..],
        None => match line.rfind(':') {
            Some(i) => &line[i + 1..],
            None => line,
        },
    };
    let part = tail.trim().trim_start_matches(':').trim();
    if part.is_empty() {
        return None;
    }
    let mut out = part.to_string();
    if out.len() > 160 {
        out.truncate(160);
        out.push('\u{2026}');
    }
    Some(out)
}

/// A sentence for a certificate the connection's name does not match.
///
/// The core's own line is `x509: certificate is valid for a.example, not
/// b.example`, and until now it reached the window unchanged: it never says
/// which field in the link produced it, and the field is the fixable part.
/// `tls_name` is the name the connection verified against (the link's SNI when
/// it has one, otherwise the server's own name) and `address` is what the dial
/// reached. Both names go in the sentence, and the SNI field is named.
pub fn certificate_mismatch(output: &str, tls_name: &str, address: &str) -> Option<String> {
    let low = output.to_lowercase();
    let about_cert = low.contains("x509")
        || low.contains("certificate")
        || low.contains("failed to verify")
        || low.contains("bad certificate")
        || low.contains("unknown authority");
    if !about_cert {
        return None;
    }
    // The names the certificate itself claims, when the core line carries them:
    // "certificate is valid for a.example, b.example, not c.example" and the
    // older "certificate is not valid for any names, but wanted to match c".
    let mut names: Vec<String> = Vec::new();
    if let Some(pos) = low.find("valid for ") {
        let rest = &output[pos + "valid for ".len()..];
        let end = rest.find(", not ").or_else(|| rest.find('.')).unwrap_or(rest.len());
        for part in rest[..end].split(',') {
            let n = part.trim().trim_matches('"').trim();
            if !n.is_empty() && n.len() < 120 {
                names.push(n.to_string());
            }
        }
    }
    let claims = if names.is_empty() {
        String::new()
    } else {
        sayf(" The certificate is for {}.", &[&names.join(", ")])
    };
    Some(sayf(
        "The server's certificate does not match the name this connection asked for ({}), so the connection was refused before any traffic was sent.{} The name in this server's SNI field has to be the name on its certificate, or the certificate has to cover it; the dial reached {}. If the link carries no SNI, the server's own name is used.",
        &[&tls_name, &claims, &address],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_codes_become_words() {
        let e = plain("could not write the config file: Access is denied. (os error 5)");
        assert!(e.contains("access denied"), "{e}");
        assert!(!e.contains("os error"), "{e}");
        let e = plain("could not start the core: (os error 225)");
        assert!(e.contains("antivirus"), "{e}");
        // anything unknown keeps the original text instead of a guess
        let e = plain("something odd happened");
        assert_eq!(e, "something odd happened");
    }

    #[test]
    fn the_wintun_failure_is_named() {
        // the shape sing-box prints when the adapter cannot be made
        let s = core_failure(
            "FATAL[0000] start inbound/tun[tun-in]: create service: configure tun interface: \
             create wintun: unable to load wintun.dll",
        )
        .expect("a sentence");
        assert!(s.contains("wintun.dll"), "{s}");
        assert!(!s.contains("FATAL"), "{s}");
    }

    #[test]
    fn a_busy_port_is_named() {
        let s = core_failure(
            "FATAL[0000] start inbound/socks[socks-in]: listen tcp 127.0.0.1:10808: bind: \
             Only one usage of each socket address (protocol/network address/port) is normally permitted.",
        )
        .expect("a sentence");
        assert!(s.contains("ports"), "{s}");
    }

    #[test]
    fn a_refused_tunnel_is_named() {
        let s = core_failure(
            "FATAL[0000] start inbound/tun[tun-in]: configure tun interface: access is denied",
        )
        .expect("a sentence");
        assert!(s.contains("administrator"), "{s}");
    }

    #[test]
    fn a_bad_config_is_named() {
        let s = core_failure("FATAL[0000] decode config at line 1: unknown field \"outbound\"")
            .expect("a sentence");
        assert!(s.contains("refused the config"), "{s}");
    }

    #[test]
    fn an_unrecognised_failure_is_left_alone() {
        assert!(core_failure("FATAL[0000] something nobody has seen before").is_none());
    }
}

/// The core refused the config itself, rather than the network failing.
///
/// These are the strings sing-box and Xray print when the JSON is understood
/// but not accepted: a bad field, an unsupported value, an unknown key. Waiting
/// five seconds and starting again with the same file cannot fix any of them,
/// so the app stops and asks for the config to be fixed.
pub fn config_refused(raw: &str) -> bool {
    let r = raw.to_ascii_lowercase();
    const MARKS: [&str; 12] = [
        "initialize outbound",
        "initialize inbound",
        "unsupported flow",
        "unsupported",
        "unknown field",
        "cannot unmarshal",
        "json: ",
        "decode config",
        "invalid config",
        "invalid ",
        "missing ",
        "duplicate tag",
    ];
    MARKS.iter().any(|m| r.contains(m))
}

#[cfg(test)]
mod refused_tests {
    use super::*;

    #[test]
    fn the_users_exact_failure_is_not_retried() {
        assert!(config_refused(
            "FATAL[0000] initialize outbound[0]: unsupported flow: none"
        ));
        assert!(config_refused("FATAL decode config: unknown field \"outbounds\""));
        assert!(config_refused("invalid outbound[0]: missing server"));
    }

    #[test]
    fn a_network_failure_is_still_retried() {
        assert!(!config_refused("start inbound/tun[tun-in]: configure tun interface: access is denied"));
        assert!(!config_refused("dial tcp 1.2.3.4:443: i/o timeout"));
        assert!(!config_refused(""));
    }
}

/// A leftover tunnel adapter, which is a fixed problem rather than a passing
/// one: the same start fails the same way until the adapter is gone.
pub fn tun_blocked(raw: &str) -> Option<String> {
    let r = raw.to_ascii_lowercase();
    let tun = r.contains("tun")
        || r.contains("wintun")
        || r.contains("configure tun interface");
    if !tun {
        return None;
    }
    if r.contains("already exists")
        || r.contains("cannot create a file")
        || r.contains("access is denied")
        || r.contains("拒绝")
    {
        return Some(say(
            "The tunnel adapter is still on this PC from an earlier session, so the core cannot create it again. Close any other copy of V2RayRust, then press Retry. If it still fails, run Fix-Network.bat as administrator.",
        ));
    }
    None
}

#[cfg(test)]
mod tun_tests {
    use super::*;

    #[test]
    fn the_users_tun_failure_is_recognised() {
        assert!(tun_blocked(
            "start inbound/tun[tun-in]: configure tun interface: Cannot create a file when that file already exists."
        )
        .is_some());
        assert!(tun_blocked("configure tun interface: access is denied").is_some());
        assert!(tun_blocked("dial tcp 1.2.3.4:443: i/o timeout").is_none());
    }

    #[test]
    fn a_certificate_mismatch_names_both_names() {
        // the shape Go's crypto/tls prints when the name is not on the cert
        let raw = "FATAL[0000] connection: open outbound connection: tls: failed to verify \
                   certificate: x509: certificate is valid for cert.example, not \
                   asked.example";
        let s = certificate_mismatch(raw, "asked.example", "192.0.2.7").expect("a sentence");
        assert!(s.contains("asked.example"), "the name asked for: {s}");
        assert!(s.contains("cert.example"), "the name on the certificate: {s}");
        assert!(s.contains("192.0.2.7"), "and what the dial reached: {s}");
        assert!(s.contains("SNI"), "and the field that causes it: {s}");
        assert!(!s.contains("FATAL"), "never the raw core line: {s}");
    }

    #[test]
    fn a_failure_that_is_not_about_a_certificate_is_left_alone() {
        assert!(certificate_mismatch("dial tcp 1.2.3.4:8443: i/o timeout", "a.example", "1.2.3.4")
            .is_none());
        // a certificate line with no names in it still gets a usable sentence
        let s = certificate_mismatch("tls: bad certificate", "a.example", "1.2.3.4")
            .expect("a sentence");
        assert!(s.contains("a.example"), "{s}");
        assert!(!s.contains("The certificate is for"), "no invented names: {s}");
    }

    /// The refusal names the section and the field, from the core's own line:
    /// "the core refused the config" alone is not diagnosable.
    #[test]
    fn a_refused_config_names_the_part_that_was_refused() {
        let raw = "FATAL[0000] decode config at C:\\Users\\me\\cfg.json: outbounds[0]: unknown \
                   field \"tls\"";
        let s = core_failure(raw).expect("a sentence");
        assert!(s.contains("outbounds[0]"), "the section is named: {s}");
        assert!(s.contains("unknown field"), "and the field, in the core's words: {s}");
        assert!(!s.contains("C:\\Users"), "the path is not part of the sentence: {s}");
        // a line with nothing usable still gets the plain sentence rather than a
        // guess
        let plain = core_failure("FATAL[0000] decode config").expect("a sentence");
        assert!(plain.contains("refused the config"), "{plain}");
    }

    /// A shadowsocks method this core does not carry is named as such, and the
    /// method is named with it.
    ///
    /// The generic config sentence read as "this server is dead" for a link whose
    /// only problem was its method, which is a fact about the build and not about
    /// the server.
    #[test]
    fn a_method_the_core_does_not_carry_is_named_and_blames_the_method() {
        // The two lines sing-box really prints, one per sentence, with the name
        // each one carries. This pins `named_method` itself: if a later core
        // rewords the line, this fails instead of the sentence quietly falling
        // back to the generic one on a green build.
        for (line, method) in [
            (
                "FATAL[0000] initialize outbound[0]: shadowsocks: unknown method: aes-256-gcmx",
                "aes-256-gcmx",
            ),
            (
                "decode config at x.json: outbounds[0]: shadowsocks: unsupported cipher: 2022-blake3-aes-512-gcm",
                "2022-blake3-aes-512-gcm",
            ),
        ] {
            assert_eq!(
                named_method(line).as_deref(),
                Some(method),
                "the name is read out of {line}"
            );
            let s = core_failure(line).expect("a sentence");
            assert!(s.contains("shadowsocks"), "{s}");
            assert!(
                s.contains("method"),
                "the sentence has to say the method is the problem: {s}"
            );
            assert!(s.contains(method), "the method is named: {s}");
            assert!(!s.contains("refused the config"), "not the generic sentence: {s}");
        }

        // And lines that must not match: a shadowsocks line can fail for
        // something other than its method, and naming a method there would be
        // the app inventing a cause.
        for line in [
            "FATAL[0000] decode config at x.json: unknown field \"tls\"",
            "shadowsocks: bad password",
        ] {
            assert_eq!(named_method(line), None, "nothing to name in {line}");
            let said = core_failure(line);
            assert!(
                said.as_deref()
                    .map(|s| !s.contains("does not carry the shadowsocks method"))
                    .unwrap_or(true),
                "a line with no method was blamed on the method: {said:?}"
            );
        }
    }
}
