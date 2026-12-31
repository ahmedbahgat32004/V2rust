//! The Colours page, drawn on a machine that has no window.
//!
//! The page lived in the window until now, so it is the page he has never seen
//! before a release. It draws from the library over a host, and this file draws
//! it here with a host that carries a state worth looking at: two colours set by
//! hand, one colour picked, and the theme's own values everywhere else.
//!
//! The words are the page's own. The servers are the preview's fixture, not his.

#![cfg(not(windows))]

mod support;

use support::host::Fixture;
use v2rayrust::page::colours::colour_editor;
use v2rayrust::page::settings::SettingsHost;
use v2rayrust::theme::Pal;

/// The language is a process-global and the tests in a binary run in parallel,
/// so two of them setting it at once flip it under each other mid-draw. That is
/// a race, not a layout bug, and it showed up on the runner first.
fn lang_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}



/// Draw the Arabic page at 980 and return the file it went to, or `None` on a
/// machine with no graphics adapter. The gates below call this themselves
/// rather than reading a file another test was supposed to have written: tests
/// run in parallel, and a gate that depends on the order is a gate that passes
/// for the wrong reason.
fn draw_arabic_980() -> Option<std::path::PathBuf> {
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
    let ctx = support::context("Inter", "dark");
    let mut host = Fixture::new();
    let pal: Pal = host.pal();
    let path = support::picture("colours-page-ar-980.png");
    support::frame_png(&ctx, 980, 1400, &path, |ui| {
        egui::ScrollArea::vertical().id_salt("colours-page").show(ui, |ui| {
            colour_editor(&mut host, ui, &pal);
        });
    })?;
    Some(path)
}

