//! The colour editor's preview is a specimen of the window, so its shape is the
//! window's shape: one left edge, one content width, and the pieces stacked in
//! the page's order - state readout, picked row, log, connect control under it.
//! The numbers live in `preview::PreviewLayout` so this file can check them
//! without a window, which is the only way they get checked on the machine that
//! builds the release.

use egui::{pos2, vec2, Rect};
use v2rayrust::preview::PreviewLayout;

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
            assert!(c.contains_rect(r), "{name} at width {w} is {r:?}, outside {c:?}");
        }
        assert!(c.contains(g.title), "the title at width {w}");
        assert!(c.contains(g.subtitle), "the second line at width {w}");
        assert!(c.contains(g.log_line), "the log's first line at width {w}");
        assert!(c.contains(g.caption), "the caption at width {w}");
    }
}

#[test]
fn every_piece_shares_the_one_left_edge() {
    for w in WIDTHS {
        let g = PreviewLayout::of(card(w));
        let edge = g.left_edge();
        assert_eq!(g.row.left(), edge, "the picked row at width {w}");
        assert_eq!(g.warn.left(), edge, "the warning band at width {w}");
        assert_eq!(g.err.left(), edge, "the error band at width {w}");
        assert_eq!(g.button.left(), edge, "the connect control at width {w}");
        assert_eq!(g.log_line.x, edge, "the first log line at width {w}");
        assert_eq!(g.title.x, edge + 62.0, "the text beside the disc at width {w}");
        assert_eq!(g.caption.x, edge, "the caption at width {w}");
    }
}

#[test]
fn the_full_width_pieces_share_one_width() {
    for w in WIDTHS {
        let g = PreviewLayout::of(card(w));
        let want = g.content_width();
        assert_eq!(g.row.width(), want, "the row at width {w}");
        assert_eq!(g.warn.width(), want, "the warning band at width {w}");
        assert_eq!(g.err.width(), want, "the error band at width {w}");
        assert!(g.button.width() <= want, "the connect control fits at width {w}");
        assert!(
            g.warn.width() > 100.0,
            "at width {w} the log band is {} wide, too narrow for a line of text",
            g.warn.width()
        );
    }
}

#[test]
fn the_pieces_are_in_the_windows_order() {
    for w in WIDTHS {
        let g = PreviewLayout::of(card(w));
        let order = [
            ("the title", g.title.y),
            ("the second line", g.subtitle.y),
            ("the row", g.row.top()),
            ("the first log line", g.log_line.y),
            ("the warning band", g.warn.top()),
            ("the error band", g.err.top()),
            ("the connect control", g.button.top()),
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
        assert!(
            g.button.bottom() < g.caption.y,
            "at width {w} the connect control overlaps the caption"
        );
    }
}

#[test]
fn the_disc_clears_the_text_beside_it_and_the_chip_stays_in_its_row() {
    for w in WIDTHS {
        let g = PreviewLayout::of(card(w));
        assert!(
            g.disc.x + g.disc_r < g.title.x,
            "at width {w} the disc runs into the title"
        );
        assert!(
            g.row.contains_rect(g.chip),
            "at width {w} the chip is outside the row"
        );
        assert!(
            g.row.contains_rect(g.row_bar),
            "at width {w} the picked row's bar is outside the row"
        );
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
    assert_eq!(a.warn, b.warn);
}
