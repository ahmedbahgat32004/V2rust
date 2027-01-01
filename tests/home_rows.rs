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

/// The language is a process-global and the tests in a binary run in parallel,
/// so two of them setting it at once flip it under each other mid-draw. That is
/// a race, not a layout bug, and it showed up on the runner first.
fn lang_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}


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
    let _lang = lang_lock();
    for (lang, w, name) in [
        (v2rayrust::lang::Lang::Arabic, 980, "home-rows-ar-980.png"),
        (v2rayrust::lang::Lang::Arabic, 640, "home-rows-ar-640.png"),
        (v2rayrust::lang::Lang::English, 980, "home-rows-en-980.png"),
        (v2rayrust::lang::Lang::English, 640, "home-rows-en-640.png"),
        (v2rayrust::lang::Lang::Arabic, 520, "home-rows-ar-520.png"),
    ] {
        v2rayrust::lang::set(lang);
        let ctx = support::context("Inter", "dark");
        let pal = support::pal(&ctx);
        let path = support::picture(name);
        let Some(lit) = support::frame_png(&ctx, w, 430, &path, |ui| {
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

/// One frame of the bar, and where it put its pieces: the search box first,
/// then one rect per order, in the order they were drawn.
fn bar_rects(w: u32, lang: v2rayrust::lang::Lang) -> Vec<(String, egui::Rect)> {
    bar_rects_with_bar(w, lang).0
}

/// The same, and the rectangle the bar was given, so a gate can say where the
/// bar's own edges are instead of assuming the panel's margin.
fn bar_rects_with_bar(w: u32, lang: v2rayrust::lang::Lang) -> (Vec<(String, egui::Rect)>, egui::Rect) {
    v2rayrust::lang::set(lang);
    let ctx = support::context("Inter", "dark");
    let pal = support::pal(&ctx);
    let out = std::cell::RefCell::new((Vec::new(), egui::Rect::NOTHING));
    // The rects come from egui's layout, not from a picture, so this asks the
    // context for one frame and never touches the renderer: a machine with no
    // graphics adapter can still check where the bar put its pieces. Rendering
    // here is what made this gate fail on the runner and pass on the box.
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(w as f32, 90.0),
        )),
        ..Default::default()
    };
    let _ = ctx.run(raw, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg))
            .show(ctx, |ui| {
                let mut spots: Vec<(&'static str, egui::Rect)> = Vec::new();
                let mut search = String::new();
                let mut sort = SortBy::Name;
                let _ = draw_list_bar(ui, &pal, &mut search, &mut sort, &mut spots);
                *out.borrow_mut() = (
                    spots.into_iter().map(|(r, q)| (r.to_string(), q)).collect(),
                    ui.max_rect(),
                );
            });
    });
    out.into_inner()
}

