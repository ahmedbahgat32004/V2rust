//! The icon set, as geometry instead of font glyphs.
//!
//! Every icon is drawn on the same 24 x 24 grid with the same stroke weight, so
//! a row of them lines up optically: the share tray, the bin and the pencil are
//! all the same size to the eye, and none of them depends on a font subset that
//! might be missing a glyph or ship a look-alike.

/// One icon: a set of polylines in 24 x 24 units, y down, plus circles.
pub struct Icon {
    pub strokes: Vec<Vec<(f32, f32)>>,
    pub circles: Vec<(f32, f32, f32)>,
    /// a filled dot: x, y, radius (used by the share and moon shapes)
    pub dots: Vec<(f32, f32, f32)>,
}

fn line(a: (f32, f32), b: (f32, f32)) -> Vec<(f32, f32)> {
    vec![a, b]
}

pub fn icon(name: &str) -> Icon {
    let mut strokes: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut circles: Vec<(f32, f32, f32)> = Vec::new();
    let mut dots: Vec<(f32, f32, f32)> = Vec::new();
    match name {
        // a tray with an arrow leaving it: what "copy the link out" means
        "share" => {
            strokes.push(line((12.0, 3.0), (12.0, 15.0)));
            strokes.push(vec![(8.0, 7.0), (12.0, 3.0), (16.0, 7.0)]);
            strokes.push(vec![
                (3.5, 13.0),
                (3.5, 19.5),
                (20.5, 19.5),
                (20.5, 13.0),
            ]);
        }
        // four tiles: the same thing every program list on this platform uses
        // for "programs". Drawn as geometry rather than a font glyph because the
        // bundled font is a hand-built subset: a codepoint that is not in it
        // draws nothing at all, which is how the Apps tab ended up invisible.
        "apps" => {
            for (x, y) in [(3.5, 3.5), (13.0, 3.5), (3.5, 13.0), (13.0, 13.0)] {
                strokes.push(vec![
                    (x, y),
                    (x + 7.5, y),
                    (x + 7.5, y + 7.5),
                    (x, y + 7.5),
                    (x, y),
                ]);
            }
        }
        "pencil" => {
            strokes.push(vec![
                (4.0, 20.0),
                (5.0, 16.0),
                (16.5, 4.5),
                (19.5, 7.5),
                (8.0, 19.0),
                (4.0, 20.0),
            ]);
            strokes.push(line((15.0, 6.0), (18.0, 9.0)));
        }
        "trash" => {
            // lid, handle, body, and the two lines that make it a bin
            strokes.push(line((3.5, 6.5), (20.5, 6.5)));
            strokes.push(vec![(9.0, 6.5), (9.0, 4.0), (15.0, 4.0), (15.0, 6.5)]);
            strokes.push(vec![
                (5.5, 6.5),
                (6.5, 20.0),
                (17.5, 20.0),
                (18.5, 6.5),
            ]);
            strokes.push(line((10.0, 10.5), (10.0, 16.5)));
            strokes.push(line((14.0, 10.5), (14.0, 16.5)));
        }
        "sun" => {
            circles.push((12.0, 12.0, 4.2));
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let (s, c) = (a.sin(), a.cos());
                strokes.push(line((12.0 + 6.4 * c, 12.0 + 6.4 * s), (12.0 + 8.6 * c, 12.0 + 8.6 * s)));
            }
        }
        "moon" => {
            // A crescent: a 9.4-unit circle with an 8-unit one bitten out of
            // it, tilted 38 degrees and scaled to the grid. The points are the
            // real arc, sampled once, so the horns meet and the shape sits
            // centred like the rest of the set.
            strokes.push(vec![
            (20.75, 15.11), (20.12, 16.44), (19.30, 17.66), (18.28, 18.73), (17.10, 19.61),
            (15.79, 20.29), (14.39, 20.76), (12.94, 20.99), (11.46, 20.98), (10.01, 20.72),
            (8.62, 20.24), (7.32, 19.53), (6.16, 18.62), (5.16, 17.54), (4.36, 16.31),
            (3.76, 14.97), (3.39, 13.54), (3.25, 12.07), (3.36, 10.60), (3.71, 9.17), (4.28, 7.81),
            (5.07, 6.57), (6.05, 5.46), (7.19, 4.53), (8.47, 3.80), (9.85, 3.29), (11.30, 3.01),
            (10.25, 3.91), (9.39, 4.98), (8.73, 6.18), (8.28, 7.49), (8.09, 8.85), (8.14, 10.22),
            (8.43, 11.57), (8.96, 12.84), (9.71, 14.00), (10.65, 15.00), (11.75, 15.82),
            (12.99, 16.43), (14.30, 16.81), (15.68, 16.94), (17.05, 16.84), (18.37, 16.48),
            (19.62, 15.91)
            ]);
        }
        "shield" => {
            strokes.push(vec![
                (12.0, 3.0),
                (20.0, 6.0),
                (20.0, 11.5),
                (19.0, 14.5),
                (17.0, 17.0),
                (14.5, 19.0),
                (12.0, 20.0),
                (9.5, 19.0),
                (7.0, 17.0),
                (5.0, 14.5),
                (4.0, 11.5),
                (4.0, 6.0),
                (12.0, 3.0),
            ]);
            strokes.push(vec![(8.5, 11.5), (11.0, 14.0), (15.5, 9.0)]);
        }
        "down" => {
            strokes.push(line((12.0, 4.0), (12.0, 20.0)));
            strokes.push(vec![(6.0, 14.5), (12.0, 20.0), (18.0, 14.5)]);
        }
        "up" => {
            strokes.push(line((12.0, 20.0), (12.0, 4.0)));
            strokes.push(vec![(6.0, 9.5), (12.0, 4.0), (18.0, 9.5)]);
        }
        "close" => {
            strokes.push(line((4.5, 4.5), (19.5, 19.5)));
            strokes.push(line((19.5, 4.5), (4.5, 19.5)));
        }
        // a dot in a ring: the "unknown" mark, used where a number is absent
        "dot" => {
            dots.push((12.0, 12.0, 2.4));
        }
        _ => {
            strokes.push(line((12.0, 5.0), (12.0, 19.0)));
        }
    }
    Icon {
        strokes,
        circles,
        dots,
    }
}

