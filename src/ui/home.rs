//! The Home page: the server list, its cards, the latency buttons and the multi-select actions.

use crate::*;
use crate::ui::page_scroll;
use super::*;
use crate::session::run_delay_core;
use eframe::egui;
use egui::{Align2, Color32, FontId, RichText, Rounding, Stroke};
use std::sync::mpsc::channel;
use std::time::Instant;


use v2rayrust::netfix;
use v2rayrust::theme::tint;
use v2rayrust::vpn;


/// Note how long one piece of the Home page took, for the slow-body line.
fn note_piece(what: &'static str, t0: Instant) {
    v2rayrust::gaps::note_section(what, t0.elapsed().as_secs_f64() * 1000.0);
}

impl App {

    /// Is this row drawn as picked? With nothing multi-picked this is the plain
    /// single selection, so the list looks and behaves as it always has.
    pub(crate) fn ms_picked(&self, idx: usize) -> bool {
        self.sel.picked(self.st.selected, idx)
    }

    pub(crate) fn ms_clear(&mut self) {
        self.sel.clear();
    }

    /// The rows a batch delete would remove: the live row is left out while a
    /// tunnel is up, so a batch delete can never pull the floor out.

    pub(crate) fn ms_delete_list(&self) -> Vec<usize> {
        let live = if self.state.phase == Phase::Idle {
            None
        } else {
            Some(self.st.selected)
        };
        self.sel.delete_list(self.st.servers.len(), live)
    }

