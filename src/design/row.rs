//! A row that is filled from its trailing edge, one line tall.
//!
//! `Ui::with_layout` reserves everything its parent has left. Inside a
//! `horizontal` that is the rest of the line, which is what every other use of
//! it in this window wants. Directly in a vertical page it is the rest of the
//! page, and with a right-to-left layout the content is then centred in it: 1.106
//! shipped the Apps header that way, and it drew two thirds of the way down the
//! page with the program list pushed under the fold. A row in a page has to say
//! how tall it is, which is what `trailing_row` does.
//!
//! The same page also has a row per program whose trailing column is a fixed
//! width. That column is taken out of the line before the name column is drawn,
//! so a long path on a narrow window cannot push it off the edge. `apps_page`
//! in the tests below is that page, laid out with the same pieces and the same
//! numbers the window uses.

use egui::{Align, InnerResponse, Layout, Vec2};

/// The direction this window trails in: right to left in English, the mirror in
/// Arabic. One definition, so the header row and the rows below it cannot
/// disagree about which edge is the trailing one.
pub fn trailing_layout() -> Layout {
    match crate::lang::get() {
        crate::lang::Lang::Arabic => Layout::left_to_right(Align::Center),
        crate::lang::Lang::English => Layout::right_to_left(Align::Center),
    }
}