/// The orders read the way the language is read. Arabic starts at the right
/// edge, so the first order - Name, which is the one the bar opens on - has to
/// be the rightmost of the five. It was drawn leftmost, farthest from where an
/// Arabic reader starts, because the row is laid out left to right in both
/// languages and nothing reversed the run.
#[test]
fn the_orders_read_from_the_right_in_arabic_and_from_the_left_in_english() {
    let _lang = lang_lock();
    for (lang, rightmost, name) in [
        (v2rayrust::lang::Lang::Arabic, true, "Arabic"),
        (v2rayrust::lang::Lang::English, false, "English"),
    ] {
        let spots = bar_rects(980, lang);
        let chips: Vec<egui::Rect> = spots
            .iter()
            .skip(2)
            .step_by(2)
            .map(|(_, r)| *r)
            .collect();
        assert_eq!(
            chips.len(),
            5,
            "{name}: the bar drew {} orders, not five: {:?}",
            chips.len(),
            chips
        );
        // Name is the order the bar opens on, so its chip is the accent one
        let sel = spots
            .iter()
            .find(|(role, _)| role == "accent")
            .map(|(_, r)| *r)
            .unwrap_or_else(|| panic!("{name}: no order is drawn as the chosen one"));
        let far = chips
            .iter()
            .map(|r| r.min.x)
            .fold(f32::MIN, f32::max);
        let near = chips.iter().map(|r| r.min.x).fold(f32::MAX, f32::min);
        if rightmost {
            assert!(
                (sel.min.x - far).abs() < 1.0,
                "src/page/home.rs - the first order is not at the right edge in {name}: it sits at \
                 x {:.0} and the rightmost order at {:.0}, so the run reads backwards for a \
                 reader of that language",
                sel.min.x,
                far
            );
        } else {
            assert!(
                (sel.min.x - near).abs() < 1.0,
                "src/page/home.rs - the first order is not at the left edge in {name}: it sits at \
                 x {:.0} and the leftmost order at {:.0}",
                sel.min.x,
                near
            );
        }
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}

/// The search box never shares a line it cannot fit on. At 640 and at 520 -
/// narrower than his 4K window at 200% - it takes a line of its own at full
/// width, and the orders get the next one. Squeezed into the leftover it was
/// 202 px wide at 640 and its hint was cut mid-word, which is the complaint he
/// has made twice.
#[test]
fn the_search_box_takes_its_own_line_rather_than_being_squeezed() {
    let _lang = lang_lock();
    for (w, own_line) in [(980u32, false), (640, true), (520, true)] {
        let spots = bar_rects(w, v2rayrust::lang::Lang::Arabic);
        let (_, boxed) = spots[0];
        let chips: Vec<egui::Rect> = spots.iter().skip(2).step_by(2).map(|(_, r)| *r).collect();
        if own_line {
            assert!(
                boxed.width() > 0.9 * w as f32,
                "src/page/home.rs - at {w} the search box is {:.0} px wide, not a line of its own: \
                 its hint is cut and runs into the orders",
                boxed.width()
            );
            assert!(
                chips.iter().all(|c| c.min.y >= boxed.max.y),
                "src/page/home.rs - at {w} the orders are drawn beside the box that was supposed to \
                 have the line to itself"
            );
        } else {
            assert!(
                chips.iter().all(|c| c.min.y < boxed.max.y),
                "src/page/home.rs - at {w} the orders dropped below the box on a line that has room"
            );
        }
        // a chip cut at the bar's edge is a chip he cannot press
        let right = chips.iter().map(|c| c.max.x).fold(f32::MIN, f32::max);
        assert!(
            right <= w as f32,
            "src/page/home.rs - at {w} the orders run to x {right:.0}, past the bar's own width"
        );
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}

/// The run is anchored to the edge the page is read from, at every width. In
/// Arabic that is the right edge: the chips sat flush left with a hole of empty
/// bar to their right, in a page whose text starts on the right. In English the
/// run starts at the left edge, or immediately after the search box that
/// already owns that edge.
#[test]
fn the_orders_are_anchored_to_the_edge_the_page_is_read_from() {
    let _lang = lang_lock();
    for (w, lang, name) in [
        (980u32, v2rayrust::lang::Lang::Arabic, "Arabic"),
        (640, v2rayrust::lang::Lang::Arabic, "Arabic"),
        (520, v2rayrust::lang::Lang::Arabic, "Arabic"),
        (980, v2rayrust::lang::Lang::English, "English"),
        (640, v2rayrust::lang::Lang::English, "English"),
    ] {
        let (spots, bar) = bar_rects_with_bar(w, lang);
        let boxed = spots[0].1;
        let chips: Vec<egui::Rect> = spots.iter().skip(2).step_by(2).map(|(_, r)| *r).collect();
        assert_eq!(chips.len(), 5, "{name} at {w}: {} orders drawn", chips.len());
        if name == "Arabic" {
            let right = chips.iter().map(|c| c.max.x).fold(f32::MIN, f32::max);
            assert!(
                (right - bar.right()).abs() <= 4.0,
                "src/page/home.rs - at {w} the orders end at x {right:.0} and the bar's right edge \
                 is at {:.0}, so the run floats away from the edge an Arabic reader starts from",
                bar.right()
            );
        } else {
            let left = chips.iter().map(|c| c.min.x).fold(f32::MAX, f32::min);
            let at_edge = (left - bar.left()).abs() <= 4.0;
            // the row's own spacing between the box and the first chip
            let after_box = (left - boxed.max.x).abs() <= 12.0;
            assert!(
                at_edge || after_box,
                "src/page/home.rs - at {w} the orders start at x {left:.0}, which is neither the \
                 bar's left edge ({:.0}) nor the end of the search box ({:.0})",
                bar.left(),
                boxed.max.x
            );
        }
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}

/// The certificate mark has a line of its own, inside the card.
///
/// Beside the transport tag it shared pixels with it: the mark is shaped Arabic
/// and the tag is Latin, and the two were measured against different strings, so
/// the gap between them could be negative. On its own line the question does not
/// arise, and this holds both halves of that: the mark is below the tag, and it
/// is inside the card that was allocated for it.
#[test]
fn the_certificate_mark_gets_its_own_line_inside_the_card() {
    let _lang = lang_lock();
    for lang in [v2rayrust::lang::Lang::Arabic, v2rayrust::lang::Lang::English] {
        v2rayrust::lang::set(lang);
        let ctx = support::context("Inter", "dark");
        let p: v2rayrust::theme::Pal = support::pal(&ctx);
        let mut spots: Vec<(&'static str, egui::Rect)> = Vec::new();
        let mut card = egui::Rect::ZERO;
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(520.0, 88.0), egui::Sense::hover());
                card = rect;
                let g = v2rayrust::page::home::RowGeom::of(rect);
                v2rayrust::page::home::draw_server_row(
                    ui,
                    &p,
                    &v2rayrust::page::home::ServerRowView {
                        name: "Amsterdam",
                        addr: "ams1.example.net:443",
                        proto: "VMESS + WS",
                        cert: Some("cert expired"),
                        latency: Some(("42 ms", p.ping_good)),
                        picked: false,
                        live: false,
                        locked: false,
                        lift: 0.0,
                    },
                    &g,
                    [false; 3],
                    &mut spots,
                );
            });
        });
        let warn = spots
            .iter()
            .find(|(r, _)| *r == v2rayrust::preview::role::WARN)
            .map(|(_, r)| *r)
            .expect("a row with a certificate mark has a warn rect");
        let proto = spots
            .iter()
            .filter(|(r, _)| *r == v2rayrust::preview::role::ACCENT)
            .map(|(_, r)| *r)
            .last()
            .expect("the transport tag has a rect");
        assert!(
            warn.top() >= proto.bottom() - 1.0,
            "the mark is not below the transport tag: mark {warn:?}, tag {proto:?}"
        );
        assert!(
            warn.bottom() <= card.bottom(),
            "the mark is outside the card: mark {warn:?}, card {card:?}"
        );
        assert!(warn.left() >= card.left() - 1.0 && warn.right() <= card.right() + 1.0);
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}

