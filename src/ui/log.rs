//! The Log panel.

use crate::*;
use crate::ui::tr;
use crate::ui::page_scroll;
use eframe::egui;
use egui::{Align2, FontFamily, FontId, RichText, Rounding, Stroke};
use v2rayrust::store::{self};

impl App {

    pub(crate) fn draw_log_panel(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Log")).size(12.0).strong().color(p.text));
            ui.with_layout(Self::trailing_layout(), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Open folder")).size(11.0).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .clicked()
                {
                    let _ = std::process::Command::new("explorer")
                        .arg(store::data_dir())
                        .spawn();
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Clear")).size(11.0).color(p.muted))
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
                        egui::Button::new(RichText::new(t("Copy log")).size(11.0).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .on_hover_text(t("Put everything in this log on the clipboard."))
                    .clicked()
                {
                    let all: Vec<String> =
                        self.logs.lock().map(|g| g.iter().cloned().collect()).unwrap_or_default();
                    ui.ctx().copy_text(all.join("\n"));
                    self.log("Copied the log to the clipboard.");
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Save diagnostics")).size(11.0).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .on_hover_text(
                        tr("One text file with the versions, this log, how the last run ended and the config that was built. Every password, uuid and key in it is replaced with ***, so the file can be sent as it is."),
                    )
                    .clicked()
                {
                    match self.save_diagnostics(ui.ctx()) {
                        Ok(path) => self.log(format!("Diagnostics saved to {}", path.display())),
                        Err(e) => self.log(format!("warning: could not save the diagnostics: {e}")),
                    }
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
                                    .size(10.0)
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
        // What the page draws, computed once per change of the log instead of
        // once per frame: the level test, the search, the run of repeated lines,
        // the timestamp split, the colour and the shaped text. Every one of those
        // used to run for every line on every frame, which is work that grows
        // with a log that only grows.
        let (n_lines, last) = self
            .logs
            .lock()
            .map(|g| (g.len(), g.back().cloned().unwrap_or_default()))
            .unwrap_or((0, String::new()));
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            n_lines.hash(&mut h);
            last.hash(&mut h);
            log_level.hash(&mut h);
            log_search.hash(&mut h);
            h.finish()
        };
        let rows: std::sync::Arc<Vec<LogRow>> = match self.log_rows.borrow().as_ref() {
            Some((k, v)) if *k == key => v.clone(),
            _ => {
                let lines: Vec<String> = self
                    .logs
                    .lock()
                    .map(|g| g.iter().cloned().collect())
                    .unwrap_or_default();
                let built = std::sync::Arc::new(build_rows(&lines, log_level, &log_search));
                *self.log_rows.borrow_mut() = Some((key, built.clone()));
                built
            }
        };
        page_scroll(ui, "scroll-log-lines", true, None, |ui| {
                if rows.is_empty() {
                    ui.label(RichText::new(t("Nothing logged yet.")).size(11.0).color(p.muted));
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
                                    .size(10.5)
                                    .color(match r.collapse_ink {
                                        Ink::Err => p.red,
                                        Ink::Warn => p.warn,
                                        Ink::Ok => p.ok,
                                        Ink::Text => p.accent,
                                    }),
                            )
                            .sense(egui::Sense::click()),
                        );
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
                    let font = FontId::new(10.5, FontFamily::Monospace);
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
                            v2rayrust::theme::BAND_ERR
                        } else {
                            v2rayrust::theme::BAND_WARN
                        };
                        ui.painter().rect_filled(row, Rounding::same(2.0), band);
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
                        ui.painter().text(
                            egui::pos2(row.left() + pad, row.center().y),
                            Align2::LEFT_CENTER,
                            r.ts.trim(),
                            font,
                            p.muted,
                        );
                    }
                }
                ui.ctx().memory_mut(|mem| {
                    mem.data.insert_temp(egui::Id::new("log_open"), new_open);
                });
            });
    }

}

