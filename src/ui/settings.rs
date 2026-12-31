//! The Settings page, the start-with-Windows switch and the diagnostics bundle.

use crate::*;
use crate::ui::{tr, trf};
use eframe::egui;
use egui::{Align2, FontId, RichText, Rounding, Stroke, TextStyle};
use std::path::PathBuf;
use v2rayrust::core_proc::{self};
use v2rayrust::store::{self};
use v2rayrust::theme::Pal;
use v2rayrust::vpn::{self, Mode};

impl App {


    // ---------------------------------------------------------------------
    // The page's shapes: one card per group, one line per setting.
    // ---------------------------------------------------------------------

    /// A line across the card: the seam under a heading, and between rows.
    /// One line laid out in the reading direction, with a height of its own.
    /// `with_layout` claims every pixel left on the page, which would push the
    /// rest of the card off the bottom: this asks for exactly one line.
    pub(crate) fn lead_row(ui: &mut egui::Ui, h: f32, add: impl FnOnce(&mut egui::Ui)) {
        v2rayrust::page::lead_row(ui, h, add);
    }

    // One argument per thing the row draws, deliberately: a struct here would be
    // one more place to forget a field when a setting gains a part, and every
    // caller would carry it for the two rows that use it.


/// The colour editor: every colour the window draws with, under its own
    /// heading, with a picker per row, the value it holds now, how readable it
    /// is on the page and the card, and a way back to the theme's own colour.
    /// Above the list, a preview drawn with the colours as they stand, so a
    /// change is judged on the thing it lands on rather than on a swatch.
    /// The row that says which screen the preview shows. It is drawn above the
    /// scrolling part of the window, so it stays put while he scrolls a long
    /// list of colours: the one control that says what he is looking at cannot
    /// be the thing that scrolls away.
    /// The picker for one row, drawn under that row.
    ///
    /// It edits the role it is drawn under and nothing else: the target is the
    /// row, so there is no second place for the editor to disagree with the
    /// selection, and the list does not move under his pointer while he drags.