/// Every rect the row reports is inside the card it was drawn in.
///
/// The colour editor marks those rects, so a rect that runs past the card is an
/// outline hanging in the page marking nothing - which is what happened in
/// Arabic, where the words are anchored at the right edge and their rects were
/// still built to run to the right.
#[test]
fn every_spot_a_row_reports_is_inside_its_own_card() {
    let _lang = lang_lock();
    for lang in [v2rayrust::lang::Lang::Arabic, v2rayrust::lang::Lang::English] {
        v2rayrust::lang::set(lang);
        let ctx = support::context("Inter", "dark");
        let p: v2rayrust::theme::Pal = support::pal(&ctx);
        let mut spots: Vec<(&'static str, egui::Rect)> = Vec::new();
        let mut card = egui::Rect::ZERO;
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(520.0, 88.0), egui::Sense::hover());
                card = rect;
                let g = v2rayrust::page::home::RowGeom::of(rect);
                v2rayrust::page::home::draw_server_row(
                    ui,
                    &p,
                    &v2rayrust::page::home::ServerRowView {
                        name: "Amsterdam",
                        addr: "ams1.example.net:443",
                        proto: "VMESS + WS",
                        cert: Some("cert expired"),
                        latency: Some(("42 ms", p.ping_good)),
                        picked: false,
                        live: true,
                        locked: false,
                        lift: 0.0,
                    },
                    &g,
                    [false; 3],
                    &mut spots,
                );
            });
        });
        assert!(!spots.is_empty(), "the row reported nothing");
        for (role, r) in &spots {
            assert!(
                r.left() >= card.left() - 1.0
                    && r.right() <= card.right() + 1.0
                    && r.top() >= card.top() - 3.0
                    && r.bottom() <= card.bottom() + 1.0,
                "{role} is drawn outside the card: {r:?} against {card:?}"
            );
        }
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}

