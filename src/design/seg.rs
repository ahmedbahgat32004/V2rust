//! A segmented control: a few words in one track, the active one filled.
//!
//! This lives in the library rather than in the window for one reason: the ids.
//! egui gives a child `Ui` the id of its parent plus a constant, so every row of
//! a list that drew one of these registered the *same* widget id. egui keeps one
//! rect per id and the last one written wins, so the control in every row but
//! the last was painted but never pressable - and the last one was only pressable
//! while it was on screen. That is why the Proxy/Direct/Block column on the Apps
//! page was dead for every program: the press was landing on an id whose rect was
//! somebody else's, or nobody's.
//!
//! The salt is the fix and the rule: a control drawn inside a repeated block must
//! carry the identity of the item it belongs to. `a_press_lands_on_the_row_it_was
//! _aimed_at` presses the first row's "Direct" and checks that the second row did
//! not take it, which is the failure the missing salt produced.

use egui::{Align2, Color32, FontId, Rect, Rounding};

use crate::fonts::px;

/// The four colours the control needs, taken from the window's palette by the
/// caller: nothing here knows about a theme.
#[derive(Clone, Copy, Debug)]
pub struct SegPal {
    /// the track behind the segments
    pub track: Color32,
    /// the fill of the active segment
    pub fill: Color32,
    /// the words on the active segment
    pub on: Color32,
    /// the words on the rest
    pub ink: Color32,
}

/// Which segment a press landed on, and where the track was drawn.
#[derive(Clone, Copy, Debug)]
pub struct SegOut {
    pub pressed: Option<usize>,
    pub rect: Rect,
}

/// The rect of segment `i` of `n` inside a track.
pub fn segment_rect(track: Rect, n: usize, i: usize) -> Rect {
    let n = n.max(1) as f32;
    let sw = track.width() / n;
    let sx = track.left() + i as f32 * sw;
    Rect::from_min_max(
        egui::pos2(sx + 2.0, track.top() + 2.0),
        egui::pos2(sx + sw - 2.0, track.bottom() - 2.0),
    )
}

/// Draw the control and say which segment was pressed.
pub fn segmented(
    ui: &mut egui::Ui,
    salt: &str,
    labels: &[&str],
    active: usize,
    w: f32,
    h: f32,
    pal: &SegPal,
) -> Option<usize> {
    segmented_at(ui, salt, labels, active, w, h, pal).pressed
}

/// The same, also saying where it was drawn, so a caller (or a test) can aim at
/// a segment instead of guessing its position.
pub fn segmented_at(
    ui: &mut egui::Ui,
    salt: &str,
    labels: &[&str],
    active: usize,
    w: f32,
    h: f32,
    pal: &SegPal,
) -> SegOut {
    // every widget inside this block is scoped to the salt, so two rows drawing
    // the same control are two controls
    ui.push_id(salt, |ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
        ui.painter().rect_filled(rect, Rounding::same(8.0), pal.track);
        let mut pressed = None;
        for (i, lab) in labels.iter().enumerate() {
            let r = segment_rect(rect, labels.len(), i);
            let resp = ui.interact(r, ui.id().with(("seg", *lab)), egui::Sense::click());
            let sel = i == active;
            if sel {
                ui.painter().rect_filled(r, Rounding::same(7.0), pal.fill);
            }
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                crate::lang::tr_any_shaped(lab),
                FontId::proportional(px(12.0)),
                if sel { pal.on } else { pal.ink },
            );
            if resp.clicked() {
                pressed = Some(i);
            }
        }
        SegOut { pressed, rect }
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Event, PointerButton, RawInput};

    fn pal() -> SegPal {
        SegPal {
            track: Color32::from_gray(40),
            fill: Color32::from_gray(200),
            on: Color32::BLACK,
            ink: Color32::GRAY,
        }
    }

    /// One frame of a two-row page, drawn the way the Apps page draws it: a row
    /// per program, the control in the row's trailing column.
    fn frame(
        ctx: &egui::Context,
        click: Option<egui::Pos2>,
    ) -> (Vec<Option<usize>>, Vec<Rect>) {
        let mut input = RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(720.0, 400.0))), ..Default::default() };
        if let Some(p) = click {
            input.events.push(Event::PointerMoved(p));
            input.events.push(Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            });
            input.events.push(Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            });
        }
        let mut pressed = Vec::new();
        let mut rects = Vec::new();
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for row in 0..2 {
                    ui.horizontal(|ui| {
                        ui.label("chrome.exe");
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                let out = segmented_at(
                                    ui,
                                    &format!("row{row}"),
                                    &["Proxy", "Direct", "Block"],
                                    0,
                                    190.0,
                                    24.0,
                                    &pal(),
                                );
                                pressed.push(out.pressed);
                                rects.push(out.rect);
                            },
                        );
                    });
                }
            });
        });
        (pressed, rects)
    }

    /// Two frames so the hit test has a rect to find, then the press.
    fn press(ctx: &egui::Context, row: usize) -> Vec<Option<usize>> {
        let _ = frame(ctx, None);
        let (_, rects) = frame(ctx, None);
        let target = segment_rect(rects[row], 3, 1).center();
        frame(ctx, Some(target)).0
    }

    #[test]
    fn a_press_lands_on_the_row_it_was_aimed_at() {
        let ctx = egui::Context::default();
        let pressed = press(&ctx, 0);
        assert_eq!(
            pressed[0],
            Some(1),
            "the row the press was aimed at takes the press"
        );
        assert_eq!(
            pressed[1], None,
            "and no other row reports a press it did not get"
        );
    }

    #[test]
    fn the_second_row_takes_its_own_press() {
        let ctx = egui::Context::default();
        let pressed = press(&ctx, 1);
        assert_eq!(pressed[1], Some(1), "the second row's own Direct");
        assert_eq!(pressed[0], None, "the first row is untouched");
    }

    #[test]
    fn a_segment_sits_inside_the_track_it_belongs_to() {
        let track = Rect::from_min_size(pos2(10.0, 20.0), vec2(190.0, 24.0));
        for i in 0..3 {
            let r = segment_rect(track, 3, i);
            assert!(track.contains_rect(r), "segment {i} is inside its track");
        }
        assert!(segment_rect(track, 3, 0).right() < segment_rect(track, 3, 1).left());
        assert!(segment_rect(track, 3, 1).right() < segment_rect(track, 3, 2).left());
    }
}