#[test]
fn the_colours_page_draws_at_both_widths_and_both_languages() {
    let _lang = lang_lock();
    for (lang, w) in [
        (v2rayrust::lang::Lang::Arabic, 980u32),
        (v2rayrust::lang::Lang::Arabic, 640),
        (v2rayrust::lang::Lang::English, 980),
    ] {
        v2rayrust::lang::set(lang);
        let ctx = support::context("Inter", "dark");
        let mut host = Fixture::new();
        let pal: Pal = host.pal();
        let name = format!(
            "colours-page-{}-{w}.png",
            if lang == v2rayrust::lang::Lang::Arabic { "ar" } else { "en" }
        );
        let path = support::picture(&name);
        let Some(lit) = support::frame_png(&ctx, w, 1400, &path, |ui| {
            egui::ScrollArea::vertical().id_salt("colours-page").show(ui, |ui| {
                colour_editor(&mut host, ui, &pal);
            });
        }) else {
            eprintln!("no wgpu adapter on this machine, so no picture was made");
            return;
        };
        assert!(
            lit > 20000,
            "{name} came back with {lit} lit pixels at {w} points, which is not a page of colour \
             rows: {}",
            path.display()
        );
        eprintln!("{name}: {lit} lit pixels at {w} points, written to {}", path.display());
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}

/// A line of text on an Arabic page starts at the right edge of whatever holds
/// it.
///
/// The rows were the visible half of this: a paragraph under the reset line and
/// the caption inside the preview box were both still pinned to the page's left
/// margin while the headings above them started at the right. A rule about rows
/// does not catch a paragraph, so this gate looks at the drawing: it finds the
/// lines of text in the frame and fails when one of them starts nearer the left
/// edge than the right one.
///
/// A line, not a box: a card is a filled rectangle and is skipped by its own
/// density, because a card is anchored by the row that draws it and not by the
/// text in it.
#[test]
fn every_line_of_text_starts_at_the_edge_the_page_is_read_from() {
    let _lang = lang_lock();
    // a machine with no graphics adapter makes no picture, and a gate about
    // where ink landed has nothing to read there: it says so and stands down,
    // which is why the picture is checked on a box that can make one
    let Some(path) = draw_arabic_980() else {
        eprintln!("no wgpu adapter on this machine, so this gate had nothing to read");
        return;
    };
    let img = image::open(&path).expect("the frame just drawn").to_rgb8();
    let (w, h) = img.dimensions();
    let bg = img.get_pixel(0, 0).0;
    let ink = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        (0..3).map(|i| (p[i] as i32 - bg[i] as i32).abs()).sum::<i32>() > 24
    };
    let mut bands: Vec<(u32, u32, u32, u32, u32)> = Vec::new(); // y0, y1, min_x, max_x, ink
    let mut open: Option<(u32, u32, u32, u32, u32)> = None;
    for y in 0..h {
        let mut min_x = u32::MAX;
        let mut max_x = 0;
        let mut n = 0;
        for x in 0..w {
            if ink(x, y) {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                n += 1;
            }
        }
        match (&mut open, n) {
            (None, 0) => {}
            (None, _) => open = Some((y, y, min_x, max_x, n)),
            (Some(b), 0) => {
                bands.push(*b);
                open = None;
            }
            (Some(b), _) => {
                b.1 = y;
                b.2 = b.2.min(min_x);
                b.3 = b.3.max(max_x);
                b.4 += n;
            }
        }
    }
    if let Some(b) = open {
        bands.push(b);
    }
    // the page's own right edge, read off the drawing: the panel's margin is not
    // a number this test should have to know
    let content_right = bands
        .iter()
        .filter(|b| b.0 >= 215)
        .map(|b| b.3)
        .max()
        .unwrap_or(w);
    let mut checked = 0;
    let mut red = Vec::new();
    for (y0, y1, min_x, max_x, n) in bands {
        let bw = max_x.saturating_sub(min_x);
        let bh = y1 - y0 + 1;
        // the preview box is a fixed-width box at the left of a wide page, and
        // its border is not a line of text: the scan starts below it. The
        // caption inside it has its own check, right after this one.
        if y0 < 215 {
            continue;
        }
        if bh > 26 || bw == 0 {
            continue; // a tall block, not a line
        }
        let density = n as f32 / (bw as f32 * bh as f32);
        if density > 0.35 {
            continue; // a filled box, not text
        }
        // a paragraph that wraps: its last line is short, and that line is the
        // one that says which end the block starts from. A label in a
        // left-to-right layout puts it at the left; a paragraph at the reading
        // edge puts it at the right.
        if bh > 22 {
            checked += 1;
            let mut last_min = u32::MAX;
            let mut last_max = 0;
            for y in (y1.saturating_sub(12))..=y1 {
                for x in 0..w {
                    if ink(x, y) {
                        last_min = last_min.min(x);
                        last_max = last_max.max(x);
                    }
                }
            }
            if last_max > 0 && content_right.saturating_sub(last_max) > 14 {
                red.push(format!(
                    "y {y0}..{y1}: a wrapped block whose last line ends at x {last_max}, \
                     {} px short of the right edge, so the block starts at the wrong end",
                    content_right.saturating_sub(last_max)
                ));
            }
            continue;
        }
        checked += 1;
        let from_right = content_right.saturating_sub(max_x);
        let from_left = min_x;
        // every line on this page reaches the right edge: a paragraph starts
        // there and wraps leftwards, and a row starts with its swatch there.
        // Ink that stops short of the right edge is a line drawn from the wrong
        // end, which is what a paragraph in a plain left-to-right label is.
        // the page reserves room for its scrollbar, so a line that reaches the
        // content edge stops a little short of the frame's own edge
        if from_right > 14 {
            red.push(format!(
                "y {y0}..{y1}: ink runs x {min_x}..{max_x}, {from_left} px from the left edge and \
                 {from_right} from the right"
            ));
        }
    }
    assert!(checked >= 3, "only {checked} line(s) of text found in the frame, so this gate is blind");
    assert!(
        red.is_empty(),
        "{} line(s) of text on an Arabic page start nearer the left edge than the right one: {red:#?}",
        red.len()
    );
}

/// The caption inside the preview box belongs to the box, so on an Arabic page
/// it starts at the box's right edge.
#[test]
fn the_preview_caption_starts_at_the_boxes_reading_edge() {
    let _lang = lang_lock();
    // a machine with no graphics adapter makes no picture, and a gate about
    // where ink landed has nothing to read there: it says so and stands down,
    // which is why the picture is checked on a box that can make one
    let Some(path) = draw_arabic_980() else {
        eprintln!("no wgpu adapter on this machine, so this gate had nothing to read");
        return;
    };
    let img = image::open(&path).expect("the frame just drawn").to_rgb8();
    let (w, h) = img.dimensions();
    let bg = img.get_pixel(0, 0).0;
    let ink = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        (0..3).map(|i| (p[i] as i32 - bg[i] as i32).abs()).sum::<i32>() > 24
    };
    // the caption's band: below the row, above the card's bottom edge
    let mut best = 0;
    for y in 186..208 {
        for x in 0..w {
            if ink(x, y) {
                best = best.max(x);
            }
        }
    }
    assert!(best > 0, "no caption found in the band it is drawn in");
    // the box's right edge is at about 464 px on this frame: the caption has to
    // end within a margin of it, not at the page's left margin
    assert!(
        best > 380,
        "the caption ends at x {best} in a box that ends at about 464, so it starts at the wrong \
         edge of the box it belongs to"
    );
}