/// Nothing the Home rows draw is Arabic left as isolated letters.
///
/// The same class of defect the Settings page had: a string shaped in one place
/// and a template that then skipped the shaper, so the words came out unjoined
/// and sat on top of each other. The Home rows carry a server name, an address,
/// a transport tag and a certificate mark, and the mark is the one that is
/// always Arabic, so this draws a row in each language and reads what reached
/// the painter.
#[test]
fn no_home_row_text_reaches_the_painter_unjoined() {
    let _lang = lang_lock();
    for lang in [v2rayrust::lang::Lang::Arabic, v2rayrust::lang::Lang::English] {
        v2rayrust::lang::set(lang);
        let ctx = support::context("Inter", "dark");
        let p: v2rayrust::theme::Pal = support::pal(&ctx);
        let out = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for (i, name) in ["أمستردام", "Amsterdam"].iter().enumerate() {
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(520.0, 88.0),
                        egui::Sense::hover(),
                    );
                    let g = v2rayrust::page::home::RowGeom::of(rect);
                    v2rayrust::page::home::draw_server_row(
                        ui,
                        &p,
                        &v2rayrust::page::home::ServerRowView {
                            name,
                            addr: "ams1.example.net:443",
                            proto: "VMESS + WS",
                            cert: Some("cert expired"),
                            latency: Some(("42 ms", p.ping_good)),
                            picked: i == 0,
                            live: false,
                            locked: false,
                            lift: 0.0,
                        },
                        &g,
                        [false; 3],
                        &mut Vec::new(),
                    );
                }
            });
        });
        let mut bad: Vec<String> = Vec::new();

        for cs in out.shapes.iter() {
            if let egui::Shape::Text(t) = &cs.shape {
                let text = t.galley.text();
                let base: String = text
                    .chars()
                    .filter(|c| matches!(*c as u32, 0x0621..=0x063F | 0x0641..=0x064A))
                    .collect();
                if !base.is_empty() {
                    bad.push(text.chars().take(40).collect());
                }
            }
        }
        assert!(
            bad.is_empty(),
            "{:?}: {} row string(s) would be drawn unjoined: {bad:?}",
            lang,
            bad.len()
        );
    }
    v2rayrust::lang::set(v2rayrust::lang::Lang::Arabic);
}

