//! The server list's decisions: what a search keeps, what each sort puts first,
//! and how rows group under their subscription.
//!
//! The window draws the list; these three functions decide what it draws, so
//! they are pure and tested with a fixed list. A row carries the values the
//! window already has for a server, including the two that are easy to fake: a
//! latency that was never measured stays `None`, and a failed test is `failed`,
//! never a number.

/// One row of the list, as the window would draw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub host: String,
    pub protocol: String,
    /// the subscription the server came from, if any
    pub group: Option<String>,
    /// measured latency; `None` means "not measured", which is not the same as
    /// slow and must never be shown as a number
    pub latency_ms: Option<u32>,
    /// the last test failed (timeout, refused, unreachable)
    pub failed: bool,
    /// this is the server a session is using, or would use
    pub using: bool,
    /// when the server was last connected, in seconds since the epoch
    pub last_used: u64,
}

impl Row {
    /// Whether the row matches a search box's text: name, host or protocol.
    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        self.name.to_lowercase().contains(&q)
            || self.host.to_lowercase().contains(&q)
            || self.protocol.to_lowercase().contains(&q)
    }
}

/// The three orders the brief asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Latency,
    LastUsed,
}

/// What the search box keeps, in the order it was given.
pub fn filter(rows: &[Row], query: &str) -> Vec<Row> {
    rows.iter().filter(|r| r.matches(query)).cloned().collect()
}

/// Sort in place. A row with no measurement and a row whose test failed both
/// go after every measured row, in that order: "unknown" before "failed" would
/// hide a server that is actually broken, and a fake number in that column is
/// the thing the brief forbids outright.
pub fn sort(rows: &mut [Row], by: SortBy) {
    match by {
        SortBy::Name => rows.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.host.cmp(&b.host))
        }),
        SortBy::Latency => rows.sort_by(|a, b| {
            let key = |r: &Row| match (r.failed, r.latency_ms) {
                (false, Some(ms)) => (0u8, ms),
                (false, None) => (1u8, 0),
                (true, _) => (2u8, 0),
            };
            key(a).cmp(&key(b)).then_with(|| a.name.cmp(&b.name))
        }),
        SortBy::LastUsed => rows.sort_by(|a, b| {
            b.last_used
                .cmp(&a.last_used)
                .then_with(|| a.name.cmp(&b.name))
        }),
    }
}

/// The heading a row sits under: its subscription's name, or the manual group.
pub const MANUAL: &str = "MANUAL";

/// Group rows under their subscription, keeping the order the groups first
/// appear in and the order of the rows inside each group.
pub fn group(rows: &[Row]) -> Vec<(String, Vec<Row>)> {
    let mut out: Vec<(String, Vec<Row>)> = Vec::new();
    for r in rows {
        let key = r.group.clone().unwrap_or_else(|| MANUAL.to_string());
        match out.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(r.clone()),
            None => out.push((key, vec![r.clone()])),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, host: &str, protocol: &str, group: Option<&str>) -> Row {
        Row {
            name: name.into(),
            host: host.into(),
            protocol: protocol.into(),
            group: group.map(|g| g.to_string()),
            latency_ms: None,
            failed: false,
            using: false,
            last_used: 0,
        }
    }

    fn fixed() -> Vec<Row> {
        let mut a = row("Berlin-02", "de2.example.com", "vless", Some("Warsaw-Panel"));
        a.latency_ms = Some(42);
        a.using = true;
        a.last_used = 300;
        let mut b = row("Amsterdam-01", "nl1.example.com", "vmess", Some("Warsaw-Panel"));
        b.latency_ms = Some(88);
        b.last_used = 100;
        let mut c = row("Paris-03", "fr3.example.com", "trojan", Some("Warsaw-Panel"));
        c.failed = true;
        c.last_used = 200;
        let mut d = row("My home", "home.example.net", "shadowsocks", None);
        d.latency_ms = Some(120);
        d.last_used = 400;
        vec![a, b, c, d]
    }

    #[test]
    fn the_search_keeps_matches_on_name_host_and_protocol() {
        let rows = fixed();
        assert_eq!(filter(&rows, "berlin").len(), 1, "by name");
        assert_eq!(filter(&rows, "nl1").len(), 1, "by host");
        assert_eq!(filter(&rows, "trojan").len(), 1, "by protocol");
        assert_eq!(filter(&rows, "  ").len(), 4, "an empty box keeps everything");
        assert_eq!(filter(&rows, "nothing-like-this").len(), 0);
    }

    #[test]
    fn sorting_by_latency_puts_measured_first_then_unknown_then_failed() {
        let mut rows = fixed();
        sort(&mut rows, SortBy::Latency);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["Berlin-02", "Amsterdam-01", "My home", "Paris-03"]);
        assert!(rows[3].failed, "the failed row is last");
    }

    #[test]
    fn a_row_with_no_measurement_is_not_given_a_number() {
        let mut rows = vec![row("Unknown", "x.example", "vless", None)];
        sort(&mut rows, SortBy::Latency);
        assert_eq!(rows[0].latency_ms, None);
        assert!(!rows[0].failed);
    }

    #[test]
    fn sorting_by_name_is_case_insensitive() {
        let mut rows = fixed();
        sort(&mut rows, SortBy::Name);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["Amsterdam-01", "Berlin-02", "My home", "Paris-03"]);
    }

    #[test]
    fn sorting_by_last_used_is_newest_first() {
        let mut rows = fixed();
        sort(&mut rows, SortBy::LastUsed);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["My home", "Berlin-02", "Paris-03", "Amsterdam-01"]);
    }

    #[test]
    fn grouping_keeps_the_subscription_together_and_the_manual_rows_last() {
        let groups = group(&fixed());
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, "Warsaw-Panel");
        assert_eq!(groups[0].1.len(), 3);
        assert_eq!(groups[1].0, MANUAL);
        assert_eq!(groups[1].1.len(), 1);
        assert_eq!(groups[1].1[0].name, "My home");
    }

    /// The list the brief describes: search, then sort, then group, and the
    /// counts in the headings are the counts of what is left.
    #[test]
    fn search_then_sort_then_group_agrees_with_itself() {
        let mut rows = filter(&fixed(), "example");
        assert_eq!(rows.len(), 4);
        sort(&mut rows, SortBy::Latency);
        let groups = group(&rows);
        let total: usize = groups.iter().map(|(_, v)| v.len()).sum();
        assert_eq!(total, 4);
        assert_eq!(groups[0].1[0].name, "Berlin-02");
    }
}