    /// Where the toggle knob is drawn, 0 = dark end, 1 = light end.
    pub(crate) fn draw_home(&mut self, ui: &mut egui::Ui) {
        // One timer per piece, because "the Home page" at 417.8 ms named the
        // page and not the work: the next bundle should say which part of the
        // page it was. The floor in `note_section` keeps the cheap ones quiet.
        let piece_t = Instant::now();
        let p = self.pal;
        let area = ui.max_rect();
        // The design package leads with the risk strip: the one place a user can
        // see that a protection is switched on but not in place. Its height is
        // taken out of the list below, because the connect disc is anchored to
        // the bottom of the page and the list must not grow under it.
                let strip_h = {
            let before = ui.available_height();
            // The status strip is gone: the green line, the mode chip, the kill
            // switch count, split, DNS and ads. He asked for it twice, and none
            // of it is a thing he acts on from this page.
            ui.add_space(6.0);
            // The bar he asked for twice is gone: no "Connected ... Disconnect
            // Test 00:00:05" line, no "Not connected" line, and nothing at all
            // while it connects - the disc, the clock pill and the test mark
            // already say every one of those. What stays is the reason the card
            // was written: a protection switched on and not in place, a config
            // the core refused, a core that is not there. Those two levels are
            // the only ones Home speaks about now, and they are the ones where
            // silence would be a lie.
            if self.status_speaks() {
                if let Some(a) = self.draw_status_card(ui) {
                    self.card_action(a);
                }
                ui.add_space(6.0);
            }
            self.draw_home_sub_card(ui);
            ui.add_space(8.0);
            before - ui.available_height()
        };
        
        if let Some(text) = self.notice.clone() {
            let w = ui.available_width();
            let frame = egui::Frame::none()
                .fill(p.card)
                .stroke(Stroke::new(1.0_f32, p.warn))
                .rounding(Rounding::same(9.0))
                .inner_margin(egui::Margin::symmetric(14.0, 10.0));
            frame.show(ui, |ui| {
                ui.set_width(w - 28.0);
                Self::lead_row(ui, 0.0, |ui| {
                    ui.label(
                        RichText::new("\u{26a0}")
                            .size(px(13.0))
                            .color(p.warn),
                    );
                    ui.add_space(4.0);
                    let close_w = 22.0;
                    let tw = (w - 28.0 - 40.0 - close_w).max(120.0);
                    ui.allocate_ui(egui::vec2(tw, 0.0), |ui| {
                        Self::paragraph(ui, &text, 11.5, p.alert_text());
                    });
                    ui.with_layout(Self::trailing_layout(), |ui| {
                        if !self.st.bad_servers.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(t("Remove it"))
                                            .size(px(11.0))
                                            .color(p.on_accent),
                                    )
                                    .fill(p.accent)
                                    .rounding(Rounding::same(6.0))
                                    .min_size(egui::vec2(0.0, 24.0)),
                                )
                                .on_hover_text(
                                    Self::tip(ui, "Drop the servers this build could not read. The file from before this build is kept as a backup."),
                                )
                                .clicked()
                        {
                            self.forget_unreadable_servers();
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("\u{00d7}").size(px(13.0)).color(p.muted),
                                )
                                .fill(Color32::TRANSPARENT)
                                .rounding(Rounding::same(5.0))
                                .min_size(egui::vec2(close_w, close_w)),
                            )
                            .clicked()
                        {
                            self.notice = None;
                        }
                    });
                });
            });
            ui.add_space(10.0);
        }
        Self::lead_row(ui, 0.0, |ui| {
            // the subscription behind the selected server, as it describes
            // itself: nothing here is invented, and an empty line is not shown
            if let Some(sub) = self
                .st
                .current()
                .and_then(|s| s.sub_id.as_deref())
                .and_then(|id| self.st.subs.iter().find(|x| x.id == id))
            {
                let line = v2rayrust::subprofile::quota_summary(&sub.profile());
                let text = if line.is_empty() {
                    sub.name.clone()
                } else {
                    format!("{} · {line}", sub.name)
                };
                if sub.last_error.is_some() {
                    let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, p.err);
                }
                ui.label(RichText::new(text).size(px(10.5)).color(p.muted));
                ui.add_space(6.0);
            }
            ui.label(
                RichText::new(if self.st.servers.len() == 1 {
                    tr("1 server").to_string()
                } else {
                    trf("{} servers", &[&self.st.servers.len()])
                })
                    .size(px(11.5))
                    .color(p.muted),
            );
            ui.with_layout(Self::trailing_layout(), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Subscription")).size(px(11.5)).color(p.text))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .clicked()
                {
                    self.dialog = Dialog::Sub;
                    self.dialog_error = None;
                }
                ui.add_space(6.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("+  Add")).size(px(11.5)).color(p.text))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .clicked()
                {
                    self.dialog = Dialog::Add;
                    self.dialog_error = None;
                }
                ui.add_space(6.0);
                let label = if self.rx_ping.is_some() {
                    t("Measuring…")
                } else {
                    t("Ping all")
                };
                if ui
                    .add(
                        egui::Button::new(RichText::new(label).size(px(11.5)).color(p.text))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .on_hover_text(
                        Self::tip(ui, "The core makes a real request through each server and times it. A server that cannot carry the request says failed instead of showing a number."),
                    )
                    .clicked()
                {
                    self.ping_all();
                }
            });
        });
        ui.add_space(10.0);
        // a failed connect says why, once, with the one action that can follow:
        // a config the core refused is never retried on a timer, so the button
        // is how the user asks again after fixing it
        if self.state.phase == Phase::Idle {
            if let Some(e) = self.last_error.clone() {
                egui::Frame::none()
                    .fill(tint(p.err, p.card, if p.light { 0.08 } else { 0.14 }))
                    .rounding(Rounding::same(9.0))
                    .stroke(Stroke::new(1.0_f32, tint(p.err, p.border, 0.5)))
                    .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                    .show(ui, |ui| {
                        Self::lead_row(ui, 0.0, |ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(v2rayrust::lang::tr_any_shaped(&e).to_string())
                                        .size(px(12.0))
                                        .color(p.text),
                                );
                                if self.config_error {
                                    ui.label(
                                        RichText::new(
                                            tr("The core refused this config. Retrying it unchanged cannot work."),
                                        )
                                        .size(px(10.5))
                                        .color(p.muted),
                                    );
                                }
                            });
                            ui.with_layout(
                                Self::trailing_layout(),
                                |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(t("Retry"))
                                                    .size(px(11.5))
                                                    .color(p.on_accent),
                                            )
                                            .fill(p.accent)
                                            .rounding(Rounding::same(7.0))
                                            .min_size(egui::vec2(62.0, 26.0)),
                                        )
                                        .clicked()
                                    {
                                        self.last_error = None;
                                        self.config_error = false;
                                        self.state.attempts = 0;
                                        self.connect();
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(t("Dismiss"))
                                                    .size(px(11.5))
                                                    .color(p.muted),
                                            )
                                            .fill(p.card_hi)
                                            .rounding(Rounding::same(7.0))
                                            .min_size(egui::vec2(0.0, 26.0)),
                                        )
                                        .clicked()
                                    {
                                        self.last_error = None;
                                        self.config_error = false;
                                    }
                                    if self.tun_stuck {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(t("Repair network"))
                                                        .size(px(11.5))
                                                        .color(p.text),
                                                )
                                                .fill(p.card_hi)
                                                .rounding(Rounding::same(7.0))
                                                .min_size(egui::vec2(0.0, 26.0)),
                                            )
                                            .on_hover_text(
                                                Self::tip(ui, "Asks Windows for administrator rights once, then removes the leftover V2RayRust tunnel adapter, its routes and its DNS settings."),
                                            )
                                            .clicked()
                                        {
                                            match netfix::repair_elevated(vpn::TUN_NAME) {
                                                Ok(()) => {
                                                    self.log(
                                                        "Repair finished: the tunnel adapter and its routes were removed.",
                                                    );
                                                    self.tun_stuck =
                                                        netfix::tunnel_adapter_present(vpn::TUN_NAME);
                                                    if !self.tun_stuck {
                                                        self.last_error = None;
                                                        self.config_error = false;
                                                    }
                                                }
                                                Err(e) => {
                                                    self.log(format!(
                                                        "error: the repair did not run: {e}"
                                                    ));
                                                }
                                            }
                                        }
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(8.0);
            }
        }
        let sel_n = self.sel.len();
        // One picked row is a selection: a share of one is a real thing to want,
        // and a bar that only appears at two makes the first pick look ignored.
        let bar_h = if sel_n >= 1 { 42.0 } else { 0.0 };
        // The bar's row appears the moment the first server is picked, because
        // its height is what the list below it is measured against; only what it
        // says fades in, so the list moves once instead of sliding.
        let bar_fade = ui.ctx().animate_bool_with_time(
            ui.id().with("sel_bar"),
            sel_n >= 1,
            v2rayrust::anim::NORMAL,
        );
        if sel_n >= 1 {
            let doomed = self.ms_delete_list().len();
            let held = sel_n - doomed;
            ui.horizontal(|ui| {
                ui.set_opacity(0.25 + 0.75 * bar_fade);
                ui.label(
                    RichText::new(trf("{} selected", &[&sel_n]))
                        .size(px(12.0))
                        .strong()
                        .color(p.mauve),
                );
                ui.add_space(4.0);
                if held > 0 {
                    ui.label(
                        RichText::new(t("the live row stays"))
                            .size(px(11.0))
                            .color(p.muted),
                    )
                    .on_hover_text(
                        Self::tip(ui, "The server the tunnel is using cannot be deleted while it is connected. Disconnect first to remove it."),
                    );
                }
                ui.add_space(8.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(t("Delete selected")).size(px(11.5)).color(p.on_accent),
                        )
                        .fill(p.err)
                        .rounding(Rounding::same(7.0))
                        .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .clicked()
                {
                    self.row_hit = true;
                    self.dialog = Dialog::DeleteMany;
                }
                // the design package's third action on a selection: bring the
                // picked servers to the top of the list, keeping their order
                                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Move to top")).size(px(11.5)).color(p.text))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .on_hover_text(
                        Self::tip(ui, "Put the selected servers at the top of the list, in the order they are in now."),
                    )
                    .clicked()
                {
                    self.row_hit = true;
                    self.move_selected_to_top();
                }
                ui.add_space(6.0);
                // The share: every picked server's link, on the clipboard in one
                // press, in the order the list shows them.
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Share")).size(px(11.5)).color(p.text))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .on_hover_text(Self::tip(ui, "Copy the picked servers' links, one per line, to paste them all at once."))
                    .clicked()
                {
                    self.row_hit = true;
                    self.dialog = Dialog::Share;
                }
                ui.add_space(6.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Select all")).size(px(11.5)).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .clicked()
                {
                    self.row_hit = true;
                    let n = self.st.servers.len();
                    self.sel.all(self.st.selected, n);
                }
                ui.add_space(6.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new(t("Clear")).size(px(11.5)).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .clicked()
                {
                    self.row_hit = true;
                    self.ms_clear();
                }
                // What the last share did, on the row it happened on, for a few
                // seconds: a copy with no answer is a copy he cannot trust.
                if let Some((n, at)) = self.share_copied {
                    if at.elapsed() < std::time::Duration::from_secs(3) {
                        // it leaves by fading rather than by vanishing, over the
                        // last 400 ms of the three seconds it is up
                        let left = 3.0 - at.elapsed().as_secs_f32();
                        let a = (left / 0.4).clamp(0.0, 1.0);
                        ui.scope(|ui| {
                            ui.set_opacity(a);
                            Self::chip(ui, &p, &trf("Copied {} link(s).", &[&n]), ChipTone::Ok);
                        });
                        // the chip is fading: ask for the fade's cadence, and
                        // nothing once it has gone
                        v2rayrust::wakes::want("home:453", v2rayrust::wakes::Cadence::from_ms(100));
                    } else {
                        self.share_copied = None;
                    }
                }
            });
            ui.add_space(4.0);
        }
        note_piece("the Home page's header", piece_t);
        let piece_t = Instant::now();
        // The search box and the sort control, above the list. The list can be
        // long, and a search is the only way to find one server in it without
        // reading every row.
        let bar_extra = {
            let before = ui.available_height();
            // the profiles, above the search: which servers the list is showing
            self.draw_profile_bar(ui);
            self.draw_list_bar(ui);
            self.draw_ping_offer(ui);
            before - ui.available_height()
        };
        note_piece("the Home page's list bar", piece_t);
        let piece_t = Instant::now();
        let footer_h = 0.0;
        
        let list_h = (area.height() - 40.0 - bar_h - strip_h - bar_extra - footer_h).max(80.0);
        self.row_rects.clear();
        page_scroll(ui, "scroll-servers", false, Some(list_h), |ui| {
                if self.st.servers.is_empty() {
                    ui.add_space(30.0);
                    ui.label(
                        RichText::new(t("No servers yet. Press + Add and paste a link."))
                            .size(px(12.5))
                            .color(p.muted),
                    );
                }
                                let order = self.list_order();
                
                if self.st.servers.is_empty() {
                    // already said above; the order is empty either way
                } else if order.iter().all(|(_, v)| v.is_empty()) {
                    // a search that matches nothing says so, rather than
                    // leaving an empty page under the box
                    ui.add_space(20.0);
                    ui.label(
                        RichText::new(t("Nothing matches that search."))
                            .size(px(12.5))
                            .color(p.muted),
                    );
                }
                // Only the rows in the scroll window are built. A card is a
                // whole row of widgets and text, and the page used to build one
                // for every server however far down the list it was: with the
                // pointer moving, that was sixteen milliseconds of the ui thread
                // per frame and thirteen of kernel time for eight rows on
                // screen. What a skipped row costs instead is its height, which
                // was measured when it was last drawn - so the scroll range is
                // the same as before, not an estimate.
                let view = ui.clip_rect();
                let mut heights = std::mem::take(&mut *self.row_h.borrow_mut());
                let mut pos = 0usize;
                let mut skipped = 0.0f32;
                let mut y = ui.cursor().top();
                for (head, idxs) in order.iter() {
                    if let Some(h) = head {
                        if !idxs.is_empty() {
                            let known = heights.get(pos).copied().filter(|v| *v > 0.0);
                            let on_screen = known
                                .map(|v| y + v > view.top() && y < view.bottom())
                                .unwrap_or(true);
                            if on_screen {
                                ui.add_space(skipped);
                                skipped = 0.0;
                                let before = ui.cursor().top();
                                ui.label(RichText::new(h).size(px(9.5)).color(p.muted));
                                ui.add_space(2.0);
                                let used = ui.cursor().top() - before;
                                if heights.len() <= pos {
                                    heights.resize(pos + 1, 0.0);
                                }
                                heights[pos] = used;
                                y += used;
                            } else {
                                skipped += known.unwrap_or(0.0);
                                y += known.unwrap_or(0.0);
                            }
                            pos += 1;
                        }
                    }
                    for i in idxs.iter().copied() {
                        let known = heights.get(pos).copied().filter(|v| *v > 0.0);
                        let on_screen = known
                            .map(|v| y + v > view.top() && y < view.bottom())
                            .unwrap_or(true);
                        if !on_screen {
                            skipped += known.unwrap_or(0.0);
                            y += known.unwrap_or(0.0);
                            pos += 1;
                            continue;
                        }
                        ui.add_space(skipped);
                        skipped = 0.0;
                        let (name, addr, proto) = {
                            let s = &self.st.servers[i];
                            (
                                s.name.clone(),
                                format!("{}:{}", s.shown_address(), s.port),
                                s.protocol_line(),
                            )
                        };
                        let before = ui.cursor().top();
                        self.server_card(ui, i, &name, &addr, &proto);
                        ui.add_space(8.0);
                        let used = ui.cursor().top() - before;
                        if heights.len() <= pos {
                            heights.resize(pos + 1, 0.0);
                        }
                        heights[pos] = used;
                        y += used;
                        pos += 1;
                    }
                }
                ui.add_space(skipped);
                heights.truncate(pos);
                *self.row_h.borrow_mut() = heights;
                ui.add_space(60.0);
            });
        note_piece("the Home page's rows", piece_t);
        let piece_t = Instant::now();
        self.finish_server_drag(ui);
        // The switch build keeps its anchored disc; the design package puts a
        // full-width footer at the bottom of the page instead, so Connect is a
        // named button that cannot scroll away and the two tests sit beside it.
                self.draw_home_controls(ui, area);
        note_piece("the Home page's footer", piece_t);
    }


    /// The ping test button, above the connect button: the same disc, the same
    /// green, one press one test. The ring carries the answer's colour so the
    /// state reads before the number does, and a word replaces the number when
    /// there is no time to show.

    pub(crate) fn server_card(&mut self, ui: &mut egui::Ui, idx: usize, name: &str, addr: &str, proto: &str) {
        let p = self.pal;
        let w = ui.available_width();
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(w, 68.0), egui::Sense::click_and_drag());
        let sel = self.ms_picked(idx);
        // the row the tunnel is using, marked apart from the selection: an
        // accent edge bar and border, never the mauve of a picked row
        let live = self.st.selected == idx
            && matches!(self.state.phase, Phase::Connected | Phase::Connecting);
        // While a tunnel is up the other rows are inert: no hover, no click, no
        // keyboard, and visibly dimmed. The live row keeps its full weight so
        // the one that matters stays the easiest thing to read.
        let locked = matches!(self.state.phase, Phase::Connected | Phase::Connecting) && !live;
        // Where the row was drawn, so a drag can be dropped on the row under the
        // pointer instead of on a row height that could drift from the drawing.
        self.row_rects.push((idx, rect));
        // The row's own menu: the profile it is in, and one press to move it.
        // It lives on the row because that is where the server is; a control on
        // the page for it would have to ask which row first.
        if !locked {
            let names: Vec<(String, String)> = std::iter::once((
                String::new(),
                v2rayrust::profiles::unfiled_label().to_string(),
            ))
            .chain(
                self.st
                    .profiles
                    .iter()
                    .map(|p| (p.clone(), p.clone())),
            )
            .collect();
            let now = self
                .st
                .servers
                .get(idx)
                .map(|s| s.profile.clone())
                .unwrap_or_default();
            let moving = if self.ms_picked(idx) {
                self.sel.picked_rows().len().max(1)
            } else {
                1
            };
            let mut to: Option<String> = None;
            resp.context_menu(|ui| {
                ui.label(
                    RichText::new(if moving > 1 {
                        trf(
                            "Move {} servers to a profile",
                            &[&moving as &dyn std::fmt::Display],
                        )
                    } else {
                        trf(
                            "Profile: {}",
                            &[&v2rayrust::profiles::label(&now) as &dyn std::fmt::Display],
                        )
                    })
                    .size(px(11.0))
                    .color(p.muted),
                );
                for (name, label) in &names {
                    let on = *name == now;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!(
                                    "{}{}",
                                    if on { "\u{2713} " } else { "" },
                                    label
                                ))
                                .size(px(11.5)),
                            )
                            .fill(if on { p.accent } else { p.card })
                            .rounding(Rounding::same(6.0)),
                        )
                        .clicked()
                    {
                        if !on {
                            to = Some(name.clone());
                        }
                        ui.close_menu();
                    }
                }
            });
            if let Some(to) = to {
                self.move_server_to(idx, &to);
            }
        }
        // A row can be dragged to a new place in the list. A locked row cannot:
        // while the tunnel is up the other rows are inert, and moving the row
        // the tunnel is using is not something a drag should be able to do.
        if !locked && resp.drag_started() {
            self.drag_srv = Some(idx);
            self.drag_target = None;
        }
        let lift = ui.ctx().animate_bool_with_time(
            ui.id().with(("lift", idx)),
            (resp.hovered() && !locked) || sel,
            0.12,
        );
        // where the pieces sit, then everything the painting needs: the row
        // carries no app state, so the list and the Colours window's Servers
        // preview draw the same row from the same function.
        let g = RowGeom::of(rect);
        // latency readout for this server, click it to re-ping
        let reading = self
            .st
            .servers
            .get(idx)
            .and_then(|s| self.lat.get(&s.key()).cloned());
        // Whether this row is in the pass that is running. The clock below used
        // to appear on every row without a number whenever any pass was running,
        // so pressing the disc for the connected server made the whole list look
        // like it was being timed - which is what "it tests all the servers"
        // looked like from the outside, with only one row really measured.
        let measuring_this_row = self
            .st
            .servers
            .get(idx)
            .map(|s| self.ping_keys.iter().any(|k| *k == s.key()))
            .unwrap_or(false);
        let best = self.best_ping();
        let (text, col, tip) = match reading {
            Some(Ok(pg)) => (
                format!("{:.0} ms", pg.ms),
                p.ping_ink(p.ping_band(pg.ms as f32, best)),
                trf(
                    "{} ms, from the core's own delay test. The core fetched {} through {} and timed it, so the number is what this server did with a real request, not how fast something answered its address.",
                    &[
                        &format!("{:.0}", pg.ms),
                        &v2rayrust::delay::TEST_URL.to_string(),
                        &pg.target,
                    ],
                ),
            ),
            Some(Err(e)) => (
                "failed".to_string(),
                p.err,
                trf(
                    "No number for this server. {}. The core tried a real request through it and did not get an answer back.",
                    &[&e],
                ),
            ),
            None => {
                // a row that is still being measured shows its own clock, so a
                // slow one reads as working rather than frozen
                let cap = self.ping_cap.unwrap_or(PING_CAP);
                let waited = self.ping_since.map(|t| t.elapsed()).unwrap_or_default();
                if self.rx_ping.is_some() && measuring_this_row {
                    (
                        format!("{:.0}s", waited.as_secs_f32()),
                        p.muted,
                        trf(
                            "Still measuring. The core has been waiting {} s for this server to carry a request. The pass gives up at {} s and marks the row failed.",
                            &[
                                &format!("{:.1}", waited.as_secs_f32()),
                                &cap.as_secs().to_string(),
                            ],
                        ),
                    )
                } else {
                    (String::new(), p.muted, String::new())
                }
            }
        };
        // The three actions are interacted with before the row is painted, so the
        // painting knows which one the pointer is on and nothing is drawn twice.
        let mut hovers = [false; 3];
        let mut hits = [false; 3];
        for (k, slot) in g.icons.iter().enumerate() {
            let ir = if locked {
                ui.interact(*slot, ui.id().with(("card", idx, k as u8)), egui::Sense::hover())
            } else {
                ui.interact(*slot, ui.id().with(("card", idx, k as u8)), egui::Sense::click())
            };
            hovers[k] = ir.hovered() && !locked;
            let itip = match k {
                0 => t("Copy as a link"),
                1 => t("Edit"),
                _ => t("Delete"),
            };
            hits[k] = !locked && ir.on_hover_text(itip).clicked();
        }
        let latency = if text.is_empty() {
            None
        } else {
            Some((text.as_str(), col))
        };
        draw_server_row(
            ui,
            &p,
            &ServerRowView {
                name,
                addr,
                proto,
                cert: self
                    .st
                    .servers
                    .get(idx)
                    .map(|s| self.cert_state(&s.key()))
                    .and_then(|c| c.row_mark()),
                latency,
                picked: sel,
                live,
                locked,
                lift,
            },
            &g,
            hovers,
            &mut Vec::new(),
        );
        if locked {
            resp.clone()
                .on_hover_text(t("Disconnect first to switch servers."));
        }
        // A right-click inside the selection keeps it, so the menu can act on
        // all of it; a right-click on a row outside it selects that row first,
        // which is what every list does.
        if resp.secondary_clicked() && !locked {
            self.row_hit = true;
            if !self.ms_picked(idx) {
                let mut active = self.st.selected;
                self.sel.click(&mut active, idx, false, false);
                self.st.selected = active;
                self.save();
            }
        }
        if resp.clicked() && !locked {
            self.row_hit = true;
            let (ctrl, shift) = click_mods(ui);
            // only modified clicks say anything: a plain click stays silent
            if ctrl || shift {
                self.log(format!(
                    "Row {idx} clicked: ctrl={ctrl} shift={shift}, {} row(s) picked.",
                    self.sel.len()
                ));
            }
            let mut active = self.st.selected;
            self.sel.click(&mut active, idx, ctrl, shift);
            self.st.selected = active;
            self.save();
        }
        if resp.double_clicked() && self.state.phase == Phase::Idle && !locked {
            self.st.selected = idx;
            self.ms_clear();
            self.connect();
        }
        // the latency readout, clicked to re-ping this server
        if !text.is_empty() {
            let r = ui.interact(g.ping, ui.id().with(("ping", idx)), egui::Sense::click());
            if r.on_hover_text(trf("{} Click to ping this server again", &[&tip]))
                .clicked()
            {
                self.row_hit = true;
                self.ping_one(idx);
            }
        }
        for (k, hit) in hits.iter().enumerate() {
            if *hit {
                self.row_hit = true;
                self.st.selected = idx;
                match k {
                    0 => self.copy_link(),
                    1 => self.open_edit(),
                    _ => self.dialog = Dialog::Delete,
                }
            }
        }
    }

    /// Move the picked rows to the top, keeping the order they are in, and keep
    /// the selected server selected: the row the tunnel would use must not
    /// change because the list was rearranged.
        pub(crate) fn move_selected_to_top(&mut self) {
        let mut front: Vec<usize> = self.sel.picked_rows();
        front.sort_unstable();
        if front.is_empty() {
            return;
        }
        let key = self.st.current().map(|s| s.key());
        let mut rest: Vec<usize> = (0..self.st.servers.len()).collect();
        rest.retain(|i| !front.contains(i));
        front.extend(rest);
        self.st.servers = front.iter().map(|&i| self.st.servers[i].clone()).collect();
        if let Some(k) = key {
            if let Some(pos) = self.st.servers.iter().position(|s| s.key() == k) {
                self.st.selected = pos;
            }
        }
        self.ms_clear();
        self.save();
        self.log("Moved the selected servers to the top of the list.");
    }

    /// The subscription behind the selected server, as a card above the list:
    /// its name, how many servers it brought, a usage bar and the quota line.
    /// One click opens the subscription dialog, which is where it is edited.
        pub(crate) fn draw_home_sub_card(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let Some(sub) = self
            .st
            .current()
            .and_then(|s| s.sub_id.as_deref())
            .and_then(|id| self.st.subs.iter().find(|x| x.id == id))
            .cloned()
        else {
            return;
        };
        let prof = sub.profile();
        let count = self
            .st
            .servers
            .iter()
            .filter(|s| s.sub_id.as_deref() == Some(sub.id.as_str()))
            .count();
        let line = v2rayrust::subprofile::quota_summary(&prof);
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 54.0), egui::Sense::click());
        ui.painter().rect_filled(rect, Rounding::same(9.0), p.card);
        ui.painter().text(
            egui::pos2(rect.left() + 14.0, rect.top() + 16.0),
            Align2::LEFT_CENTER,
            v2rayrust::arabic::shape(&sub.name),
            FontId::proportional(px(12.5)),
            p.text,
        );
        ui.painter().text(
            egui::pos2(rect.right() - 14.0, rect.top() + 16.0),
            Align2::RIGHT_CENTER,
            trf("{} servers", &[&count]),
            FontId::proportional(px(10.0)),
            p.muted,
        );
        // the usage bar is the profile's own numbers, and only when it has them
        if prof.userinfo && prof.total > 0 {
            let used = prof.upload.saturating_add(prof.download);
            let frac = (used as f32 / prof.total as f32).clamp(0.0, 1.0);
            let bar = egui::Rect::from_min_size(
                egui::pos2(rect.left() + 14.0, rect.top() + 30.0),
                egui::vec2(rect.width() - 28.0, 6.0),
            );
            ui.painter().rect_filled(bar, Rounding::same(3.0), p.card_hi);
            let mut fill = bar;
            fill.set_width(bar.width() * frac);
            let tone = if frac > 0.9 { p.err } else { p.accent };
            ui.painter().rect_filled(fill, Rounding::same(3.0), tone);
        }
        if !line.is_empty() {
            ui.painter().text(
                egui::pos2(rect.left() + 14.0, rect.top() + 44.0),
                Align2::LEFT_CENTER,
                line,
                FontId::proportional(px(9.5)),
                p.muted,
            );
        }
        if resp.on_hover_text(t("Open the subscriptions")).clicked() {
            self.row_hit = true;
            self.dialog = Dialog::Sub;
        }
    }

    /// The bottom of the page, in the shape it had before the redesign: one disc
    /// with the play mark, the session's own numbers beside it, and the test
    /// above it. This is the control a thumb goes to without reading anything, so
    /// it is a mark and not a labelled button, and it is placed from the corner
    /// of the page rather than from the end of the list: it cannot scroll away.
    pub(crate) fn draw_home_controls(&mut self, ui: &mut egui::Ui, area: egui::Rect) {
        let p = self.pal;
        // The test mark's own width, before anything is placed: a circle when it
        // has nothing to say, wider when it is measuring or holding an answer.
        // One animated number drives the mark and the pill beside it, so the
        // pill slides out of the way instead of being covered, and neither of
        // them jumps when the answer lands.
        let connected = self.state.phase == Phase::Connected;
        // While it measures it is a tight circle with the turning arc in it. The
        // widening belongs to the answer: it opens once, when the number lands,
        // and closes after the hold (three seconds for a number, six for a
        // failure, the same hold the answer always had).
        let running = self.rx_ping.is_some() && self.ping_disc;
        let holding = self.ping_at.is_some() && !running;
        let (label, label_col) = if connected && holding {
            self.ping_label()
        } else {
            (String::new(), p.muted)
        };
        let extra = self.ping_extra(ui, &label);
        let open = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("ping_open"), extra > 0.0, 0.22);
        let grown = snap(open * extra, ui.ctx().pixels_per_point());
        // How far the disc has come from idle to connected. The ring, the fill,
        // the mark and the pill all follow this one number, so a connect or a
        // disconnect is a short cross-fade instead of a swap in one frame. It is
        // driven by the phase, which is a state and not a measurement, so nothing
        // here animates a number a timer updates.
        // The whole state change is one number: 0 is the stopped look, 1 the
        // connected look. A running attempt counts as connected for the colour, so
        // the burst starts on the click rather than after the tunnel lands, and an
        // attempt that fails or is cancelled retargets the same values back from
        // wherever they are instead of starting again.
        let connecting = self.state.phase == Phase::Connecting;
        let burst_s = v2rayrust::design::disc::BURST_MS as f32 / 1000.0;
        let conn = ui.ctx().animate_bool_with_time(
            ui.id().with("fab_conn"),
            connected || connecting,
            burst_s,
        );
        // the numbers only exist on a live connection, and they fade with the
        // disc instead of appearing in one frame
        if conn > 0.01 {
            // the mark's growth is not passed on: the pill is on its own row,
            // and a ping landing must not move it
            self.traffic_pill(ui, area, conn);
        }
        // the centre and the radius are snapped to the device pixel grid first,
        // so the disc, the ring and the mark inside it all sit on whole physical
        // pixels at any display scale: a fractional centre is what makes a small
        // square look soft and off-centre
        let ppp = ui.ctx().pixels_per_point();
        let c = egui::pos2(
            snap(area.right() - 52.0, ppp),
            snap(area.bottom() - 52.0, ppp),
        );
        let rect = egui::Rect::from_center_size(c, egui::vec2(56.0, 56.0));
        let resp = ui.interact(rect, ui.id().with("fab"), egui::Sense::click());
        let hv = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("fab_hover"), resp.hovered(), 0.10);
        let pr = ui.ctx().animate_bool_with_time(
            ui.id().with("fab_press"),
            resp.is_pointer_button_down_on(),
            0.06,
        );
        let scale = 1.0 + 0.035 * hv - 0.07 * pr;
        // How far the current attempt has run. The ring draws itself once over the
        // burst and then stays whole: there is no second turn, and nothing here
        // reads a clock for as long as the attempt lasts.
        let attempt_id = ui.id().with("fab_attempt_at");
        if connecting {
            if ui
                .data(|d| d.get_temp::<std::time::Instant>(attempt_id))
                .is_none()
            {
                ui.data_mut(|d| d.insert_temp(attempt_id, std::time::Instant::now()));
            }
        } else {
            ui.data_mut(|d| d.remove::<std::time::Instant>(attempt_id));
        }
        let attempt = ui
            .data(|d| d.get_temp::<std::time::Instant>(attempt_id))
            .map(|t| (t.elapsed().as_secs_f32() / burst_s).clamp(0.0, 1.0));
        let f = v2rayrust::design::disc::frame(conn, attempt);
        // Motion only while something is actually moving. Once the burst is over
        // and the cross-fade has landed the disc asks for nothing at all, which is
        // what makes a settled circle cost zero frames.
        if v2rayrust::design::disc::moving(conn, attempt) {
            v2rayrust::wakes::want("disc", v2rayrust::wakes::Cadence::F16);
        }
        // the radius no longer moves: the settle used to grow the whole circle by
        // ten percent, which resized the ring, the mark and their snapped edges
        let r = snap(28.0 * scale, ppp);
        if connected {
            let disc_running = running
                && self
                    .st
                    .current()
                    .map(|s| self.ping_keys.iter().any(|k| *k == s.key()))
                    .unwrap_or(false);
            self.ping_button(ui, c, ppp, grown, open, &label, label_col, disc_running);
        }
        // The colour switches in one frame, at the midpoint, and only the mark
        // carries the transition. A ring that lerped pink to green would spend a
        // frame in olive, and olive is not a state this app has.
        let paint =
            v2rayrust::design::disc::ring_paint(conn, v2rayrust::design::disc::RingColour::Cut);
        let towards_connected = paint.to_a > 0.5;
        // The disc reads its colour from the palette's state roles, not from
        // whichever accent was free: a dead tunnel, connected, still becoming,
        // and stopped are four named things. In the dark and light themes those
        // roles hold the colours the disc has always used, so nothing moves
        // there. The midnight theme draws connected mint, which it cannot do
        // while connected borrows the error colour.
        let tone = if self.tunnel_bad.is_some() {
            p.state_bad
        } else if towards_connected && connected {
            p.state_up
        } else {
            p.state_working
        };
        draw_disc(
            ui.painter(),
            c,
            r,
            ppp,
            tone,
            towards_connected,
            f,
            &p,
            &mut Vec::new(),
        );
        let hint = match self.state.phase {
            Phase::Idle => tr("Connect").to_string(),
            Phase::Connecting => tr("Cancel connecting").to_string(),
            Phase::Connected => match &self.tunnel_bad {
                // Three lines, shaped one at a time: `trf` shapes the whole
                // string as a single run, which turns a tooltip into one long
                // line in Arabic. `trf_plain` fills the hole and leaves the
                // line breaks to the tooltip's own wrap.
                Some(e) => Self::tip(
                    ui,
                    &trf_plain(
                        "The tunnel is up, but nothing is getting through it.\n{}\n\nClick to disconnect.",
                        &[&v2rayrust::diag::plain(e)],
                    ),
                ),
                None => tr("Disconnect").to_string(),
            },
        };
        if resp.on_hover_text(hint).clicked() {
            self.row_hit = true;
            match self.state.phase {
                Phase::Idle => self.connect(),
                Phase::Connecting => self.cancel_connect(),
                Phase::Connected => {
                    self.state.attempts = 0;
                    self.state.reconnect_at = None;
                    self.disconnect(true);
                }
            }
        }
    }

    /// What the session has done, beside the disc: how long it has been up and
    /// what has come down it. Two numbers and no words, because the words are in
    /// the hover text and the pill is 44 px tall.
    pub(crate) fn traffic_pill(&self, ui: &mut egui::Ui, area: egui::Rect, fade: f32) {
        let p = self.pal;
        let h = 44.0;
        let cy = area.bottom() - 52.0;
        // The pill's right edge is fixed. The test mark above it is anchored at
        // the window's corner and grows to the left when an answer lands, and
        // this pill used to move by exactly what the mark gained - on a row of
        // its own, where there was nothing to make room for. A ping landing slid
        // the traffic box forty-odd pixels left and back again.
        let anchor = area.right() - 52.0 + 28.0;
        let right = v2rayrust::design::mark::pill_right(anchor, 0.0);
        let avail = right - (area.left() + 16.0);
        let vfont = FontId::monospace(px(12.5));
        let w = |t: &str| {
            ui.painter()
                .layout_no_wrap(t.to_string(), vfont.clone(), Color32::WHITE)
                .size()
                .x
        };
        // What the connection carried, down then up. The clock is gone: it says
        // nothing about the network and it is on screen elsewhere. The arrows are
        // two characters of the same monospace face the numbers are in, so the
        // pair reads without a word in either language.
        let down = format!("↓{}", v2rayrust::usage::fmt_short(self.shown_in as u64));
        let up = format!("↑{}", v2rayrust::usage::fmt_short(self.shown_out as u64));
        let (mut pad, mut gap) = (16.0, 18.0);
        let mut width = pad * 2.0 + w(&down) + gap + w(&up);
        if width > avail {
            pad = 12.0;
            gap = 12.0;
            width = pad * 2.0 + w(&down) + gap + w(&up);
        }
        if width > avail {
            return;
        }
        let rect = v2rayrust::design::mark::pill_rect(anchor, cy, h, width);
        let resp = ui.interact(rect, ui.id().with("traffic"), egui::Sense::hover());
        let hov = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("traffic_hover"), resp.hovered(), 0.12);
        ui.painter().rect_filled(
            rect,
            Rounding::same(h / 2.0),
            lerp_color(p.pill, p.pill_hi, hov).gamma_multiply(fade),
        );
        ui.painter().rect_stroke(
            rect,
            Rounding::same(h / 2.0),
            Stroke::new(1.0_f32, p.pill_border.gamma_multiply(fade)),
        );
        // the clock on the leading side, the total on the trailing one, so the
        // pair reads in the direction the window reads
        let (left, right_edge) = if Self::lead_right() {
            (rect.right() - pad, rect.left() + pad)
        } else {
            (rect.left() + pad, rect.right() - pad)
        };
        ui.painter().text(
            egui::pos2(left, cy),
            if Self::lead_right() { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER },
            &down,
            vfont.clone(),
            p.pill_fg.gamma_multiply(fade),
        );
        ui.painter().text(
            egui::pos2(right_edge, cy),
            if Self::lead_right() { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER },
            &up,
            vfont.clone(),
            p.pill_fg.gamma_multiply(fade),
        );
        resp.on_hover_text(trf(
            "Since this connection: {} up. Down {}.",
            &[
                &v2rayrust::usage::fmt_bytes(self.usage_out),
                &v2rayrust::usage::fmt_bytes(self.usage_in),
            ],
        ));
    }

    /// The words inside the test mark: nothing when it has no answer, the
    /// number while it measures, and the answer for the seconds it is held.
    pub(crate) fn ping_label(&self) -> (String, Color32) {
        let p = self.pal;
        let Some(srv) = self.st.current() else {
            return (String::new(), p.muted);
        };
        let key = srv.key();
        // the row this pass is measuring, if it is this one: the number it had
        // is gone from the map while it is being measured again
        let running = self.rx_ping.is_some() && self.ping_keys.iter().any(|k| *k == key);
        match (self.lat.get(&key), running) {
            (Some(Ok(d)), false) => (
                if d.ms < 1 {
                    tr("under 1 ms").to_string()
                } else {
                    trf("{} ms", &[&d.ms])
                },
                p.ok,
            ),
            (Some(Err(_)), false) => (tr("no answer").to_string(), p.warn),
            (_, true) => ("…".to_string(), p.muted),
            _ => (String::new(), p.muted),
        }
    }

    /// How much wider than its circle the mark has to be to hold `label`: the
    /// answer is written inside the control now, not in a card beside it, and a
    /// fixed width would either clip "no answer" or leave "…" in a barn.
    pub(crate) fn ping_extra(&self, ui: &egui::Ui, label: &str) -> f32 {
        if label.is_empty() {
            return 0.0;
        }
        let tw = ui
            .painter()
            .layout_no_wrap(
                label.to_string(),
                FontId::monospace(px(11.5)),
                Color32::WHITE,
            )
            .size()
            .x;
        tw + 26.0
    }

    /// The test, above the disc: one press one test, and the answer written in
    /// the mark itself. It is a circle with a gauge when it has nothing to say,
    /// and it stretches to the left into a rounded rectangle while it measures
    /// and while the answer is held - the right edge never moves, because that
    /// edge is the anchor it is placed from.
    pub(crate) fn ping_button(
        &mut self,
        ui: &mut egui::Ui,
        c: egui::Pos2,
        ppp: f32,
        grown: f32,
        open: f32,
        label: &str,
        col: Color32,
        running: bool,
    ) {
        let p = self.pal;
        let pc = egui::pos2(snap(c.x, ppp), snap(c.y - 68.0, ppp));
        let right = pc.x + 28.0;
        let w = 56.0 + grown;
        let resp = ui.interact(
            v2rayrust::design::mark::mark_rect(right, pc.y, grown),
            ui.id().with("pingfab"),
            egui::Sense::click(),
        );
        let hv = ui
            .ctx()
            .animate_bool_with_time(ui.id().with("ping_hover"), resp.hovered(), 0.10);
        let pr = ui.ctx().animate_bool_with_time(
            ui.id().with("ping_press"),
            resp.is_pointer_button_down_on(),
            0.06,
        );
        let scale = 1.0 + 0.035 * hv - 0.07 * pr;
        // the hover and press squeeze is taken around the mark, so the anchored
        // edge of the pill does not move when the pointer arrives
        let pad = snap(28.0 * (scale - 1.0), ppp);
        let round = Rounding::same(snap(28.0 + pad, ppp));
        let shape = egui::Rect::from_min_max(
            egui::pos2(right - w - pad, pc.y - 28.0 - pad),
            egui::pos2(right + pad, pc.y + 28.0 + pad),
        );
        let r = snap(28.0 * scale, ppp);
        // the shape's colour is the answer's own colour, so the mark and the
        // number inside it can never disagree
        let tone = if label.is_empty() { p.ok } else { col };
        ui.painter().rect_filled(shape, round, tint(p.ok, p.bg, 0.12));
        ui.painter()
            .rect_stroke(shape, round, Stroke::new(2.0_f32, tone));
        // the mark stays where the circle was: the pill grows away from it
        let mc = egui::pos2(right - 28.0, pc.y);
        if running {
            // the same turning arc the connect disc draws while it works
            let a = ui.ctx().input(|i| i.time) as f32 * 6.0;
            let pts: Vec<egui::Pos2> = (0..=24)
                .map(|k| {
                    let t = a + k as f32 / 24.0 * std::f32::consts::PI * 1.4;
                    egui::pos2(mc.x + (r - 1.0) * t.cos(), mc.y + (r - 1.0) * t.sin())
                })
                .collect();
            ui.painter()
                .add(egui::Shape::line(pts, Stroke::new(2.0_f32, p.ok)));
            if !self.hidden {
                v2rayrust::wakes::want("home:1253", v2rayrust::wakes::Cadence::from_ms(33));
            }
        } else {
            // A gauge, drawn rather than typed: the icon font that carried this
            // mark was dropped with the redesign, and a disc with the word
            // "Test" in it is not what this button was. The needle and the ring
            // are the same two strokes in every state, only their colour moves.
            // It was 7 px across inside a 56 px disc, which read as a smudge
            // rather than a gauge: he asked for it bigger, so the arc, the
            // needle and the stroke all grow together and the mark fills the
            // disc the way the play and the square do.
            // The gauge leaves as the shape opens: while the answer is on
            // screen the number is the only thing inside it, so the two are a
            // cross-fade rather than one drawn over the other. It goes a little
            // faster than the number arrives, so the middle of the animation is
            // never two half-drawn things on top of each other.
            let leaving = ((1.0 - open) / 0.45).clamp(0.0, 1.0);
            if leaving > 0.0 {
                let ink = tone.gamma_multiply(leaving);
                let rr = snap(10.5, ppp);
                let mut pts: Vec<egui::Pos2> = Vec::with_capacity(21);
                for k in 0..=20 {
                    let a = std::f32::consts::PI + (k as f32 / 20.0) * std::f32::consts::PI;
                    pts.push(egui::pos2(mc.x + rr * a.cos(), mc.y + rr * a.sin() * 0.9 + 3.0));
                }
                ui.painter()
                    .add(egui::Shape::line(pts, Stroke::new(2.2_f32, ink)));
                ui.painter().line_segment(
                    [
                        egui::pos2(mc.x, mc.y + 3.0),
                        egui::pos2(mc.x + rr * 0.66, mc.y + 3.0 - rr * 0.66),
                    ],
                    Stroke::new(2.2_f32, ink),
                );
            }
        }
        // The answer is written inside the shape, in the room it opened for it,
        // and it fades in with the opening so the two do not arrive separately.
        // A number in a card beside the control was the old shape; this one is
        // one control that says what it measured.
        let fade = ((open - 0.45) / 0.55).clamp(0.0, 1.0);
        if !label.is_empty() && fade > 0.0 {
            // the whole shape, because the gauge has left it: the number is the
            // only thing inside and it belongs in the middle of what it is in
            let room = egui::Rect::from_min_max(
                egui::pos2(shape.left() + 6.0, shape.top()),
                egui::pos2(shape.right() - 6.0, shape.bottom()),
            );
            ui.painter().text(
                room.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::monospace(px(11.5)),
                col.gamma_multiply(fade),
            );
        }
        let hint = if running {
            tr("Testing the tunnel…").to_string()
        } else {
            let failed = self
                .st
                .current()
                .and_then(|s| self.lat.get(&s.key()).cloned())
                .map(|r| r.is_err())
                .unwrap_or(false);
            if failed {
                tr("No answer inside the timeout. Press to test again.").to_string()
            } else {
                tr("Measures the round trip to the selected server.").to_string()
            }
        };
        if resp.on_hover_text(hint).clicked() {
            self.row_hit = true;
            self.ping_one(self.st.selected);
            // this one is the disc's own test, so the disc is the thing that
            // shows it is measuring
            self.ping_disc = true;
        }
    }

    /// The picked servers, in the order the list shows them.
    pub(crate) fn selected_servers_in_order(&self) -> Vec<v2rayrust::link::Server> {
        let flat: Vec<usize> = self
            .list_order()
            .iter()
            .flat_map(|(_, v)| v.iter().copied())
            .collect();
        let picked = self.sel.picked_rows();
        let mut rows: Vec<usize> = flat
            .into_iter()
            .filter(|i| picked.contains(i))
            .collect();
        // a row the drawn order does not know about (filtered out by a search,
        // or added since) still gets shared, after the ones that do
        for i in picked {
            if !rows.contains(&i) {
                rows.push(i);
            }
        }
        rows.iter()
            .filter_map(|i| self.st.servers.get(*i).cloned())
            .collect()
    }

    /// Every picked server's link on the clipboard, one per line, in one paste.
    pub(crate) fn share_selected(&mut self, locked: bool) {
        self.st.share_locked = locked;
        self.save();
        let picked = self.selected_servers_in_order();
        let (servers, hidden): (Vec<_>, Vec<_>) = picked.into_iter().partition(|s| !s.locked);
        if !hidden.is_empty() {
            // the locked link is the address: copying it would hand over the
            // very thing the lock hides
            self.log(format!(
                "warning: {} locked server(s) were left out of the share: the locked link is the address.",
                hidden.len()
            ));
        }
        let (text, skipped) = v2rayrust::share::links(&servers);
        let copied = servers.len().saturating_sub(skipped);
        if copied == 0 {
            self.log(
                "warning: none of the picked servers could be written as a link, so nothing was copied.",
            );
            return;
        }
        let text = if locked {
            // one locked link per line: each carries its own key, and the
            // recipient's app reads it exactly where it reads a link
            let mut out: Vec<String> = Vec::new();
            let mut failed = 0usize;
            for s in &servers {
                match v2rayrust::link::to_link(s).and_then(|l| v2rayrust::locked::wrap(&l)) {
                    Ok(w) => out.push(w),
                    Err(_) => failed += 1,
                }
            }
            if failed > 0 {
                self.log(format!(
                    "warning: {failed} of the picked servers could not be locked and were left out."
                ));
            }
            out.join("\n")
        } else {
            text
        };
        self.copy_link_text(text);
        self.share_copied = Some((copied, std::time::Instant::now()));
        self.log(format!(
            "Copied {copied} server link(s) to the clipboard, one per line."
        ));
        // Said once, here, because it is the same for one link and for five:
        // the clipboard now holds something that is a credential, and the
        // sentence is the only place the user hears it.
        self.log(v2rayrust::lang::tr_any(
            "The link is on the clipboard. It carries this server's credentials, so paste it where you mean to and clear the clipboard afterwards.",
        ));
        if skipped > 0 {
            self.log(format!(
                "warning: {skipped} of the picked servers could not be written as a link and were left out."
            ));
        }
    }

    pub(crate) fn copy_link(&mut self) {
        let Some(srv) = self.st.current().cloned() else {
            return;
        };
        match v2rayrust::link::to_link(&srv) {
            Ok(link) => {
                self.copy_link_text(link);
                self.log("Server copied to the clipboard as a link.");
                self.log(v2rayrust::lang::tr_any(
                    "The link is on the clipboard. It carries this server's credentials, so paste it where you mean to and clear the clipboard afterwards.",
                ));
            }
            Err(e) => {
                self.log(format!("warning: {e}"));
            }
        }
    }

    /// The fastest number on the list right now, which is what the colour is
    /// judged against: the useful question is which server to pick, not whether
    /// the whole line is slow today.
    /// One download through the tunnel, on the selected server. It needs the
    /// core's HTTP port, so it only runs while a session is up.
    pub(crate) fn best_ping(&self) -> Option<f32> {
        self.st
            .servers
            .iter()
            .filter_map(|s| self.lat.get(&s.key()))
            .filter_map(|r| r.as_ref().ok().map(|d| d.ms as f32))
            .fold(None, |acc: Option<f32>, ms| {
                Some(acc.map_or(ms, |a: f32| a.min(ms)))
            })
    }

    /// Time each server the way the core does it: a real request through that
    /// server's own outbound, timed by the core. One number per server, and a
    /// server that cannot carry the request says so instead of borrowing the
    /// speed of whatever answers its address.
    pub(crate) fn ping_many(&mut self, rows: Vec<usize>) {
        if self.rx_ping.is_some() || rows.is_empty() {
            return;
        }
        let rows: Vec<usize> = rows
            .into_iter()
            .filter(|i| *i < self.st.servers.len())
            .collect();
        if rows.is_empty() {
            return;
        }
        // Every row in the pass loses its number before the pass starts, so a
        // number on the screen always belongs to this run and never to the one
        // before it.
        let measured: Vec<usize> = rows.clone();
        self.ping_keys = measured
            .iter()
            .filter_map(|i| self.st.servers.get(*i).map(|s| s.key()))
            .collect();
        for k in &self.ping_keys {
            self.lat.remove(k);
        }
        let (tx, rx) = channel();
        self.rx_ping = Some(rx);
        self.ping_left = measured.len();
        // the offer belongs to the pass that produced it
        self.ping_offer = false;
        self.ping_since = Some(Instant::now());
        // the deadline for this pass, from the size of the list it is timing
        self.ping_cap = Some(v2rayrust::delay::pass_deadline(measured.len()));
        // a pass that started from a button is not the disc's own test, so the
        // disc does not turn into a spinner because of it
        self.ping_disc = false;

        // With a tunnel up, the core that is already running times every row:
        // each server is one of its own outbounds, so it dials each server
        // directly and no test traffic leaves through the tunnel. A second
        // test core would have its dials captured by the tunnel, and its
        // numbers would be the tunnel's, which is why this used to give up and
        // time the connected server alone.
        if matches!(self.state.phase, Phase::Connected | Phase::Connecting) {
            if self.stat_port == 0 || self.stat_secret.is_empty() {
                let why = "the running core has no stats endpoint, so it cannot be asked";
                let keys = self.ping_keys.clone();
                for k in keys {
                    self.lat.insert(k, Err(why.to_string()));
                }
                self.log(format!("warning: {why}."));
                self.ping_left = 0;
                self.rx_ping = None;
                self.ping_since = None;
                return;
            }
            let port = self.stat_port;
            let secret = self.stat_secret.clone();
            let sel = self.st.selected;
            // Sixteen at a time, and the next one starts as soon as a slot
            // frees. Every probe is a handshake from his own address, so a list
            // of forty started at once is forty handshakes in the same second -
            // which is how a subscription starts answering by resetting him.
            let mut targets: Vec<(usize, String, String)> = Vec::new();
            for i in measured.iter().copied() {
                let Some(srv) = self.st.servers.get(i) else {
                    continue;
                };
                targets.push((
                    i,
                    format!("{}:{}", srv.shown_address(), srv.port),
                    v2rayrust::delay::tag_while_connected(i, sel),
                ));
            }
            let asked = targets.len();
            self.ping_left = asked;
            if asked == 0 {
                self.rx_ping = None;
                self.ping_since = None;
                return;
            }
            std::thread::spawn(move || {
                let mut next = 0usize;
                let mut running: Vec<std::thread::JoinHandle<()>> = Vec::new();
                while next < targets.len() || !running.is_empty() {
                    while running.len() < v2rayrust::delay::PING_IN_FLIGHT
                        && next < targets.len()
                    {
                        let (i, target, tag) = targets[next].clone();
                        next += 1;
                        let tx = tx.clone();
                        let secret = secret.clone();
                        running.push(std::thread::spawn(move || {
                            let r = v2rayrust::delay::query(
                                port,
                                &secret,
                                &tag,
                                v2rayrust::delay::TEST_TIMEOUT_MS,
                            )
                            .map(|ms| v2rayrust::delay::Delay { ms, target });
                            let _ = tx.send((i, r));
                        }));
                    }
                    // the oldest probe is the one nearest its timeout, so it is
                    // the one whose slot frees next
                    if !running.is_empty() {
                        let h = running.remove(0);
                        let _ = h.join();
                    }
                }
            });
            self.log(format!(
                "Timing {asked} server(s) through the running core, {} at a time.",
                v2rayrust::delay::PING_IN_FLIGHT
            ));
            return;
        }

        let Some(core) = self.core_path.clone() else {
            let keys = self.ping_keys.clone();
            for k in keys {
                self.lat.insert(
                    k,
                    Err("sing-box.exe is missing, so nothing can be timed".into()),
                );
            }
            self.ping_left = 0;
            self.rx_ping = None;
            self.ping_since = None;
            return;
        };
        let servers = self.st.servers.clone();
        let rows2 = rows.clone();
        self.log(format!(
            "Timing {} server(s) with the core's own delay test.",
            rows.len()
        ));
        std::thread::spawn(move || {
            run_delay_core(&core, &servers, &rows2, tx);
        });
    }

    pub(crate) fn ping_all(&mut self) {
        self.ping_many((0..self.st.servers.len()).collect());
    }

    pub(crate) fn ping_one(&mut self, idx: usize) {
        self.ping_many(vec![idx]);
    }

    /// The drop of a server-row drag: where the row would land while it is in
    /// the air, and what the list becomes when it is let go.
    ///
    /// The rows come from `row_rects`, which the list filled as it drew, so the
    /// answer is where the rows really are rather than a row height that could
    /// drift away from the drawing. The insertion point is the row's own middle:
    /// the top half of a row means "before this one", the bottom half "after".
    pub(crate) fn finish_server_drag(&mut self, ui: &egui::Ui) {
        self.drag_target = None;
        let Some(from) = self.drag_srv else {
            return;
        };
        let pointer = ui.ctx().input(|i| i.pointer.interact_pos());
        let released = ui.ctx().input(|i| i.pointer.any_released());
        let mut rows = self.row_rects.clone();
        rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        let mut target: Option<usize> = None;
        if let Some(pos) = pointer {
            // past either end of the list is the first gap or the last one
            if let Some((_, first)) = rows.first() {
                if pos.y < first.top() {
                    target = Some(0);
                }
            }
            if let Some((_, last)) = rows.last() {
                if pos.y > last.bottom() {
                    target = Some(rows.len());
                }
            }
            if target.is_none() {
                for (n, (_, r)) in rows.iter().enumerate() {
                    if pos.y >= r.top() && pos.y <= r.bottom() {
                        target = Some(if pos.y > r.center().y { n + 1 } else { n });
                        break;
                    }
                }
            }
        }
        self.drag_target = target;
        // the line the row would land on, so the drop is visible before it
        // happens
        if let Some(t) = target {
            let y = match rows.get(t) {
                Some((_, r)) => r.top(),
                None => rows.last().map(|(_, r)| r.bottom()).unwrap_or(0.0),
            };
            if let Some((_, first)) = rows.first() {
                ui.painter().line_segment(
                    [
                        egui::pos2(first.left() + 6.0, y),
                        egui::pos2(first.right() - 6.0, y),
                    ],
                    egui::Stroke::new(2.0_f32, self.pal.accent),
                );
            }
        }
        if released {
            if let Some(t) = target {
                self.move_server_row(from, t);
            }
            self.drag_srv = None;
            self.drag_target = None;
        } else {
            // the line has to follow the pointer, so the drag owns the frames
            v2rayrust::wakes::request_now_if(self.drag_srv.is_some(), "drag");
            ui.ctx().request_repaint();
        }
    }

    /// Put the dragged row where it was dropped, and keep it there.
    ///
    /// The list on screen is the list that gets reordered: the drawn order is
    /// read, the row is moved in it, and the servers are stored in that order.
    /// The order becomes "Yours" in the same breath, because that is the only
    /// order in which the stored order is the drawn one - otherwise the next
    /// frame would sort the row straight back.
    pub(crate) fn move_server_row(&mut self, from: usize, to: usize) {
        // a search is a filter over the list, not the list itself: a drop into
        // a filtered view has no place in the stored order, so the drag is only
        // live while every row is on screen
        if !self.search.trim().is_empty() || self.st.servers.len() < 2 {
            return;
        }
        let flat: Vec<usize> = self
            .list_order()
            .iter()
            .flat_map(|(_, v)| v.iter().copied())
            .collect();
        if flat.len() != self.st.servers.len() {
            return;
        }
        let Some(from_pos) = flat.iter().position(|i| *i == from) else {
            return;
        };
        let moved = v2rayrust::design::servers::moved(&flat, from_pos, to);
        if moved == flat {
            return;
        }
        let old = std::mem::take(&mut self.st.servers);
        let selected = old.get(self.st.selected).map(|s| s.key());
        self.st.servers = moved.iter().filter_map(|i| old.get(*i).cloned()).collect();
        // the tunnel's row is the same server at a different index now
        if let Some(k) = selected {
            if let Some(p) = self.st.servers.iter().position(|s| s.key() == k) {
                self.st.selected = p;
            }
        }
        self.sort_by = v2rayrust::design::servers::SortBy::Manual;
        self.st.list_sort = "manual".to_string();
        self.save();
    }
}

