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
        let snap = self.traffic.lock().map(|g| g.session.clone()).unwrap_or_default();
        ui.label(
            RichText::new(
                tr("Every program goes through the tunnel unless you say otherwise here. A rule takes effect on the next connection, and a name this app cannot read as a program file is ignored, so the traffic stays in the tunnel."),
            )
            .size(11.5)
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
            // The buttons are laid out first, in the direction this row trails
            // in, so they take the edge they are pinned to and the counts flow
            // away from them. With the counts first, a long one pushed the two
            // buttons past the right edge of the window and the "rules only"
            // chip was drawn cut in half.
            ui.with_layout(Self::trailing_layout(), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (text, only) in [(tr("rules only"), true), (tr("all"), false)] {
                    let on = self.apps_rules_only == only;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(text)
                                    .size(10.0)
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
                        .size(10.5)
                        .strong()
                        .color(p.warn),
                );
                ui.label(
                    RichText::new(tr("the core would not take these"))
                        .size(10.0)
                        .color(p.muted),
                );
            });
            for exe in &ignored {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(exe)
                            .size(10.5)
                            .monospace()
                            .color(p.text),
                    );
                    ui.with_layout(Self::trailing_layout(), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(tr("Remove")).size(10.0).color(p.muted),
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
        if snap.is_empty() {
            ui.label(
                RichText::new(
                    tr("No programs seen yet. Connect once and this list fills with the executables that used the tunnel."),
                )
                .size(11.5)
                .color(p.muted),
            );
        }
        let mut change: Option<(String, usize)> = None;
        for (name, path, down, up) in &snap {
            // the program's own icon: read from the executable the first time
            // this row is drawn, then it is just a picture. A row with no
            // executable behind it (the residual row, a service Windows will
            // not open) gets a drawn square with a window in it, so the gap is
            // a mark rather than a hole.
            let key = path.clone().unwrap_or_else(|| format!("name:{name}"));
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
            // What a rule can hold is the program's file name, and a row with
            // no image behind it is a label, not a program. This is the value
            // that goes into the config, so it is the value the rule stores.
            let offerable = v2rayrust::vpn::split_exe_for(name, path.as_deref());
            // The row reads the rule the way the config does, by the value the
            // rule holds. Comparing the stored rule with the display name is
            // what hid a written rule from this page.
            let current = v2rayrust::vpn::split_row_state(&self.st.split, offerable.as_deref());
            let active = match current {
                Some(store::SplitMode::Direct) => 1,
                Some(store::SplitMode::Block) => 2,
                _ => 0,
            };
            // The rule is keyed by the file name, so two chrome.exe from two
            // folders are one rule. The full path is the only way to see which
            // program a row is, and a row with no executable says so.
                        if self.apps_rules_only && active == 0 {
                // the filter the header offers: a row with no rule of its own
                continue;
            }
            let hover = match path.as_deref() {
                Some(p) => p.to_string(),
                None => trf("{} has no program file behind it, so it cannot be a rule.", &[&name]),
            };
            ui.horizontal(|ui| {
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
                        // A letter tile for the rows with no executable behind
                        // them: the same rounded square, in a colour picked from
                        // the app's own palette by the name itself, with the
                        // first letter on top. Same name, same colour, every
                        // session, so a service is recognisable at a glance.
                        let tiles = [p.accent, p.mauve, p.sky, p.green, p.peach, p.teal];
                        let i = v2rayrust::programicon::tile_index(name, tiles.len());
                        ui.painter().rect_filled(r, Rounding::same(5.0), tiles[i]);
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            v2rayrust::programicon::tile_letter(name),
                            FontId::new(11.5, FontFamily::Proportional),
                            p.on_accent,
                        );
                    }
                }
                ui.add_space(6.0);
                                {
                    // the name on top, the full path in monospace under it,
                    // truncated from the left so the file name stays readable;
                    // two chrome.exe from two folders are one rule, and the path
                    // is the only way to notice
                    let shown = match path.as_deref() {
                        Some(full) => {
                            // The name column is what is left after the rule
                            // column and the counter, so the path is cut to the
                            // width the row really has, and both ends stay: the
                            // drive, which tells two installations apart, and
                            // the file name, which is the program.
                            let room = (ui.available_width() - 190.0 - 104.0 - 18.0).max(60.0);
                            v2rayrust::design::text::elide_middle(full, room, |s| {
                                ui.painter()
                                    .layout_no_wrap(
                                        s.to_string(),
                                        FontId::monospace(9.5),
                                        Color32::WHITE,
                                    )
                                    .size()
                                    .x
                            })
                        }
                        None => "no program file".to_string(),
                    };
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(RichText::new(name).size(12.0).color(p.text).monospace())
                            .on_hover_text(&hover);
                        ui.label(
                            RichText::new(shown)
                                .size(9.5)
                                .monospace()
                                .color(p.overlay0),
                        )
                        .on_hover_text(&hover);
                    });
                    ui.add_space(4.0);
                }
                
                ui.label(
                    RichText::new(format!(
                        "{} / {}",
                        v2rayrust::usage::fmt_bytes(*down),
                        v2rayrust::usage::fmt_bytes(*up)
                    ))
                    .size(10.5)
                    .color(p.muted),
                );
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
                            ui.label(RichText::new(t("no program file")).size(10.5).color(p.muted));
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
            if v2rayrust::vpn::rule_would_emit(&self.st.split, &exe, mode) {
                self.log(format!(
                    "{exe}: {}. Takes effect on the next connection.",
                    mode.label()
                ));
            } else {
                self.log(format!(
                    "warning: {exe}: {} was not written as a rule, because this app cannot read it as a program file. Nothing changed.",
                    mode.label()
                ));
            }
        }
    }

}
