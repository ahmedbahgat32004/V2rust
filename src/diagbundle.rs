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
    let mut out = String::new();
    out.push_str("V2RayRust diagnostics\n");
    out.push_str("=====================\n\n");
    for (k, v) in head {
        out.push_str(&format!("{k}: {v}\n"));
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
    out.push_str("\n---- generated config (credentials replaced) ----\n");
    let clean = redact(config);
    out.push_str(&serde_json::to_string_pretty(&clean).unwrap_or_else(|_| "{}".to_string()));
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
                "uuid": "5840fa1b-28e7-4f8a-aad2-d18b5401a187",
                "tls": { "enabled": true, "server_name": "example.com",
                         "reality": { "public_key": "PUBKEY", "short_id": "ab12" } },
                "transport": { "type": "ws", "path": "/ahmedmedo" }
            }],
            "inbounds": [{ "type": "tun", "interface_name": "V2RayRust" }]
        });
        let text = serde_json::to_string(&redact(&cfg)).unwrap();
        for secret in [
            "5840fa1b-28e7-4f8a-aad2-d18b5401a187",
            "s3cret",
            "PUBKEY",
            "ab12",
            "/ahmedmedo",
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