use egui::Rect;

/// One server row as it is drawn, with nothing in it the drawing would have to
/// ask the app for: the three lines, the latency reading as text and ink, and
/// the three flags the palette turns into a colour.
pub(crate) struct ServerRowView<'a> {
    pub name: &'a str,
    pub addr: &'a str,
    pub proto: &'a str,
    /// The certificate mark, when this server's certificate is not accepted.
    /// Drawn beside the transport, before a connection: the state is visible in
    /// the list, not only on the card once he is already connected.
    pub cert: Option<&'a str>,
    /// The latency reading, if this row has one, and the ink it is drawn in.
    pub latency: Option<(&'a str, Color32)>,
    pub picked: bool,
    pub live: bool,
    pub locked: bool,
    pub lift: f32,
}

/// Where the pieces of a row sit inside the rectangle it was given. Pure
/// arithmetic, so a test can check a row's parts without a window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RowGeom {
    pub card: Rect,
    pub ping: Rect,
    pub icons: [Rect; 3],
}

impl RowGeom {
    pub(crate) fn of(rect: Rect) -> Self {
        // text stops before the latency readout, so a narrow window trims it
        // with an ellipsis instead of running it under the icons
        let bx = rect.right() - 16.0 - 3.0 * 30.0;
        let mut icons = [Rect::ZERO; 3];
        for (k, slot) in icons.iter_mut().enumerate() {
            *slot = Rect::from_min_size(
                egui::pos2(bx + k as f32 * 30.0, rect.center().y - 15.0),
                egui::vec2(30.0, 30.0),
            );
        }
        Self {
            card: rect,
            ping: Rect::from_min_size(
                egui::pos2(bx - 84.0, rect.center().y - 12.0),
                egui::vec2(78.0, 24.0),
            ),
            icons,
        }
    }
}

