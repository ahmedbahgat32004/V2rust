//! The diagnostics bundle: one text file that says what this run is, what it
//! logged, how the last run ended, and what config it built.
//!
//! The bundle is meant to be sent to someone else, so the config inside it is
//! not the config this machine ran: every field that carries a credential is
//! replaced with `***`, at any depth. Redaction is a pure function here so it
//! can be tested against a config that holds all of them.

use serde_json::Value;

/// Field names whose value never leaves this machine. Lowercased before the
/// comparison, so `UUID` and `uuid` are the same field.
const SECRET_KEYS: [&str; 13] = [
    "uuid",
    "password",
    "pbk",
    "public_key",
    "short_id",
    "sid",
    "path",
    "secret",
    "private_key",
    "pre_shared_key",
    "username",
    "auth_str",
    // a subscription address is a credential: its path is the token, so if one
    // ever reaches the config it is replaced like the rest
    "url",
];

/// Replace every secret in a config with `***`, keeping the shape of the JSON so
/// the reader can still see which field was there.
pub fn redact(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                if is_secret_key(k) {
                    out.insert(k.clone(), Value::String("***".to_string()));
                } else {
                    out.insert(k.clone(), redact(v));
                }
            }
            Value::Object(out)
        }
        Value::Array(list) => Value::Array(list.iter().map(redact).collect()),
        other => other.clone(),
    }
}

/// Is this field name one that holds a credential?
pub fn is_secret_key(key: &str) -> bool {
    let k = key.trim().to_ascii_lowercase();
    SECRET_KEYS.contains(&k.as_str())
}

/// One text file, in the order a person reads it: what this run is, what it
/// logged, how the last one ended, and the config it built.
pub fn build(head: &[(&str, String)], log: &[String], crash: &str, previous: &str, config: &Value) -> String {
    build_redacted("", "", head, log, crash, previous, config, "", &[])
}

