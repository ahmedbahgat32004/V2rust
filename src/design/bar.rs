//! The share bar in the per-app table, split by direction.
//!
//! One bar, two colours: the download's share from the leading end and the
//! upload's from the trailing end, in one run so the row still reads as one
//! quantity and not as two bars. The arithmetic lives here, in the library,
//! because it is the part that can be wrong in a way nobody sees until a row
//! whose upload is one packet wide is drawn as a hairline of the wrong colour.
//!
//! The seam between the two runs is square and the two outer ends keep the
//! bar's own rounding: a rounded seam reads as two separate pills, which is the
//! shape the owner asked not to have.

/// A share of the bar that is thinner than this is not drawn: it would read as
/// a seam of the other colour rather than as a quantity.
const SLIVER: f32 = 1.0;

/// The two runs of the bar, download first: `(down, up)` in pixels, adding up to
/// `w`. A direction with nothing in it gets no run at all, so a row that only
/// downloaded is one colour from end to end.
pub fn split(w: f32, down: u64, up: u64) -> (f32, f32) {
    let w = w.max(0.0);
    let total = down.saturating_add(up);
    if total == 0 || w == 0.0 {
        return (0.0, 0.0);
    }
    if up == 0 {
        return (w, 0.0);
    }
    if down == 0 {
        return (0.0, w);
    }
    let d = w * (down as f64 / total as f64) as f32;
    // the rounding of the multiplication must not leave a pixel missing at the
    // trailing end, and a run thinner than a sliver is given to the other one
    if d < SLIVER {
        return (0.0, w);
    }
    if w - d < SLIVER {
        return (w, 0.0);
    }
    (d, w - d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row adds up to the bar it is drawn in: no gap at the trailing end,
    /// which is what a bar that does not reach its own value looks like.
    #[test]
    fn the_two_runs_always_add_up_to_the_bar() {
        for (w, d, u) in [
            (96.0, 1000u64, 500u64),
            (96.0, 1, 1),
            (2.0, 7_000_000_000, 1),
            (96.0, 1, 7_000_000_000),
            (13.0, 0, 0),
            (0.0, 5, 5),
        ] {
            let (a, b) = split(w, d, u);
            if d + u > 0 && w > 0.0 {
                assert!((a + b - w).abs() < 0.001, "{w} split into {a} and {b}");
            }
            assert!(a >= 0.0 && b >= 0.0);
        }
    }

    /// A row with one direction only is one colour end to end: that is what he
    /// asked for, and a one-pixel sliver of the other colour is the failure.
    #[test]
    fn a_row_with_one_direction_is_one_colour() {
        assert_eq!(split(96.0, 5000, 0), (96.0, 0.0));
        assert_eq!(split(96.0, 0, 5000), (0.0, 96.0));
        // a single packet against gigabytes is not a colour change
        assert_eq!(split(96.0, 7_000_000_000, 1), (96.0, 0.0));
        assert_eq!(split(96.0, 1, 7_000_000_000), (0.0, 96.0));
    }

    /// The widths are the shares, and the seam lands where the download ends.
    #[test]
    fn the_seam_is_at_each_directions_share() {
        let (d, u) = split(100.0, 3, 1);
        assert!((d - 75.0).abs() < 0.01, "down is {d}");
        assert!((u - 25.0).abs() < 0.01, "up is {u}");
        let (d, u) = split(96.0, 1, 1);
        assert!((d - 48.0).abs() < 0.01 && (u - 48.0).abs() < 0.01);
        // a tiny bar still splits rather than dropping a direction that has a
        // real share of it
        let (d, u) = split(4.0, 1, 1);
        assert!((d - 2.0).abs() < 0.01 && (u - 2.0).abs() < 0.01);
    }

    /// Nothing recorded is nothing drawn: the caller skips the row entirely, and
    /// this must not claim a full bar of either colour.
    #[test]
    fn an_empty_row_draws_nothing() {
        assert_eq!(split(96.0, 0, 0), (0.0, 0.0));
    }
}
