//! The Apps page: one row per program the tunnel has carried, and the rule each row holds.

use crate::*;
use crate::ui::{tr, trf};
use eframe::egui;
use egui::{Align2, Color32, FontFamily, FontId, RichText, Rounding};
use v2rayrust::store::{self};

impl App {

    /// Which programs go through the tunnel. The list is the executables the
    /// per-app sampler has seen this session; each one is Proxy (the tunnel,
    /// which is what happens when nothing is said about it), Direct, or Block.
    pub(crate) fn draw_apps(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        // the pointer, not a copy: the sampler publishes a whole reading behind
        // an Arc, so a page that is drawing pays for the reference and nothing
        // else
        let snap = self.traffic.lock().map(|g| g.clone()).unwrap_or_default();
        ui.label(
            RichText::new(
                tr("Every program goes through the tunnel unless you say otherwise here. A rule takes effect on the next connection, and a name this app cannot read as a program file is ignored, so the traffic stays in the tunnel."),
            )
            .size(px(11.5))
            .color(p.muted),
        );
        ui.add_space(4.0);
        // Audit 6: a rule matches a program's file name, so a program can take a
        // bypassed name for itself. Said here rather than left for the user to
        // discover, and said in the page's own voice.
        ui.label(
            RichText::new(
                tr("Rules match the program's file name, so a program that renames itself to a name on this list goes direct too. The list is a shortcut, not a lock."),
            )
            .size(px(11.5))
            .color(p.muted),
        );
        // The header counts the rules that will really be in the config, not the
        // length of the stored list. Where the two differ, the difference is
        // shown: a stored rule the core would refuse is a defect the user should
        // see, not one this page should hide.
                {
            let in_config = v2rayrust::vpn::split_rules_in_config(&self.st.split);
            let stored = self.st.split.len();
            ui.add_space(6.0);
            // One line, filled from the trailing edge: the buttons take that
            // edge first and the counts flow away from them, so a long count can
            // never push the buttons past the window. The row says how tall it is
            // - a bare `with_layout` here reserves the rest of the page and draws
            // its content in the middle of it, which is what 1.106 shipped.
            let _ = v2rayrust::design::row::trailing_row(ui, 22.0, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (text, only) in [(tr("rules only"), true), (tr("all"), false)] {
                    let on = self.apps_rules_only == only;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(text)
                                    .size(px(10.0))
                                    .color(if on { p.on_accent } else { p.muted }),
                            )
                            .fill(if on { p.accent } else { p.card_hi })
                            .rounding(Rounding::same(6.0))
                            .min_size(egui::vec2(0.0, 20.0)),
                        )
                        .clicked()
                    {
                        self.apps_rules_only = only;
                    }
                }
                let label = if in_config == 1 {
                    tr("1 rule in the config").to_string()
                } else {
                    trf("{} rules in the config", &[&in_config])
                };
                let tone = if in_config == stored { ChipTone::Neutral } else { ChipTone::Warn };
                Self::chip(ui, &p, &label, tone);
                if in_config != stored {
                    Self::chip(
                        ui,
                        &p,
                        &trf("{} stored, {} ignored", &[&stored, &(stored - in_config)]),
                        ChipTone::Warn,
                    );
                }
            });
            ui.add_space(6.0);
        }
        // The rules the config drops, by name. The header already counts them;
        // a count says something is wrong and a name says what to remove.
        let ignored = v2rayrust::vpn::ignored_rules(&self.st.split);
        if !ignored.is_empty() {
            let mut drop: Vec<String> = Vec::new();
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    RichText::new(tr("Rules the config drops"))
                        .size(px(10.5))
                        .strong()
                        .color(p.warn),
                );
                ui.label(
                    RichText::new(tr("the core would not take these"))
                        .size(px(10.0))
                        .color(p.muted),
                );
            });
            for exe in &ignored {
                Self::lead_row(ui, 0.0, |ui| {
                    ui.label(
                        RichText::new(exe)
                            .size(px(10.5))
                            .monospace()
                            .color(p.text),
                    );
                    ui.with_layout(Self::trailing_layout(), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr("Remove")).size(px(10.0)).color(p.muted),
                                )
                                .fill(p.card_hi)
                                .rounding(Rounding::same(6.0))
                                .min_size(egui::vec2(0.0, 20.0)),
                            )
                            .clicked()
                        {
                            drop.push(exe.clone());
                        }
                    });
                });
            }
            if !drop.is_empty() {
                self.st.split.retain(|r| !drop.iter().any(|d| d.eq_ignore_ascii_case(&r.exe)));
                self.save();
            }
            ui.add_space(6.0);
        }
        ui.add_space(10.0);
        if snap.session.is_empty() && self.st.split.is_empty() {
            ui.label(
                RichText::new(
                    tr("No programs seen yet. Connect once and this list fills with the executables that used the tunnel."),
                )
                .size(px(11.5))
                .color(p.muted),
            );
        }
        // The rows are the rules that exist plus the programs that are running
        // without one. A list built from traffic alone loses the row the moment
        // a rule starts working, because a blocked program has no traffic - and
        // that is the row the rule has to be undone from.
        let rows = v2rayrust::design::apps::rows(&self.st.split, &snap.session);
        let mut change: Option<(String, usize)> = None;
        for row in &rows {
            let name = &row.name;
            let path = &row.path;
            let down = row.down;
            let up = row.up;
            // the program's own icon: read from the executable the first time
            // this row is drawn, then it is just a picture. A row with no
            // executable behind it (the residual row, a service Windows will
            // not open) gets a drawn square with a window in it, so the gap is
            // a mark rather than a hole.
            let key = row.key();
            if !self.icons.contains_key(&key) {
                let tex = path.as_deref().and_then(|p| {
                    v2rayrust::programicon::file_icon_rgba(p, 32).map(|(w, h, px)| {
                        let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
                        ui.ctx().load_texture(
                            format!("icon:{key}"),
                            img,
                            egui::TextureOptions::LINEAR,
                        )
                    })
                });
                self.icons.insert(key.clone(), tex);
            }
            // What a rule can hold is the program's file name. For a row that
            // comes from a stored rule that is the rule's own value, whether or
            // not the program is running now.
            let offerable = row.exe.clone();
            let active = match row.rule {
                Some(store::SplitMode::Direct) => 1,
                Some(store::SplitMode::Block) => 2,
                _ => 0,
            };
            // The rule is keyed by the file name, so two chrome.exe from two
            // folders are one rule. The full path is the only way to see which
            // program a row is, and a row with no executable says so.
            if self.apps_rules_only && row.rule.is_none() {
                // the filter the header offers: a row with no rule of its own
                continue;
            }
            let hover = match (path.as_deref(), row.rule.is_some()) {
                (Some(p), _) => p.to_string(),
                // a rule outlives its program: the row is here to be undone
                (None, true) => tr("Not running. The rule is still in the config; set it back to Proxy to remove it.").to_string(),
                (None, false) => trf("{} has no program file behind it, so it cannot be a rule.", &[&name]),
            };
            Self::lead_row(ui, 0.0, |ui| {
                // The rule column and the counter are the row's trailing width,
                // and they come out of the line first: what is left is the name
                // column. Taking them out afterwards is what let a long path on
                // a narrow window push the control past the edge of the page, so
                // the name column is measured and bounded here instead.
                // the counter is measured rather than guessed: a row of two
                // big numbers is wider than a row of two small ones, and the
                // name column is what is left after both
                // a row that is not running has no traffic to show, and
                // "0B / 0B" on it would read as a measurement
                let counter_text = if row.running {
                    format!(
                        "{} / {}",
                        v2rayrust::usage::fmt_bytes(down),
                        v2rayrust::usage::fmt_bytes(up)
                    )
                } else {
                    String::new()
                };
                let counter_w = ui
                    .painter()
                    .layout_no_wrap(
                        counter_text.clone(),
                        FontId::proportional(px(10.5)),
                        Color32::WHITE,
                    )
                    .size()
                    .x
                    + 8.0;
                let name_w = (ui.available_width() - 190.0 - counter_w - 18.0).max(140.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(name_w, 34.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        match self.icons.get(&key).and_then(|t| t.as_ref()) {
                            Some(tex) => {
                                ui.image(egui::load::SizedTexture::new(
                                    tex.id(),
                                    egui::vec2(20.0, 20.0),
                                ))
                                .on_hover_text(&hover);
                            }
                            None => {
                                let (r, tile) = ui.allocate_exact_size(
                                    egui::vec2(20.0, 20.0),
                                    egui::Sense::hover(),
                                );
                                tile.on_hover_text(&hover);
                                // A letter tile for the rows with no executable
                                // behind them: the same rounded square, in a
                                // colour picked from the app's own palette by the
                                // name itself, with the first letter on top. Same
                                // name, same colour, every session, so a service
                                // is recognisable at a glance.
                                let tiles = [p.accent, p.mauve, p.sky, p.green, p.peach, p.teal];
                                let i = v2rayrust::programicon::tile_index(name, tiles.len());
                                ui.painter().rect_filled(r, Rounding::same(5.0), tiles[i]);
                                ui.painter().text(
                                    r.center(),
                                    Align2::CENTER_CENTER,
                                    v2rayrust::programicon::tile_letter(name),
                                    FontId::new(px(11.5), FontFamily::Proportional),
                                    p.on_accent,
                                );
                            }
                        }
                        ui.add_space(6.0);
                        // the name on top, the full path in monospace under it,
                        // cut in the middle so the drive, which tells two
                        // installations of the same program apart, and the file
                        // name both stay readable
                        let room = (ui.available_width() - 6.0).max(60.0);
                        let shown = match (path.as_deref(), row.rule.is_some()) {
                            // a rule outlives its program, and the row says so
                            // instead of claiming there is no program file
                            (None, true) => tr("Not running").to_string(),
                            (None, false) => tr("no program file").to_string(),
                            (Some(full), _) => v2rayrust::design::text::elide_middle(full, room, |s| {
                                ui.painter()
                                    .layout_no_wrap(
                                        s.to_string(),
                                        FontId::monospace(px(9.5)),
                                        Color32::WHITE,
                                    )
                                    .size()
                                    .x
                            }),
                        };
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(RichText::new(name).size(px(12.0)).color(p.text).monospace())
                                .on_hover_text(&hover);
                            ui.label(
                                RichText::new(shown)
                                    .size(px(9.5))
                                    .monospace()
                                    .color(p.overlay0),
                            )
                            .on_hover_text(&hover);
                        });
                    },
                );
                if !counter_text.is_empty() {
                    ui.label(
                        RichText::new(counter_text)
                            .size(px(10.5))
                            .color(p.muted),
                    );
                }
                // The rule column is the row's trailing column: pinned to the
                // right edge in English and the left edge in Arabic, with the
                // space between it and the name growing with the window. It used
                // to follow the name in reading order, so on a wide window the
                // buttons stopped a third of the way across.
                ui.with_layout(Self::trailing_layout(), |ui| {
                    match &offerable {
                        Some(exe) => {
                            // The row's own key is the salt: one control per
                            // program, so the press says which program it was on
                            if let Some(i) = Self::segmented(
                                ui,
                                &key,
                                &["Proxy", "Direct", "Block"],
                                active,
                                190.0,
                                24.0,
                            ) {
                                if i != active {
                                    change = Some((exe.clone(), i));
                                }
                            }
                        }
                        // no rule is offered for a row the core could not match,
                        // and the reason is on the row rather than in a log
                        None => {
                            ui.label(RichText::new(t("no program file")).size(px(10.5)).color(p.muted));
                        }
                    }
                });
            });
            ui.add_space(4.0);
        }
        if let Some((exe, segment)) = change {
            let mode = v2rayrust::vpn::apply_rule_segment(&mut self.st.split, &exe, segment);
            self.save();
            // say it took effect only if a rule will really be in the config:
            // the line that lied for nine releases is the one that said this
            if v2rayrust::vpn::press_took(&self.st.split, &exe, mode) {
                // With a tunnel up the sentence has to say what is still true:
                // the running core keeps the rules it started with, so a rule
                // that was just removed is still in force until a reconnect.
                // Saying only "takes effect on the next connection" left him
                // with a program that looked unblocked and had no internet.
                if self.state.phase == Phase::Idle {
                    self.log(format!(
                        "{exe}: {}. Takes effect on the next connection.",
                        mode.label()
                    ));
                } else {
                    self.log(format!(
                        "{exe}: {}. The tunnel is up, so the core that is running still has the rule it started with: this applies when you reconnect.",
                        mode.label()
                    ));
                }
            } else {
                self.log(format!(
                    "warning: {exe}: {} was not written as a rule, because this app cannot read it as a program file. Nothing changed.",
                    mode.label()
                ));
            }
        }
    }

}
