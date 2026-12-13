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

/// The one file a Windows build of this app can use out of a sing-box release:
/// the zip that holds `sing-box.exe` for 64-bit Windows.
///
/// The release also carries a `legacy-windows-7` zip, a pile of Android APKs and
/// a checksum file. Picking the wrong one is the difference between a core that
/// runs and a core that does not start at all, so the name is matched exactly:
/// `sing-box-<version>-windows-amd64.zip`, nothing before it and nothing after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub url: String,
    /// The digest the release itself states, lowercase hex, without its
    /// `sha256:` prefix. Empty when the release does not state one, which means
    /// the download cannot be verified and must not be installed.
    pub sha256: String,
}

impl Asset {
    /// Whether this asset can be installed: it needs an address to fetch it
    /// from and a digest to check it against. A release without a digest is a
    /// release this app will not install from, however new it is.
    pub fn installable(&self) -> bool {
        !self.url.trim().is_empty() && self.sha256.len() == 64 && self.size > 0
    }
}

/// The newest release, and the Windows asset in it when it has one.
pub fn parse_release(json: &str) -> Option<(Latest, Option<Asset>)> {
    let latest = parse_latest(json)?;
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let want = format!("sing-box-{}-windows-amd64.zip", latest.version);
    let asset = v
        .get("assets")
        .and_then(|a| a.as_array())
        .and_then(|list| {
            list.iter().find_map(|a| {
                let name = a.get("name")?.as_str()?;
                if name != want {
                    return None;
                }
                let digest = a.get("digest").and_then(|d| d.as_str()).unwrap_or("");
                Some(Asset {
                    name: name.to_string(),
                    size: a.get("size").and_then(|s| s.as_u64()).unwrap_or(0),
                    url: a
                        .get("browser_download_url")
                        .and_then(|u| u.as_str())
                        .unwrap_or("")
                        .to_string(),
                    sha256: digest.trim().trim_start_matches("sha256:").to_lowercase(),
                })
            })
        });
    Some((latest, asset))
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
/// Whether a download is fetched over TLS.
///
/// A core that installs itself runs without a click, so the transport is
/// checked rather than assumed: over plain HTTP anything on the path can hand
/// back a binary, and the digest would only prove it is the binary that was
/// served.
pub fn is_https(url: &str) -> bool {
    url.trim().to_ascii_lowercase().starts_with("https://")
}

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

/// What the rule-set check compares: the version the server gives for the file.
///
/// A HEAD request carries no body, so the only things to compare are the two
/// validators a server may send. A server that sends neither has no version to
/// compare, and saying so is better than hashing a file nobody downloaded.
pub fn ruleset_key(headers: &[(String, String)]) -> Option<String> {
    let get = |want: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(want))
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    get("ETag").or_else(|| get("Last-Modified"))
}

/// The sentence the window shows about the rule set. Offer only: nothing here
/// downloads it, replaces it, or changes the address it comes from. The core
/// fetches the file itself, on its own schedule, and that is not this.
pub fn ruleset_sentence(previous: Option<(&str, i64)>, key: Option<&str>, now: i64) -> String {
    use crate::lang::trf;
    let Some(key) = key else {
        return crate::lang::tr(
            "The server gives no version for the rule set, so it cannot be compared.",
        )
        .to_string();
    };
    match previous {
        None => crate::lang::tr(
            "First look at the rule set: this is what it will be compared with from now on.",
        )
        .to_string(),
        Some((was, at)) if was == key => {
            let day = crate::subprofile::day_month(at).unwrap_or_else(|| at.to_string());
            trf("The rule set is unchanged since {}.", &[&day])
        }
        Some(_) => {
            let day = crate::subprofile::day_month(now).unwrap_or_else(|| now.to_string());
            trf(
                "The rule set changed on {}; the core downloads the new copy next time it starts.",
                &[&day],
            )
        }
    }
}

