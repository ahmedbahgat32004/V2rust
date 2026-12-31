//! The Log page, drawn on a machine that has no window.
//!
//! The page lived in the window crate, so the only way to see it was to ship a
//! build and ask the owner. It is in the library now, behind a `LogHost` the
//! window implements, and this test draws it here: the same egui, the same
//! fonts, the same palette, rendered offscreen and written as a PNG that a
//! person can look at before a release rather than after one.
//!
//! What it proves is that the page draws and where its pieces land; what it
//! cannot prove is that the app looks like this on Windows, which is the
//! device's verdict and always will be.

#![cfg(not(windows))]

mod support;

use std::cell::RefCell;

/// The language is one flag for the whole process, and these tests run side by
/// side: without this, one test's Arabic can land in the other test's picture
/// and neither image can be trusted.
static LANG: std::sync::Mutex<()> = std::sync::Mutex::new(());
use std::sync::Arc;
use v2rayrust::logrows::{LogRow, RowBuilder};
use v2rayrust::page::log::{draw_log_page, LogHost};
use v2rayrust::theme::Pal;

/// A host that answers the way the window answers, with a log filled the way his
/// fills: a run of the same line, a warning, an error, a core line, and one long
/// line that has to wrap inside its column.
struct TestHost {
    pal: Pal,
    logs: v2rayrust::Logs,
    log_rows: RefCell<RowBuilder>,
    said: Vec<String>,
}

impl TestHost {
    fn new(pal: Pal, lines: &[&str]) -> Self {
        // the log the app fills through core_proc, filled here by hand: the
        // push side of that module is Windows-only, and what the page needs is
        // the queue and its count
        let logs: v2rayrust::Logs = Arc::new(std::sync::Mutex::new(v2rayrust::LogLines::default()));
        if let Ok(mut g) = logs.lock() {
            for l in lines {
                g.push_back((*l).to_string());
                g.pushed += 1;
            }
        }
        Self {
            pal,
            logs,
            log_rows: RefCell::new(RowBuilder::new()),
            said: Vec::new(),
        }
    }
}

impl LogHost for TestHost {
    fn pal(&self) -> Pal {
        self.pal
    }

    fn rows(&mut self, level: u8, search: &str) -> Arc<Vec<LogRow>> {
        let guard = self.logs.lock();
        let mut built = self.log_rows.borrow_mut();
        match guard.as_ref() {
            Ok(g) => built.sync(&g.lines, g.pushed, level, search),
            Err(_) => built.rows(),
        }
    }

    fn log_text(&self) -> String {
        self.logs
            .lock()
            .map(|g| g.iter().cloned().collect::<Vec<_>>().join("\n"))
            .unwrap_or_default()
    }

    fn clear_log(&mut self) {
        if let Ok(mut g) = self.logs.lock() {
            g.clear();
        }
    }

    fn log(&mut self, line: String) {
        self.said.push(line);
    }

    fn open_data_folder(&mut self) {}
    fn start_preflight(&mut self) {}
    fn save_diagnostics(&mut self, _scale: f32) {}
}

/// The lines the page is drawn with. A run of three identical lines folds into
/// one row with its count, so the folded shape is in the picture too.
const LINES: &[&str] = &[
    "20:41:02 core: started, sing-box 1.14.9",
    "20:41:02 tunnel stack: system",
    "20:41:03 connected to ams1.example.net",
    "20:41:03 the server's address is kept out of the tunnel's routes: 185.65.202.122",
    "20:41:04 ping 42 ms",
    "20:41:05 warning: the resolver answered slowly",
    "20:41:05 warning: the resolver answered slowly",
    "20:41:06 per-app stats: the core answered on 127.0.0.1:9090.",
    "20:41:07 error: the core refused the config, so this connection stops here and nothing is retried",
    "20:41:08 attempt 2 of 3 failed",
    "20:41:09 dns probe: the resolver answered in 12 ms",
    "20:41:10 the TLS handshake is fragmented for this server",
    "20:41:11 handshake check: the front answered in plain text instead of switching to TLS",
    "20:41:12 rolled back the routes",
    "20:41:12 restored the adapter to its previous state",
    "20:41:13 core: restful api listening on 127.0.0.1:9090",
    "20:41:14 tunnel confirmed: 8 MB through the tunnel",
    "core: the core prints some lines with no time on them at all",
    "20:41:15 the last line, with its time, so the column above is visible beside one",
];

