//! The pieces of a page that do not need the window.
//!
//! Every page lived in the window crate, which only compiles on Windows, so
//! nothing on the build box could draw one: a layout question was answered by
//! shipping a build and asking the owner to look. That is a slow and expensive
//! way to find out that five buttons and a search box do not fit on one line.
//!
//! What is here is what a page needs and the window does not own: the scroll
//! container, a tooltip's wrapping, the trailing-edge layout, and - under `log` -
//! the whole Log page, drawn against a `LogHost` that the window implements. The
//! page body is the window's own text, moved without being rewritten; the host
//! answers what only the app can answer (which palette, which rows, what a
//! button does).
//!
//! The test that keeps this honest draws the page offscreen and writes a PNG, so
//! a change to it can be looked at before it is shipped rather than after.

/// The pixel size the window draws a point size at.
pub fn px(size: f32) -> f32 {
    crate::fonts::px(size)
}

/// Whether the window leads from the right, which is what the rail's rule says
/// for Arabic and what every trailing edge follows.
pub fn lead_right() -> bool {
    matches!(crate::lang::get(), crate::lang::Lang::Arabic)
}

/// The layout a row starts from: its leading edge in this language.
///
/// Arabic leads from the right, so the label goes there and the trailing group
/// that follows it packs from the left - the two ends of the row, which is what
/// the rail's rule asks for. English is unchanged: this is the layout
/// `ui.horizontal` already used, so a row that swaps to it draws the same pixels
/// in English and only moves in Arabic.
pub fn lead_layout() -> egui::Layout {
    match crate::lang::get() {
        crate::lang::Lang::Arabic => egui::Layout::right_to_left(egui::Align::Center),
        crate::lang::Lang::English => egui::Layout::left_to_right(egui::Align::Center),
    }
}

/// One row that starts at the leading edge and is as tall as `h` - `0.0` for a
/// row that is as tall as what is in it.
///
/// `with_layout` on its own claims every pixel left on the page, which would
/// push the rest of the page off the bottom: this asks for one row.
pub fn lead_row(ui: &mut egui::Ui, h: f32, add: impl FnOnce(&mut egui::Ui)) {
    // English already reads this way and `ui.horizontal` is the row that draws
    // it; sending it through the allocation below moves the title by a pixel
    // for nothing. Arabic has no horizontal equivalent, so it takes the row
    // that asks for its own width and reads from the right.
    if !lead_right() && h == 0.0 {
        ui.horizontal(|ui| add(ui));
        return;
    }
    let w = ui.available_width();
    ui.allocate_ui_with_layout(egui::vec2(w, h), lead_layout(), |ui| add(ui));
}

/// One paragraph of wrapped text, starting at the edge the page is read from.
///
/// A paragraph is not a row: it has to wrap inside the width it is given, and a
/// label in a right-to-left layout still lays its lines out from the left. So
/// the galley is built at the page's width and painted at the leading edge,
/// which puts the first word where a reader of that language starts.
pub fn paragraph(ui: &mut egui::Ui, text: &str, size: f32, colour: egui::Color32) {
    // inside a horizontal layout `available_width` is whatever is left of a row
    // that has no end, so the width is taken from the rectangle the page was
    // given: a paragraph that lays out wider than its card is a paragraph that
    // runs off the page, which is what the first Settings render showed
    let w = ui.available_width().min(ui.max_rect().width()).max(120.0);
    // Wrapped first, then shaped, line by line. A paragraph that arrives here
    // unshaped is drawn as isolated letters that collide with each other - the
    // DNS line under the resolver was exactly that - and one that arrives shaped
    // is wrapped inside the shaping, which puts the sentence's first words on
    // its bottom line. So the width decides the breaks and the shaper decides
    // the letters, in that order.
    let font = egui::FontId::proportional(size);
    let mut measure =
        |s: &str| ui.fonts(|f| f.layout_no_wrap(s.to_owned(), font.clone(), colour).size().x);
    let shaped = crate::arabic::shape_wrapped(text, w, &mut measure);
    // No second wrap: the breaks are already in the string, and wrapping it
    // again lays a shaped line out a second time, which puts the sentence's
    // second half on the line above its first - the DNS warning under the
    // resolver did exactly that at 520, where the re-wrap finally triggered.
    let galley = ui.painter().layout(shaped, font, colour, f32::INFINITY);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, galley.size().y), egui::Sense::hover());
    let x = if lead_right() {
        rect.right() - galley.size().x
    } else {
        rect.left()
    };
    ui.painter().galley(egui::pos2(x, rect.top()), galley, colour);
}

