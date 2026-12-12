//! One day's per-program numbers, read from the day file the sampler writes:
//! `<data dir>/traffic/YYYY-MM-DD.tsv`, a line per program of
//! `name<TAB>down<TAB>up`.
//!
//! This lives beside the chart rather than in the sampler so it can be checked
//! without a window and without the user's own numbers: the Traffic page reads
//! a day through here when a day is picked, and a day that has no file is an
//! empty list rather than an error.

use std::collections::HashMap;
use std::path::Path;

/// Every program recorded in one day's file, by name.
pub fn read(dir: &Path, day: &str) -> Option<HashMap<String, (u64, u64)>> {
    let path = dir.join(format!("{day}.tsv"));
    let text = std::fs::read_to_string(path).ok()?;
    let mut m: HashMap<String, (u64, u64)> = HashMap::new();
    for line in text.lines() {
        let mut it = line.split('\t');
        let (Some(name), Some(dn), Some(up)) = (it.next(), it.next(), it.next()) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let (Ok(dn), Ok(up)) = (dn.parse::<u64>(), up.parse::<u64>()) else {
            continue;
        };
        let e = m.entry(name.to_string()).or_insert((0u64, 0u64));
        e.0 = e.0.saturating_add(dn);
        e.1 = e.1.saturating_add(up);
    }
    Some(m)
}

/// One day's rows, biggest first, for the list under the chart. A day with no
/// file is an empty list: the app was not running, which is not an error.
pub fn apps(dir: &Path, day: &str) -> Vec<(String, u64, u64)> {
    let mut v: Vec<(String, u64, u64)> = read(dir, day)
        .map(|m| m.into_iter().map(|(k, (d, u))| (k, d, u)).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| (b.1 + b.2).cmp(&(a.1 + a.2)).then_with(|| a.0.cmp(&b.0)));
    v
}

/// What a refresh of the chart's days has to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// every day in the window
    All,
    /// only the last one: the days before it are over and cannot change
    Today,
}

/// Which of the two a refresh needs, given what is already parsed and what the
/// window should hold. A completed day's file is only ever appended to while the
/// day is running, so a day that has ended parses to the same numbers for ever -
/// and re-reading seven files every twenty seconds to learn that is work with a
/// known answer.
pub fn refresh(cached: &[String], want: &[String]) -> Refresh {
    if cached.len() != want.len() || want.is_empty() {
        return Refresh::All;
    }
    if cached[..cached.len() - 1] == want[..want.len() - 1] {
        Refresh::Today
    } else {
        Refresh::All
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("v2rr-dayfile-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_day_with_traffic_reads_back_biggest_first() {
        let d = temp_dir("with");
        let mut f = std::fs::File::create(d.join("2026-12-12.tsv")).unwrap();
        writeln!(f, "chrome\t3000000\t1000000").unwrap();
        writeln!(f, "steam\t500000\t100000").unwrap();
        writeln!(f, "chrome\t1000\t500").unwrap();
        f.flush().unwrap();
        let rows = apps(&d, "2026-12-12");
        assert_eq!(rows.len(), 2, "two programs, not three rows: {rows:?}");
        // the biggest first, and two lines of the same program added together
        assert_eq!(rows[0].0, "chrome");
        assert_eq!((rows[0].1, rows[0].2), (3_001_000, 1_000_500));
        assert_eq!(rows[1].0, "steam");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_day_with_no_file_is_empty_rather_than_an_error() {
        let d = temp_dir("none");
        assert!(apps(&d, "2026-12-09").is_empty());
        assert!(read(&d, "2026-12-09").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_line_that_is_not_a_number_is_skipped_not_guessed() {
        let d = temp_dir("bad");
        let mut f = std::fs::File::create(d.join("2026-12-10.tsv")).unwrap();
        writeln!(f, "chrome\t300\t100").unwrap();
        writeln!(f, "half-written").unwrap();
        writeln!(f, "steam\tnotanumber\t5").unwrap();
        writeln!(f).unwrap();
        f.flush().unwrap();
        let rows = apps(&d, "2026-12-10");
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].0, "chrome");
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod refresh_tests {
    use super::*;

    fn days(v: &[&str]) -> Vec<String> {
        v.iter().map(|d| d.to_string()).collect()
    }

    /// The normal case: the same window, so only today's file is read again.
    #[test]
    fn the_same_window_reads_only_today() {
        let want = days(&["2026-12-07", "2026-12-08", "2026-12-09"]);
        assert_eq!(refresh(&want, &want), Refresh::Today);
    }

    /// A new day moves the window: every day in it is read.
    #[test]
    fn a_new_day_reads_the_window_again() {
        let cached = days(&["2026-12-07", "2026-12-08", "2026-12-09"]);
        let want = days(&["2026-12-08", "2026-12-09", "2026-12-10"]);
        assert_eq!(refresh(&cached, &want), Refresh::All);
    }

    /// Nothing cached yet is everything to read.
    #[test]
    fn nothing_cached_reads_everything() {
        let want = days(&["2026-12-08", "2026-12-09"]);
        assert_eq!(refresh(&[], &want), Refresh::All);
        assert_eq!(refresh(&want, &[]), Refresh::All);
    }

    /// A different count is a different window, whatever the names.
    #[test]
    fn a_different_count_reads_everything() {
        let cached = days(&["2026-12-08", "2026-12-09"]);
        let want = days(&["2026-12-07", "2026-12-08", "2026-12-09"]);
        assert_eq!(refresh(&cached, &want), Refresh::All);
    }
}
