//! The numbers a traffic chart needs to be readable: where its top is, and what
//! each line on its axis stands for. Pure, so the scale can be checked without a
//! window: a chart whose axis does not cover its own tallest bar is worse than
//! no chart at all.

/// The top of the chart: at least the peak, and a round number in the same units
/// the rest of the app prints (so the axis reads 0 / 1.5 GB / 3 GB and not
/// 0 / 1.31 GB / 2.62 GB). The steps are whole binary units, because that is
/// what a person reads a byte count in.
pub fn nice_top(peak: u64) -> u64 {
    if peak == 0 {
        return 0;
    }
    let mut unit: u64 = 1;
    while unit.saturating_mul(1024) <= peak {
        unit *= 1024;
    }
    // 1, 2, 5, 10 of the unit: the same shape at every scale, so the axis of a
    // chart whose tallest day is 90 MB is as readable as one whose tallest day
    // is 7 GB
    for m in [1u64, 2, 5, 10, 20, 50, 100, 200, 500, 1000] {
        let t = unit.saturating_mul(m);
        if t >= peak {
            return t;
        }
    }
    // above ten units the step itself is the round number
    peak.div_ceil(unit).saturating_mul(unit)
}

/// The values written beside the gridlines, from zero to the top inclusive.
pub fn axis_values(top: u64, lines: usize) -> Vec<u64> {
    let lines = lines.max(1);
    if top == 0 {
        return vec![0];
    }
    (0..=lines)
        .map(|i| (top as u128 * i as u128 / lines as u128) as u64)
        .collect()
}

/// The label under a bar: the day of the month, two digits. The day file is
/// named 2026-12-05 and the label under its bar is 05, which is what the app
/// has drawn since the chart existed.
pub fn day_label(day: &str) -> &str {
    day.get(8..).unwrap_or(day)
}

/// The strip at the bottom of the card that resizes the chart, in pixels.
pub const GRIP_BAND: f32 = 16.0;
/// Clear air between the day labels and that strip, in pixels.
pub const GAP: f32 = 8.0;
/// The day label's font size, in pixels.
pub const LABEL_H: f32 = 9.0;
/// The band at the top of the card that belongs to the title and the legend.
/// The plot starts below it, so a tall bar can never cover either.
pub const TITLE_BAND: f32 = 40.0;
/// The shortest card the chart is ever drawn in. The floor went up with
/// `LABEL_ROOM`: at 140 px the plot had 47 px left for the bars and its own
/// numbers, which is not a chart. Nothing draws one shorter than this.
pub const MIN_H: f32 = 160.0;
/// Clear air between the top gridline and the title band: the height of a value
/// label plus its padding. The axis maximum maps to a line this far below the
/// band, so the tallest bar always has room for its own number above it instead
/// of the number landing on the bar's top edge, which is what he saw on the
/// 3.89 GB day.
pub const LABEL_ROOM: f32 = LABEL_H + 5.0;

/// Where every part of the chart sits inside a card of `width` by `height`,
/// measured from the card's own top-left corner.
///
/// One function owns these numbers, and both the drawing code and the tests
/// call it, so a preview drawn from it cannot quietly disagree with the
/// window: the grip's strip is below the labels by construction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geo {
    /// y of the zero line
    pub base: f32,
    /// y of the highest gridline
    pub top: f32,
    /// space on the left for the axis numbers
    pub gutter: f32,
    pub plot_l: f32,
    pub plot_r: f32,
    /// bottom edge of the day labels
    pub label_y: f32,
    /// the line that closes the plot off from the grip strip
    pub divider_y: f32,
    /// the drag strip: x0, y0, x1, y1
    pub grip: (f32, f32, f32, f32),
    /// the gutter with the axis numbers is on the right: the chart is mirrored
    /// left to right, which is what an Arabic window asks for. Time does not
    /// mirror - see `column_x`.
    pub lead_right: bool,
}

