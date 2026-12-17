//! Where the colour editor's preview puts each piece.
//!
//! The preview is a specimen of the window, so it is laid out the way the
//! window is: one left edge, one content width, and the pieces stacked in the
//! order the page has them - the state readout, the picked row, the log, and the
//! connect control anchored under it. Those numbers used to live inside the
//! drawing call, where nothing could check them without a window; here they are
//! a function of the rectangle the preview was given, so the geometry test can
//! ask whether the specimen still has the window's shape.

use egui::{pos2, vec2, Pos2, Rect};

/// The colour roles a preview mark can name.
///
/// They live in the library rather than as bare words at the drawing sites for
/// two reasons: a test can hold them against the palette, so a mark cannot name
/// a role that does not exist and leave him looking at nothing; and a role name
/// in `src/ui/**` reads to the translation gate like a word for the user, which
/// it is not.
pub mod role {
    pub const CARD: &str = "card";
    pub const CARD_HI: &str = "card_hi";
    pub const BORDER: &str = "border";
    pub const TEXT: &str = "text";
    pub const MUTED: &str = "muted";
    pub const ACCENT: &str = "accent";
    pub const ON_ACCENT: &str = "on_accent";
    pub const STATE_UP: &str = "state_up";
    pub const BLOOM: &str = "bloom";
    pub const SEL_FILL: &str = "sel_fill";
    pub const SEL_BORDER: &str = "sel_border";
    pub const SEL_BAR: &str = "sel_bar";
    pub const PING_GOOD: &str = "ping_good";
    pub const BAND_WARN: &str = "band_warn";
    pub const BAND_ERR: &str = "band_err";
    pub const RED: &str = "red";
    pub const WARN: &str = "warn";
    pub const OK: &str = "ok";
    pub const ERR: &str = "err";
    pub const STATE_BAD: &str = "state_bad";
    pub const STATE_WORKING: &str = "state_working";
    pub const STATE_DOWN: &str = "state_down";
    pub const OVERLAY0: &str = "overlay0";
    pub const DIM_TEXT: &str = "dim_text";
    pub const DIM_ICON: &str = "dim_icon";
    pub const PING_FAIR: &str = "ping_fair";
}

/// The preview's pieces, all in screen coordinates.
#[derive(Clone, Copy, Debug)]
pub struct PreviewLayout {
    /// The card the whole specimen is drawn on.
    pub card: Rect,
    /// The disc's centre and radius.
    pub disc: Pos2,
    pub disc_r: f32,
    /// The two text roles beside the disc, as the corner each line starts from.
    pub title: Pos2,
    pub subtitle: Pos2,
    /// The picked row, its leading bar, and the chip inside it.
    pub row: Rect,
    pub row_bar: Rect,
    pub chip: Rect,
    /// The three log lines: one plain, one warning band, one error band. Each
    /// band is the row's width and starts at the same left edge as the row.
    pub log_line: Pos2,
    pub warn: Rect,
    pub err: Rect,
    /// The connect control, under the log and on the same left edge.
    pub button: Rect,
    /// The caption along the bottom edge.
    pub caption: Pos2,
}

impl PreviewLayout {
    /// The padding inside the card, the disc's radius, and the height of the
    /// preview. Named so the test and the drawing agree on them.
    pub const PAD: f32 = 14.0;
    pub const DISC_R: f32 = 22.0;
    pub const HEIGHT: f32 = 208.0;
    /// The narrowest width the settings page gives the preview.
    pub const MIN_WIDTH: f32 = 300.0;
    /// How tall one log line is, and the gap between the row and the first line.
    pub const LOG_LINE_H: f32 = 15.0;

