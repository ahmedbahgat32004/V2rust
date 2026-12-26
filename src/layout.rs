//! How a settings row lays out, decided without a window.
//!
//! The rows were laid out for a window wider than the one he runs. At 4K and
//! 200% the window is narrow in logical points, and a row that puts a label, a
//! description and a control on one line ran off the right edge - his Kill
//! switch description was cut mid-word, and the two DNS fields took their Save
//! button past the frame.
//!
//! Two rules, and both are here rather than in the drawing code so a test can
//! hold them: a description wraps instead of clipping, and a row that cannot fit
//! its label beside its control puts the control underneath.

/// Which way round a row goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// Words on the leading edge, control on the trailing one.
    Side,
    /// Words across the top, control on its own line underneath.
    Stacked,
}

/// The narrowest a label column may get before the row stacks. Below this a word
/// wraps to one or two letters a line, which is worse than a second line.
pub const MIN_WORDS: f32 = 90.0;

/// The gap between the words and the control.
pub const GAP: f32 = 24.0;

/// The row's shape for the width it has and the control it carries.
pub fn row_shape(available: f32, control_w: f32) -> Shape {
    if available - control_w - GAP >= MIN_WORDS {
        Shape::Side
    } else {
        Shape::Stacked
    }
}

/// The width the words may use. Never zero: a zero-width galley is a row that
/// draws nothing at all, which is how text used to disappear instead of wrap.
pub fn words_width(available: f32, control_w: f32) -> f32 {
    match row_shape(available, control_w) {
        Shape::Side => (available - control_w - GAP).max(MIN_WORDS),
        Shape::Stacked => available.max(MIN_WORDS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_that_cannot_fit_its_label_beside_the_control_stacks() {
        // his window: the DNS resolver choice carries a 380 wide control
        assert_eq!(row_shape(440.0, 380.0), Shape::Stacked);
        // and a wide window keeps it on one line
        assert_eq!(row_shape(1200.0, 380.0), Shape::Side);
        // the app's own minimum width, with a plain 44 wide control
        assert_eq!(row_shape(440.0, 44.0), Shape::Side);
        // the boundary is the label column, not the window
        assert_eq!(row_shape(44.0 + 24.0 + 90.0, 44.0), Shape::Side);
        assert_eq!(row_shape(44.0 + 24.0 + 89.0, 44.0), Shape::Stacked);
    }

    #[test]
    fn the_words_always_get_a_width_to_wrap_into() {
        // never negative, whatever the row is asked for
        for (a, c) in [(0.0, 400.0), (10.0, 10.0), (440.0, 380.0), (1200.0, 116.0)] {
            let w = words_width(a, c);
            assert!(w >= MIN_WORDS, "words got {w} for available {a} control {c}");
        }
        // and in a side-by-side row they get what is left, not the whole width
        assert_eq!(words_width(1200.0, 116.0), 1200.0 - 116.0 - GAP);
    }
}
