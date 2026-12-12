//! The server list in the design package: a search box, three orders, and the
//! rows grouped under the subscription they came from.
//!
//! The decisions are `v2rayrust::design::servers`, which is pure and tested off
//! Windows. This file turns the app's own state into those rows and back into
//! indices, so the list keeps drawing rows with the same `server_card` the
//! classic window uses: the design changes the order and the headings, not the
//! row itself.

use crate::*;
use eframe::egui;
use egui::{RichText, Rounding};
use v2rayrust::design::servers::{self, Row, SortBy};

impl App {
    /// The list as the design layer sees it: one row per stored server, with
    /// the latency the app already measured and nothing invented for a server
    /// that was never tested.
    pub(crate) fn server_rows(&self) -> Vec<(usize, Row)> {
        self.st
            .servers
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let lat = self.lat.get(&s.key());
                let (latency_ms, failed) = match lat {
                    Some(Ok(d)) => (Some(d.ms as u32), false),
                    Some(Err(_)) => (None, true),
                    None => (None, false),
                };
                let group = s
                    .sub_id
                    .as_deref()
                    .and_then(|id| self.st.subs.iter().find(|x| x.id == id))
                    .map(|x| x.name.clone());
                (
                    i,
                    Row {
                        name: if s.name.trim().is_empty() {
                            format!("{}:{}", s.address, s.port)
                        } else {
                            s.name.clone()
                        },
                        host: s.address.clone(),
                        protocol: s.protocol_line(),
                        group,
                        latency_ms,
                        failed,
                        using: i == self.st.selected,
                        last_used: 0,
                    },
                )
            })
            .collect()
    }

    /// The order the list is drawn in, with the heading to put before each run
    /// of rows. Empty when the search matches nothing, which the page says in
    /// words rather than leaving a blank list.
    pub(crate) fn list_order(&self) -> Vec<(Option<String>, Vec<usize>)> {
        let mut rows: Vec<(usize, Row)> = self.server_rows();
        let kept: Vec<(usize, Row)> = rows
            .drain(..)
            .filter(|(_, r)| r.matches(&self.search))
            .collect();
        let mut only: Vec<Row> = kept.iter().map(|(_, r)| r.clone()).collect();
        servers::sort(&mut only, self.sort_by);
        let mut ordered: Vec<(usize, Row)> = Vec::with_capacity(only.len());
        for r in &only {
            if let Some(pos) = kept.iter().position(|(_, k)| k == r) {
                ordered.push(kept[pos].clone());
            }
        }
        let flat: Vec<Row> = ordered.iter().map(|(_, r)| r.clone()).collect();
        let mut out: Vec<(Option<String>, Vec<usize>)> = Vec::new();
        for (name, group) in servers::group(&flat) {
            let mut idx = Vec::new();
            for g in &group {
                if let Some(pos) = ordered.iter().position(|(_, r)| r == g) {
                    idx.push(ordered[pos].0);
                }
            }
            out.push((Some(name), idx));
        }
        out
    }

    /// The search box and the sort control, above the list.
        pub(crate) fn draw_list_bar(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let w = (ui.available_width() - 190.0).max(120.0);
            ui.add_sized(
                [w, 24.0],
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text(t("Search name, host, protocol"))
                    .text_color(p.text)
                    .font(egui::TextStyle::Body),
            );
            // "Yours" is the order the rows were dragged into: it is the only
            // order a drag can write, and the only one where the list on screen
            // is the list in the state file.
            for (label, by) in [
                ("Name", SortBy::Name),
                ("Latency", SortBy::Latency),
                ("Recent", SortBy::LastUsed),
                ("Yours", SortBy::Manual),
            ] {
                let on = self.sort_by == by;
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(label)
                                .size(10.0)
                                .color(if on { p.on_accent } else { p.muted }),
                        )
                        .fill(if on { p.accent } else { p.card_hi })
                        .rounding(Rounding::same(6.0))
                        .min_size(egui::vec2(0.0, 22.0)),
                    )
                    .clicked()
                {
                    self.sort_by = by;
                    // the order is the user's, so it outlives the window
                    self.st.list_sort = servers::sort_key(by).to_string();
                    self.save();
                }
            }
        });
        ui.add_space(4.0);
    }
}
