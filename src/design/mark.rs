//! Where the test mark and the traffic pill sit, and why neither of them jumps.
//!
//! The mark is anchored by its right edge in the window's corner. When it has an
//! answer to show it stretches to the left into a rounded rectangle, and its own
//! right edge never moves.
//!
//! The traffic pill is anchored too, and to a fixed edge: it sits on the row
//! below the mark, so what the mark has grown to cannot reach it. It used to be
//! placed one gap short of the mark's left edge - the rule the old comment here
//! defended - and the effect on the window was a box that slid left by 40-odd
//! pixels every time a ping landed, on a row of its own that had nothing to give
//! up. Two elements on two rows do not share a width.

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

/// The right edge of the pill on the row below the mark.
///
/// `extra` is accepted and ignored on purpose: it is what the mark has grown to,
/// and this pill is not on the mark's row, so nothing about the mark's width may
/// move it. The parameter stays so a caller that still holds the mark's growth
/// cannot quietly pass it somewhere it matters, and the tests below pin the
/// answer for a mark at rest, at one digit and at three.
pub fn pill_right(anchor_right: f32, _extra: f32) -> f32 {
    anchor_right - MARK_DIAMETER - MARK_GAP
}

/// The traffic pill's rect: fixed height, fixed right edge, and a width that is
/// the only thing the numbers inside it decide. It grows to the left, over empty
/// space, so a byte count that gains a digit never moves anything else.
pub fn pill_rect(anchor_right: f32, centre_y: f32, height: f32, width: f32) -> Rect {
    let right = pill_right(anchor_right, 0.0);
    Rect::from_min_max(
        pos2(right - width, centre_y - height / 2.0),
        pos2(right, centre_y + height / 2.0),
    )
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

    /// The pill sits on its own row and does not move for anything the mark
    /// does. This is the bug he reported: a ping landing slid the traffic box
    /// left while the mark above it widened.
    #[test]
    fn the_pill_does_not_move_when_the_mark_grows() {
        let fixed = pill_right(1000.0, 0.0);
        for extra in [0.0, 18.0, 40.0, 62.0, 120.0] {
            assert_eq!(pill_right(1000.0, extra), fixed, "the mark grew to {extra}");
            let a = pill_rect(1000.0, 500.0, 44.0, 120.0);
            let b = pill_rect(1000.0, 500.0, 44.0, 120.0);
            assert_eq!(a, b);
            assert_eq!(a.right(), fixed);
        }
        // and the numbers inside it change the width only, never the right edge
        let narrow = pill_rect(1000.0, 500.0, 44.0, 90.0);
        let wide = pill_rect(1000.0, 500.0, 44.0, 150.0);
        assert_eq!(narrow.right(), wide.right());
        assert_eq!(narrow.center().y, wide.center().y);
        assert!(wide.left() < narrow.left(), "a wider pill grows left");
    }

    /// The pill's right edge is one gap short of where the mark rests, and it
    /// does not care how far the mark has grown. The two are on different rows,
    /// so a mark widened over the pill's row is not a collision - and the pill
    /// giving up room to it was the bug.
    #[test]
    fn the_pill_is_a_gap_from_where_the_mark_rests() {
        let rest = mark_rect(1000.0, 500.0, 0.0);
        for extra in [0.0, 18.0, 62.0, 120.0] {
            assert_eq!(
                pill_right(1000.0, extra),
                rest.left() - MARK_GAP,
                "at {extra}"
            );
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