    /// Work out every piece from the card's rectangle alone.
    pub fn of(rect: Rect) -> Self {
        let pad = Self::PAD;
        // one left edge and one content width for every piece, the way the page
        // has one: nothing in here starts halfway across the card
        let x = rect.left() + pad;
        let w = rect.width() - pad * 2.0;
        let disc = pos2(x + 26.0, rect.top() + 40.0);
        let row = Rect::from_min_size(pos2(x, rect.top() + 66.0), vec2(w, 26.0));
        let chip = Rect::from_min_size(
            pos2(row.right() - 62.0, row.center().y - 9.0),
            vec2(52.0, 18.0),
        );
        // the log, under the row, full width, its first line right below it
        let log_line = pos2(x, row.bottom() + 4.0);
        let warn = Rect::from_min_size(pos2(x, log_line.y + 17.0), vec2(w, Self::LOG_LINE_H));
        let err = Rect::from_min_size(pos2(x, warn.bottom() + 3.0), vec2(w, Self::LOG_LINE_H));
        // the connect control under the log, on the same edge: the window anchors
        // it to the bottom of the page, not beside anything
        let button = Rect::from_min_size(pos2(x, err.bottom() + 8.0), vec2(120.0, 26.0));
        Self {
            card: rect,
            disc,
            disc_r: Self::DISC_R,
            title: pos2(x + 62.0, rect.top() + 26.0),
            subtitle: pos2(x + 62.0, rect.top() + 44.0),
            row,
            row_bar: Rect::from_min_size(row.min, vec2(3.0, row.height())),
            chip,
            log_line,
            warn,
            err,
            button,
            caption: pos2(x, rect.bottom() - 12.0),
        }
    }

    /// The left edge every piece shares. A test can ask each piece for its own
    /// left and compare, which is what the page does by construction.
    pub fn left_edge(&self) -> f32 {
        self.card.left() + Self::PAD
    }

    /// The content width every full-width piece shares.
    pub fn content_width(&self) -> f32 {
        self.card.width() - Self::PAD * 2.0
    }

    /// The screens the Colours window can preview. A screen is listed here only
    /// once its preview is drawn by that screen's own code: a tab that shows a
    /// drawing of a window instead of the window is worse than no tab, because
    /// it answers the question he is asking with the wrong answer. Log was
    /// first, Servers second, and Home and Settings join when their pages are
    /// pure draw functions over a view of the state.
    pub const VIEWS: [&'static str; 4] = ["Home", "Log", "Servers", "Settings"];

    /// Every piece that has to sit inside the card, for a test to walk.
    pub fn parts(&self) -> [(&'static str, Rect); 6] {
        [
            ("the row", self.row),
            ("the bar", self.row_bar),
            ("the chip", self.chip),
            ("the warning band", self.warn),
            ("the error band", self.err),
            ("the button", self.button),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::role;

    /// A tab names a page the window has, and names it once: the tab row is
    /// read by him as the list of screens, so a tab with no name in the table
    /// or two tabs with one name is a window that cannot say where he is.
    #[test]
    fn every_view_tab_names_a_page_the_window_has() {
        let mut seen: Vec<&str> = Vec::new();
        for name in super::PreviewLayout::VIEWS {
            assert!(
                crate::lang::table_has(name),
                "{name} is a tab and has no name in the table"
            );
            assert!(!seen.contains(&name), "{name} is a tab twice");
            seen.push(name);
        }
    }

    /// Every name a preview mark can use is a colour the palette actually has.
    /// A mark that named a role nobody owns would leave him picking a colour
    /// and watching the preview do nothing, which is the failure this feature
    /// exists to prevent.
    #[test]
    fn every_marked_role_is_a_palette_role() {
        for name in [
            role::CARD,
            role::CARD_HI,
            role::BORDER,
            role::TEXT,
            role::MUTED,
            role::ACCENT,
            role::STATE_UP,
            role::BLOOM,
            role::SEL_FILL,
            role::SEL_BORDER,
            role::SEL_BAR,
            role::PING_GOOD,
            role::BAND_WARN,
            role::BAND_ERR,
            role::RED,
            role::WARN,
            role::OK,
            role::ERR,
            role::DIM_TEXT,
            role::DIM_ICON,
            role::PING_FAIR,
            role::ON_ACCENT,
            role::STATE_BAD,
            role::STATE_WORKING,
            role::STATE_DOWN,
            role::OVERLAY0,
        ] {
            assert!(
                crate::theme::Pal::ROLE_NAMES.contains(&name),
                "{name} is marked in the preview and is not a role the palette has"
            );
        }
    }
}
