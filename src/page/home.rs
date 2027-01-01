//! Home's own drawing, in the library.
//!
//! The server row, the connection disc and the list's bar were the window's,
//! so the two drawings his layout complaints came from could only be looked at
//! by shipping a build. They take a `Ui`, a palette and the values they draw,
//! which is all a page needs to be drawn on a box with no window.
//!
//! The Settings colour editor draws these same pieces as its preview, which is
//! why they moved before the Settings body: a preview that draws its own copy of
//! the row is a picture of a row that does not exist.

use std::f32::consts::FRAC_1_SQRT_2;

use egui::{Align2, Color32, FontId, Rect, RichText, Rounding, Stroke};

use crate::lang::tr;
use crate::page::px;
use crate::theme::{lerp, tint, Pal};

/// The word a row shows in place of a number when its test failed.
///
/// A function and not a literal at the call site: a single word was the one
/// shape the scan in `split_rules.rs` skipped, so this is where the row's word
/// is asked for and where the gate that reads the row's sentence can find it.
pub fn failed_word() -> &'static str {
    tr("failed")
}

/// One server row as it is drawn, with nothing in it the drawing would have to
/// ask the app for: the three lines, the latency reading as text and ink, and
/// the three flags the palette turns into a colour.
pub struct ServerRowView<'a> {
    pub name: &'a str,
    pub addr: &'a str,
    pub proto: &'a str,
    /// The certificate mark, when this server's certificate is not accepted.
    /// Drawn beside the transport, before a connection: the state is visible in
    /// the list, not only on the card once he is already connected.
    pub cert: Option<&'a str>,
    /// The latency reading, if this row has one, and the ink it is drawn in.
    pub latency: Option<(&'a str, Color32)>,
    pub picked: bool,
    pub live: bool,
    pub locked: bool,
    pub lift: f32,
}

pub struct RowGeom {
    pub card: Rect,
    pub ping: Rect,
    pub icons: [Rect; 3],
}

impl RowGeom {
    pub fn of(rect: Rect) -> Self {
        // text stops before the latency readout, so a narrow window trims it
        // with an ellipsis instead of running it under the icons. Arabic reads
        // from the right, so the words take that edge and the glyphs and the
        // reading take the left.
        let rtl = crate::page::lead_right();
        let bx = if rtl {
            rect.left() + 16.0
        } else {
            rect.right() - 16.0 - 3.0 * 30.0
        };
        let mut icons = [Rect::ZERO; 3];
        for (k, slot) in icons.iter_mut().enumerate() {
            // in Arabic the glyphs run leftwards from the words, so the first
            // action is the one nearest the text rather than the one farthest
            // from it: the same order a reader meets them
            let at = if rtl { 2 - k } else { k };
            *slot = Rect::from_min_size(
                egui::pos2(bx + at as f32 * 30.0, rect.center().y - 15.0),
                egui::vec2(30.0, 30.0),
            );
        }
        Self {
            card: rect,
            ping: Rect::from_min_size(
                egui::pos2(
                    if rtl { bx + 3.0 * 30.0 } else { bx - 84.0 },
                    rect.center().y - 12.0,
                ),
                egui::vec2(78.0, 24.0),
            ),
            icons,
        }
    }
}

