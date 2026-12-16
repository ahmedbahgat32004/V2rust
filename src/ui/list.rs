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
use crate::ui::{t, tr};
use egui::{RichText, Rounding};
use v2rayrust::design::servers::{self, Row};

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
                            format!("{}:{}", s.shown_address(), s.port)
                        } else {
                            s.name.clone()
                        },
                        // A locked server has no address to search: it is not
                        // shown, and matching a hidden value would let a search
                        // answer whether an address is there. Its name is the
                        // only thing there is to search it by.
                        host: if s.may_show_address() {
                            s.shown_host()
                        } else {
                            String::new()
                        },
                        protocol: s.protocol_line(),
                        group,
                        latency_ms,
                        failed,
                        using: i == self.st.selected,
                        // when this server last carried a connection; a server
                        // that never has stays at 0 and sorts last
                        last_used: self.st.last_used_at(&s.key()).unwrap_or(0),
                    },
                )
            })
            .collect()
    }

    /// The order the list is drawn in, with the heading to put before each run
    /// of rows. Empty when the search matches nothing, which the page says in
    /// words rather than leaving a blank list.
    ///
    /// Positions, not rows: the page draws from the stored list, so the only
    /// thing it needs from the order is which stored row goes where. The rows
    /// are built once, and the order built from them is kept until one of its
    /// inputs changes - the page, the picked rows and the drag all ask for it
    /// inside one frame, and each of them used to rebuild every row and then
    /// find each row by value, which is the square of the list per frame.
    pub(crate) fn list_order(&self) -> std::sync::Arc<Vec<(Option<String>, Vec<usize>)>> {
        let key = self.list_fingerprint();
        if let Some((k, v)) = self.order_cache.borrow().as_ref() {
            if *k == key {
                return v.clone();
            }
        }
        let rows: Vec<(usize, Row)> = self.server_rows();
        let flat: Vec<Row> = rows.into_iter().map(|(_, r)| r).collect();
        let mut kept = servers::filter_index(&flat, &self.search);
        // A row in the air holds the list still: numbers landing during a drag
        // would move the row out from under his cursor, and a list that
        // reorders itself mid-drag is a list he cannot use.
        let by = if self.drag_srv.is_some() {
            servers::SortBy::Manual
        } else {
            self.sort_by
        };
        servers::sort_index(&flat, by, &mut kept);
        // the drawn rows changed, so what each of them cost to draw is no longer
        // the same list of rows
        self.row_h.borrow_mut().clear();
        let out: std::sync::Arc<Vec<(Option<String>, Vec<usize>)>> = std::sync::Arc::new(
            servers::group_index(&flat, &kept)
                .into_iter()
                .map(|(head, idxs)| (Some(head), idxs))
                .collect(),
        );
        *self.order_cache.borrow_mut() = Some((key, out.clone()));
        out
    }

    /// The search box and the sort control, above the list.
    ///
    /// The design layer decides what a search keeps and what each order puts
    /// first; this is only the face. The order is the user's, so a press is
    /// written to the state file at once and a restart draws the same list.
    pub(crate) fn draw_list_bar(&mut self, ui: &mut egui::Ui) {
        if let Some(by) = draw_list_bar(ui, &self.pal, &mut self.search, &mut self.sort_by, &mut Vec::new())
        {
            self.st.list_sort = v2rayrust::design::servers::sort_key(by).to_string();
            self.save();
        }
    }

    /// The line under the list bar when a ping pass has finished and the order
    /// is not by ping: the pass moved nothing, and one press switches. Drawn
    /// only while the offer stands, and the offer belongs to the pass that
    /// produced it.
    pub(crate) fn draw_ping_offer(&mut self, ui: &mut egui::Ui) {
        if !self.ping_offer || self.sort_by == v2rayrust::design::servers::SortBy::Latency {
            return;
        }
        let p = self.pal;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(t("The ping pass finished. Sort the list by ping?"))
                    .size(px(10.5))
                    .color(p.muted),
            );
            ui.add_space(4.0);
            if ui
                .add(
                    egui::Button::new(RichText::new(t("Sort by ping")).size(px(10.0)).color(p.on_accent))
                        .fill(p.accent)
                        .rounding(Rounding::same(6.0))
                        .min_size(egui::vec2(0.0, 20.0)),
                )
                .clicked()
            {
                self.sort_by = v2rayrust::design::servers::SortBy::Latency;
                self.st.list_sort =
                    v2rayrust::design::servers::sort_key(self.sort_by).to_string();
                self.ping_offer = false;
                self.save_due = Some(std::time::Instant::now());
            }
            if ui
                .add(
                    egui::Button::new(RichText::new(t("Keep this order")).size(px(10.0)).color(p.muted))
                        .fill(p.card_hi)
                        .rounding(Rounding::same(6.0))
                        .min_size(egui::vec2(0.0, 20.0)),
                )
                .clicked()
            {
                self.ping_offer = false;
            }
        });
        ui.add_space(4.0);
    }

    /// A fingerprint of everything the drawn order depends on: the order, the
    /// search, which row is in use, every stored server's own fields, the
    /// subscription names that become headings, and every measured latency. It
    /// is cheaper than rebuilding the rows, and it cannot go stale the way a
    /// dirty flag can - a flag that misses one of the places the list changes
    /// shows him an order that is simply wrong.
    fn list_fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        servers::sort_key(self.sort_by).hash(&mut h);
        // a drag holds the order still, so the drag itself is part of the key
        self.drag_srv.is_some().hash(&mut h);
        self.search.hash(&mut h);
        self.st.selected.hash(&mut h);
        self.st.servers.len().hash(&mut h);
        for s in &self.st.servers {
            s.name.hash(&mut h);
            // the two the row actually shows, so a locked server's hidden
            // address cannot reach this even as a hash, and a change to a
            // hidden address does not rebuild a list that looks the same
            s.shown_address().hash(&mut h);
            s.shown_host().hash(&mut h);
            s.locked.hash(&mut h);
            s.port.hash(&mut h);
            s.protocol.hash(&mut h);
            s.network.hash(&mut h);
            s.security.hash(&mut h);
            s.sub_id.hash(&mut h);
            // the "last used" date is part of the order: a connect has to move
            // the row, and nothing else in this list changes when it does
            self.st.last_used_at(&s.key()).unwrap_or(0).hash(&mut h);
        }
        for sub in &self.st.subs {
            sub.id.hash(&mut h);
            sub.name.hash(&mut h);
        }
        // the readings, order-independent: the map's own iteration order is not
        // part of what the list shows
        let mut lat: u64 = 0;
        for (k, v) in &self.lat {
            let mut e = std::collections::hash_map::DefaultHasher::new();
            k.hash(&mut e);
            match v {
                Ok(d) => {
                    0u8.hash(&mut e);
                    d.ms.hash(&mut e);
                }
                Err(x) => {
                    1u8.hash(&mut e);
                    x.hash(&mut e);
                }
            }
            lat = lat.wrapping_add(e.finish());
        }
        lat.hash(&mut h);
        h.finish()
    }

}

