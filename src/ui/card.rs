//! The status card, as the design package draws it.
//!
//! Every sentence here comes from `v2rayrust::design::state`, which is pure and
//! tested off Windows: the card only turns a level into a colour and an action
//! into the thing the app already does. Nothing on this card is written by the
//! window, which is the point of the exercise - the app used to say "Connected"
//! while the kill switch was armed and not blocking.

use crate::*;
use crate::ui::trf;
use eframe::egui;
use egui::{RichText, Rounding};
use v2rayrust::design::state::{self, Action, Flags, Level, Phase};
use v2rayrust::theme::tint;

impl App {
    /// The values the matrix reads, taken from the app as it is right now.
    pub(crate) fn status_flags(&self) -> Flags {
        // the card names the server the tunnel is on, not the selection: an
        // import or a refresh can move the selection under a live tunnel
        let server_name = self
            .state
            .identity(self.st.current())
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "the server".to_string());
        let connecting_secs = self
            .state
            .connect_started
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0);
        // the country's name and code both come from the one reading, so the
        // card and the Home row cannot say different things about the same
        // address
        let (exit_ip, exit_country, exit_cc) = match &self.pub_ip {
            Some((ip, country, cc)) => (
                Some(ip.clone()),
                Some(country.clone()).filter(|c| !c.is_empty()),
                Some(cc.clone()),
            ),
            None => (None, None, None),
        };
        // the number the row for the connected server is showing, which is the
        // one the test mark wrote: there is no second, older copy of it
        let latency_ms = self
            .st
            .current()
            .and_then(|s| self.lat.get(&s.key()).cloned())
            .and_then(|r| r.ok())
            .map(|d| d.ms);
        // the settings that only take effect in VPN mode, from the same values
        // the config builder reads
        let vpn_only = v2rayrust::vpn::split_rules_in_config(&self.st.split) > 0
            || self.st.block_ads
            || self.st.dns_fakeip
            || self.st.dns_proto.trim() != "tcp";
        Flags {
            phase: Some(self.state.phase),
            server_name,
            connecting_secs,
            latency_ms,
            exit_ip,
            exit_country,
            exit_cc,
            kill_switch_on: self.st.kill_switch,
            kill_switch_in_force: self.ks_in_force(),
            config_refused: self.config_error,
            // the retry cap is the one the reconnect loop uses (session.rs: ten)
            holding: self.state.holding,
            dropped: self.state.reconnect_at.map(|at| {
                let left = at.saturating_duration_since(std::time::Instant::now());
                (left.as_secs(), self.state.attempts.max(1), 10)
            }),
            proxy_mode: self.st.mode.trim().eq_ignore_ascii_case("proxy"),
            vpn_only_settings: vpn_only,
            protected_servers: self.st.bad_servers.len(),
            core_missing: {
                // the same lookup the connect path does, so the card and the
                // connection cannot disagree about whether the core is there
                let dir = std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                    .unwrap_or_else(|| std::path::PathBuf::from("."));
                v2rayrust::core_proc::find_vpn_core(&dir).is_none()
            },
        }
    }

    /// Whether the card has something Home must not be silent about: a
    /// protection that is switched on and not in place, a config the core
    /// refused, a core that is not there. The connected, idle and connecting
    /// states are drawn by the disc itself and are not spoken here.
    pub(crate) fn status_speaks(&self) -> bool {
        state::speaks(&state::status(&self.status_flags()))
    }

    /// The status card. Returns the action the user pressed, if any.
        pub(crate) fn draw_status_card(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let p = self.pal;
        let s = state::status(&self.status_flags());
        let (edge, ink, fill) = match s.level {
            // idle is the overlay token, as his own state map says: the calmest
            // state is the quietest one on the card, not a grey that competes
            Level::Neutral => (p.overlay0, p.muted, p.card),
            Level::Action => (p.accent, p.accent, p.card),
            Level::Ok => (p.ok, p.ok, tint(p.ok, p.card, 0.10)),
            Level::Warn => (p.warn, p.warn, tint(p.warn, p.card, 0.10)),
            Level::Err => (p.err, p.err, tint(p.err, p.card, 0.12)),
        };
        let mut pressed = None;
        let w = ui.available_width();
        egui::Frame::none()
            .fill(fill)
            .stroke(egui::Stroke::new(1.0_f32, edge))
            .rounding(Rounding::same(9.0))
            .inner_margin(egui::Margin::symmetric(14.0, 10.0))
            .show(ui, |ui| {
                ui.set_width(w - 28.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                    // the sentence is a paragraph: a long one wraps, and
                    // wrapping a string that was shaped whole puts its first
                    // words on the last line. `paragraph` wraps in reading
                    // order and shapes each line on its own.
                    Self::paragraph(ui, &s.text, 12.0, ink);
                    // A certificate this machine does not accept is a fact about
                    // who answers, and it stays on the card while that server is
                    // active - the same weight as the state beside it, not a
                    // footnote in a log.
                    if let Some(b) = self.cert_state_now().badge() {
                        ui.label(
                            RichText::new(v2rayrust::lang::tr_any_shaped(b))
                                .size(px(11.0))
                                .color(p.warn),
                        );
                    }
                    for a in &s.actions {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(v2rayrust::lang::tr_any_shaped(a.label()))
                                        .size(px(10.5))
                                        .color(p.text),
                                )
                                    .fill(p.card_hi)
                                    .rounding(Rounding::same(6.0))
                                    .min_size(egui::vec2(0.0, 20.0)),
                            )
                            .clicked()
                        {
                            pressed = Some(*a);
                        }
                    }
                    if self.state.phase == Phase::Connected {
                        if let Some(t) = self.session_start {
                            let e = t.elapsed().as_secs();
                            let clock =
                                format!("{:02}:{:02}:{:02}", e / 3600, (e / 60) % 60, e % 60);
                            ui.with_layout(Self::trailing_layout(), |ui| {
                                ui.label(RichText::new(clock).size(px(11.0)).color(p.muted));
                            });
                        }
                    }
                });
            });
        pressed
    }

    /// Do what the card asked for. Each arm is an action the app already had;
    /// the card only puts it where the state is. An action that cannot be done
    /// from this state is not offered by the matrix in the first place.
        pub(crate) fn card_action(&mut self, a: Action) {
        match a {
            Action::Connect | Action::RetryNow | Action::Retry => {
                if self.state.phase == Phase::Idle {
                    self.connect();
                } else {
                    self.state.attempts = 0;
                    self.state.reconnect_at = None;
                    self.disconnect(true);
                    self.connect();
                }
            }
            Action::Cancel | Action::Stop => self.cancel_connect(),
            Action::Disconnect => {
                self.state.attempts = 0;
                self.state.reconnect_at = None;
                self.disconnect(true);
            }
            Action::Test => self.ping_one(self.st.selected),
            Action::Why => {
                self.notice = Some(
                    "The kill switch is on in the settings, but its filters are not in the firewall, so nothing is being blocked. Retry arms them again; turning it off stops the app from claiming a protection it does not have."
                        .to_string(),
                );
            }
            Action::TurnOff => {
                self.st.kill_switch = false;
                self.save();
                self.log("Kill switch turned off from the status card.");
            }
            Action::EditServer => self.open_edit(),
            Action::CopyDetails => {
                let s = state::status(&self.status_flags());
                self.ctx_copy(s.text);
            }
            Action::SwitchToVpn => {
                self.st.mode = "vpn".to_string();
                self.mode = v2rayrust::vpn::Mode::Vpn;
                self.save();
                self.log("Mode set to VPN: split rules, ads and DNS apply again.");
            }
            Action::ShowThem => {
                let names: Vec<String> = self.st.bad_servers.clone();
                self.notice = Some(trf(
                    "{} could not be read by this build: {}. The file they came from is kept as a backup.",
                    &[&names.len().to_string(), &names.join(", ")],
                ));
            }
            Action::Remove => self.forget_unreadable_servers(),
            Action::LocateCore => {
                self.notice = Some(trf(
                    "sing-box.exe belongs next to V2RayRust.exe, in {}. Unzip the whole folder there.",
                    &[&v2rayrust::store::data_dir().display()],
                ));
            }
        }
    }
}

impl App {
}