/// The failed row and the sentence under it, at both widths and in both
/// languages, as a picture.
///
/// The sentence is the one the row hands egui when the pointer is on the
/// number, drawn in the tooltip frame egui would draw it in. A real hover
/// cannot happen on a box with no pointer, so the frame is drawn directly -
/// the words, the wrapping and the shaping are the ones the window uses.
#[test]
fn a_failed_row_and_its_sentence_draw_at_both_widths_and_both_languages() {
    use v2rayrust::lang::{self, Lang};
    use v2rayrust::preflight::{self, Layer, State, Step};

    let _lang = lang_lock();
    for (lang, w, name) in [
        (Lang::Arabic, 980, "failed-row-ar-980.png"),
        (Lang::Arabic, 520, "failed-row-ar-520.png"),
        (Lang::English, 980, "failed-row-en-980.png"),
        (Lang::English, 520, "failed-row-en-520.png"),
    ] {
        lang::set(lang);
        // a real walk over a closed port, so the sentence is the one a failed
        // row really gets
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        drop(listener);
        let closed = preflight::tcp_layer("127.0.0.1", port, std::time::Duration::from_millis(400));
        assert_eq!(closed.state, State::Failed, "a closed port is a failure");
        let verdict = preflight::verdict(&[
            Step::ok(Layer::Names, "answered"),
            Step::ok(Layer::SystemResolver, "answered"),
            closed,
            Step::skipped(Layer::Tls, "skipped"),
            Step::skipped(Layer::Upgrade, "skipped"),
        ]);
        let sentence = preflight::row_sentence(&verdict, true);

        let ctx = support::context("Inter", "dark");
        let pal = support::pal(&ctx);
        // the width a tooltip is drawn at, and the font it is drawn in: a line
        // of it may not be wider than that, or it is drawn past the edge of the
        // window instead of wrapped
        let path = support::picture(name);
        let Some(lit) = support::frame_png(&ctx, w, 380, &path, |ui| {
            ui.add_space(10.0);
            let mut spots: Vec<(&'static str, egui::Rect)> = Vec::new();
            let rect = egui::Rect::from_min_size(
                ui.cursor().min,
                egui::vec2(ui.available_width(), 62.0),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            let g = RowGeom::of(rect);
            let view = ServerRowView {
                name: "Amsterdam",
                addr: "ams1.example.net:443",
                proto: "VMESS + WS",
                cert: None,
                latency: Some((v2rayrust::page::home::failed_word(), pal.err)),
                picked: false,
                live: false,
                locked: false,
                lift: 0.0,
            };
            draw_server_row(&mut child, &pal, &view, &g, [false; 3], &mut spots);
            // and the sentence, in the frame egui draws a tooltip in
            ui.add_space(78.0);
            // wrapped and shaped by the same function the window hands egui, at
            // the width a tooltip is drawn at: a label that wraps the shaped
            // text again would put its lines in the wrong order. A line wider
            // than that is a line drawn past the edge of the window, which is
            // what the English sentence did before this check existed.
            let tip_w = (ui.style().spacing.tooltip_width - 12.0).max(160.0);
            let text = {
                let font = egui::FontId::proportional(12.0);
                let mut measure = |s: &str| {
                    ui.fonts(|f| f.layout_no_wrap(s.to_owned(), font.clone(), pal.text).size().x)
                };
                let text = v2rayrust::arabic::tip_text(&sentence, tip_w, &mut measure);
                for line in text.lines() {
                    let lw = measure(line);
                    assert!(
                        lw <= tip_w + 1.0,
                        "{name}: a tooltip line is {lw} wide in a {tip_w} tooltip, so it is drawn \
                         past the edge: {line:?}"
                    );
                    assert!(
                        lw <= w as f32,
                        "{name}: a tooltip line is {lw} wide in a {w} window: {line:?}"
                    );
                }
                text
            };
            let layout = if v2rayrust::lang::get() == Lang::Arabic {
                egui::Layout::right_to_left(egui::Align::TOP)
            } else {
                egui::Layout::left_to_right(egui::Align::TOP)
            };
            ui.with_layout(layout, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(pal.card)
                    .show(ui, |ui| {
                        // already wrapped at the width a tooltip is drawn at:
                        // a label that wrapped it again would move the lines
                        ui.add(
                            egui::Label::new(egui::RichText::new(&text).size(12.0).color(pal.text))
                                .wrap_mode(egui::TextWrapMode::Extend),
                        );
                    });
            });
        }) else {
            eprintln!("no wgpu adapter on this machine, so no picture was made");
            return;
        };
        assert!(lit > 3000, "{name} came back with {lit} lit pixels at {w} points");
        eprintln!("{name}: {lit} lit pixels at {w} points");
    }
    lang::set(Lang::Arabic);
}
