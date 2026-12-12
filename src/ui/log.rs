//! The Log panel.

use crate::*;
use eframe::egui;
use egui::{Align2, FontFamily, FontId, RichText, Rounding, Stroke};
use v2rayrust::store::{self};

impl App {

    pub(crate) fn draw_log_panel(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Log").size(12.0).strong().color(p.text));
            ui.with_layout(Self::trailing_layout(), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Open folder").size(11.0).color(p.muted))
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
                        egui::Button::new(RichText::new("Clear").size(11.0).color(p.muted))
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
                        egui::Button::new(RichText::new("Copy log").size(11.0).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .on_hover_text("Put everything in this log on the clipboard.")
                    .clicked()
                {
                    let all: Vec<String> =
                        self.logs.lock().map(|g| g.iter().cloned().collect()).unwrap_or_default();
                    ui.ctx().copy_text(all.join("\n"));
                    self.log("Copied the log to the clipboard.");
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new("Save diagnostics").size(11.0).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .on_hover_text(
                        "One text file with the versions, this log, how the last run ended and the \
                         config that was built. Every password, uuid and key in it is replaced \
                         with ***, so the file can be sent as it is.",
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
        #[cfg(feature = "design")]
        let (log_level, log_search, mut open) = {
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
        #[cfg(feature = "design")]
        {
            let mut level = log_level;
            let mut search = log_search.clone();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (i, text) in ["Errors", "Warnings", "All"].iter().enumerate() {
                    let on = level as usize == i;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(*text)
                                    .size(10.0)
                                    .color(if on { p.on_accent } else { p.muted }),
                            )
                            .fill(if on { p.accent } else { p.card_hi })
                            .rounding(Rounding::same(6.0))
                            .min_size(egui::vec2(0.0, 20.0)),
                        )
                        .clicked()
                    {
                        level = i as u8;
                    }
                }
                let w = (ui.available_width() - 8.0).max(100.0);
                ui.add_sized(
                    [w, 22.0],
                    egui::TextEdit::singleline(&mut search).hint_text("Search the log"),
                );
            });
            ui.ctx()
                .memory_mut(|mem| mem.data.insert_temp(egui::Id::new("log_level"), level));
            ui.ctx()
                .memory_mut(|mem| mem.data.insert_temp(egui::Id::new("log_search"), search.clone()));
        }
        ui.add_space(4.0);
        let lines: Vec<String> = self
            .logs
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if lines.is_empty() {
                    ui.label(RichText::new("Nothing logged yet.").size(11.0).color(p.muted));
                }
                let new_ui = Self::ui_new(ui);
                #[cfg(feature = "design")]
                let shown: Vec<(String, usize)> = {
                    let keep = |l: &String| {
                        let low = l.to_lowercase();
                        let is_err =
                            low.contains("error") || low.contains("failed") || low.contains("rejected");
                        let is_warn = low.contains("warning") || low.contains("retrying");
                        let level_ok = match log_level {
                            0 => is_err,
                            1 => is_err || is_warn,
                            _ => true,
                        };
                        let q = log_search.trim().to_lowercase();
                        level_ok && (q.is_empty() || low.contains(&q))
                    };
                    let mut out: Vec<(String, usize)> = Vec::new();
                    for l in lines.iter().filter(|l| keep(l)) {
                        match out.last_mut() {
                            Some((t, n)) if t == l => *n += 1,
                            _ => out.push((l.clone(), 1)),
                        }
                    }
                    out
                };
                #[cfg(feature = "design")]
                let mut new_open: std::collections::HashSet<String> = std::collections::HashSet::new();
                #[cfg(not(feature = "design"))]
                let shown: Vec<(String, usize)> = lines.iter().map(|l| (l.clone(), 1)).collect();
                for (l, n) in &shown {
                    #[cfg(feature = "design")]
                    let l = l;
                    #[cfg(feature = "design")]
                    let n = *n;
                    #[cfg(not(feature = "design"))]
                    let _ = (l, n);
                    let low = l.to_lowercase();
                    #[allow(unused_variables)]
                    let c = if low.contains("error") || low.contains("failed") || low.contains("rejected") {
                        p.red
                    } else if low.contains("warning") || low.contains("retrying") {
                        p.warn
                    } else if low.contains("connected") || low.contains("rolled back") || low.contains("restored") {
                        p.ok
                    } else {
                        p.accent
                    };
                    // The row itself is tinted, so a run of warnings or errors
                    // reads as a block the way the state map does, instead of
                    // being found by reading the words. The tint is the same
                    // token at low alpha: no new colour, and the text keeps its
                    // own contrast against it.
                    #[cfg(feature = "design")]
                    let collapsed = n > 1 && !open.contains(l);
                    #[cfg(not(feature = "design"))]
                    let _collapsed = false;
                    #[cfg(feature = "design")]
                    if collapsed {
                        // one row for a run of the same line, with its count,
                        // and a click opens the individual entries
                        let row = ui.add(
                            egui::Label::new(
                                RichText::new(format!("\u{25b8} \u{00d7}{n}  {l}"))
                                    .monospace()
                                    .size(10.5)
                                    .color(c),
                            )
                            .sense(egui::Sense::click()),
                        );
                        if row.clicked() {
                            new_open.insert(l.clone());
                        }
                        continue;
                    }
                    #[cfg(feature = "design")]
                    if n > 1 {
                        new_open.insert(l.clone());
                    }
                    if !new_ui {
                        // classic: the line is coloured, the row is not
                        let c = if low.contains("error") || low.contains("failed") || low.contains("rejected") {
                            p.red
                        } else if low.contains("warning") || low.contains("retrying") {
                            p.yellow
                        } else if low.contains("connected") || low.contains("rolled back") || low.contains("restored") {
                            p.green
                        } else {
                            p.sky
                        };
                        ui.label(RichText::new(l).monospace().size(10.5).color(c));
                        continue;
                    }
                    // the timestamp is its own column: split off first, so the
                    // sentence never carries it
                    let cut = l
                        .find(' ')
                        .filter(|i| *i <= 9 && l[..*i].contains(':'))
                        .unwrap_or(0);
                    let (ts, rest) = l.split_at(cut);
                    // The reference row: the level is the whole row's band at a
                    // low alpha over the base, the timestamp is its own column at
                    // the trailing edge, and the text is right aligned against it
                    // and coloured by level. Wrapped inside its own column, so a
                    // long error ends where the eye expects it to end instead of
                    // running off the edge.
                    // his map: ordinary lines are plain text on the app's own
                    // background with no tint, information and basics are green,
                    // warnings are yellow with the row tinted, errors are red with
                    // the row tinted
                    // A retry that is still going is not an error: the per-app
                    // probe's first attempt times out on almost every connect and
                    // the second answers, and painting that red teaches the eye to
                    // ignore red. Only the last attempt of a run can be a failure,
                    // and this line is not the last one.
                    let retrying = low.contains("attempt ") && !low.contains("of 1 ");
                    let is_err = !retrying
                        && (low.contains("error") || low.contains("failed") || low.contains("rejected"));
                    let is_warn = !is_err && (low.contains("warning") || low.contains("retrying"));
                    let is_info = !is_err
                        && !is_warn
                        && (low.contains("connected")
                            || low.contains("rolled back")
                            || low.contains("restored")
                            || low.contains("tunnel confirmed")
                            || low.contains("dns probe")
                            || low.contains("per-app stats")
                            || low.contains("handshake check")
                            || low.contains("core:"));
                    let ink = if is_err {
                        p.err
                    } else if is_warn {
                        p.warn
                    } else if is_info {
                        p.ok
                    } else {
                        p.text
                    };
                    // a trailing count is drawn beside the time, where the
                    // reference puts it, not inside the sentence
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
                        v2rayrust::arabic::shape(&body).into_owned(),
                        font.clone(),
                        ink,
                        (full - text_x - count_w - pad).max(80.0),
                    );
                    let h = galley.size().y.max(13.0) + 3.0;
                    let (row, _) = ui.allocate_exact_size(
                        egui::vec2(full, h),
                        egui::Sense::hover(),
                    );
                    if is_err || is_warn {
                        // the reference's own band, not a tint: a band that is
                        // lighter than the page does not read as a level
                        let band = if is_err {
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
                    if let Some(n) = count {
                        ui.painter().text(
                            egui::pos2(row.right() - pad, row.center().y),
                            Align2::RIGHT_CENTER,
                            n,
                            font.clone(),
                            ink,
                        );
                    }
                    if !ts.is_empty() {
                        ui.painter().text(
                            egui::pos2(row.left() + pad, row.center().y),
                            Align2::LEFT_CENTER,
                            ts.trim(),
                            font,
                            p.muted,
                        );
                    }
                }
                #[cfg(feature = "design")]
                ui.ctx().memory_mut(|mem| {
                    mem.data.insert_temp(egui::Id::new("log_open"), new_open);
                });
            });
    }

}

/// Where a line's text starts: after the padding and the time's own column.
fn row_left_pad(pad: f32, ts_w: f32) -> f32 {
    pad + ts_w + 4.0
}