impl Geo {
    /// The width of one day's column.
    pub fn slot(&self, n: usize) -> f32 {
        (self.plot_r - self.plot_l) / n.max(1) as f32
    }

    /// The middle of day `i`'s column. The bar and the day number under it both
    /// come from here, so a number cannot end up beside the bar it belongs to.
    pub fn column_x(&self, i: usize, n: usize) -> f32 {
        self.plot_l + self.slot(n) * (i as f32 + 0.5)
    }
}

pub fn geo(width: f32, height: f32) -> Geo {
    geo_side(width, height, false)
}

/// The same geometry with the axis on either side.
///
/// The chart is mirrored left to right in Arabic - the axis numbers move to the
/// right edge and the title and the legend swap ends - but **time does not
/// mirror**: the columns are days in order, oldest on the left, newest on the
/// right, in both languages. Mirroring the plot would make the last seven days
/// read backwards, which is a worse lie than an axis on the wrong side.
pub fn geo_side(width: f32, height: f32, lead_right: bool) -> Geo {
    let gutter = 48.0;
    // the grip strip owns the bottom band, the labels sit above it with GAP of
    // clear air, and the plot starts above the labels
    let divider_y = height - GRIP_BAND;
    let label_y = divider_y - GAP;
    let base = label_y - LABEL_H - 6.0;
    // The title and the legend sit in the card's first rows, and a bar tall
    // enough to reach them would cover the legend on exactly the day that
    // matters. So the plot starts below that band, and below that a label's
    // worth of air: the axis maximum is drawn LABEL_ROOM lower, which is where
    // the tallest bar's own number goes. Nothing the chart draws can reach the
    // title or the legend, and no number lands on a bar's edge.
    let top = TITLE_BAND + LABEL_ROOM;
    // the gutter and the 10 px of clear air swap ends, and the plot keeps the
    // width it had, so a mirrored chart is the same chart and not a narrower one
    let (plot_l, plot_r) = if lead_right {
        (10.0, width - gutter)
    } else {
        (gutter, width - 10.0)
    };
    Geo {
        base,
        top,
        gutter,
        plot_l,
        plot_r,
        label_y,
        divider_y,
        grip: (0.0, divider_y, width, height),
        lead_right,
    }
}

/// The air kept above the tallest bar for its own number, in pixels. The axis
/// maximum is drawn this far below the plot's top edge, so a day that is the
/// whole of the scale still has somewhere to put its label - which is what went
/// wrong on the 9.2 GB day: the bar reached the top of the plot and its number
/// was drawn inside the bar.
pub const LABEL_RESERVE: f32 = 15.0;

/// Where a value sits in the plot, as an offset inside the chart card. The
/// tallest value lands LABEL_RESERVE below the plot's top edge, and everything
/// else is scaled to the same span, so the bars, the gridlines and the labels
/// all agree on one scale.
pub fn value_y(g: &Geo, v: u64, top: u64) -> f32 {
    let span = ((g.base - g.top) - LABEL_RESERVE).max(1.0);
    g.base
        - if top > 0 {
            span * (v as f32 / top as f32)
        } else {
            0.0
        }
}

/// Whether a bar of this height has room for its number above it. With the
/// reserve in `value_y` this is true for every bar that fits the scale, and it
/// is the question the drawing asks before it puts the number inside the bar.
pub fn label_has_room(g: &Geo, v: u64, top: u64) -> bool {
    value_y(g, v, top) - 5.0 >= g.top + 9.0
}

/// The span the bars are scaled into: the plot minus the label's air.
pub fn plot_span(g: &Geo) -> f32 {
    ((g.base - g.top) - LABEL_RESERVE).max(1.0)
}