/// The layout for a row that fills from the trailing edge.
pub fn trailing_layout() -> egui::Layout {
    match crate::lang::get() {
        crate::lang::Lang::Arabic => egui::Layout::left_to_right(egui::Align::Center),
        crate::lang::Lang::English => egui::Layout::right_to_left(egui::Align::Center),
    }
}

/// A tooltip, wrapped the right way round.
///
/// A tooltip is a paragraph drawn by the same layout, which wraps from the left,
/// so it has the same defect a page paragraph had: shaped first, the sentence's
/// first words end up on its bottom line. The width and the font are the ones
/// egui will draw the tooltip with, so the breaks land where the lines will
/// really break.
pub fn tip(ui: &egui::Ui, text: &str) -> String {
    let text = crate::lang::tr_any(text);
    let font = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Body)
        .cloned()
        .unwrap_or_else(|| egui::FontId::proportional(px(12.0)));
    let colour = ui.visuals().text_color();
    let width = (ui.style().spacing.tooltip_width - 12.0).max(160.0);
    let mut measure =
        |s: &str| ui.fonts(|f| f.layout_no_wrap(s.to_owned(), font.clone(), colour).size().x);
    crate::arabic::tip_text(text, width, &mut measure)
}

/// The width of the strip the page's own scrollbar lives in.
pub const BAR_STRIP: f32 = 10.0;

/// A vertical scroll area with the window's scrollbar on the window's side.
///
/// egui 0.29's `ScrollArea` has no option for the bar's side, so its own bar is
/// hidden and the thumb is drawn here, in a strip reserved beside the content.
/// The wheel stays the scroll area's, the drag is ours: a bar you can see but not
/// drag is worse than no bar at all. Both languages get the same strip and the
/// same behaviour; only the side changes, and it comes from `lead_right`, which
/// is the rail's rule mirrored.
pub fn scroll<R>(
    ui: &mut egui::Ui,
    id: &str,
    stick_bottom: bool,
    max_height: Option<f32>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let p: crate::theme::Pal = ui
        .ctx()
        .memory(|m| m.data.get_temp::<crate::theme::Pal>(egui::Id::new("pal")))
        .unwrap_or_else(|| crate::theme::Pal::from_name("dark"));
    let full = ui.available_rect_before_wrap();
    let want = max_height.unwrap_or(full.height());
    let h = if want.is_finite() { want.min(full.height()) } else { full.height() };
    // A size that cannot be drawn in is drawn the plain way: the page above
    // decides how tall a nested area is, and a page that has not been laid out
    // yet answers with nothing. That case has no bar to place.
    if !h.is_finite() || h < 8.0 || !full.width().is_finite() || full.width() < BAR_STRIP + 8.0 {
        return egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false])
            .stick_to_bottom(stick_bottom)
            .show(ui, add)
            .inner;
    }
    let bar_left = lead_right();
    let strip = if bar_left {
        egui::Rect::from_min_size(full.min, egui::vec2(BAR_STRIP, h))
    } else {
        egui::Rect::from_min_size(
            egui::pos2(full.right() - BAR_STRIP, full.top()),
            egui::vec2(BAR_STRIP, h),
        )
    };
    let content = if bar_left {
        egui::Rect::from_min_max(
            egui::pos2(full.left() + BAR_STRIP, full.top()),
            egui::pos2(full.right(), full.top() + h),
        )
    } else {
        egui::Rect::from_min_max(full.min, egui::pos2(full.right() - BAR_STRIP, full.top() + h))
    };
    let mut out: Option<egui::scroll_area::ScrollAreaOutput<R>> = None;
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(content), |ui| {
        let mut area = egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .max_height(h);
        if stick_bottom {
            area = area.stick_to_bottom(true);
        }
        out = Some(area.show(ui, add));
    });
    // the page still owns the whole height it asked for, strip included
    ui.advance_cursor_after_rect(egui::Rect::from_min_size(full.min, egui::vec2(full.width(), h)));
    let Some(mut out) = out else {
        unreachable!("the page is drawn once")
    };
    let view = out.inner_rect.height();
    let content_h = out.content_size.y;
    let mut offset = out.state.offset.y;
    let Some(mut thumb) = crate::scrollbar::thumb(strip.height(), view, content_h, offset) else {
        return out.inner;
    };
    let resp = ui.interact(strip, ui.id().with((id, "scrollbar")), egui::Sense::click_and_drag());
    let grab = ui.id().with((id, "scrollbar-grab"));
    if resp.drag_started() || resp.clicked() {
        // where inside the thumb the pointer landed, so grabbing the middle of
        // the thumb does not make it jump under the pointer
        if let Some(pos) = resp.interact_pointer_pos() {
            let g = (pos.y - (strip.top() + thumb.top)).clamp(0.0, thumb.height);
            ui.ctx().memory_mut(|m| m.data.insert_temp(grab, g));
        }
    }
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let g = ui
                .ctx()
                .memory(|m| m.data.get_temp::<f32>(grab))
                .unwrap_or(thumb.height * 0.5);
            let top = pos.y - g - strip.top();
            offset = crate::scrollbar::offset_for_thumb_top(strip.height(), view, content_h, top);
            out.state.offset.y = offset;
            out.state.store(ui.ctx(), out.id);
            crate::wakes::want("scrollbar", crate::wakes::Cadence::F16);
            if let Some(t) = crate::scrollbar::thumb(strip.height(), view, content_h, offset) {
                thumb = t;
            }
        }
    }
    let ink = if resp.hovered() || resp.dragged() { p.muted } else { p.overlay0 };
    ui.painter().rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(strip.left() + 3.0, strip.top() + thumb.top),
            egui::pos2(strip.right() - 3.0, strip.top() + thumb.top + thumb.height),
        ),
        egui::Rounding::same(3.0),
        ink,
    );
    out.inner
}