/// Paint one row: the card, the state bar, the three lines, the latency reading
/// and the three action glyphs. The caller allocates the rectangle, decides the
/// flags and wires every click - so the list and the Colours window's Servers
/// preview draw the same row from the same code, and a change here lands in
/// both or in neither.
pub(crate) fn draw_server_row(
    ui: &mut egui::Ui,
    p: &Pal,
    r: &ServerRowView,
    g: &RowGeom,
    icon_hover: [bool; 3],
    // which colour role each piece below was painted with, and where: the
    // colour editor marks those rects, so the mark is the drawing and cannot
    // drift from it
    spots: &mut Vec<(&'static str, egui::Rect)>,
) {
    let rect = g.card;
    // the card rises 2 px and warms slightly as it comes up
    let rr = rect.translate(egui::vec2(0.0, -2.0 * r.lift));
    let fill = if r.locked {
        p.card
    } else if r.picked {
        p.sel_fill
    } else if r.live {
        tint(p.accent, p.card, if p.light { 0.06 } else { 0.09 })
    } else {
        lerp_color(p.card, p.card_hi, r.lift)
    };
    ui.painter().rect(
        rr,
        Rounding::same(10.0),
        fill,
        Stroke::new(
            if r.picked { 1.5_f32 } else { 1.0_f32 },
            if r.picked {
                p.sel_border
            } else if r.live {
                tint(p.accent, p.border, 0.55)
            } else {
                p.border
            },
        ),
    );
    // the fill and the edge, recorded as the roles they were made from
    if r.locked {
        spots.push((v2rayrust::preview::role::CARD, rr));
    } else if r.picked {
        spots.push((v2rayrust::preview::role::SEL_FILL, rr));
    } else if r.live {
        spots.push((v2rayrust::preview::role::CARD, rr));
        spots.push((v2rayrust::preview::role::ACCENT, rr));
    } else {
        spots.push((v2rayrust::preview::role::CARD, rr));
        spots.push((v2rayrust::preview::role::CARD_HI, rr));
    }
    spots.push((
        if r.picked {
            v2rayrust::preview::role::SEL_BORDER
        } else if r.live {
            v2rayrust::preview::role::ACCENT
        } else {
            v2rayrust::preview::role::BORDER
        },
        rr,
    ));
    // one bar, and its colour is the state: the tunnel's row is the accent,
    // a picked row is the mauve
    if r.live || r.picked {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(rr.left() + 6.0, rr.center().y - 13.0),
                egui::vec2(3.0, 26.0),
            ),
            Rounding::same(2.0),
            if r.live { p.accent } else { p.sel_bar },
        );
        spots.push((
            if r.live {
                v2rayrust::preview::role::ACCENT
            } else {
                v2rayrust::preview::role::SEL_BAR
            },
            egui::Rect::from_min_size(
                egui::pos2(rr.left() + 6.0, rr.center().y - 13.0),
                egui::vec2(3.0, 26.0),
            ),
        ));
    }
    let tx = rr.left() + 18.0;
    let tmax = (g.icons[0].left() - 92.0) - tx;
    // a dimmed row is read, not guessed at: the palette defines the ink
    let dim = |c: Color32| if r.locked { p.dim_text } else { c };
    let ink = if r.locked {
        v2rayrust::preview::role::DIM_TEXT
    } else {
        v2rayrust::preview::role::TEXT
    };
    spots.push((ink, egui::Rect::from_min_size(egui::pos2(tx, rr.top() + 12.0), egui::vec2(tmax.max(20.0), 34.0))));
    spots.push((
        if r.locked {
            v2rayrust::preview::role::DIM_TEXT
        } else {
            v2rayrust::preview::role::ACCENT
        },
        egui::Rect::from_min_size(egui::pos2(tx, rr.top() + 50.0), egui::vec2(tmax.max(20.0), 12.0)),
    ));
    ui.painter().text(
        egui::pos2(tx, rr.top() + 20.0),
        Align2::LEFT_CENTER,
        fit(ui, r.name, FontId::proportional(px(13.5)), tmax),
        FontId::proportional(px(13.5)),
        dim(p.text),
    );
    ui.painter().text(
        egui::pos2(tx, rr.top() + 40.0),
        Align2::LEFT_CENTER,
        fit(ui, r.addr, FontId::monospace(px(12.5)), tmax),
        FontId::monospace(px(12.5)),
        dim(p.text),
    );
    let proto_w = ui
        .painter()
        .layout_no_wrap(
            r.proto.to_string(),
            FontId::proportional(px(10.5)),
            dim(p.accent),
        )
        .size()
        .x;
    ui.painter().text(
        egui::pos2(tx, rr.top() + 56.0),
        Align2::LEFT_CENTER,
        fit(ui, r.proto, FontId::proportional(px(10.5)), tmax),
        FontId::proportional(px(10.5)),
        dim(p.accent),
    );
    if let Some(mark) = r.cert {
        ui.painter().text(
            egui::pos2(tx + proto_w + 8.0, rr.top() + 56.0),
            Align2::LEFT_CENTER,
            v2rayrust::lang::tr_any_shaped(mark),
            FontId::proportional(px(10.5)),
            p.warn,
        );
    }
    if let Some((text, ink)) = r.latency {
        if !text.is_empty() {
            let role = if ink == p.ping_good {
                v2rayrust::preview::role::PING_GOOD
            } else if ink == p.ping_fair {
                v2rayrust::preview::role::PING_FAIR
            } else if ink == p.err {
                v2rayrust::preview::role::ERR
            } else if ink == p.warn {
                v2rayrust::preview::role::WARN
            } else {
                v2rayrust::preview::role::TEXT
            };
            spots.push((role, g.ping));
            ui.painter().text(
                egui::pos2(g.ping.right() - 4.0, g.ping.center().y),
                Align2::RIGHT_CENTER,
                text,
                FontId::monospace(px(11.0)),
                if r.locked { ink.gamma_multiply(0.75) } else { ink },
            );
        }
    }
    for (k, slot) in g.icons.iter().enumerate() {
        let hovered = icon_hover[k] && !r.locked;
        if hovered {
            ui.painter()
                .rect_filled(slot.shrink(3.0), Rounding::same(6.0), p.card);
        }
        let col = if r.locked {
            p.dim_icon
        } else if hovered {
            p.text
        } else {
            p.muted
        };
        spots.push((
            if r.locked {
                v2rayrust::preview::role::DIM_ICON
            } else if hovered {
                v2rayrust::preview::role::TEXT
            } else {
                v2rayrust::preview::role::MUTED
            },
            *slot,
        ));
        draw_glyph(ui.painter(), *slot, k as u8, col);
    }
}

