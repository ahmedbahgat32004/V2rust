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
                out.push_str(text);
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

/// A sentence for a core failure, or None when the core's own words are the
/// clearest thing available.
pub fn core_failure(output: &str) -> Option<String> {
    let low = output.to_lowercase();
    if low.contains("wintun") {
        return Some(
            "wintun.dll is missing or blocked, so VPN mode cannot create the tunnel adapter. \
             Put wintun.dll back next to V2RayRust.exe, or switch to Proxy mode."
                .into(),
        );
    }
    if low.contains("only one usage of each socket address") || low.contains("bind:") {
        return Some(
            "One of the local ports is already in use by another program. \
             Change the SOCKS and HTTP ports in Settings."
                .into(),
        );
    }
    if low.contains("access is denied") && low.contains("tun") {
        return Some(
            "Windows refused to create the tunnel adapter. Run the app as administrator \
             (the button at the top), or switch to Proxy mode."
                .into(),
        );
    }
    if low.contains("decode config")
        || low.contains("unknown field")
        || low.contains("invalid config")
        || low.contains("initialize config")
    {
        return Some(
            "The core refused the config this server produces. The exact line is in the log; \
             check the link, or try Proxy mode."
                .into(),
        );
    }
    if low.contains("no such host") || low.contains("lookup ") {
        return Some(
            "The server's name did not resolve. Check the address in the link, or try another DNS \
             resolver in Settings."
                .into(),
        );
    }
    if low.contains("connection refused") || low.contains("i/o timeout") || low.contains("timeout") {
        return Some(
            "The core could not reach the server. The tunnel was not started, so nothing on this \
             machine was changed."
                .into(),
        );
    }
    None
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
        return Some(
            "The tunnel adapter is still on this PC from an earlier session, so the core cannot create it again. Close any other copy of V2RayRust, then press Retry. If it still fails, run Fix-Network.bat as administrator."
                .to_string(),
        );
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
}