/// One row, `height` tall, filled from the trailing edge.
///
/// The width is the whole line, so the first thing added lands on the trailing
/// edge and everything after it flows away from it. The height is the caller's,
/// so the row cannot grow into the page.
pub fn trailing_row<R>(
    ui: &mut egui::Ui,
    height: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> InnerResponse<R> {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(Vec2::new(w, height), trailing_layout(), add)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::px;
    use crate::design::seg::{self, SegPal};
    use crate::design::text::elide_middle;
    use egui::{pos2, vec2, Color32, FontId, Rect};

    fn pal() -> SegPal {
        SegPal {
            track: Color32::from_gray(40),
            fill: Color32::from_gray(200),
            on: Color32::BLACK,
            ink: Color32::GRAY,
        }
    }

    /// What the Apps page looks like as rectangles: the paragraph at the top,
    /// the header row, then one program row with its name column, its counter
    /// and its rule column.
    #[derive(Debug)]
    struct Page {
        para: Rect,
        header: Rect,
        controls: Vec<Rect>,
        /// the width the name column was given
        name_w: f32,
        counter: Rect,
        rule: Rect,
        /// the window, not the ui: an assertion against the ui's own rect cannot
        /// catch a row that has grown past the window
        screen: Rect,
        shown: String,
    }

    /// The Apps page, laid out with the same pieces and the same numbers the
    /// window uses: a paragraph, a 22 px header row filled from the trailing
    /// edge, then a row whose trailing column is 190 px of control and a counter
    /// beside it, with the name column bounded to what is left.
    fn apps_page(ctx: &egui::Context, width: f32) -> Page {
        let mut out = None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 600.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let para = ui
                        .label(
                            "Every program goes through the tunnel unless you say otherwise here. \
                             A rule takes effect on the next connection, and a name this app cannot \
                             read as a program file is ignored.",
                        )
                        .rect;
                    let controls = std::cell::RefCell::new(Vec::new());
                    let header = trailing_row(ui, 22.0, |ui| {
                        for text in [
                            "rules only",
                            "all",
                            "0 rules in the config",
                            "12 stored, 3 ignored",
                        ] {
                            let r = ui.add(egui::Button::new(text)).rect;
                            controls.borrow_mut().push(r);
                        }
                    })
                    .response
                    .rect;

                    let counter_text = "12.3 KB / 1.2 KB".to_string();
                    let counter_w = ui
                        .painter()
                        .layout_no_wrap(
                            counter_text.clone(),
                            FontId::proportional(px(10.5)),
                            Color32::WHITE,
                        )
                        .size()
                        .x
                        + 8.0;
                    let name_w = (ui.available_width() - 190.0 - counter_w - 18.0).max(140.0);
                    let shown = std::cell::RefCell::new(String::new());
                    let row = ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                                vec2(name_w, 34.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.add_space(26.0); // the icon
                                    let room = (ui.available_width() - 6.0).max(60.0);
                                    let full = r"C:\Users\ahmed\AppData\Local\Programs\ZapFast\zapfast.exe";
                                    let cut = elide_middle(full, room, |s| {
                                        ui.painter()
                                            .layout_no_wrap(
                                                s.to_string(),
                                                FontId::monospace(px(9.5)),
                                                Color32::WHITE,
                                            )
                                            .size()
                                            .x
                                    });
                                    *shown.borrow_mut() = cut;
                                    ui.label("zapfast.exe");
                                },
                            );
                        let counter = ui
                            .label(
                                egui::RichText::new(counter_text.clone())
                                    .size(px(10.5))
                                    .color(Color32::GRAY),
                            )
                            .rect;
                        // the page draws the rule column in the row's trailing
                        // direction, so it takes the edge it is pinned to
                        let rule = ui
                            .with_layout(trailing_layout(), |ui| {
                                seg::segmented_at(
                                    ui,
                                    "row:zapfast",
                                    &["Proxy", "Direct", "Block"],
                                    0,
                                    190.0,
                                    24.0,
                                    &pal(),
                                )
                                .rect
                            })
                            .inner;
                        (counter, rule)
                    });
                    let (counter, rule) = row.inner;
                    out = Some(Page {
                        para,
                        header,
                        controls: controls.into_inner(),
                        name_w,
                        counter,
                        rule,
                        screen: ui.ctx().screen_rect(),
                        shown: shown.into_inner(),
                    });
                });
            },
        );
        out.expect("the page drew")
    }

    #[test]
    fn the_header_is_a_line_under_the_paragraph_at_any_width() {
        // his window is about 780 px wide; 520 is narrower than the header
        // wants and 1200 is wide
        for width in [520.0, 780.0, 1200.0] {
            let ctx = egui::Context::default();
            let pg = apps_page(&ctx, width);
            let gap_above = pg.header.top() - pg.para.bottom();
            let gap_below = pg.rule.top() - pg.header.bottom();
            println!(
                "{width} px: paragraph ends {}, header {:.1}..{:.1} ({:.1} tall), row starts {}",
                pg.para.bottom(),
                pg.header.top(),
                pg.header.bottom(),
                pg.header.height(),
                pg.rule.top()
            );
            assert!(
                (-0.5..=12.0).contains(&gap_above),
                "at {width} px the header sits {gap_above} px under the paragraph, not on the next line"
            );
            assert!(
                (-0.5..=12.0).contains(&gap_below),
                "at {width} px the first row sits {gap_below} px under the header"
            );
            assert!(
                pg.header.height() <= 26.0,
                "at {width} px the header is {} px tall, not one line",
                pg.header.height()
            );
            assert!(!pg.controls.is_empty());
        }
    }

    #[test]
    fn the_controls_stay_inside_the_window_when_the_row_is_narrow() {
        for width in [520.0, 780.0] {
            let ctx = egui::Context::default();
            let pg = apps_page(&ctx, width);
            for c in &pg.controls {
                assert!(
                    c.left() >= pg.header.left() - 0.5 && c.right() <= pg.screen.right() - 8.0,
                    "at {width} px a header control at {c:?} is outside the row {:?}",
                    pg.header
                );
            }
            assert!(
                pg.rule.right() <= pg.screen.right() - 8.0,
                "at {width} px the rule column ends at {} and the window at {}",
                pg.rule.right(),
                pg.screen.right()
            );
            assert!(
                (pg.rule.right() - (pg.screen.right() - 8.0)).abs() <= 1.0,
                "at {width} px the rule column ends at {} and the window's content edge is {}",
                pg.rule.right(),
                pg.screen.right() - 8.0
            );
            assert!(
                pg.name_w >= 140.0 && pg.counter.right() <= pg.rule.left() + 0.5,
                "at {width} px the counter runs into the rule column"
            );
        }
    }

    #[test]
    fn the_path_is_cut_to_the_column_it_has() {
        for width in [520.0, 780.0] {
            let ctx = egui::Context::default();
            let pg = apps_page(&ctx, width);
            println!(
                "{width} px: name column {} px of the row, rule column {:.0}..{:.0}, path shown as {}",
                pg.name_w,
                pg.rule.left(),
                pg.rule.right(),
                pg.shown
            );
            assert!(pg.shown.starts_with(r"C:\"), "the drive stays: {}", pg.shown);
            assert!(pg.shown.ends_with("zapfast.exe"), "the file name stays: {}", pg.shown);
        }
    }

    #[test]
    fn the_first_control_added_takes_the_trailing_edge() {
        let ctx = egui::Context::default();
        let pg = apps_page(&ctx, 780.0);
        let first = pg.controls[0];
        match trailing_layout().main_dir {
            egui::Direction::RightToLeft => assert!(
                (first.right() - pg.header.right()).abs() <= 1.0,
                "the first control added should sit on the right edge: {first:?} vs {:?}",
                pg.header
            ),
            egui::Direction::LeftToRight => assert!(
                (first.left() - pg.header.left()).abs() <= 1.0,
                "the first control added should sit on the left edge: {first:?} vs {:?}",
                pg.header
            ),
            _ => panic!("a row is laid out in one direction"),
        }
    }
}
