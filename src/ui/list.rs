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
use crate::ui::{t, tr, trf};
use egui::{Align2, FontId, RichText, Rounding};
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
                        added: s.added,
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
        // the profile the selector is on: All, one profile, or Unfiled. The
        // server carrying his traffic is always in the answer - a row that
        // vanishes while it is the connected one is how a list stops being
        // trusted - and it is drawn first, under its own heading, so the page
        // can say where it is.
        // the row that is really carrying traffic, found by identity rather than
        // by the selection: the selection moves when servers are imported
        let connected = if matches!(self.state.phase, Phase::Connected | Phase::Connecting) {
            self.state
                .connected_index(&self.st.servers)
                .or(Some(self.st.selected))
        } else {
            None
        };
        let chosen = self.st.list_profile.as_deref();
        let outside = v2rayrust::profiles::is_outside(
            &self.st.servers,
            chosen,
            connected,
            self.st.selected,
        );
        if chosen.is_some() {
            let allow = v2rayrust::profiles::visible(&self.st.servers, chosen, connected);
            kept.retain(|i| allow.contains(i));
        }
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
        let mut groups: Vec<(Option<String>, Vec<usize>)> = servers::group_index(&flat, &kept)
            .into_iter()
            .map(|(head, idxs)| (Some(head), idxs))
            .collect();
        if outside {
            // its own heading, first: it is the row his traffic is on, and it is
            // not in the profile he is looking at
            // the profile it is actually in, not the one being looked at: the
            // line has to say where the row is, not where it is not
            let where_ = v2rayrust::profiles::label(
                self.st
                    .servers
                    .get(self.st.selected)
                    .map(|s| s.profile.as_str())
                    .unwrap_or(""),
            )
            .to_string();
            let head = trf("Connected · in {}", &[&where_ as &dyn std::fmt::Display]);
            groups.retain(|(_, v)| !v.contains(&self.st.selected));
            groups.insert(0, (Some(head), vec![self.st.selected]));
        }
        let out: std::sync::Arc<Vec<(Option<String>, Vec<usize>)>> =
            std::sync::Arc::new(groups);
        *self.order_cache.borrow_mut() = Some((key, out.clone()));
        out
    }

    /// The profile selector, above the list bar: All, then each profile with
    /// how many servers it holds, then Unfiled when anything is in it.
    ///
    /// The chips wrap rather than run off the edge, which is the rule every row
    /// on the Settings page follows since 1.238. The controls beside them make,
    /// rename and delete a profile; deleting one moves its servers to Unfiled
    /// and deletes none, and says so before it does it.
    pub(crate) fn draw_profile_bar(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let counts = v2rayrust::profiles::counts(&self.st.servers, &self.st.profiles);
        let unfiled = counts.last().copied().unwrap_or(0);
        // what the chips say, in the order they are drawn
        let mut labels: Vec<String> = vec![format!("{} {}", tr("All"), self.st.servers.len())];
        for (i, name) in self.st.profiles.iter().enumerate() {
            labels.push(format!("{} {}", name, counts[i]));
        }
        if unfiled > 0 {
            labels.push(format!("{} {}", tr(v2rayrust::profiles::unfiled_label()), unfiled));
        }
        // which chip is on: 0 is All, 1..=n are the profiles, the last is Unfiled
        let active = match &self.st.list_profile {
            None => 0,
            Some(name) if name.is_empty() => self.st.profiles.len() + 1,
            Some(name) => self
                .st
                .profiles
                .iter()
                .position(|x| x == name)
                .map(|i| i + 1)
                .unwrap_or(0),
        };
        let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
        let mut pick = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            pick = Self::tabs_wrapped(ui, &refs, active, 22.0);
        });
        if let Some(i) = pick {
            self.st.list_profile = match i {
                0 => None,
                i if i == self.st.profiles.len() + 1 => Some(String::new()),
                i => self.st.profiles.get(i - 1).cloned(),
            };
            self.save();
        }
        // the controls: make one, and rename or delete the one being shown
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if Self::small_button(ui, &p, tr("New profile")) {
                self.prof_new = Some(String::new());
                self.prof_error = None;
            }
            if let Some(name) = self.shown_profile() {
                if Self::small_button(ui, &p, tr("Rename")) {
                    self.prof_rename = Some((name.clone(), name.clone()));
                    self.prof_error = None;
                }
                if Self::small_button(ui, &p, tr("Delete")) {
                    self.prof_confirm_delete = Some(name.clone());
                }
            }
        });
        // the editors, one line each, only while they are open
        if let Some(mut buf) = self.prof_new.take() {
            let mut keep = true;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Name")).size(px(11.0)).color(p.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut buf)
                        .desired_width(160.0)
                        .hint_text(tr("Work"))
                        .font(egui::TextStyle::Monospace),
                );
                if Self::small_button(ui, &p, tr("Save")) {
                    match v2rayrust::profiles::add(&mut self.st.profiles, &buf) {
                        Ok(name) => {
                            self.st.list_profile = Some(name);
                            self.prof_error = None;
                            self.save();
                            keep = false;
                        }
                        Err(e) => self.prof_error = Some(e),
                    }
                }
                if Self::small_button(ui, &p, tr("Cancel")) {
                    self.prof_error = None;
                    keep = false;
                }
            });
            if keep {
                self.prof_new = Some(buf);
            }
        }
        if let Some((from, mut buf)) = self.prof_rename.take() {
            let mut keep = true;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Name")).size(px(11.0)).color(p.muted));
                ui.add(
                    egui::TextEdit::singleline(&mut buf)
                        .desired_width(160.0)
                        .font(egui::TextStyle::Monospace),
                );
                if Self::small_button(ui, &p, tr("Save")) {
                    let from2 = from.clone();
                    let to = buf.clone();
                    match v2rayrust::profiles::rename(
                        &mut self.st.profiles,
                        &mut self.st.servers,
                        &from2,
                        &to,
                    ) {
                        Ok(()) => {
                            let now = to.trim().to_string();
                            self.st.list_profile = Some(now);
                            self.prof_error = None;
                            self.save();
                            keep = false;
                        }
                        Err(e) => self.prof_error = Some(e),
                    }
                }
                if Self::small_button(ui, &p, tr("Cancel")) {
                    self.prof_error = None;
                    keep = false;
                }
            });
            if keep {
                self.prof_rename = Some((from, buf));
            }
        }
        if let Some(name) = self.prof_confirm_delete.clone() {
            let held = self.st.servers.iter().filter(|s| s.profile == name).count();
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(trf(
                        "Delete {}? Its {} servers move to Unfiled.",
                        &[&name as &dyn std::fmt::Display, &held as &dyn std::fmt::Display],
                    ))
                    .size(px(11.0))
                    .color(p.warn),
                );
                if Self::small_button(ui, &p, tr("Delete")) {
                    let moved =
                        v2rayrust::profiles::delete(&mut self.st.profiles, &mut self.st.servers, &name);
                    // the selector cannot stay on a profile that is gone
                    if self.st.list_profile.as_deref() == Some(name.as_str()) {
                        self.st.list_profile = None;
                    }
                    self.prof_confirm_delete = None;
                    self.log(format!(
                        "profile {name} deleted; {moved} server(s) moved to Unfiled"
                    ));
                    self.save();
                }
                if Self::small_button(ui, &p, tr("Cancel")) {
                    self.prof_confirm_delete = None;
                }
            });
        }
        if let Some(e) = &self.prof_error {
            ui.label(RichText::new(e.clone()).size(px(11.0)).color(p.err));
        }
        ui.add_space(4.0);
    }

    /// The profile the selector is on, when it is one and not All or Unfiled.
    fn shown_profile(&self) -> Option<String> {
        self.st
            .list_profile
            .clone()
            .filter(|p| !p.is_empty() && self.st.profiles.iter().any(|x| x == p))
    }

    /// Move servers into a profile, from the row they were clicked on: the whole
    /// selection when that row is in it, and that row alone when it is not.
    pub(crate) fn move_server_to(&mut self, idx: usize, to: &str) {
        let mut rows =
            v2rayrust::profiles::rows_for_menu(&self.sel.picked_rows(), idx);
        rows.sort_unstable();
        let mut moved = 0;
        for r in rows {
            match v2rayrust::profiles::move_server(&self.st.profiles, &mut self.st.servers, r, to) {
                Ok(()) => moved += 1,
                Err(e) => {
                    self.log(format!("warning: {e}"));
                    self.notice = Some(e);
                    return;
                }
            }
        }
        self.log(format!(
            "{moved} server(s) moved to {}",
            v2rayrust::profiles::label(to)
        ));
        self.save();
    }

    /// The chips as wide as their own words, wrapping to the next line rather
    /// than running past the edge. `tabs` draws them on one line.
    fn tabs_wrapped(
        ui: &mut egui::Ui,
        labels: &[&str],
        active: usize,
        h: f32,
    ) -> Option<usize> {
        let p = ui
            .ctx()
            .memory(|m| m.data.get_temp::<Pal>(egui::Id::new("pal")))
            .unwrap_or_else(Pal::dark);
        let mut clicked = None;
        for (i, lab) in labels.iter().enumerate() {
            let word = v2rayrust::lang::tr_any_shaped(lab);
            let tw = ui
                .painter()
                .layout_no_wrap(word.to_string(), FontId::proportional(px(10.5)), p.text)
                .size()
                .x;
            let (r, resp) = ui.allocate_exact_size(egui::vec2(tw + 22.0, h), egui::Sense::click());
            let sel = i == active;
            let fill = if sel {
                p.accent
            } else if resp.hovered() {
                p.card_hi
            } else {
                p.card
            };
            ui.painter().rect_filled(r, Rounding::same(6.0), fill);
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                word,
                FontId::proportional(px(10.5)),
                if sel { p.on_accent } else { p.muted },
            );
            if resp.clicked() {
                clicked = Some(i);
            }
        }
        clicked
    }

    /// A small text button, the shape the list's own controls use.
    fn small_button(ui: &mut egui::Ui, p: &Pal, label: &str) -> bool {
        ui.add(
            egui::Button::new(RichText::new(label).size(px(10.0)).color(p.muted))
                .fill(p.card_hi)
                .rounding(Rounding::same(6.0))
                .min_size(egui::vec2(0.0, 22.0)),
        )
        .clicked()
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
        self.st.list_profile.hash(&mut h);
        self.st.profiles.hash(&mut h);
        // whether a tunnel is up decides whether the connected row is forced
        // into a profile it is not in
        matches!(self.state.phase, Phase::Connected | Phase::Connecting).hash(&mut h);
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
            s.profile.hash(&mut h);
            s.added.hash(&mut h);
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
        // the search box, then the orders: five of them now, and at his window
        // width five buttons and a box do not fit on one line
        let orders_w = 5.0 * 78.0 + 40.0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let w = (ui.available_width() - orders_w).max(120.0);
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
                ("Date added", SortBy::Added),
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
                        SortBy::Added => "The server you added most recently first: a server you add now is at the top, and the order is kept in the file so it is the same after a restart.",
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
