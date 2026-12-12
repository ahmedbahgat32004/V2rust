//! The Home page: the server list, its cards, the latency buttons and the multi-select actions.

use crate::*;
use super::*;
use crate::session::run_delay_core;
use eframe::egui;
use egui::{Align2, Color32, FontId, RichText, Rounding, Stroke};
use std::sync::mpsc::channel;
use std::time::Instant;
#[cfg(not(feature = "design"))]
use std::time::Duration;
#[cfg(not(feature = "design"))]
use v2rayrust::diag;
use v2rayrust::netfix;
use v2rayrust::theme::tint;
use v2rayrust::vpn;
#[cfg(not(feature = "design"))]
use v2rayrust::vpn::Mode;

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

    /// The rows a batch delete would remove: the live row is left out while a
    /// tunnel is up, so a batch delete can never pull the floor out.
    pub(crate) fn ms_delete_list(&self) -> Vec<usize> {
        let live = if self.phase == Phase::Idle {
            None
        } else {
            Some(self.st.selected)
        };
        self.sel.delete_list(self.st.servers.len(), live)
    }

    /// Where the toggle knob is drawn, 0 = dark end, 1 = light end.

    pub(crate) fn draw_home(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let area = ui.max_rect();
        // The design package leads with the risk strip: the one place a user can
        // see that a protection is switched on but not in place. Its height is
        // taken out of the list below, because the connect disc is anchored to
        // the bottom of the page and the list must not grow under it.
        #[cfg(feature = "design")]
        let strip_h = {
            let before = ui.available_height();
            if let Some(a) = self.draw_risk_strip(ui) {
                self.strip_action(a);
            }
            ui.add_space(6.0);
            if let Some(a) = self.draw_status_card(ui) {
                self.card_action(a);
            }
            ui.add_space(6.0);
            self.draw_kpi_row(ui);
            ui.add_space(6.0);
            self.draw_home_sub_card(ui);
            ui.add_space(8.0);
            before - ui.available_height()
        };
        #[cfg(not(feature = "design"))]
        let strip_h = 0.0;
        if let Some(text) = self.notice.clone() {
            let w = ui.available_width();
            let frame = egui::Frame::none()
                .fill(p.card)
                .stroke(Stroke::new(1.0_f32, p.warn))
                .rounding(Rounding::same(9.0))
                .inner_margin(egui::Margin::symmetric(14.0, 10.0));
            frame.show(ui, |ui| {
                ui.set_width(w - 28.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("\u{26a0}")
                            .size(13.0)
                            .color(p.warn),
                    );
                    ui.add_space(4.0);
                    let close_w = 22.0;
                    let tw = (w - 28.0 - 40.0 - close_w).max(120.0);
                    ui.allocate_ui(egui::vec2(tw, 0.0), |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(v2rayrust::arabic::shape(&text).as_ref())
                                    .size(11.5)
                                    .color(p.alert_text()),
                            )
                            .wrap(),
                        );
                    });
                    ui.with_layout(Self::trailing_layout(), |ui| {
                        if !self.st.bad_servers.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Remove it")
                                            .size(11.0)
                                            .color(p.on_accent),
                                    )
                                    .fill(p.accent)
                                    .rounding(Rounding::same(6.0))
                                    .min_size(egui::vec2(0.0, 24.0)),
                                )
                                .on_hover_text(
                                    "Drop the servers this build could not read. The file from before this build is kept as a backup.",
                                )
                                .clicked()
                        {
                            self.forget_unreadable_servers();
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("\u{00d7}").size(13.0).color(p.muted),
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
        ui.horizontal(|ui| {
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
                ui.label(RichText::new(text).size(10.5).color(p.muted));
                ui.add_space(6.0);
            }
            ui.label(
                RichText::new(if self.st.servers.len() == 1 {
                    "1 server".to_string()
                } else {
                    format!("{} servers", self.st.servers.len())
                })
                    .size(11.5)
                    .color(p.muted),
            );
            ui.with_layout(Self::trailing_layout(), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Subscription").size(11.5).color(p.text))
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
                        egui::Button::new(RichText::new("+  Add").size(11.5).color(p.text))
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
                    "Measuring…"
                } else {
                    "Ping all"
                };
                if ui
                    .add(
                        egui::Button::new(RichText::new(label).size(11.5).color(p.text))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .on_hover_text(
                        "The core makes a real request through each server and times it. A server that cannot carry the request says failed instead of showing a number.",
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
        if self.phase == Phase::Idle {
            if let Some(e) = self.last_error.clone() {
                egui::Frame::none()
                    .fill(tint(p.err, p.card, if p.light { 0.08 } else { 0.14 }))
                    .rounding(Rounding::same(9.0))
                    .stroke(Stroke::new(1.0_f32, tint(p.err, p.border, 0.5)))
                    .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(e.clone()).size(12.0).color(p.text),
                                );
                                if self.config_error {
                                    ui.label(
                                        RichText::new(
                                            "The core refused this config. Retrying it unchanged cannot work.",
                                        )
                                        .size(10.5)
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
                                                RichText::new("Retry")
                                                    .size(11.5)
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
                                        self.attempts = 0;
                                        self.connect();
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Dismiss")
                                                    .size(11.5)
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
                                                    RichText::new("Repair network")
                                                        .size(11.5)
                                                        .color(p.text),
                                                )
                                                .fill(p.card_hi)
                                                .rounding(Rounding::same(7.0))
                                                .min_size(egui::vec2(0.0, 26.0)),
                                            )
                                            .on_hover_text(
                                                "Asks Windows for administrator rights once, then removes the leftover V2RayRust tunnel adapter, its routes and its DNS settings.",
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
        let bar_h = if sel_n >= 2 { 42.0 } else { 0.0 };
        if sel_n >= 2 {
            let doomed = self.ms_delete_list().len();
            let held = sel_n - doomed;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{sel_n} selected"))
                        .size(12.0)
                        .strong()
                        .color(p.mauve),
                );
                ui.add_space(4.0);
                if held > 0 {
                    ui.label(
                        RichText::new("the live row stays")
                            .size(11.0)
                            .color(p.muted),
                    )
                    .on_hover_text(
                        "The server the tunnel is using cannot be deleted while it is connected. Disconnect first to remove it.",
                    );
                }
                ui.add_space(8.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Delete selected").size(11.5).color(p.on_accent),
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
                #[cfg(feature = "design")]
                if ui
                    .add(
                        egui::Button::new(RichText::new("Move to top").size(11.5).color(p.text))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .on_hover_text(
                        "Put the selected servers at the top of the list, in the order they are in now.",
                    )
                    .clicked()
                {
                    self.row_hit = true;
                    self.move_selected_to_top();
                }
                ui.add_space(6.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new("Clear").size(11.5).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                    )
                    .clicked()
                {
                    self.row_hit = true;
                    self.ms_clear();
                }
            });
            ui.add_space(4.0);
        }
        // the design package puts the search box and the sort control above the
        // list, and takes their height out of the list's room
        #[cfg(feature = "design")]
        let bar_extra = {
            let before = ui.available_height();
            self.draw_list_bar(ui);
            before - ui.available_height()
        };
        #[cfg(not(feature = "design"))]
        let bar_extra = 0.0;
        #[cfg(feature = "design")]
        let footer_h = 56.0;
        #[cfg(not(feature = "design"))]
        let footer_h = 0.0;
        let list_h = (area.height() - 40.0 - bar_h - strip_h - bar_extra - footer_h).max(80.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(list_h)
            .show(ui, |ui| {
                if self.st.servers.is_empty() {
                    ui.add_space(30.0);
                    ui.label(
                        RichText::new("No servers yet. Press + Add and paste a link.")
                            .size(12.5)
                            .color(p.muted),
                    );
                }
                #[cfg(feature = "design")]
                let order = self.list_order();
                #[cfg(not(feature = "design"))]
                let order: Vec<(Option<String>, Vec<usize>)> =
                    vec![(None, (0..self.st.servers.len()).collect())];
                if self.st.servers.is_empty() {
                    // already said above; the order is empty either way
                }
                for (head, idxs) in &order {
                    #[cfg(feature = "design")]
                    if let Some(h) = head {
                        if !idxs.is_empty() {
                            ui.label(RichText::new(h).size(9.5).color(p.muted));
                            ui.add_space(2.0);
                        }
                    }
                    #[cfg(not(feature = "design"))]
                    let _ = head;
                    for i in idxs.iter().copied() {
                    let (name, addr, proto) = {
                        let s = &self.st.servers[i];
                        (
                            s.name.clone(),
                            format!("{}:{}", s.address, s.port),
                            s.protocol_line(),
                        )
                    };
                    self.server_card(ui, i, &name, &addr, &proto);
                    ui.add_space(8.0);
                    }
                }
                ui.add_space(60.0);
            });
        // The switch build keeps its anchored disc; the design package puts a
        // full-width footer at the bottom of the page instead, so Connect is a
        // named button that cannot scroll away and the two tests sit beside it.
        #[cfg(not(feature = "design"))]
        {
            // totals: a wide pill beside the button, both values on one line,
            // soft colours so it stays quiet next to the loudest thing on screen
            // the totals only exist on a live connection: hidden on idle, on a
            // failed connect and after a stop, and the button never moves because
            // it is placed from the same anchor either way
            if self.phase == Phase::Connected {
                self.traffic_pill(ui, area);
            }

            // floating connect button. The centre and the radius are snapped to the
            // device pixel grid first, so the disc, the ring and the mark inside it
            // all sit on whole physical pixels at any display scale: a fractional
            // centre is what makes a small square look soft and off-centre.
            let ppp = ui.ctx().pixels_per_point();
            let c = egui::pos2(
                snap(area.right() - 52.0, ppp),
                snap(area.bottom() - 52.0, ppp),
            );
            let rect = egui::Rect::from_center_size(c, egui::vec2(56.0, 56.0));
            let resp = ui.interact(rect, ui.id().with("fab"), egui::Sense::click());
            let connected = self.phase == Phase::Connected;
            let hv = ui
                .ctx()
                .animate_bool_with_time(ui.id().with("fab_hover"), resp.hovered(), 0.10);
            let pr = ui.ctx().animate_bool_with_time(
                ui.id().with("fab_press"),
                resp.is_pointer_button_down_on(),
                0.06,
            );
            let scale = 1.0 + 0.035 * hv - 0.07 * pr;
            // A state change lands with a small settle instead of swapping in one
            // frame: the disc comes down from 10% larger over the normal speed.
            // The stamp lives in egui's memory, and a settled disc asks for no
            // frame at all.
            let phase_now: u8 = match self.phase {
                Phase::Connecting => 1,
                Phase::Connected => 2,
                _ => 0,
            };
            let seen = ui.id().with("fab_phase_seen");
            let stamp_id = ui.id().with("fab_phase_at");
            if ui.data(|d| d.get_temp::<u8>(seen)) != Some(phase_now) {
                ui.data_mut(|d| {
                    d.insert_temp(seen, phase_now);
                    d.insert_temp(stamp_id, std::time::Instant::now());
                });
            }
            let settled = ui
                .data(|d| d.get_temp::<std::time::Instant>(stamp_id))
                .map(|t| {
                    v2rayrust::anim::progress(
                        t,
                        std::time::Instant::now(),
                        v2rayrust::anim::NORMAL,
                    )
                })
                .unwrap_or(1.0);
            if settled < 1.0 {
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
            let pop = 1.0 + 0.10 * (1.0 - settled);
            let r = snap(28.0 * scale * pop, ppp);
            if connected {
                self.ping_button(ui, c, ppp);
            }
            if connected {
                // green when traffic is moving; amber when the tunnel is up but
                // nothing has got through it, because that is not a healthy session
                // and a green disc would say it was
                let tone = if self.tunnel_bad.is_some() { p.warn } else { p.ok };
                ui.painter()
                    .circle_filled(c, r, tint(tone, p.bg, 0.12));
                ui.painter()
                    .circle_stroke(c, r - 1.0, Stroke::new(2.0_f32, tone));
                // 14 x 14 snapped: an even number of device pixels, centred on the
                // snapped centre, so all four edges land on pixel boundaries
                let side = snap(14.0, ppp);
                ui.painter().rect_filled(
                    egui::Rect::from_center_size(c, egui::vec2(side, side)),
                    Rounding::same(snap(2.0, ppp)),
                    tone,
                );
                let _ = (p.on_accent, p.on_warn);
            } else if self.phase == Phase::Connecting {
                // working, and the same click cancels. Same language as the live
                // button (a ring and a mark, not a flat disc), in yellow, plus one
                // turning arc outside the ring with a clear gap so the motion reads
                // connecting is his blue: green is the state it becomes, and a
                // disc that is already green while it is still working says the
                // thing it has not finished doing
                ui.painter()
                    .circle_filled(c, r, tint(p.accent, p.bg, 0.10));
                ui.painter()
                    .circle_stroke(c, r - 1.0, Stroke::new(1.5_f32, p.accent));
                let t = ui.input(|i| i.time) as f32;
                // 1.5 s per turn, drawn from the same clock as the status dot
                let start = t * 4.19;
                let sweep = 4.2_f32;
                let ar = r + 7.0;
                let mut pts: Vec<egui::Pos2> = Vec::with_capacity(29);
                for k in 0..=28 {
                    let a = start + sweep * (k as f32 / 28.0);
                    pts.push(egui::pos2(c.x + ar * a.cos(), c.y + ar * a.sin()));
                }
                ui.painter()
                    .add(egui::Shape::line(pts, Stroke::new(3.0_f32, p.accent)));
                // hollow, so "connecting" never looks like "connected" in the same
                // colour: a filled mark means live, an open one means still working
                let side = snap(11.0, ppp);
                ui.painter().rect_stroke(
                    egui::Rect::from_center_size(c, egui::vec2(side, side)),
                    Rounding::same(snap(2.0, ppp)),
                    Stroke::new(2.0_f32, p.accent),
                );
                // 30 frames a second, and only while the window is on screen
                if !self.hidden {
                    ui.ctx()
                        .request_repaint_after(Duration::from_millis(33));
                }
            } else {
                // idle is overlay: nothing is happening, so nothing on screen
                // claims a colour that means something is
                ui.painter().circle_filled(c, r, p.overlay0);
                // a vector triangle, every point on the device pixel grid, and
                // nudged right by half its own offset so it looks centred inside
                // the disc instead of measuring centred
                let ppp = ui.ctx().pixels_per_point();
                let tri = vec![
                    egui::pos2(snap(c.x - 4.6, ppp), snap(c.y - 8.6, ppp)),
                    egui::pos2(snap(c.x + 10.2, ppp), snap(c.y, ppp)),
                    egui::pos2(snap(c.x - 4.6, ppp), snap(c.y + 8.6, ppp)),
                ];
                ui.painter()
                    .add(egui::Shape::convex_polygon(tri, p.on_warn, Stroke::NONE));
            }
            let hint = match self.phase {
                Phase::Idle => "Connect".to_string(),
                Phase::Connecting => "Cancel connecting".to_string(),
                Phase::Connected => match &self.tunnel_bad {
                    Some(e) => format!(
                        "The tunnel is up, but nothing is getting through it.\n{}\n\nClick to disconnect.",
                        diag::plain(e)
                    ),
                    None => "Disconnect".to_string(),
                },
            };
            if resp.on_hover_text(hint).clicked() {
                match self.phase {
                    Phase::Idle => self.connect(),
                    Phase::Connecting => self.cancel_connect(),
                    Phase::Connected => {
                        self.attempts = 0;
                        self.reconnect_at = None;
                        self.disconnect(true);
                    }
                }
            }
        }
        #[cfg(feature = "design")]
        self.draw_home_footer(ui, area);
    }

    /// The ping test button, above the connect button: the same disc, the same
    /// green, one press one test. The ring carries the answer's colour so the
    /// state reads before the number does, and a word replaces the number when
    /// there is no time to show.

    /// The ping test button, above the connect button: the same disc, the same
    /// green, one press one test. The ring carries the answer's colour so the
    /// state reads before the number does, and a word replaces the number when
    /// there is no time to show.
    #[cfg(not(feature = "design"))]
    pub(crate) fn ping_button(&mut self, ui: &mut egui::Ui, c: egui::Pos2, ppp: f32) {
        let p = self.pal;
        let pc = egui::pos2(snap(c.x, ppp), snap(c.y - 68.0, ppp));
        let rect = egui::Rect::from_center_size(pc, egui::vec2(56.0, 56.0));
        let resp = ui.interact(rect, ui.id().with("pingfab"), egui::Sense::click());
        let hv = ui.ctx().animate_bool_with_time(
            ui.id().with("ping_hover"),
            resp.hovered(),
            0.10,
        );
        let pr = ui.ctx().animate_bool_with_time(
            ui.id().with("ping_press"),
            resp.is_pointer_button_down_on(),
            0.06,
        );
        let scale = 1.0 + 0.035 * hv - 0.07 * pr;
        let r = snap(28.0 * scale, ppp);
        let running = self.ping == PingState::Running;
        let tone = match &self.ping {
            PingState::Timeout => p.warn,
            PingState::Failed(_) => p.err,
            _ => p.green,
        };
        ui.painter().circle_filled(pc, r, tint(p.green, p.bg, 0.12));
        ui.painter()
            .circle_stroke(pc, r - 1.0, Stroke::new(2.0_f32, tone));
        if running {
            // the same turning arc the connect button draws while it works
            let a = ui.ctx().input(|i| i.time) as f32 * 6.0;
            let pts: Vec<egui::Pos2> = (0..=24)
                .map(|k| {
                    let t = a + k as f32 / 24.0 * std::f32::consts::PI * 1.4;
                    egui::pos2(pc.x + (r - 1.0) * t.cos(), pc.y + (r - 1.0) * t.sin())
                })
                .collect();
            ui.painter()
                .add(egui::Shape::line(pts, Stroke::new(2.0_f32, p.green)));
            if !self.hidden {
                ui.ctx()
                    .request_repaint_after(Duration::from_millis(33));
            }
        } else {
            ui.painter()
                .text(pc, Align2::CENTER_CENTER, NF_GAUGE, nf_font(15.0), tone);
        }

        // the answer sits beside the disc, never under it: the two buttons are
        // 12 px apart and a word needs more room than that
        let (label, col) = match &self.ping {
            PingState::Idle => (String::new(), p.muted),
            PingState::Running => ("…".to_string(), p.muted),
            PingState::Ok(ms) => (
                if *ms < 1 {
                    "<1 ms".to_string()
                } else {
                    format!("{ms} ms")
                },
                p.green,
            ),
            PingState::Timeout => ("timeout".to_string(), p.warn),
            PingState::Failed(_) => ("error".to_string(), p.err),
        };
        if !label.is_empty() {
            let f = FontId::monospace(11.5);
            let tw = ui
                .painter()
                .layout_no_wrap(label.clone(), f.clone(), Color32::WHITE)
                .size()
                .x;
            let w = tw + 20.0;
            let right = pc.x - r - 10.0;
            let box_r = egui::Rect::from_min_max(
                egui::pos2(right - w, pc.y - 13.0),
                egui::pos2(right, pc.y + 13.0),
            );
            ui.painter()
                .rect_filled(box_r, Rounding::same(13.0), p.card);
            ui.painter()
                .text(box_r.center(), Align2::CENTER_CENTER, label, f, col);
        }

        let hint = match &self.ping {
            PingState::Running => "Testing the tunnel…".to_string(),
            PingState::Timeout => {
                "No answer inside the timeout.\nPress to test again.".to_string()
            }
            PingState::Failed(e) => format!("{e}\nPress to test again."),
            _ => "Ping the tunnel\nOne real HTTPS request to www.google.com through the tunnel, timed from the request to the answer. The certificate is checked, so an intercepted tunnel is reported as an error, not as a fast number. Press for one test."
                .to_string(),
        };
        if resp.on_hover_text(hint).clicked() && !running {
            self.ping = PingState::Running;
            self.ping_at = None;
            let socks = if self.mode == Mode::Proxy {
                Some(self.st.socks_port)
            } else {
                None
            };
            let (tx, rx) = channel();
            self.ping_rx = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(v2rayrust::probe::https_rtt(socks));
            });
        }
    }

    pub(crate) fn server_card(&mut self, ui: &mut egui::Ui, idx: usize, name: &str, addr: &str, proto: &str) {
        let p = self.pal;
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 68.0), egui::Sense::click());
        let sel = self.ms_picked(idx);
        // the row the tunnel is using, marked apart from the selection: an
        // accent edge bar and border, never the mauve of a picked row
        let live = self.st.selected == idx
            && matches!(self.phase, Phase::Connected | Phase::Connecting);
        // While a tunnel is up the other rows are inert: no hover, no click, no
        // keyboard, and visibly dimmed. The live row keeps its full weight so
        // the one that matters stays the easiest thing to read.
        let locked = matches!(self.phase, Phase::Connected | Phase::Connecting) && !live;
        let lift = ui.ctx().animate_bool_with_time(
            ui.id().with(("lift", idx)),
            (resp.hovered() && !locked) || sel,
            0.12,
        );
        // the card rises 2 px and warms slightly as it comes up
        let rr = rect.translate(egui::vec2(0.0, -2.0 * lift));
        let fill = if locked {
            p.card
        } else if sel {
            p.sel_fill
        } else if live {
            tint(p.accent, p.card, if p.light { 0.06 } else { 0.09 })
        } else {
            lerp_color(p.card, p.card_hi, lift)
        };
        ui.painter().rect(
            rr,
            Rounding::same(10.0),
            fill,
            Stroke::new(
                if sel { 1.5_f32 } else { 1.0_f32 },
                if sel {
                    p.sel_border
                } else if live {
                    tint(p.accent, p.border, 0.55)
                } else {
                    p.border
                },
            ),
        );
        // one bar, and its colour is the state: the tunnel's row is the accent,
        // a picked row is the mauve. A row that is both needs no second bar,
        // because the card's own fill already says it is the picked one.
        if live || sel {
            ui.painter().rect_filled(
                egui::Rect::from_min_size(
                    egui::pos2(rr.left() + 6.0, rr.center().y - 13.0),
                    egui::vec2(3.0, 26.0),
                ),
                Rounding::same(2.0),
                if live { p.accent } else { p.sel_bar },
            );
        }
        // text stops before the latency readout, so a narrow window trims it
        // with an ellipsis instead of running it under the icons
        let bx = rect.right() - 16.0 - 3.0 * 30.0;
        let tx = rr.left() + 18.0;
        let tmax = (bx - 92.0) - tx;
        // a dimmed row is read, not guessed at: the palette defines the ink
        let dim = |c: Color32| {
            if locked {
                p.dim_text
            } else {
                c
            }
        };
        ui.painter().text(
            egui::pos2(tx, rr.top() + 20.0),
            Align2::LEFT_CENTER,
            fit(ui, name, FontId::proportional(13.5), tmax),
            FontId::proportional(13.5),
            dim(p.text),
        );
        ui.painter().text(
            egui::pos2(tx, rr.top() + 40.0),
            Align2::LEFT_CENTER,
            fit(ui, addr, FontId::monospace(12.5), tmax),
            FontId::monospace(12.5),
            dim(p.text),
        );
        ui.painter().text(
            egui::pos2(tx, rr.top() + 56.0),
            Align2::LEFT_CENTER,
            fit(ui, proto, FontId::proportional(10.5), tmax),
            FontId::proportional(10.5),
            dim(p.accent),
        );
        if locked {
            resp.clone()
                .on_hover_text("Disconnect first to switch servers.");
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
        if resp.double_clicked() && self.phase == Phase::Idle && !locked {
            self.st.selected = idx;
            self.ms_clear();
            self.connect();
        }
        // latency readout for this server, click it to re-ping
        let reading = self
            .st
            .servers
            .get(idx)
            .and_then(|s| self.lat.get(&s.key()).cloned());
        {
            let best = self.best_ping();
            let (text, col, tip) = match reading {
                Some(Ok(pg)) => (
                    format!("{:.0} ms", pg.ms),
                    p.ping_ink(p.ping_band(pg.ms as f32, best)),
                    format!(
                        "{:.0} ms, from the core's own delay test.\nThe core fetched {} through {} and timed it, so the number is what this server did with a real request, not how fast something answered its address.",
                        pg.ms,
                        v2rayrust::delay::TEST_URL,
                        pg.target
                    ),
                ),
                Some(Err(e)) => (
                    "failed".to_string(),
                    p.err,
                    format!(
                        "No number for this server.\n{}\nThe core tried a real request through it and did not get an answer back.",
                        e
                    ),
                ),
                None => {
                    // a row that is still being measured shows its own clock,
                    // so a slow one reads as working rather than frozen
                    let waited = self.ping_since.map(|t| t.elapsed()).unwrap_or_default();
                    if self.rx_ping.is_some() {
                        (
                            format!("{:.0}s", waited.as_secs_f32()),
                            p.muted,
                            format!(
                                "Still measuring.\nThe core has been waiting {:.1} s for this server to carry a request.\nThe pass gives up at {} s and marks the row failed.",
                                waited.as_secs_f32(),
                                PING_CAP.as_secs()
                            ),
                        )
                    } else {
                        (String::new(), p.muted, String::new())
                    }
                }
            };
            if !text.is_empty() {
                let lr = egui::Rect::from_min_size(
                    egui::pos2(bx - 84.0, rr.center().y - 12.0),
                    egui::vec2(78.0, 24.0),
                );
                ui.painter().text(
                    egui::pos2(lr.right() - 4.0, lr.center().y),
                    Align2::RIGHT_CENTER,
                    text,
                    FontId::monospace(11.0),
                    if locked { col.gamma_multiply(0.75) } else { col },
                );
                // pinging stays available on every row, connected or not: it
                // measures the path to the server, not the tunnel
                let resp = ui.interact(lr, ui.id().with(("ping", idx)), egui::Sense::click());
                if resp
                    .on_hover_text(format!("{tip}\nClick to ping this server again"))
                    .clicked()
                {
                    self.row_hit = true;
                    self.ping_one(idx);
                }
            }
        }
        // inline actions
        for (k, which) in [(0u8, 0u8), (1, 1), (2, 2)] {
            let r = egui::Rect::from_min_size(
                egui::pos2(bx + k as f32 * 30.0, rect.center().y - 15.0),
                egui::vec2(30.0, 30.0),
            );
            let resp = if locked {
                ui.interact(r, ui.id().with(("card", idx, which)), egui::Sense::hover())
            } else {
                ui.interact(r, ui.id().with(("card", idx, which)), egui::Sense::click())
            };
            if resp.hovered() && !locked {
                ui.painter()
                    .rect_filled(r.shrink(3.0), Rounding::same(6.0), p.card);
            }
            let col = if locked {
                p.dim_icon
            } else if resp.hovered() {
                p.text
            } else {
                p.muted
            };
            draw_glyph(ui.painter(), r, which, col);
            let tip = match which {
                0 => "Copy as a link",
                1 => "Edit",
                _ => "Delete",
            };
            if !locked && resp.on_hover_text(tip).clicked() {
                self.row_hit = true;
                self.st.selected = idx;
                match which {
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
    #[cfg(feature = "design")]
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
    #[cfg(feature = "design")]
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
            FontId::proportional(12.5),
            p.text,
        );
        ui.painter().text(
            egui::pos2(rect.right() - 14.0, rect.top() + 16.0),
            Align2::RIGHT_CENTER,
            format!("{count} servers"),
            FontId::proportional(10.0),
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
                FontId::proportional(9.5),
                p.muted,
            );
        }
        if resp.on_hover_text("Open the subscriptions").clicked() {
            self.row_hit = true;
            self.dialog = Dialog::Sub;
        }
    }

    /// The design package's footer: Connect or Disconnect as a named button that
    /// cannot scroll away, with the latency test beside it.
    /// The three actions are the ones the disc offered; only the shape changed.
    #[cfg(feature = "design")]
    pub(crate) fn draw_home_footer(&mut self, ui: &mut egui::Ui, area: egui::Rect) {
        let p = self.pal;
        let h = 52.0;
        let rect = egui::Rect::from_min_size(
            egui::pos2(area.left(), area.bottom() - h),
            egui::vec2(area.width(), h),
        );
        ui.painter().rect_filled(rect, Rounding::same(10.0), p.card);
        let (label, fill, ink) = match self.phase {
            Phase::Idle => ("Connect", p.accent, p.on_accent),
            Phase::Connecting => ("Cancel", p.warn, p.on_warn),
            Phase::Connected => ("Disconnect", p.err, p.on_accent),
        };
        let bw = 180.0;
        let btn = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 12.0, rect.top() + 10.0),
            egui::vec2(bw, 32.0),
        );
        let b = ui.interact(btn, ui.id().with("footer-connect"), egui::Sense::click());
        ui.painter().rect_filled(btn, Rounding::same(8.0), fill);
        ui.painter().text(
            btn.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(13.0),
            ink,
        );
        if b.clicked() {
            self.row_hit = true;
            match self.phase {
                Phase::Idle => self.connect(),
                Phase::Connecting => self.cancel_connect(),
                Phase::Connected => {
                    self.attempts = 0;
                    self.reconnect_at = None;
                    self.disconnect(true);
                }
            }
        }
        // the latency test, to the right of the primary action
        let mut x = btn.right() + 10.0;
        for (text, tip) in [("Test latency", "Measures the round trip to the selected server.")] {
            let w = 96.0;
            let r = egui::Rect::from_min_size(
                egui::pos2(x, rect.top() + 10.0),
                egui::vec2(w, 32.0),
            );
            let resp = ui.interact(r, ui.id().with(("footer", text)), egui::Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, Rounding::same(8.0), p.card_hi);
            }
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(11.0),
                p.text,
            );
            if resp.on_hover_text(tip).clicked() {
                self.row_hit = true;
                self.ping_one(self.st.selected);
            }
            x += w + 8.0;
        }
    }

    pub(crate) fn copy_link(&mut self) {
        let Some(srv) = self.st.current().cloned() else {
            return;
        };
        match v2rayrust::link::to_link(&srv) {
            Ok(link) => {
                self.ctx_copy(link);
                self.log("Server copied to the clipboard as a link.");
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
        // Only the rows this pass will really measure lose their number. While
        // a tunnel is up that is the connected server alone; blanking the rest
        // would throw away a good reading and then fail it for not being timed.
        let measured: Vec<usize> =
            if matches!(self.phase, Phase::Connected | Phase::Connecting) {
                vec![self.st.selected]
            } else {
                rows.clone()
            };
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
        self.ping_since = Some(Instant::now());

        // With a tunnel up a second core's traffic would go through that tunnel,
        // so the only server that can be timed is the one carrying it, and the
        // core that is already running is the one that times it.
        if matches!(self.phase, Phase::Connected | Phase::Connecting) {
            if self.stat_port == 0 || self.stat_secret.is_empty() {
                self.log("The running core has no stats endpoint, so the row keeps its last number.");
                self.ping_left = 0;
                self.rx_ping = None;
                self.ping_since = None;
                return;
            }
            let port = self.stat_port;
            let secret = self.stat_secret.clone();
            let idx = self.st.selected;
            let target = match self.st.servers.get(idx) {
                Some(s) => format!("{}:{}", s.address, s.port),
                None => String::new(),
            };
            self.ping_left = 1;
            let tx = tx.clone();
            std::thread::spawn(move || {
                let r = v2rayrust::delay::query(
                    port,
                    &secret,
                    "proxy",
                    v2rayrust::delay::TEST_TIMEOUT_MS,
                )
                .map(|ms| v2rayrust::delay::Delay { ms, target });
                let _ = tx.send((idx, r));
            });
            self.log("Timing the connected server through the running core.");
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

}
