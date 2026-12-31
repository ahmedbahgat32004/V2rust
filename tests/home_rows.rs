//! The Home page's server row and the list bar, drawn on a machine that has no
//! window.
//!
//! The row, the disc and the bar now draw in the library (`src/page/home.rs`),
//! so a test can draw them the way the window does. What this file holds is the
//! picture at his two widths in Arabic and in English: the bar with its search
//! box and its four orders, then four rows - one picked, one live, one locked,
//! one carrying a certificate mark - with their latency readings.
//!
//! Every string here is an example server, not his: the page passes its own.

#![cfg(not(windows))]

mod support;

use v2rayrust::design::servers::SortBy;
use v2rayrust::page::home::{draw_list_bar, draw_server_row, RowGeom, ServerRowView};
use v2rayrust::theme::Pal;

/// Four rows with the states the row can be in, so the picture covers the
/// branch that carries a mark, the branch that carries a latency and the
/// branch that is picked or live.
const ROWS: [(&str, &str, &str, Option<&str>, Option<&str>, bool, bool, bool); 4] = [
    ("Amsterdam", "ams1.example.net:443", "VMESS + WS", None, Some("42 ms"), true, false, false),
    ("Frankfurt", "fra1.example.net:443", "VLESS + WS", None, Some("96 ms"), false, true, false),
    ("Paris", "par1.example.net:443", "TROJAN", None, None, false, false, false),
    ("London", "lon1.example.net:443", "VMESS + WS", Some("cert expired"), Some("failed"), false, false, true),
];

fn draw_home_rows(ui: &mut egui::Ui, p: &Pal) {
    let mut spots = Vec::new();
    let w = ui.available_width();
    let mut search = String::new();
    let mut sort = SortBy::Name;
    let _ = draw_list_bar(ui, p, &mut search, &mut sort, &mut spots);
    ui.add_space(8.0);
    let top = ui.cursor().min.y;
    let mut y = top;
    for (name, addr, proto, cert, lat, picked, live, locked) in ROWS {
        let rect = egui::Rect::from_min_size(egui::pos2(ui.cursor().min.x, y), egui::vec2(w, 62.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let g = RowGeom::of(rect);
        let ink = match lat {
            Some("failed") => p.err,
            Some("96 ms") => p.ping_fair,
            Some(_) => p.ping_good,
            None => p.muted,
        };
        let view = ServerRowView {
            name,
            addr,
            proto,
            cert,
            latency: lat.map(|t| (t, ink)),
            picked,
            live,
            locked,
            lift: if picked { 1.0 } else { 0.0 },
        };
        draw_server_row(&mut child, p, &view, &g, [false; 3], &mut spots);
        y += 68.0;
    }
}

#[test]
fn the_home_row_and_the_list_bar_draw_at_both_widths_and_both_languages() {
    for (lang, w, name) in [
        (v2rayrust::lang::Lang::Arabic, 980, "home-rows-ar-980.png"),
        (v2rayrust::lang::Lang::Arabic, 640, "home-rows-ar-640.png"),
        (v2rayrust::lang::Lang::English, 980, "home-rows-en-980.png"),
        (v2rayrust::lang::Lang::English, 640, "home-rows-en-640.png"),
    ] {
        v2rayrust::lang::set(lang);
        let ctx = support::context("Inter", "dark");
        let pal = support::pal(&ctx);
        let path = support::picture(name);
        let Some(lit) = support::frame_png(&ctx, w, 340, &path, |ui| {
            draw_home_rows(ui, &pal);
        }) else {
            eprintln!("no wgpu adapter on this machine, so no picture was made");
            return;
        };
        // a bar and four rows is text and cards: thousands of lit pixels. A
        // frame that came back near-empty is a drawing that stopped happening,
        // and the number is printed so the next run can compare it.
        assert!(
            lit > 4000,
            "{name} came back with {lit} lit pixels at {w} points, which is not a list bar and \
             four rows: {}",
            path.display()
        );
        eprintln!("{name}: {lit} lit pixels at {w} points, written to {}", path.display());
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}

/// Where the bar puts its pieces, measured rather than described: the search
/// box, the selected chip, and the two chips at the ends of the run.
#[test]
fn the_bar_probe() {
    for (lang, w) in [(v2rayrust::lang::Lang::Arabic, 980u32), (v2rayrust::lang::Lang::Arabic, 640), (v2rayrust::lang::Lang::Arabic, 520), (v2rayrust::lang::Lang::English, 980)] {
        v2rayrust::lang::set(lang);
        let ctx = support::context("Inter", "dark");
        let pal = support::pal(&ctx);
        let mut got: Vec<(String, egui::Rect)> = Vec::new();
        let path = support::picture("home-bar-probe.png");
        let mut out = std::cell::RefCell::new(Vec::new());
        let _ = support::frame_png(&ctx, w, 90, &path, |ui| {
            let mut spots: Vec<(&'static str, egui::Rect)> = Vec::new();
            let mut search = String::new();
            let mut sort = SortBy::Name;
            let _ = draw_list_bar(ui, &pal, &mut search, &mut sort, &mut spots);
            *out.borrow_mut() = spots.into_iter().map(|(r, q)| (r.to_string(), q)).collect();
        });
        got = out.into_inner();
        eprintln!("--- {lang:?} at {w}");
        for (role, r) in &got {
            eprintln!("{role:>10}  x {:.0}..{:.0}  w {:.0}", r.min.x, r.max.x, r.width());
        }
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}