/// How many gridlines a plot of this height holds without its numbers
/// colliding: a 9px label needs about 30px of plot to breathe.
pub fn lines(span: f32) -> usize {
    ((span / 30.0) as usize).clamp(1, 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn the_top_covers_the_peak_and_is_a_round_number_of_binary_units() {
        assert_eq!(nice_top(0), 0);
        assert_eq!(nice_top(5 * GB), 5 * GB, "a five gigabyte day tops at five");
        // a little over five gigabytes tops at ten: the steps are 1, 2 and 5 of
        // a unit, and the next one after five is ten
        assert_eq!(nice_top(5 * GB + GB / 2), 10 * GB);
        // the two sizes he named land on numbers a person reads
        assert_eq!(nice_top((6.89 * GB as f64) as u64), 10 * GB);
        assert_eq!(nice_top(100 * 1024 * 1024), 100 * 1024 * 1024);
        for peak in [1u64, 9, 11, 999, 1025, 3 * GB, 7 * GB, 12 * GB + 1, 999 * GB] {
            let top = nice_top(peak);
            assert!(top >= peak, "{top} must cover {peak}");
            assert!(top as f64 <= (peak as f64) * 2.0 + 1.0, "{top} is not round near {peak}");
        }
    }

    /// The tallest bar must have clear air above it for its own number: the
    /// 3.89 GB day drew its label on the bar's top edge and half of it was
    /// hidden behind the bar. The plot's top is one label lower than the title
    /// band for exactly this.
    #[test]
    fn the_tallest_bar_has_room_for_its_own_number() {
        for (w, h) in [(360.0, MIN_H), (480.0, 240.0), (900.0, 400.0)] {
            let g = geo(w, h);
            let room = g.top - TITLE_BAND;
            assert!(
                room >= LABEL_H + 4.0,
                "at {w}x{h} there is {room} px above the top gridline, less than a label"
            );
        }
    }

    /// The 9.2 GB day: the tallest bar of the series reached the top of the plot
    /// and its own number was drawn inside the bar, dark ink on the fill. With
    /// the reserve, the bar that defines the scale still has a label's air above
    /// it, whatever the height of the card.
    #[test]
    fn the_bar_that_defines_the_scale_keeps_its_number_above_it() {
        for (w, h) in [(360.0, MIN_H), (480.0, 240.0), (900.0, 400.0)] {
            let g = geo(w, h);
            // a day that is the whole of the scale, and one that is 92% of it -
            // the case in his screenshot, 9.2 GB under a 10 GB top
            for peak in [5 * GB, 9 * GB + GB / 5] {
                let top = nice_top(peak);
                assert!(
                    label_has_room(&g, peak, top),
                    "at {w}x{h} a bar of {peak} under a top of {top} has no room for its number"
                );
                let y = value_y(&g, peak, top);
                assert!(y >= g.top, "at {w}x{h} the bar of {peak} is above the plot");
                assert!(y <= g.base, "at {w}x{h} the bar of {peak} is below the base line");
            }
        }
    }

    /// The three extremes, at every size the card can be: nothing at all, one
    /// value that is therefore the maximum, and a series whose last bar is the
    /// maximum.
    #[test]
    fn the_extremes_hold_at_every_size() {
        for (w, h) in [(360.0, MIN_H), (480.0, 240.0), (900.0, 400.0)] {
            let g = geo(w, h);
            // one bar at zero: it sits on the base line and has no number to place
            assert_eq!(value_y(&g, 0, 5 * GB), g.base, "at {w}x{h} a zero bar is not on the base");
            // a single value, so it is the maximum
            let only = 3 * GB + GB / 2;
            let top = nice_top(only);
            assert!(label_has_room(&g, only, top), "at {w}x{h} the only bar has no room");
            // a series whose last bar is the maximum
            let series = [GB, 2 * GB, 7 * GB];
            let top = nice_top(7 * GB);
            let last = *series.last().unwrap();
            assert!(label_has_room(&g, last, top), "at {w}x{h} the last bar has no room");
            for v in series {
                let y = value_y(&g, v, top);
                assert!(y >= g.top && y <= g.base, "at {w}x{h} {v} is outside the plot");
            }
            // and the order holds: a bigger value is never lower on the page
            assert!(value_y(&g, series[0], top) > value_y(&g, series[2], top));
        }
    }

    /// And the top gridline's own number is inside the card rather than clipped
    /// by its edge: it is centred on that line, so the line needs half a label
    /// of air above it.
    #[test]
    fn the_top_gridline_label_stays_inside_the_card() {
        for (w, h) in [(360.0, MIN_H), (900.0, 400.0)] {
            let g = geo(w, h);
            assert!(
                g.top - LABEL_H / 2.0 >= 2.0,
                "at {w}x{h} the top axis label is clipped: the line is {} px down",
                g.top
            );
        }
    }

    #[test]
    fn the_day_label_is_the_day_of_the_month() {
        assert_eq!(day_label("2026-12-05"), "05");
        assert_eq!(day_label("2026-12-10"), "10");
        assert_eq!(day_label("2026-12-11"), "11");
        // a name that is not a date is handed back rather than cut to nothing
        assert_eq!(day_label("odd"), "odd");
    }

    /// The grip is the thing that must never sit in the label row: a user who
    /// cannot tell the handle from a date will drag the wrong one, or not find
    /// the handle at all. Checked at every size the drag can reach.
    #[test]
    fn the_grip_strip_is_always_below_the_labels_at_every_size() {
        for side in [false, true] {
        for h in (160..=640).step_by(4).map(|h| h as f32) {
            for w in [260.0f32, 320.0, 420.0, 560.0, 760.0, 900.0] {
                let g = geo_side(w, h, side);
                // the labels' bottom edge, then clear air, then the strip
                assert!(
                    g.grip.1 >= g.label_y + GAP - 0.01,
                    "at {w}x{h} the strip starts at {} and the labels end at {}",
                    g.grip.1,
                    g.label_y
                );
                assert!(g.divider_y > g.label_y, "at {w}x{h} the divider is in the labels");
                assert!(g.grip.1 < g.grip.3, "at {w}x{h} the strip has no height");
                assert!(
                    g.grip.3 <= h + 0.01 && g.grip.2 <= w + 0.01,
                    "at {w}x{h} the strip leaves the card"
                );
                // the plot keeps real room: the zero line is above the labels,
                // and the tallest bar has somewhere to go
                assert!(g.base < g.label_y, "at {w}x{h} the base is under the labels");
                assert!(g.base - g.top >= 60.0, "at {w}x{h} the plot is {}", g.base - g.top);
                assert!(g.plot_r > g.plot_l + 7.0 * 20.0, "at {w}x{h} seven bars do not fit");
                // and the axis numbers cannot collide: each pair is at least a
                // label's height apart
                let span = g.base - g.top;
                let n = lines(span);
                assert!((1..=4).contains(&n));
                assert!(
                    span / n as f32 >= 29.0,
                    "at {w}x{h} {n} lines leave {} px between numbers",
                    span / n as f32
                );
            }
        }
        }
    }

    /// A day's number must sit under its own bar. Both come from column_x, so
    /// this checks the shape that makes it true: every column is centred in its
    /// slot, slots are equal, and none leaves the plot.
    #[test]
    fn every_day_has_one_column_and_its_number_sits_on_it() {
        let g = geo(760.0, 300.0);
        for n in 1..=14usize {
            let slot = g.slot(n);
            assert!(slot > 0.0, "no room for {n} days");
            let mut last = f32::MIN;
            for i in 0..n {
                let x = g.column_x(i, n);
                // the middle of its own slot, not the edge between two
                let left = g.plot_l + slot * i as f32;
                assert!((x - (left + slot * 0.5)).abs() < 0.01, "day {i} of {n} is off centre");
                assert!(x > last, "day {i} of {n} did not advance");
                last = x;
            }
            assert!(g.column_x(n - 1, n) + slot * 0.5 <= g.plot_r + 0.01);
        }
    }

    /// The title and the legend own the top of the card: the plot starts below
    /// them, so the tallest bar cannot cover the legend on the newest day.
    #[test]
    fn the_plot_never_reaches_the_title_or_the_legend() {
        for h in [MIN_H, 200.0, 300.0, 640.0] {
            for w in [260.0f32, 420.0, 760.0, 900.0] {
                let g = geo(w, h);
                assert!(
                    g.top >= TITLE_BAND,
                    "at {w}x{h} the plot starts at {} inside the title band",
                    g.top
                );
                assert!(g.top < g.base, "at {w}x{h} the plot has no height");
            }
        }
    }

    /// The numbers the preview image is drawn from, printed so the picture and
    /// the window cannot drift apart: run with --nocapture.
    #[test]
    fn print_the_geometry_the_preview_draws_from() {
        for h in [240.0f32, MIN_H] {
            let w = 560.0;
            let g = geo(w, h);
            let span = g.base - g.top;
            let n = lines(span);
            let top_value = nice_top(5 * GB + GB / 2);
            let steps = axis_values(top_value, n);
            println!(
                "GEO w={w} h={h} base={} top={} gutter={} plot_l={} plot_r={} label_y={} divider_y={} grip=({},{},{},{}) lines={n} top_value={top_value} steps={steps:?}",
                g.base, g.top, g.gutter, g.plot_l, g.plot_r, g.label_y, g.divider_y,
                g.grip.0, g.grip.1, g.grip.2, g.grip.3
            );
            let days = ["2026-12-05","2026-12-06","2026-12-07","2026-12-08","2026-12-09","2026-12-10","2026-12-11"];
            let labels: Vec<&str> = days.iter().map(|d| day_label(d)).collect();
            println!("LABELS {labels:?}");
        }
    }

    /// The Arabic chart is the English chart mirrored: the gutter and the ten
    /// pixels of clear air swap ends and nothing else moves. A mirror that also
    /// changed the plot's width would draw the same seven days at a different
    /// scale in the two languages.
    #[test]
    fn the_arabic_chart_is_the_english_chart_mirrored() {
        for h in [MIN_H, 240.0, 400.0, 640.0] {
            for w in [260.0f32, 420.0, 760.0, 900.0] {
                let en = geo_side(w, h, false);
                let ar = geo_side(w, h, true);
                assert!((ar.plot_l - (w - en.plot_r)).abs() < 0.01, "at {w}x{h}");
                assert!((ar.plot_r - (w - en.plot_l)).abs() < 0.01, "at {w}x{h}");
                assert!(
                    (ar.plot_r - ar.plot_l - (en.plot_r - en.plot_l)).abs() < 0.01,
                    "the plot is not the same width at {w}x{h}"
                );
                // the plot's top and bottom, and the strip, do not mirror
                assert_eq!((ar.base, ar.top, ar.label_y, ar.divider_y), (en.base, en.top, en.label_y, en.divider_y));
                assert_eq!(ar.grip, en.grip);
            }
        }
    }

    /// The numbers are beside the plot on the side the language reads from:
    /// left of it in English, right of it in Arabic, and never on top of it.
    #[test]
    fn the_axis_numbers_are_beside_the_plot_on_the_reading_side() {
        let (w, h) = (560.0f32, 300.0f32);
        let en = geo_side(w, h, false);
        let ar = geo_side(w, h, true);
        // English: the gutter is left of the plot, so a right-aligned number
        // has the gutter's width to sit in
        assert!(en.plot_l >= en.gutter, "the English gutter is not left of the plot");
        assert!(en.plot_l - 6.0 > 0.0, "the English numbers leave the card");
        // Arabic: the gutter is right of the plot
        assert!((w - ar.plot_r - ar.gutter).abs() < 0.01, "the Arabic gutter is not right of the plot");
        assert!(ar.plot_r + 6.0 < w, "the Arabic numbers leave the card");
        assert!(ar.lead_right && !en.lead_right);
    }

    /// Time runs left to right in both languages: the newest day is the
    /// rightmost column, whichever side the axis is on. This is the one thing
    /// the mirror must not touch, and it is the thing a reader would notice
    /// last and trust least.
    #[test]
    fn time_still_runs_left_to_right_in_both_languages() {
        for side in [false, true] {
            let g = geo_side(760.0, 300.0, side);
            for n in 1..=14usize {
                let first = g.column_x(0, n);
                let last = g.column_x(n - 1, n);
                assert!(n == 1 || last > first, "n={n} side={side}: {last} is not right of {first}");
                assert!(g.plot_l < first && last < g.plot_r, "n={n} side={side}: a column left the plot");
                // and every column advances
                let mut prev = f32::MIN;
                for i in 0..n {
                    let x = g.column_x(i, n);
                    assert!(x > prev, "n={n} side={side}: column {i} did not advance");
                    prev = x;
                }
            }
        }
    }

    #[test]
    fn the_axis_starts_at_zero_ends_at_the_top_and_never_goes_backwards() {
        let v = axis_values(6 * GB, 4);
        assert_eq!(v.len(), 5);
        assert_eq!(v[0], 0);
        assert_eq!(*v.last().unwrap(), 6 * GB);
        assert!(v.windows(2).all(|w| w[0] < w[1]), "{v:?}");
        assert_eq!(axis_values(0, 4), vec![0]);
    }
    /// The axis has to cover its own tallest bar: a top below the peak is a bar
    /// through the top of the plot and a number with nowhere to sit. This sweeps
    /// the range from a nearly-empty day to a busy one, including the two sizes
    /// he named: 90.6 MB and 6.89 GB.
    #[test]
    fn the_top_always_covers_the_peak_and_is_a_round_number() {
        let mut peaks: Vec<u64> = vec![
            1,
            90_600_000,
            (90.6 * 1024.0 * 1024.0) as u64,
            (6.89 * 1024.0 * 1024.0 * 1024.0) as u64,
            3 * 1024 * 1024 * 1024,
            1024 * 1024 * 1024 * 1024,
        ];
        let mut p: u64 = 1;
        while p < u64::MAX / 3 {
            peaks.push(p);
            p = p.saturating_mul(3);
        }
        for peak in peaks {
            let top = nice_top(peak);
            assert!(top >= peak, "top {top} is below the peak {peak}");
            let mut unit: u64 = 1;
            while unit.saturating_mul(1024) <= peak {
                unit *= 1024;
            }
            let m = top / unit;
            assert!(
                [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000].contains(&m) && top.is_multiple_of(unit),
                "top {top} for peak {peak} is {m} units of {unit}, not a 1, 2 or 5 step"
            );
        }
    }

}

/// "12 Dec" from "2026-12-12": the day as the cards name it.
pub fn day_short(day: &str) -> String {
    const M: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (y, m, d) = (day.get(0..4), day.get(5..7), day.get(8..10));
    match (y, m, d) {
        (Some(_), Some(m), Some(d)) => {
            let mi: usize = m.parse().unwrap_or(1);
            let name = M.get(mi.saturating_sub(1)).copied().unwrap_or("");
            format!("{} {}", d, name)
        }
        _ => day.to_string(),
    }
}

#[cfg(test)]
mod row_tests {
    use super::*;

    #[test]
    fn the_day_reads_as_a_date_and_nothing_else() {
        assert_eq!(day_short("2026-12-12"), "12 Dec");
        assert_eq!(day_short("2026-01-01"), "01 Jan");
        // anything unexpected comes back untouched rather than made up
        assert_eq!(day_short("yesterday"), "yesterday");
    }


}
