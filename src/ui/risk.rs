//! The risk strip: what the design package puts at the top of Home.
//!
//! The decisions live in `v2rayrust::design::risk`, which is pure and tested off
//! Windows; this file only draws them. It exists under the `design` feature, so
//! the switch build keeps the window it has.

use crate::*;
use eframe::egui;
use egui::{RichText, Rounding};
use v2rayrust::design::risk;
use v2rayrust::design::state::{Action, Level};
use v2rayrust::theme::tint;

impl App {
    /// Whether the kill switch's filters are in force, as this process knows it.
    ///
    /// This is deliberately not a live firewall query: `killswitch::is_armed()`
    /// enumerates the filter table, and doing that once per frame would make the
    /// window heavier than the thing it is reporting on. The count is the one
    /// the arming plan returned, and it goes back to zero on disarm, so the
    /// strip cannot claim filters this process did not put there.
    pub(crate) fn ks_in_force(&self) -> bool {
        self.ks_filters > 0
    }

    /// Draw the strip. Returns the action the user pressed, if any.
    #[cfg(feature = "design")]
    pub(crate) fn draw_risk_strip(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let p = self.pal;
        let chips = risk::chips(&self.st, self.ks_filters, self.ks_in_force());
        let mut pressed = None;
        let w = ui.available_width();
        egui::Frame::none()
            .fill(p.card)
            .rounding(Rounding::same(9.0))
            .inner_margin(egui::Margin::symmetric(12.0, 8.0))
            .show(ui, |ui| {
                ui.set_width(w - 24.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    for c in &chips {
                        let (fill, ink) = match c.level {
                            Level::Neutral => (p.card_hi, p.muted),
                            Level::Action => (tint(p.accent, p.bg, 0.22), p.accent),
                            Level::Ok => (tint(p.ok, p.bg, 0.22), p.ok),
                            Level::Warn => (tint(p.warn, p.bg, 0.22), p.warn),
                            Level::Err => (tint(p.err, p.bg, 0.22), p.err),
                        };
                        let text = RichText::new(&c.text).size(10.0).color(ink);
                        let resp = match c.action {
                            Some(a) => {
                                let b = ui
                                    .add(
                                        egui::Button::new(text)
                                            .fill(fill)
                                            .rounding(Rounding::same(6.0))
                                            .min_size(egui::vec2(0.0, 20.0)),
                                    )
                                    .on_hover_text(a.label());
                                if b.clicked() {
                                    pressed = Some(a);
                                }
                                b
                            }
                            None => ui.add(
                                egui::Label::new(text).selectable(false),
                            ),
                        };
                        // a chip with no action still needs its surface, or a
                        // neutral one would sit on the card with no edge
                        if c.action.is_none() {
                            ui.painter().rect_stroke(
                                resp.rect.expand(3.0),
                                Rounding::same(6.0),
                                egui::Stroke::new(1.0_f32, fill),
                            );
                        }
                    }
                    ui.with_layout(Self::trailing_layout(), |ui| {
                        ui.label(
                            RichText::new(self.mode.label())
                                .size(10.0)
                                .color(p.muted),
                        );
                    });
                });
            });
        pressed
    }

    /// Do what a strip chip asked for. Every one of these is a thing the app
    /// could already do; the strip only makes it reachable from the state that
    /// needs it.
    #[cfg(feature = "design")]
    pub(crate) fn strip_action(&mut self, a: Action) {
        match a {
            Action::Why => {
                self.notice = Some(
                    "The kill switch is on in the settings, but its filters are not in the \
                     firewall, so nothing is being blocked. Retry arms them again; turning it off \
                     stops the app from claiming a protection it does not have."
                        .to_string(),
                );
            }
            Action::SwitchToVpn => {
                self.st.mode = "vpn".to_string();
                self.mode = v2rayrust::vpn::Mode::Vpn;
                self.save();
                self.log("Mode set to VPN: split rules, ads and DNS apply again.");
            }
            _ => {}
        }
    }
}
