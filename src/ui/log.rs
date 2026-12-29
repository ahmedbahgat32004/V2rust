//! The Log panel.

use crate::*;
use crate::ui::page_scroll;
use eframe::egui;
use egui::{Align2, FontFamily, FontId, RichText, Rounding, Stroke};
use v2rayrust::logrows::Ink;
use v2rayrust::core_proc::{self};
use crate::ui::clock;

impl App {

    pub(crate) fn draw_log_panel(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Log")).size(px(12.0)).strong().color(p.text));
            ui.with_layout(Self::trailing_layout(), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Open folder")).size(px(11.0)).color(p.muted))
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
                    self.open_data_folder();
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Clear")).size(px(11.0)).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .clicked()
                {
                    if let Ok(mut g) = self.logs.lock() {
                        g.clear();
                    }
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Copy log")).size(px(11.0)).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .on_hover_text(Self::tip(ui, "Put everything in this log on the clipboard."))
                    .clicked()
                {
                    let all: Vec<String> =
                        self.logs.lock().map(|g| g.iter().cloned().collect()).unwrap_or_default();
                    ui.ctx().copy_text(all.join("\n"));
                    self.log("Copied the log to the clipboard.");
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Run pre-flight")).size(px(11.0)).color(p.on_accent))
                            .fill(p.accent)
                            .rounding(Rounding::same(6.0)),
                    )
                    .on_hover_text(
                        Self::tip(ui, "Check every layer between this machine and the server, in order, and say which one failed first: the DNS for names, this machine's resolver, the port, TLS, then the upgrade request. It runs off the window thread and each result appears as it lands."),
                    )
                    .clicked()
                {
                    self.start_preflight();
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Save diagnostics")).size(px(11.0)).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .on_hover_text(
                        Self::tip(ui, "One text file with the versions, this log, how the last run ended and the config that was built. Every password, uuid and key in it is replaced with ***, so the file can be sent as it is."),
                    )
                    .clicked()
                {
                    // gathered here, written there: the bundle probes the core
                    // for its version, which is a process started and waited on,
                    // and this button is pressed when something has gone wrong
                    let job = self.diagnostics_job(ui.ctx().pixels_per_point());
                    let logs = self.logs.clone();
                    v2rayrust::cpuprof::spawn_named("diagnostics", move || {
                        let line = match job.write() {
                            Ok(path) => {
                                format!("Diagnostics saved to {}", path.display())
                            }
                            Err(e) => format!("warning: could not save the diagnostics: {e}"),
                        };
                        core_proc::push(&logs, format!("{} {}", clock(), line));
                    });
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
            // he asked for the page for, and they read in his order.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (text, lv) in [(t("All"), 2u8), (t("Warnings"), 1), (t("Errors"), 0)] {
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
        let rows = {
            let guard = self.logs.lock();
            let mut built = self.log_rows.borrow_mut();
            match guard.as_ref() {
                Ok(g) => built.sync(&g.lines, g.pushed, log_level, &log_search),
                Err(_) => built.rows(),
            }
        };
        page_scroll(ui, "scroll-log-lines", true, None, |ui| {
                let mut spots: Vec<(&'static str, egui::Rect)> = Vec::new();
                let new_open = draw_log_rows(ui, &p, rows.as_slice(), &open, &mut spots);
                ui.ctx().memory_mut(|mem| {
                    mem.data.insert_temp(egui::Id::new("log_open"), new_open);
                });
            });
    }

}


/// One row per log entry, drawn from the rows, the palette and which collapsed
/// runs are open - nothing else. The panel calls this, and so does the Colours
/// window's Log preview, so the two cannot drift apart: a change to how a line
/// is drawn lands in both places or in neither.
pub(crate) fn draw_log_rows(
    ui: &mut egui::Ui,
    p: &Pal,
    rows: &[v2rayrust::logrows::LogRow],
    open: &std::collections::HashSet<String>,
    // every paint below says which colour role it used and on which rect, at
    // the site that uses it: the colour editor marks those rects, so a mark
    // cannot drift from the drawing it is about
    spots: &mut Vec<(&'static str, egui::Rect)>,
) -> std::collections::HashSet<String> {
        if rows.is_empty() {
            ui.label(RichText::new(t("Nothing logged yet.")).size(px(11.0)).color(p.muted));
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
                        Ink::Err => v2rayrust::preview::role::RED,
                        Ink::Warn => v2rayrust::preview::role::WARN,
                        Ink::Ok => v2rayrust::preview::role::OK,
                        Ink::Text => v2rayrust::preview::role::ACCENT,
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
            // the time is the first word of every line: its own column at
            // the leading edge, then the sentence, and the count at the
            // trailing edge where it can be read after the message instead
            // of interrupting it
            let ts_w = 62.0;
            let pad = 8.0;
            let count_w = 26.0;
            let full = ui.available_width();
            let text_x = row_left_pad(pad, ts_w);
            let galley = ui.painter().layout(
                r.body.clone(),
                font.clone(),
                ink,
                (full - text_x - count_w - pad).max(80.0),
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
                    if matches!(r.ink, Ink::Err) { v2rayrust::preview::role::BAND_ERR } else { v2rayrust::preview::role::BAND_WARN },
                    row,
                ));
            }
            // the time is its own column on every row, tinted or not: one
            // hairline where the time ends, so a time and its sentence read
            // as one line and the next time starts a new one
            ui.painter().line_segment(
                [
                    egui::pos2(row.left() + ts_w + 1.0, row.top() + 2.0),
                    egui::pos2(row.left() + ts_w + 1.0, row.bottom() - 2.0),
                ],
                Stroke::new(1.0_f32, v2rayrust::theme::tint(p.border, p.bg, 0.55)),
            );
            spots.push((
                match r.ink {
                    Ink::Err => v2rayrust::preview::role::ERR,
                    Ink::Warn => v2rayrust::preview::role::WARN,
                    Ink::Ok => v2rayrust::preview::role::OK,
                    Ink::Text => v2rayrust::preview::role::TEXT,
                },
                egui::Rect::from_min_size(
                    egui::pos2(row.left() + text_x, row.top() + 1.5),
                    egui::vec2((row.width() - text_x - 34.0).max(20.0), row.height()),
                ),
            ));
            ui.painter()
                .galley(egui::pos2(row.left() + text_x, row.top() + 1.5), galley, ink);
            if let Some(n) = &r.count {
                ui.painter().text(
                    egui::pos2(row.right() - pad, row.center().y),
                    Align2::RIGHT_CENTER,
                    n,
                    font.clone(),
                    ink,
                );
            }
            if !r.ts.is_empty() {
                spots.push((
                    v2rayrust::preview::role::MUTED,
                    egui::Rect::from_min_size(
                        egui::pos2(row.left() + pad, row.top()),
                        egui::vec2(ts_w - 2.0, row.height()),
                    ),
                ));
                ui.painter().text(
                    egui::pos2(row.left() + pad, row.center().y),
                    Align2::LEFT_CENTER,
                    r.ts.trim(),
                    font,
                    p.muted,
                );
            }
        }
    new_open
}

/// Where a line's text starts: after the padding and the time's own column.
fn row_left_pad(pad: f32, ts_w: f32) -> f32 {
    pad + ts_w + 4.0
}