/// The colour a row's level calls for. Two of these are needed per row: a full
/// row reads information in the page's own ink, while the collapsed one-word row
/// reads it in the accent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ink {
    Text,
    Ok,
    Warn,
    Err,
}

/// One drawn row of the log, with everything the drawing needs already worked
/// out: the line, how many times it repeated, the timestamp split, the shaped
/// text, the count, and both colours.
pub(crate) struct LogRow {
    pub(crate) text: String,
    pub(crate) n: usize,
    pub(crate) collapsed: String,
    pub(crate) ts: String,
    pub(crate) body: String,
    pub(crate) count: Option<String>,
    pub(crate) ink: Ink,
    pub(crate) collapse_ink: Ink,
}

/// Keep what the level and the search ask for, fold each run of the same line
/// into one row with its count, and work out everything the row draws.
fn build_rows(lines: &[String], log_level: u8, log_search: &str) -> Vec<LogRow> {
    let q = log_search.trim().to_lowercase();
    let mut out: Vec<LogRow> = Vec::new();
    for l in lines {
        let low = l.to_lowercase();
        let is_err = low.contains("error") || low.contains("failed") || low.contains("rejected");
        let is_warn = low.contains("warning") || low.contains("retrying");
        let level_ok = match log_level {
            0 => is_err,
            1 => is_err || is_warn,
            _ => true,
        };
        if !level_ok || (!q.is_empty() && !low.contains(&q)) {
            continue;
        }
        match out.last_mut() {
            Some(r) if r.text == *l => {
                r.n += 1;
                r.collapsed = format!("\u{25b8} \u{00d7}{}  {}", r.n, r.text);
            }
            _ => {
                // the row's own level: a retry that is still going is not an
                // error, and only the last attempt of a run can be a failure
                let retrying = low.contains("attempt ") && !low.contains("of 1 ");
                let err = !retrying && is_err;
                let warn = !err && is_warn;
                let info = !err
                    && !warn
                    && (low.contains("connected")
                        || low.contains("rolled back")
                        || low.contains("restored")
                        || low.contains("tunnel confirmed")
                        || low.contains("dns probe")
                        || low.contains("per-app stats")
                        || low.contains("handshake check")
                        || low.contains("core:"));
                let ink = if err {
                    Ink::Err
                } else if warn {
                    Ink::Warn
                } else if info {
                    Ink::Ok
                } else {
                    Ink::Text
                };
                let collapse_ink = if is_err {
                    Ink::Err
                } else if is_warn {
                    Ink::Warn
                } else if info {
                    Ink::Ok
                } else {
                    Ink::Text
                };
                // the timestamp is its own column: split off first, so the
                // sentence never carries it
                let cut = l
                    .find(' ')
                    .filter(|i| *i <= 9 && l[..*i].contains(':'))
                    .unwrap_or(0);
                let (ts, rest) = l.split_at(cut);
                // a trailing count is drawn beside the time, where the reference
                // puts it, not inside the sentence
                // the whole line, as before: a line that ends in a count keeps
                // its timestamp at the head of the body, which is what the page
                // has always drawn and not mine to change here
                let (body, count) = match l.rsplit_once(' ') {
                    Some((head, tail))
                        if tail.ends_with('x')
                            && tail[..tail.len() - 1].chars().all(|ch| ch.is_ascii_digit())
                            && !tail[..tail.len() - 1].is_empty() =>
                    {
                        (head.to_string(), Some(tail.to_string()))
                    }
                    _ => (rest.to_string(), None),
                };
                out.push(LogRow {
                    text: l.clone(),
                    n: 1,
                    collapsed: format!("\u{25b8} \u{00d7}1  {l}"),
                    ts: ts.to_string(),
                    body: v2rayrust::arabic::shape(&body).into_owned(),
                    count,
                    ink,
                    collapse_ink,
                });
            }
        }
    }
    out
}

/// Where a line's text starts: after the padding and the time's own column.
fn row_left_pad(pad: f32, ts_w: f32) -> f32 {
    pad + ts_w + 4.0
}
