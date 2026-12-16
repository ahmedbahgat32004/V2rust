//! The colour editor's preview is drawn with a painter, so its layout is
//! arithmetic rather than egui's own layout pass: a card, a disc, two lines of
//! text, a picked row, the connect button and two log bands. That arithmetic
//! lives in `preview::PreviewLayout` so this file can check it without a window,
//! which is the only way it gets checked on the machine that builds the release.

use egui::{pos2, vec2, Rect};
use v2rayrust::preview::PreviewLayout;

/// The widths the settings page can give the preview: its own minimum, a
/// half-width page, and the widest it is ever drawn.
const WIDTHS: [f32; 3] = [PreviewLayout::MIN_WIDTH, 360.0, 420.0];

fn card(width: f32) -> Rect {
    Rect::from_min_size(pos2(24.0, 100.0), vec2(width, PreviewLayout::HEIGHT))
}

#[test]
fn every_piece_sits_inside_the_card() {
    for w in WIDTHS {
        let c = card(w);
        let g = PreviewLayout::of(c);
        for (name, r) in g.parts() {
            assert!(
                c.contains_rect(r),
                "{name} at width {w} is {r:?}, outside the card {c:?}"
            );
        }
        assert!(c.contains(g.title), "the title's origin at width {w}");
        assert!(c.contains(g.subtitle), "the second line's origin at width {w}");
        assert!(c.contains(g.caption), "the caption's origin at width {w}");
        assert!(c.contains(g.log_line), "the log's first line at width {w}");
    }
}

#[test]
fn the_disc_clears_the_text_beside_it() {
    for w in WIDTHS {
        let g = PreviewLayout::of(card(w));
        let disc_right = g.disc.x + g.disc_r;
        assert!(
            disc_right < g.title.x,
            "at width {w} the disc ends at {disc_right} and the title starts at {}",
            g.title.x
        );
        // the subtitle is the wider of the two lines and has to end inside the card
        assert!(g.subtitle.x < g.card.right());
    }
}

#[test]
fn the_chip_stays_inside_its_row() {
    for w in WIDTHS {
        let g = PreviewLayout::of(card(w));
        assert!(
            g.row.contains_rect(g.chip),
            "at width {w} the chip {:?} is not inside the row {:?}",
            g.chip,
            g.row
        );
        assert!(
            g.row.contains_rect(g.row_bar),
            "at width {w} the picked row's bar is not inside the row"
        );
    }
}

#[test]
fn the_log_column_keeps_a_usable_width() {
    for w in WIDTHS {
        let g = PreviewLayout::of(card(w));
        assert!(
            g.log_w > 60.0,
            "at width {w} the log column is {} wide, too narrow for a line of text",
            g.log_w
        );
        assert!(
            g.log_x >= g.button.right(),
            "at width {w} the log starts before the button ends"
        );
    }
}

#[test]
fn the_pieces_are_in_order_down_the_card() {
    for w in WIDTHS {
        let g = PreviewLayout::of(card(w));
        let order = [
            ("the title", g.title.y),
            ("the second line", g.subtitle.y),
            ("the row", g.row.top()),
            ("the button", g.button.top()),
            ("the warning band", g.warn.top()),
            ("the error band", g.err.top()),
            ("the caption", g.caption.y),
        ];
        for pair in order.windows(2) {
            assert!(
                pair[0].1 < pair[1].1,
                "at width {w} {} ({}) is not above {} ({})",
                pair[0].0,
                pair[0].1,
                pair[1].0,
                pair[1].1
            );
        }
    }
}

#[test]
fn the_same_rectangle_gives_the_same_layout() {
    let a = PreviewLayout::of(card(360.0));
    let b = PreviewLayout::of(card(360.0));
    assert_eq!(a.row, b.row);
    assert_eq!(a.disc, b.disc);
    assert_eq!(a.chip, b.chip);
    assert_eq!(a.button, b.button);
}
