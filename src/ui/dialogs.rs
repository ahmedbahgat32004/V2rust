//! The dialogs: add, edit, share and the rest.

use crate::*;
use super::*;
use eframe::egui;
use egui::{Align, RichText, Rounding, TextStyle};
use v2rayrust::vpn::{self};

/// An address with its key hidden: the query string can carry a token, and a
/// dialog is not the place to print one in full.
fn mask_url(url: &str) -> String {
    match url.split_once('?') {
        Some((base, _)) => format!("{base}?…"),
        None => url.to_string(),
    }
}

/// A rough age in words, for "updated 3 h ago". Coarse on purpose: the exact
/// minute of a refresh is not a thing anybody acts on.
fn ago(secs: i64) -> String {
    let s = secs.max(0);
    if s < 90 {
        tr("a minute").to_string()
    } else if s < 5400 {
        trf("{} min", &[&(s / 60)])
    } else if s < 172800 {
        trf("{} h", &[&(s / 3600)])
    } else {
        trf("{} d", &[&(s / 86400)])
    }
}

impl App {

    pub(crate) fn dialogs(&mut self, ctx: &egui::Context) {
        // When this dialog was opened, so it can fade and settle instead of
        // appearing in one frame. The instant lives in egui's own memory, keyed
        // by which dialog it is: opening another one starts its own move.
        let which = match self.dialog {
            Dialog::None => 0u8,
            Dialog::Add => 1,
            Dialog::Sub => 2,
            Dialog::Edit => 3,
            Dialog::Delete => 4,
            Dialog::DeleteMany => 5,
            Dialog::Share => 6,
            Dialog::Insecure => 7,
        };
        let id = egui::Id::new("dialog_opened").with(which);
        // With no dialog open there is nothing to fade in. This used to stamp the
        // "just opened" time for `which == 0` as well and then remove it at the
        // bottom of the frame because no dialog was open - so every frame it was
        // stamped again, the fade was always at its first moment, and a 16 ms
        // frame was requested sixty times a second for a window with no dialog on
        // it at all. That was the whole idle frame rate.
        if which == 0 {
            ctx.memory_mut(|m| m.data.remove::<std::time::Instant>(id));
        } else if ctx.memory(|m| m.data.get_temp::<std::time::Instant>(id)).is_none() {
            ctx.memory_mut(|m| m.data.insert_temp(id, std::time::Instant::now()));
        }
        let opened = ctx
            .memory(|m| m.data.get_temp::<std::time::Instant>(id))
            .unwrap_or_else(std::time::Instant::now);
        let now = std::time::Instant::now();
        let t = v2rayrust::anim::progress(opened, now, v2rayrust::anim::NORMAL);
        if which != 0 && v2rayrust::anim::moving(opened, now, v2rayrust::anim::NORMAL) {
            // only while it is moving: a settled dialog costs no frames
            v2rayrust::wakes::want("dialogs:59", v2rayrust::wakes::Cadence::from_ms(16));
        }
        if self.dialog == Dialog::None {
            ctx.memory_mut(|m| m.data.remove::<std::time::Instant>(id));
        }
        // Every dialog in this file is bounded by the window it is drawn in. The
        // one whose content a person can make arbitrarily long - the add dialog,
        // with a pasted block - is the one that put its own button off the
        // bottom of the screen.
        let bound = (ctx.screen_rect().height() - 96.0).max(260.0);
        match self.dialog {
            Dialog::Add => {
                let mut open = true;
                // The dialog is bounded by the window it is drawn in, not by how
                // much he pasted: twenty links made the field grow, the window
                // grow with it, and the action row went off the bottom of the
                // screen where he could not reach it. The content scrolls inside
                // the bound and the row stays under it, always visible.
                let footer = 58.0;
                egui::Window::new(tr("Add server"))
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut open)
                    .default_width(540.0)
                    .max_height(bound)
                    .show(ctx, |ui| {
                        ui.set_opacity(0.4 + 0.6 * t);
                        egui::ScrollArea::vertical()
                            .max_height((bound - footer - 70.0).max(120.0))
                            .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                tr("Paste one or more share links, a subscription body, or a whole v2ray/xray config file."),
                            )
                            .size(px(11.5))
                            .color(self.pal.muted),
                        );
                        ui.add_space(10.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut self.add_text)
                                .desired_width(f32::INFINITY)
                                .desired_rows(9)
                                .hint_text(crate::t("vless://…   vmess://…   trojan://…   ss://…   { \"outbounds\": … }"))
                                .font(TextStyle::Monospace),
                        );
                        // The design build says what each of the three things
                        // this box takes actually carries, because they differ:
                        // one server, many servers, or a whole config whose
                        // rules are not imported.
                                                {
                            ui.add_space(6.0);
                            for line in [
                                "A share link carries one server: its address, its transport and its key.",
                                "A subscription body carries many servers, and the app keeps the address it came from.",
                                "A config file carries the servers it names; its routing rules are not imported.",
                            ] {
                                ui.label(
                                    RichText::new(v2rayrust::lang::tr_any(line))
                                        .size(px(10.5))
                                        .color(self.pal.muted),
                                );
                            }
                        }
                        if let Some(e) = &self.dialog_error {
                            ui.add_space(8.0);
                            ui.label(RichText::new(v2rayrust::lang::tr_any(e)).size(px(11.5)).color(self.pal.err));
                        }
                        });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            let b = egui::Button::new(RichText::new(crate::t("Add")).size(px(13.0)).color(self.pal.on_accent).strong())
                                .fill(self.pal.accent)
                                .rounding(Rounding::same(7.0))
                                .min_size(egui::vec2(90.0, 30.0));
                            if ui.add(b).clicked() {
                                let text = self.add_text.clone();
                                self.add_from_text(&text);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(crate::t("Paste a QR from the clipboard")).size(px(11.5)).color(self.pal.text),
                                    )
                                    .fill(self.pal.card_hi)
                                    .rounding(Rounding::same(7.0)),
                                )
                                .on_hover_text(
                                    Self::tip(ui, "Take a screenshot of a QR code the other device shows, copy it, and press this. Nothing leaves this machine."),
                                )
                                .clicked()
                            {
                                match clipboard_image()
                                    .and_then(|(w, h, px)| v2rayrust::qr::decode_rgba(w, h, &px))
                                {
                                    Ok(text) => {
                                        let t = text.trim().to_string();
                                        if t.starts_with("http://") || t.starts_with("https://") {
                                            self.sub_url = t;
                                            self.dialog_error = Some(
                                                "that QR code holds a subscription address. Open Subscription and press Add there."
                                                    .into(),
                                            );
                                        } else {
                                            self.add_text = t;
                                            self.dialog_error = None;
                                        }
                                    }
                                    Err(e) => self.dialog_error = Some(e),
                                }
                            }
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(crate::t("Cancel")).size(px(12.5)).color(self.pal.muted))
                                        .fill(self.pal.card_hi)
                                        .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                            {
                                self.dialog = Dialog::None;
                                self.dialog_error = None;
                            }
                        });
                    });
                if !open {
                    self.dialog = Dialog::None;
                }
            }
            Dialog::Sub => {
                let mut open = true;
                egui::Window::new(tr("Subscriptions"))
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut open)
                    .default_width(560.0)
                    .max_height(bound)
                    .show(ctx, |ui| {
                        ui.set_opacity(0.4 + 0.6 * t);
                        ui.label(
                            RichText::new(
                                tr("A subscription is a list your provider keeps up to date. Nothing is downloaded until you add an address here, and it is only ever downloaded from that address."),
                            )
                            .size(px(11.5))
                            .color(self.pal.muted),
                        );
                        ui.add_space(10.0);
                        if self.st.subs.is_empty() {
                            ui.label(RichText::new(crate::t("No subscriptions yet.")).size(px(11.5)).color(self.pal.muted));
                        }
                        // what the user pressed, applied after the list is read
                        let mut act: Option<(u8, String)> = None;
                        for sub in &self.st.subs {
                            let line = v2rayrust::subprofile::quota_summary(&sub.profile());
                            Self::lead_row(ui, 0.0, |ui| {
                                if sub.last_error.is_some() {
                                    let (dot, _) = ui
                                        .allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                                    ui.painter().circle_filled(dot.center(), 3.5, self.pal.err);
                                }
                                ui.label(RichText::new(&sub.name).size(px(12.5)).color(self.pal.text));
                                if !line.is_empty() {
                                    ui.label(RichText::new(format!("· {line}")).size(px(10.5)).color(self.pal.muted));
                                }
                                ui.with_layout(Self::trailing_layout(), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(crate::t("Remove")).size(px(10.5)).color(self.pal.muted))
                                                .fill(self.pal.card_hi)
                                                .rounding(Rounding::same(6.0)),
                                        )
                                        .clicked()
                                    {
                                        act = Some((1, sub.id.clone()));
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(crate::t("Refresh")).size(px(10.5)).color(self.pal.text))
                                                .fill(self.pal.card_hi)
                                                .rounding(Rounding::same(6.0)),
                                        )
                                        .clicked()
                                    {
                                        act = Some((0, sub.url.clone()));
                                    }
                                });
                            });
                            if let Some(e) = &sub.last_error {
                                ui.label(
                                    RichText::new(trf("the last try failed: {}", &[&e])).size(px(10.5)).color(self.pal.err),
                                );
                                // the sentence that matters after a failure: a
                                // refresh that failed changes nothing, and the
                                // servers that came from it are still there
                                                                ui.label(
                                    RichText::new(crate::t("Nothing was deleted: the servers this subscription brought are still in the list."))
                                        .size(px(10.5))
                                        .color(self.pal.muted),
                                );
                            }
                            // The design build shows the card the brief asks
                            // for: a usage bar, the address with its key masked,
                            // when it last updated and how often it will, and
                            // the servers a refresh had to skip.
                                                        {
                                let prof = sub.profile();
                                if prof.userinfo && prof.total > 0 {
                                    let used = prof.upload.saturating_add(prof.download);
                                    let frac = (used as f32 / prof.total as f32).clamp(0.0, 1.0);
                                    let (bar, _) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width() - 4.0, 6.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(bar, Rounding::same(3.0), self.pal.card_hi);
                                    let mut fill = bar;
                                    fill.set_width(bar.width() * frac);
                                    let tone = if frac > 0.9 { self.pal.err } else { self.pal.accent };
                                    ui.painter().rect_filled(fill, Rounding::same(3.0), tone);
                                    ui.label(
                                        RichText::new(trf(
                                            "{} of {} used",
                                            &[
                                                &v2rayrust::usage::fmt_short(used),
                                                &v2rayrust::usage::fmt_short(prof.total),
                                            ],
                                        ))
                                        .size(px(10.0))
                                        .color(self.pal.muted),
                                    );
                                }
                                let masked = mask_url(&sub.url);
                                ui.label(
                                    RichText::new(masked).size(px(10.0)).monospace().color(self.pal.overlay0),
                                );
                                if sub.skipped > 0 {
                                    let why = if sub.skip_reasons.is_empty() {
                                        "no reason given".to_string()
                                    } else {
                                        sub.skip_reasons.join("; ")
                                    };
                                    ui.label(
                                        RichText::new(trf(
                                            "{} servers left out of the last update: {}",
                                            &[&sub.skipped.to_string(), &why],
                                        ))
                                        .size(px(10.0))
                                        .color(self.pal.warn),
                                    );
                                }
                                let when = match sub.last_update {
                                    Some(t) => trf(
                                        "updated {} ago, every {} h",
                                        &[&ago(unix_now() - t), &sub.update_hours.to_string()],
                                    ),
                                    None => trf(
                                        "never updated, every {} h",
                                        &[&sub.update_hours.to_string()],
                                    ),
                                };
                                ui.label(RichText::new(when).size(px(10.0)).color(self.pal.muted));

                            }
                            if let Some(a) = &sub.announce {
                                ui.label(RichText::new(a).size(px(10.5)).color(self.pal.muted));
                            }
                            if let Some(u) = &sub.support_url {
                                ui.label(RichText::new(trf("support: {}", &[&u])).size(px(10.5)).color(self.pal.muted));
                            }
                            ui.add_space(6.0);
                        }
                        if let Some((what, arg)) = act {
                            match what {
                                0 => self.start_sub_fetch(arg),
                                _ => self.remove_subscription(&arg),
                            }
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new(crate::t("Add a subscription")).size(px(11.0)).strong().color(self.pal.text));
                        ui.add_space(6.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.sub_url)
                                .desired_width(f32::INFINITY)
                                .hint_text(crate::t("https://…"))
                                .font(TextStyle::Monospace),
                        );
                        if let Some(e) = &self.dialog_error {
                            ui.add_space(8.0);
                            ui.label(RichText::new(v2rayrust::lang::tr_any(e)).size(px(11.5)).color(self.pal.err));
                        }
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if self.busy.is_some() {
                                ui.spinner();
                                ui.label(RichText::new(self.busy.unwrap_or("")).size(px(12.0)).color(self.pal.muted));
                            } else {
                                let b = egui::Button::new(
                                    RichText::new(crate::t("Add")).size(px(13.0)).color(self.pal.on_accent).strong(),
                                )
                                .fill(self.pal.accent)
                                .rounding(Rounding::same(7.0))
                                .min_size(egui::vec2(110.0, 30.0));
                                if ui.add(b).clicked() {
                                    self.start_subscription();
                                }
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(crate::t("Close")).size(px(12.5)).color(self.pal.muted))
                                            .fill(self.pal.card_hi)
                                            .rounding(Rounding::same(7.0)),
                                    )
                                    .clicked()
                                {
                                    self.dialog = Dialog::None;
                                    self.dialog_error = None;
                                }
                            }
                        });
                    });
                if !open {
                    self.dialog = Dialog::None;
                }
            }
            Dialog::Edit => {
                // A window of its own, outside the app, the way the Colours
                // window is: a server is worth a screen, and the list behind it
                // stays where he left it while he edits.
                let id = egui::ViewportId::from_hash_of("edit-server-window");
                let builder = egui::ViewportBuilder::default()
                    .with_title(v2rayrust::lang::tr("V2RayRust - Edit server"))
                    .with_inner_size([560.0, 780.0])
                    .with_min_inner_size([420.0, 420.0])
                    .with_resizable(true);
                let mut close = false;
                let mut save_clicked = false;
                let mut cancel_clicked = false;
                ctx.show_viewport_immediate(id, builder, |ctx, _class| {
                    // Save and Cancel are pinned to the bottom of the window:
                    // a form that scrolls should not take its own buttons with
                    // it, and the error sits beside them where he is looking.
                    egui::TopBottomPanel::bottom("edit-actions")
                        .frame(
                            egui::Frame::none()
                                .fill(self.pal.bg)
                                .inner_margin(egui::Margin::symmetric(14.0, 10.0)),
                        )
                        .show(ctx, |ui| {
                            ui.horizontal(|ui| {
                                let save = egui::Button::new(
                                    RichText::new(crate::t("Save"))
                                        .size(px(13.0))
                                        .color(self.pal.on_accent)
                                        .strong(),
                                )
                                .fill(self.pal.accent)
                                .rounding(Rounding::same(7.0))
                                .min_size(egui::vec2(96.0, 30.0));
                                if ui.add(save).clicked() {
                                    save_clicked = true;
                                }
                                let cancel = egui::Button::new(
                                    RichText::new(crate::t("Cancel"))
                                        .size(px(12.5))
                                        .color(self.pal.muted),
                                )
                                .fill(self.pal.card_hi)
                                .rounding(Rounding::same(7.0))
                                .min_size(egui::vec2(96.0, 30.0));
                                if ui.add(cancel).clicked() {
                                    cancel_clicked = true;
                                }
                                if let Some(e) = &self.dialog_error {
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(v2rayrust::lang::tr_any(e))
                                            .size(px(11.5))
                                            .color(self.pal.err),
                                    );
                                }
                            });
                        });
                    let frame = egui::Frame::none()
                        .fill(self.pal.bg)
                        .inner_margin(egui::Margin::same(14.0));
                    egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                tr("Change anything here and save. The connection is built from these fields."),
                            )
                            .size(px(11.5))
                            .color(self.pal.muted),
                        );
                        ui.add_space(10.0);
                        // A heading is a word and a rule, the way the Settings
                        // page writes one: it separates the form into what it
                        // is about, instead of being one more line of the same
                        // weight as the fields under it.
                        let heading = |ui: &mut egui::Ui, text: &str| {
                            ui.add_space(14.0);
                            ui.label(
                                RichText::new(v2rayrust::lang::tr_any_shaped(text))
                                    .size(px(10.0))
                                    .strong()
                                    .color(self.pal.accent),
                            );
                            ui.add_space(3.0);
                            let w = ui.available_width();
                            let (r, _) = ui.allocate_exact_size(
                                egui::vec2(w, 1.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().rect_filled(r, Rounding::same(0.5), self.pal.border);
                            ui.add_space(8.0);
                        };
                        // One field: its label above its box, at a width it is
                        // given, so two short fields can stand on one line.
                        let field_w =
                            |ui: &mut egui::Ui, label: &str, buf: &mut String, hint: &str, w: f32| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(w, 0.0),
                                    egui::Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(w);
                                        ui.label(
                                            RichText::new(v2rayrust::lang::tr_any_shaped(label))
                                                .size(px(10.0))
                                                .color(self.pal.muted),
                                        );
                                        ui.add_space(2.0);
                                        ui.add(
                                            egui::TextEdit::singleline(buf)
                                                .desired_width(w)
                                                .hint_text(v2rayrust::lang::tr_any_shaped(hint))
                                                .font(TextStyle::Monospace),
                                        );
                                    },
                                );
                            };
                        let field = |ui: &mut egui::Ui, label: &str, buf: &mut String, hint: &str| {
                            field_w(ui, label, buf, hint, 470.0);
                            ui.add_space(8.0);
                        };
                        // A picker, same shape as a field: label above, the
                        // control at the width it is given.
                        let combo_w = |ui: &mut egui::Ui,
                                       label: &str,
                                       buf: &mut String,
                                       id: &str,
                                       opts: &[&str],
                                       w: f32| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(w, 0.0),
                                egui::Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(w);
                                    ui.label(
                                        RichText::new(v2rayrust::lang::tr_any_shaped(label))
                                            .size(px(10.0))
                                            .color(self.pal.muted),
                                    );
                                    ui.add_space(2.0);
                                    let shown = if buf.trim().is_empty() {
                                        "none".to_string()
                                    } else {
                                        buf.clone()
                                    };
                                    egui::ComboBox::from_id_salt(id)
                                        .selected_text(
                                            RichText::new(shown).size(px(12.0)).color(self.pal.text),
                                        )
                                        .width(w)
                                        .show_ui(ui, |ui| {
                                            for o in opts {
                                                let val = if *o == "none" {
                                                    String::new()
                                                } else {
                                                    (*o).to_string()
                                                };
                                                ui.selectable_value(
                                                    buf,
                                                    val,
                                                    RichText::new(*o).size(px(12.0)),
                                                );
                                            }
                                        });
                                },
                            );
                        };
                        // ---- the address block: the name on its own line, the
                        // address and its port on one, because a port is four
                        // digits and a line of its own says it is as important
                        // as the address
                        heading(ui, "ADDRESS");
                        field(ui, "Name", &mut self.edit_name, "a label for the list");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            field_w(ui, "Address", &mut self.edit_addr, "example.com or 1.2.3.4", 330.0);
                            field_w(ui, "Port", &mut self.edit_port, "443", 120.0);
                        });
                        ui.add_space(8.0);
                        // Which secret this protocol keeps, and what the field
                        // over it is called, come from one mapping: a trojan
                        // server asks for a password and keeps it in `password`,
                        // and a shadowsocks server asks for its method too.
                        let protocol = self
                            .st
                            .servers
                            .get(self.edit_idx)
                            .map(|s| s.protocol.clone())
                            .unwrap_or_default();
                        // The rows below come from one table: editor::rows()
                        // says which ones this protocol's server actually has,
                        // so a trojan server is never asked for a uuid and a
                        // vless server is never asked for a method.
                        let rows = v2rayrust::editor::rows(&protocol);
                        let has = |r: v2rayrust::editor::Row| rows.contains(&r);
                        heading(ui, "SECRET");
                        let secret_label = v2rayrust::editor::label(&protocol);
                        let secret_hint = v2rayrust::editor::hint(&protocol);
                        let method = has(v2rayrust::editor::Row::Method);
                        let flow = has(v2rayrust::editor::Row::Flow);
                        let alter = has(v2rayrust::editor::Row::AlterId);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            if method {
                                field_w(ui, secret_label, &mut self.edit_uuid, secret_hint, 300.0);
                                field_w(
                                    ui,
                                    "Method",
                                    &mut self.edit_method,
                                    "aes-256-gcm",
                                    200.0,
                                );
                            } else if flow {
                                field_w(ui, secret_label, &mut self.edit_uuid, secret_hint, 330.0);
                                field_w(ui, "Flow", &mut self.edit_flow, "usually empty", 170.0);
                            } else if alter {
                                field_w(ui, secret_label, &mut self.edit_uuid, secret_hint, 330.0);
                                field_w(ui, "Alter ID", &mut self.edit_alter, "usually 0", 120.0);
                            } else {
                                field_w(ui, secret_label, &mut self.edit_uuid, secret_hint, 470.0);
                            }
                        });
                        ui.add_space(8.0);
                        // A shadowsocks server has no transport and no TLS row
                        // of its own: both live inside its SIP003 plugin, which
                        // the core builds from one options string. The plugin is
                        // therefore its transport row, and the options are where
                        // ws, host and tls are written - the same three a vless
                        // server names in its own fields.
                        if has(v2rayrust::editor::Row::Plugin) {
                            heading(ui, "PLUGIN");
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                field_w(
                                    ui,
                                    v2rayrust::editor::row_label(v2rayrust::editor::Row::Plugin),
                                    &mut self.edit_plugin,
                                    "v2ray-plugin",
                                    220.0,
                                );
                                field_w(
                                    ui,
                                    v2rayrust::editor::row_label(v2rayrust::editor::Row::PluginOpts),
                                    &mut self.edit_plugin_opts,
                                    "tls;host=example.com;path=/ws",
                                    470.0,
                                );
                            });
                            ui.add_space(6.0);
                            Self::paragraph(
                                ui,
                                "A shadowsocks server has no TLS of its own. v2ray-plugin carries the stream inside a WebSocket: tls switches TLS on, host is the Host header and the TLS name together, path is the WebSocket path, and mux=0 turns the plugin's own multiplexing off. Leave both fields empty for a plain shadowsocks server.",
                                9.5,
                                self.pal.dim_text,
                            );
                            ui.add_space(8.0);
                        }
                        // only the fields that mean something for the chosen
                        // transport are shown, so a tcp server never asks for a
                        // ws path and a plain one never asks for a fingerprint
                        heading(ui, "TRANSPORT");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            combo_w(
                                ui,
                                "Transport",
                                &mut self.edit_network,
                                "edit_network",
                                &["tcp", "ws", "grpc", "h2", "httpupgrade"],
                                220.0,
                            );
                            if self.edit_network == "grpc" {
                                field_w(
                                    ui,
                                    "Service name",
                                    &mut self.edit_service,
                                    "the gRPC service name",
                                    240.0,
                                );
                            } else if self.edit_network == "ws" || self.edit_network == "h2" {
                                field_w(ui, "Path", &mut self.edit_path, "/the path", 230.0);
                            }
                        });
                        if self.edit_network == "ws" || self.edit_network == "h2" {
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                field_w(
                                    ui,
                                    "Host header",
                                    &mut self.edit_host,
                                    "the Host the server expects",
                                    330.0,
                                );
                            });
                        }
                        ui.add_space(8.0);
                        heading(ui, "TLS");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            combo_w(
                                ui,
                                "TLS",
                                &mut self.edit_security,
                                "edit_security",
                                &["none", "tls", "reality"],
                                200.0,
                            );
                            if self.edit_security != "none" {
                                field_w(
                                    ui,
                                    "SNI",
                                    &mut self.edit_sni,
                                    "the name the server presents",
                                    260.0,
                                );
                            }
                        });
                        if self.edit_security != "none" {
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                combo_w(
                                    ui,
                                    "Fingerprint",
                                    &mut self.edit_fp,
                                    "edit_fp",
                                    &[
                                        "none",
                                        "chrome",
                                        "firefox",
                                        "safari",
                                        "ios",
                                        "android",
                                        "edge",
                                        "360",
                                        "qq",
                                        "random",
                                        "randomized",
                                    ],
                                    230.0,
                                );
                                combo_w(
                                    ui,
                                    "ALPN",
                                    &mut self.edit_alpn,
                                    "edit_alpn",
                                    &["none", "h2", "http/1.1", "h2,http/1.1"],
                                    230.0,
                                );
                            });
                            // the note under the pair, at the weight of a note:
                            // it explains the two controls above it, it is not a
                            // field of its own
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(
                                    tr("none = no list of our own. A fingerprint sends its own list, and WebSocket always speaks HTTP/1.1."),
                                )
                                .size(px(9.5))
                                .color(self.pal.dim_text),
                            );
                            if self.edit_network == "ws" && !self.edit_fp.trim().is_empty() {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(
                                        tr("With a fingerprint set, the WebSocket request carries the browser headers Xray sends, so the server sees the same request v2rayN sends."),
                                    )
                                    .size(px(9.5))
                                    .color(self.pal.dim_text),
                                );
                            }
                        }
                        // ---- how the tunnel carries streams, which is a
                        // different question from how it connects: mux and
                        // fragment were on the old hand-placed form and fell
                        // out of the table, so the save was writing "off" for
                        // both without a control to turn either on
                        let mux = has(v2rayrust::editor::Row::Mux);
                        let fragment = has(v2rayrust::editor::Row::Fragment);
                        if mux || fragment {
                            heading(ui, "STREAMS");
                        }
                        if mux {
                            ui.checkbox(
                                &mut self.edit_mux,
                                RichText::new(v2rayrust::lang::tr_any_shaped(
                                    v2rayrust::editor::row_label(v2rayrust::editor::Row::Mux),
                                ))
                                .size(px(12.0))
                                .color(self.pal.text),
                            );
                            Self::paragraph(
                                ui,
                                "Several streams share one connection to the server. Turn it on if the server asks for it, or if the server drops connections when there are many: a server that does not carry it accepts the connection and then kills every stream inside it.",
                                9.5,
                                self.pal.dim_text,
                            );
                            ui.add_space(6.0);
                        }
                        if fragment {
                            ui.checkbox(
                                &mut self.edit_fragment,
                                RichText::new(v2rayrust::lang::tr_any_shaped(
                                    v2rayrust::editor::row_label(v2rayrust::editor::Row::Fragment),
                                ))
                                .size(px(12.0))
                                .color(self.pal.text),
                            );
                            Self::paragraph(
                                ui,
                                "Splits the first TLS packet so a middlebox that inspects it sees less. Off unless the server or the network in front of it needs it.",
                                9.5,
                                self.pal.dim_text,
                            );
                            ui.add_space(6.0);
                        }
                        if !self
                            .st
                            .servers
                            .get(self.edit_idx)
                            .map(|s| s.raw.trim().is_empty())
                            .unwrap_or(true)
                        {
                            ui.add_space(2.0);
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(crate::t("Show QR")).size(px(11.5)).color(self.pal.text))
                                        .fill(self.pal.card_hi)
                                        .rounding(Rounding::same(6.0)),
                                )
                                .on_hover_text(Self::tip(ui, "Show this server's share link as a QR code, for another device."))
                                .clicked()
                            {
                                self.open_qr(ui.ctx());
                            }
                        }
                        ui.add_space(12.0);

                        });
                    });
                    if ctx.input(|i| i.viewport().close_requested()) {
                        close = true;
                    }
                });
                if save_clicked {
                    self.save_edited_server();
                }
                if cancel_clicked {
                    self.dialog = Dialog::None;
                    self.dialog_error = None;
                }
                if close {
                    self.dialog = Dialog::None;
                    self.dialog_error = None;
                }
                if self.qr_open {
                    if let Some(tex) = &self.qr_tex {
                        let mut qopen = true;
                        egui::Window::new(tr("QR"))
                            .collapsible(false)
                            .resizable(false)
                            .open(&mut qopen)
                        .max_height(bound)
                            .show(ctx, |ui| {
                                ui.image(egui::load::SizedTexture::new(
                                    tex.id(),
                                    egui::vec2(240.0, 240.0),
                                ));
                                ui.label(
                                    RichText::new(crate::t("Scan this with the other device to add the same server."))
                                        .size(px(10.5))
                                        .color(self.pal.muted),
                                );
                            });
                        if !qopen {
                            self.qr_open = false;
                        }
                    }
                }
            }
            Dialog::Delete => {
                let mut open = true;
                let name = self.st.current().map(|s| s.name.clone()).unwrap_or_default();
                egui::Window::new(tr("Delete server"))
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut open)
                .max_height(bound)
                    .show(ctx, |ui| {
                        ui.set_opacity(0.4 + 0.6 * t);
                        ui.label(
                            RichText::new(trf("Remove {} from the list?", &[&format!("\"{}\"", name)]))
                                .size(px(12.5))
                                .color(self.pal.text),
                        );
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(crate::t("Delete")).size(px(12.5)).color(self.pal.on_accent))
                                        .fill(self.pal.err)
                                        .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                            {
                                if self.st.selected < self.st.servers.len() {
                                    self.st.servers.remove(self.st.selected);
                                }
                                if self.st.selected >= self.st.servers.len() {
                                    self.st.selected = self.st.servers.len().saturating_sub(1);
                                }
                                self.sel.prune(self.st.servers.len());
                                self.save();
                                self.dialog = Dialog::None;
                            }
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(crate::t("Cancel")).size(px(12.5)).color(self.pal.muted))
                                        .fill(self.pal.card_hi)
                                        .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                            {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
                if !open {
                    self.dialog = Dialog::None;
                }
            }

            Dialog::Insecure => {
                let mut open = true;
                egui::Window::new(tr("Certificate check"))
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut open)
                    .default_width(440.0)
                    .max_height(bound)
                    .show(ctx, |ui| {
                        ui.set_opacity(0.4 + 0.6 * t);
                        Self::paragraph(
                            ui,
                            &v2rayrust::cert::confirmation_all(),
                            12.0,
                            self.pal.text,
                        );
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(tr("Turn the check off for every server"))
                                            .size(px(11.5))
                                            .color(self.pal.on_accent),
                                    )
                                    .fill(self.pal.accent)
                                    .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                            {
                                self.st.allow_insecure = true;
                                self.st.insecure_confirmed = true;
                                self.log(v2rayrust::cert::turned_off_line());
                                self.save_due = Some(std::time::Instant::now());
                                self.dialog = Dialog::None;
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(tr("Keep the check"))
                                            .size(px(11.5))
                                            .color(self.pal.text),
                                    )
                                    .fill(self.pal.card_hi)
                                    .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                            {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
                if !open {
                    self.dialog = Dialog::None;
                }
            }
            Dialog::Share => {
                let mut open = true;
                let n = self.selected_servers_in_order().len();
                egui::Window::new(tr("Share"))
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut open)
                    .default_width(420.0)
                    .max_height(bound)
                    .show(ctx, |ui| {
                        ui.set_opacity(0.4 + 0.6 * t);
                        ui.label(
                            RichText::new(trf("{} selected", &[&n]))
                                .size(px(12.5))
                                .color(self.pal.text),
                        );
                        ui.add_space(10.0);
                        // Normal: the plain links, one per line, which is what
                        // the recipient's own importer already reads.
                        let last_locked = self.st.share_locked;
                        let (normal_fill, normal_col) = if last_locked {
                            (self.pal.card_hi, self.pal.text)
                        } else {
                            (self.pal.accent, self.pal.on_accent)
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr("Normal"))
                                        .size(px(12.0))
                                        .color(normal_col),
                                )
                                .fill(normal_fill)
                                .rounding(Rounding::same(7.0))
                                .min_size(egui::vec2(110.0, 28.0)),
                            )
                            .clicked()
                        {
                            self.share_selected(false);
                            self.dialog = Dialog::None;
                        }
                        ui.label(
                            RichText::new(tr("Copy the links as they are, one per line."))
                                .size(px(10.5))
                                .color(self.pal.muted),
                        );
                        ui.add_space(12.0);
                        // Locked is named where he said the choice belongs, and
                        // disabled because the format does not exist yet: a
                        // button that copied plain links under the word
                        // "locked" would be worse than no button at all.
                        let (locked_fill, locked_col) = if last_locked {
                            (self.pal.accent, self.pal.on_accent)
                        } else {
                            (self.pal.card_hi, self.pal.text)
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr("Locked")).size(px(12.0)).color(locked_col),
                                )
                                .fill(locked_fill)
                                .rounding(Rounding::same(7.0))
                                .min_size(egui::vec2(110.0, 28.0)),
                            )
                            .clicked()
                        {
                            self.share_selected(true);
                            self.dialog = Dialog::None;
                        }
                        ui.label(
                            RichText::new(tr("The recipient needs this app to open a locked link. The address is hidden on screen, and the link itself still carries it."))
                                .size(px(10.5))
                                .color(self.pal.muted),
                        );
                        ui.add_space(10.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(crate::t("Close")).size(px(12.0)).color(self.pal.muted),
                                )
                                .fill(self.pal.card_hi)
                                .rounding(Rounding::same(7.0)),
                            )
                            .clicked()
                        {
                            self.dialog = Dialog::None;
                        }
                    });
                if !open {
                    self.dialog = Dialog::None;
                }
            }

            Dialog::DeleteMany => {
                let mut open = true;
                let doomed = self.ms_delete_list();
                let n = doomed.len();
                egui::Window::new(tr("Delete servers"))
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut open)
                .max_height(bound)
                    .show(ctx, |ui| {
                        ui.set_opacity(0.4 + 0.6 * t);
                        ui.label(
                            RichText::new(if n == 1 {
                                trf("Remove {} server from the list?", &[&n])
                            } else {
                                trf("Remove {} servers from the list?", &[&n])
                            })
                            .size(px(12.5))
                            .color(self.pal.text),
                        );
                        if self.sel.len() > n {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(
                                    tr("The server the tunnel is using stays: disconnect first to remove it."),
                                )
                                .size(px(11.5))
                                .color(self.pal.muted),
                            );
                        }
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(crate::t("Delete")).size(px(12.5)).color(self.pal.on_accent),
                                    )
                                    .fill(self.pal.err)
                                    .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                            {
                                // highest index first, so the lower ones keep
                                // their places while the list shrinks
                                let mut gone = 0usize;
                                for i in doomed.iter().rev() {
                                    if *i < self.st.servers.len() {
                                        self.st.servers.remove(*i);
                                        gone += 1;
                                    }
                                }
                                if self.st.selected >= self.st.servers.len() {
                                    self.st.selected =
                                        self.st.servers.len().saturating_sub(1);
                                }
                                self.ms_clear();
                                self.save();
                                self.log(format!(
                                    "Removed {gone} server{} from the list.",
                                    if gone == 1 { "" } else { "s" }
                                ));
                                self.dialog = Dialog::None;
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(crate::t("Cancel")).size(px(12.5)).color(self.pal.muted),
                                    )
                                    .fill(self.pal.card_hi)
                                    .rounding(Rounding::same(7.0)),
                                )
                                .clicked()
                            {
                                self.dialog = Dialog::None;
                            }
                        });
                    });
                if !open {
                    self.dialog = Dialog::None;
                }
            }

            Dialog::None => {}
        }
    }

    pub(crate) fn open_edit(&mut self) {
        let i = self.st.selected.min(self.st.servers.len().saturating_sub(1));
        let Some(srv) = self.st.servers.get(i).cloned() else {
            return;
        };
        if srv.locked {
            // there is nothing here the user may change: the address is not his
            // to see, and every other field would let him rebuild it
            self.notice = Some(trf(
                "{} was shared with its address hidden, so it cannot be edited. Delete it and add another if it stops working.",
                &[&srv.name],
            ));
            self.dialog = Dialog::None;
            return;
        }
        self.edit_idx = i;
        self.edit_name = srv.name.clone();
        self.edit_addr = srv.address.clone();
        self.edit_port = srv.port.to_string();
        self.edit_uuid = v2rayrust::editor::load(&srv);
        self.edit_method = srv.method.clone();
        self.edit_plugin = srv.plugin.clone();
        self.edit_plugin_opts = srv.plugin_opts.clone();
        self.edit_flow = srv.flow.clone();
        self.edit_alter = srv.alter_id.to_string();
        self.edit_path = srv.path.clone();
        self.edit_host = srv.host.clone();
        self.edit_network = if srv.network.is_empty() { "tcp".to_string() } else { srv.network.clone() };
        self.edit_service = srv.service_name.clone();
        self.edit_security = match srv.security.as_str() {
            "tls" => "tls".to_string(),
            "reality" => "reality".to_string(),
            // a trojan server with nothing saved yet is TLS: the form shows what
            // the config will do, not a blank that saves as plaintext
            "" if v2rayrust::link::tls_implied(&srv.protocol) => "tls".to_string(),
            _ => "none".to_string(),
        };
        self.edit_sni = srv.sni.clone();
        self.edit_fp = srv.fingerprint.clone();
        self.edit_alpn = srv.alpn.clone();
        self.edit_mux = srv.mux;
        self.edit_fragment = srv.fragment;
        self.dialog = Dialog::Edit;
        self.dialog_error = None;
    }

    /// Write the form's values into the server it was opened on.
    ///
    /// Called from the Save button in the window's own bottom bar. Everything
    /// is checked before it is written: the address, the port, and the secret
    /// the protocol keeps.
    pub(crate) fn save_edited_server(&mut self) {

let addr = self.edit_addr.trim().to_string();
let port: u16 = self.edit_port.trim().parse().unwrap_or(0);
if addr.is_empty() {
    self.dialog_error = Some("Address cannot be empty.".into());
} else if port == 0 {
    self.dialog_error =
        Some("Port must be a number between 1 and 65535.".into());
} else {
    let idx = self.edit_idx;
    let name = self.edit_name.trim().to_string();
    let uuid = self.edit_uuid.trim().to_string();
    let method = self.edit_method.trim().to_string();
    let path = self.edit_path.trim().to_string();
    let host = self.edit_host.trim().to_string();
    let network = self.edit_network.trim().to_string();
    let service = self.edit_service.trim().to_string();
    let security = self.edit_security.trim().to_string();
    let sni = self.edit_sni.trim().to_string();
    let fp = self.edit_fp.trim().to_string();
    let alpn = self.edit_alpn.trim().to_string();
    // The server as it will be saved, checked before it
    // is saved: the same call the import path and connect()
    // make, so a transport this core cannot carry is refused
    // here, where the user can still change it, instead of
    // at the next connection attempt.
    // The secret its protocol keeps is not
    // optional: a trojan server saved without
    // its password is a server that cannot
    // connect, and the empty field looks filled
    // because it shows a hint.
    let protocol_now = self
        .st
        .servers
        .get(idx)
        .map(|s| s.protocol.clone())
        .unwrap_or_default();
    let missing =
        v2rayrust::editor::missing_secret(&protocol_now, &uuid);
    if let Some(what) = missing {
        let what: &dyn std::fmt::Display = &what;
        self.dialog_error = Some(trf(
            "This server needs its {} before it can be saved.",
            &[what],
        ));
    } else if let Some(existing) = self.st.servers.get(idx).cloned() {
        let mut cand = existing;
        if !name.is_empty() {
            cand.name = name;
        }
        cand.address = addr;
        cand.port = port;
        // the secret goes to the field this
        // protocol keeps, and nowhere else
        v2rayrust::editor::store(&mut cand, &uuid);
        if v2rayrust::editor::needs_method(&cand.protocol) {
            cand.method = method;
            cand.plugin = self.edit_plugin.trim().to_string();
            cand.plugin_opts = self.edit_plugin_opts.trim().to_string();
        }
        cand.path = path;
        cand.host = host;
        cand.network = if network.is_empty() { "tcp".to_string() } else { network };
        cand.service_name = service;
        // Trojan has no plaintext mode: its first bytes are a hashed password
        // and a CONNECT request inside a TLS session, so a trojan server saved
        // with an empty TLS field became "none" and its outbound carried no TLS
        // block at all - a config the server can only drop. The link parser has
        // always defaulted trojan to TLS; this is the same rule on the form.
        let default_security = if v2rayrust::link::tls_implied(&cand.protocol) {
            "tls"
        } else {
            "none"
        };
        cand.security = if security.is_empty() {
            default_security.to_string()
        } else {
            security
        };
        cand.sni = sni;
        cand.fingerprint = fp;
        cand.alpn = alpn;
        cand.mux = self.edit_mux;
        cand.fragment = self.edit_fragment;
        cand.flow = self.edit_flow.trim().to_string();
        cand.alter_id = self.edit_alter.trim().parse().unwrap_or(0);
        // and nothing the protocol does not use
        // is carried over from what was there
        v2rayrust::editor::clear_unused(&mut cand);
        // A shadowsocks server's transport and TLS are a reading of its plugin
        // options, and the form has just rewritten them: read them back here, so
        // the row and the config agree the moment the form is saved.
        cand.sync_plugin();
        match vpn::check_supported(&cand, self.mode) {
            Ok(()) => {
                // these fields are now the source of truth
                cand.raw.clear();
                self.st.servers[idx] = cand;
                self.latency = None;
                self.dialog = Dialog::None;
                self.dialog_error = None;
                self.log("Server updated.");
                self.save();
            }
            Err(e) => self.dialog_error = Some(e),
        }
    }
}

    }

}
