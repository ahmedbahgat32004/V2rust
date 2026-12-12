//! Where the test mark and the traffic pill sit, and why neither of them jumps.
//!
//! The mark is anchored by its right edge in the window's corner. When it has an
//! answer to show it stretches to the left into a rounded rectangle, and the
//! pill beside it gives up exactly what the mark took, so the two never overlap
//! and the mark's own edge never moves. One rule, in one place, because a pill
//! that slides on every measurement is worse than a number in a card.

use egui::{pos2, Rect};

/// The mark's circle: its diameter, and the gap it keeps from the pill.
pub const MARK_DIAMETER: f32 = 56.0;
pub const MARK_GAP: f32 = 12.0;

/// The mark's rect: a `MARK_DIAMETER` square whose right edge is `anchor_right`,
/// grown to the left by `extra`.
pub fn mark_rect(anchor_right: f32, centre_y: f32, extra: f32) -> Rect {
    let half = MARK_DIAMETER / 2.0;
    Rect::from_min_max(
        pos2(anchor_right - MARK_DIAMETER - extra.max(0.0), centre_y - half),
        pos2(anchor_right, centre_y + half),
    )
}

/// The right edge of the pill beside the mark: it ends one gap short of where
/// the mark begins, whatever the mark has grown to.
pub fn pill_right(anchor_right: f32, extra: f32) -> f32 {
    anchor_right - MARK_DIAMETER - extra.max(0.0) - MARK_GAP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marks_own_edge_never_moves() {
        for extra in [0.0, 18.0, 62.0, 120.0] {
            let r = mark_rect(1000.0, 500.0, extra);
            assert_eq!(r.right(), 1000.0, "the anchored edge, at {extra}");
            assert_eq!(r.left(), 1000.0 - 56.0 - extra, "the growth, at {extra}");
            assert_eq!(r.height(), 56.0, "the height never changes");
        }
    }

    #[test]
    fn the_pill_gives_up_exactly_what_the_mark_took() {
        for extra in [0.0, 18.0, 62.0, 120.0] {
            let mark = mark_rect(1000.0, 500.0, extra);
            let pill = pill_right(1000.0, extra);
            assert_eq!(
                pill,
                mark.left() - MARK_GAP,
                "the pill ends one gap before the mark, at {extra}"
            );
            assert!(pill < mark.left(), "and they never overlap, at {extra}");
        }
    }

    #[test]
    fn an_answer_that_is_wide_opens_the_mark_further_than_a_short_one() {
        // the widths the window measures for the three answers it can show
        let dots = mark_rect(1000.0, 500.0, 20.0);
        let number = mark_rect(1000.0, 500.0, 60.0);
        let phrase = mark_rect(1000.0, 500.0, 100.0);
        assert!(dots.width() < number.width());
        assert!(number.width() < phrase.width());
        // and all three are still rounded rectangles, not lines
        for r in [dots, number, phrase] {
            assert!(r.height() == 56.0);
            assert!(r.width() >= 56.0);
        }
    }
}