    pub(crate) fn colour_editor(&mut self, ui: &mut egui::Ui, p: &Pal) {
        // Which group of colours the list shows, and the preview above it: two
        // rows of tabs, because 48 rows and four screens in one column is a
        // wall, not an editor.
        v2rayrust::page::preview::colour_preview(
            ui,
            p,
            &mut self.colour_view,
            &mut self.colour_pick,
            &mut self.colour_group,
        );
        v2rayrust::page::settings::hairline(ui, p);
        // One way back for the whole set, and it says how many colours are his.
        let changed = self.st.theme_overrides.len();
        if changed > 0 {
            let hint = v2rayrust::lang::trf("{} set by you", &[&changed]);
            let mut go = false;
            v2rayrust::page::settings::row(
                ui,
                p,
                "Reset all",
                Some(&hint),
                "Every colour goes back to the theme's own values. The theme itself does not change.",
                150.0,
                |ui, cr| {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cr));
                    go = child
                        .button(RichText::new(v2rayrust::lang::tr("Reset all")).size(px(12.0)))
                        .clicked();
                    go
                },
            );
            if go {
                self.reset_colours();
            }
        }
        // The picker is not a panel above the list any more. It is drawn under
        // the row it edits, inside the same block, so the thing being changed
        // and the thing changing it are one object on the page rather than two
        // that only agree by name. `colour_pick` is the one owner of which row
        // that is.
        let group_now = self.colour_group.min(Pal::GROUPS.len() - 1);
        ui.add_space(6.0);
        // the groups as tabs, one at a time
        let mut group = group_now;
        ui.add_space(8.0);
        // What to press, on the page, once: the swatch is a button and the
        // outline is a selection, and neither said so on its own.
        ui.label(
            RichText::new(v2rayrust::lang::tr(
                "Press a colour to change it. The outlined row is the one you picked in the preview.",
            ))
            .size(px(10.5))
            .color(p.muted),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            for (i, (name, _)) in Pal::GROUPS.iter().enumerate() {
                let on = group == i;
                let b = egui::Button::new(
                    RichText::new(v2rayrust::lang::tr_any_shaped(name))
                        .size(px(10.5))
                        .color(if on { p.on_accent } else { p.text }),
                )
                .fill(if on { p.accent } else { p.card_hi })
                .rounding(Rounding::same(5.0));
                if ui.add(b).clicked() {
                    group = i;
                }
            }
        });
        self.colour_group = group;
        for (group_index, (group_name, roles)) in Pal::GROUPS.iter().enumerate() {
            if group_index != self.colour_group {
                continue;
            }
            v2rayrust::page::settings::hairline(ui, p);
            ui.add_space(6.0);
            Self::lead_row(ui, 0.0, |ui| {
                ui.label(
                    RichText::new(v2rayrust::lang::tr_any_shaped(group_name))
                        .size(px(11.0))
                        .strong()
                        .color(p.muted),
                );
            });
            for role in roles.iter() {
                let cur = p.get(role).unwrap_or(p.text);
                let mine = self.overridden(role);
                let ratio = p.reads(role).unwrap_or(0.0);
                let hex = v2rayrust::theme::hex_of(cur);
                let surface = Pal::is_surface(role);
                let hint = if surface && ratio < 4.5 {
                    format!("{hex}  ·  {ratio:.1}  ·  {}", v2rayrust::lang::tr("the text on it is hard to read"))
                } else if surface {
                    format!("{hex}  ·  {ratio:.1}  ·  {}", v2rayrust::lang::tr("the text on it"))
                } else if ratio < 4.5 {
                    format!(
                        "{hex}  ·  {ratio:.1}  ·  {}",
                        v2rayrust::lang::tr("hard to read on the page or the card")
                    )
                } else if mine {
                    format!("{hex}  ·  {ratio:.1}  ·  {}", v2rayrust::lang::tr("set by you"))
                } else {
                    format!("{hex}  ·  {ratio:.1}")
                };
                let selected = self.colour_pick.as_deref() == Some(*role);
                // One short row: the colour, its name, what it is worth, and the
                // way back to the theme's value. The old row left a label column
                // and pushed the swatch to the far edge, which read as three
                // columns of nothing.
                let full = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(full, 30.0),
                    egui::Sense::click(),
                );
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                if selected {
                    ui.painter().rect_filled(rect, Rounding::same(6.0), p.card);
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(rect.min, egui::vec2(2.5, rect.height())),
                        Rounding::same(2.0),
                        p.accent,
                    );
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, Rounding::same(6.0), p.card_hi);
                }
                let sw = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 12.0, rect.center().y - 9.0),
                    egui::vec2(34.0, 18.0),
                );
                ui.painter().rect_filled(sw, Rounding::same(4.0), cur);
                ui.painter().rect_stroke(sw, Rounding::same(4.0), Stroke::new(1.0_f32, p.border));
                ui.painter().text(
                    egui::pos2(sw.right() + 10.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    role,
                    FontId::proportional(px(11.5)),
                    p.text,
                );
                ui.painter().text(
                    egui::pos2(sw.right() + 130.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    &hint,
                    FontId::proportional(px(10.0)),
                    p.muted,
                );
                if mine {
                    let back = egui::Rect::from_min_size(
                        egui::pos2(rect.right() - 58.0, rect.center().y - 9.0),
                        egui::vec2(50.0, 18.0),
                    );
                    let b = ui.put(
                        back,
                        egui::Button::new(
                            RichText::new(v2rayrust::lang::tr("Reset")).size(px(10.0)),
                        )
                        .rounding(Rounding::same(4.0)),
                    );
                    if b.clicked() {
                        self.reset_colour(role);
                    }
                }
                if resp.clicked() {
                    v2rayrust::page::settings::pick_role(role, &mut self.colour_pick, &mut self.colour_group);
                }
                // The picker, in the flow, directly under the row it edits and
                // marked with the same accent edge: the list does not move under
                // his pointer and the eye does not have to match a name in a
                // panel above to a row below.
                if selected {
                    v2rayrust::page::settings::picker_under_row(self, ui, p, role);
                }
            }
        }
        // The colours the window makes out of the roles above. They are on the
        // page so the set is complete, and they are read-only because they are
        // not a choice: each one is a role at a fraction of itself, or one role
        // laid over another, and it moves when the role it comes from moves.
        v2rayrust::page::settings::hairline(ui, p);
        ui.add_space(6.0);
        Self::lead_row(ui, 0.0, |ui| {
            ui.label(
                RichText::new(v2rayrust::lang::tr("Derived from these"))
                    .size(px(11.0))
                    .strong()
                    .color(p.muted),
            );
        });
        for (name, made) in v2rayrust::page::settings::derived_colours(p) {
            let hex = v2rayrust::theme::hex_of(made);
            let hint = format!(
                "{hex}  ·  {follows}",
                follows =
                    v2rayrust::lang::tr("follows the colours above, not a setting of its own")
            );
            v2rayrust::page::settings::row(ui, p, name, Some(&hint), "", 168.0, |ui, cr| {
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cr));
                child.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (swatch, _) =
                        ui.allocate_exact_size(egui::vec2(20.0, 14.0), egui::Sense::hover());
                    ui.painter().rect_filled(swatch, Rounding::same(3.0), made);
                    ui.label(
                        RichText::new(v2rayrust::lang::tr("read-only"))
                            .size(px(10.0))
                            .color(p.muted),
                    );
                });
                false
            });
        }
    }

    /// The search box, drawn by the library so the page drawn offscreen has it.
    pub(crate) fn settings_search(&mut self, ui: &mut egui::Ui, p: &Pal) {
        v2rayrust::page::settings::settings_search(ui, p, &mut self.settings_query);
    }

    pub(crate) fn draw_settings(&mut self, ui: &mut egui::Ui) {
        let ads_before = self.st.ads_url.clone();
        let p = self.pal;
        let mut dirty = false;
        let q = self.settings_query.clone();
        ui.data_mut(|d| d.insert_temp(egui::Id::new("settings_query"), q.clone()));
        // The page above this one already scrolls it: Settings is a column of
        // cards like every other page, so it must not open a second scroll area
        // inside the page's.
        let _ = ui.scope(|ui| {
            ui.add_space(6.0);
            self.settings_search(ui, &p);
            ui.add_space(18.0);

            // ---- Interface: the three things he changes without thinking.
            if v2rayrust::page::settings::section_on(&q, "Connection") {
                // The chip reads the same predicate the rest of the window reads:
                // a setting that is on with nothing in the firewall is not green,
                // whatever the mode says. `ks_in_force` is the count the arming
                // plan returned, not a live query, so this costs nothing per frame.
                let ks_chip = match v2rayrust::ksstate::chip(
                    // while an arm is on a worker the switch reads off, and the
                    // chip must not promise more than the row does
                    v2rayrust::flow::ks_shown(self.st.kill_switch, self.ks_pending_on),
                    self.ks_in_force(),
                    self.ks_reduced,
                    self.mode == Mode::Vpn,
                ) {
                    v2rayrust::ksstate::Chip::Off => ("kill switch off", ChipTone::Neutral),
                    v2rayrust::ksstate::Chip::NewOnly => {
                        // armed, but covering new connections only: he chose
                        // fail-closed, so this is a smaller promise and it is said
                        // here, where the switch's own state already shows
                        ("armed · new connections only", ChipTone::Warn)
                    }
                    v2rayrust::ksstate::Chip::Armed => ("armed · kill switch", ChipTone::Ok),
                    v2rayrust::ksstate::Chip::VpnOnly => ("armed · VPN mode only", ChipTone::Err),
                    v2rayrust::ksstate::Chip::NotArmed => ("on · not in the firewall", ChipTone::Err),
                };
                let insecure = self.st.allow_insecure || self.st.allow_insecure_ciphers;
                let mut chips: Vec<(&str, ChipTone)> = vec![ks_chip, ("gvisor", ChipTone::Neutral)];
                if insecure {
                    chips.push(("insecure allowed", ChipTone::Warn));
                }
                v2rayrust::page::settings::group(ui, &p, "Connection", &chips, |ui| {
                    // The row reads off until an arm's filters are actually in
                    // the firewall: a switch that says on while nothing is armed
                    // is worse than the freeze it used to cost.
                    let was_kill = v2rayrust::flow::ks_shown(
                        self.st.kill_switch,
                        self.ks_pending_on,
                    );
                    let mut shown = was_kill;
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "Kill switch",
                        Some("Block traffic if the tunnel drops. A crash of this app drops the block with it, so a crash leaves the machine unprotected."),
                        "Off is the normal setting. With it on, a tunnel that drops takes the machine offline instead of letting traffic out unguarded. What still gets out is only what the tunnel needs: its connection to your server, and name lookups to the DNS servers this PC is set to use - permitted by address, because Windows cannot tell the filter which program sent a packet. Local housekeeping stays allowed too, and none of it leaves the local network: loopback, the link-local ranges, DHCP on ports 67 and 68, and mDNS on 5353. The block belongs to this program: close the app and it is gone.",
                        &mut shown,
                    );
                    if self.st.kill_switch && self.ks_reduced {
                        ui.label(
                            RichText::new(v2rayrust::lang::tr(
                                "The switch is covering new connections only: the server's address could not be resolved before connecting, so a connection that was already open is not held back.",
                            ))
                            .size(px(11.0))
                            .color(p.warn),
                        );
                    }
                    if shown != was_kill {
                        use v2rayrust::flow::KsToggle;
                        match v2rayrust::flow::on_kill_switch_toggle(
                            shown,
                            self.state.phase == Phase::Idle,
                            self.ks_pending_on,
                        ) {
                            KsToggle::ArmOnWorker => {
                                v2rayrust::gaps::note("kill switch turned on");
                                self.st.kill_switch = true;
                                // the arm is for the server the tunnel is on, which
                                // is not the selection when a paste moved it
                                match self.state.identity(self.st.current()).cloned() {
                                    Some(srv) => {
                                        // the arm opens a firewall session and
                                        // adds every filter: a worker, never this
                                        // frame
                                        self.ks_pending_on = true;
                                        self.start_rearm(&srv, crate::session::RearmKind::Toggled);
                                    }
                                    // no server to arm for: the connect will
                                    None => self.ks_pending_on = false,
                                }
                            }
                            KsToggle::SaveForConnect => {
                                self.st.kill_switch = true;
                            }
                            KsToggle::Disarm => {
                                v2rayrust::gaps::note("kill switch turned off");
                                self.st.kill_switch = false;
                                self.ks_pending_on = false;
                                // the switch takes the filters off at once, not
                                // at the next connect; deleting them is cheap
                                // enough to do in this frame
                                self.disarm_kill_switch();
                            }
                            KsToggle::Ignore => {}
                        }
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    let was_fail_closed = self.st.fail_closed;
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "Fail closed",
                        Some("Keep blocking if the core dies."),
                        "Off is the normal setting, and it is what the app has always done: a dead tunnel releases the filters, so the machine goes back to its ordinary network. On is for someone who would rather have no network than an unguarded one: the window then says traffic is blocked and offers Retry and Disconnect. Quitting, exiting, disconnecting and a crash all still release the filters - the crash case because the filters live in a session Windows tears down with the process.",
                        &mut self.st.fail_closed,
                    );
                    if self.st.fail_closed != was_fail_closed {
                        self.log(if self.st.fail_closed {
                            "Fail closed is on: a tunnel that dies keeps the kill switch blocking."
                        } else {
                            "Fail closed is off: the filters come off with the tunnel, as before."
                        });
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    let was_ipv6 = self.st.ipv6;
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "IPv6 through the tunnel",
                        Some("Off refuses IPv6 inside the tunnel. On carries it through the server."),
                        "Off is the safe setting: with it off, no IPv6 traffic leaves this machine on a path the server does not carry. Names are answered with no IPv6 address at all, and any IPv6 traffic that reaches the tunnel is refused rather than sent - so the machine's IPv6 cannot go round the tunnel either. On means IPv6 addresses travel inside the connection to the server, which is fine for a server that only has IPv4, and slower than IPv4. Turn it on only if something you use needs IPv6. Either way it takes effect on the next connection. The address next to Home is read over IPv4 when this is off, so it is the IPv4 the tunnel uses; a dual-stack site can still show the server's own IPv6, because that is the server's outbound, not this machine's.",
                        &mut self.st.ipv6,
                    );
                    if self.st.ipv6 != was_ipv6 && self.state.phase != Phase::Idle {
                        self.log("The IPv6 setting takes effect on the next connection.");
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    let was_quic = self.st.allow_quic;
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "Allow QUIC (UDP 443)",
                        Some("Off refuses UDP 443, so browsers use TCP."),
                        "Off is the safe setting: a QUIC connection is refused with an immediate error and the browser retries the same request over TCP without any wait, so pages load the same and only the UDP path is gone. Turn it on if an app or a game that uses UDP 443 stops working. Either way it takes effect on the next connection.",
                        &mut self.st.allow_quic,
                    );
                    if self.st.allow_quic != was_quic && self.state.phase != Phase::Idle {
                        self.log("The QUIC setting takes effect on the next connection.");
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "Bypass the local network",
                        Some("Send the local network straight out instead of through the tunnel."),
                        "Send the local network straight out instead of through the tunnel.",
                        &mut self.st.bypass_lan,
                    );
                    v2rayrust::page::settings::hairline(ui, &p);
                    let was_insecure = self.st.allow_insecure;
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "Allow Insecure (TLS)",
                        Some("Connect even when the server's certificate cannot be verified."),
                        "Connect even when the server's certificate cannot be verified. Only a server you set up yourself should ever need this.",
                        &mut self.st.allow_insecure,
                    );
                    if self.st.allow_insecure && !was_insecure && !self.st.insecure_confirmed {
                        // The switch covers every server, so it is answered once
                        // for all of them: the sentence says what is given up,
                        // and he does not see it again until he turns the check
                        // back on and off again.
                        self.st.allow_insecure = false;
                        self.dialog = Dialog::Insecure;
                    } else if !self.st.allow_insecure && was_insecure {
                        // the check is back on, so the answer is forgotten and
                        // the next time he turns it off he is told again
                        self.st.insecure_confirmed = false;
                        dirty = true;
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "Allow Insecure Ciphers (TLS)",
                        Some("Also offer the static-RSA key exchange Go turns off by default."),
                        "Also offer the static-RSA key exchange that Go turns off by default.",
                        &mut self.st.allow_insecure_ciphers,
                    );
                });
                ui.add_space(18.0);
            }

            if v2rayrust::page::settings::section_on(&q, "DNS") {
                let r = v2rayrust::dns::Resolver::from_stored(&self.st.dns);
                let (active, name) = match r {
                    // Automatic is Cloudflare's DoH, and a file written before the
                    // default moved still says "auto": it reads as the machine's
                    // resolver now, so both land on the same chip.
                    v2rayrust::dns::Resolver::System | v2rayrust::dns::Resolver::Automatic => {
                        (0, "System")
                    }
                    v2rayrust::dns::Resolver::Google => (1, "Google"),
                    v2rayrust::dns::Resolver::Cloudflare => (2, "Cloudflare"),
                    v2rayrust::dns::Resolver::Custom(_) => (3, "Custom"),
                };
                v2rayrust::page::settings::group(
                    ui,
                    &p,
                    "DNS",
                    &[(name, ChipTone::Neutral)],
                    |ui| {
                        if let Some(i) = v2rayrust::page::settings::choice_row(
                            ui,
                            &p,
                            "Resolver",
                            "System asks this machine's resolver. Google and Cloudflare send the same lookups over HTTPS inside the tunnel.",
                            "seg:dns",
                            &["System", "Google", "Cloudflare", "Custom"],
                            active,
                            380.0,
                        ) {
                            self.st.dns = match i {
                                0 => "system".into(),
                                1 => "google".into(),
                                2 => "cloudflare".into(),
                                _ => {
                                    // the fields are the custom value now: what
                                    // he typed last time, or a sane start
                                    let v = if self.dns_primary.trim().is_empty() {
                                        "1.1.1.1".to_string()
                                    } else {
                                        self.dns_primary.trim().to_string()
                                    };
                                    self.dns_primary = v.clone();
                                    format!("custom:{v}")
                                }
                            };
                            self.dns_error = None;
                            dirty = true;
                        }
                        // A resolver setting is not a security choice by itself:
                        // a plain one answers with no authentication, so the page
                        // says what that means. The DoH options say nothing - they
                        // are authenticated by TLS, and a warning there would be
                        // the same lie the other way round.
                        if r.plain_line().is_some() {
                            ui.add_space(4.0);
                            Self::paragraph(
                                ui,
                                "This DNS server is not authenticated: the answer comes back with no check at all, so anyone on the network can forge it. If that matters to you, choose Google or Cloudflare, because both are encrypted.",
                                10.5,
                                p.warn,
                            );
                        }
                        // One setting, as he asked for it. Custom is the only
                        // choice that has fields, and those fields are then both
                        // what the tunnel asks and what resolves the server's
                        // name - the same two addresses, said once.
                        if active == 3 {
                            let narrow = v2rayrust::layout::row_shape(
                                ui.available_width(),
                                420.0,
                            ) == v2rayrust::layout::Shape::Stacked;
                            let mut save = false;
                            if narrow {
                                v2rayrust::page::settings::field_row(ui, 96.0, |ui, _| {
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            v2rayrust::page::settings::dns_field(ui, &p, "Primary DNS", &mut self.dns_primary, "1.1.1.1", narrow);
                                        });
                                        ui.horizontal(|ui| {
                                            v2rayrust::page::settings::dns_field(ui, &p, "Secondary DNS", &mut self.dns_secondary, "1.0.0.1", narrow);
                                            save = v2rayrust::page::settings::save_button(ui, &p);
                                        });
                                    });
                                });
                            } else {
                                v2rayrust::page::settings::field_row(ui, 44.0, |ui, _| {
                                    ui.horizontal(|ui| {
                                        v2rayrust::page::settings::dns_field(ui, &p, "Primary DNS", &mut self.dns_primary, "1.1.1.1", narrow);
                                        v2rayrust::page::settings::dns_field(ui, &p, "Secondary DNS", &mut self.dns_secondary, "1.0.0.1", narrow);
                                        save = v2rayrust::page::settings::save_button(ui, &p);
                                    });
                                });
                            }
                            if save {
                                let a = v2rayrust::dns::validate_input(&self.dns_primary);
                                let b = v2rayrust::dns::validate_server_addr(&self.dns_secondary);
                                match (a, b) {
                                    (Ok(a), Ok(b)) => {
                                        // the tunnel asks the primary, and the
                                        // server's name is resolved through both
                                        self.dns_primary = a.clone();
                                        self.dns_secondary = b.clone();
                                        self.st.dns = format!("custom:{a}");
                                        self.st.dns_primary = a;
                                        self.st.dns_secondary = b;
                                        self.dns_error = None;
                                        self.dns_pair_error = None;
                                        dirty = true;
                                    }
                                    (Err(e), _) | (_, Err(e)) => self.dns_error = Some(e),
                                }
                            }
                            if let Some(e) = &self.dns_error {
                                ui.label(RichText::new(e.clone()).size(px(11.0)).color(p.err));
                            }
                        } else {
                            // Nothing to type: the choice already says what
                            // resolves the server's name, and the page says it
                            // back so he can see it rather than trust the row.
                            let name_dns = v2rayrust::dns::server_name_dns(
                                &r,
                                &self.st.dns_primary,
                                &self.st.dns_secondary,
                            );
                            Self::paragraph(
                                ui,
                                &v2rayrust::lang::trf_plain(
                                    "The server's own name is resolved with this choice too: {}.",
                                    &[&if name_dns.is_set() {
                                        name_dns.summary()
                                    } else {
                                        v2rayrust::lang::tr("this machine's own resolver").to_string()
                                    }],
                                ),
                                10.5,
                                p.muted,
                            );
                        }
                        v2rayrust::page::settings::hairline(ui, &p);
                        let udp = self.st.dns_proto == "udp";
                        let mut udp_now = udp;
                        if v2rayrust::page::settings::toggle_row(
                            ui,
                            &p,
                            "Plain DNS over UDP",
                            Some("Ask plain resolvers over UDP instead of TCP inside the tunnel."),
                            "Ask plain resolvers over UDP instead of TCP inside the tunnel.",
                            &mut udp_now,
                        ) {
                            self.st.dns_proto =
                                if udp_now { "udp".to_string() } else { "tcp".to_string() };
                            dirty = true;
                        }
                        v2rayrust::page::settings::hairline(ui, &p);
                        dirty |= v2rayrust::page::settings::toggle_row(
                            ui,
                            &p,
                            "DNS over HTTP/3",
                            Some("Use HTTP/3 for an https resolver. Ignored for a plain address."),
                            "Use HTTP/3 for an https resolver. Ignored for a plain address.",
                            &mut self.st.dns_h3,
                        );
                        v2rayrust::page::settings::hairline(ui, &p);
                        dirty |= v2rayrust::page::settings::toggle_row(
                            ui,
                            &p,
                            "Fake IP for names",
                            Some("Answer names with a placeholder address so the tunnel carries the name itself."),
                            "Answer names with a placeholder address so the tunnel carries the name itself.",
                            &mut self.st.dns_fakeip,
                        );
                        v2rayrust::page::settings::hairline(ui, &p);
                        let was_ads = self.st.block_ads;
                        dirty |= v2rayrust::page::settings::toggle_row(
                            ui,
                            &p,
                            "Block known ad domains",
                            Some("Reject the domains in a rule set you paste below."),
                            "Reject the domains in a rule set you paste below. Nothing is shipped with the app.",
                            &mut self.st.block_ads,
                        );
                        v2rayrust::page::settings::field_row(ui, 40.0, |ui, _| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.st.ads_url)
                                    .desired_width(ui.available_width() - 8.0)
                                    .hint_text(t("https://… the address of a rule set (.srs)"))
                                    .font(TextStyle::Monospace),
                            );
                        });
                        if self.st.block_ads && !v2rayrust::vpn::valid_ads_url(&self.st.ads_url) {
                            ui.label(
                                RichText::new(t("Paste an https address for the rule set, or turn the switch off. A rule set is downloaded and parsed, so it never comes over plain http."))
                                    .size(px(10.5))
                                    .color(p.err),
                            );
                        }
                        if self.st.ads_url != ads_before {
                            dirty = true;
                        }
                        if self.st.block_ads != was_ads {
                            self.log(if self.st.block_ads {
                                "The ad list takes effect on the next connection."
                            } else {
                                "The ad list is off from the next connection."
                            });
                        }
                        // the lookup: a thing you do when a DNS setting is not
                        // behaving, so it lives here, under the settings
                        v2rayrust::page::settings::hairline(ui, &p);
                        let go = v2rayrust::page::settings::row(
                            ui,
                            &p,
                            "Look up a name",
                            Some("Ask this PC's resolver what it answers before you change anything here."),
                            "Look up a name with this PC's resolver, to see what it answers before you change anything here.",
                            96.0,
                            |ui, _cr| {
                                let busy = self.resolver_rx.is_some();
                                let label = if busy { tr("Resolving…") } else { tr("Resolve") };
                                ui.add_enabled(
                                    !busy,
                                    egui::Button::new(
                                        RichText::new(label).size(px(11.5)).color(p.on_accent),
                                    )
                                    .fill(p.accent)
                                    .rounding(Rounding::same(7.0))
                                    .min_size(egui::vec2(88.0, 26.0)),
                                )
                                .clicked()
                            }
                        );
                        if go {
                            self.start_resolver_lookup();
                        }
                        self.draw_lookup(ui);
                    },
                );
                ui.add_space(18.0);
            }

            if v2rayrust::page::settings::section_on(&q, "Appearance") {
                v2rayrust::page::settings::group(ui, &p, "Appearance", &[], |ui| {
                    let cur = Pal::index_of(&self.st.theme);
                    // the labels come from the one list the palette keeps, so a
                    // theme added there is offered here without a second edit
                    let names: Vec<&str> = Pal::NAMES.iter().map(|(_, l)| *l).collect();
                    if let Some(i) = v2rayrust::page::settings::choice_row(
                        ui,
                        &p,
                        "Theme",
                        "The switch is instant: the colours change in one frame.",
                        "seg:theme",
                        &names,
                        cur,
                        340.0,
                    ) {
                        self.set_theme(Pal::NAMES[i].0);
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    // ---- The type: the size every string is drawn at, and the
                    // face the Latin half of it is drawn in. The size is one
                    // number the font set carries, so a label, a number and a log
                    // line all move together; the family only ever changes the
                    // Latin, because the Arabic forms stay on the bundled face.
                    let size_labels = [t("Small"), t("Normal"), t("Large"), t("Largest")];
                    let cur = v2rayrust::fonts::scale_index(self.st.font_scale);
                    if let Some(i) = v2rayrust::page::settings::choice_row(
                        ui,
                        &p,
                        "Text size",
                        "One scale for every size in the window: the labels, the numbers and the log lines all move together, and the window keeps its shape. It takes effect in the frame you pick it, with no restart.",
                        "seg:fontsize",
                        &size_labels,
                        cur,
                        240.0,
                    ) {
                        self.set_font_scale(v2rayrust::fonts::SCALES[i]);
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    // Only the faces this machine passed the Arabic gate for are
                    // in this row: a face without the letter forms this window
                    // draws would turn every Arabic word into empty boxes, so it
                    // is not offered at all rather than offered and then blamed
                    // on the font.
                    let fam_names: Vec<String> = self
                        .font_families
                        .iter()
                        .map(|(_, label)| label.clone())
                        .collect();
                    let fam_labels: Vec<&str> = fam_names.iter().map(|s| s.as_str()).collect();
                    let cur = self
                        .font_families
                        .iter()
                        .position(|(id, _)| *id == self.st.font_family)
                        .unwrap_or(0);
                    if let Some(i) = v2rayrust::page::settings::choice_row(
                        ui,
                        &p,
                        "Font",
                        "The face the window draws in. Every face in this row carries the Arabic letter forms the window draws, or it is not in the row at all. Arabic still falls back to the bundled face for anything the chosen one is missing.",
                        "seg:fontface",
                        &fam_labels,
                        cur,
                        300.0,
                    ) {
                        if let Some((id, _)) = self.font_families.get(i) {
                            let id = id.clone();
                            self.set_font_family(&id);
                        }
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    let cur = match self.st.lang {
                        v2rayrust::lang::Lang::Arabic => 0,
                        v2rayrust::lang::Lang::English => 1,
                    };
                    if let Some(i) = v2rayrust::page::settings::choice_row(
                        ui,
                        &p,
                        "Language",
                        "Arabic is the default. English changes the words, not the design: the same rows, the same order, the same colours.",
                        "seg:lang",
                        &["العربية", "English"],
                        cur,
                        200.0,
                    ) {
                        self.set_lang(if i == 0 {
                            v2rayrust::lang::Lang::Arabic
                        } else {
                            v2rayrust::lang::Lang::English
                        });
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    
                    v2rayrust::page::settings::hairline(ui, &p);
                    let cur = match self.st.traffic_period_ms {
                        500 => 0,
                        2000 => 2,
                        _ => 1,
                    };
                    if let Some(i) = v2rayrust::page::settings::choice_row(
                        ui,
                        &p,
                        "Per-app refresh",
                        "How often the per-app numbers are read from the core. The day file is still written every 5 s.",
                        "seg:period",
                        &["0.5 s", "1 s", "2 s"],
                        cur,
                        210.0,
                    ) {
                        self.st.traffic_period_ms = match i {
                            0 => 500,
                            2 => 2000,
                            _ => 1000,
                        };
                        dirty = true;
                        // the running sampler keeps its old pace until the next
                        // connection, so say that instead of pretending otherwise
                        if self.state.phase != Phase::Idle {
                            self.log("Per-app refresh changed. It takes effect on the next connection.");
                        }
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
    let mut go = false;
                        let hint = v2rayrust::lang::tr(
                            "Every colour the window draws with, in its own window.",
                        );
                        v2rayrust::page::settings::row(ui, &p, "Colour editor", Some(hint), "", 200.0, |ui, cr| {
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cr));
                            go = child
                                .button(RichText::new(v2rayrust::lang::tr("Open")).size(px(12.0)))
                                .clicked();
                            go
                        });
                        if go {
                            self.colours_open = true;
                        }
});
                ui.add_space(18.0);
            }

            if v2rayrust::page::settings::section_on(&q, "Servers") {
                v2rayrust::page::settings::group(ui, &p, "Servers", &[], |ui| {
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "Update subscriptions automatically",
                        Some("Refresh each subscription on the interval its server asks for."),
                        "With this off, a subscription is downloaded only when you press Refresh in the Subscriptions window. Nothing is ever downloaded from an address you did not add.",
                        &mut self.st.auto_update_subs,
                    );
                    v2rayrust::page::settings::hairline(ui, &p);
                    // Whether the list sorts itself when a ping pass finishes.
                    // Off by default: a list that moves on its own is the kind
                    // of thing people either want or hate, and it is his list.
                    // The one switch here that exists for a measurement rather
                    // than for a preference. Off by default: it makes every
                    // connection wait longer, and it is not a fix.
                    v2rayrust::page::settings::hairline(ui, &p);
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "Wait 10 seconds for a server that does not answer",
                        Some("For testing: turns some timeouts into slow successes."),
                        "The core gives up on a connection after 6 seconds. This waits 10 instead. It is a measurement, not a fix: a run with it on and a run with it off is how a queue at the server is told apart from a hard limit there.",
                        &mut self.st.dial_timeout_10s,
                    );
                    v2rayrust::page::settings::hairline(ui, &p);
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "Sort the list by ping after a ping pass",
                        Some("On: the list switches to ping order by itself when a pass ends."),
                        "On: the server list switches to ping order by itself when a ping pass finishes. Off: it stays in the order you chose and the page offers the switch instead. Neither ever moves a row you are dragging.",
                        &mut self.st.auto_sort_ping,
                    );
                });
                ui.add_space(18.0);
            }

            if v2rayrust::page::settings::section_on(&q, "Startup") {
                let mode_chip = if self.mode == Mode::Vpn {
                    "VPN mode only"
                } else {
                    "proxy mode"
                };
                v2rayrust::page::settings::group(ui, &p, "Startup", &[(mode_chip, ChipTone::Neutral)], |ui| {
                    let was_start = self.st.start_with_windows;
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "Start with Windows",
                        None,
                        "Launch V2RayRust when you sign in to Windows.",
                        &mut self.st.start_with_windows,
                    );
                    if self.st.start_with_windows != was_start {
                        self.apply_autostart();
                    }
                    // what was registered, and what it means when Windows starts
                    // the app without anybody there to answer a prompt. The
                    // sentence does not depend on the path, and this runs on
                    // every frame the page is open, so it is not read here.
                    let plan =
                        v2rayrust::autostart::plan(self.mode == Mode::Vpn, self.elevated, "");
                    let note = if self.st.start_with_windows {
                        v2rayrust::autostart::note(self.mode == Mode::Vpn, &plan).to_string()
                    } else {
                        "Off. Nothing is added to Windows, and nothing starts on its own."
                            .to_string()
                    };
                    // what was registered is a sentence, not a value: it sits
                    // under the switch at the size of a hint
                    if let Some(e) = self.autostart_error.clone() {
                        // the tool's own words, under the switch, where he looked
                        Self::lead_row(ui, 18.0, |ui| {
                            Self::paragraph(ui, &e, 10.5, p.err);
                        });
                    }
                    Self::lead_row(ui, 18.0, |ui| {
                        Self::paragraph(ui, &note, 10.5, p.muted);
                    });
                    v2rayrust::page::settings::hairline(ui, &p);
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "Connect on launch",
                        Some("Connect to the selected server as soon as the app starts."),
                        "Connect to the selected server as soon as the app starts.",
                        &mut self.st.connect_on_launch,
                    );
                });
                ui.add_space(18.0);
            }

            if v2rayrust::page::settings::section_on(&q, "Diagnostics") {
                let log_chip = if self.st.detailed_log {
                    ("verbose · two lines per connection", ChipTone::Warn)
                } else {
                    ("errors only", ChipTone::Neutral)
                };
                v2rayrust::page::settings::group(ui, &p, "Diagnostics", &[log_chip], |ui| {
                    let was_detailed = self.st.detailed_log;
                    dirty |= v2rayrust::page::settings::toggle_row(
                        ui,
                        &p,
                        "Detailed log (troubleshooting)",
                        Some("Also write the core's per-connection lines."),
                        "Off is the normal setting, and it is what keeps the app light: with it on, the core writes two lines for every connection a program opens, which is hundreds a second while a browser is busy. Errors and warnings are written either way, so a failure is never hidden. Turn it on only when you are asked for a log.",
                        &mut self.st.detailed_log,
                    );
                    if self.st.detailed_log != was_detailed && self.state.phase != Phase::Idle {
                        self.log("The log setting takes effect on the next connection.");
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    let restore = v2rayrust::page::settings::row(
                        ui,
                        &p,
                        "Restore network",
                        Some("Put the machine's routes back the way they were."),
                        "Fix-Network.bat in the app folder does the same thing.",
                        120.0,
                        |ui, _| {
                            ui.add(
                                egui::Button::new(
                                    RichText::new(t("Restore network"))
                                        .size(px(11.5))
                                        .color(p.alert_text()),
                                )
                                .fill(p.card_hi)
                                .rounding(Rounding::same(7.0))
                                .min_size(egui::vec2(112.0, 26.0)),
                            )
                            .clicked()
                        },
                    );
                    if restore {
                        self.restore_network();
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    let check = v2rayrust::page::settings::row(
                        ui,
                        &p,
                        "Check the core",
                        Some("Compare the core in this folder with the one this build expects."),
                        "Compares the core in this folder with the core this build expects, and says which is which. Nothing is downloaded, nothing is replaced, and nothing is sent anywhere.",
                        120.0,
                        |ui, _| {
                            ui.add(
                                egui::Button::new(
                                    RichText::new(tr("Check the core")).size(px(11.5)).color(p.text),
                                )
                                .fill(p.card_hi)
                                .rounding(Rounding::same(7.0))
                                .min_size(egui::vec2(112.0, 26.0)),
                            )
                            .clicked()
                        },
                    );
                    if check {
                        self.check_core_update();
                    }
                    if let Some(v) = &self.core_version {
                        let line = trf("this folder: {}", &[&v.trim()]);
                        v2rayrust::page::settings::fact_row(ui, &p, "", &line);
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    let update = v2rayrust::page::settings::row(
                        ui,
                        &p,
                        "Update the core",
                        Some("Download the core built for this release and put it in place."),
                        "Downloads the core built for this release, checks it against the digest built into this copy, asks it for its own version and for the config this app writes, and only then puts it in place. Nothing is replaced while a connection is running.",
                        120.0,
                        |ui, _| {
                            let busy = self.core_update_rx.is_some();
                            let running = self.state.phase != Phase::Idle;
                            ui.add_enabled(
                                !busy && !running,
                                egui::Button::new(
                                    RichText::new(if busy {
                                        tr("Updating the core…")
                                    } else {
                                        tr("Update the core")
                                    })
                                    .size(px(11.5))
                                    .color(p.on_accent),
                                )
                                .fill(p.accent)
                                .rounding(Rounding::same(7.0))
                                .min_size(egui::vec2(112.0, 26.0)),
                            )
                            .clicked()
                        },
                    );
                    if update {
                        self.update_core();
                    }
                    match (&self.core_dl, &self.core_update) {
                        (Some((got, total)), _) if *total > 0 => {
                            let line = trf(
                                "Downloading the core: {} of {} MB…",
                                &[
                                    &format!("{:.1}", *got as f64 / 1_000_000.0),
                                    &format!("{:.1}", *total as f64 / 1_000_000.0),
                                ],
                            );
                            v2rayrust::page::settings::fact_row(ui, &p, "", &line);
                        }
                        (_, Some(m)) => {
                            let line = v2rayrust::lang::tr_any_shaped(m).to_string();
                            v2rayrust::page::settings::fact_row(ui, &p, "", &line);
                        }
                        _ => {}
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    let rules = v2rayrust::page::settings::row(
                        ui,
                        &p,
                        "Check the rule set for updates",
                        Some("Ask the rule set's address whether it changed."),
                        "Asks the address the rule set comes from whether it changed, and compares the answer with the last one it saw. Nothing is downloaded or replaced.",
                        200.0,
                        |ui, _| {
                            let busy = self.rx_ruleset.is_some();
                            ui.add_enabled(
                                !busy,
                                egui::Button::new(
                                    RichText::new(if busy {
                                        tr("Checking…")
                                    } else {
                                        tr("Check the rule set for updates")
                                    })
                                    .size(px(11.5))
                                    .color(p.text),
                                )
                                .fill(p.card_hi)
                                .rounding(Rounding::same(7.0))
                                .min_size(egui::vec2(190.0, 26.0)),
                            )
                            .clicked()
                        },
                    );
                    if rules {
                        self.check_ruleset_update();
                    }
                    if let Some(m) = &self.ruleset_msg {
                        let line = m.clone();
                        v2rayrust::page::settings::fact_row(ui, &p, "", &line);
                    }
                    v2rayrust::page::settings::hairline(ui, &p);
                    let core = match &self.core_version {
                        Some(v) => format!("sing-box {v}"),
                        None => "sing-box".to_string(),
                    };
                    for (k, v) in [
                        ("App", format!("V2RayRust {}", env!("CARGO_PKG_VERSION"))),
                        ("Core", core),
                        ("Adapter", vpn::TUN_NAME.to_string()),
                        ("Data folder", store::data_dir().display().to_string()),
                        ("Self-test", "V2RayRust.exe --selftest".to_string()),
                    ] {
                        v2rayrust::page::settings::fact_row(ui, &p, k, &v);
                    }
                });
                ui.add_space(18.0);
            }

            // A search that finds nothing says so, rather than showing a page
            // with nothing on it and leaving the reason to be guessed.
            if !v2rayrust::settings_search::anything(&q) {
                Self::lead_row(ui, 20.0, |ui| {
                    ui.label(
                        RichText::new(tr("Nothing matches that search."))
                            .size(px(12.0))
                            .color(p.muted),
                    );
                });
                ui.add_space(18.0);
            }
        });
        if dirty {
            self.save();
        }
    }

    /// Drop the servers this run could not read, so the file can be written
    /// again. The copy taken before this build is still on disk.
    pub(crate) fn forget_unreadable_servers(&mut self) {
        let bad = self.st.bad_servers.clone();
        self.st.servers.retain(|s| !bad.contains(&s.name));
        self.st.bad_servers.clear();
        self.st.clamp_selection();
        self.protect_state = false;
        self.notice = None;
        self.save();
        self.log(format!(
            "Removed {} server(s) this build could not read: {}. The copy from before this build is still at {}.",
            bad.len(),
            bad.join(", "),
            store::backup_path(&store::state_path()).display()
        ));
    }

    /// The "connect on launch" switch. The decision and its reason come from a
    /// pure function, so a refusal is never a guess: the line in the log says
    /// exactly why nothing was dialled.
    pub(crate) fn connect_on_launch(&mut self) {
        use v2rayrust::autostart::{self, OnLaunch};
        match autostart::on_launch(
            true,
            self.st.current().is_some(),
            self.mode == Mode::Vpn,
            self.elevated,
        ) {
            OnLaunch::Connect => {
                self.log(autostart::connect_line());
                self.connect();
            }
            OnLaunch::Skip(why) => self.log(autostart::skip_line(why)),
        }
    }

    /// Put the "start with Windows" switch into effect, or take it away. The
    /// exact words of a failure go to the log; the window gets a sentence.
    pub(crate) fn apply_autostart(&mut self) {
        let exe = v2rayrust::autostart::this_exe();
        let vpn = self.mode == Mode::Vpn;
        let wanted = self.st.start_with_windows;
        match v2rayrust::autostart::set(wanted, vpn, self.elevated, &exe) {
            Ok(line) => {
                self.autostart_error = None;
                self.log(line);
            }
            Err(e) => {
                // the switch must never read "on" while nothing is set up, and it
                // must say why: a toggle that flips back in silence is a failure
                // he cannot tell apart from his own mistake
                self.log(format!("warning: start with Windows: {e}"));
                self.notice = Some(v2rayrust::autostart::problem_sentence(wanted));
                self.autostart_error = Some(e);
                self.st.start_with_windows = !wanted;
            }
        }
    }

}