/// The value to store after a check: the version the server gave, with the time
/// it was first seen under that name.
///
/// `None` means the stored value stays as it is, and there are two reasons for
/// it. A server that named nothing is not a change of version, and the same name
/// seen again is not a change either - keeping the old time is what makes
/// "unchanged since" name the day the file changed instead of the day it was
/// last checked.
pub fn ruleset_seen_after(
    previous: Option<(&str, i64)>,
    key: Option<&str>,
    now: i64,
) -> Option<(String, i64)> {
    let key = key?.trim();
    if key.is_empty() {
        return None;
    }
    if previous.map(|(was, _)| was == key).unwrap_or(false) {
        return None;
    }
    Some((key.to_string(), now))
}

#[cfg(test)]
mod asset_tests {
    use super::*;

    const BODY: &str = r#"{
        "tag_name": "v1.14.9",
        "html_url": "https://github.com/SagerNet/sing-box/releases/tag/v1.14.9",
        "assets": [
            {"name": "SFA-1.14.9-universal.apk", "size": 128839384, "digest": "sha256:aa", "browser_download_url": "https://example.com/a.apk"},
            {"name": "sing-box-1.14.9-windows-amd64-legacy-windows-7.zip", "size": 27183811, "digest": "sha256:bb", "browser_download_url": "https://example.com/legacy.zip"},
            {"name": "sing-box-1.14.9-windows-amd64.zip", "size": 33253213, "digest": "sha256:51fe912f6b357aca1863a747e9e521603c922fdc1557eecbef5f1271186c76f1", "browser_download_url": "https://example.com/core.zip"},
            {"name": "sing-box_1.14.9_checksums.txt", "size": 900, "digest": "sha256:cc", "browser_download_url": "https://example.com/sums.txt"}
        ]
    }"#;

    #[test]
    fn the_windows_core_is_the_one_picked() {
        let (latest, asset) = parse_release(BODY).expect("a release");
        assert_eq!(latest.version, "1.14.9");
        let a = asset.expect("the release has a Windows core");
        assert_eq!(a.name, "sing-box-1.14.9-windows-amd64.zip");
        assert_eq!(a.size, 33253213);
        assert_eq!(a.url, "https://example.com/core.zip");
        assert_eq!(a.sha256.len(), 64);
        assert!(!a.sha256.starts_with("sha256:"));
        assert!(a.installable());
    }

    #[test]
    fn a_release_without_a_digest_is_not_installable() {
        let body = BODY.replace(
            r#", "digest": "sha256:51fe912f6b357aca1863a747e9e521603c922fdc1557eecbef5f1271186c76f1""#,
            "",
        );
        let (_, asset) = parse_release(&body).expect("a release");
        let a = asset.expect("the zip is still named");
        assert!(a.sha256.is_empty());
        assert!(!a.installable(), "no digest, no install");

        let no_windows = r#"{"tag_name":"v9.9.9","html_url":"https://example.com","assets":[{"name":"x.apk","size":1,"digest":"sha256:aa","browser_download_url":"https://example.com/x"}]}"#;
        let (latest, asset) = parse_release(no_windows).expect("a release");
        assert_eq!(latest.version, "9.9.9");
        assert!(asset.is_none(), "nothing to install");
    }

    #[test]
    fn the_legacy_windows_zip_is_never_picked() {
        let body = BODY.replace(
            r#""name": "sing-box-1.14.9-windows-amd64.zip""#,
            r#""name": "sing-box-1.14.9-windows-amd64-notit.zip""#,
        );
        let (_, asset) = parse_release(&body).expect("a release");
        assert!(asset.is_none(), "the legacy zip must not be picked");
    }
}

