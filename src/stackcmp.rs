//! One measurement per tunnel stack, kept side by side.
//!
//! The switch that picks the stack is only worth having if the choice can be
//! made on a number. Three manual runs, each remembered by hand, is not a
//! comparison: the server has to be the same, the download has to be the same
//! size, and the two numbers have to be readable at once.
//!
//! So a measurement is one record per stack - the ping through the tunnel, the
//! download through the tunnel, when it ran and on which server - and a later
//! run on the same stack replaces the old one instead of piling up. The table
//! is the three stacks in a fixed order, with the numbers that exist and a dash
//! where one does not.
//!
//! Everything here is arithmetic and text, so it can be tested without a
//! window and without a tunnel.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The stacks the switch offers, in the order the table shows them.
pub const STACKS: [&str; 3] = ["gvisor", "mixed", "system"];

/// One run of the measurement on one stack.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// Round trip through the tunnel, in milliseconds. `None` when the core
    /// could not answer the delay test, which is a fact worth showing as a dash
    /// rather than as a zero.
    #[serde(default)]
    pub ping_ms: Option<f32>,
    /// Download through the tunnel, in megabytes per second.
    #[serde(default)]
    pub mbps: Option<f32>,
    /// When it ran, in seconds since the epoch.
    #[serde(default)]
    pub at: i64,
    /// How many bytes the download actually moved, so a run that was cut short
    /// cannot pass for a full one.
    #[serde(default)]
    pub bytes: u64,
    /// The server it ran on. Two runs on different servers are not a
    /// comparison, and the table says so instead of implying one.
    #[serde(default)]
    pub server: String,
}

impl Run {
    /// Whether this run measured the same thing as that one: the same server
    /// and a download that moved the same number of bytes.
    pub fn comparable_with(&self, other: &Run) -> bool {
        !self.server.trim().is_empty()
            && self.server == other.server
            && self.bytes > 0
            && self.bytes == other.bytes
    }
}

/// The unit the numbers in a table were recorded in. 1 is megabytes per second
/// with a megabyte of 1024*1024 bytes, and it is what every table this build
/// writes carries.
///
/// What has no stamp: 1.133 and 1.134 wrote megabits per second, eight times too
/// large for the same download, and 1.135 and 1.136 wrote the corrected
/// megabytes without recording that they had. Those four are indistinguishable
/// in the file - the bytes and the seconds behind each number were never
/// stored - so an unstamped table is dropped whole. That costs the two good
/// builds' measurements as well as the two bad ones, which is the price of
/// never showing one stack as eight times faster than another because it was
/// measured by a different build. A fresh run replaces what is lost in a
/// minute.
pub const UNIT: u32 = 1;

/// What has been measured so far, one record per stack.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Table {
    /// the unit the recorded numbers are in; a table read from a file with any
    /// other value is discarded whole
    pub unit: u32,
    #[serde(default)]
    pub runs: BTreeMap<String, Run>,
}

impl Default for Table {
    fn default() -> Self {
        Table {
            unit: UNIT,
            runs: BTreeMap::new(),
        }
    }
}

impl<'de> Deserialize<'de> for Table {
    fn deserialize<D>(d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            unit: u32,
            #[serde(default)]
            runs: BTreeMap<String, Run>,
        }
        let raw = Raw::deserialize(d)?;
        if raw.unit == UNIT {
            Ok(Table {
                unit: UNIT,
                runs: raw.runs,
            })
        } else {
            // a table from a build whose rate was wrong: nothing in it can be
            // trusted beside a number from this one
            Ok(Table::default())
        }
    }
}

impl Table {
    /// Keep this run for this stack, replacing whatever that stack had. A
    /// comparison is of the latest state of each stack, not a history: two
    /// numbers from different days on the same page would be a trap.
    pub fn record(&mut self, stack: &str, run: Run) {
        let key = stack.trim().to_lowercase();
        if key.is_empty() {
            return;
        }
        self.runs.insert(key, run);
    }

    pub fn get(&self, stack: &str) -> Option<&Run> {
        self.runs.get(&stack.trim().to_lowercase())
    }

    /// The three stacks in the order the switch shows them, each with its run
    /// or nothing.
    pub fn rows(&self) -> Vec<(&'static str, Option<&Run>)> {
        STACKS
            .iter()
            .map(|s| (*s, self.runs.get(*s)))
            .collect()
    }

