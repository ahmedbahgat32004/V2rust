//! One file that says how the last run ended.
//!
//! A release build aborts on panic, so a fault anywhere (a thread, the UI, the
//! connect path) closes the window with no message. This writes
//! `%APPDATA%\V2RayRust\crash.log`:
//!
//! - a `==== start` line when the app comes up, saying whether the previous run
//!   ended cleanly,
//! - a `==== crash` block (message, location, thread, backtrace and the last log
//!   lines) if anything panics,
//! - a `==== clean exit` line when the user closes the app normally.
//!
//! So a file that ends in `==== start` with no exit line is a run that died, and
//! the block above it is why. The file is kept small enough to send as one file.

use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// Has this run written its ending yet? A clean exit line and a crash block are
/// both endings, and neither may be followed by the other.
static ENDED: AtomicBool = AtomicBool::new(false);

pub type Logs = Arc<Mutex<VecDeque<String>>>;

static LOGS: OnceLock<Logs> = OnceLock::new();
static PREV_CLEAN: OnceLock<bool> = OnceLock::new();

const MAX_BYTES: u64 = 96 * 1024;
const KEEP_BYTES: usize = 48 * 1024;
const LOG_TAIL: usize = 40;

pub fn path() -> PathBuf {
    crate::store::data_dir().join("crash.log")
}

/// Did the run before this one finish by itself?
pub fn previous_run_was_clean() -> bool {
    *PREV_CLEAN.get().unwrap_or(&true)
}

/// Hand the log panel's buffer over, so a crash block carries the last lines.
pub fn attach_logs(logs: Logs) {
    let _ = LOGS.set(logs);
}

/// Does this file say the run before ended by itself?
pub fn ended_cleanly(text: &str) -> bool {
    match text.lines().filter(|l| l.starts_with("====")).next_back() {
        Some(last) => last.contains("clean exit"),
        None => true,
    }
}

/// Install the panic hook and open a new session in the file.
pub fn init() {
    let prev = std::fs::read_to_string(path()).ok();
    let clean = prev.as_deref().map(ended_cleanly).unwrap_or(true);
    let _ = PREV_CLEAN.set(clean);

    append(&format!(
        "==== start {} version {} pid {} ({})\n",
        now(),
        env!("CARGO_PKG_VERSION"),
        std::process::id(),
        if clean {
            "previous run ended cleanly"
        } else {
            "previous run did NOT end cleanly"
        }
    ));

    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let mut s = String::new();
        s.push_str(&format!("==== crash {}\n", now()));
        let msg = if let Some(m) = info.payload().downcast_ref::<&str>() {
            (*m).to_string()
        } else if let Some(m) = info.payload().downcast_ref::<String>() {
            m.clone()
        } else {
            "a panic with no message".to_string()
        };
        s.push_str(&format!("panic: {msg}\n"));
        if let Some(loc) = info.location() {
            s.push_str(&format!("at: {}:{}:{}\n", loc.file(), loc.line(), loc.column()));
        }
        let t = std::thread::current();
        s.push_str(&format!("thread: {}\n", t.name().unwrap_or("<unnamed>")));
        s.push_str("backtrace:\n");
        s.push_str(&format!("{}\n", std::backtrace::Backtrace::force_capture()));
        s.push_str("last log lines:\n");
        if let Some(logs) = LOGS.get() {
            if let Ok(g) = logs.lock() {
                let n = g.len();
                for line in g.iter().skip(n.saturating_sub(LOG_TAIL)) {
                    s.push_str("  ");
                    s.push_str(line);
                    s.push('\n');
                }
            }
        }
        s.push_str("==== end of crash\n");
        ENDED.store(true, Ordering::SeqCst);
        append(&s);
        previous(info);
    }));
}

/// The app is closing by itself, on purpose.
pub fn note_clean_exit() {
    if ENDED.swap(true, Ordering::SeqCst) {
        return;
    }
    append(&format!("==== clean exit {}\n", now()));
}

/// Has this run already written how it ended?
pub fn ended() -> bool {
    ENDED.load(Ordering::SeqCst)
}

fn append(text: &str) {
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // keep it small: the user has to be able to send it in one message
    if let Ok(md) = std::fs::metadata(&p) {
        if md.len() > MAX_BYTES {
            if let Ok(all) = std::fs::read(&p) {
                let mut start = all.len().saturating_sub(KEEP_BYTES);
                while start < all.len() && all[start] != b'\n' {
                    start += 1;
                }
                let _ = std::fs::write(&p, &all[start.min(all.len())..]);
            }
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = f.write_all(text.as_bytes());
        let _ = f.flush();
    }
}

/// UTC, so the file never lies about which hour it was.
fn now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}Z",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as i64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unfinished_run_is_not_clean() {
        assert!(ended_cleanly(""));
        // a file that stops at a start line is a run that never closed
        assert!(!ended_cleanly("==== start 2026-01-01 00:00:00Z version 1.20.0 pid 7\n"));
        assert!(!ended_cleanly(
            "==== start 1\n==== crash 2\npanic: boom\n==== end of crash\n"
        ));
        assert!(ended_cleanly(
            "==== crash 2\n==== end of crash\n==== start 3\n==== clean exit 4\n"
        ));
        // a crash after a clean exit in the same file is still a crash
        assert!(!ended_cleanly(
            "==== clean exit 4\n==== start 5\n==== crash 6\n==== end of crash\n"
        ));
    }

    #[test]
    fn dates_are_right() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_000), (2024, 10, 4));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
    }
}
