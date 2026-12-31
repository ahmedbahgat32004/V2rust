//! What a subscription's response headers say about the subscription, and how a
//! refresh is folded into the server list without touching what the user edited.
//!
//! Everything here is pure: the fetch and the filesystem stay in the callers,
//! so the parsing and the merge can be tested on any OS.

use crate::link::{b64_decode, Server};

/// The headers a panel sends about the subscription itself. Absent fields stay
/// empty and are never shown: a number nobody sent is not a zero.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Profile {
    pub title: Option<String>,
    pub update_hours: Option<u16>,
    pub support_url: Option<String>,
    pub announce: Option<String>,
    pub upload: u64,
    pub download: u64,
    /// 0 with `userinfo` set means unlimited
    pub total: u64,
    /// unix seconds, 0 = never
    pub expire: i64,
    /// at least one subscription-userinfo header was present
    pub userinfo: bool,
}

/// Read the profile headers, case-insensitively, in any order.
pub fn parse_profile(headers: &[(String, String)]) -> Profile {
    let mut p = Profile::default();
    for (k, v) in headers {
        let k = k.trim().to_ascii_lowercase();
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        match k.as_str() {
            "profile-title" => {
                let t = decode_title(v);
                if !t.is_empty() {
                    p.title = Some(t);
                }
            }
            "profile-update-interval" => {
                if let Ok(h) = v.parse::<u16>() {
                    if h > 0 {
                        // a day is the longest interval worth honouring: a
                        // panel that says 9999 must not mean "never again"
                        p.update_hours = Some(h.min(24));
                    }
                }
            }
            "support-url" => p.support_url = Some(v.to_string()),
            "announce" => p.announce = Some(take_chars(v, 200)),
            "subscription-userinfo" => {
                p.userinfo = true;
                for part in v.split(';') {
                    let mut it = part.splitn(2, '=');
                    let key = it.next().unwrap_or("").trim().to_ascii_lowercase();
                    let val = it.next().unwrap_or("").trim();
                    match key.as_str() {
                        "upload" => p.upload = val.parse().unwrap_or(0),
                        "download" => p.download = val.parse().unwrap_or(0),
                        "total" => p.total = val.parse().unwrap_or(0),
                        "expire" => p.expire = val.parse().unwrap_or(0),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    p
}

/// `profile-title` is either the plain name or `base64:<b64>`, which is what
/// most panels send so a name in any script survives a header.
pub fn decode_title(v: &str) -> String {
    let v = v.trim();
    let rest = v
        .strip_prefix("base64:")
        .or_else(|| v.strip_prefix("Base64:"))
        .or_else(|| v.strip_prefix("BASE64:"));
    match rest {
        Some(b) => match b64_decode(b.trim()) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).trim().to_string(),
            Err(_) => v.to_string(),
        },
        None => v.to_string(),
    }
}

fn take_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Bytes as a person reads them in this app: one decimal from 1 GB up, two
/// below it, none above 100.
pub fn gb(n: u64) -> String {
    let g = n as f64 / (1024.0 * 1024.0 * 1024.0);
    if g >= 100.0 {
        format!("{g:.0} GB")
    } else if g >= 1.0 {
        format!("{g:.1} GB")
    } else {
        format!("{g:.2} GB")
    }
}

/// Month names in ASCII: the bundled fonts carry no Arabic codepoints and egui
/// does not shape Arabic, so an Arabic name would draw as empty boxes. The
/// Arabic UI arrives with the Arabic sprint, which brings a font and shaping
/// together; until then every string the window draws is ASCII.
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The date part of a unix time, in UTC, as `4 Jan`. UTC and not local time
/// on purpose: an expiry is a date, and shifting it by a timezone makes the
/// same subscription expire on two different days for two people.
pub fn day_month(unix: i64) -> Option<String> {
    if unix <= 0 {
        return None;
    }
    let days = unix.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    if !(1970..=2200).contains(&y) {
        return None;
    }
    Some(format!("{d} {}", MONTHS[(m - 1) as usize]))
}

/// Howard Hinnant's days-from-civil, run backwards.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `12.4 GB left — expires 4 Jan`, built only from what the panel sent. An
/// empty string means there is nothing honest to show.
pub fn quota_summary(p: &Profile) -> String {
    let mut parts: Vec<String> = Vec::new();
    if p.userinfo && p.total > 0 {
        let used = p.upload.saturating_add(p.download);
        let left = p.total.saturating_sub(used);
        parts.push(format!("{} left", gb(left)));
    }
    if let Some(d) = day_month(p.expire) {
        parts.push(format!("expires {d}"));
    }
    parts.join(" - ")
}

/// Within three days of the expiry the panel sent.
pub fn expiring_soon(p: &Profile, now: i64) -> bool {
    p.expire > 0 && p.expire - now <= 3 * 86_400
}

/// Under 5% of the quota left. A subscription with no total has no quota to be
/// short of, so it is never "low".
pub fn low_quota(p: &Profile) -> bool {
    if !p.userinfo || p.total == 0 {
        return false;
    }
    let used = p.upload.saturating_add(p.download);
    let left = p.total.saturating_sub(used);
    (left as f64) < (p.total as f64) * 0.05
}

/// A short, stable fingerprint of a string, for the "this is the same server"
/// key. FNV-1a: no dependency, and a collision here costs a stale row, not a
/// security property.
pub fn short_hash(s: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The host part of a URL, for showing a subscription by name without showing
/// the URL: the path and query of a subscription address are its credentials.
pub fn host_of(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else {
        return String::new();
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map(|(_, h)| h).unwrap_or(host);
    host.trim().to_string()
}

/// A subscription address as it may appear in the log: scheme and host, and
/// nothing else. The log is a thing the user sends to people.
pub fn mask_url(url: &str) -> String {
    let scheme = url.split_once("://").map(|(s, _)| s).unwrap_or("https");
    let host = host_of(url);
    if host.is_empty() {
        return "(address hidden)".to_string();
    }
    format!("{scheme}://{host}/…")
}

/// A new stable id, shaped like a uuid v4 because that is what a person
/// recognises as "an id". It is made from the clock and the process, not from a
/// random number generator: nothing here is a security token.
pub fn new_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let a = short_hash(&format!("{n}-{}", std::process::id()));
    let b = short_hash(&format!("{}-{n}", a));
    let hex: String = format!("{a}{b}").chars().take(32).collect();
    let mut c: Vec<char> = hex.chars().collect();
    c[12] = '4';
    c[16] = '8';
    let s: String = c.into_iter().collect();
    format!("{}-{}-{}-{}-{}", &s[0..8], &s[8..12], &s[12..16], &s[16..20], &s[20..32])
}

/// The key a server is recognised by across refreshes: its link when it has
/// one, else the fields that identify it.
pub fn server_sub_key(s: &Server) -> String {
    if !s.raw.trim().is_empty() {
        return short_hash(s.raw.trim());
    }
    short_hash(&format!(
        "{}|{}|{}|{}",
        s.protocol, s.address, s.port, s.uuid
    ))
}

#[derive(Debug, Default, PartialEq)]
pub struct MergeReport {
    pub added: usize,
    pub updated: usize,
    /// the server was edited by hand, so the refresh left it alone
    pub kept_edits: usize,
    /// still in the list but no longer in the subscription
    pub gone: usize,
}

/// Fold one subscription's servers into the list.
///
/// A record that the user edited by hand has no link left (the edit dialog
/// clears it, because the fields are the truth from then on), and a refresh
/// must not undo that: it is counted and left exactly as it is. A record the
/// user never touched is replaced in place, so its position in the list and
/// everything measured about it stay where the user expects them.
///
/// Servers that vanished from the subscription are kept: a panel that answers
/// with an empty or half list once must not wipe the user's working setup.
pub fn merge_subscription(
    existing: &mut Vec<Server>,
    sub_id: &str,
    incoming: Vec<Server>,
) -> MergeReport {
    let mut rep = MergeReport::default();
    // Where each of this subscription's records sits, built once. Finding the
    // record by scanning the list for every incoming server is the product of
    // the two lists: 2,680 against 2,680 is about seven million string
    // comparisons for one refresh, which is why a large subscription took
    // seconds to add.
    let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (i, e) in existing.iter().enumerate() {
        if e.sub_id.as_deref() == Some(sub_id) {
            at.insert(e.sub_key.clone(), i);
        }
    }
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for mut srv in incoming {
        srv.sub_id = Some(sub_id.to_string());
        srv.sub_key = server_sub_key(&srv);
        // a record that arrives from outside the list has no profile of its own:
        // it lands in Unfiled, and the date it arrived is when it was added
        srv.added = crate::store::now_secs();
        seen.insert(srv.sub_key.clone());
        match at.get(&srv.sub_key).copied() {
            Some(i) => {
                let old = &mut existing[i];
                if old.raw.trim().is_empty() {
                    // edited by hand: the link is gone, so the fields are his
                    rep.kept_edits += 1;
                    continue;
                }
                let sub_key = old.sub_key.clone();
                // the profile is his, not the link's: a refresh replaces what
                // the subscription says, and a server that jumped back to
                // Unfiled on every refresh would be a group that undoes itself
                let profile = old.profile.clone();
                let added = old.added;
                *old = srv;
                old.sub_key = sub_key;
                old.profile = profile;
                // the date it entered the list is his, not the subscription's
                old.added = added;
                rep.updated += 1;
            }
            None => {
                // a record that arrived twice in one answer is one record: the
                // second updates the first rather than adding it again
                at.insert(srv.sub_key.clone(), existing.len());
                existing.push(srv);
                rep.added += 1;
            }
        }
    }
    rep.gone = existing
        .iter()
        .filter(|e| e.sub_id.as_deref() == Some(sub_id) && !seen.contains(&e.sub_key))
        .count();
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hdr(k: &str, v: &str) -> (String, String) {
        (k.to_string(), v.to_string())
    }

    #[test]
    fn a_plain_title_and_a_base64_one_both_read() {
        let p = parse_profile(&[hdr("Profile-Title", "My Panel")]);
        assert_eq!(p.title.as_deref(), Some("My Panel"));
        let b = {
            use base64::{engine::general_purpose::STANDARD, Engine};
            STANDARD.encode("لوحة أحمد".as_bytes())
        };
        let p = parse_profile(&[hdr("profile-title", &format!("base64:{b}"))]);
        assert_eq!(p.title.as_deref(), Some("لوحة أحمد"));
    }

    #[test]
    fn userinfo_reads_every_field_and_zero_expire_means_never() {
        let p = parse_profile(&[hdr(
            "subscription-userinfo",
            "upload=1073741824; download=2147483648; total=42949672960; expire=0",
        )]);
        assert!(p.userinfo);
        assert_eq!(p.upload, 1 << 30);
        assert_eq!(p.download, 2 << 30);
        assert_eq!(p.total, 40 << 30);
        assert_eq!(p.expire, 0);
        assert_eq!(day_month(p.expire), None, "0 is never, not 1 January 1970");
        assert_eq!(quota_summary(&p), "37.0 GB left");
    }

    #[test]
    fn a_missing_header_shows_nothing_at_all() {
        let p = parse_profile(&[hdr("content-type", "text/plain")]);
        assert_eq!(quota_summary(&p), "");
        assert!(!low_quota(&p));
        assert!(!expiring_soon(&p, 1_700_000_000));
    }

    #[test]
    fn the_summary_says_the_quota_and_the_day_it_ends() {
        let p = Profile {
            userinfo: true,
            upload: 0,
            download: 1024 * 1024 * 1024,
            total: 13_434_388_480,
            expire: 1_735_948_800, // 2025-01-04T00:00:00Z
            ..Default::default()
        };
        assert_eq!(quota_summary(&p), "11.5 GB left - expires 4 Jan");
        assert!(expiring_soon(&p, 1_735_948_800 - 86_400));
        assert!(!expiring_soon(&p, 1_735_948_800 - 30 * 86_400));
        assert!(!low_quota(&p));
        let tight = Profile { total: 100, download: 96, userinfo: true, ..Default::default() };
        assert!(low_quota(&tight));
    }

    #[test]
    fn an_interval_above_a_day_is_capped_and_a_zero_is_ignored() {
        let p = parse_profile(&[hdr("profile-update-interval", "6")]);
        assert_eq!(p.update_hours, Some(6));
        let p = parse_profile(&[hdr("profile-update-interval", "9999")]);
        assert_eq!(p.update_hours, Some(24));
        let p = parse_profile(&[hdr("profile-update-interval", "0")]);
        assert_eq!(p.update_hours, None);
    }

    #[test]
    fn an_announce_is_cut_at_two_hundred_characters() {
        let long = "ب".repeat(400);
        let p = parse_profile(&[hdr("announce", &long)]);
        assert_eq!(p.announce.unwrap().chars().count(), 200);
    }

    fn srv(link: &str) -> Server {
        crate::link::parse_link(link).unwrap()
    }

    #[test]
    fn a_refresh_updates_in_place_and_never_duplicates() {
        let mut list = Vec::new();
        let a = "vless://11111111-2222-3333-4444-555555555555@a.example:443?type=ws&path=%2Fa#a";
        let b = "vless://11111111-2222-3333-4444-555555555555@b.example:443?type=ws&path=%2Fb#b";
        let r1 = merge_subscription(&mut list, "sub-1", vec![srv(a), srv(b)]);
        assert_eq!((r1.added, r1.updated), (2, 0));
        let r2 = merge_subscription(&mut list, "sub-1", vec![srv(a), srv(b)]);
        assert_eq!((r2.added, r2.updated), (0, 2), "a second refresh updates, never adds");
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|s| s.sub_id.as_deref() == Some("sub-1")));
    }

    #[test]
    fn a_server_the_user_edited_by_hand_survives_a_refresh() {
        let mut list = Vec::new();
        let a = "vless://11111111-2222-3333-4444-555555555555@a.example:443?type=ws&path=%2Fa#a";
        merge_subscription(&mut list, "sub-1", vec![srv(a)]);
        // what the edit dialog does: the fields become the truth, the link goes
        list[0].raw.clear();
        list[0].sni = "mine.example".to_string();
        let mut fresh = srv(a);
        fresh.sni = "theirs.example".to_string();
        let r = merge_subscription(&mut list, "sub-1", vec![fresh]);
        assert_eq!(r.kept_edits, 1);
        assert_eq!(r.updated, 0);
        assert_eq!(list[0].sni, "mine.example", "the edit must not be undone");
    }

    #[test]
    fn a_server_that_left_the_subscription_is_kept_and_counted() {
        let mut list = Vec::new();
        let a = "vless://11111111-2222-3333-4444-555555555555@a.example:443?type=ws&path=%2Fa#a";
        let b = "vless://11111111-2222-3333-4444-555555555555@b.example:443?type=ws&path=%2Fb#b";
        merge_subscription(&mut list, "sub-1", vec![srv(a), srv(b)]);
        let r = merge_subscription(&mut list, "sub-1", vec![srv(a)]);
        assert_eq!(r.gone, 1);
        assert_eq!(list.len(), 2, "a half list must not wipe the working setup");
    }

    #[test]
    fn a_url_in_the_log_keeps_its_host_and_nothing_else() {
        let u = "https://panel.example.com:8443/sub/SECRET-TOKEN-abc?token=zzz";
        assert_eq!(mask_url(u), "https://panel.example.com:8443/…");
        assert_eq!(host_of(u), "panel.example.com:8443");
        assert!(!mask_url(u).contains("SECRET"));
        assert_eq!(mask_url("not a url"), "(address hidden)");
    }

    #[test]
    fn a_new_id_looks_like_a_uuid_and_does_not_repeat() {
        let a = new_id();
        let b = new_id();
        assert_eq!(a.len(), 36);
        assert_eq!(a.chars().filter(|c| *c == '-').count(), 4);
        assert_ne!(a, b);
    }

    #[test]
    fn another_subscription_does_not_touch_this_one() {
        let mut list = Vec::new();
        let a = "vless://11111111-2222-3333-4444-555555555555@a.example:443?type=ws&path=%2Fa#a";
        merge_subscription(&mut list, "sub-1", vec![srv(a)]);
        let r = merge_subscription(&mut list, "sub-2", vec![srv(a)]);
        assert_eq!(r.added, 1);
        assert_eq!(list.len(), 2);
    }
}

/// Whether a subscription is due for a fetch, given when it was last read and how
/// often it asked to be read.
///
/// A subscription that has never been fetched is due. One inside its own interval
/// is not. A clock that went backwards - `last_update` in the future - is not due
/// either, and never loops: the alternative is a machine whose clock was wrong once
/// fetching on every look until the clock catches up.
pub fn due_now(last_update: Option<i64>, update_hours: u16, now: i64) -> bool {
    let Some(last) = last_update else {
        return true;
    };
    if now <= last {
        return false;
    }
    // an interval of zero is a panel that said nothing usable: an hour, not a fetch
    // every look
    let hours = update_hours.max(1) as i64;
    now - last >= hours * 3600
}

/// How long to wait before asking a subscription again after a failed fetch.
///
/// Without this a stale subscription is due on every look, so a panel that is down
/// is hit once a minute for as long as the app runs. The wait widens with each
/// failure - five minutes, then fifteen, then an hour - and never exceeds the
/// subscription's own interval, because a subscription that asked to be read hourly
/// should not be retried less often than it asked to be read.
pub fn retry_delay_secs(failures: u32, update_hours: u16) -> i64 {
    let step = match failures {
        0 | 1 => 5 * 60,
        2 => 15 * 60,
        _ => 60 * 60,
    };
    let interval = (update_hours.max(1) as i64) * 3600;
    step.min(interval)
}

/// The whole decision: is this subscription due, and is a failed one still in its
/// waiting period.
pub fn fetch_due(
    last_update: Option<i64>,
    update_hours: u16,
    next_try: Option<i64>,
    now: i64,
) -> bool {
    if let Some(t) = next_try {
        if now < t {
            return false;
        }
    }
    due_now(last_update, update_hours, now)
}

/// The day number a warning was last shown for, and whether it should be shown now.
/// Once a day, not once a look.
pub fn warn_once(warned_day: i64, today: i64, warn: bool) -> bool {
    warn && warned_day != today
}

#[cfg(test)]
mod due_tests {
    use super::*;

    const H: i64 = 3600;

    #[test]
    fn a_subscription_never_fetched_is_due() {
        assert!(due_now(None, 12, 1_000_000));
    }

    #[test]
    fn one_inside_its_interval_is_not_due_and_one_at_or_past_it_is() {
        let last = 1_000_000;
        assert!(!due_now(Some(last), 12, last + 11 * H));
        assert!(due_now(Some(last), 12, last + 12 * H), "exactly at the interval");
        assert!(due_now(Some(last), 12, last + 13 * H));
    }

    #[test]
    fn an_interval_of_zero_is_an_hour_not_a_fetch_every_look() {
        let last = 1_000_000;
        assert!(!due_now(Some(last), 0, last + 60), "a minute is not an hour");
        assert!(due_now(Some(last), 0, last + H));
    }

    #[test]
    fn a_clock_that_went_backwards_does_not_loop() {
        let last = 2_000_000;
        assert!(!due_now(Some(last), 12, last - H), "now before last_update");
        assert!(!due_now(Some(last), 12, last), "the same second is not a fetch");
    }

    #[test]
    fn a_failed_fetch_waits_and_the_wait_widens_and_caps() {
        assert_eq!(retry_delay_secs(1, 12), 300);
        assert_eq!(retry_delay_secs(2, 12), 900);
        assert_eq!(retry_delay_secs(3, 12), 3600);
        // never longer than the subscription's own interval
        assert_eq!(retry_delay_secs(9, 1), 3600);
        assert_eq!(retry_delay_secs(9, 0), 3600, "zero hours is one hour");
    }

    #[test]
    fn a_subscription_in_its_waiting_period_is_not_due_and_is_after_it() {
        let now = 1_000_000;
        let last = now - 24 * H; // long past its interval, so staleness alone says fetch
        assert!(fetch_due(Some(last), 12, None, now));
        assert!(
            !fetch_due(Some(last), 12, Some(now + 60), now),
            "a failure that set a next try must not be retried on the next look"
        );
        assert!(fetch_due(Some(last), 12, Some(now), now), "the waiting period is over");
        assert!(fetch_due(Some(last), 12, Some(now - 1), now));
    }

    #[test]
    fn a_warning_is_shown_once_a_day() {
        let today = 20_000;
        assert!(warn_once(0, today, true), "never warned");
        assert!(!warn_once(today, today, true), "already warned today");
        assert!(warn_once(today - 1, today, true), "yesterday does not count");
        assert!(!warn_once(today - 1, today, false), "nothing to warn about");
    }

    /// A refresh replaces what the subscription says. The profile is not the
    /// subscription's to say: a server that fell back to Unfiled on every
    /// refresh would be a group that undoes itself while he watches.
    #[test]
    fn a_refresh_keeps_the_profile_he_put_a_server_in() {
        let mut existing = vec![Server {
            name: "old".to_string(),
            sub_id: Some("s1".to_string()),
            sub_key: "k".to_string(),
            raw: "vless://x".to_string(),
            profile: "Work".to_string(),
            ..Default::default()
        }];
        let mut fresh = Server {
            name: "new".to_string(),
            raw: "vless://x".to_string(),
            ..Default::default()
        };
        fresh.sub_key = server_sub_key(&fresh);
        existing[0].sub_key = fresh.sub_key.clone();
        let rep = merge_subscription(&mut existing, "s1", vec![fresh]);
        assert_eq!(rep.updated, 1);
        assert_eq!(existing[0].name, "new", "the refresh did not update the record");
        assert_eq!(existing[0].profile, "Work", "the refresh moved the server to Unfiled");
    }
    fn srv(name: &str, key: &str) -> Server {
        Server {
            name: name.to_string(),
            address: format!("{key}.example"),
            port: 443,
            protocol: "vless".into(),
            // a record as the subscription sends it: it carries its link
            raw: format!("vless://x@{key}.example:443"),
            ..Default::default()
        }
    }

    /// The merge is keyed by the record's own key, built once, instead of a scan
    /// of the list per incoming server. These are the cases a map can get wrong.
    #[test]
    fn a_duplicate_in_one_answer_is_one_record_and_a_hand_edit_survives() {
        // the record as the subscription sends it, with its link
        let a = srv("New", "k1");
        let key = server_sub_key(&a);
        let mut existing = vec![
            // the same record, already in the list, edited by hand: no link left,
            // and the key it was imported with is still its key
            {
                let mut s = srv("Mine", "k1");
                s.sub_id = Some("sub".into());
                s.sub_key = key.clone();
                s.raw = String::new();
                s
            },
            // a record of another subscription: never touched, never counted
            {
                let mut s = srv("Theirs", "k2");
                s.sub_id = Some("other".into());
                s.sub_key = "other-key".into();
                s
            },
        ];
        let b = srv("Second", "k3");
        let b2 = srv("Second", "k3");
        let rep = merge_subscription(&mut existing, "sub", vec![a, b, b2]);

        assert_eq!(rep.kept_edits, 1, "the hand-edited row was overwritten");
        assert_eq!(rep.added, 1, "a duplicate in one answer was added twice");
        assert_eq!(rep.updated, 1, "the duplicate did not update the first copy");
        assert_eq!(rep.gone, 0, "the other subscription's row was counted as gone");
        assert_eq!(
            existing.iter().filter(|s| s.sub_id.as_deref() == Some("sub") && s.address == "k3.example").count(),
            1,
            "the duplicate key is in the list twice"
        );
        // the hand-edited row kept its own name and its place
        assert_eq!(existing[0].name, "Mine");
        assert_eq!(
            existing[1].sub_id.as_deref(),
            Some("other"),
            "another subscription's row moved"
        );
    }

}