/// Everything the bundle is built from, gathered while the window draws and
/// written off it.
///
/// The bundle needs a core version probe - a process started and waited on -
/// two file reads and the day files. He presses the button when something has
/// gone wrong, and a window that stops for that is the wrong answer at the
/// worst moment: the gather below is a handful of clones, and the rest
/// happens on a thread.
pub(crate) struct Diagnostics {
    st: v2rayrust::store::AppState,
    core_path: Option<PathBuf>,
    mode: &'static str,
    elevated: bool,
    scale: f32,
    exit: Option<(String, String, String)>,
    preflight: Vec<v2rayrust::preflight::Step>,
    preflight_at: Option<String>,
    logs: core_proc::Logs,
}

impl App {
    /// The gather for one diagnostics bundle: cheap clones, taken while the
    /// window is drawing, for a write that happens on a thread.
    pub(crate) fn diagnostics_job(&self, scale: f32) -> Diagnostics {
        Diagnostics {
            st: self.st.clone(),
            core_path: self.core_path.clone(),
            mode: self.mode.label(),
            elevated: self.elevated,
            scale,
            exit: self.pub_ip.clone(),
            preflight: self.preflight_steps.clone(),
            preflight_at: self.preflight_at.clone(),
            logs: self.logs.clone(),
        }
    }
}