/// The Log page, drawn from what its host can answer.
pub mod colours;
pub mod home;
pub mod preview;
pub mod settings;

pub mod log {
    use super::{lead_row, px, scroll, tip, trailing_layout};
    use crate::lang::tr;
    use crate::logrows::{Ink, LogRow};
    use crate::theme::Pal;
    use egui::{Align2, FontFamily, FontId, RichText, Rounding, Stroke};
    use std::sync::Arc;

    /// What the Log page asks of the app it is drawn in.
    ///
    /// Each one is something only the window knows: its palette, its rows for
    /// this frame, and what its buttons do. The page below - every rect, every
    /// colour, every word - is the window's own code, moved.
    pub trait LogHost {
        fn pal(&self) -> Pal;
        /// The rows for this frame's level and search.
        fn rows(&mut self, level: u8, search: &str) -> Arc<Vec<LogRow>>;
        /// Everything in the log, one line each, for the clipboard.
        fn log_text(&self) -> String;
        fn clear_log(&mut self);
        fn log(&mut self, line: String);
        fn open_data_folder(&mut self);
        fn start_preflight(&mut self);
        /// The bundle is gathered here and written off the frame: the host owns
        /// that, because the gather needs the app's state and the write starts a
        /// process to read the core's version.
        fn save_diagnostics(&mut self, scale: f32);
    }

