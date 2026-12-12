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
