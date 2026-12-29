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
        // The heading starts at the leading edge: on the right in Arabic, the
        // way the rows below it do. A heading pinned to the left in a right to
        // left page reads as a label on the wrong side of its own card.
        Self::lead_row(ui, 22.0, |ui| {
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
                        .size(px(11.5))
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

    // ---------------------------------------------------------------------
    // The page's shapes: one card per group, one line per setting.
    // ---------------------------------------------------------------------

    /// A line across the card: the seam under a heading, and between rows.
    pub(crate) fn hairline(ui: &mut egui::Ui, p: &Pal) {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(egui::vec2(w, 1.0), egui::Sense::hover());
        ui.painter().rect_filled(r, Rounding::same(0.5), p.border);
    }

    /// The direction the words read in, for the blocks that place widgets
    /// rather than paint them: Arabic starts at the right edge.
    pub(crate) fn lead_layout() -> egui::Layout {
        match v2rayrust::lang::get() {
            v2rayrust::lang::Lang::Arabic => egui::Layout::right_to_left(Align::Center),
            v2rayrust::lang::Lang::English => egui::Layout::left_to_right(Align::Center),
        }
    }

    /// One line laid out in the reading direction, with a height of its own.
    /// `with_layout` claims every pixel left on the page, which would push the
    /// rest of the card off the bottom: this asks for exactly one line.
    pub(crate) fn lead_row(ui: &mut egui::Ui, h: f32, add: impl FnOnce(&mut egui::Ui)) {
        let w = ui.available_width();
        ui.allocate_ui_with_layout(egui::vec2(w, h), Self::lead_layout(), |ui| {
            add(ui);
        });
    }

    /// One group of settings: a card with its heading inside it, and its rows
    /// separated by a hairline instead of by a card each. The heading starts at
    /// the leading edge and carries the group's own state, so a glance at the
    /// top of the card answers what is in force without reading a row.
    pub(crate) fn group<R>(
        ui: &mut egui::Ui,
        p: &Pal,
        title: &str,
        chips: &[(&str, ChipTone)],
        body: impl FnOnce(&mut egui::Ui) -> R,
    ) -> R {
        let mut out: Option<R> = None;
        egui::Frame::none()
            .fill(p.card)
            .stroke(Stroke::new(1.0_f32, p.border))
            .rounding(Rounding::same(12.0))
            .inner_margin(egui::Margin::symmetric(18.0, 14.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                Self::section(ui, p, title, chips);
                ui.add_space(11.0);
                Self::hairline(ui, p);
                ui.add_space(3.0);
                out = Some(body(ui));
            });
        out.expect("a group always draws its body")
    }

    /// Whether this row answers the page's search, in either language: the
    /// words it was written with and the words the table has for them.
    pub(crate) fn row_on(q: &str, label: &str, hint: Option<&str>, tip: &str) -> bool {
        let hint = hint.unwrap_or("");
        let other = format!(
            "{} {} {}",
            v2rayrust::lang::ar(label),
            v2rayrust::lang::ar(hint),
            v2rayrust::lang::ar(tip)
        );
        Self::settings_hit(q, &format!("{label} {hint} {tip} {other}"))
    }

    /// One setting: its words at the leading edge, its control at the trailing
    /// one, and the explanation behind the mark beside the words rather than in
    /// a paragraph under them. Returns whether the control changed anything.
    pub(crate) fn row(
        ui: &mut egui::Ui,
        p: &Pal,
        label: &str,
        hint: Option<&str>,
        tip: &str,
        control_w: f32,
        control: impl FnOnce(&mut egui::Ui, egui::Rect) -> bool,
    ) -> bool {
        let q: String = ui
            .data(|d| d.get_temp(egui::Id::new("settings_query")))
            .unwrap_or_default();
        if !Self::row_on(&q, label, hint, tip) {
            return false;
        }
        // A row is drawn to the width it has, not the width it would like: at
        // his 4K and 200% the window is narrow in logical points, and a
        // description painted on one unwrapped line ran off the edge mid-word.
        // The words wrap, and a row that cannot fit them beside its control puts
        // the control underneath.
        let available = ui.available_width();
        let shape = v2rayrust::layout::row_shape(available, control_w);
        let words_w = v2rayrust::layout::words_width(available, control_w);
        let label_font = FontId::proportional(px(13.5));
        let label_galley = ui.painter().layout(
            v2rayrust::lang::tr_any_shaped(label).to_string(),
            label_font,
            p.text,
            words_w,
        );
        let hint_galley = hint.map(|hs| {
            ui.painter().layout(
                v2rayrust::lang::tr_any_shaped(hs).to_string(),
                FontId::proportional(px(10.5)),
                p.muted,
                words_w,
            )
        });
        let label_h = label_galley.size().y;
        let hint_h = hint_galley.as_ref().map(|g| g.size().y + 3.0).unwrap_or(0.0);
        let text_h = label_h + hint_h;
        let h = match shape {
            v2rayrust::layout::Shape::Side => (text_h + 20.0).max(46.0),
            v2rayrust::layout::Shape::Stacked => text_h + 26.0 + 18.0,
        };
        let w = available;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
        let rtl = Self::lead_right();
        // the control's own rect: on the trailing edge of a side-by-side row, and
        // on its own line under the words when the row stacks
        let cr = match shape {
            v2rayrust::layout::Shape::Side => egui::Rect::from_min_size(
                egui::pos2(
                    if rtl { rect.left() } else { rect.right() - control_w },
                    rect.center().y - 13.0,
                ),
                egui::vec2(control_w, 26.0),
            ),
            v2rayrust::layout::Shape::Stacked => egui::Rect::from_min_size(
                egui::pos2(
                    if rtl {
                        rect.right() - control_w.min(rect.width())
                    } else {
                        rect.left()
                    },
                    rect.top() + text_h + 8.0,
                ),
                egui::vec2(control_w.min(rect.width()), 26.0),
            ),
        };
        let (x, anchor) = if rtl {
            (rect.right(), Align2::RIGHT_TOP)
        } else {
            (rect.left(), Align2::LEFT_TOP)
        };
        let ty = match shape {
            v2rayrust::layout::Shape::Side => {
                if hint.is_some() {
                    rect.top() + 11.0
                } else {
                    rect.top() + (rect.height() - label_h) / 2.0
                }
            }
            v2rayrust::layout::Shape::Stacked => rect.top() + 4.0,
        };
        let _ = anchor;
        // the galley is laid out already: painting it at the row's own leading
        // edge is what makes it wrap inside the row instead of past it
        let lx = if rtl {
            rect.right() - label_galley.size().x
        } else {
            rect.left()
        };
        ui.painter().galley(egui::pos2(lx, ty), label_galley.clone(), p.text);
        if let Some(g) = &hint_galley {
            let hx = if rtl { rect.right() - g.size().x } else { rect.left() };
            ui.painter().galley(egui::pos2(hx, ty + label_h + 3.0), g.clone(), p.muted);
        }
        // the mark: the long explanation, one hover away, so it is kept rather
        // than deleted and it costs the page no line
        let tw = label_galley.size().x;
        let cx = if rtl { x - tw - 12.0 } else { x + tw + 12.0 };
        let centre = egui::pos2(cx, ty + 7.0);
        let mark = ui.interact(
            egui::Rect::from_center_size(centre, egui::vec2(16.0, 16.0)),
            ui.id().with(("info", label)),
            egui::Sense::hover(),
        );
        ui.painter()
            .circle_stroke(centre, 5.5, Stroke::new(1.0_f32, p.overlay0));
        ui.painter().text(
            centre,
            Align2::CENTER_CENTER,
            "i",
            FontId::proportional(px(8.5)),
            p.muted,
        );
        mark.on_hover_text(Self::tip(ui, tip));
        // `new_child` and not `allocate_new_ui`: the latter advances the page's
        // cursor to the child's own rect, which is shorter than the row and
        // lands inside it, so every row overlapped the one after it.
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(cr)
                .layout(egui::Layout::left_to_right(Align::Center)),
        );
        control(&mut child, cr)
    }

    /// One labelled DNS field. A function and not a closure: the two fields
    /// borrow the app's own strings, and a closure that did both could not.
    fn dns_field(
        ui: &mut egui::Ui,
        p: &Pal,
        label: &'static str,
        buf: &mut String,
        hint: &'static str,
        narrow: bool,
    ) {
        ui.label(RichText::new(t(label)).size(px(11.5)).color(p.muted));
        ui.add(
            egui::TextEdit::singleline(buf)
                .desired_width(if narrow { 200.0 } else { 150.0 })
                .hint_text(t(hint))
                .font(TextStyle::Monospace),
        );
    }

    /// The Save button the DNS fields carry, in the one shape the page uses.
    fn save_button(ui: &mut egui::Ui, p: &Pal) -> bool {
        ui.add(
            egui::Button::new(RichText::new(t("Save")).size(px(11.5)).color(p.on_accent))
                .fill(p.accent)
                .rounding(Rounding::same(7.0))
                .min_size(egui::vec2(64.0, 26.0)),
        )
        .clicked()
    }

    /// A row that turns one setting on or off.
    pub(crate) fn toggle_row(
        ui: &mut egui::Ui,
        p: &Pal,
        label: &str,
        hint: Option<&str>,
        tip: &str,
        v: &mut bool,
    ) -> bool {
        let id = ui.id().with(("pill", label));
        let mut now = *v;
        let changed = Self::row(ui, p, label, hint, tip, 44.0, |ui, cr| {
            let pill = egui::Rect::from_center_size(cr.center(), egui::vec2(40.0, 20.0));
            if Self::pill(ui, pill, p, now, id) {
                now = !now;
                true
            } else {
                false
            }
        });
        if changed {
            *v = now;
        }
        changed
    }

    /// A row whose control is a choice of a few words: the language, the theme,
    /// the resolver, how often the per-app numbers are read.
    // One argument per thing the row draws, deliberately: a struct here would be
    // one more place to forget a field when a setting gains a part, and every
    // caller would carry it for the two rows that use it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn choice_row(
        ui: &mut egui::Ui,
        p: &Pal,
        label: &str,
        tip: &str,
        salt: &str,
        labels: &[&str],
        active: usize,
        w: f32,
    ) -> Option<usize> {
        let mut pick = None;
        Self::row(ui, p, label, None, tip, w + 10.0, |ui, cr| {
            let track = egui::Rect::from_center_size(cr.center(), egui::vec2(w, 26.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(track));
            pick = Self::segmented(&mut child, salt, labels, active, w, 26.0);
            false
        });
        pick
    }

    /// A field under the row it belongs to: no words of its own, so it reads as
    /// part of the setting above it rather than as another setting.
    pub(crate) fn field_row<R>(
        ui: &mut egui::Ui,
        h: f32,
        add: impl FnOnce(&mut egui::Ui, egui::Rect) -> R,
    ) -> R {
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(egui::vec2(0.0, 5.0)))
                .layout(Self::lead_layout()),
        );
        add(&mut child, rect)
    }

    /// A line of fact: what something is, and what it says right now. No
    /// control, no switch, and no mark: nothing here can be changed.
    pub(crate) fn fact_row(ui: &mut egui::Ui, p: &Pal, label: &str, value: &str) {
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 26.0), egui::Sense::hover());
        let rtl = Self::lead_right();
        let (x, anchor) = if rtl {
            (rect.right(), Align2::RIGHT_CENTER)
        } else {
            (rect.left(), Align2::LEFT_CENTER)
        };
        ui.painter().text(
            egui::pos2(x, rect.center().y),
            anchor,
            v2rayrust::lang::tr_any_shaped(label).as_ref(),
            FontId::proportional(px(11.5)),
            p.muted,
        );
        let (vx, vanchor) = if rtl {
            (rect.left(), Align2::LEFT_CENTER)
        } else {
            (rect.right(), Align2::RIGHT_CENTER)
        };
        ui.painter().text(
            egui::pos2(vx, rect.center().y),
            vanchor,
            value,
            FontId::monospace(px(11.5)),
            p.text,
        );
    }

    /// The page's search: a field that reads as part of the page rather than a
    /// hole cut in it, at the leading edge.
    pub(crate) fn settings_search(&mut self, ui: &mut egui::Ui, p: &Pal) {
        Self::lead_row(ui, 36.0, |ui| {
            egui::Frame::none()
                .fill(p.card)
                .stroke(Stroke::new(1.0_f32, p.border))
                .rounding(Rounding::same(9.0))
                .inner_margin(egui::Margin::symmetric(12.0, 7.0))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_query)
                            .desired_width(250.0)
                            .frame(false)
                            .hint_text(t("Search settings"))
                            .font(TextStyle::Body),
                    );
                });
            if !self.settings_query.trim().is_empty()
                && ui
                    .add(
                        egui::Button::new(RichText::new(t("Clear")).size(px(10.5)).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .clicked()
            {
                self.settings_query.clear();
            }
        });
    }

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
    fn picker_under_row(&mut self, ui: &mut egui::Ui, p: &Pal, role: &str) {
        let mut col = p.get(role).unwrap_or(p.text);
        let hex = v2rayrust::theme::hex_of(col);
        let ratio = p.reads(role).unwrap_or(0.0);
        let full = ui.available_width();
        let left = ui.cursor().left() + 12.0;
        let top = ui.cursor().top();
        let mut moved = false;
        ui.allocate_new_ui(
            egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                egui::pos2(left, top),
                egui::vec2((full - 24.0).max(120.0), 0.0),
            )),
            |ui| {
                egui::Frame::none()
                    .fill(p.card)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.set_width((full - 48.0).max(96.0));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(role).size(px(11.5)).strong().color(p.text));
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(format!("{hex}  ·  {ratio:.1}"))
                                    .size(px(10.0))
                                    .color(p.muted),
                            );
                        });
                        ui.add_space(4.0);
                        if egui::color_picker::color_picker_color32(
                            ui,
                            &mut col,
                            egui::color_picker::Alpha::Opaque,
                        ) {
                            moved = true;
                        }
                    });
            },
        );
        if moved {
            self.set_colour(role, &v2rayrust::theme::hex_of(col));
        }
        ui.add_space(6.0);
    }

    pub(crate) fn colour_view_tabs(&mut self, ui: &mut egui::Ui, p: &Pal) {
        let views = &v2rayrust::preview::PreviewLayout::VIEWS;
        let mut view = self.colour_view.min(views.len() - 1);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (i, name) in views.iter().enumerate() {
                let on = view == i;
                let b = egui::Button::new(
                    RichText::new(v2rayrust::lang::tr(name))
                        .size(px(11.5))
                        .color(if on { p.on_accent } else { p.text }),
                )
                .fill(if on { p.accent } else { p.card_hi })
                .rounding(Rounding::same(6.0));
                if ui.add(b).clicked() {
                    view = i;
                }
            }
        });
        self.colour_view = view;
        ui.add_space(4.0);
    }

    pub(crate) fn colour_editor(&mut self, ui: &mut egui::Ui, p: &Pal) {
        // Which group of colours the list shows, and the preview above it: two
        // rows of tabs, because 48 rows and four screens in one column is a
        // wall, not an editor.
        self.colour_preview(ui, p);
        Self::hairline(ui, p);
        // One way back for the whole set, and it says how many colours are his.
        let changed = self.st.theme_overrides.len();
        if changed > 0 {
            let hint = v2rayrust::lang::trf("{} set by you", &[&changed]);
            let mut go = false;
            Self::row(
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
            Self::hairline(ui, p);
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
                    self.pick_role(role);
                }
                // The picker, in the flow, directly under the row it edits and
                // marked with the same accent edge: the list does not move under
                // his pointer and the eye does not have to match a name in a
                // panel above to a row below.
                if selected {
                    self.picker_under_row(ui, p, role);
                }
            }
        }
        // The colours the window makes out of the roles above. They are on the
        // page so the set is complete, and they are read-only because they are
        // not a choice: each one is a role at a fraction of itself, or one role
        // laid over another, and it moves when the role it comes from moves.
        Self::hairline(ui, p);
        ui.add_space(6.0);
        Self::lead_row(ui, 0.0, |ui| {
            ui.label(
                RichText::new(v2rayrust::lang::tr("Derived from these"))
                    .size(px(11.0))
                    .strong()
                    .color(p.muted),
            );
        });
        for (name, made) in Self::derived_colours(p) {
            let hex = v2rayrust::theme::hex_of(made);
            let hint = format!(
                "{hex}  ·  {follows}",
                follows =
                    v2rayrust::lang::tr("follows the colours above, not a setting of its own")
            );
            Self::row(ui, p, name, Some(&hint), "", 168.0, |ui, cr| {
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

    /// The colours the window makes from the roles rather than reads, with the
    /// name the editor puts on each. Every one of them is a formula that lives
    /// at the drawing site, so the list here has to match those sites: the disc's
    /// fill and a chip's fill are the role laid over the card, a pressed button
    /// is the accent laid over the page, a section's rule is the heading purple
    /// at 60%, and the bloom's outermost ring is the bloom at 10%.
    fn derived_colours(p: &Pal) -> [(&'static str, egui::Color32); 5] {
        [
            ("the disc's fill", v2rayrust::theme::tint(p.state_up, p.card, 0.12)),
            ("a chip's fill", v2rayrust::theme::tint(p.ping_good, p.card, 0.16)),
            ("a pressed button", v2rayrust::theme::tint(p.accent, p.bg, 0.30)),
            ("a section's rule", p.neon.gamma_multiply(0.60)),
            ("the bloom's edge", p.bloom.gamma_multiply(0.10)),
        ]
    }

    /// The preview: the same pieces the colours land on, drawn with the palette
    /// as it stands this frame, so changing a colour changes this in the same
    /// frame. It is a specimen of the real thing, not a picture of it: every
    /// colour below is read from the palette, and the disc is the same shape the
    /// window draws.
    fn colour_preview(&mut self, ui: &mut egui::Ui, p: &Pal) {
        let w = ui
            .available_width()
            .clamp(v2rayrust::preview::PreviewLayout::MIN_WIDTH, 460.0);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(w, v2rayrust::preview::PreviewLayout::HEIGHT),
            egui::Sense::click(),
        );
        // Log is the only view with a tab, because it is the only one whose
        // preview is the panel's own code today. The other three are wired here
        // and come back as tabs the moment each one is the real page: Home's top
        // bar, rail and disc, Servers' header, and Settings' rows.
        // Every paint records the role it used and the rect it used it on, at
        // the site that paints it, so the mark he sees is where the colour
        // really lands and cannot drift from the drawing.
        let mut spots: Vec<(&'static str, egui::Rect)> = Vec::new();
        // by name, not by position: the tabs are a list that grows, and a
        // number here would silently point at the wrong page the day one is
        // added above another
        let view = v2rayrust::preview::PreviewLayout::VIEWS[self.colour_view];
        match view {
            "Servers" => self.preview_servers(ui, rect, p, &mut spots),
            "Home" => self.preview_home(&ui.painter().with_clip_rect(rect), ui, rect, p, &mut spots),
            "Settings" => self.preview_settings(ui, rect, p, &mut spots),
            _ => self.preview_log(ui, rect, p, &mut spots),
        }
        self.mark_spots(ui, rect, p, &spots);
    }

    /// Where the picked colour lands: an outline on every piece that uses it,
    /// and a click on a piece picks the row that paints it.
    fn mark_spots(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        p: &Pal,
        spots: &[(&'static str, egui::Rect)],
    ) {
        let picked = self.colour_pick.clone();
        // the inverse: a click on a piece picks the row that paints it. The
        // smallest rect under the pointer wins, because a chip sits on a row
        // and a row sits on the card.
        if let Some(pos) = ui.ctx().input(|i| i.pointer.interact_pos()) {
            if ui.rect_contains_pointer(rect) && ui.ctx().input(|i| i.pointer.any_click()) {
                let hit = spots
                    .iter()
                    .filter(|(_, r)| r.contains(pos))
                    .min_by(|a, b| {
                        let (a, b) = (a.1.width() * a.1.height(), b.1.width() * b.1.height());
                        a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map(|(role, _)| *role);
                if let Some(role) = hit {
                    self.pick_role(role);
                }
            }
        }
        let Some(role) = picked else {
            return;
        };
        let d = ui.painter().with_clip_rect(rect.expand(3.0));
        let mut first: Option<egui::Rect> = None;
        for (_, r) in spots.iter().filter(|(name, _)| *name == role) {
            let g = r.expand(2.0);
            d.rect_filled(g, Rounding::same(4.0), p.accent.gamma_multiply(0.12));
            d.rect_stroke(g, Rounding::same(4.0), Stroke::new(2.0_f32, p.accent));
            if first.is_none() {
                first = Some(*r);
            }
        }
        // and at least one of them on screen: the preview is the top of a page
        // that can be taller than the window
        if let Some(f) = first {
            ui.scroll_to_rect(f.expand(30.0), Some(egui::Align::Center));
        }
    }

    /// Pick a colour role, and the group that holds it, so its row is on the
    /// page when the preview picked it rather than him.
    fn pick_role(&mut self, role: &str) {
        self.colour_pick = Some(role.to_string());
        for (i, (_, roles)) in Pal::GROUPS.iter().enumerate() {
            if roles.contains(&role) {
                self.colour_group = i;
                break;
            }
        }
    }

    /// The Home screen's own pieces: the disc, the state readout beside it, and
    /// a server row.
    ///
    /// The disc is the page's own function (`home::draw_disc`) with a fixed
    /// frame - connected, burst finished - and the row is the list's own
    /// (`home::draw_server_row`), so what he colours here is what his window
    /// draws. What is fixture is the data: a made-up server, a fixed latency.
    fn preview_home(
        &mut self,
        d: &egui::Painter,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        p: &Pal,
        spots: &mut Vec<(&'static str, egui::Rect)>,
    ) {
        let g = v2rayrust::preview::PreviewLayout::of(rect);
        d.rect_filled(g.card, Rounding::same(10.0), p.card);
        d.rect_stroke(g.card, Rounding::same(10.0), Stroke::new(1.0_f32, p.border));
        spots.push((v2rayrust::preview::role::CARD, g.card));
        spots.push((v2rayrust::preview::role::BORDER, g.card));
        // the disc, at a settled connected state: the ring is whole and the
        // square has landed
        crate::ui::home::draw_disc(
            d,
            g.disc,
            g.disc_r,
            ui.ctx().pixels_per_point(),
            p.state_up,
            true,
            v2rayrust::design::disc::frame(1.0, None),
            p,
            spots,
        );
        // the two text roles, with the words the page puts there
        d.text(
            g.title,
            Align2::LEFT_TOP,
            v2rayrust::lang::tr("Connected"),
            FontId::proportional(px(13.5)),
            p.text,
        );
        d.text(
            g.subtitle,
            Align2::LEFT_TOP,
            "ams1.example.net  ·  42 ms",
            FontId::monospace(px(10.5)),
            p.muted,
        );
        spots.push((
            v2rayrust::preview::role::TEXT,
            egui::Rect::from_min_size(g.title, egui::vec2(120.0, 16.0)),
        ));
        spots.push((
            v2rayrust::preview::role::MUTED,
            egui::Rect::from_min_size(g.subtitle, egui::vec2(170.0, 14.0)),
        ));
        // a row from the list's own function, picked, with its latency chip
        let row_rect = g.row;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row_rect));
        child.set_clip_rect(rect);
        let geom = crate::ui::home::RowGeom::of(row_rect);
        let view = crate::ui::home::ServerRowView {
            name: "Amsterdam",
            addr: "ams1.example.net:443",
            proto: "VMESS + WS",
            // the preview draws the same row the list does, marks and all
            cert: Some("cert expired"),
            latency: Some(("42 ms", p.ping_good)),
            picked: true,
            live: false,
            locked: false,
            lift: 1.0,
        };
        crate::ui::home::draw_server_row(&mut child, p, &view, &geom, [false; 3], spots);
        d.text(
            g.caption,
            Align2::LEFT_CENTER,
            v2rayrust::lang::tr("the pieces these colours land on"),
            FontId::proportional(px(9.5)),
            p.muted,
        );
    }

    /// The Log screen: its header with the buttons that act on it, then the
    /// lines themselves, one plain, one warning, one error, at the card's full
    /// width.
    fn preview_log(&mut self, ui: &mut egui::Ui, rect: egui::Rect, p: &Pal, spots: &mut Vec<(&'static str, egui::Rect)>) {
        let g = v2rayrust::preview::PreviewLayout::of(rect);
        let edge = g.left_edge();
        let w = g.content_width();
        {
            let d = ui.painter().with_clip_rect(rect);
            d.rect_filled(rect, Rounding::same(10.0), p.card);
            d.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, p.border));
            spots.push((v2rayrust::preview::role::CARD, rect));
            spots.push((v2rayrust::preview::role::BORDER, rect));
            spots.push((
                v2rayrust::preview::role::TEXT,
                egui::Rect::from_min_size(egui::pos2(edge, rect.top() + 12.0), egui::vec2(60.0, 16.0)),
            ));
            d.text(
                egui::pos2(edge, rect.top() + 12.0),
                Align2::LEFT_TOP,
                v2rayrust::lang::tr("Log"),
                FontId::proportional(px(12.0)),
                p.text,
            );
            // the three buttons the panel carries, on the right of its header
            let mut bx = rect.right() - v2rayrust::preview::PreviewLayout::PAD - 62.0;
            for label in ["Copy log", "Clear"].iter() {
                let b =
                    egui::Rect::from_min_size(egui::pos2(bx, rect.top() + 8.0), egui::vec2(58.0, 18.0));
                d.rect_filled(b, Rounding::same(5.0), p.card_hi);
                spots.push((v2rayrust::preview::role::CARD_HI, b));
                spots.push((v2rayrust::preview::role::MUTED, b.shrink(4.0)));
                d.text(
                    b.center(),
                    Align2::CENTER_CENTER,
                    v2rayrust::lang::tr(label),
                    FontId::proportional(px(9.5)),
                    p.muted,
                );
                bx -= 64.0;
            }
        }
        // The lines themselves, drawn by the Log panel's own row function over
        // the same row builder the panel uses: this is the real thing, not a
        // picture of it, so a change to a log row lands here too.
        let sample: Vec<String> = [
            "20:41:07 core: started, sing-box 1.14.9",
            "20:41:07 connected to ams1.example.net",
            "20:41:09 ping 42 ms",
            "20:41:10 warning: the resolver answered slowly",
            "20:41:11 error: the core refused the config",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let rows = v2rayrust::logrows::build_rows(&sample, 2, "");
        let area = egui::Rect::from_min_size(
            egui::pos2(edge, rect.top() + 34.0),
            egui::vec2(w, rect.height() - 58.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let _ = v2rayrust::page::log::draw_log_rows(
            &mut child,
            p,
            rows.as_slice(),
            &std::collections::HashSet::new(),
            spots,
        );
    }

    /// The Servers screen: its search row, then the list, one row picked, each
    /// with its latency chip on the right.
    fn preview_servers(&mut self, ui: &mut egui::Ui, rect: egui::Rect, p: &Pal, spots: &mut Vec<(&'static str, egui::Rect)>) {
        let g = v2rayrust::preview::PreviewLayout::of(rect);
        let edge = g.left_edge();
        let w = g.content_width();
        {
            let d = ui.painter().with_clip_rect(rect);
            d.rect_filled(rect, Rounding::same(10.0), p.card);
            d.rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, p.border));
            spots.push((v2rayrust::preview::role::CARD, rect));
            spots.push((v2rayrust::preview::role::BORDER, rect));
        }
        // The bar above the rows is the list's own bar, drawn over example
        // values: the same function the page calls, so a change to the search
        // box or the four orders lands here too. Nothing it returns is written
        // anywhere - a preview cannot change his order.
        let bar = egui::Rect::from_min_size(egui::pos2(edge, rect.top() + 8.0), egui::vec2(w, 24.0));
        let mut bar_child = ui.new_child(egui::UiBuilder::new().max_rect(bar));
        bar_child.set_clip_rect(rect);
        let mut example_search = String::new();
        let mut example_order = v2rayrust::design::servers::SortBy::Name;
        let _ = crate::ui::list::draw_list_bar(
            &mut bar_child,
            p,
            &mut example_search,
            &mut example_order,
            spots,
        );
        // The rows are the list's own rows: the same function the real list calls,
        // over example servers instead of his.
        let example = [
            ("Amsterdam", "ams1.example.net:443", "VMESS + WS", Some(("42 ms", p.ping_good)), false, false),
            ("Frankfurt", "fra1.example.net:443", "VLESS + WS", Some(("96 ms", p.ping_fair)), true, false),
            ("Paris", "par1.example.net:443", "TROJAN", None, false, false),
            ("London", "lon1.example.net:443", "VMESS + WS", Some(("failed", p.err)), false, true),
        ];
        let mut y = rect.top() + 40.0;
        for (i, (name, addr, proto, lat, picked, live)) in example.iter().enumerate() {
            // the rows stop where the card does: a preview that painted past
            // its own edge would be showing him a window that does not exist
            if y + 68.0 > rect.bottom() - 6.0 {
                break;
            }
            let row_rect = egui::Rect::from_min_size(egui::pos2(edge, y), egui::vec2(w, 68.0));
            let geom = crate::ui::home::RowGeom::of(row_rect);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row_rect));
            child.set_clip_rect(rect);
            let view = crate::ui::home::ServerRowView {
                name,
                addr,
                proto,
                cert: None,
                latency: *lat,
                picked: *picked,
                live: *live,
                locked: false,
                lift: if *picked { 1.0 } else { 0.0 },
            };
            crate::ui::home::draw_server_row(&mut child, p, &view, &geom, [false; 3], spots);
            y += 72.0;
            let _ = i;
        }
    }

    /// The Settings screen: one of its groups, drawn by the page's own group
    /// frame, heading, rule and choice rows.
    ///
    /// The rows are `Self::choice_row`, the same function the page calls, over
    /// fixture values: the theme switch and the refresh switch, with the words
    /// the page uses. A press here changes nothing - the index it returns is
    /// dropped - so a preview cannot move a setting.
    fn preview_settings(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        p: &Pal,
        spots: &mut Vec<(&'static str, egui::Rect)>,
    ) {
        spots.push((v2rayrust::preview::role::CARD, rect));
        spots.push((v2rayrust::preview::role::BORDER, rect));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child.set_clip_rect(rect);
        Self::group(&mut child, p, "General", &[], |ui| {
            let names: Vec<&str> = Pal::NAMES.iter().map(|(_, l)| *l).collect();
            let _ = Self::choice_row(
                ui,
                p,
                "Theme",
                "The switch is instant: the colours change in one frame.",
                "seg:preview-theme",
                &names,
                0,
                340.0,
            );
            Self::hairline(ui, p);
            let _ = Self::choice_row(
                ui,
                p,
                "Per-app refresh",
                "How often the per-app numbers are read from the core. The day file is still written every 5 s.",
                "seg:preview-period",
                &["0.5 s", "1 s", "2 s"],
                1,
                210.0,
            );
        });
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
            if Self::section_on(&q, "Connection") {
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
                Self::group(ui, &p, "Connection", &chips, |ui| {
                    // The row reads off until an arm's filters are actually in
                    // the firewall: a switch that says on while nothing is armed
                    // is worse than the freeze it used to cost.
                    let was_kill = v2rayrust::flow::ks_shown(
                        self.st.kill_switch,
                        self.ks_pending_on,
                    );
                    let mut shown = was_kill;
                    dirty |= Self::toggle_row(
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
                                match self.st.current().cloned() {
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
                    Self::hairline(ui, &p);
                    let was_fail_closed = self.st.fail_closed;
                    dirty |= Self::toggle_row(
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
                    Self::hairline(ui, &p);
                    let was_ipv6 = self.st.ipv6;
                    dirty |= Self::toggle_row(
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
                    Self::hairline(ui, &p);
                    let was_quic = self.st.allow_quic;
                    dirty |= Self::toggle_row(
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
                    Self::hairline(ui, &p);
                    dirty |= Self::toggle_row(
                        ui,
                        &p,
                        "Bypass the local network",
                        Some("Send the local network straight out instead of through the tunnel."),
                        "Send the local network straight out instead of through the tunnel.",
                        &mut self.st.bypass_lan,
                    );
                    Self::hairline(ui, &p);
                    let was_insecure = self.st.allow_insecure;
                    dirty |= Self::toggle_row(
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
                    Self::hairline(ui, &p);
                    dirty |= Self::toggle_row(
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

            if Self::section_on(&q, "DNS") {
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
                Self::group(
                    ui,
                    &p,
                    "DNS",
                    &[(name, ChipTone::Neutral)],
                    |ui| {
                        if let Some(i) = Self::choice_row(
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
                                Self::field_row(ui, 96.0, |ui, _| {
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            Self::dns_field(ui, &p, "Primary DNS", &mut self.dns_primary, "1.1.1.1", narrow);
                                        });
                                        ui.horizontal(|ui| {
                                            Self::dns_field(ui, &p, "Secondary DNS", &mut self.dns_secondary, "1.0.0.1", narrow);
                                            save = Self::save_button(ui, &p);
                                        });
                                    });
                                });
                            } else {
                                Self::field_row(ui, 44.0, |ui, _| {
                                    ui.horizontal(|ui| {
                                        Self::dns_field(ui, &p, "Primary DNS", &mut self.dns_primary, "1.1.1.1", narrow);
                                        Self::dns_field(ui, &p, "Secondary DNS", &mut self.dns_secondary, "1.0.0.1", narrow);
                                        save = Self::save_button(ui, &p);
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
                        Self::hairline(ui, &p);
                        let udp = self.st.dns_proto == "udp";
                        let mut udp_now = udp;
                        if Self::toggle_row(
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
                        Self::hairline(ui, &p);
                        dirty |= Self::toggle_row(
                            ui,
                            &p,
                            "DNS over HTTP/3",
                            Some("Use HTTP/3 for an https resolver. Ignored for a plain address."),
                            "Use HTTP/3 for an https resolver. Ignored for a plain address.",
                            &mut self.st.dns_h3,
                        );
                        Self::hairline(ui, &p);
                        dirty |= Self::toggle_row(
                            ui,
                            &p,
                            "Fake IP for names",
                            Some("Answer names with a placeholder address so the tunnel carries the name itself."),
                            "Answer names with a placeholder address so the tunnel carries the name itself.",
                            &mut self.st.dns_fakeip,
                        );
                        Self::hairline(ui, &p);
                        let was_ads = self.st.block_ads;
                        dirty |= Self::toggle_row(
                            ui,
                            &p,
                            "Block known ad domains",
                            Some("Reject the domains in a rule set you paste below."),
                            "Reject the domains in a rule set you paste below. Nothing is shipped with the app.",
                            &mut self.st.block_ads,
                        );
                        Self::field_row(ui, 40.0, |ui, _| {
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
                        Self::hairline(ui, &p);
                        let go = Self::row(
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

            if Self::section_on(&q, "Appearance") {
                Self::group(ui, &p, "Appearance", &[], |ui| {
                    let cur = Pal::index_of(&self.st.theme);
                    // the labels come from the one list the palette keeps, so a
                    // theme added there is offered here without a second edit
                    let names: Vec<&str> = Pal::NAMES.iter().map(|(_, l)| *l).collect();
                    if let Some(i) = Self::choice_row(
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
                    Self::hairline(ui, &p);
                    // ---- The type: the size every string is drawn at, and the
                    // face the Latin half of it is drawn in. The size is one
                    // number the font set carries, so a label, a number and a log
                    // line all move together; the family only ever changes the
                    // Latin, because the Arabic forms stay on the bundled face.
                    let size_labels = [t("Small"), t("Normal"), t("Large"), t("Largest")];
                    let cur = v2rayrust::fonts::scale_index(self.st.font_scale);
                    if let Some(i) = Self::choice_row(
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
                    Self::hairline(ui, &p);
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
                    if let Some(i) = Self::choice_row(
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
                    Self::hairline(ui, &p);
                    let cur = match self.st.lang {
                        v2rayrust::lang::Lang::Arabic => 0,
                        v2rayrust::lang::Lang::English => 1,
                    };
                    if let Some(i) = Self::choice_row(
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
                    Self::hairline(ui, &p);
                    
                    Self::hairline(ui, &p);
                    let cur = match self.st.traffic_period_ms {
                        500 => 0,
                        2000 => 2,
                        _ => 1,
                    };
                    if let Some(i) = Self::choice_row(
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
                    Self::hairline(ui, &p);
    let mut go = false;
                        let hint = v2rayrust::lang::tr(
                            "Every colour the window draws with, in its own window.",
                        );
                        Self::row(ui, &p, "Colour editor", Some(hint), "", 200.0, |ui, cr| {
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

            if Self::section_on(&q, "Servers") {
                Self::group(ui, &p, "Servers", &[], |ui| {
                    dirty |= Self::toggle_row(
                        ui,
                        &p,
                        "Update subscriptions automatically",
                        Some("Refresh each subscription on the interval its server asks for."),
                        "With this off, a subscription is downloaded only when you press Refresh in the Subscriptions window. Nothing is ever downloaded from an address you did not add.",
                        &mut self.st.auto_update_subs,
                    );
                    Self::hairline(ui, &p);
                    // Whether the list sorts itself when a ping pass finishes.
                    // Off by default: a list that moves on its own is the kind
                    // of thing people either want or hate, and it is his list.
                    // The one switch here that exists for a measurement rather
                    // than for a preference. Off by default: it makes every
                    // connection wait longer, and it is not a fix.
                    Self::hairline(ui, &p);
                    dirty |= Self::toggle_row(
                        ui,
                        &p,
                        "Wait 10 seconds for a server that does not answer",
                        Some("For testing: turns some timeouts into slow successes."),
                        "The core gives up on a connection after 6 seconds. This waits 10 instead. It is a measurement, not a fix: a run with it on and a run with it off is how a queue at the server is told apart from a hard limit there.",
                        &mut self.st.dial_timeout_10s,
                    );
                    Self::hairline(ui, &p);
                    dirty |= Self::toggle_row(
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

            if Self::section_on(&q, "Startup") {
                let mode_chip = if self.mode == Mode::Vpn {
                    "VPN mode only"
                } else {
                    "proxy mode"
                };
                Self::group(ui, &p, "Startup", &[(mode_chip, ChipTone::Neutral)], |ui| {
                    let was_start = self.st.start_with_windows;
                    dirty |= Self::toggle_row(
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
                    Self::lead_row(ui, 18.0, |ui| {
                        Self::paragraph(ui, &note, 10.5, p.muted);
                    });
                    Self::hairline(ui, &p);
                    dirty |= Self::toggle_row(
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

            if Self::section_on(&q, "Diagnostics") {
                let log_chip = if self.st.detailed_log {
                    ("verbose · two lines per connection", ChipTone::Warn)
                } else {
                    ("errors only", ChipTone::Neutral)
                };
                Self::group(ui, &p, "Diagnostics", &[log_chip], |ui| {
                    let was_detailed = self.st.detailed_log;
                    dirty |= Self::toggle_row(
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
                    Self::hairline(ui, &p);
                    let restore = Self::row(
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
                    Self::hairline(ui, &p);
                    let check = Self::row(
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
                        Self::fact_row(ui, &p, "", &line);
                    }
                    Self::hairline(ui, &p);
                    let update = Self::row(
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
                            Self::fact_row(ui, &p, "", &line);
                        }
                        (_, Some(m)) => {
                            let line = v2rayrust::lang::tr_any_shaped(m).to_string();
                            Self::fact_row(ui, &p, "", &line);
                        }
                        _ => {}
                    }
                    Self::hairline(ui, &p);
                    let rules = Self::row(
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
                        Self::fact_row(ui, &p, "", &line);
                    }
                    Self::hairline(ui, &p);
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
                        Self::fact_row(ui, &p, k, &v);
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
            Ok(line) => self.log(line),
            Err(e) => {
                // the switch must never read "on" while nothing is set up
                self.log(format!("warning: start with Windows: {e}"));
                self.notice = Some(v2rayrust::autostart::problem_sentence(wanted));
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