    pub fn draw_log_page<H: LogHost>(host: &mut H, ui: &mut egui::Ui) {

        let p = host.pal();
        // The row leads from this language's edge: the title at the right in
        // Arabic, and the buttons at the other end of the same row.
        lead_row(ui, 0.0, |ui| {
            ui.label(RichText::new(tr("Log")).size(px(12.0)).strong().color(p.text));
            ui.with_layout(trailing_layout(), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new(tr("Open folder")).size(px(11.0)).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .clicked()
                {
                    // The data folder, not the program's: they are different
                    // directories (the installer puts the program in Program
                    // Files), and the tool is named by its real path because
                    // explorer.exe is not in System32 - naming it there spawned
                    // nothing and the failure was thrown away.
                    host.open_data_folder();
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new(tr("Clear")).size(px(11.0)).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .clicked()
                {
                    host.clear_log();
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new(tr("Copy log")).size(px(11.0)).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .on_hover_text(tip(ui, "Put everything in this log on the clipboard."))
                    .clicked()
                {
                    let all = host.log_text();
                    ui.ctx().copy_text(all);
                    host.log("Copied the log to the clipboard.".to_string());
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new(tr("Run pre-flight")).size(px(11.0)).color(p.on_accent))
                            .fill(p.accent)
                            .rounding(Rounding::same(6.0)),
                    )
                    .on_hover_text(
                        tip(ui, "Check every layer between this machine and the server, in order, and say which one failed first: the DNS for names, this machine's resolver, the port, TLS, then the upgrade request. It runs off the window thread and each result appears as it lands."),
                    )
                    .clicked()
                {
                    host.start_preflight();
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new(tr("Save diagnostics")).size(px(11.0)).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .on_hover_text(
                        tip(ui, "One text file with the versions, this log, how the last run ended and the config that was built. Every password, uuid and key in it is replaced with ***, so the file can be sent as it is."),
                    )
                    .clicked()
                {
                    host.save_diagnostics(ui.ctx().pixels_per_point());
                }
            });
        });
        // The design package puts the log's own controls where the log is: a
        // level filter, a search box, and one row per run of repeated lines
        // that opens to the individual entries. The filter and the search live
        // in the frame's memory rather than on the app: they are view state and
        // the app has no business carrying them.
                let (log_level, log_search, open) = {
            let m = |id: &str| egui::Id::new(id);
            let level = ui
                .ctx()
                .memory(|mem| mem.data.get_temp::<u8>(m("log_level")))
                .unwrap_or(2);
            let search = ui
                .ctx()
                .memory(|mem| mem.data.get_temp::<String>(m("log_search")))
                .unwrap_or_default();
            let open = ui
                .ctx()
                .memory(|mem| mem.data.get_temp::<std::collections::HashSet<String>>(m("log_open")))
                .unwrap_or_default();
            (level, search, open)
        };
                {
            let mut level = log_level;
            // The search box is gone: he does not want one. The three level
            // chips stay, because a log with only the errors in it is the thing
            // he asked for the page for, and they read in his order - which
            // means the row starts from the leading edge, the same edge the
            // header above it starts from. A filter that begins at the wrong end
            // reads as broken beside a title that begins at the right one.
            lead_row(ui, 0.0, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (text, lv) in [(tr("All"), 2u8), (tr("Warnings"), 1), (tr("Errors"), 0)] {
                    let on = level == lv;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(text)
                                    .size(px(10.0))
                                    .color(if on { p.on_accent } else { p.muted }),
                            )
                            .fill(if on { p.accent } else { p.card_hi })
                            .rounding(Rounding::same(6.0))
                            .min_size(egui::vec2(0.0, 20.0)),
                        )
                        .clicked()
                    {
                        level = lv;
                    }
                }
            });
            ui.ctx()
                .memory_mut(|mem| mem.data.insert_temp(egui::Id::new("log_level"), level));
        }
        ui.add_space(4.0);
        // What the page draws, worked out as the log grows instead of once per
        // frame and instead of once per change of the whole window: the level
        // test, the search, the run of repeated lines, the timestamp split, the
        // colour and the shaped text are done for the lines that are new, and
        // for the one run a line leaving the front can change. With the detailed
        // log on, the window is at its cap and a line both arrives and leaves on
        // every push; the work is now that line, not the 2000 rows around it.
        let rows = host.rows(log_level, &log_search);
        scroll(ui, "scroll-log-lines", true, None, |ui| {
                let mut spots: Vec<(&'static str, egui::Rect)> = Vec::new();
                let new_open = draw_log_rows(ui, &p, rows.as_slice(), &open, &mut spots);
                ui.ctx().memory_mut(|mem| {
                    mem.data.insert_temp(egui::Id::new("log_open"), new_open);
                });
            });
    }

