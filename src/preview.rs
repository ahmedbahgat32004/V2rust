//! Where the colour editor's preview puts each piece.
//!
//! The preview is drawn with a painter, so its geometry is numbers rather than
//! layout: a card, a disc, two lines of text, a picked row with its bar and its
//! chip, the connect button, and two log bands. Those numbers used to live
//! inside the drawing call, where nothing could check them without a window. Here
//! they are a function of the rectangle the preview was given, so a test can ask
//! whether the pieces still fit inside the card and stay clear of each other at
//! the narrowest width the settings page allows.

use egui::{pos2, vec2, Pos2, Rect};

/// The preview's pieces, all in screen coordinates.
#[derive(Clone, Copy, Debug)]
pub struct PreviewLayout {
    /// The card the whole specimen is drawn on.
    pub card: Rect,
    /// The disc's centre and radius.
    pub disc: Pos2,
    pub disc_r: f32,
    /// The two text roles, as the top-left corner each line starts from.
    pub title: Pos2,
    pub subtitle: Pos2,
    /// The picked row, its leading bar, and the chip inside it.
    pub row: Rect,
    pub row_bar: Rect,
    pub chip: Rect,
    /// The connect button, and where the log column starts and how wide it is.
    pub button: Rect,
    pub log_x: f32,
    pub log_w: f32,
    pub log_line: Pos2,
    pub warn: Rect,
    pub err: Rect,
    /// The caption along the bottom edge.
    pub caption: Pos2,
}

impl PreviewLayout {
    /// The padding inside the card, the disc's radius, and the height of the
    /// preview. Named so the test and the drawing agree on them.
    pub const PAD: f32 = 14.0;
    pub const DISC_R: f32 = 22.0;
    pub const HEIGHT: f32 = 176.0;

    /// Work out every piece from the card's rectangle alone.
    pub fn of(rect: Rect) -> Self {
        let pad = Self::PAD;
        let x = rect.left() + pad;
        let disc = pos2(x + 26.0, rect.top() + 40.0);
        let row = Rect::from_min_size(
            pos2(x, rect.top() + 66.0),
            vec2(rect.width() - pad * 2.0, 26.0),
        );
        let chip = Rect::from_min_size(
            pos2(row.right() - 62.0, row.center().y - 9.0),
            vec2(52.0, 18.0),
        );
        let button = Rect::from_min_size(
            pos2(x, rect.top() + 100.0),
            vec2(120.0, 26.0),
        );
        let log_x = button.right() + 14.0;
        let log_w = rect.right() - pad - log_x;
        Self {
            card: rect,
            disc,
            disc_r: Self::DISC_R,
            title: pos2(x + 62.0, rect.top() + 26.0),
            subtitle: pos2(x + 62.0, rect.top() + 44.0),
            row,
            row_bar: Rect::from_min_size(row.min, vec2(3.0, row.height())),
            chip,
            button,
            log_x,
            log_w,
            log_line: pos2(log_x, rect.top() + 96.0),
            warn: Rect::from_min_size(pos2(log_x - 4.0, rect.top() + 112.0), vec2(log_w + 4.0, 15.0)),
            err: Rect::from_min_size(pos2(log_x - 4.0, rect.top() + 131.0), vec2(log_w + 4.0, 15.0)),
            caption: pos2(x, rect.bottom() - 12.0),
        }
    }

    /// The narrowest width the settings page gives the preview. Below this the
    /// card is drawn at this width rather than squeezed.
    pub const MIN_WIDTH: f32 = 300.0;

    /// Every piece that has to sit inside the card, for a test to walk.
    pub fn parts(&self) -> [(&'static str, Rect); 6] {
        [
            ("the row", self.row),
            ("the bar", self.row_bar),
            ("the chip", self.chip),
            ("the button", self.button),
            ("the warning band", self.warn),
            ("the error band", self.err),
        ]
    }
}
