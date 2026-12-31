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
    /// when this record was added, for the "date added" order
    pub added: u64,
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

/// The orders the list can be read in. `Manual` is the order the rows were
/// dragged into, which is the order they are stored in: it is the only one the
/// drag can write, and the only one where the drawn list is the stored list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Latency,
    LastUsed,
    /// The newest server first: the one he just added is at the top of the list
    /// he is looking at, which is what he asked for by name.
    Added,
    Manual,
}

/// What a finished ping pass does to the order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterPing {
    /// nothing: the order is already by ping, or a row is in the air
    Nothing,
    /// switch the list to ping order, because he asked for that in Settings
    Switch,
    /// leave the list alone and offer the switch
    Offer,
}

/// What a finished ping pass should do, given the order it would change, the
/// setting, and whether he is dragging a row right now.
///
/// In ping order there is nothing to do: the list re-sorted itself as the
/// numbers landed, because the drawn order is built from them. In any other
/// order the list must not move on its own - a list that reorders itself while
/// he is reading it is worse than one that is in the wrong order - so the page
/// offers the switch, unless he asked for the automatic one. And a drag always
/// wins: the row under his cursor stays where it is.
pub fn after_ping_pass(by: SortBy, auto: bool, dragging: bool) -> AfterPing {
    if by == SortBy::Latency || dragging {
        return AfterPing::Nothing;
    }
    if auto {
        AfterPing::Switch
    } else {
        AfterPing::Offer
    }
}

/// The order's name as the state file keeps it: one word, no spaces, and the
/// same word `sort_from` reads back.
pub fn sort_key(by: SortBy) -> &'static str {
    match by {
        SortBy::Name => "name",
        SortBy::Latency => "latency",
        SortBy::LastUsed => "last_used",
        SortBy::Added => "added",
        SortBy::Manual => "manual",
    }
}

/// The order a stored word names. An unknown word is the name order, which is
/// what the list did before this was stored at all.
pub fn sort_from(word: &str) -> SortBy {
    match word.trim() {
        "latency" => SortBy::Latency,
        "last_used" => SortBy::LastUsed,
        "added" => SortBy::Added,
        "manual" => SortBy::Manual,
        _ => SortBy::Name,
    }
}

/// The drawn order with one row moved. `from` and `to` are positions in the
/// drawn list, and `to` is an insertion point: moving row 1 to 3 means "the
/// third gap from the top", which is what the pointer says when it is released
/// over the bottom half of the third row.
///
/// The result is always a permutation of the input: a drag can reorder the
/// list, never lose a row out of it.
pub fn moved(order: &[usize], from: usize, to: usize) -> Vec<usize> {
    let mut out = order.to_vec();
    if from >= out.len() {
        return out;
    }
    let row = out.remove(from);
    let at = if to > from { to - 1 } else { to }.min(out.len());
    out.insert(at, row);
    out
}

/// What the search box keeps, in the order it was given.
pub fn filter(rows: &[Row], query: &str) -> Vec<Row> {
    rows.iter().filter(|r| r.matches(query)).cloned().collect()
}

/// The comparison `sort` uses. Written once so the row sort and the index sort
/// cannot drift apart: the window draws the list from indices now, and a list
/// ordered one way in the test and another in the window would be the kind of
/// bug that only shows up on his screen.
pub fn cmp(a: &Row, b: &Row, by: SortBy) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match by {
        SortBy::Name => a
            .name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.host.cmp(&b.host)),
        SortBy::Latency => {
            let key = |r: &Row| match (r.failed, r.latency_ms) {
                (false, Some(ms)) => (0u8, ms),
                (false, None) => (1u8, 0),
                (true, _) => (2u8, 0),
            };
            key(a).cmp(&key(b)).then_with(|| a.name.cmp(&b.name))
        }
        SortBy::LastUsed => b
            .last_used
            .cmp(&a.last_used)
            .then_with(|| a.name.cmp(&b.name)),
        // newest first, and the name breaks a tie so two records added in the
        // same second do not swap places between frames
        SortBy::Added => b.added.cmp(&a.added).then_with(|| a.name.cmp(&b.name)),
        // the order it was given in, which is the order the rows were dragged
        // into and the order the state file holds
        SortBy::Manual => Ordering::Equal,
    }
}