pub fn draw_log_rows(
    ui: &mut egui::Ui,
    p: &Pal,
    rows: &[LogRow],
    open: &std::collections::HashSet<String>,
    // every paint below says which colour role it used and on which rect, at
    // the site that uses it: the colour editor marks those rects, so a mark
    // cannot drift from the drawing it is about
    spots: &mut Vec<(&'static str, egui::Rect)>,
) -> std::collections::HashSet<String> {
        if rows.is_empty() {
            ui.label(RichText::new(tr("Nothing logged yet.")).size(px(11.0)).color(p.muted));
        }
        let mut new_open: std::collections::HashSet<String> = std::collections::HashSet::new();
        for r in rows.iter() {
            let collapsed = r.n > 1 && !open.contains(&r.text);
            if collapsed {
                // one row for a run of the same line, with its count, and
                // a click opens the individual entries
                let row = ui.add(
                    egui::Label::new(
                        RichText::new(&r.collapsed)
                            .monospace()
                            .size(px(10.5))
                            .color(match r.collapse_ink {
                                Ink::Err => p.red,
                                Ink::Warn => p.warn,
                                Ink::Ok => p.ok,
                                Ink::Text => p.accent,
                            }),
                    )
                    .sense(egui::Sense::click()),
                );
                spots.push((
                    match r.collapse_ink {
                        Ink::Err => crate::preview::role::RED,
                        Ink::Warn => crate::preview::role::WARN,
                        Ink::Ok => crate::preview::role::OK,
                        Ink::Text => crate::preview::role::ACCENT,
                    },
                    row.rect,
                ));
                if row.clicked() {
                    new_open.insert(r.text.clone());
                }
                continue;
            }
            if r.n > 1 {
                new_open.insert(r.text.clone());
            }
            let ink = match r.ink {
                Ink::Err => p.err,
                Ink::Warn => p.warn,
                Ink::Ok => p.ok,
                Ink::Text => p.text,
            };
            let font = FontId::new(px(10.5), FontFamily::Monospace);
            // Each line is read from the edge its own script starts at: an
            // Arabic line from the right, an English one from the left, whatever
            // the window is in. The time is the first thing on the line, so it
            // takes the reading-start edge, the sentence follows it, and the
            // count sits at the other end where it can be read after the message
            // instead of interrupting it. Before this the time was pinned to the
            // left for every line, so on an Arabic line it stood at the end of
            // the sentence and a wrapped line carried on under the time.
            let rtl_line = r.body.chars().any(crate::arabic::is_arabic);
            let ts_w = 62.0;
            let pad = 8.0;
            let count_w = 26.0;
            let full = ui.available_width();
            let text_x = if rtl_line {
                row_left_pad(pad, 0.0)
            } else {
                row_left_pad(pad, ts_w)
            };
            let galley = ui.painter().layout(
                r.body.clone(),
                font.clone(),
                ink,
                (full - text_x - count_w - pad - if rtl_line { ts_w } else { 0.0 }).max(80.0),
            );
            let h = galley.size().y.max(13.0) + 3.0;
            let (row, _) =
                ui.allocate_exact_size(egui::vec2(full, h), egui::Sense::hover());
            if matches!(r.ink, Ink::Err | Ink::Warn) {
                // the reference's own band, not a tint: a band that is
                // lighter than the page does not read as a level
                let band = if matches!(r.ink, Ink::Err) {
                    p.band_err
                } else {
                    p.band_warn
                };
                ui.painter().rect_filled(row, Rounding::same(2.0), band);
                spots.push((
                    if matches!(r.ink, Ink::Err) { crate::preview::role::BAND_ERR } else { crate::preview::role::BAND_WARN },
                    row,
                ));
            }
            // The time is its own column on every row that has one: one
            // hairline where the time ends, so a time and its sentence read as
            // one line and the next time starts a new one. A row with no time
            // gets no hairline - a line drawn across an empty column divides
            // nothing, and it reads as a time that failed to arrive rather than
            // as a line that never had one. The sentence keeps the column either
            // way, so the messages still form one edge down the page.
            let divider_x = if rtl_line {
                row.right() - ts_w - 1.0
            } else {
                row.left() + ts_w + 1.0
            };
            if !r.ts.is_empty() {
                ui.painter().line_segment(
                    [
                        egui::pos2(divider_x, row.top() + 2.0),
                        egui::pos2(divider_x, row.bottom() - 2.0),
                    ],
                    Stroke::new(1.0_f32, crate::theme::tint(p.border, p.bg, 0.55)),
                );
            }
            let text_right = if rtl_line {
                row.width() - text_x - ts_w - 4.0
            } else {
                row.width() - text_x - 34.0
            };
            spots.push((
                match r.ink {
                    Ink::Err => crate::preview::role::ERR,
                    Ink::Warn => crate::preview::role::WARN,
                    Ink::Ok => crate::preview::role::OK,
                    Ink::Text => crate::preview::role::TEXT,
                },
                egui::Rect::from_min_size(
                    egui::pos2(row.left() + text_x, row.top() + 1.5),
                    egui::vec2(text_right.max(20.0), row.height()),
                ),
            ));
            ui.painter()
                .galley(egui::pos2(row.left() + text_x, row.top() + 1.5), galley, ink);
            if let Some(n) = &r.count {
                // the count is at the far end of the line from where it starts
                let (cx, ca) = if rtl_line {
                    (row.left() + pad, Align2::LEFT_CENTER)
                } else {
                    (row.right() - pad, Align2::RIGHT_CENTER)
                };
                ui.painter().text(egui::pos2(cx, row.center().y), ca, n, font.clone(), ink);
            }
            if !r.ts.is_empty() {
                let (tx, ta) = if rtl_line {
                    (row.right() - pad, Align2::RIGHT_CENTER)
                } else {
                    (row.left() + pad, Align2::LEFT_CENTER)
                };
                spots.push((
                    crate::preview::role::MUTED,
                    egui::Rect::from_min_size(
                        egui::pos2(tx - (ts_w - 2.0), row.top()),
                        egui::vec2(ts_w - 2.0, row.height()),
                    ),
                ));
                ui.painter().text(egui::pos2(tx, row.center().y), ta, r.ts.trim(), font, p.muted);
            }
        }
    new_open
}

/// Where a line's text starts: after the padding and the time's own column.
fn row_left_pad(pad: f32, ts_w: f32) -> f32 {
    pad + ts_w + 4.0
}

}
