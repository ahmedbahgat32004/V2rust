//! Reading what a core and a server say.
//!
//! The update question used to be answered here, by fetching the sing-box
//! project's newest release and comparing it with the bundled core. The core now
//! comes from our own release with a digest pinned in `crate::coresrc`, so there
//! is nothing to fetch to answer it, and the vendor feed is gone from the tree.
//! What is left is the parsing that is worth testing on its own: the version a
//! core prints, whether an address is TLS, and the validator a rule-set server
//! gives for its file.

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

/// Whether a download is fetched over TLS.
///
/// A core that installs itself runs without a click, so the transport is
/// checked rather than assumed: over plain HTTP anything on the path can hand
/// back a binary, and the digest would only prove it is the binary that was
/// served.
pub fn is_https(url: &str) -> bool {
    url.trim().to_ascii_lowercase().starts_with("https://")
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

}
