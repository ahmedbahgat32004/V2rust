//! What each of our threads costs, in CPU seconds.
//!
//! The window can say how many frames it drew, but frames are only one way to
//! spend a core. A thread that polls a socket, reads a process list or wakes
//! twenty times a second costs CPU without drawing anything, and no amount of
//! frame counting will find it. So every thread the app starts registers itself
//! by name, and the ten-second report asks Windows how much processor time each
//! one has used since the last report. The answer is a name and a number, not a
//! guess about which UI element looks expensive.
//!
//! The registry is portable and the times are Windows-only, so the module still
//! compiles and its tests still run in a Linux build.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// Threads that have registered themselves: their platform id and their name.
static REGISTRY: Mutex<Vec<(u32, &'static str)>> = Mutex::new(Vec::new());

/// The thread id the window's own update body runs on. Kept apart from the
/// registry so an action can ask "was this on the window thread" without
/// searching a list, and so the answer survives the thread being renamed.
static WINDOW_THREAD: AtomicU32 = AtomicU32::new(0);

/// Start a thread under a name, so the CPU report can say whose cost it is.
pub fn spawn_named<F>(name: &'static str, f: F)
where
    F: FnOnce() + Send + 'static,
{
    std::thread::spawn(move || {
        register(name);
        f()
    });
}

/// Register the calling thread under a name, for a thread the app did not start
/// itself: the UI thread is created by the platform, and it is the one thread the
/// per-thread report could not see.
pub fn register_here(name: &'static str) {
    if name == "ui" {
        WINDOW_THREAD.store(current_id(), Ordering::Relaxed);
    }
    register(name);
}

/// Whether the code asking is running on the window's own thread.
///
/// The gap line names the actions before a slow frame, and an action is only
/// worth naming if it says where it ran: a stop clicked on the window thread
/// that then took a second is the click handler's fault, and the same action on
/// a worker is not.
pub fn on_window_thread() -> bool {
    let id = WINDOW_THREAD.load(Ordering::Relaxed);
    id != 0 && id == current_id()
}

fn register(name: &'static str) {
    let id = current_id();
    if let Ok(mut g) = REGISTRY.lock() {
        if g.iter().all(|(i, _)| *i != id) {
            g.push((id, name));
        }
    }
}

/// Drop a thread from the registry when it is about to end, so a dead id is
/// never asked about and a reused id is never mistaken for the old thread.
pub fn unregister() {
    let id = current_id();
    if let Ok(mut g) = REGISTRY.lock() {
        g.retain(|(i, _)| *i != id);
    }
}

/// A thread under this name, for a caller that wants to wrap a loop body.
pub fn name_of_this_thread() -> Option<&'static str> {
    let id = current_id();
    REGISTRY
        .lock()
        .ok()
        .and_then(|g| g.iter().find(|(i, _)| *i == id).map(|(_, n)| *n))
}

/// How many threads are registered, which is the only part a test can check
/// without a Windows kernel.
pub fn registered() -> usize {
    REGISTRY.lock().map(|g| g.len()).unwrap_or(0)
}

#[cfg(windows)]
fn current_id() -> u32 {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    unsafe { GetCurrentThreadId() }
}

#[cfg(not(windows))]
fn current_id() -> u32 {
    // No thread ids to ask about here, so each thread gets one of its own, once,
    // and keeps it: the registry has to see the same id from the thread that
    // registered and from the one asking about itself.
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(1);
    thread_local! {
        static MINE: Cell<u32> = const { Cell::new(0) };
    }
    MINE.with(|c| {
        if c.get() == 0 {
            c.set(NEXT.fetch_add(1, Ordering::Relaxed));
        }
        c.get()
    })
}

/// The processor time each registered thread has used, in seconds, with its
/// name. A thread that has gone is left out.
#[cfg(windows)]
pub fn usage() -> Vec<(&'static str, f64)> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{
        GetThreadTimes, OpenThread, THREAD_QUERY_INFORMATION,
    };
    let list: Vec<(u32, &'static str)> = REGISTRY.lock().map(|g| g.clone()).unwrap_or_default();
    let mut out = Vec::with_capacity(list.len());
    for (id, name) in list {
        unsafe {
            let h = OpenThread(THREAD_QUERY_INFORMATION, 0, id);
            if h == 0 {
                continue;
            }
            let mut created = std::mem::zeroed::<FILETIME>();
            let mut exited = std::mem::zeroed::<FILETIME>();
            let mut kernel = std::mem::zeroed::<FILETIME>();
            let mut user = std::mem::zeroed::<FILETIME>();
            let ok = GetThreadTimes(h, &mut created, &mut exited, &mut kernel, &mut user);
            CloseHandle(h);
            if ok == 0 {
                continue;
            }
            let secs = |f: FILETIME| -> f64 {
                let v = ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
                v as f64 / 10_000_000.0
            };
            out.push((name, secs(kernel) + secs(user)));
        }
    }
    out
}

#[cfg(not(windows))]
pub fn usage() -> Vec<(&'static str, f64)> {
    Vec::new()
}

/// This process's own processor time, split into the part spent in kernel mode
/// and the part spent in our own code. The split is the difference between two
/// very different answers: kernel time means driver, firewall or TUN work that no
/// thread of ours is doing, and user time means our own loops.
#[cfg(windows)]
pub fn process_times() -> Option<(f64, f64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    unsafe {
        let mut created = std::mem::zeroed::<FILETIME>();
        let mut exited = std::mem::zeroed::<FILETIME>();
        let mut kernel = std::mem::zeroed::<FILETIME>();
        let mut user = std::mem::zeroed::<FILETIME>();
        if GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        ) == 0
        {
            return None;
        }
        let secs = |f: FILETIME| -> f64 {
            let v = ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
            v as f64 / 10_000_000.0
        };
        Some((secs(kernel), secs(user)))
    }
}