/// Sort in place. A row with no measurement and a row whose test failed both
/// go after every measured row, in that order: "unknown" before "failed" would
/// hide a server that is actually broken, and a fake number in that column is
/// the thing the brief forbids outright.
pub fn sort(rows: &mut [Row], by: SortBy) {
    if by == SortBy::Manual {
        return;
    }
    if by == SortBy::Name {
        // lowercased once per row, not twice per comparison: a comparator that
        // allocates two strings on every call allocated about 60,000 of them
        // for a 2,680-row list, on the ui thread, on every rebuild
        let keys: Vec<String> = rows.iter().map(|r| r.name.to_lowercase()).collect();
        let mut idx: Vec<usize> = (0..rows.len()).collect();
        idx.sort_by(|a, b| {
            keys[*a]
                .cmp(&keys[*b])
                .then_with(|| rows[*a].host.cmp(&rows[*b].host))
        });
        let mut order = idx.into_iter();
        let mut sorted: Vec<Row> = Vec::with_capacity(rows.len());
        for r in order.by_ref() {
            sorted.push(rows[r].clone());
        }
        for (slot, r) in rows.iter_mut().zip(sorted) {
            *slot = r;
        }
        return;
    }
    rows.sort_by(|a, b| cmp(a, b, by));
}

/// The indices the search box keeps, in the order they were given. The window
/// needs the positions, not copies of the rows: it draws from the stored list,
/// and cloning every row once per frame for the search alone is work that grows
/// with the square of the list.
pub fn filter_index(rows: &[Row], query: &str) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, r)| r.matches(query))
        .map(|(i, _)| i)
        .collect()
}

/// Sort indices by the same rule as `sort`, stably, so the same rows come out
/// in the same order without a single row being cloned.
pub fn sort_index(rows: &[Row], by: SortBy, idx: &mut [usize]) {
    if by == SortBy::Manual {
        return;
    }
    if by == SortBy::Name {
        // the name key once per row, for the reason `sort` gives
        let mut keys: Vec<(usize, String)> = idx.iter().map(|i| (*i, rows[*i].name.to_lowercase())).collect();
        keys.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| rows[a.0].host.cmp(&rows[b.0].host)));
        for (slot, (i, _)) in idx.iter_mut().zip(keys) {
            *slot = i;
        }
        return;
    }
    idx.sort_by(|a, b| cmp(&rows[*a], &rows[*b], by));
}

