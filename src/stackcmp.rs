//! The tunnel measurement: how fast the connection actually is, measured once
//! and remembered.
//!
//! There used to be three stacks to compare and a table to compare them in. The
//! switch is gone - gvisor is the only stack - so what is left is the
//! measurement itself: one record, replaced by the next run rather than piling
//! up, with the ping through the tunnel, the download through the tunnel, when
//! it ran and on which server.
//!
//! Everything here is arithmetic and text, so it can be tested without a
//! window and without a tunnel.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The one stack there is. Kept as a name rather than removed outright: the
/// record in the state file is keyed by it, and a stored file from before the
/// removal still has to be read.
pub const STACK: &str = "gvisor";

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

    /// Forget the runs for stacks that no longer exist. Called when the state
    /// file is read, so a measurement for a stack the window cannot show is not
    /// carried into a build that cannot produce another one.
    pub fn drop_stacks(&mut self, gone: &[&str]) {
        for name in gone {
            self.runs.remove(&name.trim().to_lowercase());
        }
    }

    pub fn get(&self, stack: &str) -> Option<&Run> {
        self.runs.get(&stack.trim().to_lowercase())
    }

    /// The measurement, if there is one.
    pub fn rows(&self) -> Vec<(&'static str, Option<&Run>)> {
        vec![(STACK, self.runs.get(STACK))]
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

    /// One row, and it is the row for the one stack there is. The old shape of
    /// this test checked three rows in the switch's order; the switch is gone,
    /// so what it asserts now is that a stored run for a stack that no longer
    /// exists is not drawn and does not shift anything.
    #[test]
    fn the_table_has_one_row_and_it_is_the_measurement() {
        let mut t = Table::default();
        t.record("mixed", run("Berlin", 35.0, 15.0, 8 << 20));
        let rows = t.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "gvisor");
        assert!(rows[0].1.is_none(), "a run for a stack that is gone is not drawn");
        t.record("gvisor", run("Berlin", 40.0, 10.0, 8 << 20));
        let rows = t.rows();
        assert_eq!(rows[0].1.unwrap().mbps, Some(10.0));
    }

    /// A run for a stack that no longer exists is dropped when the file is
    /// read, and a run for the stack that is left is kept.
    #[test]
    fn the_runs_for_removed_stacks_are_dropped() {
        let mut t = Table::default();
        t.record("gvisor", run("Berlin", 40.0, 10.0, 8 << 20));
        t.record("mixed", run("Berlin", 35.0, 15.0, 8 << 20));
        t.record("system", run("Cairo", 30.0, 30.0, 8 << 20));
        t.drop_stacks(&["mixed", "system"]);
        assert_eq!(t.runs.len(), 1);
        assert!(t.get("gvisor").is_some());
        assert!(t.get("mixed").is_none());
        assert!(t.get("system").is_none());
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

}