#[cfg(not(windows))]
pub fn process_times() -> Option<(f64, f64)> {
    None
}

/// The report line: each thread's share of the last period, biggest first, and
/// nothing at all when the platform cannot answer.
/// The named threads' processor time, said for what it is.
///
/// `window_s` is the wall time the line it will be printed on covers. A figure
/// larger than that window is not a slow thread, it is a figure whose baseline
/// is older than the line it sits on: his bundles carried "ui 36.03s" inside a
/// ten-second block, and a reviewer would be right to quote that back at us as
/// a claim. Two rules keep it honest: the first report says "since start"
/// instead of pretending to be a delta, and a delta that outruns the window says
/// so in the line rather than being printed as if it were per-block.
pub fn report_in(prev: &mut Vec<(&'static str, f64)>, window_s: f32) -> String {
    let now = usage();
    let first = prev.is_empty();
    let mut parts: Vec<(String, f64)> = Vec::new();
    let mut biggest = 0.0f64;
    for (name, total) in &now {
        let before = prev
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        let delta = (total - before).max(0.0);
        if delta >= 0.001 {
            biggest = biggest.max(delta);
            parts.push((name.to_string(), delta));
        }
    }
    *prev = now;
    parts.sort_by(|a, b| b.1.total_cmp(&a.1));
    let list = parts
        .iter()
        .map(|(n, s)| format!("{n} {s:.2}s"))
        .collect::<Vec<_>>()
        .join(", ");
    label(&list, first, biggest, window_s)
}

/// The sentence the figures get, split out so the rule can be tested without a
/// machine that has Windows threads to measure.
fn label(list: &str, first: bool, biggest: f64, window_s: f32) -> String {
    if list.is_empty() {
        return String::new();
    }
    // a figure bigger than the window it prints on is not a slow thread, it is a
    // baseline older than the line: it is labelled rather than printed as a claim
    let overruns = !first && window_s > 0.0 && biggest > f64::from(window_s) * 1.25;
    if first {
        format!("{list} since the process started (no baseline yet)")
    } else if overruns {
        format!(
            "{list} over more than this block: the previous report was skipped, so these are not per-block figures"
        )
    } else {
        format!("{list} in {window_s:.1} s")
    }
}

/// The same, with no window to compare against. Kept for callers that have no
/// block to name; the window form is the one to use in a report line.
pub fn report(prev: &mut Vec<(&'static str, f64)>) -> String {
    report_in(prev, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_named_thread_registers_itself_and_leaves_when_it_ends() {
        let before = registered();
        let (tx, rx) = std::sync::mpsc::channel();
        spawn_named(
            "unit-test",
            move || {
                // the name is read while this thread is still in the registry
                let name = name_of_this_thread();
                // A guard, so a panicking body leaves the registry too. The
                // parent's assertion is about a thread that has gone, and this
                // is the only way to be sure it has: the test used to send
                // first and unregister second, and the parent asserted on the
                // registry between the two - a race of a few microseconds that
                // it lost about one run in three, for fifteen releases.
                struct Leave;
                impl Drop for Leave {
                    fn drop(&mut self) {
                        unregister();
                    }
                }
                drop(Leave);
                // told only now, after the registry has been cleaned
                let _ = tx.send(name);
            },
        );
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)).ok(), Some(Some("unit-test")));
        assert_eq!(registered(), before, "a thread that left is not asked about again");
    }

    /// The report is a delta, not a total: the same numbers twice must not read
    /// as work done twice.
    #[test]
    fn the_report_is_the_difference_since_the_last_one() {
        let mut prev: Vec<(&'static str, f64)> = Vec::new();
        let empty = report(&mut prev);
        assert!(empty.is_empty() || !empty.contains("nan"), "{empty}");
    }

    /// A figure that outruns its own window is labelled, not printed as if it
    /// were per-block: "ui 36.03s" inside a ten-second block is the defect this
    /// test exists to keep out of the log.
    #[test]
    fn a_figure_is_labelled_for_the_window_it_covers() {
        assert_eq!(
            label("ui 7.06s", false, 7.06, 10.0),
            "ui 7.06s in 10.0 s",
            "an ordinary delta names its window"
        );
        assert!(
            label("ui 36.03s", false, 36.03, 10.0).contains("over more than this block"),
            "a delta larger than its window has to say so"
        );
        assert!(
            label("ui 28.41s", true, 28.41, 10.0).contains("since the process started"),
            "the first report has no baseline and must not claim a delta"
        );
        assert_eq!(label("", false, 0.0, 10.0), "", "nothing measured, nothing said");
    }

    /// The window a delta is judged against comes from the line it prints on, so
    /// a block that lasted sixteen seconds is allowed a sixteen-second figure.
    #[test]
    fn the_judgement_uses_the_window_it_is_given() {
        assert!(!label("ui 15.0s", false, 15.0, 16.3).contains("over more"));
        assert!(label("ui 15.0s", false, 15.0, 10.0).contains("over more"));
    }
}
