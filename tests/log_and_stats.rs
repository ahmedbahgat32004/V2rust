//! The log page and the per-app numbers: what each of them costs per line, and
//! when the first reading is allowed to happen.
//!
//! Both are doors on the wiring rather than on the drawing: the log page has to
//! hand the row builder the log and its own push count, and the first per-app
//! fetch has to wait for the core's line instead of paying a timeout.

use std::fs;
use std::path::Path;

fn source(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
    fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        .replace("\r\n", "\n")
}

/// The line a byte offset falls on, so a gate that fails says where to look.
fn line_of(s: &str, at: usize) -> usize {
    s[..at].matches('\n').count() + 1
}

/// The Log page keeps its rows as the log grows: the lines that are new, and the
/// run a line leaving the front can change. It used to rebuild every row when
/// the line count or the last line changed, which with the detailed log on and
/// the window at its cap was 2000 rows per line.
#[test]
fn the_log_page_folds_only_what_is_new() {
    // the page asks its host for the rows, and the host is where the log and its
    // push count meet the builder
    let page = source("src/page.rs");
    let at = page
        .find("let rows = host.rows(log_level, &log_search);")
        .unwrap_or_else(|| {
            panic!(
                "src/page.rs - the page does not take its rows from the host, so every line it \
                 draws is worked out from the whole window"
            )
        });
    assert!(
        page[..at].contains("fn rows(&mut self, level: u8, search: &str) -> Arc<Vec<LogRow>>"),
        "src/page.rs:{} - the host is not asked for the rows at all",
        line_of(&page, at)
    );
    let bin = source("src/ui/log.rs");
    assert!(
        bin.contains("built.sync(&g.lines, g.pushed, level, search)"),
        "src/ui/log.rs - the window does not give the builder the log and its push count, so it \
         cannot tell an append from a slide"
    );
    // the log has to carry the count, and the push has to move it
    let lib = source("src/lib.rs");
    assert!(
        lib.contains("pub pushed: u64"),
        "src/lib.rs - the log does not count its lines, so a reader cannot tell a new line from \
         a new line and one that left"
    );
    let core = source("src/core_proc.rs");
    assert!(
        core.contains("g.pushed += 1;"),
        "src/core_proc.rs - a pushed line does not move the count"
    );
    // and the old whole-window key is gone
    assert!(
        !bin.contains("h.finish()"),
        "src/ui/log.rs - the page still keys its rows on the window's ends"
    );
}

/// The first per-app fetch waits for the core's own line about its endpoint, and
/// that wait is paid once per session - not a timeout on every refresh.
#[test]
fn the_first_stats_fetch_waits_for_the_core_and_no_refresh_does() {
    // the core's line is what the wait is for, and it is the core's own words
    let core = source("src/core_proc.rs");
    assert!(
        core.contains("crate::stats::note_line(&line);"),
        "src/core_proc.rs - the core's lines never reach the stats module, so nothing can tell \
         when the endpoint is up"
    );
    assert!(
        core.contains("crate::stats::reset_listening();"),
        "src/core_proc.rs - a new core starts with the last one's endpoint marked ready"
    );
    let st = source("src/stats.rs");
    assert!(
        st.contains("low.contains(\"restful api\") && low.contains(\"listen\")"),
        "src/stats.rs - the endpoint's readiness is not taken from the core's own line"
    );
    // the connection waits once, and then asks once
    let t = source("src/ui/traffic.rs");
    let wait = t
        .find("v2rayrust::stats::wait_listening(")
        .unwrap_or_else(|| {
            panic!(
                "src/ui/traffic.rs - the first fetch after a connection does not wait for the \
                 core's line, so it races the listener and pays a timeout"
            )
        });
    let fetch = t
        .find("(v2rayrust::stats::fetch(port, &secret), Vec::new())")
        .unwrap_or_else(|| {
            panic!(
                "src/ui/traffic.rs - the first fetch is not a single request after the wait"
            )
        });
    assert!(
        wait < fetch,
        "src/ui/traffic.rs:{} - the fetch is made before the wait",
        line_of(&t, fetch)
    );
    // and the sampler no longer asks twice on every reading
    let a = source("src/apps.rs");
    assert!(
        !a.contains("fetch(port, secret).or_else(|_| fetch(port, secret))"),
        "src/apps.rs - every reading still asks twice, so every refresh can pay two timeouts"
    );
}

/// The traffic snapshot reaches the two pages that stay open as a pointer, not
/// as a copy: the sampler publishes a whole reading behind an `Arc`, and a page
/// that is drawing takes the reference.
#[test]
fn the_traffic_snapshot_reaches_the_pages_as_a_pointer() {
    let m = source("src/main.rs");
    assert!(
        m.contains("traffic: Arc<Mutex<Arc<apps::Snapshot>>>,"),
        "src/main.rs - the snapshot is not held behind an Arc, so every page that draws it \
         copies every row"
    );
    let a = source("src/ui/apps.rs");
    assert!(
        !a.contains("g.session.clone()"),
        "src/ui/apps.rs - the Apps page still copies the session rows on every frame"
    );
    assert!(
        a.contains("v2rayrust::design::apps::rows(&self.st.split, &snap.session)"),
        "src/ui/apps.rs - the rows are built from a copy instead of the reading itself"
    );
    let t = source("src/ui/traffic.rs");
    assert!(
        t.contains("Arc::new(apps::Snapshot::default())"),
        "src/ui/traffic.rs - a reset still writes a snapshot that is not behind an Arc"
    );
    let s = source("src/session.rs");
    assert!(
        s.contains("*g = Arc::new(snap);"),
        "src/session.rs - the sampler hands over a snapshot that is not behind an Arc"
    );
}

/// The diagnostics bundle is gathered while the window draws and written off it.
/// The core version probe starts a process and waits for it, and this button is
/// pressed when something has already gone wrong.
#[test]
fn the_diagnostics_bundle_is_written_off_the_frame() {
    let l = source("src/ui/log.rs");
    let at = l.find("self.diagnostics_job(").unwrap_or_else(|| {
        panic!(
            "src/ui/log.rs - the Save diagnostics click does not gather a job, so the bundle is \
             still built on the frame"
        )
    });
    let body = &l[at..(at + 800).min(l.len())];
    assert!(
        body.contains("v2rayrust::cpuprof::spawn_named(\"diagnostics\""),
        "src/ui/log.rs:{} - the bundle is written on the window's thread",
        line_of(&l, at)
    );
    assert!(
        !l.contains("self.save_diagnostics("),
        "src/ui/log.rs - the click still calls the synchronous bundle"
    );
    let s = source("src/ui/settings.rs");
    let w = s
        .find("pub(crate) fn write(self) -> Result<PathBuf, String>")
        .unwrap_or_else(|| {
            panic!(
                "src/ui/settings.rs - the bundle has no write of its own, so nothing separates \
                 the gather from the work"
            )
        });
    let wbody = &s[w..(w + 1500).min(s.len())];
    assert!(
        wbody.contains("core_proc::core_version"),
        "src/ui/settings.rs:{} - the core version probe is not inside the write",
        line_of(&s, w)
    );
}