/// The search box and the sort control, above the list.
///
/// The design layer decides what a search keeps and what each order puts
/// first; this is only the face. It is a function over the two values it edits
/// rather than a method on the window, so the Colours window's Servers preview
/// draws the same bar over example values: a change here lands in both or in
/// neither, which is the rule for a preview that gets a tab. It returns the
/// order he pressed, and the caller writes it to the state file.
pub(crate) fn draw_list_bar(
    ui: &mut egui::Ui,
    p: &Pal,
    search: &mut String,
    sort_by: &mut v2rayrust::design::servers::SortBy,
    spots: &mut Vec<(&'static str, egui::Rect)>,
) -> Option<v2rayrust::design::servers::SortBy> {
    {
        use v2rayrust::design::servers::SortBy;
        let mut pressed: Option<SortBy> = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let w = (ui.available_width() - 250.0).max(120.0);
            let boxed = ui.add_sized(
                [w, 24.0],
                egui::TextEdit::singleline(search)
                    .hint_text(t("Search name, host, protocol"))
                    .text_color(p.text)
                    .font(egui::TextStyle::Body),
            );
            spots.push((v2rayrust::preview::role::TEXT, boxed.rect));
            spots.push((v2rayrust::preview::role::CARD_HI, boxed.rect));
            // "Yours" is the order the rows were dragged into: it is the only
            // order a drag can write, and the only one where the list on screen
            // is the list in the state file.
            for (label, by) in [
                ("Name", SortBy::Name),
                ("Ping", SortBy::Latency),
                ("Last used", SortBy::LastUsed),
                ("Yours", SortBy::Manual),
            ] {
                let on = *sort_by == by;
                let button = ui
                    .add(
                        egui::Button::new(
                            RichText::new(t(label))
                                .size(px(10.0))
                                .color(if on { p.on_accent } else { p.muted }),
                        )
                        .fill(if on { p.accent } else { p.card_hi })
                        .rounding(Rounding::same(6.0))
                        .min_size(egui::vec2(0.0, 22.0)),
                    )
                    .on_hover_text(tr(match by {
                        SortBy::Name => "Order the list by name.",
                        SortBy::Latency => "Fastest measured first. A server that was never tested comes after the measured ones, and one whose test failed comes last.",
                        SortBy::LastUsed => "The server you connected to most recently first. A server that has never carried a connection comes last.",
                        SortBy::Manual => "The order you dragged the rows into. A drag switches to it, because it is the only order where the list on screen is the list that is stored.",
                    }));
                spots.push((
                    if on {
                        v2rayrust::preview::role::ACCENT
                    } else {
                        v2rayrust::preview::role::CARD_HI
                    },
                    button.rect,
                ));
                spots.push((
                    if on {
                        v2rayrust::preview::role::ON_ACCENT
                    } else {
                        v2rayrust::preview::role::MUTED
                    },
                    button.rect.shrink(3.0),
                ));
                if button.clicked() {
                    *sort_by = by;
                    pressed = Some(by);
                }
            }
        });
        ui.add_space(4.0);
        pressed
    }
}