impl Diagnostics {
    /// Build the bundle and write it. Everything here may touch the disk or
    /// start a process: it is meant to run off the frame.
    pub(crate) fn write(self) -> Result<PathBuf, String> {
    let core = self
        .core_path
        .as_ref()
        .and_then(|p| core_proc::core_version(p))
        .unwrap_or_else(|| "(no core next to the exe)".to_string());
    let log: Vec<String> =
        self.logs.lock().map(|g| g.iter().cloned().collect()).unwrap_or_default();
    let dir = store::data_dir();
    let crash = std::fs::read_to_string(v2rayrust::crash::path()).unwrap_or_default();
    let previous = std::fs::read_to_string(dir.join("log-previous.txt")).unwrap_or_default();
    let config: serde_json::Value = v2rayrust::lockdir::last_config(&dir)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(serde_json::Value::Null);
    let mut head: Vec<(&str, String)> = vec![
        ("app", format!("V2RayRust {}", env!("CARGO_PKG_VERSION"))),
        ("core", core),
        ("mode", self.mode.to_string()),
        ("administrator", self.elevated.to_string()),
        ("dpi awareness", "per-monitor v2 (app.manifest)".to_string()),
        ("display scale", format!("{:.2}", self.scale)),
        ("os", std::env::consts::OS.to_string()),
        ("socks port", self.st.socks_port.to_string()),
        ("http port", self.st.http_port.to_string()),
        ("ipv6", self.st.ipv6.to_string()),
        ("allow quic", self.st.allow_quic.to_string()),
        ("detailed log", self.st.detailed_log.to_string()),
        ("dns", self.st.dns.clone()),
        // the address the world sees, with its family named: a bundle has to
        // answer "was that IPv4 or IPv6" without a screenshot of a website
        (
            "exit address",
            match &self.exit {
                Some((ip, _, _)) => format!(
                    "{ip} ({})",
                    if ip.contains(':') { "IPv6" } else { "IPv4" }
                ),
                None => "(not read yet)".to_string(),
            },
        ),
        // one choice, both lookups: the tunnel's DNS is `dns` above, and this
        // is what resolves the server's own name, from the same choice
        (
            "dns for the server's name",
            v2rayrust::dns::server_name_dns(
                &v2rayrust::dns::Resolver::from_stored(&self.st.dns),
                &self.st.dns_primary,
                &self.st.dns_secondary,
            )
            .summary(),
        ),
        // which resolver addresses the switch let out, so a bundle answers
        // "was DNS permitted" without a guess
        ("kill switch DNS", v2rayrust::killswitch::dns_line()),
    ];
    // What the resolver choice costs: a plain one is unauthenticated, and a
    // bundle that named it without saying so would read as a security
    // setting that had been checked.
    if let Some(line) = v2rayrust::dns::Resolver::from_stored(&self.st.dns).plain_line() {
        head.push(("resolver", line));
    }
    // a locked server's address must not go into a file he sends on
    let hidden: Vec<String> = self
        .st
        .servers
        .iter()
        .filter(|s| s.locked && !s.address.trim().is_empty())
        .map(|s| s.address.trim().to_string())
        .collect();
    // The chart's only input is the day files, so a report about the chart
    // cannot be checked without them. Fourteen days: the seven the chart
    // draws and the week before, which is what a "it changed yesterday"
    // report needs.
    let days = apps::day_totals(14)
        .iter()
        .map(|(d, dn, up)| {
            format!(
                "{d} down {dn} up {up} total {}",
                dn.saturating_add(*up)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let block = v2rayrust::preflight::block(
        &self.preflight,
        &self.preflight_at.clone().unwrap_or_else(|| "not run".to_string()),
    );
    let mux_log = v2rayrust::muxfb::read_log(
        &v2rayrust::muxfb::session_file(&store::data_dir()),
        40,
    );
    let text = v2rayrust::diagbundle::build_redacted(
        &block, &mux_log, &head, &log, &crash, &previous, &config, &days, &hidden,
    );
    let path = dir.join("diagnostics.txt");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    // The bundle has the config in it, and the config is the server's
    // credentials in clear. The bundle is what the user chose to write; the
    // running config is not needed now that it is inside it, so it does not
    // stay behind in the data folder.
    for mode in [v2rayrust::lockdir::Mode::Vpn, v2rayrust::lockdir::Mode::Proxy] {
        let _ = std::fs::remove_file(v2rayrust::lockdir::config_path(&dir, mode));
    }
    Ok(path)
    }
}

/// The window as the Settings page sees it.
///
/// Every item is a read or a call, never a draw: the page takes a `Ui` and this,
/// which is what lets it be drawn on a box with no window. A field whose change
/// has an effect behind it is a method here, so the page cannot write one and
/// skip the effect - theme, text size, font, language, the resolver and the
/// switch all go through the window's own setter.
impl v2rayrust::page::settings::SettingsHost for App {
    fn st(&mut self) -> &mut v2rayrust::store::AppState {
        &mut self.st
    }

    fn dns(&mut self) -> (&mut String, &mut String) {
        (&mut self.dns_primary, &mut self.dns_secondary)
    }

    fn dns_errors(&mut self) -> (&mut Option<String>, &mut Option<String>) {
        (&mut self.dns_error, &mut self.dns_pair_error)
    }

    fn notice(&mut self) -> &mut Option<String> {
        &mut self.notice
    }
    fn core_update(&mut self) -> &mut Option<String> {
        &mut self.core_update
    }
    fn core_dl(&mut self) -> &mut Option<(u64, u64)> {
        &mut self.core_dl
    }
    fn ruleset_msg(&mut self) -> &mut Option<String> {
        &mut self.ruleset_msg
    }
    fn settings_query(&mut self) -> &mut String {
        &mut self.settings_query
    }
    fn colours_open(&mut self) -> &mut bool {
        &mut self.colours_open
    }
    fn colour_view(&mut self) -> &mut usize {
        &mut self.colour_view
    }
    fn colour_group(&mut self) -> &mut usize {
        &mut self.colour_group
    }
    fn colour_pick(&mut self) -> &mut Option<String> {
        &mut self.colour_pick
    }

    fn pal(&self) -> Pal {
        self.pal
    }
    fn mode(&self) -> Mode {
        self.mode
    }
    fn state(&self) -> &v2rayrust::session_state::SessionState {
        &self.state
    }
    fn elevated(&self) -> bool {
        self.elevated
    }
    fn ks_pending_on(&self) -> bool {
        self.ks_pending_on
    }
    fn ks_reduced(&self) -> bool {
        self.ks_reduced
    }
    fn core_version(&self) -> Option<String> {
        self.core_version.clone()
    }
    fn font_families(&self) -> Vec<(String, String)> {
        self.font_families.clone()
    }

    fn resolver_busy(&self) -> bool {
        self.resolver_rx.is_some()
    }
    fn core_update_busy(&self) -> bool {
        self.core_update_rx.is_some()
    }
    fn ruleset_busy(&self) -> bool {
        self.rx_ruleset.is_some()
    }

    fn set_theme(&mut self, name: &str) {
        App::set_theme(self, name);
    }
    fn set_font_family(&mut self, id: &str) {
        App::set_font_family(self, id);
    }
    fn set_font_scale(&mut self, s: f32) {
        App::set_font_scale(self, s);
    }
    fn set_lang(&mut self, l: v2rayrust::lang::Lang) {
        App::set_lang(self, l);
    }
    fn save(&mut self) {
        App::save(self, );
    }
    fn apply_autostart(&mut self) {
        App::apply_autostart(self, );
    }
    fn check_core_update(&mut self) {
        App::check_core_update(self, );
    }
    fn check_ruleset_update(&mut self) {
        App::check_ruleset_update(self, );
    }
    fn update_core(&mut self) {
        App::update_core(self, );
    }
    fn start_resolver_lookup(&mut self) {
        App::start_resolver_lookup(self, );
    }
    fn disarm_kill_switch(&mut self) {
        App::disarm_kill_switch(self, );
    }
    fn restore_network(&mut self) {
        App::restore_network(self, );
    }
    fn set_colour(&mut self, role: &str, hex: &str) {
        App::set_colour(self, role, hex);
    }
    fn set_ks_pending(&mut self, v: bool) {
        self.ks_pending_on = v;
    }
    fn start_rearm_kill_switch(&mut self, srv: &v2rayrust::link::Server) {
        self.start_rearm(srv, crate::session::RearmKind::Toggled);
    }
    fn confirm_insecure(&mut self) {
        self.dialog = Dialog::Insecure;
    }
    fn ks_in_force(&self) -> bool {
        App::ks_in_force(self, )
    }
    fn log(&mut self, line: String) {
        App::log(self, line);
    }
    fn arm_server(&self) -> Option<v2rayrust::link::Server> {
        self.state.identity(self.st.current()).cloned()
    }
}