    /// The server every recorded run used, when they all used the same one.
    /// `None` when nothing has been measured or when the runs are not
    /// comparable, which is the case the table has to say out loud.
    pub fn one_server(&self) -> Option<&str> {
        let mut names = self.runs.values().map(|r| r.server.trim()).filter(|s| !s.is_empty());
        let first = names.next()?;
        if names.all(|s| s == first) {
            Some(first)
        } else {
            None
        }
    }

    /// The faster of two stacks, with how many times faster, when both were
    /// measured on the same server with the same download.
    pub fn faster(&self, a: &str, b: &str) -> Option<(&'static str, f32)> {
        let (ra, rb) = (self.get(a)?, self.get(b)?);
        if !ra.comparable_with(rb) {
            return None;
        }
        let (sa, sb) = (ra.mbps?, rb.mbps?);
        if sa <= 0.0 || sb <= 0.0 {
            return None;
        }
        let (win, hi, lo) = if sa >= sb {
            (self.name(a), sa, sb)
        } else {
            (self.name(b), sb, sa)
        };
        Some((win, hi / lo))
    }

    fn name(&self, key: &str) -> &'static str {
        STACKS
            .iter()
            .find(|s| **s == key.trim().to_lowercase())
            .copied()
            .unwrap_or("gvisor")
    }
}

/// A ping for the table: whole milliseconds, or a dash.
pub fn ping_text(v: Option<f32>) -> String {
    match v {
        Some(ms) if ms.is_finite() && ms >= 0.0 => format!("{:.0} ms", ms),
        _ => "-".to_string(),
    }
}

/// A download for the table: one decimal, or a dash.
pub fn speed_text(v: Option<f32>) -> String {
    match v {
        Some(mb) if mb.is_finite() && mb >= 0.0 => format!("{:.1} MB/s", mb),
        _ => "-".to_string(),
    }
}

/// The download rate a run measured, in megabytes per second, with a megabyte
/// being 1024*1024 bytes - the same megabyte the traffic page shows.
///
/// The rate used to be computed as `bytes * 8 / seconds`, which is megabits,
/// and then printed as "MB/s". On a page whose only job is to compare two
/// numbers, eight times the real rate is not a rounding difference: it is the
/// wrong number in both rows, and the faster-stack sentence was built on it.
pub fn speed_mbps(bytes: u64, secs: f64) -> Option<f32> {
    if bytes == 0 || !secs.is_finite() || secs <= 0.0 {
        return None;
    }
    Some((bytes as f64 / (1024.0 * 1024.0) / secs) as f32)
}

/// What the table can say about the runs it holds. The sentence a person acts
/// on lives here rather than in the draw function, so the rule that decides it
/// is the rule that is tested.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// nothing measured, or only one stack: there is nothing to compare yet
    Nothing,
    /// runs that are not a comparison: a different server, or a download that
    /// moved a different number of bytes
    NotComparable,
    /// this stack measured faster than that one on the same server and download
    Faster {
        win: &'static str,
        times: f32,
        loser: &'static str,
    },
}

/// Which stack is faster, if any two runs are comparable.
pub fn verdict(t: &Table) -> Verdict {
    if t.runs.is_empty() {
        return Verdict::Nothing;
    }
    if t.one_server().is_none() {
        return Verdict::NotComparable;
    }
    // the same server is not enough: a download that moved a different number
    // of bytes measured a different thing, and two numbers like that are not a
    // comparison either
    let mut sizes: Vec<u64> = t
        .runs
        .values()
        .filter(|r| r.mbps.is_some())
        .map(|r| r.bytes)
        .collect();
    sizes.sort_unstable();
    sizes.dedup();
    if sizes.len() > 1 {
        return Verdict::NotComparable;
    }
    let mut best: Option<(&'static str, f32, &'static str)> = None;
    for a in STACKS {
        for b in STACKS {
            if a >= b {
                continue;
            }
            if let Some((win, times)) = t.faster(a, b) {
                if best.map(|(_, t, _)| times > t).unwrap_or(true) {
                    best = Some((win, times, if win == a { b } else { a }));
                }
            }
        }
    }
    match best {
        Some((win, times, loser)) => Verdict::Faster { win, times, loser },
        None => Verdict::Nothing,
    }
}