#[test]
fn the_log_page_draws_offscreen() {
    let _guard = LANG.lock().unwrap_or_else(|e| e.into_inner());
    v2rayrust::lang::set(v2rayrust::lang::Lang::English);
    let ctx = support::context("Inter", "dark");
    let pal = support::pal(&ctx);
    let mut host = TestHost::new(pal, LINES);
    let path = support::picture("log-page.png");
    let lit = support::frame_png(&ctx, 980, 720, &path, |ui| {
        draw_log_page(&mut host, ui);
    });
    let Some(lit) = lit else {
        eprintln!("no wgpu adapter on this machine, so no picture was made");
        return;
    };
    // A page with a title row, five buttons, three chips and eighteen log rows
    // is tens of thousands of lit pixels; a blank page is a few hundred.
    assert!(
        lit > 6000,
        "the log page came back with {lit} lit pixels, which is not a page: {}",
        path.display()
    );
    eprintln!("log page: {lit} lit pixels, written to {}", path.display());
}

/// The page he sees is Arabic, and Arabic is the part that breaks: the shaping,
/// the right-to-left order, the way a button's label sits in its box. The width
/// matters too - 980 is wider than his window is in logical points at 200%
/// scaling, so a page that only fits at 980 is a page that clips on his screen.
/// Both are drawn here rather than described.
#[test]
fn the_page_draws_in_arabic_and_at_his_width() {
    let _guard = LANG.lock().unwrap_or_else(|e| e.into_inner());
    for (lang, w, name) in [
        (v2rayrust::lang::Lang::Arabic, 980, "log-page-arabic.png"),
        (v2rayrust::lang::Lang::English, 640, "log-page-narrow.png"),
        (v2rayrust::lang::Lang::Arabic, 640, "log-page-arabic-narrow.png"),
    ] {
        v2rayrust::lang::set(lang);
        let ctx = support::context("Inter", "dark");
        let pal = support::pal(&ctx);
        let mut host = TestHost::new(pal, LINES);
        let path = support::picture(name);
        let Some(lit) = support::frame_png(&ctx, w, 720, &path, |ui| {
            draw_log_page(&mut host, ui);
        }) else {
            eprintln!("no wgpu adapter on this machine, so no picture was made");
            return;
        };
        assert!(
            lit > 6000,
            "{name} came back with {lit} lit pixels at {w} points, which is not a page: {}",
            path.display()
        );
        eprintln!("{name}: {lit} lit pixels at {w} points, written to {}", path.display());
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::English);
}

/// The page and the app cannot drift apart on what a row looks like: the app
/// draws the page from the library, and the Colours preview draws the same rows
/// from the same function.
#[test]
fn the_app_draws_the_library_page_and_the_preview_draws_its_rows() {
    let bin = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/log.rs"),
    )
    .expect("the window's log module");
    assert!(
        bin.contains("v2rayrust::page::log::draw_log_page(self, ui)"),
        "src/ui/log.rs - the window does not draw the library's log page, so what is tested \
         here is not what ships"
    );
    // the preview draws from the library now, so the rows are the library's and
    // the window calls the preview rather than drawing its own
    let preview = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/page/preview.rs"),
    )
    .expect("the preview module");
    assert!(
        preview.contains("crate::page::log::draw_log_rows("),
        "src/page/preview.rs - the Colours preview draws its own copy of the rows"
    );
    // the Colours page moved too, so the chain is: the window calls the
    // library's page, and the page calls the library's preview
    let colours = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/page/colours.rs"),
    )
    .expect("the colours page");
    assert!(
        colours.contains("crate::page::preview::colour_preview("),
        "src/page/colours.rs - the Colours page draws its own copy of the preview"
    );
    let window = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/mod.rs"),
    )
    .expect("the window");
    assert!(
        window.contains("v2rayrust::page::colours::colour_editor(self, ui, &p)"),
        "src/ui/mod.rs - the window draws its own copy of the Colours page"
    );
}
