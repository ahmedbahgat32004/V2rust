//! The Colours page: the preview, the groups it lists, and the rows that change
//! one colour.
//!
//! It draws from the library over a host the window implements, so the page can
//! be drawn on a machine that has no window - the same reason the preview above
//! it moved. The colours themselves are the host's: this page asks for the
//! palette and for what has been set by hand, and hands back the value it was
//! given.

use egui::{Align2, FontId, RichText, Rounding, Stroke};

use crate::page::px;
use crate::page::settings::SettingsHost;

/// The three values the Colours page edits, in one borrow: which view the
/// preview shows, which colour is picked, and which group of colours is listed.
/// They are one thing - the page cannot change one without the others - so the
/// host hands them out together rather than one at a time, which would be three
/// mutable borrows of the same window in one call.
pub struct EditorState<'a> {
    pub view: &'a mut usize,
    pub pick: &'a mut Option<String>,
    pub group: &'a mut usize,
}
use crate::theme::Pal;

pub fn colour_editor<H: SettingsHost>(host: &mut H, ui: &mut egui::Ui, p: &Pal) {
        // Which group of colours the list shows, and the preview above it: two
        // rows of tabs, because 48 rows and four screens in one column is a
        // wall, not an editor.
        {
            let e = host.colour_edit();
            crate::page::preview::colour_preview(ui, p, e.view, e.pick, e.group);
        }
        crate::page::settings::hairline(ui, p);
        // One way back for the whole set, and it says how many colours are his.
        let changed = host.st().theme_overrides.len();
        if changed > 0 {
            let hint = crate::lang::trf("{} set by you", &[&changed]);
            let mut go = false;
            crate::page::settings::row(
                ui,
                p,
                "Reset all",
                Some(&hint),
                "Every colour goes back to the theme's own values. The theme itself does not change.",
                150.0,
                |ui, cr| {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cr));
                    go = child
                        .button(RichText::new(crate::lang::tr("Reset all")).size(px(12.0)))
                        .clicked();
                    go
                },
            );
            if go {
                host.reset_colours();
            }
        }
        // The picker is not a panel above the list any more. It is drawn under
        // the row it edits, inside the same block, so the thing being changed
        // and the thing changing it are one object on the page rather than two
        // that only agree by name. `colour_pick` is the one owner of which row
        // that is.
        // Arabic is read from the right, so every row on this page starts at the
    // right edge and the control that acts on the row sits at the far end of the
    // reading direction, which is the left. The headings and the reset-all line
    // already started there; the rows and the tab strip were still the English
    // arrangement, which put the swatch at the left and the reset at the right.
    let rtl = matches!(crate::lang::get(), crate::lang::Lang::Arabic);
    let group_now = (*host.colour_group()).min(Pal::GROUPS.len() - 1);
        ui.add_space(6.0);
        // the groups as tabs, one at a time
        let mut group = group_now;
        ui.add_space(8.0);
        // What to press, on the page, once: the swatch is a button and the
        // outline is a selection, and neither said so on its own.
        crate::page::paragraph(
            ui,
            // unshaped: `paragraph` wraps first and shapes the lines
            crate::lang::tr_plain(
                "Press a colour to change it. The outlined row is the one you picked in the preview.",
            ),
            px(10.5),
            p.muted,
        );
        ui.add_space(4.0);
        let tabs = if rtl {
            egui::Layout::right_to_left(egui::Align::Center)
        } else {
            egui::Layout::left_to_right(egui::Align::Center)
        };
        // one line's worth of height, not the rest of the page: `with_layout`
        // claims every pixel left, which would push the rows off the bottom
        let tabs_h = 26.0;
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), tabs_h), tabs, |ui| {
            ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            for (i, (name, _)) in Pal::GROUPS.iter().enumerate() {
                let on = group == i;
                let b = egui::Button::new(
                    RichText::new(crate::lang::tr_any_shaped(name))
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
        });
        *host.colour_group() = group;
        for (group_index, (group_name, roles)) in Pal::GROUPS.iter().enumerate() {
            if group_index != *host.colour_group() {
                continue;
            }
            crate::page::settings::hairline(ui, p);
            ui.add_space(6.0);
            crate::page::lead_row(ui, 0.0, |ui| {
                ui.label(
                    RichText::new(crate::lang::tr_any_shaped(group_name))
                        .size(px(11.0))
                        .strong()
                        .color(p.muted),
                );
            });
            for role in roles.iter() {
                let cur = p.get(role).unwrap_or(p.text);
                let mine = host.overridden(role);
                let ratio = p.reads(role).unwrap_or(0.0);
                let hex = crate::theme::hex_of(cur);
                let surface = Pal::is_surface(role);
                let hint = if surface && ratio < 4.5 {
                    format!("{hex}  ·  {ratio:.1}  ·  {}", crate::lang::tr("the text on it is hard to read"))
                } else if surface {
                    format!("{hex}  ·  {ratio:.1}  ·  {}", crate::lang::tr("the text on it"))
                } else if ratio < 4.5 {
                    format!(
                        "{hex}  ·  {ratio:.1}  ·  {}",
                        crate::lang::tr("hard to read on the page or the card")
                    )
                } else if mine {
                    format!("{hex}  ·  {ratio:.1}  ·  {}", crate::lang::tr("set by you"))
                } else {
                    format!("{hex}  ·  {ratio:.1}")
                };
                let selected = host.colour_pick().as_deref() == Some(*role);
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
                    let edge = if rtl {
                        egui::Rect::from_min_size(
                            egui::pos2(rect.right() - 2.5, rect.top()),
                            egui::vec2(2.5, rect.height()),
                        )
                    } else {
                        egui::Rect::from_min_size(rect.min, egui::vec2(2.5, rect.height()))
                    };
                    ui.painter().rect_filled(edge, Rounding::same(2.0), p.accent);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, Rounding::same(6.0), p.card_hi);
                }
                let sw = egui::Rect::from_min_size(
                    egui::pos2(
                        if rtl { rect.right() - 12.0 - 34.0 } else { rect.left() + 12.0 },
                        rect.center().y - 9.0,
                    ),
                    egui::vec2(34.0, 18.0),
                );
                ui.painter().rect_filled(sw, Rounding::same(4.0), cur);
                ui.painter().rect_stroke(sw, Rounding::same(4.0), Stroke::new(1.0_f32, p.border));
                let (name_at, name_align, step) = if rtl {
                    (sw.left() - 10.0, Align2::RIGHT_CENTER, -1.0)
                } else {
                    (sw.right() + 10.0, Align2::LEFT_CENTER, 1.0)
                };
                ui.painter().text(
                    egui::pos2(name_at, rect.center().y),
                    name_align,
                    role,
                    FontId::proportional(px(11.5)),
                    p.text,
                );
                ui.painter().text(
                    egui::pos2(name_at + 130.0 * step, rect.center().y),
                    name_align,
                    &hint,
                    FontId::proportional(px(10.0)),
                    p.muted,
                );
                if mine {
                    let back = egui::Rect::from_min_size(
                        egui::pos2(
                            if rtl { rect.left() + 8.0 } else { rect.right() - 58.0 },
                            rect.center().y - 9.0,
                        ),
                        egui::vec2(50.0, 18.0),
                    );
                    let b = ui.put(
                        back,
                        egui::Button::new(
                            RichText::new(crate::lang::tr("Reset")).size(px(10.0)),
                        )
                        .rounding(Rounding::same(4.0)),
                    );
                    if b.clicked() {
                        host.reset_colour(role);
                    }
                }
                if resp.clicked() {
                    let e = host.colour_edit();
                    crate::page::settings::pick_role(role, e.pick, e.group);
                }
                // The picker, in the flow, directly under the row it edits and
                // marked with the same accent edge: the list does not move under
                // his pointer and the eye does not have to match a name in a
                // panel above to a row below.
                if selected {
                    crate::page::settings::picker_under_row(host, ui, p, role);
                }
            }
        }
        // The colours the window makes out of the roles above. They are on the
        // page so the set is complete, and they are read-only because they are
        // not a choice: each one is a role at a fraction of itself, or one role
        // laid over another, and it moves when the role it comes from moves.
        crate::page::settings::hairline(ui, p);
        ui.add_space(6.0);
        crate::page::lead_row(ui, 0.0, |ui| {
            ui.label(
                RichText::new(crate::lang::tr("Derived from these"))
                    .size(px(11.0))
                    .strong()
                    .color(p.muted),
            );
        });
        for (name, made) in crate::page::settings::derived_colours(p) {
            let hex = crate::theme::hex_of(made);
            let hint = format!(
                "{hex}  ·  {follows}",
                follows =
                    crate::lang::tr("follows the colours above, not a setting of its own")
            );
            // the swatch and the word are what the row is about, not something
            // to press, so they lead: same edge as the colour rows above, which
            // is the right in Arabic
            crate::page::settings::row_with_lead(
                ui,
                p,
                name,
                Some(&hint),
                "",
                110.0,
                |ui, lr| {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(lr));
                    // packed against the leading edge of the slot, so the swatch
                    // sits next to the words it belongs to rather than at the far
                    // end of the slot
                    let pack = if rtl {
                        egui::Layout::right_to_left(egui::Align::Center)
                    } else {
                        egui::Layout::left_to_right(egui::Align::Center)
                    };
                    child.with_layout(pack, |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (swatch, _) =
                            ui.allocate_exact_size(egui::vec2(20.0, 14.0), egui::Sense::hover());
                        ui.painter().rect_filled(swatch, Rounding::same(3.0), made);
                        ui.label(
                            RichText::new(crate::lang::tr("read-only"))
                                .size(px(10.0))
                                .color(p.muted),
                        );
                    });
                },
                0.0,
                |_, _| false,
            );
        }
    }