#[cfg(test)]
mod tests {
    /// Only TLS is a download this app will take, because it now happens without
    /// a click.
    #[test]
    fn a_download_has_to_be_over_https() {
        assert!(is_https("https://github.com/x/y.zip"));
        assert!(is_https("  HTTPS://github.com/x/y.zip  "));
        assert!(!is_https("http://github.com/x/y.zip"));
        assert!(!is_https("ftp://github.com/x/y.zip"));
        assert!(!is_https(""));
        assert!(!is_https("github.com/x/y.zip"));
    }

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
    fn the_rule_set_compares_on_the_validator_the_server_sends() {
        let h = |k: &str, v: &str| (k.to_string(), v.to_string());
        assert_eq!(ruleset_key(&[h("ETag", "\"abc\"")]).as_deref(), Some("\"abc\""));
        assert_eq!(ruleset_key(&[h("etag", " x ")]).as_deref(), Some("x"), "the name is case-blind and the value is trimmed");
        assert_eq!(
            ruleset_key(&[h("Last-Modified", "Tue, 01 Dec 2026 10:00:00 GMT")]).as_deref(),
            Some("Tue, 01 Dec 2026 10:00:00 GMT"),
            "a server that sends no ETag still has a version"
        );
        assert_eq!(ruleset_key(&[h("ETag", "  ")]), None, "an empty validator is not a version");
        assert_eq!(ruleset_key(&[h("Content-Type", "application/octet-stream")]), None);
    }

    /// Offer only: the sentence never claims the app downloaded, replaced or
    /// re-addressed anything.
    /// The date a rule set is dated from is the day its version changed, not
    /// the day it was last looked at: a check that stores the time of every look
    /// makes "unchanged since" walk forward with the calendar and say nothing.
    #[test]
    fn the_stored_version_keeps_the_day_it_changed() {
        let now = 1_797_000_000i64;
        let seen = 1_796_000_000i64;
        assert_eq!(
            ruleset_seen_after(None, Some("v1"), now),
            Some(("v1".to_string(), now)),
            "a first look stores the name and the time"
        );
        assert_eq!(
            ruleset_seen_after(Some(("v1", seen)), Some("v1"), now),
            None,
            "the same name seen again must not move the date"
        );
        assert_eq!(
            ruleset_seen_after(Some(("v1", seen)), Some("v2"), now),
            Some(("v2".to_string(), now)),
            "a new name is a new date"
        );
        assert_eq!(ruleset_seen_after(Some(("v1", seen)), None, now), None, "no name is not a change");
        assert_eq!(ruleset_seen_after(None, Some("   "), now), None, "an empty name is not a version");
    }

    #[test]
    fn the_rule_set_sentence_says_what_changed() {
        // the window starts in Arabic; this test asks for it explicitly so it
        // does not depend on which test ran first
        crate::lang::set(crate::lang::Lang::Arabic);
        let now = 1_797_000_000i64;
        // the sentences come back shaped, so they are compared with the shaped
        // form of the words they are made of rather than with the logical text
        let shaped = |s: &str| crate::arabic::shape_in(s, true).into_owned();
        let first = ruleset_sentence(None, Some("v1"), now);
        assert_eq!(
            first,
            shaped("أول مرة نشوف قائمة القواعد: ده اللي هتتقارن بيه من دلوقتي."),
            "{first}"
        );
        let same = ruleset_sentence(Some(("v1", now - 86_400)), Some("v1"), now);
        // the date sits at the far end of the line, which is the left: it is
        // the last thing the reader comes to
        assert!(same.starts_with("10 Dec."), "{same}");
        assert!(same.ends_with(&shaped("قائمة القواعد زي ما هي من")), "{same}");
        let changed = ruleset_sentence(Some(("v1", now - 86_400)), Some("v2"), now);
        assert!(
            changed.contains(&shaped("قائمة القواعد اتغيّرت في"))
                && changed.contains(&shaped("هينزّل")),
            "{changed}"
        );
        let none = ruleset_sentence(None, None, now);
        assert_eq!(
            none,
            shaped("السيرفر مش بيدّي إصدار لقائمة القواعد، فمفيش حاجة تتقارن."),
            "{none}"
        );
        for s in [first, same, changed, none] {
            assert!(!s.contains("{}"), "a hole was left unfilled: {s}");
        }
        crate::lang::set(crate::lang::Lang::English);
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
