//! The core's own words, with anything that looks like a credential taken out.
//!
//! The core's output now reaches three places the user keeps or sends: the row's
//! sentence, the log, and the diagnostics bundle - and the bundle is a file he
//! hands to his own agent. The app writes the config, so the core should never
//! echo a key; "should never" is not a reason to leave the path open, so every
//! line that comes from the core goes through here first.
//!
//! This is not a filter on the whole bundle. It runs on core-sourced text only:
//! a rule applied to text the app wrote itself would be a rule that hides the
//! app's own mistakes.

/// The key names that carry a secret in a config or a log line.
const SECRET_KEYS: [&str; 9] = [
    "password", "passwd", "psk", "uuid", "secret", "token", "auth", "key", "short_id",
];

/// Everything this module removes, in one pass.
pub fn scrub(s: &str) -> String {
    let s = uuids(s);
    let s = userinfo(&s);
    secrets(&s)
}

/// A uuid is a credential for vless and vmess, and it is the one thing a core is
/// most likely to print: 8-4-4-4-12 hex digits.
fn uuids(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if i + 36 <= b.len() && looks_like_uuid(&b[i..i + 36]) {
            out.push_str("[uuid]");
            i += 36;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

fn looks_like_uuid(w: &[char]) -> bool {
    if w.len() != 36 {
        return false;
    }
    for (i, c) in w.iter().enumerate() {
        let dash = matches!(i, 8 | 13 | 18 | 23);
        if dash {
            if *c != '-' {
                return false;
            }
        } else if !c.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

/// `scheme://user:pass@host` - the userinfo is the credential, the host is not.
fn userinfo(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find("://") {
        let after = &rest[at + 3..];
        // the authority ends at the first space, slash, quote or comma
        let end = after
            .find(|c: char| c == '/' || c == ' ' || c == '"' || c == '\'' || c == ',' || c == ')' )
            .unwrap_or(after.len());
        let authority = &after[..end];
        match authority.rfind('@') {
            Some(a) if a > 0 => {
                out.push_str(&rest[..at + 3]);
                out.push_str("[userinfo]");
                out.push_str(&authority[a..]);
                rest = &after[end..];
            }
            _ => {
                out.push_str(&rest[..at + 3]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `"password": "..."`, `password=...`, `key: ...` - the value goes, the name
/// stays, so the line still says what it was about.
fn secrets(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        // a word: letters, digits, underscore
        while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '-') {
            i += 1;
        }
        if i == start {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let word: String = chars[start..i].iter().collect();
        let boundary = start == 0 || !(chars[start - 1].is_ascii_alphanumeric() || chars[start - 1] == '_');
        out.push_str(&word);
        if !boundary || !SECRET_KEYS.contains(&word.to_ascii_lowercase().as_str()) {
            continue;
        }
        // skip spaces and quotes to the separator
        let mut j = i;
        while j < chars.len() && (chars[j] == ' ' || chars[j] == '"' || chars[j] == '\'') {
            j += 1;
        }
        if j >= chars.len() || !(chars[j] == '=' || chars[j] == ':') {
            continue;
        }
        out.push_str(&chars[i..=j].iter().collect::<String>());
        j += 1;
        // and the value: quotes are kept, the text inside them is not
        while j < chars.len() && chars[j] == ' ' {
            out.push(' ');
            j += 1;
        }
        if j < chars.len() && (chars[j] == '"' || chars[j] == '\'') {
            let quote = chars[j];
            out.push(quote);
            j += 1;
            while j < chars.len() && chars[j] != quote {
                j += 1;
            }
            out.push_str("[secret]");
            if j < chars.len() {
                out.push(quote);
                j += 1;
            }
        } else {
            while j < chars.len()
                && !chars[j].is_whitespace()
                && !matches!(chars[j], ',' | '}' | ']' | '"' | '\'')
            {
                j += 1;
            }
            out.push_str("[secret]");
        }
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uuid_never_survives() {
        let line = "outbound/vless[proxy]: using uuid 11111111-2222-3333-4444-555555555555";
        let got = scrub(line);
        assert!(!got.contains("11111111"), "{got}");
        assert!(got.contains("[uuid]"), "{got}");
        // and a line that only looks like one is left alone
        let other = "listening on 127.0.0.1:1080, pid 4242";
        assert_eq!(scrub(other), other);
    }

    #[test]
    fn userinfo_goes_and_the_host_stays() {
        let got = scrub("dial tcp: https://user:hunter2@example.net:443 refused");
        assert!(!got.contains("hunter2"), "{got}");
        assert!(got.contains("example.net:443"), "the host is not a secret: {got}");
        assert!(got.contains("[userinfo]"), "{got}");
    }

    #[test]
    fn a_password_field_goes_and_its_name_stays() {
        for line in [
            r#"{"type":"trojan","password":"hunter2","server":"example.net"}"#,
            "password=hunter2 server=example.net",
            r#"psk: "hunter2""#,
        ] {
            let got = scrub(line);
            assert!(!got.contains("hunter2"), "{line} -> {got}");
            assert!(got.contains("[secret]"), "{line} -> {got}");
        }
        // the name stays, so the line still says what it was about
        assert!(scrub(r#"{"password":"hunter2"}"#).contains("password"));
    }

    #[test]
    fn a_word_that_merely_ends_in_one_of_those_names_is_left_alone() {
        let line = "the monkey ate the turnkey and the keyring";
        assert_eq!(scrub(line), line);
    }

    #[test]
    fn a_line_with_nothing_to_hide_is_returned_unchanged() {
        let line = "router: started, 3 outbounds, listening on 127.0.0.1:1080";
        assert_eq!(scrub(line), line);
    }
}