/// Paint one row: the card, the state bar, the three lines, the latency reading
/// and the three action glyphs. The caller allocates the rectangle, decides the
/// flags and wires every click - so the list and the Colours window's Servers
/// preview draw the same row from the same code, and a change here lands in
/// both or in neither.
pub fn draw_server_row(
    ui: &mut egui::Ui,
    p: &Pal,
    r: &ServerRowView,
    g: &RowGeom,
    icon_hover: [bool; 3],
    // which colour role each piece below was painted with, and where: the
    // colour editor marks those rects, so the mark is the drawing and cannot
    // drift from it
    spots: &mut Vec<(&'static str, egui::Rect)>,
) {
    let rect = g.card;
    // the card rises 2 px and warms slightly as it comes up
    let rr = rect.translate(egui::vec2(0.0, -2.0 * r.lift));
    let fill = if r.locked {
        p.card
    } else if r.picked {
        p.sel_fill
    } else if r.live {
        tint(p.accent, p.card, if p.light { 0.06 } else { 0.09 })
    } else {
        lerp_color(p.card, p.card_hi, r.lift)
    };
    ui.painter().rect(
        rr,
        Rounding::same(10.0),
        fill,
        Stroke::new(
            if r.picked { 1.5_f32 } else { 1.0_f32 },
            if r.picked {
                p.sel_border
            } else if r.live {
                tint(p.accent, p.border, 0.55)
            } else {
                p.border
            },
        ),
    );
    // the fill and the edge, recorded as the roles they were made from
    if r.locked {
        spots.push((crate::preview::role::CARD, rr));
    } else if r.picked {
        spots.push((crate::preview::role::SEL_FILL, rr));
    } else if r.live {
        spots.push((crate::preview::role::CARD, rr));
        spots.push((crate::preview::role::ACCENT, rr));
    } else {
        spots.push((crate::preview::role::CARD, rr));
        spots.push((crate::preview::role::CARD_HI, rr));
    }
    spots.push((
        if r.picked {
            crate::preview::role::SEL_BORDER
        } else if r.live {
            crate::preview::role::ACCENT
        } else {
            crate::preview::role::BORDER
        },
        rr,
    ));
    // one bar, and its colour is the state: the tunnel's row is the accent,
    // a picked row is the mauve
    if r.live || r.picked {
        // one rect, painted and recorded: the spot used to be recorded at the
        // left edge while the bar was painted at the right one in Arabic, so the
        // colour editor's outline hung outside the card, marking nothing
        let bar = egui::Rect::from_min_size(
            egui::pos2(
                if crate::page::lead_right() { rr.right() - 9.0 } else { rr.left() + 6.0 },
                rr.center().y - 13.0,
            ),
            egui::vec2(3.0, 26.0),
        );
        ui.painter().rect_filled(
            bar,
            Rounding::same(2.0),
            if r.live { p.accent } else { p.sel_bar },
        );
        spots.push((
            if r.live {
                crate::preview::role::ACCENT
            } else {
                crate::preview::role::SEL_BAR
            },
            bar,
        ));
    }
    let rtl = crate::page::lead_right();
    let tx = if rtl { rr.right() - 18.0 } else { rr.left() + 18.0 };
    let tmax = if rtl {
        tx - (g.ping.right() + 14.0)
    } else {
        (g.icons[0].left() - 92.0) - tx
    };
    let (anchor, talign) = if rtl {
        (Align2::RIGHT_CENTER, Align2::RIGHT_CENTER)
    } else {
        (Align2::LEFT_CENTER, Align2::LEFT_CENTER)
    };
    // a dimmed row is read, not guessed at: the palette defines the ink
    let dim = |c: Color32| if r.locked { p.dim_text } else { c };
    let ink = if r.locked {
        crate::preview::role::DIM_TEXT
    } else {
        crate::preview::role::TEXT
    };
    // The words are anchored at `tx` and run away from it, so their rects have
    // to run the same way: anchored at the right edge in Arabic they used to
    // extend to the right, and the colour editor's outline hung outside the card
    // marking nothing.
    let words_rect = |top: f32, h: f32| {
        let w = tmax.max(20.0);
        egui::Rect::from_min_size(
            egui::pos2(if rtl { tx - w } else { tx }, rr.top() + top),
            egui::vec2(w, h),
        )
    };
    spots.push((ink, words_rect(12.0, 34.0)));
    spots.push((
        if r.locked {
            crate::preview::role::DIM_TEXT
        } else {
            crate::preview::role::ACCENT
        },
        words_rect(50.0, 12.0),
    ));
    ui.painter().text(
        egui::pos2(tx, rr.top() + 20.0),
        anchor,
        fit(ui, r.name, FontId::proportional(px(13.5)), tmax),
        FontId::proportional(px(13.5)),
        dim(p.text),
    );
    ui.painter().text(
        egui::pos2(tx, rr.top() + 40.0),
        anchor,
        fit(ui, r.addr, FontId::monospace(px(12.5)), tmax),
        FontId::monospace(px(12.5)),
        dim(p.text),
    );
    let proto_w = ui
        .painter()
        .layout_no_wrap(
            r.proto.to_string(),
            FontId::proportional(px(10.5)),
            dim(p.accent),
        )
        .size()
        .x;
    ui.painter().text(
        egui::pos2(tx, rr.top() + 54.0),
        anchor,
        fit(ui, r.proto, FontId::proportional(px(10.5)), tmax),
        FontId::proportional(px(10.5)),
        dim(p.accent),
    );
    if let Some(mark) = r.cert {
        // Its own line, under the transport and on the same edge: beside the
        // tag it shared pixels with it - a shaped Arabic mark is wider than the
        // Latin tag it sat next to, and the two were measured against different
        // strings.
        let _ = proto_w;
        let _ = talign;
        let shaped = crate::lang::tr_any_shaped(mark);
        let drawn = fit(ui, shaped.as_ref(), FontId::proportional(px(10.5)), tmax);
        let galley = ui
            .painter()
            .layout_no_wrap(drawn.to_string(), FontId::proportional(px(10.5)), p.warn);
        let at = egui::pos2(tx, rr.top() + 72.0);
        // the mark's own rect, so the editor marks what was painted and a test
        // can hold it to its own line
        let mark_rect = egui::Rect::from_min_size(
            egui::pos2(
                if rtl { at.x - galley.size().x } else { at.x },
                at.y - galley.size().y / 2.0,
            ),
            galley.size(),
        );
        spots.push((crate::preview::role::WARN, mark_rect));
        ui.painter().galley(
            egui::pos2(mark_rect.left(), mark_rect.top()),
            galley,
            p.warn,
        );
    }
    if let Some((text, ink)) = r.latency {
        if !text.is_empty() {
            let role = if ink == p.ping_good {
                crate::preview::role::PING_GOOD
            } else if ink == p.ping_fair {
                crate::preview::role::PING_FAIR
            } else if ink == p.err {
                crate::preview::role::ERR
            } else if ink == p.warn {
                crate::preview::role::WARN
            } else {
                crate::preview::role::TEXT
            };
            spots.push((role, g.ping));
            ui.painter().text(
                if rtl {
                    egui::pos2(g.ping.left() + 4.0, g.ping.center().y)
                } else {
                    egui::pos2(g.ping.right() - 4.0, g.ping.center().y)
                },
                if rtl { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER },
                text,
                FontId::monospace(px(11.0)),
                if r.locked { ink.gamma_multiply(0.75) } else { ink },
            );
        }
    }
    for (k, slot) in g.icons.iter().enumerate() {
        let hovered = icon_hover[k] && !r.locked;
        if hovered {
            ui.painter()
                .rect_filled(slot.shrink(3.0), Rounding::same(6.0), p.card);
        }
        let col = if r.locked {
            p.dim_icon
        } else if hovered {
            p.text
        } else {
            p.muted
        };
        spots.push((
            if r.locked {
                crate::preview::role::DIM_ICON
            } else if hovered {
                crate::preview::role::TEXT
            } else {
                crate::preview::role::MUTED
            },
            *slot,
        ));
        draw_glyph(ui.painter(), *slot, k as u8, col);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_disc(
    d: &egui::Painter,
    c: egui::Pos2,
    r: f32,
    ppp: f32,
    tone: Color32,
    towards_connected: bool,
    f: crate::design::disc::Frame,
    p: &Pal,
    spots: &mut Vec<(&'static str, egui::Rect)>,
) {
    let disc_rect = egui::Rect::from_center_size(c, egui::vec2(r * 2.0, r * 2.0));
    // the tone is one of the palette's four state roles; which one is the
    // caller's decision, and this is where it gets recorded
    let tone_role = if tone == p.state_bad {
        crate::preview::role::STATE_BAD
    } else if tone == p.state_up {
        crate::preview::role::STATE_UP
    } else {
        crate::preview::role::STATE_WORKING
    };
    // The theme's bloom, if it has one: a few soft rings behind the disc in the
    // bloom colour, so a theme with a glow gets it without a second drawing
    // path. The other three themes set their bloom to their own card colour,
    // which draws nothing visible.
    if p.bloom != p.card {
        for (k, a) in [(1.25_f32, 0.10_f32), (1.16, 0.16), (1.07, 0.24)] {
            d.circle_filled(c, r * k, p.bloom.gamma_multiply(a));
        }
        spots.push((
            crate::preview::role::BLOOM,
            egui::Rect::from_center_size(c, egui::vec2(r * 2.5, r * 2.5)),
        ));
    }
    let fill = if towards_connected {
        tint(tone, p.bg, 0.12)
    } else {
        p.overlay0
    };
    d.circle_filled(c, r, fill);
    spots.push((tone_role, disc_rect));
    if !towards_connected {
        spots.push((crate::preview::role::OVERLAY0, disc_rect));
    }
    let ring_col = if towards_connected { tone } else { p.state_down };
    spots.push((
        if towards_connected {
            tone_role
        } else {
            crate::preview::role::STATE_DOWN
        },
        disc_rect,
    ));
    if f.ring >= 0.999 {
        d.circle_stroke(c, r - 1.0, Stroke::new(2.0_f32, ring_col));
    } else if f.ring > 0.001 {
        // the ring draws itself once, clockwise from the top, and that is the
        // whole of the burst
        const STEPS: usize = 48;
        let sweep = f.ring * std::f32::consts::TAU;
        let start = -std::f32::consts::FRAC_PI_2;
        let mut pts: Vec<egui::Pos2> = Vec::with_capacity(STEPS + 1);
        for k in 0..=STEPS {
            let a = start + sweep * (k as f32 / STEPS as f32);
            pts.push(egui::pos2(
                c.x + (r - 1.0) * a.cos(),
                c.y + (r - 1.0) * a.sin(),
            ));
        }
        d.add(egui::Shape::line(pts, Stroke::new(2.0_f32, ring_col)));
    }
    // the stopped mark: a triangle, leaving before the square arrives
    if f.triangle() > 0.01 {
        let tri = vec![
            egui::pos2(snap(c.x - 4.6, ppp), snap(c.y - 8.6, ppp)),
            egui::pos2(snap(c.x + 10.2, ppp), snap(c.y, ppp)),
            egui::pos2(snap(c.x - 4.6, ppp), snap(c.y + 8.6, ppp)),
        ];
        d.add(egui::Shape::convex_polygon(
            tri,
            p.state_down.gamma_multiply(f.triangle()),
            Stroke::NONE,
        ));
        spots.push((
            crate::preview::role::STATE_DOWN,
            egui::Rect::from_center_size(c, egui::vec2(16.0, 18.0)),
        ));
    }
    // the connected mark: a square, drawn as an outline while the attempt is
    // still running, so "becoming" never reads as "already there"
    if f.square() > 0.01 {
        let rounding = Rounding::same(snap(2.0, ppp));
        if f.hollow > 0.5 {
            let side = snap(11.0, ppp);
            d.rect_stroke(
                egui::Rect::from_center_size(c, egui::vec2(side, side)),
                rounding,
                Stroke::new(2.0_f32, tone.gamma_multiply(f.square())),
            );
        } else {
            let side = snap(14.0, ppp);
            d.rect_filled(
                egui::Rect::from_center_size(c, egui::vec2(side, side)),
                rounding,
                tone.gamma_multiply(f.square()),
            );
        }
        spots.push((tone_role, egui::Rect::from_center_size(c, egui::vec2(16.0, 16.0))));
    }
}
    
pub fn draw_list_bar(
    ui: &mut egui::Ui,
    p: &Pal,
    search: &mut String,
    sort_by: &mut crate::design::servers::SortBy,
    spots: &mut Vec<(&'static str, egui::Rect)>,
) -> Option<crate::design::servers::SortBy> {
    use crate::design::servers::SortBy;
    // The orders, in the order a reader meets them. "Yours" is the order the
    // rows were dragged into: it is the only order a drag can write, and the
    // only one where the list on screen is the list in the state file.
    const CHIPS: [(&str, SortBy); 5] = [
        ("Name", SortBy::Name),
        ("Ping", SortBy::Latency),
        ("Last used", SortBy::LastUsed),
        ("Date added", SortBy::Added),
        ("Yours", SortBy::Manual),
    ];
    // Arabic is read from the right, so the run is anchored to the right edge
    // and the first order sits at the end a reader starts from. The row is laid
    // out in the reading direction rather than flipped afterwards: a reversed
    // list inside a left-to-right row reads backwards to an Arabic reader, and a
    // run drawn left to right and then mirrored puts the first order at the far
    // end from where he starts.
    let rtl = matches!(crate::lang::get(), crate::lang::Lang::Arabic);
    let run_layout = if rtl {
        egui::Layout::right_to_left(egui::Align::Center)
    } else {
        egui::Layout::left_to_right(egui::Align::Center)
    };

    fn orders(
        ui: &mut egui::Ui,
        p: &Pal,
        sort_by: &mut SortBy,
        spots: &mut Vec<(&'static str, egui::Rect)>,
    ) -> Option<SortBy> {
        let mut pressed: Option<SortBy> = None;
        for (label, by) in CHIPS {
            let on = *sort_by == by;
            let button = ui
                .add(
                    egui::Button::new(
                        RichText::new(tr(label))
                            .size(px(10.0))
                            .color(if on { p.on_accent } else { p.muted }),
                    )
                    .fill(if on { p.accent } else { p.card_hi })
                    .rounding(Rounding::same(6.0))
                    .min_size(egui::vec2(0.0, 22.0)),
                )
                .on_hover_text(tr(match by {
                    SortBy::Name => "Order the list by name.",
                    SortBy::Latency => "Fastest measured first. A server that was never tested comes after the measured ones, and one whose test failed comes last.",
                    SortBy::LastUsed => "The server you connected to most recently first. A server that has never carried a connection comes last.",
                    SortBy::Added => "The server you added most recently first: a server you add now is at the top, and the order is kept in the file so it is the same after a restart.",
                    SortBy::Manual => "The order you dragged the rows into. A drag switches to it, because it is the only order where the list on screen is the list that is stored.",
                }));
            spots.push((
                if on {
                    crate::preview::role::ACCENT
                } else {
                    crate::preview::role::CARD_HI
                },
                button.rect,
            ));
            spots.push((
                if on {
                    crate::preview::role::ON_ACCENT
                } else {
                    crate::preview::role::MUTED
                },
                button.rect.shrink(3.0),
            ));
            if button.clicked() {
                *sort_by = by;
                pressed = Some(by);
            }
        }
        pressed
    }

    // The search box and the orders: five buttons and a box, and at his window
    // width - 4K at 200%, which is narrower than 640 logical points - they do
    // not fit on one line. A box squeezed into what is left over is a box whose
    // hint runs into the buttons, so the row stacks instead: the box takes a
    // line of its own at full width and the orders get the next one. The same
    // rule as the settings rows, from the same place.
    let orders_w = 5.0 * 78.0 + 40.0;
    // The box's own minimum: narrower than this and its hint is cut mid-word
    // and runs into the first button, which is the complaint he has made twice.
    // The settings rows keep their words column at `layout::MIN_WORDS`; a search
    // box carries a sentence rather than a label, so its floor is its own.
    const MIN_BOX: f32 = 300.0;
    let available = ui.available_width();
    let mut pressed = None;
    let shape = if available - orders_w >= MIN_BOX {
        crate::layout::Shape::Side
    } else {
        crate::layout::Shape::Stacked
    };
    match shape {
        crate::layout::Shape::Side => {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let w = (ui.available_width() - orders_w).max(120.0);
                let boxed = ui.add_sized(
                    [w, 24.0],
                    egui::TextEdit::singleline(search)
                        .hint_text(tr("Search name, host, protocol"))
                        .text_color(p.text)
                        .font(egui::TextStyle::Body),
                );
                spots.push((crate::preview::role::TEXT, boxed.rect));
                spots.push((crate::preview::role::CARD_HI, boxed.rect));
                // the run takes the rest of the line and is anchored to the
                // edge that line is read from
                ui.with_layout(run_layout, |ui| {
                    pressed = orders(ui, p, sort_by, spots);
                });
            });
        }
        crate::layout::Shape::Stacked => {
            let w = ui.available_width();
            let boxed = ui.add_sized(
                [w, 24.0],
                egui::TextEdit::singleline(search)
                    .hint_text(tr("Search name, host, protocol"))
                    .text_color(p.text)
                    .font(egui::TextStyle::Body),
            );
            spots.push((crate::preview::role::TEXT, boxed.rect));
            spots.push((crate::preview::role::CARD_HI, boxed.rect));
            ui.add_space(6.0);
            // a line of its own, anchored to the edge the page is read from
            let run_w = ui.available_width();
            ui.allocate_ui_with_layout(egui::vec2(run_w, 24.0), run_layout, |ui| {
                pressed = orders(ui, p, sort_by, spots);
            });
        }
    }
    ui.add_space(4.0);
    pressed
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    lerp(a, b, t)
}

pub fn fit(ui: &egui::Ui, text: &str, font: FontId, max_w: f32) -> String {
    // a content string: a name or a host out of a subscription can be Arabic,
    // and Arabic has to be joined and turned round before it is measured or
    // drawn. Anything without Arabic comes back exactly as it went in.
    let shaped = crate::arabic::shape(text);
    let text = shaped.as_ref();
    let w = |t: &str| {
        ui.painter()
            .layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    if w(text) <= max_w {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    // an Arabic line starts at its right end, which is the front of the string
    // here, so the end that gives way is the far end of the line
    let rtl = crate::arabic::is_rtl_base(text);
    while !chars.is_empty() {
        let t: String = if rtl {
            chars.remove(0);
            "\u{2026}".to_string() + &chars.iter().collect::<String>()
        } else {
            chars.pop();
            chars.iter().collect::<String>() + "\u{2026}"
        };
        if w(&t) <= max_w {
            return t;
        }
    }
    "\u{2026}".to_string()
}

pub fn snap(v: f32, ppp: f32) -> f32 {
    if ppp <= 0.0 {
        return v;
    }
    (v * ppp).round() / ppp
}

pub fn draw_glyph(painter: &egui::Painter, tile: egui::Rect, which: u8, col: Color32) {
    let ppp = painter.ctx().pixels_per_point();
    let g = 20.0_f32;
    let k = tile.width().min(tile.height()) / g;
    let ox = tile.center().x - g * k * 0.5;
    let oy = tile.center().y - g * k * 0.5;
    let pt = |x: f32, y: f32| egui::pos2(snap(ox + x * k, ppp), snap(oy + y * k, ppp));
    let stroke = Stroke::new(1.7_f32, col);
    match which {
        // share: three nodes joined by two links
        0 => {
            let a = pt(6.0, 10.0);
            let b = pt(14.5, 4.5);
            let c = pt(14.5, 15.5);
            painter.line_segment([a, b], stroke);
            painter.line_segment([a, c], stroke);
            for q in [a, b, c] {
                painter.circle_filled(q, 2.3 * k, col);
            }
        }
        // edit: a pencil with a real tip, not a single diagonal line
        1 => {
            let dir = (FRAC_1_SQRT_2, -FRAC_1_SQRT_2);
            let perp = (FRAC_1_SQRT_2 * 1.45, FRAC_1_SQRT_2 * 1.45);
            let base = (6.6, 14.4);
            let tip_top = (14.2, 6.8);
            let t1 = pt(tip_top.0 + perp.0, tip_top.1 + perp.1);
            let t2 = pt(tip_top.0 - perp.0, tip_top.1 - perp.1);
            let b1 = pt(base.0 + perp.0, base.1 + perp.1);
            let b2 = pt(base.0 - perp.0, base.1 - perp.1);
            let tip = pt(base.0 - dir.0 * 2.6, base.1 - dir.1 * 2.6);
            painter.line_segment([t1, b1], stroke);
            painter.line_segment([t2, b2], stroke);
            painter.line_segment([t1, t2], stroke);
            painter.line_segment([b1, tip], stroke);
            painter.line_segment([b2, tip], stroke);
        }
        // delete: a bin with a lid, a handle and two ribs
        _ => {
            let top = 6.2;
            let bottom = 16.4;
            let left = 6.0;
            let right = 14.0;
            painter.line_segment([pt(4.2, top), pt(15.8, top)], stroke);
            painter.line_segment([pt(8.2, 4.0), pt(11.8, 4.0)], stroke);
            painter.line_segment([pt(8.2, 4.0), pt(8.2, top)], stroke);
            painter.line_segment([pt(11.8, 4.0), pt(11.8, top)], stroke);
            painter.line_segment([pt(left, top + 0.6), pt(left + 0.7, bottom)], stroke);
            painter.line_segment([pt(right, top + 0.6), pt(right - 0.7, bottom)], stroke);
            painter.line_segment([pt(left + 0.7, bottom), pt(right - 0.7, bottom)], stroke);
            painter.line_segment([pt(8.4, 8.8), pt(8.7, 14.0)], stroke);
            painter.line_segment([pt(11.6, 8.8), pt(11.3, 14.0)], stroke);
        }
    }
}