/// The same bundle, with these strings taken out of it wherever they appear.
///
/// A locked server's address must not reach a file the user sends to somebody
/// else, and it can arrive here from three places the app does not control: the
/// config it writes, the log lines the core prints, and whatever a screen had
/// on it. So the redaction runs over the finished text, after everything else,
/// rather than at each of those places where one new call site could forget it.
/// The bundle takes the pre-flight block and the seven parts it always took.
/// One more argument than clippy likes, and grouping them would put a struct
/// between this function and the two places that call it for no gain.
#[allow(clippy::too_many_arguments)]
pub fn build_redacted(
    preflight: &str,
    mux_log: &str,
    head: &[(&str, String)],
    log: &[String],
    crash: &str,
    previous: &str,
    config: &Value,
    days: &str,
    hidden: &[String],
) -> String {
    let mut out = String::new();
    out.push_str("V2RayRust diagnostics\n");
    out.push_str("=====================\n\n");
    // The pre-flight block goes first: it is the answer to "which layer failed",
    // and a report should start with the answer rather than bury it under a log.
    if !preflight.trim().is_empty() {
        out.push_str(preflight);
    }
    for (k, v) in head {
        out.push_str(&format!("{k}: {v}\n"));
    }
    // the trojan question, as numbers, before the log it was counted from
    let d = crate::dials::stats();
    // With the detailed log off the core prints no per-dial lines, so these
    // counters have nothing to count and every one of them is zero. A zero in
    // this block reads as a fact - "nothing was dialled" - and the caveat three
    // lines below it is not where anyone looks. So when nothing was counted,
    // the number itself says so.
    let counted = head
        .iter()
        .any(|(k, v)| *k == "detailed log" && v == "true");
    out.push_str("\n---- outbound dials (this session) ----\n");
    if counted {
        out.push_str(&format!(
            "dials asked for: {}\ndials opened: {}\ntimed out: {}\nrefused: {}\n\
             answered in plain text where TLS was expected: {} (the dial opened and the \
             server answered without TLS: the server's front, not this app)\n\
             aborted by this machine: {} (a local abort: something here cut the \
             connection, which is not the same failure as a server that never answered)\n\
             opens since the last timeout: {} (most between two timeouts: {})\n\
             a dial that never opened is still counted as asked for: the core does not \
             log a close at this level, so no number here claims to be in flight\n",
            d.asked_for(), d.opened, d.timeouts, d.refused, d.plaintext, d.aborted, d.opens_since_timeout, d.max_opens_since_timeout
        ));
    }
    // the reason, when the core logged one: a count says how many, this says why
    match crate::dials::last_error() {
        Some(e) => out.push_str(&format!(
            "last failed dial, outbound [{}], the core's own words: {}\n",
            e.tag, e.text
        )),
        None => out.push_str(
            "last failed dial: none logged. Either no dial failed, or the detailed log was \
             off: the core only prints the reason at ERROR when it is on.\n",
        ),
    }
    if !counted {
        out.push_str(            "dials asked for: not counted at this log level\n\
             dials opened: not counted at this log level\n\
             timed out: not counted at this log level\n\
             refused: not counted at this log level\n\
             answered in plain text where TLS was expected: not counted at this log level\n\
             aborted by this machine: not counted at this log level\n\
             opens since the last timeout: not counted at this log level\n\
             the detailed log is off, so the core prints no per-dial lines and there is \
             nothing to count. These are not zeros: they are absent. Turn the detailed \
             log on, reconnect, and a bundle will carry the numbers.\n"
        );
    }
    out.push_str(&format!(
        "frames drawn while minimised: {}\n",
        crate::frames::hidden_frames()
    ));
    match crate::muxfb::line() {
        Some(l) => out.push_str(&format!("mux fallback: {l}\n")),
        None => out.push_str("mux fallback: not needed this session\n"),
    }
    // Every fallback this machine has ever written, newest last: three sessions
    // answer the mux question without him repeating a manual run.
    out.push_str("\n---- mux fallbacks on this machine (one line per session that fell back) ----\n");
    if mux_log.trim().is_empty() {
        out.push_str("none recorded yet\n");
    } else {
        out.push_str(mux_log);
    }
    // A series, not a point: one sample at connect said the route was right at
    // that moment and could say nothing about the moment a dial failed.
    out.push_str("\n---- where a dial to the server leaves from ----\n");
    let samples = crate::probe::samples();
    if samples.is_empty() {
        out.push_str("no samples this session\n");
    } else {
        for l in &samples {
            out.push_str(l);
            out.push('\n');
        }
    }
    out.push_str("\n---- log (this session) ----\n");
    if log.is_empty() {
        out.push_str("(empty)\n");
    }
    for line in log {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("\n---- crash.log ----\n");
    out.push_str(if crash.trim().is_empty() { "(empty)\n" } else { crash });
    if !crash.ends_with('\n') && !crash.trim().is_empty() {
        out.push('\n');
    }
    out.push_str("\n---- log-previous.txt (last 200 lines) ----\n");
    let tail: Vec<&str> = previous.lines().rev().take(200).collect();
    if tail.is_empty() {
        out.push_str("(empty)\n");
    }
    for line in tail.iter().rev() {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str("\n---- per-day traffic (the chart's own input) ----\n");
    if days.trim().is_empty() {
        out.push_str("(empty)\n");
    } else {
        out.push_str(days);
        if !days.ends_with('\n') {
            out.push('\n');
        }
    }
    out.push_str("\n---- generated config (credentials replaced) ----\n");
    let clean = redact(config);
    out.push_str(&serde_json::to_string_pretty(&clean).unwrap_or_else(|_| "{}".to_string()));
    out.push('\n');
    // Last, over the finished text: a locked server's address must not reach a
    // file the user sends to somebody else, and it can arrive from the config,
    // from a core line the app did not write, or from a screen that had it.
    for needle in hidden {
        if needle.trim().len() < 4 {
            // a one- or two-character "address" would match everything
            continue;
        }
        if out.contains(needle.as_str()) {
            out = out.replace(needle.as_str(), "address hidden");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A locked server's address must not reach the bundle, wherever it came
    /// from: the log, the previous log, a core line, the config itself.
    #[test]
    fn a_hidden_address_never_reaches_the_bundle() {
        let cfg = json!({ "outbounds": [{ "server": "203.0.113.9" }] });
        let log = vec!["connecting to 203.0.113.9:443".to_string()];
        let prev = "dial 203.0.113.9: no route\n".to_string();
        let crash = "core died talking to 203.0.113.9\n".to_string();
        let out = build_redacted(
            "",
            "",
            &[("app", "x".to_string())],
            &log,
            &crash,
            &prev,
            &cfg,
            "2026-12-14 down 7 up 1",
            &["203.0.113.9".to_string()],
        );
        assert!(
            out.contains("---- per-day traffic (the chart's own input) ----"),
            "the bundle must carry the chart's own input"
        );
        assert!(out.contains("2026-12-14 down 7 up 1"));
        assert!(!out.contains("203.0.113.9"), "the address is still in the bundle");
        assert!(out.contains("address hidden"));
        // and an ordinary bundle is untouched
        let plain = build(&[("app", "x".to_string())], &log, "", "", &cfg);
        assert!(plain.contains("203.0.113.9"));
    }

    #[test]
    fn every_kind_of_secret_is_replaced_and_nothing_else_is() {
        let cfg = json!({
            "log": { "level": "warn" },
            "experimental": { "clash_api": { "external_controller": "127.0.0.1:21000", "secret": "s3cret" } },
            "outbounds": [{
                "type": "vless",
                "tag": "proxy",
                "server": "example.com",
                "server_port": 443,
                "uuid": "11111111-2222-3333-4444-555555555555",
                "tls": { "enabled": true, "server_name": "example.com",
                         "reality": { "public_key": "PUBKEY", "short_id": "ab12" } },
                "transport": { "type": "ws", "path": "/ws" }
            }],
            "inbounds": [{ "type": "tun", "interface_name": "V2RayRust" }]
        });
        let text = serde_json::to_string(&redact(&cfg)).unwrap();
        for secret in [
            "11111111-2222-3333-4444-555555555555",
            "s3cret",
            "PUBKEY",
            "ab12",
            "/ws",
        ] {
            assert!(!text.contains(secret), "{secret} survived: {text}");
        }
        // the shape and everything that is not a credential survive, because the
        // reader has to see which field was replaced
        assert!(text.contains("\"uuid\":\"***\""));
        assert!(text.contains("\"secret\":\"***\""));
        assert!(text.contains("\"public_key\":\"***\""));
        assert!(text.contains("\"short_id\":\"***\""));
        assert!(text.contains("\"path\":\"***\""));
        assert!(text.contains("example.com"));
        assert!(text.contains("443"));
        assert!(text.contains("V2RayRust"));
    }

    #[test]
    fn passwords_nested_in_arrays_are_replaced_too() {
        let cfg = json!({ "outbounds": [{ "type": "trojan", "password": "hunter2" }] });
        let text = serde_json::to_string(&redact(&cfg)).unwrap();
        assert!(!text.contains("hunter2"), "{text}");
        assert!(text.contains("\"password\":\"***\""));
    }

    #[test]
    fn the_bundle_keeps_the_last_two_hundred_lines_of_the_previous_log() {
        let previous: String = (0..500).map(|i| format!("line {i}\n")).collect();
        let out = build(
            &[("version", "1.52.0".to_string())],
            &["a line".to_string()],
            "==== crash\n",
            &previous,
            &json!({"uuid": "x"}),
        );
        assert!(out.contains("version: 1.52.0"));
        assert!(out.contains("a line"));
        assert!(out.contains("line 499"));
        assert!(!out.contains("line 299\n"), "the bundle carries 200 lines, not all of them");
        assert!(out.contains("\"uuid\": \"***\""));
    }
}

#[cfg(test)]
mod dials_block_tests {
    use super::*;

    fn bundle(detailed: &str) -> String {
        let owned = [
            ("App".to_string(), "V2RayRust test".to_string()),
            ("detailed log".to_string(), detailed.to_string()),
        ];
        let head: Vec<(&str, String)> = owned.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        build(&head, &[], "", "", &serde_json::json!({}))
    }

    /// His bundle carried "dials asked for: 0" with the caveat three lines below
    /// it, and a zero in a diagnostics file reads as a fact. When the log level
    /// means nothing was counted, the number says so in place of the zero.
    #[test]
    fn a_count_nothing_counted_says_so_instead_of_zero() {
        let off = bundle("false");
        assert!(
            off.contains("dials asked for: not counted at this log level"),
            "with the detailed log off the bundle still prints a number"
        );
        assert!(
            !off.contains("dials asked for: 0"),
            "a zero is still printed where nothing was counted"
        );
    }

    /// And with the log on, the numbers are the numbers.
    #[test]
    fn a_count_with_the_log_on_is_a_number() {
        let on = bundle("true");
        assert!(on.contains("dials asked for: "), "the numbers are gone");
        assert!(
            !on.contains("dials asked for: not counted"),
            "a counted bundle claims nothing was counted"
        );
    }
}