/// The names the app draws. Kept here so a typo shows up in a test.
pub const NAMES: [&str; 9] = ["share", "pencil", "trash", "sun", "moon", "shield", "down", "up", "close"];

/// Stroke width in grid units: 2.25 on a 24 grid, so at 16 px it reads as the
/// same weight as the 13 px text beside it instead of a hairline.
pub const STROKE: f32 = 2.25;

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn bounds(i: &Icon) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for s in &i.strokes {
            for (x, y) in s {
                b.0 = b.0.min(*x);
                b.1 = b.1.min(*y);
                b.2 = b.2.max(*x);
                b.3 = b.3.max(*y);
            }
        }
        for (x, y, r) in i.circles.iter().chain(i.dots.iter()) {
            b.0 = b.0.min(x - r);
            b.1 = b.1.min(y - r);
            b.2 = b.2.max(x + r);
            b.3 = b.3.max(y + r);
        }
        b
    }

    #[test]
    fn every_icon_is_the_same_optical_size() {
        for n in NAMES {
            let (x0, y0, x1, y1) = bounds(&icon(n));
            let w = x1 - x0;
            let h = y1 - y0;
            // an arrow is narrow and tall on purpose; what has to match is the
            // longest side, so nothing reads as smaller than its neighbours
            let long = w.max(h);
            assert!((15.0..=18.5).contains(&long), "{n} is {w} x {h}");
            assert!(w.min(h) >= 9.5, "{n} is {w} x {h}");
        }
    }

    #[test]
    fn every_icon_sits_centred_on_the_grid() {
        for n in NAMES {
            let (x0, y0, x1, y1) = bounds(&icon(n));
            let cx = (x0 + x1) / 2.0;
            let cy = (y0 + y1) / 2.0;
            assert!((cx - 12.0).abs() < 1.2, "{n} is off centre in x: {cx}");
            assert!((cy - 12.0).abs() < 1.2, "{n} is off centre in y: {cy}");
        }
    }

    #[test]
    fn nothing_runs_off_the_grid() {
        for n in NAMES {
            let (x0, y0, x1, y1) = bounds(&icon(n));
            assert!(x0 >= 2.0 && y0 >= 2.0 && x1 <= 22.0 && y1 <= 22.0, "{n} leaves the grid");
        }
    }

    #[test]
    fn the_shapes_are_the_ones_asked_for() {
        // the share tray has a bottom, the bin has a lid and a handle, and the
        // pencil has a point: each of these is what makes the shape readable
        let share = icon("share");
        assert!(share.strokes.iter().any(|s| s.len() == 4), "the tray is missing");
        let trash = icon("trash");
        assert!(trash.strokes.len() >= 5, "the bin is missing its lid or its lines");
        let pencil = icon("pencil");
        assert!(pencil.strokes.len() == 2, "the pencil lost its edge line");
        assert_eq!(icon("dot").strokes.len(), 0);
    }
}

#[cfg(test)]
mod dump {
    use super::*;
    use super::tests::bounds;

    /// `cargo test -- --nocapture dump_geometry` prints every icon's geometry,
    /// which the contact-sheet renderer draws at real pixel sizes.
    #[test]
    fn dump_bounds() {
        for n in NAMES {
            let (x0, y0, x1, y1) = bounds(&icon(n));
            println!("BOUNDS {n} {x0:.2} {y0:.2} {x1:.2} {y1:.2} w={:.2} h={:.2}", x1 - x0, y1 - y0);
        }
    }

    #[test]
    fn dump_geometry() {
        for n in NAMES {
            let i = icon(n);
            for path in &i.strokes {
                let pts: Vec<String> = path.iter().map(|(x, y)| format!("{x},{y}")).collect();
                println!("DUMP {n} stroke {}", pts.join(" "));
            }
            for (x, y, r) in &i.circles {
                println!("DUMP {n} circle {x},{y},{r}");
            }
            for (x, y, r) in &i.dots {
                println!("DUMP {n} dot {x},{y},{r}");
            }
        }
    }
}