/// The disc's appearance: the theme's bloom behind it, its fill, its ring and
/// the mark in the middle, as a function of the state it is in and the frame the
/// animation has reached.
///
/// It takes values rather than the window so the Colours window's Home preview
/// can draw the same disc over fixture state. That is the whole point of the
/// preview: the thing he colours has to be the thing he sees, and a drawing of a
/// disc answers his question with the wrong answer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_disc(
    d: &egui::Painter,
    c: egui::Pos2,
    r: f32,
    ppp: f32,
    tone: Color32,
    towards_connected: bool,
    f: v2rayrust::design::disc::Frame,
    p: &Pal,
    spots: &mut Vec<(&'static str, egui::Rect)>,
) {
    let disc_rect = egui::Rect::from_center_size(c, egui::vec2(r * 2.0, r * 2.0));
    // the tone is one of the palette's four state roles; which one is the
    // caller's decision, and this is where it gets recorded
    let tone_role = if tone == p.state_bad {
        v2rayrust::preview::role::STATE_BAD
    } else if tone == p.state_up {
        v2rayrust::preview::role::STATE_UP
    } else {
        v2rayrust::preview::role::STATE_WORKING
    };
    // The theme's bloom, if it has one: a few soft rings behind the disc in the
    // bloom colour, so a theme with a glow gets it without a second drawing
    // path. The other three themes set their bloom to their own card colour,
    // which draws nothing visible.
    if p.bloom != p.card {
        for (k, a) in [(1.25_f32, 0.10_f32), (1.16, 0.16), (1.07, 0.24)] {
            d.circle_filled(c, r * k, p.bloom.gamma_multiply(a));
        }
        spots.push((
            v2rayrust::preview::role::BLOOM,
            egui::Rect::from_center_size(c, egui::vec2(r * 2.5, r * 2.5)),
        ));
    }
    let fill = if towards_connected {
        tint(tone, p.bg, 0.12)
    } else {
        p.overlay0
    };
    d.circle_filled(c, r, fill);
    spots.push((tone_role, disc_rect));
    if !towards_connected {
        spots.push((v2rayrust::preview::role::OVERLAY0, disc_rect));
    }
    let ring_col = if towards_connected { tone } else { p.state_down };
    spots.push((
        if towards_connected {
            tone_role
        } else {
            v2rayrust::preview::role::STATE_DOWN
        },
        disc_rect,
    ));
    if f.ring >= 0.999 {
        d.circle_stroke(c, r - 1.0, Stroke::new(2.0_f32, ring_col));
    } else if f.ring > 0.001 {
        // the ring draws itself once, clockwise from the top, and that is the
        // whole of the burst
        const STEPS: usize = 48;
        let sweep = f.ring * std::f32::consts::TAU;
        let start = -std::f32::consts::FRAC_PI_2;
        let mut pts: Vec<egui::Pos2> = Vec::with_capacity(STEPS + 1);
        for k in 0..=STEPS {
            let a = start + sweep * (k as f32 / STEPS as f32);
            pts.push(egui::pos2(
                c.x + (r - 1.0) * a.cos(),
                c.y + (r - 1.0) * a.sin(),
            ));
        }
        d.add(egui::Shape::line(pts, Stroke::new(2.0_f32, ring_col)));
    }
    // the stopped mark: a triangle, leaving before the square arrives
    if f.triangle() > 0.01 {
        let tri = vec![
            egui::pos2(snap(c.x - 4.6, ppp), snap(c.y - 8.6, ppp)),
            egui::pos2(snap(c.x + 10.2, ppp), snap(c.y, ppp)),
            egui::pos2(snap(c.x - 4.6, ppp), snap(c.y + 8.6, ppp)),
        ];
        d.add(egui::Shape::convex_polygon(
            tri,
            p.state_down.gamma_multiply(f.triangle()),
            Stroke::NONE,
        ));
        spots.push((
            v2rayrust::preview::role::STATE_DOWN,
            egui::Rect::from_center_size(c, egui::vec2(16.0, 18.0)),
        ));
    }
    // the connected mark: a square, drawn as an outline while the attempt is
    // still running, so "becoming" never reads as "already there"
    if f.square() > 0.01 {
        let rounding = Rounding::same(snap(2.0, ppp));
        if f.hollow > 0.5 {
            let side = snap(11.0, ppp);
            d.rect_stroke(
                egui::Rect::from_center_size(c, egui::vec2(side, side)),
                rounding,
                Stroke::new(2.0_f32, tone.gamma_multiply(f.square())),
            );
        } else {
            let side = snap(14.0, ppp);
            d.rect_filled(
                egui::Rect::from_center_size(c, egui::vec2(side, side)),
                rounding,
                tone.gamma_multiply(f.square()),
            );
        }
        spots.push((tone_role, egui::Rect::from_center_size(c, egui::vec2(16.0, 16.0))));
    }
}
