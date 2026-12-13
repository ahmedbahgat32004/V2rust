//! The Settings page, the start-with-Windows switch and the diagnostics bundle.

use crate::*;
use crate::ui::{tr, trf};
use eframe::egui;
use egui::{Align, Align2, FontId, RichText, Rounding, Stroke, TextStyle};
use std::path::PathBuf;
use v2rayrust::core_proc::{self};
use v2rayrust::store::{self};
use v2rayrust::theme::Pal;
use v2rayrust::vpn::{self, Mode};

impl App {

    /// A section title. With the new look on it is a chip, and the chip carries
    /// the section's own state next to it, so a closed section still says what
    /// is in force. Off, it is the plain small caps line the page has always
    /// had, unchanged.
    pub(crate) fn section(
        ui: &mut egui::Ui,
        p: &Pal,
        title: &str,
        chips: &[(&str, ChipTone)],
    ) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            Self::neon_chip(ui, p, title);
            for (t, tone) in chips {
                Self::chip(ui, p, t, *tone);
            }
        });
    }

    /// A section's heading: the one place the window uses this purple.
    ///
    /// Lit rather than painted: a bright edge on a deep fill, and a wider dim
    /// stroke outside it for the glow. The colour is a palette role (`neon`), so
    /// the light theme gets the same purple at a strength that reads on white
    /// instead of a second colour that happens to look similar.
    pub(crate) fn neon_chip(ui: &mut egui::Ui, p: &Pal, text: &str) {
        let neon = p.neon;
        egui::Frame::none()
            .fill(v2rayrust::theme::tint(neon, p.bg, 0.28))
            .stroke(Stroke::new(1.0_f32, neon.gamma_multiply(0.60)))
            .rounding(Rounding::same(5.0))
            .inner_margin(egui::Margin::symmetric(8.0, 3.0))
            .show(ui, |ui| {
                let r = ui.label(
                    RichText::new(v2rayrust::lang::tr_any_shaped(text))
                        .size(11.5)
                        .strong()
                        .color(neon),
                );
                // the glow: dim, wide, and outside the chip, so the edge stays
                // the brightest thing in the row
                ui.painter().rect_stroke(
                    r.rect.expand(3.0),
                    Rounding::same(7.0),
                    Stroke::new(3.0_f32, neon.gamma_multiply(0.16)),
                );
            });
    }

    /// Does this text answer the search? See `v2rayrust::settings_search`.
    pub(crate) fn settings_hit(q: &str, text: &str) -> bool {
        v2rayrust::settings_search::hit(q, text)
    }

    /// Whether a section has anything to show for the current search.
    pub(crate) fn section_on(q: &str, name: &str) -> bool {
        v2rayrust::settings_search::section_on(q, name)
    }

    pub(crate) fn draw_settings(&mut self, ui: &mut egui::Ui) {
        let ads_before = self.st.ads_url.clone();
        let p = self.pal;
        let mut dirty = false;
        let q = self.settings_query.clone();
        ui.data_mut(|d| d.insert_temp(egui::Id::new("settings_query"), q.clone()));
        // The page above this one already scrolls it: Settings is a column of
        // cards like every other page, so it must not open a second scroll area
        // inside the page's - that is two bars on one edge and one thumb each.
        let _ = ui.scope(|ui| {
                ui.add_space(4.0);
                // The box searches the whole page: every row's own words, and a
                // section only stays if one of its rows answers. A search that
                // finds nothing says so rather than showing an empty page.
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_query)
                            .desired_width(260.0)
                            .hint_text(t("Search settings"))
                            .font(TextStyle::Body),
                    );
                    if !self.settings_query.trim().is_empty()
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new(t("Clear")).size(10.5).color(p.muted),
                                )
                                .fill(p.card_hi)
                                .rounding(Rounding::same(6.0)),
                            )
                            .clicked()
                    {
                        self.settings_query.clear();
                    }
                });
                ui.add_space(8.0);
                // The mode chip is on the Startup heading in both builds, so it
                // is read here rather than inside the block below.
                let mode_chip = if self.mode == Mode::Vpn {
                    "VPN mode only"
                } else {
                    "proxy mode"
                };
                // The design build has no look switch: there is nothing to switch to.
                if Self::section_on(&q, "NETWORK") {
                Self::section(ui, &p, "NETWORK", &[]);
                ui.add_space(6.0);
                let was_fail_closed = self.st.fail_closed;
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Fail closed (keep blocking if the core dies)",
                    "On: a tunnel that dies leaves the kill switch blocking until you retry or disconnect. Off: the filters come off with the tunnel.",
                    &mut self.st.fail_closed,
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        tr("Off is the normal setting, and it is what the app has always done: a dead tunnel releases the filters, so the machine goes back to its ordinary network. On is for someone who would rather have no network than an unguarded one: the window then says traffic is blocked and offers Retry and Disconnect. Quitting, exiting, disconnecting and a crash all still release the filters - the crash case because the filters live in a session Windows tears down with the process."),
                    )
                    .size(11.0)
                    .color(p.muted),
                );
                if self.st.fail_closed != was_fail_closed {
                    self.log(if self.st.fail_closed {
                        "Fail closed is on: a tunnel that dies keeps the kill switch blocking."
                    } else {
                        "Fail closed is off: the filters come off with the tunnel, as before."
                    });
                }
                ui.add_space(8.0);
                let was_kill = self.st.kill_switch;
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Kill switch (block traffic if the tunnel drops)",
                    "While a VPN session is up, nothing leaves except the tunnel, the local network and DHCP.",
                    &mut self.st.kill_switch,
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        tr("Off is the normal setting. With it on, a tunnel that drops takes the machine offline instead of letting traffic out unguarded, and a failed reconnect leaves you offline until you press Disconnect. The block belongs to this program: close the app and it is gone."),
                    )
                    .size(11.0)
                    .color(p.muted),
                );
                if self.st.kill_switch != was_kill {
                    if self.st.kill_switch {
                        if self.phase != Phase::Idle {
                            if let Some(srv) = self.st.current().cloned() {
                                self.arm_kill_switch(&srv);
                            }
                        }
                    } else {
                        // the switch takes the filters off at once, not at the
                        // next connect
                        self.disarm_kill_switch();
                    }
                }
                ui.add_space(6.0);
                // Whether the list sorts itself when a ping pass finishes. Off by
                // default: a list that moves on its own is the kind of thing
                // people either want or hate, and it is his list.
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Sort the list by ping after a ping pass",
                    "On: the server list switches to ping order by itself when a ping pass finishes. Off: it stays in the order you chose and the page offers the switch instead. Neither ever moves a row you are dragging.",
                    &mut self.st.auto_sort_ping,
                );
                ui.add_space(6.0);
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Bypass the local network",
                    "Send the local network straight out instead of through the tunnel.",
                    &mut self.st.bypass_lan,
                );
                ui.add_space(6.0);
                // The one choice on this page that changes how the tunnel
                // carries packets rather than what it lets through. gvisor is
                // what every build before this one used; mixed is faster on some
                // machines and slower on others, so it is a switch to try on his
                // own server, not a new default.
                {
                    let now = v2rayrust::vpn::TunStack::from_stored(&self.st.tun_stack);
                    let mut picked = now;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t("Tunnel stack")).size(11.5).color(p.text))
                            .on_hover_text(tr(
                                "How the core moves packets through the tunnel adapter. gvisor is what every build before this one used; mixed runs the system stack for TCP and gvisor for UDP. Try both on your own server and keep whichever measures faster.",
                            ));
                        ui.add_space(8.0);
                        for (stack, name) in [
                            (v2rayrust::vpn::TunStack::Gvisor, "gvisor"),
                            (v2rayrust::vpn::TunStack::Mixed, "mixed"),
                            (v2rayrust::vpn::TunStack::System, "system"),
                        ] {
                            let on = picked == stack;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(name)
                                            .size(10.5)
                                            .color(if on { p.on_accent } else { p.muted }),
                                    )
                                    .fill(if on { p.accent } else { p.card_hi })
                                    .rounding(Rounding::same(6.0))
                                    .min_size(egui::vec2(0.0, 20.0)),
                                )
                                .clicked()
                            {
                                picked = stack;
                            }
                        }
                    });
                    if picked != now {
                        self.st.tun_stack = picked.key().to_string();
                        dirty = true;
                    }
                    // The comparison: one button that measures the stack that
                    // is picked right now, and a table of what each stack last
                    // measured, so flipping the switch and pressing it again is
                    // the whole job. Same server, same eight megabytes, same
                    // order, or the two numbers would not be a comparison.
                    ui.add_space(4.0);
                    let running = self.stack_busy.clone();
                    let can = self.phase == Phase::Connected && self.mode == Mode::Vpn;
                    ui.horizontal(|ui| {
                        if can && running.is_none() {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(t("Measure this stack"))
                                            .size(10.5)
                                            .color(p.on_accent),
                                    )
                                    .fill(p.accent)
                                    .rounding(Rounding::same(6.0))
                                    .min_size(egui::vec2(0.0, 20.0)),
                                )
                                .on_hover_text(tr(
                                    "Measures the ping and a fixed 8 MB download through the tunnel on the stack the tunnel is running, and keeps the result so two stacks can be compared. The download goes through your server to a speed host, so the figure is a rough measure of that path rather than a precise speed test.",
                                ))
                                .clicked()
                            {
                                self.measure_stack();
                            }
                        }
                        match (&running, can) {
                            (Some(b), _) => {
                                ui.label(
                                    RichText::new(v2rayrust::lang::tr_any_shaped(b))
                                        .size(10.5)
                                        .color(p.muted),
                                );
                            }
                            (None, false) => {
                                ui.label(
                                    RichText::new(tr(
                                        "The measurement runs while connected, in VPN mode.",
                                    ))
                                    .size(10.5)
                                    .color(p.muted),
                                );
                            }
                            (None, true) => {}
                        }
                    });
                    // What a press costs him: 8 MB through his own server,
                    // and a metered host counts every one of them.
                    ui.label(
                        RichText::new(tr(
                            "Each press moves 8 MB through your own server, which counts against its quota.",
                        ))
                        .size(9.5)
                        .color(p.muted),
                    );
                    // Which stack a press measures. The switch above only
                    // becomes a config at connect, so a run is filed under the
                    // stack the tunnel is running - and when that is not the
                    // one picked above, the page says so rather than letting
                    // the number land under a name that did not carry it.
                    if let Some(live) = self.running_stack.clone() {
                        if live != picked.key() {
                            ui.label(
                                RichText::new(trf(
                                    "The tunnel is running {}, so a measurement now is filed under {} and not {}. Disconnect and connect again to measure {}.",
                                    &[
                                        &v2rayrust::lang::tr_any_shaped(&live),
                                        &v2rayrust::lang::tr_any_shaped(&live),
                                        &v2rayrust::lang::tr_any_shaped(picked.key()),
                                        &v2rayrust::lang::tr_any_shaped(picked.key()),
                                    ],
                                ))
                                .size(9.5)
                                .color(p.warn),
                            );
                        }
                    }
                    let rows = self.st.stack_runs.rows();
                    let any = rows.iter().any(|(_, r)| r.is_some());
                    if any {
                        let now_s = crate::ui::unix_now();
                        ui.add_space(4.0);
                        egui::Grid::new("stack-compare")
                            .num_columns(4)
                            .spacing([14.0, 3.0])
                            .show(ui, |ui| {
                                for h in ["Stack", "Ping", "Download", "When"] {
                                    let head = ui.label(
                                        RichText::new(t(h)).size(9.5).color(p.muted),
                                    );
                                    if h == "Ping" {
                                        head.on_hover_text(tr(
                                            "The delay test asks the core for this server's round trip directly, so it never crosses the tunnel: all three stacks show the same ping. It is a control, not a stack effect - if it moves between runs, the server or the line moved.",
                                        ));
                                    }
                                }
                                ui.end_row();
                                for (key, run) in rows.iter() {
                                    let active = *key == picked.key();
                                    let ink = if active { p.accent } else { p.text };
                                    ui.label(
                                        RichText::new(v2rayrust::lang::tr_any_shaped(key))
                                            .size(10.5)
                                            .color(ink),
                                    );
                                    let (ping, speed, when) = match run {
                                        Some(r) => (
                                            v2rayrust::stackcmp::ping_text(r.ping_ms),
                                            v2rayrust::stackcmp::speed_text(r.mbps),
                                            v2rayrust::stackcmp::when_text(r.at, now_s),
                                        ),
                                        None => ("-".to_string(), "-".to_string(), "-".to_string()),
                                    };
                                    for v in [ping, speed, when] {
                                        ui.label(RichText::new(v).size(10.5).color(ink));
                                    }
                                    ui.end_row();
                                }
                            });
                        // the one sentence a table cannot say: which is faster,
                        // and only when the two runs really are comparable.
                        // The rule lives in the library with a test, because
                        // this is the sentence he acts on.
                        match v2rayrust::stackcmp::verdict(&self.st.stack_runs) {
                            v2rayrust::stackcmp::Verdict::NotComparable => {
                                ui.label(
                                    RichText::new(tr(
                                        "These runs are not comparable: they were not on the same server, or the download moved a different number of bytes.",
                                    ))
                                    .size(9.5)
                                    .color(p.warn),
                                );
                            }
                            v2rayrust::stackcmp::Verdict::Faster { win, times, loser } => {
                                ui.label(
                                    RichText::new(trf(
                                        "{} is {} times faster than {} on this server.",
                                        &[
                                            &v2rayrust::lang::tr_any_shaped(win),
                                            &format!("{times:.1}"),
                                            &v2rayrust::lang::tr_any_shaped(loser),
                                        ],
                                    ))
                                    .size(9.5)
                                    .color(p.ok),
                                );
                            }
                            v2rayrust::stackcmp::Verdict::Nothing => {}
                        }
                    }
                }
                ui.add_space(6.0);
                let udp = self.st.dns_proto == "udp";
                let mut udp_now = udp;
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Plain DNS over UDP",
                    "Ask plain resolvers over UDP instead of TCP inside the tunnel.",
                    &mut udp_now,
                );
                if udp_now != udp {
                    self.st.dns_proto = if udp_now { "udp".to_string() } else { "tcp".to_string() };
                }
                ui.add_space(6.0);
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "DNS over HTTP/3",
                    "Use HTTP/3 for an https resolver. Ignored for a plain address.",
                    &mut self.st.dns_h3,
                );
                ui.add_space(6.0);
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Fake IP for names",
                    "Answer names with a placeholder address so the tunnel carries the name itself.",
                    &mut self.st.dns_fakeip,
                );
                ui.add_space(10.0);
                let was_ads = self.st.block_ads;
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Block known ad domains",
                    "Reject the domains in a rule set you paste below. Nothing is shipped with the app.",
                    &mut self.st.block_ads,
                );
                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.st.ads_url)
                        .desired_width(f32::INFINITY)
                        .hint_text(t("https://… the address of a rule set (.srs)"))
                        .font(TextStyle::Monospace),
                );
                if self.st.ads_url != ads_before {
                    dirty = true;
                }
                if self.st.block_ads && !v2rayrust::vpn::valid_ads_url(&self.st.ads_url) {
                    ui.label(
                        RichText::new(t("Paste an https address for the rule set, or turn the switch off. A rule set is downloaded and parsed, so it never comes over plain http."))
                            .size(10.5)
                            .color(p.err),
                    );
                }
                if self.st.block_ads != was_ads {
                    self.log(if self.st.block_ads {
                        "The ad list takes effect on the next connection."
                    } else {
                        "The ad list is off from the next connection."
                    });
                }

                ui.add_space(18.0);
                }
                if Self::section_on(&q, "DNS") {
                Self::section(ui, &p, "DNS", &[]);
                ui.add_space(6.0);
                // The design build keeps the hostname lookup here rather than
                // on a page of its own: it is a thing you do when a DNS setting
                // is not behaving, so it belongs next to the setting. The
                // address lookups stay where they were.
                                {
                    ui.label(
                        RichText::new(
                            tr("Look up a name with this PC's resolver, to see what it answers before you change anything here."),
                        )
                        .size(11.0)
                        .color(p.muted),
                    );
                    ui.add_space(4.0);
                    self.draw_lookup(ui);
                    ui.add_space(16.0);
                }
                let r = v2rayrust::dns::Resolver::from_stored(&self.st.dns);
                let active = match r {
                    v2rayrust::dns::Resolver::Automatic => 0,
                    v2rayrust::dns::Resolver::Google => 1,
                    v2rayrust::dns::Resolver::Cloudflare => 2,
                    v2rayrust::dns::Resolver::Custom(_) => 3,
                };
                let mut pick = None;
                if let Some(i) = Self::segmented(
                    ui,
                    "seg:dns",
                    &["Automatic", "Google", "Cloudflare", "Custom"],
                    active,
                    380.0,
                    30.0,
                ) {
                    pick = Some(i);
                }
                if let Some(i) = pick {
                    self.st.dns = match i {
                        0 => "auto".into(),
                        1 => "google".into(),
                        2 => "cloudflare".into(),
                        _ => {
                            let v = if self.dns_custom.trim().is_empty() {
                                "1.1.1.1".to_string()
                            } else {
                                self.dns_custom.trim().to_string()
                            };
                            format!("custom:{v}")
                        }
                    };
                    self.dns_error = None;
                    dirty = true;
                }
                if active == 3 {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.dns_custom)
                                .desired_width(300.0)
                                .hint_text(t("1.1.1.1 or https://dns.google/dns-query"))
                                .font(TextStyle::Monospace),
                        );
                        ui.add_space(8.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new(t("Save")).size(11.5).color(p.on_accent))
                                    .fill(p.accent)
                                    .rounding(Rounding::same(7.0))
                                    .min_size(egui::vec2(60.0, 28.0)),
                            )
                            .clicked()
                        {
                            match v2rayrust::dns::validate_input(&self.dns_custom) {
                                Ok(v) => {
                                    self.dns_custom = v.clone();
                                    self.st.dns = format!("custom:{v}");
                                    self.dns_error = None;
                                    dirty = true;
                                }
                                Err(e) => self.dns_error = Some(e),
                            }
                        }
                        if let Some(e) = &self.dns_error {
                            ui.add_space(8.0);
                            ui.label(RichText::new(e.clone()).size(11.0).color(p.err));
                        }
                    });
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new(t("Every lookup the tunnel makes goes to this resolver, in both modes."))
                        .size(11.0)
                        .color(p.muted),
                );

                ui.add_space(18.0);
                }
                if Self::section_on(&q, "SUBSCRIPTIONS") {
                Self::section(ui, &p, "SUBSCRIPTIONS", &[]);
                ui.add_space(6.0);
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Update subscriptions automatically",
                    "Refresh each subscription on the interval its server asks for, and once after start.",
                    &mut self.st.auto_update_subs,
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        tr("With this off, a subscription is downloaded only when you press Refresh in the Subscriptions window. Nothing is ever downloaded from an address you did not add."),
                    )
                    .size(11.0)
                    .color(p.muted),
                );

                ui.add_space(18.0);
                }
                if Self::section_on(&q, "TLS") {
                Self::section(ui, &p, "TLS", &[]);
                ui.add_space(6.0);
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Allow Insecure (TLS)",
                    "Connect even when the server's certificate cannot be verified.",
                    &mut self.st.allow_insecure,
                );
                ui.add_space(8.0);
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Allow Insecure Ciphers (TLS)",
                    "Also offer the static-RSA key exchange that Go turns off by default.",
                    &mut self.st.allow_insecure_ciphers,
                );

                ui.add_space(18.0);
                let rules_chip = trf("rules {}", &[&self.st.split.len()]);
                let dns_chip = trf(
                    "auto · Fake-IP {}",
                    &[&tr(if self.st.dns_fakeip { "on" } else { "off" })],
                );
                // the kill switch only arms in VPN mode, so a switch that is on
                // in proxy mode is a state worth seeing in red before the row is
                // opened: it is the one combination that cannot do what it says
                let ks_chip = if !self.st.kill_switch {
                    ("kill switch off", ChipTone::Neutral)
                } else if self.mode == Mode::Vpn {
                    ("armed · kill switch", ChipTone::Ok)
                } else {
                    ("armed · VPN mode only", ChipTone::Err)
                };
                Self::section(
                    ui,
                    &p,
                    "NETWORK",
                    &[(&rules_chip, ChipTone::Neutral), (&dns_chip, ChipTone::Neutral), ks_chip],
                );
                ui.add_space(6.0);
                let was_ipv6 = self.st.ipv6;
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "IPv6 through the tunnel",
                    "Off blocks IPv6 outright. On carries it through the server.",
                    &mut self.st.ipv6,
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        tr("Off is the safe setting: with it off, no IPv6 traffic leaves this machine on a path the server does not carry. On means IPv6 addresses travel inside the connection to the server, which is fine for a server that only has IPv4, and slower than IPv4. Turn it on only if something you use needs IPv6. Either way it takes effect on the next connection."),
                    )
                    .size(11.0)
                    .color(p.muted),
                );
                if self.st.ipv6 != was_ipv6 && self.phase != Phase::Idle {
                    self.log("The IPv6 setting takes effect on the next connection.");
                }

                ui.add_space(12.0);
                let was_quic = self.st.allow_quic;
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Allow QUIC (UDP 443)",
                    "Off refuses QUIC, so browsers use TCP. On lets them use it.",
                    &mut self.st.allow_quic,
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        tr("Off is the safe setting: a QUIC connection is refused with an immediate error and the browser retries the same request over TCP without any wait, so pages load the same and only the UDP path is gone. Turn it on if an app or a game that uses UDP 443 stops working. Either way it takes effect on the next connection."),
                    )
                    .size(11.0)
                    .color(p.muted),
                );
                if self.st.allow_quic != was_quic && self.phase != Phase::Idle {
                    self.log("The QUIC setting takes effect on the next connection.");
                }

                ui.add_space(18.0);
                }
                let log_chip = if self.st.detailed_log {
                    ("verbose · two lines per connection", ChipTone::Warn)
                } else {
                    ("errors only", ChipTone::Neutral)
                };
                if Self::section_on(&q, "STARTUP") {
                Self::section(ui, &p, "STARTUP", &[(mode_chip, ChipTone::Neutral)]);
                ui.add_space(6.0);
                let was_start = self.st.start_with_windows;
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Start with Windows",
                    "Launch V2RayRust when you sign in to Windows.",
                    &mut self.st.start_with_windows,
                );
                if self.st.start_with_windows != was_start {
                    self.apply_autostart();
                }
                // what was registered, and what it means when Windows starts
                // the app without anybody there to answer a prompt
                // the sentence does not depend on the path, and this runs on
                // every frame the page is open, so it is not read here
                let plan = v2rayrust::autostart::plan(self.mode == Mode::Vpn, self.elevated, "");
                ui.add_space(4.0);
                ui.label(
                    RichText::new(if self.st.start_with_windows {
                        v2rayrust::autostart::note(self.mode == Mode::Vpn, &plan)
                    } else {
                        "Off. Nothing is added to Windows, and nothing starts on its own."
                    })
                    .size(11.0)
                    .color(p.muted),
                );
                ui.add_space(8.0);
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Connect on launch",
                    "Connect to the selected server as soon as the app starts.",
                    &mut self.st.connect_on_launch,
                );

                ui.add_space(18.0);
                }
                if Self::section_on(&q, "LOG") {
                Self::section(ui, &p, "LOG", &[log_chip]);
                ui.add_space(6.0);
                let was_detailed = self.st.detailed_log;
                dirty |= Self::check_row(
                    ui,
                    &p,
                    "Detailed log (troubleshooting)",
                    "Also write the core's per-connection lines. Only needed when something has to be diagnosed.",
                    &mut self.st.detailed_log,
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        tr("Off is the normal setting, and it is what keeps the app light: with it on, the core writes two lines for every connection a program opens, which is hundreds a second while a browser is busy. Errors and warnings are written either way, so a failure is never hidden. Turn it on only when you are asked for a log."),
                    )
                    .size(11.0)
                    .color(p.muted),
                );
                if self.st.detailed_log != was_detailed && self.phase != Phase::Idle {
                    self.log("The log setting takes effect on the next connection.");
                }

                ui.add_space(18.0);
                }
                if Self::section_on(&q, "APPEARANCE") {
                Self::section(ui, &p, "APPEARANCE", &[]);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let cur = if self.st.theme == "light" { 1 } else { 0 };
                    if let Some(i) = Self::segmented(ui, "seg:theme", &["Dark", "Light"], cur, 200.0, 30.0) {
                        self.set_theme(if i == 0 { "dark" } else { "light" });
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(t("The switch is instant: the colours change in one frame."))
                        .size(11.0)
                        .color(p.muted),
                );

                ui.add_space(18.0);
                ui.label(
                    RichText::new(t("LANGUAGE"))
                        .size(11.0)
                        .strong()
                        .color(p.muted),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let cur = match self.st.lang {
                        v2rayrust::lang::Lang::Arabic => 0,
                        v2rayrust::lang::Lang::English => 1,
                    };
                    if let Some(i) = Self::segmented(ui, "seg:lang", &["العربية", "English"], cur, 200.0, 30.0) {
                        self.set_lang(if i == 0 {
                            v2rayrust::lang::Lang::Arabic
                        } else {
                            v2rayrust::lang::Lang::English
                        });
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        tr("Arabic is the default. English changes the words, not the design: the same rows, the same order, the same colours."),
                    )
                    .size(11.0)
                    .color(p.muted),
                );

                ui.add_space(18.0);
                ui.label(RichText::new(t("PER-APP PANEL")).size(11.0).strong().color(p.muted));
                ui.add_space(6.0);
                let cur = match self.st.traffic_period_ms {
                    500 => 0,
                    2000 => 2,
                    _ => 1,
                };
                if let Some(i) = Self::segmented(ui, "seg:period", &["0.5 s", "1 s", "2 s"], cur, 210.0, 28.0) {
                    self.st.traffic_period_ms = match i {
                        0 => 500,
                        2 => 2000,
                        _ => 1000,
                    };
                    dirty = true;
                    // the running sampler keeps its old pace until the next
                    // connection, so say that instead of pretending otherwise
                    if self.phase != Phase::Idle {
                        self.log("Per-app refresh changed. It takes effect on the next connection.");
                    }
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new(t("How often the per-app numbers are read from the core. The day file is still written every 5 s."))
                        .size(11.0)
                        .color(p.muted),
                );

                ui.add_space(18.0);
                }
                if Self::section_on(&q, "RECOVERY") {
                Self::section(ui, &p, "RECOVERY", &[]);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new(t("Restore network")).size(11.5).color(p.alert_text()))
                                .fill(p.card_hi)
                                .rounding(Rounding::same(7.0))
                                .min_size(egui::vec2(0.0, 28.0)),
                        )
                        .clicked()
                    {
                        self.restore_network();
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(t("Fix-Network.bat in the app folder does the same thing."))
                            .size(11.0)
                            .color(p.muted),
                    );
                });

                ui.add_space(18.0);
                }
                if Self::section_on(&q, "ABOUT") {
                Self::section(ui, &p, "ABOUT", &[]);
                ui.add_space(6.0);
                // The core ships inside this folder, so a stale one stays stale
                // until somebody looks. This looks, and says which version is
                // which: it never downloads or replaces anything.
                ui.horizontal(|ui| {
                    let busy = self.rx_update.is_some();
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                RichText::new(if busy {
                                    tr("Checking…")
                                } else {
                                    tr("Check the core for updates")
                                })
                                .size(11.5)
                                .color(p.text),
                            )
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                        )
                        .on_hover_text(tr(
                            "Asks the sing-box project for its latest release and compares it with the core in this folder. Nothing is downloaded or replaced.",
                        ))
                        .clicked()
                    {
                        self.check_core_update();
                    }
                    if let Some(v) = &self.core_version {
                        ui.label(
                            RichText::new(trf("this folder: {}", &[&v.trim()]))
                                .size(10.5)
                                .color(p.muted),
                        );
                    }
                });
                // Replace it from here, so getting a new core is a button rather
                // than unpacking a zip. Same path a config swap takes: download,
                // check the digest the release published, ask the new binary for
                // its own version, and only then touch anything the app runs.
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let busy = self.core_update_rx.is_some();
                    let running = self.phase != Phase::Idle;
                    if ui
                        .add_enabled(
                            !busy && !running,
                            egui::Button::new(
                                RichText::new(if busy {
                                    tr("Updating the core…")
                                } else {
                                    tr("Update the core")
                                })
                                .size(11.5)
                                .color(p.on_accent),
                            )
                            .fill(p.accent)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                        )
                        .on_hover_text(tr(
                            "Downloads the latest Windows core from the sing-box project, checks it against the digest the release publishes, asks it for its own version, and puts it in place. Nothing is replaced while a connection is running.",
                        ))
                        .clicked()
                    {
                        self.update_core();
                    }
                    match (&self.core_dl, &self.core_update) {
                        (Some((got, total)), _) if *total > 0 => {
                            ui.label(
                                RichText::new(trf(
                                    "Downloading the core: {} of {} MB…",
                                    &[
                                        &format!("{:.1}", *got as f64 / 1_000_000.0),
                                        &format!("{:.1}", *total as f64 / 1_000_000.0),
                                    ],
                                ))
                                .size(10.5)
                                .color(p.muted),
                            );
                        }
                        (_, Some(m)) => {
                            ui.label(
                                RichText::new(v2rayrust::lang::tr_any_shaped(m))
                                    .size(10.5)
                                    .color(p.muted),
                            );
                        }
                        _ => {}
                    }
                });
                // The rule set is fetched by the core, so this app never holds
                // the file. It can ask the address whether it changed, and that
                // is all: nothing is downloaded, replaced or re-addressed.
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let busy = self.rx_ruleset.is_some();
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(
                                RichText::new(if busy {
                                    tr("Checking…")
                                } else {
                                    tr("Check the rule set for updates")
                                })
                                .size(11.5)
                                .color(p.text),
                            )
                            .fill(p.card_hi)
                            .rounding(Rounding::same(7.0))
                            .min_size(egui::vec2(0.0, 26.0)),
                        )
                        .on_hover_text(tr(
                            "Asks the address the rule set comes from whether it changed, and compares the answer with the last one it saw. Nothing is downloaded or replaced.",
                        ))
                        .clicked()
                    {
                        self.check_ruleset_update();
                    }
                    if let Some(m) = &self.ruleset_msg {
                        ui.label(RichText::new(m).size(10.5).color(p.muted));
                    }
                });
                ui.add_space(8.0);
                ui.add_space(6.0);
                let core = match &self.core_version {
                    Some(v) => format!("sing-box {v}"),
                    None => "sing-box".to_string(),
                };
                for (k, v) in [
                    ("App", format!("V2RayRust {}", env!("CARGO_PKG_VERSION"))),
                    ("Core", core),
                    ("Adapter", trf("{} (VPN mode only)", &[&vpn::TUN_NAME])),
                    ("Data folder", store::data_dir().display().to_string()),
                    ("Self-test", "V2RayRust.exe --selftest".to_string()),
                ] {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(96.0, 18.0),
                            egui::Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.label(RichText::new(k).size(11.0).color(p.muted));
                            },
                        );
                        ui.label(RichText::new(v).size(11.0).color(p.text));
                    });
                    ui.add_space(2.0);
                }
                ui.add_space(30.0);
                }
            });
        if dirty {
            self.save();
        }
    }

    /// Drop the servers this run could not read, so the file can be written
    /// again. The copy taken before this build is still on disk.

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

    /// Put the "start with Windows" switch into effect, or take it away. The
    /// exact words of a failure go to the log; the window gets a sentence.
    pub(crate) fn apply_autostart(&mut self) {
        let exe = v2rayrust::autostart::this_exe();
        let vpn = self.mode == Mode::Vpn;
        let wanted = self.st.start_with_windows;
        match v2rayrust::autostart::set(wanted, vpn, self.elevated, &exe) {
            Ok(line) => self.log(line),
            Err(e) => {
                // the switch must never read "on" while nothing is set up
                self.log(format!("warning: start with Windows: {e}"));
                self.notice = Some(v2rayrust::autostart::problem_sentence(wanted));
                self.st.start_with_windows = !wanted;
            }
        }
    }

    /// The quiet rail down the leading edge of a Settings row. One place, so
    /// every row of every section carries the same mark at the same inset.
    /// The quiet rail down a switch row's leading edge.
    ///
    /// It used to be the neutral grey, which said nothing and belonged to
    /// nothing. It is the heading's purple now, at a strength that sits under the
    /// heading instead of competing with it: the heading is the lit one, the rail
    /// is the same light seen from further away. It follows the leading edge, so
    /// in Arabic it is on the right with the words.
    pub(crate) fn row_strip(ui: &egui::Ui, p: &Pal, rect: egui::Rect) {
        let x = if Self::lead_right() {
            rect.right() - 9.0
        } else {
            rect.left() + 6.0
        };
        let rail = egui::Rect::from_min_size(
            egui::pos2(x, rect.top() + 10.0),
            egui::vec2(3.0, rect.height() - 20.0),
        );
        ui.painter().rect_filled(
            rail,
            Rounding::same(1.5),
            v2rayrust::theme::tint(p.neon, p.card, 0.55),
        );
    }

    pub(crate) fn check_row(
        ui: &mut egui::Ui,
        p: &Pal,
        title: &str,
        desc: &str,
        v: &mut bool,
    ) -> bool {
        // the page's search, read from the frame's memory the way the palette is
        let q: String = ui
            .data(|d| d.get_temp(egui::Id::new("settings_query")))
            .unwrap_or_default();
        // The row answers in both languages: the words it was written with and
        // the words the table has for them. A window in Arabic with an
        // English-only row is a row you cannot find by typing Arabic.
        let other = format!(
            "{} {}",
            v2rayrust::lang::ar(title),
            v2rayrust::lang::ar(desc)
        );
        if !Self::settings_hit(&q, &format!("{title} {desc} {other}")) {
            return false;
        }
        let title = v2rayrust::lang::tr_any_shaped(title);
        let desc = v2rayrust::lang::tr_any_shaped(desc);
        let before = *v;
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 58.0), egui::Sense::hover());
        ui.painter()
            .rect(rect, Rounding::same(9.0), p.card, Stroke::new(1.0_f32, p.border));
        // The row's edge strip: one quiet rail down the leading edge of every
        // switch, so a page of rows reads as a list of things you can change
        // rather than as a stack of boxes. It carries no meaning of its own -
        // colour here would have to be invented, and a colour that means nothing
        // is worse than a shape that does.
        Self::row_strip(ui, p, rect);
        // The row reads from the leading edge and the control sits on the
        // trailing one, so in Arabic the words start on the right and the pill
        // is on the left. One answer, from `lead_right`.
        let rtl = Self::lead_right();
        let (words_x, anchor) = if rtl {
            (rect.right() - 20.0, Align2::RIGHT_CENTER)
        } else {
            (rect.left() + 20.0, Align2::LEFT_CENTER)
        };
        ui.painter().text(
            egui::pos2(words_x, rect.top() + 20.0),
            anchor,
            title.as_ref(),
            FontId::proportional(12.5),
            p.text,
        );
        ui.painter().text(
            egui::pos2(words_x, rect.top() + 39.0),
            anchor,
            desc.as_ref(),
            FontId::proportional(10.5),
            p.muted,
        );
        // the pill is wider than the box was, and it carries the word, so
        // the state does not rest on the colour alone
        let cr = egui::Rect::from_min_size(
            egui::pos2(
                if rtl { rect.left() + 16.0 } else { rect.right() - 56.0 },
                rect.center().y - 10.0,
            ),
            egui::vec2(40.0, 20.0),
        );
        if Self::pill(ui, cr, p, *v, ui.id().with(("chk", title.as_ref()))) {
            *v = !*v;
        }
        *v != before
    }

    /// Per-app traffic: what is moving right now, what this session used, and
    /// the stored day/week/month totals with a small chart. Numbers come from
    /// the core's own connection counters; anything not measured is left out
    /// rather than shown as a zero.

    /// One file the user can send to someone: what this run is, what it logged,
    /// how the last run ended, and the config it built with every credential
    /// replaced. Written next to the state file so it is where the other files
    /// the user may need already are.
    pub(crate) fn save_diagnostics(&self, ctx: &egui::Context) -> Result<PathBuf, String> {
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
        let head: Vec<(&str, String)> = vec![
            ("app", format!("V2RayRust {}", env!("CARGO_PKG_VERSION"))),
            ("core", core),
            ("mode", self.mode.label().to_string()),
            ("administrator", self.elevated.to_string()),
            ("dpi awareness", "per-monitor v2 (app.manifest)".to_string()),
            ("display scale", format!("{:.2}", ctx.pixels_per_point())),
            ("os", std::env::consts::OS.to_string()),
            ("socks port", self.st.socks_port.to_string()),
            ("http port", self.st.http_port.to_string()),
            ("ipv6", self.st.ipv6.to_string()),
            ("allow quic", self.st.allow_quic.to_string()),
            ("detailed log", self.st.detailed_log.to_string()),
            ("dns", self.st.dns.clone()),
        ];
        // a locked server's address must not go into a file he sends on
        let hidden: Vec<String> = self
            .st
            .servers
            .iter()
            .filter(|s| s.locked && !s.address.trim().is_empty())
            .map(|s| s.address.trim().to_string())
            .collect();
        let text = v2rayrust::diagbundle::build_redacted(&head, &log, &crash, &previous, &config, &hidden);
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
