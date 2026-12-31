//! The Colours page's preview and its marks, drawn from the library.
//!
//! The preview is a specimen of the real thing, not a picture of it: the disc is
//! the page's own function, the row is the list's own row, the bar is the list's
//! own bar, and the Settings card is the page's own group frame over fixture
//! values. Every colour is read from the palette as it stands this frame, so a
//! change to a colour changes this in the same frame.
//!
//! Every paint records the role it used and the rect it used it on, at the site
//! that paints it, so the mark he sees is where the colour really lands and
//! cannot drift from the drawing. The two values the preview edits - which view
//! it is showing, and which colour is picked - are arguments: a preview cannot
//! move a setting, and nothing it returns is written anywhere.
//!
//! It lived in the window until now, which meant it could not be drawn on a
//! machine without one, and the one page whose job is to show him the colours
//! was the one page nobody could look at before a release.

use egui::{Align2, FontId, Rounding, Stroke};

use crate::page::px;
use crate::theme::Pal;

    /// The colours the window makes from the roles rather than reads, with the
    /// name the editor puts on each. Every one of them is a formula that lives
    /// at the drawing site, so the list here has to match those sites: the disc's
    /// fill and a chip's fill are the role laid over the card, a pressed button
    /// is the accent laid over the page, a section's rule is the heading purple
    /// at 60%, and the bloom's outermost ring is the bloom at 10%.
    /// The preview: the same pieces the colours land on, drawn with the palette
    /// as it stands this frame, so changing a colour changes this in the same
    /// frame. It is a specimen of the real thing, not a picture of it: every
    /// colour below is read from the palette, and the disc is the same shape the
    /// window draws.
pub fn colour_preview(
    ui: &mut egui::Ui,
    p: &Pal,
    view: &mut usize,
    pick: &mut Option<String>,
    group: &mut usize,
) {
        let w = ui
            .available_width()
            .clamp(crate::preview::PreviewLayout::MIN_WIDTH, 460.0);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(w, crate::preview::PreviewLayout::HEIGHT),
            egui::Sense::click(),
        );
        // Log is the only view with a tab, because it is the only one whose
        // preview is the panel's own code today. The other three are wired here
        // and come back as tabs the moment each one is the real page: Home's top
        // bar, rail and disc, Servers' header, and Settings' rows.
        // Every paint records the role it used and the rect it used it on, at
        // the site that paints it, so the mark he sees is where the colour
        // really lands and cannot drift from the drawing.
        let mut spots: Vec<(&'static str, egui::Rect)> = Vec::new();
        // by name, not by position: the tabs are a list that grows, and a
        // number here would silently point at the wrong page the day one is
        // added above another
        let view = crate::preview::PreviewLayout::VIEWS[*view];
        match view {
            "Servers" => preview_servers(ui, rect, p, &mut spots),
            "Home" => preview_home(&ui.painter().with_clip_rect(rect), ui, rect, p, &mut spots),
            "Settings" => preview_settings(ui, rect, p, &mut spots),
            _ => preview_log(ui, rect, p, &mut spots),
        }
        mark_spots(ui, rect, p, &spots, pick, group);
    }

    /// Where the picked colour lands: an outline on every piece that uses it,
    /// and a click on a piece picks the row that paints it.