/// When a run happened, as an age rather than a date: a comparison is about
/// which number is newer, and "3 min ago" answers that without a calendar.
pub fn when_text(at: i64, now: i64) -> String {
    let age = now.saturating_sub(at).max(0);
    match age {
        0..=59 => "just now".to_string(),
        60..=3599 => format!("{} min ago", age / 60),
        3600..=86399 => format!("{} h ago", age / 3600),
        86400..=172799 => "yesterday".to_string(),
        _ => format!("{} days ago", age / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(server: &str, ping: f32, mbps: f32, bytes: u64) -> Run {
        Run {
            ping_ms: Some(ping),
            mbps: Some(mbps),
            at: 1_700_000_000,
            bytes,
            server: server.to_string(),
        }
    }

    /// The finding this closes: a second run replaces the first for that stack
    /// rather than adding a row, so the table cannot show two numbers for one
    /// stack and leave the reader to guess which is current.
    #[test]
    fn a_second_run_replaces_the_first() {
        let mut t = Table::default();
        t.record("gvisor", run("Berlin", 40.0, 10.0, 8 << 20));
        t.record("gvisor", run("Berlin", 38.0, 12.5, 8 << 20));
        assert_eq!(t.runs.len(), 1);
        assert_eq!(t.get("gvisor").unwrap().mbps, Some(12.5));
        assert_eq!(t.get("Gvisor").unwrap().ping_ms, Some(38.0), "the name is not case sensitive");
    }

    /// A table written by a build whose rate was eight times too high is not
    /// carried into this one: its numbers cannot be converted, because the bytes
    /// and seconds they came from were never stored, and beside a correct number
    /// they would read as a stack being eight times faster.
    #[test]
    fn a_table_from_before_the_unit_stamp_is_dropped() {
        let old = r#"{"runs":{"gvisor":{"ping_ms":40.0,"mbps":80.0,"at":1,"bytes":8388608,"server":"Berlin"}}}"#;
        let back: Table = serde_json::from_str(old).unwrap();
        assert!(back.runs.is_empty(), "the megabits table is not carried over");
        assert_eq!(back.unit, UNIT);
        // and a table written by this build round-trips with its numbers
        let mut t = Table::default();
        t.record("gvisor", run("Berlin", 40.0, 10.0, 8 << 20));
        let text = serde_json::to_string(&t).unwrap();
        assert!(text.contains("\"unit\":1"));
        let back: Table = serde_json::from_str(&text).unwrap();
        assert_eq!(back, t);
    }

    /// Two runs on the same server with different byte counts are not a
    /// comparison either, and the page says so instead of saying nothing.
    #[test]
    fn a_different_download_is_not_a_comparison() {
        let mut t = Table::default();
        t.record("gvisor", run("Berlin", 40.0, 10.0, 8 << 20));
        t.record("mixed", run("Berlin", 35.0, 15.0, 4 << 20));
        assert_eq!(verdict(&t), Verdict::NotComparable);
    }

    /// The table is the three stacks in the switch's order, with a dash where a
    /// stack has not been measured, so it does not jump around as runs land.
    #[test]
    fn the_rows_are_the_three_stacks_in_order() {
        let mut t = Table::default();
        t.record("mixed", run("Berlin", 35.0, 15.0, 8 << 20));
        let rows = t.rows();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].0, "gvisor");
        assert!(rows[0].1.is_none());
        assert_eq!(rows[1].0, "mixed");
        assert_eq!(rows[1].1.unwrap().mbps, Some(15.0));
        assert_eq!(rows[2].0, "system");
        assert!(rows[2].1.is_none());
    }

    /// Two runs are only a comparison on the same server with the same
    /// download. Anything else is two numbers, and saying which is faster from
    /// them would be a guess.
    #[test]
    fn a_comparison_needs_the_same_server_and_the_same_download() {
        let mut t = Table::default();
        t.record("gvisor", run("Berlin", 40.0, 10.0, 8 << 20));
        t.record("mixed", run("Berlin", 35.0, 15.0, 8 << 20));
        assert_eq!(t.one_server(), Some("Berlin"));
        let (win, times) = t.faster("gvisor", "mixed").expect("comparable");
        assert_eq!(win, "mixed");
        assert!((times - 1.5).abs() < 0.001, "{times}");

        // a different server is not a comparison
        let mut t2 = t.clone();
        t2.record("system", run("Cairo", 30.0, 30.0, 8 << 20));
        assert_eq!(t2.one_server(), None);
        assert_eq!(t2.faster("gvisor", "system"), None);

        // nor is a download that moved a different number of bytes
        let mut t3 = t.clone();
        t3.record("system", run("Berlin", 30.0, 30.0, 4 << 20));
        assert_eq!(t3.faster("gvisor", "system"), None);
        assert_eq!(t3.one_server(), Some("Berlin"), "the server is still the same one");
    }

    /// A missing number is a dash, never a zero: a ping the core did not answer
    /// is not a ping of zero milliseconds.
    #[test]
    fn a_missing_number_is_a_dash() {
        assert_eq!(ping_text(None), "-");
        assert_eq!(ping_text(Some(f32::NAN)), "-");
        assert_eq!(ping_text(Some(0.0)), "0 ms");
        assert_eq!(ping_text(Some(41.6)), "42 ms");
        assert_eq!(speed_text(None), "-");
        assert_eq!(speed_text(Some(13.44)), "13.4 MB/s");
        assert_eq!(speed_text(Some(0.0)), "0.0 MB/s");
    }

    /// The age of a run, which is what tells the reader whether the number is
    /// from this session or from last week.
    #[test]
    fn the_age_of_a_run() {
        let now = 1_700_000_000;
        assert_eq!(when_text(now, now), "just now");
        assert_eq!(when_text(now - 90, now), "1 min ago");
        assert_eq!(when_text(now - 7200, now), "2 h ago");
        assert_eq!(when_text(now - 90000, now), "yesterday");
        assert_eq!(when_text(now - 4 * 86400, now), "4 days ago");
        assert_eq!(when_text(now + 500, now), "just now", "a clock that went backwards");
    }

    /// A table written to the state file and read back is the same table: the
    /// comparison has to survive the restart that follows flipping the switch.
    #[test]
    fn the_table_survives_a_round_trip_through_the_state_file() {
        let mut t = Table::default();
        t.record("gvisor", run("Berlin", 40.0, 10.0, 8 << 20));
        let text = serde_json::to_string(&t).unwrap();
        let back: Table = serde_json::from_str(&text).unwrap();
        assert_eq!(back, t);
        // and an older state file with no table at all reads as an empty one
        let empty: Table = serde_json::from_str("{}").unwrap();
        assert!(empty.runs.is_empty());
    }

    /// The rate is megabytes, not megabits: 8 MB in 4 s is 2.0 MB/s, and the
    /// number the app used to store was 16.0 - eight times too high.
    #[test]
    fn the_rate_is_megabytes_per_second() {
        assert_eq!(speed_mbps(8 * 1024 * 1024, 4.0), Some(2.0));
        assert_eq!(speed_mbps(1024 * 1024, 1.0), Some(1.0));
        assert_eq!(speed_mbps(0, 1.0), None);
        assert_eq!(speed_mbps(1024, 0.0), None);
        assert_eq!(speed_mbps(1024, f64::NAN), None);
        // and it is the figure the table prints
        assert_eq!(speed_text(speed_mbps(8 * 1024 * 1024, 2.0)), "4.0 MB/s");
    }

    /// The sentence the reader acts on: it needs two comparable runs, and it
    /// names the faster stack. One run, or runs on different servers, say
    /// nothing.
    #[test]
    fn the_verdict_names_the_faster_stack_only_when_the_runs_compare() {
        let mut t = Table::default();
        assert_eq!(verdict(&t), Verdict::Nothing);
        t.record("gvisor", run("Berlin", 40.0, 10.0, 8 << 20));
        assert_eq!(verdict(&t), Verdict::Nothing, "one stack is not a comparison");
        t.record("mixed", run("Berlin", 35.0, 15.0, 8 << 20));
        assert_eq!(
            verdict(&t),
            Verdict::Faster { win: "mixed", times: 1.5, loser: "gvisor" }
        );
        t.record("system", run("Cairo", 30.0, 30.0, 8 << 20));
        assert_eq!(verdict(&t), Verdict::NotComparable, "another server");
    }

    /// Three comparable runs: the winner is the fastest of them, against the
    /// slowest, which is the widest gap the table can honestly state.
    #[test]
    fn the_verdict_takes_the_fastest_against_the_slowest() {
        let mut t = Table::default();
        t.record("gvisor", run("Berlin", 40.0, 10.0, 8 << 20));
        t.record("mixed", run("Berlin", 35.0, 15.0, 8 << 20));
        t.record("system", run("Berlin", 38.0, 20.0, 8 << 20));
        assert_eq!(
            verdict(&t),
            Verdict::Faster { win: "system", times: 2.0, loser: "gvisor" }
        );
    }
}