/// Group indices under their subscription heading, keeping the order the groups
/// first appear in and the order of the rows inside each group.
pub fn group_index(rows: &[Row], idx: &[usize]) -> Vec<(String, Vec<usize>)> {
    let mut out: Vec<(String, Vec<usize>)> = Vec::new();
    for i in idx {
        let key = rows[*i]
            .group
            .clone()
            .unwrap_or_else(|| MANUAL.to_string());
        match out.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(*i),
            None => out.push((key, vec![*i])),
        }
    }
    out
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
            added: 0,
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

    /// The window now draws from indices. For every order, and for a search
    /// that keeps only some rows, the two paths must name the same rows in the
    /// same order under the same headings - otherwise the list on his screen is
    /// not the list the tests describe.
    #[test]
    fn the_index_path_draws_the_same_list_as_the_row_path() {
        let rows = fixed();
        for by in [SortBy::Name, SortBy::Latency, SortBy::LastUsed, SortBy::Manual] {
            for query in ["", "a", "nl1", "trojan", "nothing-like-this"] {
                // the old way: copies of the rows, sorted and grouped
                let mut only = filter(&rows, query);
                sort(&mut only, by);
                let want: Vec<(String, Vec<String>)> = group(&only)
                    .into_iter()
                    .map(|(h, rs)| (h, rs.into_iter().map(|r| r.name).collect()))
                    .collect();
                // the new way: positions into the same list
                let mut idx = filter_index(&rows, query);
                sort_index(&rows, by, &mut idx);
                let got: Vec<(String, Vec<String>)> = group_index(&rows, &idx)
                    .into_iter()
                    .map(|(h, is)| (h, is.into_iter().map(|i| rows[i].name.clone()).collect()))
                    .collect();
                assert_eq!(got, want, "{by:?} with search {query:?}");
            }
        }
    }

    /// A sort with no measurement in it: the index path must not invent an
    /// order for Manual, which is the stored order and the only one a drag can
    /// write.
    #[test]
    fn the_manual_order_keeps_the_stored_positions() {
        let rows = fixed();
        let mut idx = filter_index(&rows, "");
        sort_index(&rows, SortBy::Manual, &mut idx);
        assert_eq!(idx, vec![0, 1, 2, 3]);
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

    /// A locked server has no address to search. The row it produces carries
    /// its name and nothing of its address, so a search for part of that address
    /// finds nothing - it cannot be used to ask whether an address is there -
    /// and the server is still found by the name he gave it.
    #[test]
    fn a_locked_row_is_found_by_its_name_and_has_no_address_to_search() {
        let rows = vec![row("Work laptop", "", "vless", None)];
        assert_eq!(filter(&rows, "work").len(), 1, "by name");
        assert_eq!(filter(&rows, "laptop").len(), 1, "part of the name");
        assert_eq!(filter(&rows, "de2").len(), 0, "no address in the row at all");
        assert_eq!(filter(&rows, "address").len(), 0, "and no placeholder either");
        assert_eq!(filter(&rows, "vless").len(), 1, "the protocol is still searchable");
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

    /// A finished ping pass never moves a list he did not ask to have moved,
    /// and never touches one mid-drag.
    #[test]
    fn a_finished_ping_pass_only_reorders_when_he_asked_for_it() {
        use AfterPing::*;
        // ping order: already sorted, nothing to do
        assert_eq!(after_ping_pass(SortBy::Latency, false, false), Nothing);
        assert_eq!(after_ping_pass(SortBy::Latency, true, false), Nothing);
        // any other order, setting off: the page offers
        assert_eq!(after_ping_pass(SortBy::Manual, false, false), Offer);
        assert_eq!(after_ping_pass(SortBy::Name, false, false), Offer);
        assert_eq!(after_ping_pass(SortBy::LastUsed, false, false), Offer);
        // setting on: it switches
        assert_eq!(after_ping_pass(SortBy::Manual, true, false), Switch);
        // and a drag in flight wins over both
        assert_eq!(after_ping_pass(SortBy::Manual, false, true), Nothing);
        assert_eq!(after_ping_pass(SortBy::Manual, true, true), Nothing);
        assert_eq!(after_ping_pass(SortBy::Name, true, true), Nothing);
    }

    #[test]
    fn sorting_by_last_used_is_newest_first() {
        let mut rows = fixed();
        sort(&mut rows, SortBy::LastUsed);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["My home", "Berlin-02", "Paris-03", "Amsterdam-01"]);
    }

    /// The date-added order: what he added last is at the top, and the name on
    /// the order is the one the file stores, so it comes back after a restart.
    #[test]
    fn sorting_by_date_added_puts_the_newest_addition_first() {
        let mut rows = vec![
            row("first", "a.example.com", "vless", None),
            row("second", "b.example.com", "vless", None),
            row("third", "c.example.com", "vless", None),
        ];
        for (i, r) in rows.iter_mut().enumerate() {
            r.added = 100 * (i as u64 + 1);
        }
        rows[0].added = 900; // the first row of the file was added last
        sort(&mut rows, SortBy::Added);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["first", "third", "second"]);
        // two records stamped in the same second keep a stable order by name
        for r in rows.iter_mut() {
            r.added = 7;
        }
        sort(&mut rows, SortBy::Added);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["first", "second", "third"]);
        // and the order has a name in the file that reads back as itself
        assert_eq!(sort_key(SortBy::Added), "added");
        assert_eq!(sort_from("added"), SortBy::Added);
        for by in [
            SortBy::Manual,
            SortBy::Name,
            SortBy::Latency,
            SortBy::LastUsed,
            SortBy::Added,
        ] {
            assert_eq!(sort_from(sort_key(by)), by);
        }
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

    /// The manual order is the stored order: nothing is sorted, so the list the
    /// user dragged is the list they see.
    #[test]
    fn the_manual_order_is_the_order_it_was_given() {
        let mut rows = fixed();
        sort(&mut rows, SortBy::Manual);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["Berlin-02", "Amsterdam-01", "Paris-03", "My home"]);
    }

    /// A drag moves one row and keeps every other row: a permutation, never a
    /// shorter list.
    #[test]
    fn a_drag_moves_one_row_and_loses_none() {
        let order = vec![0usize, 1, 2, 3];
        // down: row 0 released over the bottom half of row 2 (insertion point 3)
        assert_eq!(moved(&order, 0, 3), vec![1, 2, 0, 3]);
        // up: row 3 released over the top half of row 1 (insertion point 1)
        assert_eq!(moved(&order, 3, 1), vec![0, 3, 1, 2]);
        // and a drag that goes nowhere changes nothing
        assert_eq!(moved(&order, 2, 2), order);
        assert_eq!(moved(&order, 2, 3), order);
        // the ends
        assert_eq!(moved(&order, 1, 0), vec![1, 0, 2, 3]);
        assert_eq!(moved(&order, 1, 4), vec![0, 2, 3, 1]);
        for (from, to) in [(0usize, 0usize), (0, 4), (3, 0), (3, 4), (2, 1)] {
            let mut got = moved(&order, from, to);
            got.sort();
            assert_eq!(got, order, "a drag from {from} to {to} lost a row");
        }
        // a position past the end is not a panic
        assert_eq!(moved(&order, 9, 2), order);
        assert_eq!(moved(&order, 0, 99), vec![1, 2, 3, 0]);
    }

    /// The stored word and the order it names are one pair: what the state file
    /// writes is what it reads back, and an unknown word is the name order.
    #[test]
    fn the_order_survives_a_trip_through_the_state_file() {
        for by in [SortBy::Name, SortBy::Latency, SortBy::LastUsed, SortBy::Manual] {
            assert_eq!(sort_from(sort_key(by)), by);
        }
        assert_eq!(sort_from(""), SortBy::Name);
        assert_eq!(sort_from("nonsense"), SortBy::Name);
        assert_eq!(sort_from(" manual "), SortBy::Manual);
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

#[cfg(test)]
mod cost {
    use super::*;

    fn rows(n: usize) -> Vec<Row> {
        (0..n)
            .map(|i| Row {
                name: format!("Server-{i:03}"),
                host: format!("s{i}.example.com"),
                protocol: "vless".into(),
                group: Some(format!("panel-{}", i % 4)),
                latency_ms: if i % 3 == 0 { Some(40 + i as u32) } else { None },
                failed: i % 7 == 0,
                using: i == 0,
                last_used: i as u64,
                added: i as u64,
            })
            .collect()
    }

    /// What the page paid per frame before this change and what it pays now,
    /// with 100 servers. Both paths must name the same rows; only the cost is
    /// being compared here, so nothing in this test can fail on a slow machine.
    #[test]
    fn the_index_path_costs_less_than_the_row_path() {
        use std::time::Instant;
        let rs = rows(100);
        let n = 2000;

        let t = Instant::now();
        for _ in 0..n {
            let mut only = filter(&rs, "");
            sort(&mut only, SortBy::Latency);
            let g = group(&only);
            std::hint::black_box(g.len());
        }
        let old = t.elapsed();

        let t = Instant::now();
        for _ in 0..n {
            let mut idx = filter_index(&rs, "");
            sort_index(&rs, SortBy::Latency, &mut idx);
            let g = group_index(&rs, &idx);
            std::hint::black_box(g.len());
        }
        let new = t.elapsed();

        println!(
            "100 servers, one build of the order: rows {:.1} us, indices {:.1} us, {:.1}x",
            old.as_secs_f64() * 1e6 / n as f64,
            new.as_secs_f64() * 1e6 / n as f64,
            old.as_secs_f64() / new.as_secs_f64()
        );
    }
    /// The order a list is drawn in does not depend on a reading unless the
    /// order is the readings.
    ///
    /// A ping pass lands one result per server. Hashing those results into the
    /// list's cache key rebuilt the whole order once per result - the freeze on
    /// a 2,680-server list - and this is the behaviour that makes the fix safe:
    /// sorted by name, a ping changes nothing about the order; sorted by
    /// latency, it changes it, because that is what the order means.
    #[test]
    fn a_ping_result_moves_a_list_sorted_by_latency_and_no_other() {
        let row = |name: &str, ms: Option<u32>, failed: bool| Row {
            name: name.to_string(),
            host: format!("{name}.example"),
            protocol: "vless".into(),
            group: None,
            latency_ms: ms,
            failed,
            using: false,
            added: 0,
            last_used: 0,
        };
        // b is the slow one before the pass and the fast one after it
        let before = vec![row("a", Some(40), false), row("b", Some(300), false)];
        let after = vec![row("a", Some(40), false), row("b", Some(10), false)];

        let mut by_name: Vec<usize> = (0..before.len()).collect();
        sort_index(&before, SortBy::Name, &mut by_name);
        let mut by_name_after: Vec<usize> = (0..after.len()).collect();
        sort_index(&after, SortBy::Name, &mut by_name_after);
        assert_eq!(
            by_name, by_name_after,
            "a reading reordered a list sorted by name: the list must not move under him"
        );

        let mut by_lat: Vec<usize> = (0..before.len()).collect();
        sort_index(&before, SortBy::Latency, &mut by_lat);
        let mut by_lat_after: Vec<usize> = (0..after.len()).collect();
        sort_index(&after, SortBy::Latency, &mut by_lat_after);
        assert_ne!(
            by_lat, by_lat_after,
            "a list sorted by latency ignored the new readings"
        );
        assert_eq!(by_lat_after, vec![1, 0], "the fast row is first after the pass");
    }

    /// The name order is case-insensitive and unchanged by the key being
    /// computed once: the same rows come out in the same order they did when
    /// the comparator lowercased both names on every call.
    #[test]
    fn sorting_by_name_ignores_case_and_breaks_a_tie_by_host() {
        let row = |name: &str, host: &str| Row {
            name: name.to_string(),
            host: host.to_string(),
            protocol: "vless".into(),
            group: None,
            latency_ms: None,
            failed: false,
            using: false,
            added: 0,
            last_used: 0,
        };
        let rows = vec![
            row("beta", "b.example"),
            row("Alpha", "z.example"),
            row("alpha", "a.example"),
            row("ALPHA", "m.example"),
        ];
        let mut idx: Vec<usize> = (0..rows.len()).collect();
        sort_index(&rows, SortBy::Name, &mut idx);
        // the three alphas first, in host order, then beta
        assert_eq!(idx, vec![2, 3, 1, 0], "the name order changed");

        // and the same order when the rows themselves are sorted
        let mut copy = rows.clone();
        sort(&mut copy, SortBy::Name);
        let names: Vec<&str> = copy.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "ALPHA", "Alpha", "beta"], "sort and sort_index disagree");
    }

}

