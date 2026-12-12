//! Is the core out of date?
//!
//! The app ships sing-box inside its own folder, so a core that goes stale stays
//! stale until someone notices. This answers the question from two facts: the
//! version the bundled core reports, and the latest release the project
//! publishes. Nothing here downloads or replaces anything - the answer is shown,
//! and replacing the core is the owner's decision, made by hand.
//!
//! The parsing and the comparison are pure so they can be tested off Windows:
//! the network call is the app's, and it is the part that can fail.

/// What the update check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Latest {
    /// the version without its leading `v`, e.g. `1.15.0`
    pub version: String,
    /// where the release is, so the user can go and look
    pub url: String,
}

/// Read the two fields this needs out of a GitHub release body. A missing tag
/// is not an update; it is a body this app does not understand, and saying so is
/// better than guessing a version from prose.
pub fn parse_latest(json: &str) -> Option<Latest> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let tag = v.get("tag_name")?.as_str()?.trim();
    if tag.is_empty() {
        return None;
    }
    let url = v
        .get("html_url")
        .and_then(|u| u.as_str())
        .unwrap_or("https://github.com/SagerNet/sing-box/releases")
        .to_string();
    Some(Latest {
        version: tag.trim_start_matches('v').to_string(),
        url,
    })
}

/// The version the core printed, as numbers. sing-box answers
/// `sing-box version 1.14.8`; anything else is refused rather than compared.
pub fn version_of(report: &str) -> Option<String> {
    for word in report.split_whitespace() {
        let w = word.trim_start_matches('v');
        if w.split('.').count() >= 2 && w.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            let all_numeric = w
                .split('.')
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
            if all_numeric {
                return Some(w.to_string());
            }
        }
    }
    None
}

/// Compare two dotted versions. A missing part counts as zero, so `1.14` and
/// `1.14.0` are the same version, and a non-numeric tail is ignored rather than
/// crashing the check.
pub fn is_newer(local: &str, remote: &str) -> bool {
    let parts = |s: &str| -> Vec<u64> {
        s.trim_start_matches('v')
            .split('.')
            .map(|p| {
                p.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u64>()
                    .unwrap_or(0)
            })
            .collect()
    };
    let (a, b) = (parts(local), parts(remote));
    let n = a.len().max(b.len());
    for i in 0..n {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return y > x;
        }
    }
    false
}

/// The sentence the window shows. One line, and it says which version is which
/// instead of only that something is out of date.
pub fn sentence(local: Option<&str>, latest: &Latest) -> String {
    match local {
        Some(l) if is_newer(l, &latest.version) => format!(
            "The core in this folder is {l}; the project's latest release is {}. {}",
            latest.version, latest.url
        ),
        Some(l) => format!("The core in this folder is {l}, which is the latest release."),
        None => format!(
            "The core did not report a version, so it cannot be compared. The latest release is {}.",
            latest.version
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = r#"{"tag_name":"v1.15.0","html_url":"https://github.com/SagerNet/sing-box/releases/tag/v1.15.0","name":"v1.15.0"}"#;

    #[test]
    fn the_release_body_gives_a_version_and_a_link() {
        let l = parse_latest(BODY).expect("parses");
        assert_eq!(l.version, "1.15.0", "the leading v is not part of the version");
        assert!(l.url.contains("v1.15.0"));
    }

    /// The shape the project actually answers with, trimmed to the fields this
    /// reads. Fetched on 2026-12-12: the latest release was v1.14.9.
    #[test]
    fn the_real_release_body_parses_and_compares() {
        let body = r#"{"url":"https://api.github.com/repos/SagerNet/sing-box/releases/476970540","assets_url":"https://api.github.com/repos/SagerNet/sing-box/releases/476970540/assets","tag_name":"v1.14.9","name":"v1.14.9","html_url":"https://github.com/SagerNet/sing-box/releases/tag/v1.14.9","draft":false,"prerelease":false}"#;
        let l = parse_latest(body).expect("the real body parses");
        assert_eq!(l.version, "1.14.9");
        let s = sentence(Some("1.14.8"), &l);
        assert!(s.contains("1.14.8") && s.contains("1.14.9"), "{s}");
        assert!(is_newer("1.14.8", &l.version), "the bundled core is one patch behind");
    }

    #[test]
    fn a_body_without_a_tag_is_not_an_update() {
        assert!(parse_latest(r#"{"message":"Not Found"}"#).is_none());
        assert!(parse_latest("not json at all").is_none());
    }

    #[test]
    fn the_core_report_gives_its_version() {
        assert_eq!(
            version_of("sing-box version 1.14.8").as_deref(),
            Some("1.14.8")
        );
        assert_eq!(version_of("sing-box version 1.14.8\nmore").as_deref(), Some("1.14.8"));
        assert!(version_of("sing-box version unknown").is_none());
        assert!(version_of("").is_none());
    }

    #[test]
    fn a_later_release_is_newer_and_the_same_one_is_not() {
        assert!(is_newer("1.14.8", "1.15.0"));
        assert!(is_newer("1.14.8", "1.14.9"));
        assert!(is_newer("1.9.0", "1.10.0"), "numbers, not text");
        assert!(!is_newer("1.15.0", "1.15.0"));
        assert!(!is_newer("1.16.0", "1.15.0"), "an older release is not an update");
        assert!(!is_newer("1.14", "1.14.0"), "a missing part is a zero");
    }

    #[test]
    fn the_sentence_names_both_versions() {
        let l = parse_latest(BODY).expect("parses");
        let s = sentence(Some("1.14.8"), &l);
        assert!(s.contains("1.14.8") && s.contains("1.15.0"), "{s}");
        let same = sentence(Some("1.15.0"), &l);
        assert!(same.contains("latest"), "{same}");
        let unknown = sentence(None, &l);
        assert!(unknown.contains("did not report"), "{unknown}");
    }
}
