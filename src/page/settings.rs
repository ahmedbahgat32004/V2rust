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
            heading(ui, p, title);
            for (t, tone) in chips {
                chip(ui, p, t, *tone);
            }
        });
    }

/// A section title, as a heading rather than as something to press.
///
/// It used to be drawn as the same accent pill a button uses, fill and border
/// and glow included, so a card's name looked exactly like a control: nothing in
/// the card said which of the two shapes did something when pressed. The words
/// now carry the heading - the accent colour, heavier, a size up, no box - and
/// the pill stays for the chips that can be pressed.
pub fn heading(ui: &mut egui::Ui, p: &Pal, text: &str) {
    ui.label(
        RichText::new(crate::lang::tr_any_shaped(text))
            .size(px(13.0))
            .strong()
            .color(p.neon),
    );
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
        // a row with nothing in the lead slot, which is most of them
        row_with_lead(ui, p, label, hint, tip, 0.0, |_, _| {}, control_w, control)
    }

    /// A row with a lead slot as well as a control slot.
    ///
    /// The lead slot is for the thing the row is *about* - a colour's swatch and
    /// the word that says it cannot be changed - and it is drawn first in reading
    /// order, at the leading edge, which is the right in Arabic. The control slot
    /// is for the thing the row *does*: a toggle, a button, a value, and it stays
    /// at the trailing edge. A swatch in the control slot reads as something to
    /// press, and it puts the colour the row is about at the far end of the row
    /// from the words that name it.
    // the row's pieces are its arguments, and the two slots are the point: a
    // struct here would be one more place to forget a piece when a row gains one
    #[allow(clippy::too_many_arguments)]
    pub fn row_with_lead(
        ui: &mut egui::Ui,
        p: &Pal,
        label: &str,
        hint: Option<&str>,
        tip: &str,
        lead_w: f32,
        lead: impl FnOnce(&mut egui::Ui, egui::Rect),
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
        let shape = crate::layout::row_shape(available, control_w + lead_w);
        let words_w = crate::layout::words_width(available, control_w + lead_w);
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
        if lead_w > 0.0 {
            let lr = egui::Rect::from_min_size(
                egui::pos2(
                    if rtl { rect.right() - lead_w } else { rect.left() },
                    rect.center().y - 12.0,
                ),
                egui::vec2(lead_w, 24.0),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(lr));
            lead(&mut child, lr);
        }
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
            rect.right() - lead_w - label_galley.size().x
        } else {
            rect.left() + lead_w
        };
        ui.painter().galley(egui::pos2(lx, ty), label_galley.clone(), p.text);
        if let Some(g) = &hint_galley {
            let hx = if rtl {
                rect.right() - lead_w - g.size().x
            } else {
                rect.left() + lead_w
            };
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
        // an empty list has no leading edge to put a choice on, and `n - 1` on
        // an empty list is an underflow that panics the page: the render found
        // this one on the first frame
        if lead_right() && !labels.is_empty() {
            let n = labels.len();
            let active = active.min(n - 1);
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
/// Why the kill switch is being armed: a network move rebuilt the plan, or a
/// click turned the switch on while a connection was up.
///
/// It is here rather than in the window because the page names it - the row that
/// turns the switch on has to say which of the two happened - and a library page
/// cannot reach back into the binary to name its own rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RearmKind {
    Moved,
    Toggled,
}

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
    /// Arm the kill switch again for a server, and why.
    fn start_rearm(&mut self, srv: &crate::link::Server, kind: RearmKind);
    /// The complaint about the two DNS fields taken together.
    fn dns_pair_error(&mut self) -> &mut Option<String>;
    /// Whether a resolver lookup is in flight.
    fn resolver_lookup_busy(&self) -> bool;
    /// What went wrong with the start-with-Windows switch, if anything.
    fn autostart_error(&mut self) -> &mut Option<String>;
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
            // shaped: `tr_any` returns the Arabic as written, and a page draws the
            // shaped form - the unshaped one comes out with its letters in the
            // wrong order, which is what the first render of this page showed
            ui.label(
                RichText::new(crate::lang::tr_any_shaped(who).to_string())
                    .size(px(10.5))
                    .color(p.muted),
            );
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

pub fn draw_settings<H: SettingsHost>(host: &mut H, ui: &mut egui::Ui) {
        let ads_before = host.st().ads_url.clone();
        let p = host.pal();
        let mut dirty = false;
        let q = host.settings_query().clone();
        ui.data_mut(|d| d.insert_temp(egui::Id::new("settings_query"), q.clone()));
        // The page above this one already scrolls it: Settings is a column of
        // cards like every other page, so it must not open a second scroll area
        // inside the page's.
        let _ = ui.scope(|ui| {
            ui.add_space(6.0);
            crate::page::settings::settings_search(ui, &p, host.settings_query());
            ui.add_space(18.0);

            // ---- Interface: the three things he changes without thinking.
            if crate::page::settings::section_on(&q, "Connection") {
                // The chip reads the same predicate the rest of the window reads:
                // a setting that is on with nothing in the firewall is not green,
                // whatever the mode says. `ks_in_force` is the count the arming
                // plan returned, not a live query, so this costs nothing per frame.
                let ks_chip = match crate::ksstate::chip(
                    // while an arm is on a worker the switch reads off, and the
                    // chip must not promise more than the row does
                    crate::flow::ks_shown(host.st().kill_switch, host.ks_pending_on()),
                    host.ks_in_force(),
                    host.ks_reduced(),
                    host.mode() == crate::vpn::Mode::Vpn,
                ) {
                    crate::ksstate::Chip::Off => ("kill switch off", ChipTone::Neutral),
                    crate::ksstate::Chip::NewOnly => {
                        // armed, but covering new connections only: he chose
                        // fail-closed, so this is a smaller promise and it is said
                        // here, where the switch's own state already shows
                        ("armed · new connections only", ChipTone::Warn)
                    }
                    crate::ksstate::Chip::Armed => ("armed · kill switch", ChipTone::Ok),
                    crate::ksstate::Chip::VpnOnly => ("armed · VPN mode only", ChipTone::Err),
                    crate::ksstate::Chip::NotArmed => ("on · not in the firewall", ChipTone::Err),
                };
                let insecure = host.st().allow_insecure || host.st().allow_insecure_ciphers;
                let mut chips: Vec<(&str, ChipTone)> = vec![ks_chip, ("gvisor", ChipTone::Neutral)];
                if insecure {
                    chips.push(("insecure allowed", ChipTone::Warn));
                }
                crate::page::settings::group(ui, &p, "Connection", &chips, |ui| {
                    // The row reads off until an arm's filters are actually in
                    // the firewall: a switch that says on while nothing is armed
                    // is worse than the freeze it used to cost.
                    let was_kill = crate::flow::ks_shown(
                        host.st().kill_switch,
                        host.ks_pending_on(),
                    );
                    let mut shown = was_kill;
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "Kill switch",
                        Some("Block traffic if the tunnel drops. A crash of this app drops the block with it, so a crash leaves the machine unprotected."),
                        "Off is the normal setting. With it on, a tunnel that drops takes the machine offline instead of letting traffic out unguarded. What still gets out is only what the tunnel needs: its connection to your server, and name lookups to the DNS servers this PC is set to use - permitted by address, because Windows cannot tell the filter which program sent a packet. Local housekeeping stays allowed too, and none of it leaves the local network: loopback, the link-local ranges, DHCP on ports 67 and 68, and mDNS on 5353. The block belongs to this program: close the app and it is gone.",
                        &mut shown,
                    );
                    if host.st().kill_switch && host.ks_reduced() {
                        ui.label(
                            RichText::new(crate::lang::tr(
                                "The switch is covering new connections only: the server's address could not be resolved before connecting, so a connection that was already open is not held back.",
                            ))
                            .size(px(11.0))
                            .color(p.warn),
                        );
                    }
                    if shown != was_kill {
                        use crate::flow::KsToggle;
                        match crate::flow::on_kill_switch_toggle(
                            shown,
                            host.state().phase == crate::design::state::Phase::Idle,
                            host.ks_pending_on(),
                        ) {
                            KsToggle::ArmOnWorker => {
                                crate::gaps::note("kill switch turned on");
                                host.st().kill_switch = true;
                                // the arm is for the server the tunnel is on, which
                                // is not the selection when a paste moved it
                                let current = host.st().current().cloned();
                    match host.state().identity(current.as_ref()).cloned() {
                                    Some(srv) => {
                                        // the arm opens a firewall session and
                                        // adds every filter: a worker, never this
                                        // frame
                                        host.set_ks_pending(true);
                                        host.start_rearm(&srv, crate::page::settings::RearmKind::Toggled);
                                    }
                                    // no server to arm for: the connect will
                                    None => host.set_ks_pending(false),
                                }
                            }
                            KsToggle::SaveForConnect => {
                                host.st().kill_switch = true;
                            }
                            KsToggle::Disarm => {
                                crate::gaps::note("kill switch turned off");
                                host.st().kill_switch = false;
                                host.set_ks_pending(false);
                                // the switch takes the filters off at once, not
                                // at the next connect; deleting them is cheap
                                // enough to do in this frame
                                host.disarm_kill_switch();
                            }
                            KsToggle::Ignore => {}
                        }
                    }
                    crate::page::settings::hairline(ui, &p);
                    let was_fail_closed = host.st().fail_closed;
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "Fail closed",
                        Some("Keep blocking if the core dies."),
                        "Off is the normal setting, and it is what the app has always done: a dead tunnel releases the filters, so the machine goes back to its ordinary network. On is for someone who would rather have no network than an unguarded one: the window then says traffic is blocked and offers Retry and Disconnect. Quitting, exiting, disconnecting and a crash all still release the filters - the crash case because the filters live in a session Windows tears down with the process.",
                        &mut host.st().fail_closed,
                    );
                    if host.st().fail_closed != was_fail_closed {
                        let line = if host.st().fail_closed {
                            "Fail closed is on: a tunnel that dies keeps the kill switch blocking."
                        } else {
                            "Fail closed is off: the filters come off with the tunnel, as before."
                        };
                        host.log(line.to_string());
                    }
                    crate::page::settings::hairline(ui, &p);
                    let was_ipv6 = host.st().ipv6;
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "IPv6 through the tunnel",
                        Some("Off refuses IPv6 inside the tunnel. On carries it through the server."),
                        "Off is the safe setting: with it off, no IPv6 traffic leaves this machine on a path the server does not carry. Names are answered with no IPv6 address at all, and any IPv6 traffic that reaches the tunnel is refused rather than sent - so the machine's IPv6 cannot go round the tunnel either. On means IPv6 addresses travel inside the connection to the server, which is fine for a server that only has IPv4, and slower than IPv4. Turn it on only if something you use needs IPv6. Either way it takes effect on the next connection. The address next to Home is read over IPv4 when this is off, so it is the IPv4 the tunnel uses; a dual-stack site can still show the server's own IPv6, because that is the server's outbound, not this machine's.",
                        &mut host.st().ipv6,
                    );
                    if host.st().ipv6 != was_ipv6 && host.state().phase != crate::design::state::Phase::Idle {
                        host.log("The IPv6 setting takes effect on the next connection.".to_string());
                    }
                    crate::page::settings::hairline(ui, &p);
                    let was_quic = host.st().allow_quic;
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "Allow QUIC (UDP 443)",
                        Some("Off refuses UDP 443, so browsers use TCP."),
                        "Off is the safe setting: a QUIC connection is refused with an immediate error and the browser retries the same request over TCP without any wait, so pages load the same and only the UDP path is gone. Turn it on if an app or a game that uses UDP 443 stops working. Either way it takes effect on the next connection.",
                        &mut host.st().allow_quic,
                    );
                    if host.st().allow_quic != was_quic && host.state().phase != crate::design::state::Phase::Idle {
                        host.log("The QUIC setting takes effect on the next connection.".to_string());
                    }
                    crate::page::settings::hairline(ui, &p);
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "Bypass the local network",
                        Some("Send the local network straight out instead of through the tunnel."),
                        "Send the local network straight out instead of through the tunnel.",
                        &mut host.st().bypass_lan,
                    );
                    crate::page::settings::hairline(ui, &p);
                    let was_insecure = host.st().allow_insecure;
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "Allow Insecure (TLS)",
                        Some("Connect even when the server's certificate cannot be verified."),
                        "Connect even when the server's certificate cannot be verified. Only a server you set up yourself should ever need this.",
                        &mut host.st().allow_insecure,
                    );
                    if host.st().allow_insecure && !was_insecure && !host.st().insecure_confirmed {
                        // The switch covers every server, so it is answered once
                        // for all of them: the sentence says what is given up,
                        // and he does not see it again until he turns the check
                        // back on and off again.
                        host.st().allow_insecure = false;
                        host.confirm_insecure();
                    } else if !host.st().allow_insecure && was_insecure {
                        // the check is back on, so the answer is forgotten and
                        // the next time he turns it off he is told again
                        host.st().insecure_confirmed = false;
                        dirty = true;
                    }
                    crate::page::settings::hairline(ui, &p);
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "Allow Insecure Ciphers (TLS)",
                        Some("Also offer the static-RSA key exchange Go turns off by default."),
                        "Also offer the static-RSA key exchange that Go turns off by default.",
                        &mut host.st().allow_insecure_ciphers,
                    );
                });
                ui.add_space(18.0);
            }

            if crate::page::settings::section_on(&q, "DNS") {
                let r = crate::dns::Resolver::from_stored(&host.st().dns);
                let (active, name) = match r {
                    // Automatic is Cloudflare's DoH, and a file written before the
                    // default moved still says "auto": it reads as the machine's
                    // resolver now, so both land on the same chip.
                    crate::dns::Resolver::System | crate::dns::Resolver::Automatic => {
                        (0, "System")
                    }
                    crate::dns::Resolver::Google => (1, "Google"),
                    crate::dns::Resolver::Cloudflare => (2, "Cloudflare"),
                    crate::dns::Resolver::Custom(_) => (3, "Custom"),
                };
                crate::page::settings::group(
                    ui,
                    &p,
                    "DNS",
                    &[(name, ChipTone::Neutral)],
                    |ui| {
                        if let Some(i) = crate::page::settings::choice_row(
                            ui,
                            &p,
                            "Resolver",
                            "System asks this machine's resolver. Google and Cloudflare send the same lookups over HTTPS inside the tunnel.",
                            "seg:dns",
                            &["System", "Google", "Cloudflare", "Custom"],
                            active,
                            380.0,
                        ) {
                            host.st().dns = match i {
                                0 => "system".into(),
                                1 => "google".into(),
                                2 => "cloudflare".into(),
                                _ => {
                                    // the fields are the custom value now: what
                                    // he typed last time, or a sane start
                                    let v = if host.dns().0.trim().is_empty() {
                                        "1.1.1.1".to_string()
                                    } else {
                                        host.dns().0.trim().to_string()
                                    };
                                    *host.dns().0 = v.clone();
                                    format!("custom:{v}")
                                }
                            };
                            *host.dns_errors().0 = None;
                            dirty = true;
                        }
                        // A resolver setting is not a security choice by itself:
                        // a plain one answers with no authentication, so the page
                        // says what that means. The DoH options say nothing - they
                        // are authenticated by TLS, and a warning there would be
                        // the same lie the other way round.
                        if r.plain_line().is_some() {
                            ui.add_space(4.0);
                            crate::page::paragraph(
                                ui,
                                // unshaped: `paragraph` wraps first and shapes
                                // the lines, and a shaped string cannot be
                                // wrapped without putting its tail on top
                                crate::lang::tr_plain("This DNS server is not authenticated: the answer comes back with no check at all, so anyone on the network can forge it. If that matters to you, choose Google or Cloudflare, because both are encrypted."),
                                10.5,
                                p.warn,
                            );
                        }
                        // One setting, as he asked for it. Custom is the only
                        // choice that has fields, and those fields are then both
                        // what the tunnel asks and what resolves the server's
                        // name - the same two addresses, said once.
                        if active == 3 {
                            let narrow = crate::layout::row_shape(
                                ui.available_width(),
                                420.0,
                            ) == crate::layout::Shape::Stacked;
                            let mut save = false;
                            if narrow {
                                crate::page::settings::field_row(ui, 96.0, |ui, _| {
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            crate::page::settings::dns_field(ui, &p, "Primary DNS", host.dns().0, "1.1.1.1", narrow);
                                        });
                                        ui.horizontal(|ui| {
                                            crate::page::settings::dns_field(ui, &p, "Secondary DNS", host.dns().1, "1.0.0.1", narrow);
                                            save = crate::page::settings::save_button(ui, &p);
                                        });
                                    });
                                });
                            } else {
                                crate::page::settings::field_row(ui, 44.0, |ui, _| {
                                    ui.horizontal(|ui| {
                                        crate::page::settings::dns_field(ui, &p, "Primary DNS", host.dns().0, "1.1.1.1", narrow);
                                        crate::page::settings::dns_field(ui, &p, "Secondary DNS", host.dns().1, "1.0.0.1", narrow);
                                        save = crate::page::settings::save_button(ui, &p);
                                    });
                                });
                            }
                            if save {
                                let a = crate::dns::validate_input(host.dns().0);
                                let b = crate::dns::validate_server_addr(host.dns().1);
                                match (a, b) {
                                    (Ok(a), Ok(b)) => {
                                        // the tunnel asks the primary, and the
                                        // server's name is resolved through both
                                        *host.dns().0 = a.clone();
                                        *host.dns().1 = b.clone();
                                        host.st().dns = format!("custom:{a}");
                                        host.st().dns_primary = a;
                                        host.st().dns_secondary = b;
                                        *host.dns_errors().0 = None;
                                        *host.dns_pair_error() = None;
                                        dirty = true;
                                    }
                                    (Err(e), _) | (_, Err(e)) => *host.dns_errors().0 = Some(e),
                                }
                            }
                            if let Some(e) = &*host.dns_errors().0 {
                                ui.label(RichText::new(e.clone()).size(px(11.0)).color(p.err));
                            }
                        } else {
                            // Nothing to type: the choice already says what
                            // resolves the server's name, and the page says it
                            // back so he can see it rather than trust the row.
                            let primary = host.st().dns_primary.clone();
                            let secondary = host.st().dns_secondary.clone();
                            let name_dns = crate::dns::server_name_dns(&r, &primary, &secondary);
                            crate::page::paragraph(
                                ui,
                                &crate::lang::trf_plain(
                                    "The server's own name is resolved with this choice too: {}.",
                                    &[&if name_dns.is_set() {
                                        name_dns.summary()
                                    } else {
                                        // plain: this sentence is wrapped and
                                        // shaped by `paragraph`, and a shaped
                                        // argument would stop that happening
                                        crate::lang::tr_plain("this machine's own resolver")
                                            .to_string()
                                    }],
                                ),
                                10.5,
                                p.muted,
                            );
                        }
                        crate::page::settings::hairline(ui, &p);
                        let udp = host.st().dns_proto == "udp";
                        let mut udp_now = udp;
                        if crate::page::settings::toggle_row(
                            ui,
                            &p,
                            "Plain DNS over UDP",
                            Some("Ask plain resolvers over UDP instead of TCP inside the tunnel."),
                            "Ask plain resolvers over UDP instead of TCP inside the tunnel.",
                            &mut udp_now,
                        ) {
                            host.st().dns_proto =
                                if udp_now { "udp".to_string() } else { "tcp".to_string() };
                            dirty = true;
                        }
                        crate::page::settings::hairline(ui, &p);
                        dirty |= crate::page::settings::toggle_row(
                            ui,
                            &p,
                            "DNS over HTTP/3",
                            Some("Use HTTP/3 for an https resolver. Ignored for a plain address."),
                            "Use HTTP/3 for an https resolver. Ignored for a plain address.",
                            &mut host.st().dns_h3,
                        );
                        crate::page::settings::hairline(ui, &p);
                        dirty |= crate::page::settings::toggle_row(
                            ui,
                            &p,
                            "Fake IP for names",
                            Some("Answer names with a placeholder address so the tunnel carries the name itself."),
                            "Answer names with a placeholder address so the tunnel carries the name itself.",
                            &mut host.st().dns_fakeip,
                        );
                        crate::page::settings::hairline(ui, &p);
                        let was_ads = host.st().block_ads;
                        dirty |= crate::page::settings::toggle_row(
                            ui,
                            &p,
                            "Block known ad domains",
                            Some("Reject the domains in a rule set you paste below."),
                            "Reject the domains in a rule set you paste below. Nothing is shipped with the app.",
                            &mut host.st().block_ads,
                        );
                        crate::page::settings::field_row(ui, 40.0, |ui, _| {
                            ui.add(
                                egui::TextEdit::singleline(&mut host.st().ads_url)
                                    .desired_width(ui.available_width() - 8.0)
                                    .hint_text(crate::lang::tr("https://… the address of a rule set (.srs)"))
                                    .font(TextStyle::Monospace),
                            );
                        });
                        if host.st().block_ads && !crate::vpn::valid_ads_url(&host.st().ads_url) {
                            ui.label(
                                RichText::new(crate::lang::tr("Paste an https address for the rule set, or turn the switch off. A rule set is downloaded and parsed, so it never comes over plain http."))
                                    .size(px(10.5))
                                    .color(p.err),
                            );
                        }
                        if host.st().ads_url != ads_before {
                            dirty = true;
                        }
                        if host.st().block_ads != was_ads {
                            let line = if host.st().block_ads {
                                "The ad list takes effect on the next connection."
                            } else {
                                "The ad list is off from the next connection."
                            };
                            host.log(line.to_string());
                        }
                        // the lookup: a thing you do when a DNS setting is not
                        // behaving, so it lives here, under the settings
                        crate::page::settings::hairline(ui, &p);
                        let go = crate::page::settings::row(
                            ui,
                            &p,
                            "Look up a name",
                            Some("Ask this PC's resolver what it answers before you change anything here."),
                            "Look up a name with this PC's resolver, to see what it answers before you change anything here.",
                            96.0,
                            |ui, _cr| {
                                let busy = host.resolver_lookup_busy();
                                let label = if busy { crate::lang::tr("Resolving…") } else { crate::lang::tr("Resolve") };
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
                            host.start_resolver_lookup();
                        }
                        crate::page::settings::draw_lookup(host, ui);
                    },
                );
                ui.add_space(18.0);
            }

            if crate::page::settings::section_on(&q, "Appearance") {
                crate::page::settings::group(ui, &p, "Appearance", &[], |ui| {
                    let cur = Pal::index_of(&host.st().theme);
                    // the labels come from the one list the palette keeps, so a
                    // theme added there is offered here without a second edit
                    let names: Vec<&str> = Pal::NAMES.iter().map(|(_, l)| *l).collect();
                    if let Some(i) = crate::page::settings::choice_row(
                        ui,
                        &p,
                        "Theme",
                        "The switch is instant: the colours change in one frame.",
                        "seg:theme",
                        &names,
                        cur,
                        340.0,
                    ) {
                        host.set_theme(Pal::NAMES[i].0);
                    }
                    crate::page::settings::hairline(ui, &p);
                    // ---- The type: the size every string is drawn at, and the
                    // face the Latin half of it is drawn in. The size is one
                    // number the font set carries, so a label, a number and a log
                    // line all move together; the family only ever changes the
                    // Latin, because the Arabic forms stay on the bundled face.
                    let size_labels = [crate::lang::tr("Small"), crate::lang::tr("Normal"), crate::lang::tr("Large"), crate::lang::tr("Largest")];
                    let cur = crate::fonts::scale_index(host.st().font_scale);
                    if let Some(i) = crate::page::settings::choice_row(
                        ui,
                        &p,
                        "Text size",
                        "One scale for every size in the window: the labels, the numbers and the log lines all move together, and the window keeps its shape. It takes effect in the frame you pick it, with no restart.",
                        "seg:fontsize",
                        &size_labels,
                        cur,
                        240.0,
                    ) {
                        host.set_font_scale(crate::fonts::SCALES[i]);
                    }
                    crate::page::settings::hairline(ui, &p);
                    // Only the faces this machine passed the Arabic gate for are
                    // in this row: a face without the letter forms this window
                    // draws would turn every Arabic word into empty boxes, so it
                    // is not offered at all rather than offered and then blamed
                    // on the font.
                    let fam_names: Vec<String> = host
                        .font_families()
                        .iter()
                        .map(|(_, label)| label.clone())
                        .collect();
                    let fam_labels: Vec<&str> = fam_names.iter().map(|s| s.as_str()).collect();
                    let cur = host
                        .font_families()
                        .iter()
                        .position(|(id, _)| *id == host.st().font_family)
                        .unwrap_or(0);
                    if fam_labels.is_empty() {
                        // cannot happen on a build that bundles a face, and a row
                        // that draws an empty control instead of saying so is how
                        // a defect looks like a design
                        ui.label(
                            RichText::new(crate::lang::tr(
                                "No face passed the Arabic check on this machine, so the window draws in the face it carries.",
                            ))
                            .size(px(11.0))
                            .color(p.muted),
                        );
                        return;
                    }
                    if let Some(i) = crate::page::settings::choice_row(
                        ui,
                        &p,
                        "Font",
                        "The face the window draws in. Every face in this row carries the Arabic letter forms the window draws, or it is not in the row at all. Arabic still falls back to the bundled face for anything the chosen one is missing.",
                        "seg:fontface",
                        &fam_labels,
                        cur,
                        300.0,
                    ) {
                        if let Some((id, _)) = host.font_families().get(i) {
                            let id = id.clone();
                            host.set_font_family(&id);
                        }
                    }
                    crate::page::settings::hairline(ui, &p);
                    let cur = match host.st().lang {
                        crate::lang::Lang::Arabic => 0,
                        crate::lang::Lang::English => 1,
                    };
                    if let Some(i) = crate::page::settings::choice_row(
                        ui,
                        &p,
                        "Language",
                        "Arabic is the default. English changes the words, not the design: the same rows, the same order, the same colours.",
                        "seg:lang",
                        &["العربية", "English"],
                        cur,
                        200.0,
                    ) {
                        host.set_lang(if i == 0 {
                            crate::lang::Lang::Arabic
                        } else {
                            crate::lang::Lang::English
                        });
                    }
                    // one rule between two rows: two hairlines here drew a
                    // band twice as thick as every other divider on the page
                    crate::page::settings::hairline(ui, &p);
                    let cur = match host.st().traffic_period_ms {
                        500 => 0,
                        2000 => 2,
                        _ => 1,
                    };
                    if let Some(i) = crate::page::settings::choice_row(
                        ui,
                        &p,
                        "Per-app refresh",
                        "How often the per-app numbers are read from the core. The day file is still written every 5 s.",
                        "seg:period",
                        &["0.5 s", "1 s", "2 s"],
                        cur,
                        210.0,
                    ) {
                        host.st().traffic_period_ms = match i {
                            0 => 500,
                            2 => 2000,
                            _ => 1000,
                        };
                        dirty = true;
                        // the running sampler keeps its old pace until the next
                        // connection, so say that instead of pretending otherwise
                        if host.state().phase != crate::design::state::Phase::Idle {
                            host.log("Per-app refresh changed. It takes effect on the next connection.".to_string());
                        }
                    }
                    crate::page::settings::hairline(ui, &p);
    let mut go = false;
                        let hint = crate::lang::tr(
                            "Every colour the window draws with, in its own window.",
                        );
                        crate::page::settings::row(ui, &p, "Colour editor", Some(hint), "", 200.0, |ui, cr| {
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cr));
                            go = child
                                .button(RichText::new(crate::lang::tr("Open")).size(px(12.0)))
                                .clicked();
                            go
                        });
                        if go {
                            *host.colours_open() = true;
                        }
});
                ui.add_space(18.0);
            }

            if crate::page::settings::section_on(&q, "Servers") {
                crate::page::settings::group(ui, &p, "Servers", &[], |ui| {
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "Update subscriptions automatically",
                        Some("Refresh each subscription on the interval its server asks for."),
                        "With this off, a subscription is downloaded only when you press Refresh in the Subscriptions window. Nothing is ever downloaded from an address you did not add.",
                        &mut host.st().auto_update_subs,
                    );
                    crate::page::settings::hairline(ui, &p);
                    // Whether the list sorts itself when a ping pass finishes.
                    // Off by default: a list that moves on its own is the kind
                    // of thing people either want or hate, and it is his list.
                    // The one switch here that exists for a measurement rather
                    // than for a preference. Off by default: it makes every
                    // connection wait longer, and it is not a fix.
                    crate::page::settings::hairline(ui, &p);
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "Wait 10 seconds for a server that does not answer",
                        Some("For testing: turns some timeouts into slow successes."),
                        "The core gives up on a connection after 6 seconds. This waits 10 instead. It is a measurement, not a fix: a run with it on and a run with it off is how a queue at the server is told apart from a hard limit there.",
                        &mut host.st().dial_timeout_10s,
                    );
                    crate::page::settings::hairline(ui, &p);
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "Sort the list by ping after a ping pass",
                        Some("On: the list switches to ping order by itself when a pass ends."),
                        "On: the server list switches to ping order by itself when a ping pass finishes. Off: it stays in the order you chose and the page offers the switch instead. Neither ever moves a row you are dragging.",
                        &mut host.st().auto_sort_ping,
                    );
                });
                ui.add_space(18.0);
            }

            if crate::page::settings::section_on(&q, "Startup") {
                let mode_chip = if host.mode() == crate::vpn::Mode::Vpn {
                    "VPN mode only"
                } else {
                    "proxy mode"
                };
                crate::page::settings::group(ui, &p, "Startup", &[(mode_chip, ChipTone::Neutral)], |ui| {
                    let was_start = host.st().start_with_windows;
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "Start with Windows",
                        None,
                        "Launch V2RayRust when you sign in to Windows.",
                        &mut host.st().start_with_windows,
                    );
                    if host.st().start_with_windows != was_start {
                        host.apply_autostart();
                    }
                    // what was registered, and what it means when Windows starts
                    // the app without anybody there to answer a prompt. The
                    // sentence does not depend on the path, and this runs on
                    // every frame the page is open, so it is not read here.
                    let plan =
                        crate::autostart::plan(host.mode() == crate::vpn::Mode::Vpn, host.elevated(), "");
                    let note = if host.st().start_with_windows {
                        crate::autostart::note(host.mode() == crate::vpn::Mode::Vpn, &plan).to_string()
                    } else {
                        crate::lang::tr("Off. Nothing is added to Windows, and nothing starts on its own.")
                            .to_string()
                    };
                    // what was registered is a sentence, not a value: it sits
                    // under the switch at the size of a hint
                    if let Some(e) = host.autostart_error().clone() {
                        // the tool's own words, under the switch, where he looked
                        crate::page::lead_row(ui, 18.0, |ui| {
                            crate::page::paragraph(ui, &e, 10.5, p.err);
                        });
                    }
                    crate::page::lead_row(ui, 18.0, |ui| {
                        crate::page::paragraph(ui, &note, 10.5, p.muted);
                    });
                    crate::page::settings::hairline(ui, &p);
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "Connect on launch",
                        Some("Connect to the selected server as soon as the app starts."),
                        "Connect to the selected server as soon as the app starts.",
                        &mut host.st().connect_on_launch,
                    );
                });
                ui.add_space(18.0);
            }

            if crate::page::settings::section_on(&q, "Diagnostics") {
                let log_chip = if host.st().detailed_log {
                    ("verbose · two lines per connection", ChipTone::Warn)
                } else {
                    ("errors only", ChipTone::Neutral)
                };
                crate::page::settings::group(ui, &p, "Diagnostics", &[log_chip], |ui| {
                    let was_detailed = host.st().detailed_log;
                    dirty |= crate::page::settings::toggle_row(
                        ui,
                        &p,
                        "Detailed log (troubleshooting)",
                        Some("Also write the core's per-connection lines."),
                        "Off is the normal setting, and it is what keeps the app light: with it on, the core writes two lines for every connection a program opens, which is hundreds a second while a browser is busy. Errors and warnings are written either way, so a failure is never hidden. Turn it on only when you are asked for a log.",
                        &mut host.st().detailed_log,
                    );
                    if host.st().detailed_log != was_detailed && host.state().phase != crate::design::state::Phase::Idle {
                        host.log("The log setting takes effect on the next connection.".to_string());
                    }
                    crate::page::settings::hairline(ui, &p);
                    let restore = crate::page::settings::row(
                        ui,
                        &p,
                        "Restore network",
                        Some("Put the machine's routes back the way they were."),
                        "Fix-Network.bat in the app folder does the same thing.",
                        120.0,
                        |ui, _| {
                            ui.add(
                                egui::Button::new(
                                    RichText::new(crate::lang::tr("Restore network"))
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
                        host.restore_network();
                    }
                    crate::page::settings::hairline(ui, &p);
                    let check = crate::page::settings::row(
                        ui,
                        &p,
                        "Check the core",
                        Some("Compare the core in this folder with the one this build expects."),
                        "Compares the core in this folder with the core this build expects, and says which is which. Nothing is downloaded, nothing is replaced, and nothing is sent anywhere.",
                        120.0,
                        |ui, _| {
                            ui.add(
                                egui::Button::new(
                                    RichText::new(crate::lang::tr("Check the core")).size(px(11.5)).color(p.text),
                                )
                                .fill(p.card_hi)
                                .rounding(Rounding::same(7.0))
                                .min_size(egui::vec2(112.0, 26.0)),
                            )
                            .clicked()
                        },
                    );
                    if check {
                        host.check_core_update();
                    }
                    if let Some(v) = &host.core_version() {
                        let line = crate::lang::trf("this folder: {}", &[&v.trim()]);
                        crate::page::settings::fact_row(ui, &p, "", &line);
                    }
                    crate::page::settings::hairline(ui, &p);
                    let update = crate::page::settings::row(
                        ui,
                        &p,
                        "Update the core",
                        Some("Download the core built for this release and put it in place."),
                        "Downloads the core built for this release, checks it against the digest built into this copy, asks it for its own version and for the config this app writes, and only then puts it in place. Nothing is replaced while a connection is running.",
                        120.0,
                        |ui, _| {
                            let busy = host.core_update_busy();
                            let running = host.state().phase != crate::design::state::Phase::Idle;
                            ui.add_enabled(
                                !busy && !running,
                                egui::Button::new(
                                    RichText::new(if busy {
                                        crate::lang::tr("Updating the core…")
                                    } else {
                                        crate::lang::tr("Update the core")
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
                        host.update_core();
                    }
                    {
                let dl = *host.core_dl();
                let up = host.core_update().clone();
                match (&dl, &up) {
                        (Some((got, total)), _) if *total > 0 => {
                            let line = crate::lang::trf(
                                "Downloading the core: {} of {} MB…",
                                &[
                                    &format!("{:.1}", *got as f64 / 1_000_000.0),
                                    &format!("{:.1}", *total as f64 / 1_000_000.0),
                                ],
                            );
                            crate::page::settings::fact_row(ui, &p, "", &line);
                        }
                        (_, Some(m)) => {
                            let line = crate::lang::tr_any_shaped(m).to_string();
                            crate::page::settings::fact_row(ui, &p, "", &line);
                        }
                        _ => {}
                    }
                    }
                    crate::page::settings::hairline(ui, &p);
                    let rules = crate::page::settings::row(
                        ui,
                        &p,
                        "Check the rule set for updates",
                        Some("Ask the rule set's address whether it changed."),
                        "Asks the address the rule set comes from whether it changed, and compares the answer with the last one it saw. Nothing is downloaded or replaced.",
                        200.0,
                        |ui, _| {
                            let busy = host.ruleset_busy();
                            ui.add_enabled(
                                !busy,
                                egui::Button::new(
                                    RichText::new(if busy {
                                        crate::lang::tr("Checking…")
                                    } else {
                                        crate::lang::tr("Check the rule set for updates")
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
                        host.check_ruleset_update();
                    }
                    if let Some(m) = &host.ruleset_msg() {
                        let line = m.clone();
                        crate::page::settings::fact_row(ui, &p, "", &line);
                    }
                    crate::page::settings::hairline(ui, &p);
                    let core = match &host.core_version() {
                        Some(v) => format!("sing-box {v}"),
                        None => "sing-box".to_string(),
                    };
                    for (k, v) in [
                        ("App", format!("V2RayRust {}", env!("CARGO_PKG_VERSION"))),
                        ("Core", core),
                        ("Adapter", crate::vpn::TUN_NAME.to_string()),
                        ("Data folder", crate::store::data_dir().display().to_string()),
                        ("Self-test", "V2RayRust.exe --selftest".to_string()),
                    ] {
                        crate::page::settings::fact_row(ui, &p, k, &v);
                    }
                });
                ui.add_space(18.0);
            }

            // A search that finds nothing says so, rather than showing a page
            // with nothing on it and leaving the reason to be guessed.
            if !crate::settings_search::anything(&q) {
                crate::page::lead_row(ui, 20.0, |ui| {
                    ui.label(
                        RichText::new(crate::lang::tr("Nothing matches that search."))
                            .size(px(12.0))
                            .color(p.muted),
                    );
                });
                ui.add_space(18.0);
            }
        });
        if dirty {
            host.save();
        }
    }
