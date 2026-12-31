//! The Settings page's own furniture, in the library.
//!
//! These are the pieces the page is built from - a group's card, a row, a
//! field, a toggle, a choice - and none of them asks the app anything: they
//! take a `Ui` and a palette, which is all a page needs to be drawn on a box
//! that has no window. The bodies are the window's own code, moved.

use egui::{Align, Align2, FontId, RichText, Rounding, Stroke, TextStyle};

use crate::lang::tr;
use crate::page::{lead_layout, lead_right, lead_row, px};
use crate::theme::{tint, Pal};

/// The tone of a section chip: a role, so a chip never invents a colour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChipTone {
    Neutral,
    Ok,
    Warn,
    Err,
}


pub fn section(
        ui: &mut egui::Ui,
        p: &Pal,
        title: &str,
        chips: &[(&str, ChipTone)],
    ) {
        // The heading starts at the leading edge: on the right in Arabic, the
        // way the rows below it do. A heading pinned to the left in a right to
        // left page reads as a label on the wrong side of its own card.
        lead_row(ui, 22.0, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            neon_chip(ui, p, title);
            for (t, tone) in chips {
                chip(ui, p, t, *tone);
            }
        });
    }

pub fn neon_chip(ui: &mut egui::Ui, p: &Pal, text: &str) {
        let neon = p.neon;
        egui::Frame::none()
            .fill(crate::theme::tint(neon, p.bg, 0.28))
            .stroke(Stroke::new(1.0_f32, neon.gamma_multiply(0.60)))
            .rounding(Rounding::same(5.0))
            .inner_margin(egui::Margin::symmetric(8.0, 3.0))
            .show(ui, |ui| {
                let r = ui.label(
                    RichText::new(crate::lang::tr_any_shaped(text))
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

pub fn settings_hit(q: &str, text: &str) -> bool {
        crate::settings_search::hit(q, text)
    }

pub fn section_on(q: &str, name: &str) -> bool {
        crate::settings_search::section_on(q, name)
    }

pub fn hairline(ui: &mut egui::Ui, p: &Pal) {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(egui::vec2(w, 1.0), egui::Sense::hover());
        ui.painter().rect_filled(r, Rounding::same(0.5), p.border);
    }

pub fn group<R>(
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
                section(ui, p, title, chips);
                ui.add_space(11.0);
                hairline(ui, p);
                ui.add_space(3.0);
                out = Some(body(ui));
            });
        out.expect("a group always draws its body")
    }

pub fn row_on(q: &str, label: &str, hint: Option<&str>, tip: &str) -> bool {
        let hint = hint.unwrap_or("");
        let other = format!(
            "{} {} {}",
            crate::lang::ar(label),
            crate::lang::ar(hint),
            crate::lang::ar(tip)
        );
        settings_hit(q, &format!("{label} {hint} {tip} {other}"))
    }

pub fn row(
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
        if !row_on(&q, label, hint, tip) {
            return false;
        }
        // A row is drawn to the width it has, not the width it would like: at
        // his 4K and 200% the window is narrow in logical points, and a
        // description painted on one unwrapped line ran off the edge mid-word.
        // The words wrap, and a row that cannot fit them beside its control puts
        // the control underneath.
        let available = ui.available_width();
        let shape = crate::layout::row_shape(available, control_w);
        let words_w = crate::layout::words_width(available, control_w);
        let label_font = FontId::proportional(px(13.5));
        let label_galley = ui.painter().layout(
            crate::lang::tr_any_shaped(label).to_string(),
            label_font,
            p.text,
            words_w,
        );
        let hint_galley = hint.map(|hs| {
            ui.painter().layout(
                crate::lang::tr_any_shaped(hs).to_string(),
                FontId::proportional(px(10.5)),
                p.muted,
                words_w,
            )
        });
        let label_h = label_galley.size().y;
        let hint_h = hint_galley.as_ref().map(|g| g.size().y + 3.0).unwrap_or(0.0);
        let text_h = label_h + hint_h;
        let h = match shape {
            crate::layout::Shape::Side => (text_h + 20.0).max(46.0),
            crate::layout::Shape::Stacked => text_h + 26.0 + 18.0,
        };
        let w = available;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
        let rtl = crate::page::lead_right();
        // the control's own rect: on the trailing edge of a side-by-side row, and
        // on its own line under the words when the row stacks
        let cr = match shape {
            crate::layout::Shape::Side => egui::Rect::from_min_size(
                egui::pos2(
                    if rtl { rect.left() } else { rect.right() - control_w },
                    rect.center().y - 13.0,
                ),
                egui::vec2(control_w, 26.0),
            ),
            crate::layout::Shape::Stacked => egui::Rect::from_min_size(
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
            crate::layout::Shape::Side => {
                if hint.is_some() {
                    rect.top() + 11.0
                } else {
                    rect.top() + (rect.height() - label_h) / 2.0
                }
            }
            crate::layout::Shape::Stacked => rect.top() + 4.0,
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
        mark.on_hover_text(crate::page::tip(ui, tip));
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

pub fn dns_field(
        ui: &mut egui::Ui,
        p: &Pal,
        label: &'static str,
        buf: &mut String,
        hint: &'static str,
        narrow: bool,
    ) {
        ui.label(RichText::new(tr(label)).size(px(11.5)).color(p.muted));
        ui.add(
            egui::TextEdit::singleline(buf)
                .desired_width(if narrow { 200.0 } else { 150.0 })
                .hint_text(tr(hint))
                .font(TextStyle::Monospace),
        );
    }

pub fn save_button(ui: &mut egui::Ui, p: &Pal) -> bool {
        ui.add(
            egui::Button::new(RichText::new(tr("Save")).size(px(11.5)).color(p.on_accent))
                .fill(p.accent)
                .rounding(Rounding::same(7.0))
                .min_size(egui::vec2(64.0, 26.0)),
        )
        .clicked()
    }

pub fn toggle_row(
        ui: &mut egui::Ui,
        p: &Pal,
        label: &str,
        hint: Option<&str>,
        tip: &str,
        v: &mut bool,
    ) -> bool {
        let id = ui.id().with(("pill", label));
        let mut now = *v;
        let changed = row(ui, p, label, hint, tip, 44.0, |ui, cr| {
            let pill = egui::Rect::from_center_size(cr.center(), egui::vec2(40.0, 20.0));
            if self::pill(ui, pill, p, now, id) {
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

// A choice row is a label, a hint, a tooltip, the options and the width they
// get: the count is the row's shape, not an accident.
#[allow(clippy::too_many_arguments)]
pub fn choice_row(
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
        row(ui, p, label, None, tip, w + 10.0, |ui, cr| {
            let track = egui::Rect::from_center_size(cr.center(), egui::vec2(w, 26.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(track));
            pick = segmented(&mut child, salt, labels, active, w, 26.0);
            false
        });
        pick
    }

pub fn field_row<R>(
        ui: &mut egui::Ui,
        h: f32,
        add: impl FnOnce(&mut egui::Ui, egui::Rect) -> R,
    ) -> R {
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(egui::vec2(0.0, 5.0)))
                .layout(lead_layout()),
        );
        add(&mut child, rect)
    }

pub fn fact_row(ui: &mut egui::Ui, p: &Pal, label: &str, value: &str) {
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 26.0), egui::Sense::hover());
        let rtl = crate::page::lead_right();
        let (x, anchor) = if rtl {
            (rect.right(), Align2::RIGHT_CENTER)
        } else {
            (rect.left(), Align2::LEFT_CENTER)
        };
        ui.painter().text(
            egui::pos2(x, rect.center().y),
            anchor,
            crate::lang::tr_any_shaped(label).as_ref(),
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

pub fn derived_colours(p: &Pal) -> [(&'static str, egui::Color32); 5] {
        [
            ("the disc's fill", crate::theme::tint(p.state_up, p.card, 0.12)),
            ("a chip's fill", crate::theme::tint(p.ping_good, p.card, 0.16)),
            ("a pressed button", crate::theme::tint(p.accent, p.bg, 0.30)),
            ("a section's rule", p.neon.gamma_multiply(0.60)),
            ("the bloom's edge", p.bloom.gamma_multiply(0.10)),
        ]
    }

    /// A small chip that summarises a section, so its state is readable while
    /// the section is closed. The tone is a role, not a colour: a chip that
    /// carries a state gets ok/warn/err, and one that carries a count gets the
    /// neutral surface.
pub fn chip(ui: &mut egui::Ui, p: &Pal, text: &str, tone: ChipTone) {
    let (fill, ink) = match tone {
        ChipTone::Neutral => (p.card_hi, p.muted),
        ChipTone::Ok => (tint(p.ok, p.bg, 0.22), p.ok),
        ChipTone::Warn => (tint(p.warn, p.bg, 0.22), p.warn),
        ChipTone::Err => (tint(p.err, p.bg, 0.22), p.err),
    };
    egui::Frame::none()
        .fill(fill)
        .rounding(Rounding::same(4.0))
        .inner_margin(egui::Margin::symmetric(5.0, 1.5))
        .show(ui, |ui| {
        ui.label(RichText::new(crate::lang::tr_any_shaped(text)).size(px(9.5)).color(ink));
        });
    }

pub fn pill(
        ui: &mut egui::Ui,
        rect: egui::Rect,
        p: &Pal,
        on: bool,
        id: egui::Id,
    ) -> bool {
        let (fill, ink, edge) = if on {
            (tint(p.ok, p.bg, 0.30), p.ok, p.ok)
        } else {
            (p.card_hi, p.muted, p.border)
        };
        let resp = ui.interact(rect, id, egui::Sense::click());
        ui.painter()
            .rect(rect, Rounding::same(8.0), fill, Stroke::new(1.0_f32, edge));
        // The word is translated and shaped like every other word on the page:
        // it was drawn as the raw literal, so every toggle in the Arabic window
        // said "on" and "off" in English while the table had the Arabic for
        // both. Painted, not laid out, so it has to be shaped here.
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            crate::lang::tr_any_shaped(if on { "on" } else { "off" }).as_ref(),
            FontId::proportional(px(9.5)),
            ink,
        );
        resp.clicked()
    }

pub fn segmented(
        ui: &mut egui::Ui,
        salt: &str,
        labels: &[&str],
        active: usize,
        w: f32,
        h: f32,
    ) -> Option<usize> {
        let p = ui
            .ctx()
            .memory(|m| m.data.get_temp::<Pal>(egui::Id::new("pal")))
            .unwrap_or_else(Pal::dark);
        let pal = crate::design::seg::SegPal {
            track: p.card_hi,
            fill: p.accent,
            on: p.on_accent,
            ink: p.muted,
        };
        // The first choice sits at the leading edge, which is the right in
        // Arabic. The library draws left to right, so the list is handed to it
        // reversed and the answer is turned back: the choice a press lands on
        // is the one under the pointer, not the one its index happens to be.
        if lead_right() {
            let n = labels.len();
            let rev: Vec<&str> = labels.iter().rev().copied().collect();
            return crate::design::seg::segmented(ui, salt, &rev, n - 1 - active, w, h, &pal)
                .map(|i| n - 1 - i);
        }
        crate::design::seg::segmented(ui, salt, labels, active, w, h, &pal)
    }

/// What the Settings page asks of the app it is drawn in.
///
/// Three things are deliberately absent. The settings state itself: it is
/// `store::AppState`, which is library data, so the page takes it beside its
/// `Ui` and edits it directly - routing 28 fields through 28 accessors would be
/// ceremony around a struct the page is meant to change. Bin-only types: no
/// `Dialog`, no `RearmKind`, no channel - each is reached through one call, so
/// this trait compiles in the library. And drawing: every item here is a read or
/// a call, never a `Ui`, so a page drawn offscreen is the whole page.
///
/// A field whose change has an effect behind it is never written directly:
/// theme, text size, font, language, the resolver and the kill switch are all
/// methods, because a state write that skips its effect is a setting that shows
/// on screen and not in the app.
pub trait SettingsHost {
    fn st(&mut self) -> &mut crate::store::AppState;

    fn dns(&mut self) -> (&mut String, &mut String);
    fn dns_errors(&mut self) -> (&mut Option<String>, &mut Option<String>);
    fn notice(&mut self) -> &mut Option<String>;
    fn core_update(&mut self) -> &mut Option<String>;
    fn core_dl(&mut self) -> &mut Option<(u64, u64)>;
    fn ruleset_msg(&mut self) -> &mut Option<String>;
    fn settings_query(&mut self) -> &mut String;
    /// The colour editor's own view state: which tab, which group is open, and
    /// which role is picked. Page state, not app state - it decides what the
    /// editor shows and nothing outside the page reads it.
    fn colour_view(&mut self) -> &mut usize;
    fn colour_group(&mut self) -> &mut usize;
    fn colour_pick(&mut self) -> &mut Option<String>;
    /// The palette role the editor writes, as a write with an effect: the theme
    /// is rebuilt and saved with it.
    fn set_colour(&mut self, role: &str, hex: &str);
    fn colours_open(&mut self) -> &mut bool;

    fn pal(&self) -> Pal;
    fn mode(&self) -> crate::vpn::Mode;
    fn state(&self) -> &crate::session_state::SessionState;
    fn elevated(&self) -> bool;
    fn ks_pending_on(&self) -> bool;
    fn ks_reduced(&self) -> bool;
    fn core_version(&self) -> Option<String>;
    fn font_families(&self) -> Vec<(String, String)>;

    fn resolver_busy(&self) -> bool;
    fn core_update_busy(&self) -> bool;
    fn ruleset_busy(&self) -> bool;

    fn set_theme(&mut self, name: &str);
    fn set_font_family(&mut self, id: &str);
    fn set_font_scale(&mut self, s: f32);
    fn set_lang(&mut self, l: crate::lang::Lang);
    fn save(&mut self);
    fn apply_autostart(&mut self);
    fn check_core_update(&mut self);
    fn check_ruleset_update(&mut self);
    fn update_core(&mut self);
    fn start_resolver_lookup(&mut self);
    fn disarm_kill_switch(&mut self);
    /// Rearm for the server the page is holding, which is the selected one and
    /// not necessarily the connected one: the switch can be turned on while
    /// nothing is connected, so the server travels rather than being looked up.
    fn start_rearm_kill_switch(&mut self, srv: &crate::link::Server);
    fn restore_network(&mut self);
    fn confirm_insecure(&mut self);
    fn ks_in_force(&self) -> bool;
    /// The name the resolver row is looking up.
    fn resolver_input(&mut self) -> &mut String;
    /// The answer the resolver row is showing: none, an error, or the list.
    fn resolver_answers(&mut self) -> &mut Option<Result<Vec<std::net::IpAddr>, String>>;
    /// The three values the Colours page edits, in one borrow.
    fn colour_edit(&mut self) -> crate::page::colours::EditorState<'_>;
    /// Put every colour back to the theme's own value.
    fn reset_colours(&mut self);
    /// Put one colour back to the theme's own value.
    fn reset_colour(&mut self, name: &str);
    /// Whether this colour has been set by hand rather than read from the theme.
    fn overridden(&self, name: &str) -> bool;
    /// The kill switch's pending-arm flag, which the row sets when it hands the
    /// arm to a worker and the chip has to read off until it lands.
    fn set_ks_pending(&mut self, v: bool);
    /// The server a kill-switch arm is for: the one the tunnel is on, and the
    /// selection only when nothing is connected. The selection moves when
    /// servers are imported, so it is not an answer to "what is connected".
    fn arm_server(&self) -> Option<crate::link::Server>;
    fn log(&mut self, line: String);
}

/// The search box above the page's cards: one field and its Clear button, in
/// the row that starts at this language's leading edge.
pub fn settings_search(ui: &mut egui::Ui, p: &Pal, q: &mut String) {
        lead_row(ui, 36.0, |ui| {
            egui::Frame::none()
                .fill(p.card)
                .stroke(Stroke::new(1.0_f32, p.border))
                .rounding(Rounding::same(9.0))
                .inner_margin(egui::Margin::symmetric(12.0, 7.0))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(q)
                            .desired_width(250.0)
                            .frame(false)
                            .hint_text(tr("Search settings"))
                            .font(TextStyle::Body),
                    );
                });
            if !q.trim().is_empty()
                && ui
                    .add(
                        egui::Button::new(RichText::new(tr("Clear")).size(px(10.5)).color(p.muted))
                            .fill(p.card_hi)
                            .rounding(Rounding::same(6.0)),
                    )
                    .clicked()
            {
                q.clear();
            }
        });
    }

/// The tabs above the colour editor: one per preview, the chosen one filled.
pub fn colour_view_tabs(ui: &mut egui::Ui, p: &Pal, view: &mut usize) {
        let views = &crate::preview::PreviewLayout::VIEWS;
        let mut chosen = (*view).min(views.len() - 1);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (i, name) in views.iter().enumerate() {
                let on = chosen == i;
                let b = egui::Button::new(
                    RichText::new(crate::lang::tr(name))
                        .size(px(11.5))
                        .color(if on { p.on_accent } else { p.text }),
                )
                .fill(if on { p.accent } else { p.card_hi })
                .rounding(Rounding::same(6.0));
                if ui.add(b).clicked() {
                    chosen = i;
                }
            }
        });
        *view = chosen;
        ui.add_space(4.0);
    }

/// Pick a palette role in the editor: the group it belongs to opens with it.
pub fn pick_role(role: &str, pick: &mut Option<String>, group: &mut usize) {
        *pick = Some(role.to_string());
        for (i, (_, roles)) in Pal::GROUPS.iter().enumerate() {
            if roles.contains(&role) {
                *group = i;
                break;
            }
        }
    }

/// The colour picker that opens under a role's row: the role, its hex, and how
/// well the text reads on it, with the picker itself inside the same card.
pub fn picker_under_row<H: SettingsHost>(host: &mut H, ui: &mut egui::Ui, p: &Pal, role: &str) {
        let mut col = p.get(role).unwrap_or(p.text);
        let hex = crate::theme::hex_of(col);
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
            host.set_colour(role, &crate::theme::hex_of(col));
        }
        ui.add_space(6.0);
    }

pub fn draw_lookup<H: SettingsHost>(host: &mut H, ui: &mut egui::Ui) {
        let p = host.pal();
        // The name, under the row that names it. Enter does what the row's
        // button does, because a field that only answers a mouse is a field
        // that gets typed into twice.
        field_row(ui, 40.0, |ui, _| {
            let field = ui.add(
                egui::TextEdit::singleline(host.resolver_input())
                    .desired_width(320.0)
                    .hint_text(crate::lang::tr("www.example.com"))
                    .font(TextStyle::Monospace),
            );
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                host.start_resolver_lookup();
            }
        });
        // saying which resolver answered matters: with a tunnel up the system
        // resolver is the tunnel's, and the answer comes from there, not from
        // the connection this PC would use otherwise
        let who = if host.state().phase == crate::design::state::Phase::Connected {
            "Answered by this PC's resolver, which is the tunnel's resolver right now."
        } else {
            "Answered by this PC's own resolver, with no tunnel up."
        };
        crate::page::lead_row(ui, 16.0, |ui| {
            ui.label(RichText::new(crate::lang::tr_any(who)).size(px(10.5)).color(p.muted));
        });
        ui.add_space(4.0);
        match host.resolver_answers() {
            None => {
                crate::page::lead_row(ui, 16.0, |ui| {
                    ui.label(
                        RichText::new(
                            tr("Type a name and press Resolve. Every address it answers with is listed, IPv4 and IPv6 apart."),
                        )
                        .size(px(10.5))
                        .color(p.muted),
                    );
                });
            }
            Some(Err(e)) => {
                crate::page::lead_row(ui, 16.0, |ui| {
                    ui.label(RichText::new(e.clone()).size(px(11.0)).color(p.err));
                });
            }
            Some(Ok(list)) if list.is_empty() => {
                crate::page::lead_row(ui, 16.0, |ui| {
                    ui.label(
                        RichText::new(crate::lang::tr("The name came back with no addresses at all."))
                            .size(px(11.0))
                            .color(p.warn),
                    );
                });
            }
            Some(Ok(list)) => {
                let v4 = list.iter().filter(|a| a.is_ipv4()).count();
                let v6 = list.len() - v4;
                let line = if list.len() == 1 {
                    crate::lang::trf("1 address: {} IPv4, {} IPv6", &[&v4, &v6])
                } else {
                    crate::lang::trf("{} addresses: {} IPv4, {} IPv6", &[&list.len(), &v4, &v6])
                };
                crate::page::lead_row(ui, 16.0, |ui| {
                    ui.label(RichText::new(line).size(px(11.0)).color(p.muted));
                });
                for ip in list {
                    let fam = if ip.is_ipv4() { "IPv4" } else { "IPv6" };
                    let addr = ip.to_string();
                    crate::page::lead_row(ui, 20.0, |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(RichText::new(addr).font(FontId::monospace(px(12.5))).color(p.text));
                        ui.label(RichText::new(fam).size(px(10.0)).color(p.muted));
                    });
                }
            }
        }
    }