pub fn mark_spots(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    p: &Pal,
    spots: &[(&'static str, egui::Rect)],
    pick: &mut Option<String>,
    group: &mut usize,
) {
        let picked = pick.clone();
        // the inverse: a click on a piece picks the row that paints it. The
        // smallest rect under the pointer wins, because a chip sits on a row
        // and a row sits on the card.
        if let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos()) {
            if ui.rect_contains_pointer(rect) && ui.ctx().input(|i| i.pointer.any_click()) {
                let hit = spots
                    .iter()
                    .filter(|(_, r)| r.contains(pos))
                    .min_by(|a, b| {
                        let (a, b) = (a.1.width() * a.1.height(), b.1.width() * b.1.height());
                        a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map(|(role, _)| *role);
                if let Some(role) = hit {
                    crate::page::settings::pick_role(role, pick, group);
                }
            }
        }
        let Some(role) = picked else {
            return;
        };
        let d = ui.painter().with_clip_rect(rect.expand(3.0));
        let mut first: Option<egui::Rect> = None;
        for (_, r) in spots.iter().filter(|(name, _)| *name == role) {
            let g = r.expand(2.0);
            d.rect_filled(g, Rounding::same(4.0), p.accent.gamma_multiply(0.12));
            d.rect_stroke(g, Rounding::same(4.0), Stroke::new(2.0_f32, p.accent));
            if first.is_none() {
                first = Some(*r);
            }
        }
        // and at least one of them on screen: the preview is the top of a page
        // that can be taller than the window
        if let Some(f) = first {
            ui.scroll_to_rect(f.expand(30.0), Some(egui::Align::Center));
        }
    }


    /// The Home screen's own pieces: the disc, the state readout beside it, and
    /// a server row.
    ///
    /// The disc is the page's own function (`home::draw_disc`) with a fixed
    /// frame - connected, burst finished - and the row is the list's own
    /// (`home::draw_server_row`), so what he colours here is what his window
    /// draws. What is fixture is the data: a made-up server, a fixed latency.
pub fn preview_home(
        d: &egui::Painter,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        p: &Pal,
        spots: &mut Vec<(&'static str, egui::Rect)>,
    ) {
        let g = crate::preview::PreviewLayout::of(rect);
        d.rect_filled(g.card, Rounding::same(10.0), p.card);
        d.rect_stroke(g.card, Rounding::same(10.0), Stroke::new(1.0_f32, p.border));
        spots.push((crate::preview::role::CARD, g.card));
        spots.push((crate::preview::role::BORDER, g.card));
        // the disc, at a settled connected state: the ring is whole and the
        // square has landed
        crate::page::home::draw_disc(
            d,
            g.disc,
            g.disc_r,
            ui.ctx().pixels_per_point(),
            p.state_up,
            true,
            crate::design::disc::frame(1.0, None),
            p,
            spots,
        );
        // the two text roles, with the words the page puts there
        d.text(
            g.title,
            Align2::LEFT_TOP,
            crate::lang::tr("Connected"),
            FontId::proportional(px(13.5)),
            p.text,
        );
        d.text(
            g.subtitle,
            Align2::LEFT_TOP,
            "ams1.example.net  ·  42 ms",
            FontId::monospace(px(10.5)),
            p.muted,
        );
        spots.push((
            crate::preview::role::TEXT,
            egui::Rect::from_min_size(g.title, egui::vec2(120.0, 16.0)),
        ));
        spots.push((
            crate::preview::role::MUTED,
            egui::Rect::from_min_size(g.subtitle, egui::vec2(170.0, 14.0)),
        ));
        // a row from the list's own function, picked, with its latency chip
        // the row is as tall as the list draws it, not as tall as the card
        // layout reserved for a log line: the address and the protocol line sit
        // inside the row's box on the page, so they have to sit inside it here
        let row_rect = egui::Rect::from_min_size(g.row.min, egui::vec2(g.row.width(), 60.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row_rect));
        child.set_clip_rect(rect);
        let geom = crate::page::home::RowGeom::of(row_rect);
        let view = crate::page::home::ServerRowView {
            name: "Amsterdam",
            addr: "ams1.example.net:443",
            proto: "VMESS + WS",
            // a row that can exist: this one is drawn as the connected server,
            // so it carries no certificate complaint. The marks are still the
            // row's own - the Servers preview shows a row that has one.
            cert: None,
            latency: Some(("42 ms", p.ping_good)),
            picked: true,
            live: false,
            locked: false,
            lift: 1.0,
        };
        crate::page::home::draw_server_row(&mut child, p, &view, &geom, [false; 3], spots);
        // the caption belongs to the box it sits in, so it starts at the edge
        // that box is read from rather than at the page's left margin
        let (caption_at, caption_align) = if crate::page::lead_right() {
            (egui::pos2(rect.right() - 10.0, g.caption.y), Align2::RIGHT_CENTER)
        } else {
            (g.caption, Align2::LEFT_CENTER)
        };
        d.text(
            caption_at,
            caption_align,
            crate::lang::tr("the pieces these colours land on"),
            FontId::proportional(px(9.5)),
            p.muted,
        );
    }

    /// The Log screen: its header with the buttons that act on it, then the
    /// lines themselves, one plain, one warning, one error, at the card's full
    /// width.
pub fn preview_log(ui: &mut egui::Ui, rect: egui::Rect, p: &Pal, spots: &mut Vec<(&'static str, egui::Rect)>) {
        let g = crate::preview::PreviewLayout::of(rect);
        let edge = g.left_edge();
        let w = g.content_width();
        {
            let d = ui.painter().with_clip_rect(rect);
            d.rect_filled(rect, Rounding::same(10.0), p.card);
            d.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, p.border));
            spots.push((crate::preview::role::CARD, rect));
            spots.push((crate::preview::role::BORDER, rect));
            spots.push((
                crate::preview::role::TEXT,
                egui::Rect::from_min_size(egui::pos2(edge, rect.top() + 12.0), egui::vec2(60.0, 16.0)),
            ));
            d.text(
                egui::pos2(edge, rect.top() + 12.0),
                Align2::LEFT_TOP,
                crate::lang::tr("Log"),
                FontId::proportional(px(12.0)),
                p.text,
            );
            // the three buttons the panel carries, on the right of its header
            let mut bx = rect.right() - crate::preview::PreviewLayout::PAD - 62.0;
            for label in ["Copy log", "Clear"].iter() {
                let b =
                    egui::Rect::from_min_size(egui::pos2(bx, rect.top() + 8.0), egui::vec2(58.0, 18.0));
                d.rect_filled(b, Rounding::same(5.0), p.card_hi);
                spots.push((crate::preview::role::CARD_HI, b));
                spots.push((crate::preview::role::MUTED, b.shrink(4.0)));
                d.text(
                    b.center(),
                    Align2::CENTER_CENTER,
                    crate::lang::tr(label),
                    FontId::proportional(px(9.5)),
                    p.muted,
                );
                bx -= 64.0;
            }
        }
        // The lines themselves, drawn by the Log panel's own row function over
        // the same row builder the panel uses: this is the real thing, not a
        // picture of it, so a change to a log row lands here too.
        let sample: Vec<String> = [
            "20:41:07 core: started, sing-box 1.14.9",
            "20:41:07 connected to ams1.example.net",
            "20:41:09 ping 42 ms",
            "20:41:10 warning: the resolver answered slowly",
            "20:41:11 error: the core refused the config",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let rows = crate::logrows::build_rows(&sample, 2, "");
        let area = egui::Rect::from_min_size(
            egui::pos2(edge, rect.top() + 34.0),
            egui::vec2(w, rect.height() - 58.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let _ = crate::page::log::draw_log_rows(
            &mut child,
            p,
            rows.as_slice(),
            &std::collections::HashSet::new(),
            spots,
        );
    }

    /// The Servers screen: its search row, then the list, one row picked, each
    /// with its latency chip on the right.
pub fn preview_servers(ui: &mut egui::Ui, rect: egui::Rect, p: &Pal, spots: &mut Vec<(&'static str, egui::Rect)>) {
        let g = crate::preview::PreviewLayout::of(rect);
        let edge = g.left_edge();
        let w = g.content_width();
        {
            let d = ui.painter().with_clip_rect(rect);
            d.rect_filled(rect, Rounding::same(10.0), p.card);
            d.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, p.border));
            spots.push((crate::preview::role::CARD, rect));
            spots.push((crate::preview::role::BORDER, rect));
        }
        // The bar above the rows is the list's own bar, drawn over example
        // values: the same function the page calls, so a change to the search
        // box or the four orders lands here too. Nothing it returns is written
        // anywhere - a preview cannot change his order.
        // two lines: at the preview's width the bar stacks, so the box gets a
        // line and the orders get the next one - the same shape the window has
        // at this width, which is the point of a specimen
        let bar = egui::Rect::from_min_size(egui::pos2(edge, rect.top() + 8.0), egui::vec2(w, 56.0));
        let mut bar_child = ui.new_child(egui::UiBuilder::new().max_rect(bar));
        bar_child.set_clip_rect(rect);
        let mut example_search = String::new();
        let mut example_order = crate::design::servers::SortBy::Name;
        let _ = crate::page::home::draw_list_bar(
            &mut bar_child,
            p,
            &mut example_search,
            &mut example_order,
            spots,
        );
        // The rows are the list's own rows: the same function the real list calls,
        // over example servers instead of his.
        let example = [
            ("Amsterdam", "ams1.example.net:443", "VMESS + WS", Some(("42 ms", p.ping_good)), false, false),
            ("Frankfurt", "fra1.example.net:443", "VLESS + WS", Some(("96 ms", p.ping_fair)), true, false),
            ("Paris", "par1.example.net:443", "TROJAN", None, false, false),
            ("London", "lon1.example.net:443", "VMESS + WS", Some(("failed", p.err)), false, true),
        ];
        let mut y = rect.top() + 72.0;
        for (i, (name, addr, proto, lat, picked, live)) in example.iter().enumerate() {
            // the rows stop where the card does: a preview that painted past
            // its own edge would be showing him a window that does not exist
            if y + 60.0 > rect.bottom() - 6.0 {
                break;
            }
            let row_rect = egui::Rect::from_min_size(egui::pos2(edge, y), egui::vec2(w, 60.0));
            let geom = crate::page::home::RowGeom::of(row_rect);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row_rect));
            child.set_clip_rect(rect);
            let view = crate::page::home::ServerRowView {
                name,
                addr,
                proto,
                cert: None,
                latency: *lat,
                picked: *picked,
                live: *live,
                locked: false,
                lift: if *picked { 1.0 } else { 0.0 },
            };
            crate::page::home::draw_server_row(&mut child, p, &view, &geom, [false; 3], spots);
            y += 64.0;
            let _ = i;
        }
    }

    /// The Settings screen: one of its groups, drawn by the page's own group
    /// frame, heading, rule and choice rows.
    ///
    /// The rows are `Self::choice_row`, the same function the page calls, over
    /// fixture values: the theme switch and the refresh switch, with the words
    /// the page uses. A press here changes nothing - the index it returns is
    /// dropped - so a preview cannot move a setting.
pub fn preview_settings(
        ui: &mut egui::Ui,
        rect: egui::Rect,
        p: &Pal,
        spots: &mut Vec<(&'static str, egui::Rect)>,
    ) {
        spots.push((crate::preview::role::CARD, rect));
        spots.push((crate::preview::role::BORDER, rect));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child.set_clip_rect(rect);
        crate::page::settings::group(&mut child, p, "General", &[], |ui| {
            let names: Vec<&str> = Pal::NAMES.iter().map(|(_, l)| *l).collect();
            let _ = crate::page::settings::choice_row(
                ui,
                p,
                "Theme",
                "The switch is instant: the colours change in one frame.",
                "seg:preview-theme",
                &names,
                0,
                340.0,
            );
            crate::page::settings::hairline(ui, p);
            let _ = crate::page::settings::choice_row(
                ui,
                p,
                "Per-app refresh",
                "How often the per-app numbers are read from the core. The day file is still written every 5 s.",
                "seg:preview-period",
                &["0.5 s", "1 s", "2 s"],
                1,
                210.0,
            );
        });
    }
